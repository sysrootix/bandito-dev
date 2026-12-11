//! Calendar-day recurrence rules. Evaluate dates in the source calendar's zone
//! before converting a valid occurrence to the viewer's local time.
use super::{FeedDate, Range, Result};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};

#[derive(Clone, Copy, PartialEq)]
enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

fn weekday(raw: &str) -> Option<Weekday> {
    Some(match raw {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

struct ByDay {
    weekday: Weekday,
    ordinal: Option<i32>,
}

impl ByDay {
    fn parse(raw: &str) -> Option<Self> {
        let (ordinal, day) = raw.split_at_checked(raw.len().checked_sub(2)?)?;
        let ordinal = if ordinal.is_empty() {
            None
        } else {
            Some(
                ordinal
                    .parse()
                    .ok()
                    .filter(|n: &i32| (-53..=53).contains(n) && *n != 0)?,
            )
        };
        Some(Self {
            weekday: weekday(day)?,
            ordinal,
        })
    }

    fn matches(&self, date: NaiveDate, within_year: bool) -> bool {
        if self.weekday != date.weekday() {
            return false;
        }
        let Some(ordinal) = self.ordinal else {
            return true;
        };
        let (day, last) = if within_year {
            (
                date.ordinal() as i32,
                if date.leap_year() { 366 } else { 365 },
            )
        } else {
            (date.day() as i32, i32::from(date.num_days_in_month()))
        };
        ordinal == 1 + (day - 1) / 7 || ordinal == -1 - (last - day) / 7
    }
}

pub(super) struct Rule {
    frequency: Frequency,
    interval: i64,
    count: Option<u32>,
    until: Option<NaiveDateTime>,
    week_start: Weekday,
    days: Vec<ByDay>,
    months: Vec<u32>,
    month_days: Vec<i32>,
}

impl Rule {
    pub(super) fn parse(raw: &str, start: FeedDate) -> Option<Self> {
        // Bound the number of selectors evaluated for every candidate day.
        if raw.len() > 4096 {
            return None;
        }
        let mut frequency = None;
        let mut rule = Self {
            frequency: Frequency::Daily,
            interval: 1,
            count: None,
            until: None,
            week_start: Weekday::Mon,
            days: Vec::new(),
            months: Vec::new(),
            month_days: Vec::new(),
        };
        for component in raw.to_ascii_uppercase().split(';') {
            let (key, value) = component.split_once('=')?;
            match key {
                "FREQ" => {
                    frequency = Some(match value {
                        "DAILY" => Frequency::Daily,
                        "WEEKLY" => Frequency::Weekly,
                        "MONTHLY" => Frequency::Monthly,
                        "YEARLY" => Frequency::Yearly,
                        _ => return None,
                    })
                }
                "INTERVAL" => {
                    rule.interval = i64::from(value.parse::<u32>().ok().filter(|n| *n > 0)?)
                }
                "COUNT" => rule.count = Some(value.parse::<u32>().ok().filter(|n| *n > 0)?),
                "UNTIL" => {
                    let mut end = FeedDate::parse(value, None)?;
                    if end.zone.is_none() && !end.all_day {
                        end.zone = start.zone;
                    }
                    rule.until = Some(end.key()?);
                }
                "WKST" => rule.week_start = weekday(value)?,
                "BYDAY" => rule.days = value.split(',').map(ByDay::parse).collect::<Option<_>>()?,
                "BYMONTH" => {
                    rule.months = value
                        .split(',')
                        .map(|v| v.parse().ok().filter(|n| (1..=12).contains(n)))
                        .collect::<Option<_>>()?
                }
                "BYMONTHDAY" => {
                    rule.month_days = value
                        .split(',')
                        .map(|v| v.parse().ok().filter(|n| (-31..=31).contains(n) && *n != 0))
                        .collect::<Option<_>>()?
                }
                _ => return None,
            }
        }
        rule.frequency = frequency?;
        Some(rule)
    }

    fn matches(&self, anchor: NaiveDate, date: NaiveDate) -> bool {
        let elapsed_days = (date - anchor).num_days();
        let years = i64::from(date.year() - anchor.year());
        let period = match self.frequency {
            Frequency::Daily => elapsed_days,
            Frequency::Weekly => {
                let weekday_offset = anchor.weekday().days_since(self.week_start);
                (elapsed_days + i64::from(weekday_offset)) / 7
            }
            Frequency::Monthly => years * 12 + i64::from(date.month()) - i64::from(anchor.month()),
            Frequency::Yearly => years,
        };
        if period % self.interval != 0
            || (!self.months.is_empty() && !self.months.contains(&date.month()))
        {
            return false;
        }
        if !self.month_days.is_empty() {
            let day = date.day() as i32;
            let from_end = day - i32::from(date.num_days_in_month()) - 1;
            if !self.month_days.contains(&day) && !self.month_days.contains(&from_end) {
                return false;
            }
        }
        if !self.days.is_empty() {
            let within_year = self.frequency == Frequency::Yearly && self.months.is_empty();
            return self.days.iter().any(|d| d.matches(date, within_year));
        }
        match self.frequency {
            Frequency::Weekly => date.weekday() == anchor.weekday(),
            Frequency::Monthly => !self.month_days.is_empty() || date.day() == anchor.day(),
            Frequency::Yearly if self.month_days.is_empty() => {
                (!self.months.is_empty() || date.month() == anchor.month())
                    && date.day() == anchor.day()
            }
            _ => true,
        }
    }

    pub(super) fn visit(
        &self,
        start: FeedDate,
        duration: Duration,
        range: Range,
        budget: &mut usize,
        mut emit: impl FnMut(FeedDate, NaiveDateTime) -> Result<()>,
    ) -> Result<()> {
        // DTSTART is already emitted by the caller and counts even when excluded.
        let mut count = 1;
        let anchor = start.wall.date();
        let Some(mut date) = anchor.succ_opt() else {
            return Ok(());
        };
        // A zone conversion can cross the day boundary in either direction.
        let padding = Duration::days(2);
        if self.count.is_none() {
            let first = range
                .from
                .checked_sub_signed(duration)
                .and_then(|v| v.checked_sub_signed(padding))
                .unwrap_or(NaiveDate::MIN);
            date = date.max(first);
        }
        let end = range
            .until
            .checked_add_signed(padding)
            .unwrap_or(NaiveDate::MAX);
        let selector_cost = 1 + self.days.len() + self.month_days.len() + self.months.len();
        while date < end && self.count.is_none_or(|limit| count < limit) {
            if self
                .until
                .is_some_and(|until| (date - until.date()).num_days() > 2)
            {
                break;
            }
            *budget = budget
                .checked_sub(selector_cost)
                .ok_or("Слишком много повторов для выбранного периода.")?;
            if self.matches(anchor, date) {
                let candidate = FeedDate {
                    wall: date.and_time(start.wall.time()),
                    ..start
                };
                // A wall time inside a DST gap does not count toward COUNT.
                if let Some(key) = candidate.key() {
                    if self.until.is_some_and(|until| key > until) {
                        break;
                    }
                    count += 1;
                    emit(candidate, key)?;
                }
            }
            let Some(next) = date.succ_opt() else { break };
            date = next;
        }
        Ok(())
    }
}
