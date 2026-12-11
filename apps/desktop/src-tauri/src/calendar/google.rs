use super::{identifier, CalendarEventItem, CalendarProvider, Range, Result};
use crate::google_oauth;
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, TimeZone};
use reqwest::{blocking::Client, Url};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{collections::HashSet, path::Path, time::Duration as Timeout};

const BASE: &str = "https://www.googleapis.com/calendar/v3/";
const FIELDS: &str = "nextPageToken,items(id,summary,summaryOverride,backgroundColor,selected,hidden,primary,accessRole)";
const EVENT_FIELDS: &str = "nextPageToken,items(id,status,summary,description,location,hangoutLink,conferenceData(entryPoints(entryPointType,uri)),start,end)";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GoogleCalendar {
    id: String,
    #[serde(rename(deserialize = "summary"), default)]
    name: String,
    #[serde(default, skip_serializing)]
    summary_override: Option<String>,
    background_color: Option<String>,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    access_role: String,
}

impl GoogleCalendar {
    fn shows_events(&self) -> bool {
        self.selected && !self.hidden && self.access_role != "freeBusyReader"
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    items: Option<Vec<T>>,
    next_page_token: Option<String>,
}

struct Api {
    client: Client,
    base: Url,
    token: String,
}

impl Api {
    fn new(root: &Path, account: &str) -> Result<Self> {
        let token = google_oauth::valid_access_token(root, account)?;
        Ok(Self {
            client: Client::builder()
                .timeout(Timeout::from_secs(20))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "Не удалось подключиться к Google.")?,
            base: Url::parse(BASE).unwrap(),
            token,
        })
    }

    fn pages<T: DeserializeOwned>(&self, url: &Url) -> Result<Vec<T>> {
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut next = url.clone();
        loop {
            let response = self
                .client
                .get(next)
                .bearer_auth(&self.token)
                .send()
                .map_err(|_| "Не удалось связаться с Google Календарём. Проверьте подключение.")?;
            if !response.status().is_success() {
                if response.status() == reqwest::StatusCode::UNAUTHORIZED {
                    return Err("Google отклонил доступ. Войдите в аккаунт ещё раз.".into());
                }
                return Err(format!(
                    "Google Календарь вернул ошибку {}.",
                    response.status().as_u16()
                ));
            }
            let page: Page<T> = serde_json::from_reader(response)
                .map_err(|_| "Не удалось прочитать ответ Google Календаря.")?;
            items.extend(page.items.into_iter().flatten());
            let Some(token) = page.next_page_token.filter(|t| !t.is_empty()) else {
                break;
            };
            if !seen.insert(token.clone()) {
                return Err("Google повторил страницу календаря. Обновите расписание.".into());
            }
            next = url.clone();
            next.query_pairs_mut().append_pair("pageToken", &token);
        }
        Ok(items)
    }

    fn calendars(&self) -> Result<Vec<GoogleCalendar>> {
        let mut url = self.base.join("users/me/calendarList").unwrap();
        url.query_pairs_mut()
            .append_pair("showHidden", "true")
            .append_pair("maxResults", "250")
            .append_pair("fields", FIELDS);
        let mut items = self.pages::<GoogleCalendar>(&url)?;
        for item in &mut items {
            if let Some(name) = item.summary_override.take().filter(|s| !s.is_empty()) {
                item.name = name;
            }
            if item.name.is_empty() {
                item.name.clone_from(&item.id);
            }
        }
        Ok(items)
    }

    fn events(
        &self,
        calendar: &GoogleCalendar,
        email: &str,
        range: Range,
    ) -> Result<Vec<CalendarEventItem>> {
        let mut url = self.base.join("calendars/").unwrap();
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .push(&calendar.id)
            .push("events");
        url.query_pairs_mut()
            .append_pair("singleEvents", "true")
            .append_pair("orderBy", "startTime")
            .append_pair("timeMin", &day_start(range.from)?)
            .append_pair("timeMax", &day_start(range.until)?)
            .append_pair("maxResults", "2500")
            .append_pair("fields", EVENT_FIELDS);
        let mut items = Vec::new();
        for event in self.pages::<GoogleEvent>(&url)? {
            event.append(calendar, email, range, &mut items);
        }
        Ok(items)
    }
}

fn day_start(day: NaiveDate) -> Result<String> {
    let midnight = day.and_time(chrono::NaiveTime::MIN);
    // On a clock change the first valid local minute can follow midnight.
    (0..=1440)
        .find_map(|minutes| {
            Local
                .from_local_datetime(&midnight.checked_add_signed(Duration::minutes(minutes))?)
                .earliest()
        })
        .map(|dt| dt.to_rfc3339())
        .ok_or_else(|| "Не удалось определить часовой пояс календаря.".into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventTime {
    date: Option<String>,
    date_time: Option<String>,
    time_zone: Option<String>,
}

impl EventTime {
    fn local(&self) -> Option<DateTime<Local>> {
        let time = self.date_time.as_deref()?;
        if let Ok(dt) = DateTime::parse_from_rfc3339(time) {
            return Some(dt.with_timezone(&Local));
        }
        let zone = self.time_zone.as_deref()?.parse::<chrono_tz::Tz>().ok()?;
        let wall = time.parse::<NaiveDateTime>().ok()?;
        Some(
            zone.from_local_datetime(&wall)
                .earliest()?
                .with_timezone(&Local),
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConferenceEntry {
    entry_point_type: Option<String>,
    uri: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConferenceData {
    #[serde(default)]
    entry_points: Vec<ConferenceEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleEvent {
    id: String,
    status: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    hangout_link: Option<String>,
    conference_data: Option<ConferenceData>,
    start: Option<EventTime>,
    end: Option<EventTime>,
}

impl GoogleEvent {
    fn conference_url(&self) -> Option<&str> {
        let entries = self
            .conference_data
            .iter()
            .flat_map(|data| &data.entry_points)
            .filter(|entry| entry.entry_point_type.as_deref() == Some("video"))
            .filter_map(|entry| entry.uri.as_deref());
        self.hangout_link
            .as_deref()
            .into_iter()
            .chain(entries)
            .find(|url| super::external_url(url).is_ok())
    }

    fn append(
        &self,
        calendar: &GoogleCalendar,
        email: &str,
        range: Range,
        out: &mut Vec<CalendarEventItem>,
    ) {
        if self.status.as_deref() == Some("cancelled") {
            return;
        }
        let (Some(start), Some(end)) = (&self.start, &self.end) else {
            return;
        };
        let conference_url = self.conference_url();
        let mut emit = |date: NaiveDate, times: Option<(DateTime<Local>, DateTime<Local>)>| {
            let date = date.to_string();
            out.push(CalendarEventItem {
                id: identifier(&["google", &calendar.id, &self.id, &date]),
                title: self
                    .summary
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Без названия")
                    .into(),
                date,
                start_time: times
                    .map(|(s, _)| s.format("%H:%M").to_string())
                    .unwrap_or_default(),
                end_time: times
                    .map(|(_, e)| e.format("%H:%M").to_string())
                    .unwrap_or_default(),
                start_at: times.map(|(s, _)| s.to_rfc3339()),
                end_at: times.map(|(_, e)| e.to_rfc3339()),
                end_date: None,
                calendar_name: calendar.name.clone(),
                provider: Some(CalendarProvider::Google),
                calendar_color: calendar.background_color.clone(),
                source_title: Some(email.into()),
                conference_url: conference_url.map(str::to_owned),
                location: self.location.clone(),
                notes: self.description.clone(),
                all_day: times.is_none(),
            });
        };
        if let (Some(s), Some(e)) = (&start.date, &end.date) {
            let (Ok(s), Ok(e)) = (s.parse::<NaiveDate>(), e.parse::<NaiveDate>()) else {
                return;
            };
            for date in s
                .max(range.from)
                .iter_days()
                .take_while(|d| *d < e.min(range.until))
            {
                emit(date, None);
            }
        } else if let (Some(s), Some(e)) = (start.local(), end.local()) {
            if range.overlaps(s.naive_local(), e.naive_local()) {
                emit(s.date_naive(), Some((s, e)));
            }
        }
    }
}

pub(super) fn calendars(root: &Path, account: &str) -> Result<Vec<GoogleCalendar>> {
    Api::new(root, account)?.calendars()
}

pub(super) fn events(
    root: &Path,
    range: Range,
    warnings: &mut Vec<String>,
) -> Vec<CalendarEventItem> {
    let accounts = match google_oauth::accounts(root) {
        Ok(accounts) => accounts,
        Err(error) => {
            warnings.push(error);
            return Vec::new();
        }
    };
    let mut events = Vec::new();
    let mut ids = HashSet::new();
    for account in accounts {
        let connection = Api::new(root, &account.id).and_then(|api| Ok((api.calendars()?, api)));
        let (calendars, api) = match connection {
            Ok(pair) => pair,
            Err(e) => {
                warnings.push(format!("{} — {e}", account.email));
                continue;
            }
        };
        for calendar in calendars.iter().filter(|c| c.shows_events()) {
            match api.events(calendar, &account.email, range) {
                Ok(items) => events.extend(items.into_iter().filter(|e| ids.insert(e.id.clone()))),
                Err(e) => warnings.push(format!("{} · {} — {e}", account.email, calendar.name)),
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn mock_api(pages: Vec<Value>) -> (Api, thread::JoinHandle<Vec<Url>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!(
            "http://{}/calendar/v3/",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let origin = base.clone();
        let server = thread::spawn(move || {
            let mut requests = Vec::new();
            for page in pages {
                let (mut stream, _) = listener.accept().unwrap();
                let request = BufReader::new(&stream)
                    .lines()
                    .map(|line| line.unwrap())
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                assert!(request
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case("authorization: Bearer fixture")));
                requests.push(
                    origin
                        .join(request[0].split_whitespace().nth(1).unwrap())
                        .unwrap(),
                );
                let body = page.to_string();
                write!(&mut stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
            requests
        });
        (
            Api {
                base,
                client: Client::builder().no_proxy().build().unwrap(),
                token: "fixture".into(),
            },
            server,
        )
    }

    #[test]
    fn discovers_all_calendars_and_preserves_color_name_and_visibility_across_pages() {
        let (api, server) = mock_api(vec![
            json!({"items":[{"id":"me", "summary":"Мой", "primary":true,"selected":true}],"nextPageToken":"token=+/"}),
            json!({"items":[{"id":"team@group.calendar.google.com","summary":"Team","summaryOverride":"Проект","backgroundColor":"#aabbcc","selected":true}, {"id":"hidden","hidden":true}]}),
        ]);
        let calendars = api.calendars().unwrap();
        assert_eq!(calendars.len(), 3);
        assert!(calendars[0].primary);
        assert_eq!(calendars[1].name, "Проект");
        let wire = serde_json::to_value(&calendars[1]).unwrap();
        assert_eq!(wire["name"], "Проект");
        assert_eq!(wire["backgroundColor"], "#aabbcc");
        assert!(calendars[1].selected);
        assert!(calendars[2].hidden);
        assert!(!calendars[2].selected);
        assert!(calendars[1].shows_events());
        assert!(!calendars[2].shows_events());
        for fields in [
            json!({"id":"hidden","selected":true,"hidden":true}),
            json!({"id":"disabled"}),
            json!({"id":"busy-only","selected":true,"accessRole":"freeBusyReader"}),
        ] {
            assert!(!serde_json::from_value::<GoogleCalendar>(fields)
                .unwrap()
                .shows_events());
        }
        let urls = server.join().unwrap();
        assert_eq!(urls[0].path(), "/calendar/v3/users/me/calendarList");
        assert!(urls[0]
            .query_pairs()
            .any(|(k, v)| k == "showHidden" && v == "true"));
        assert!(urls[1]
            .query_pairs()
            .any(|(k, v)| k == "pageToken" && v == "token=+/"));
    }

    #[test]
    fn video_links_survive_the_agenda_contract_without_location_or_notes() {
        let fixtures = [
            json!({"hangoutLink": "https://meet.google.com/demo-call"}),
            json!({"conferenceData": {"entryPoints": [
                {"entryPointType": "phone", "uri": "tel:+10000000"},
                {"entryPointType": "more", "uri": "https://example.test/dial-in"},
                {"entryPointType": "video", "uri": "https://example.test/video"}
            ]}}),
            json!({"hangoutLink": "https://person@example.test/", "conferenceData": {"entryPoints": [
                {"entryPointType": "video", "uri": "javascript:bad"}
            ]}}),
        ];
        let items: Vec<_> = fixtures
            .into_iter()
            .enumerate()
            .map(|(index, mut fields)| {
                fields["id"] = json!(index.to_string());
                fields["start"] = json!({"dateTime": "2026-12-11T09:00:00Z"});
                fields["end"] = json!({"dateTime": "2026-12-11T09:30:00Z"});
                fields
            })
            .collect();
        let (api, server) = mock_api(vec![json!({"items": items})]);
        let calendar = serde_json::from_value(json!({"id":"team","selected":true})).unwrap();
        let range = Range::new("2026-12-10", "2026-12-12").unwrap();
        let events = api.events(&calendar, "team@example.test", range).unwrap();
        let wire = serde_json::to_value(&events).unwrap();
        assert_eq!(wire[0]["provider"], "google");
        assert_eq!(
            wire[0]["conferenceUrl"],
            "https://meet.google.com/demo-call"
        );
        assert_eq!(wire[1]["conferenceUrl"], "https://example.test/video");
        assert!(wire[2]["conferenceUrl"].is_null());
        assert!(events
            .iter()
            .all(|item| item.location.is_none() && item.notes.is_none()));
        let urls = server.join().unwrap();
        let fields = urls[0]
            .query_pairs()
            .find(|(k, _)| k == "fields")
            .unwrap()
            .1;
        assert!(fields.contains("hangoutLink"));
        assert!(fields.contains("conferenceData(entryPoints(entryPointType,uri))"));
    }

    #[test]
    fn events_paginate_even_after_empty_page_and_expand_local_and_all_day_dates() {
        let (api, server) = mock_api(vec![
            json!({"nextPageToken":"second","items":[]}),
            json!({"items":[
                {"id":"timed", "summary":"Созвон", "location":"Зал", "description":"План", "start":{"dateTime":"2026-12-11T09:00:00+03:00"}, "end":{"dateTime":"2026-12-12T09:00:00+03:00"}},
                {"id":"vacation", "start":{"date":"2026-12-09"}, "end":{"date":"2026-12-12"}},
                {"id":"deleted","status":"cancelled"}
            ]}),
        ]);
        let calendar = serde_json::from_value(json!({"id":"group/#?","summary":"Команда","selected":true,"backgroundColor":"#123456"})).unwrap();
        let range = Range::new("2026-12-10", "2026-12-12").unwrap();
        let events = api.events(&calendar, "team@example.test", range).unwrap();
        let target = DateTime::parse_from_rfc3339("2026-12-11T06:00:00Z")
            .unwrap()
            .with_timezone(&Local);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].date, target.date_naive().to_string());
        assert_eq!(events[0].start_time, target.format("%H:%M").to_string());
        let at = |value: &Option<String>| {
            DateTime::parse_from_rfc3339(value.as_deref().unwrap()).unwrap()
        };
        assert_eq!(at(&events[0].start_at), target);
        assert_eq!(
            at(&events[0].end_at) - at(&events[0].start_at),
            Duration::days(1)
        );
        assert_eq!(events[0].calendar_color.as_deref(), Some("#123456"));
        assert_eq!(events[0].notes.as_deref(), Some("План"));
        assert!(events[1].all_day && events[2].all_day);
        assert!(events[1..].iter().all(|event| event.start_at.is_none()
            && event.end_at.is_none()
            && event.end_date.is_none()));
        assert_eq!(
            (&*events[1].date, &*events[2].date),
            ("2026-12-10", "2026-12-11")
        );
        assert_ne!(events[1].id, events[2].id);
        for (index, url) in server.join().unwrap().iter().enumerate() {
            assert_eq!(url.path(), "/calendar/v3/calendars/group%2F%23%3F/events");
            let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(params["singleEvents"], "true");
            assert_eq!(params["orderBy"], "startTime");
            assert_eq!(params["timeMin"], day_start(range.from).unwrap());
            assert_eq!(params["timeMax"], day_start(range.until).unwrap());
            assert_eq!(params.contains_key("pageToken"), index == 1);
        }
    }
}
