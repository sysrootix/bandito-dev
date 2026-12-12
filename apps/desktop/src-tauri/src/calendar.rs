use super::{cloud, with_services, Result, Shared};
use bandito_core::VaultFileGuard;
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, Read},
    path::Path,
    time::Duration,
};
use tauri::State;

const CONFIG_ERROR: &str = "Не удалось прочитать или сохранить настройки календарей.";
const MAX_FEED: u64 = 16 * 1024 * 1024;

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSource {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub url: Option<String>,
    pub event_count: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarProvider {
    Apple,
    Google,
    Ical,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventItem {
    pub id: String,
    pub title: String,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    pub calendar_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<CalendarProvider>,
    pub calendar_color: Option<String>,
    pub source_title: Option<String>,
    pub conference_url: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub all_day: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AppleCalendarInfo {
    id: String,
    title: String,
    source_title: String,
    source_type: String,
    color: Option<String>,
    is_google: bool,
}

pub(super) fn sources(root: &Path) -> Result<Vec<CalendarSource>> {
    bandito_core::prepare_metadata(root).map_err(|_| CONFIG_ERROR)?;
    let path =
        cloud::storage::safe_path(root, Path::new(cloud::CALENDARS)).map_err(|_| CONFIG_ERROR)?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| CONFIG_ERROR.into()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(CONFIG_ERROR.into()),
    }
}

fn update_sources(
    root: &Path,
    edit: impl FnOnce(&mut Vec<CalendarSource>),
) -> Result<Vec<CalendarSource>> {
    let _guard = VaultFileGuard::acquire(root).map_err(|_| CONFIG_ERROR)?;
    let mut values = sources(root)?;
    let old = values.clone();
    edit(&mut values);
    if values != old {
        cloud::prepare_ignore(root)?;
        let bytes = serde_json::to_vec_pretty(&values).map_err(|_| CONFIG_ERROR)?;
        cloud::storage::replace(root, Path::new(cloud::CALENDARS), &bytes)
            .map_err(|_| CONFIG_ERROR)?;
    }
    Ok(values)
}

async fn on_vault<T: Send + 'static>(
    state: State<'_, Shared>,
    work: impl FnOnce(&Path) -> Result<T> + Send + 'static,
) -> Result<T> {
    let root = with_services(state, |s| Ok(s.vault.root().to_owned())).await?;
    tauri::async_runtime::spawn_blocking(move || work(&root))
        .await
        .map_err(|_| "Не удалось завершить работу с календарём.".to_owned())?
}

#[tauri::command]
pub(super) async fn list_calendar_sources(state: State<'_, Shared>) -> Result<Vec<CalendarSource>> {
    on_vault(state, sources).await
}

fn identifier(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

fn feed_url(value: &str) -> Result<reqwest::Url> {
    let bad = "Введите ссылку на календарь в формате HTTP или HTTPS.";
    let value = value.trim();
    // A Google group ID identifies one public ICS feed. Private calendars require OAuth or a secret ICS URL.
    if let Some(local) = value.strip_suffix("@group.calendar.google.com") {
        if !local.is_empty()
            && local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        {
            let mut url =
                reqwest::Url::parse("https://calendar.google.com/calendar/ical/").unwrap();
            url.path_segments_mut()
                .unwrap()
                .pop_if_empty()
                .extend([value, "public", "basic.ics"]);
            return Ok(url);
        }
    }
    let mut url = reqwest::Url::parse(value.trim()).map_err(|_| bad)?;
    if url.scheme() == "webcal" {
        // URL cannot change between special and non-special schemes via set_scheme.
        url = reqwest::Url::parse(&format!("https:{}", &url.as_str()[7..])).map_err(|_| bad)?;
    }
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(bad.into());
    }
    Ok(url)
}

fn connect(
    root: &Path,
    kind: String,
    name: String,
    url: Option<String>,
) -> Result<Vec<CalendarSource>> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Введите название календаря.".into());
    }
    let url = match kind.as_str() {
        "apple" => {
            #[cfg(target_os = "macos")]
            {
                eventkit::request_access()?;
                None
            }
            #[cfg(not(target_os = "macos"))]
            return Err("Календарь Apple доступен только в macOS.".into());
        }
        "google_ics" | "custom_ics" => Some(feed_url(url.as_deref().unwrap_or(""))?.to_string()),
        _ => return Err("Неизвестный источник календаря.".into()),
    };
    let id = identifier(&[&kind, url.as_deref().unwrap_or("")]);
    update_sources(root, |items| {
        if let Some(item) = items.iter_mut().find(|item| item.id == id) {
            item.name = name.to_owned();
            item.enabled = true;
        } else {
            items.push(CalendarSource {
                id,
                kind,
                name: name.to_owned(),
                enabled: true,
                url,
                event_count: 0,
            });
        }
    })
}

#[tauri::command]
pub(super) async fn connect_calendar_source(
    state: State<'_, Shared>,
    kind: String,
    name: String,
    url: Option<String>,
) -> Result<Vec<CalendarSource>> {
    on_vault(state, move |root| connect(root, kind, name, url)).await
}

#[tauri::command]
pub(super) async fn disconnect_calendar_source(
    state: State<'_, Shared>,
    id: String,
) -> Result<Vec<CalendarSource>> {
    on_vault(state, move |root| {
        update_sources(root, |items| items.retain(|item| item.id != id))
    })
    .await
}

#[derive(Clone, Copy)]
struct Range {
    from: NaiveDate,
    until: NaiveDate,
}

impl Range {
    fn new(start: &str, end: &str) -> Result<Self> {
        let parse = |s| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| "Укажите дату в формате ГГГГ-ММ-ДД.")
        };
        let from = parse(start)?;
        let until = parse(end)?
            .succ_opt()
            .ok_or("Некорректная дата окончания.")?;
        if until <= from {
            return Err("Дата окончания раньше даты начала.".into());
        }
        Ok(Self { from, until })
    }
    fn overlaps(self, start: NaiveDateTime, end: NaiveDateTime) -> bool {
        let midnight = self.from.and_time(chrono::NaiveTime::MIN);
        start.date() < self.until && (end > midnight || (end == start && end == midnight))
    }
}

mod google;
mod recurrence;

#[derive(Clone, Copy)]
struct FeedDate {
    wall: NaiveDateTime,
    zone: Option<chrono_tz::Tz>,
    all_day: bool,
}

impl FeedDate {
    fn parse(value: &str, tzid: Option<&str>) -> Option<Self> {
        if value.len() == 8 {
            return Some(Self {
                wall: NaiveDate::parse_from_str(value, "%Y%m%d")
                    .ok()?
                    .and_time(chrono::NaiveTime::MIN),
                zone: None,
                all_day: true,
            });
        }
        let (raw, zone) = if let Some(raw) = value.strip_suffix('Z') {
            (raw, Some(chrono_tz::UTC))
        } else {
            (
                value,
                tzid.map(|tz| tz.trim_matches('"').parse())
                    .transpose()
                    .ok()?,
            )
        };
        let wall = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%S")
            .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M"))
            .ok()?;
        Some(Self {
            wall,
            zone,
            all_day: false,
        })
    }

    // UTC for zoned events, civil time for floating and whole-day events.
    fn key(self) -> Option<NaiveDateTime> {
        match self.zone {
            Some(zone) => Some(zone.from_local_datetime(&self.wall).earliest()?.naive_utc()),
            None => Some(self.wall),
        }
    }

    fn display_time(self, key: NaiveDateTime) -> NaiveDateTime {
        if self.zone.is_some() {
            Utc.from_utc_datetime(&key)
                .with_timezone(&Local)
                .naive_local()
        } else {
            key
        }
    }

    fn instant(self, key: NaiveDateTime) -> Option<String> {
        if self.all_day {
            None
        } else if self.zone.is_some() {
            Some(Utc.from_utc_datetime(&key).to_rfc3339())
        } else {
            Some(Local.from_local_datetime(&key).earliest()?.to_rfc3339())
        }
    }
}

#[derive(Default)]
struct FeedEvent {
    uid: String,
    title: String,
    location: Option<String>,
    notes: Option<String>,
    start: Option<FeedDate>,
    end: Option<FeedDate>,
    rule: Option<String>,
    recurrence_id: Option<NaiveDateTime>,
    exclusions: std::collections::HashSet<NaiveDateTime>,
    additions: Vec<FeedDate>,
    cancelled: bool,
}

fn unescape(value: &str) -> String {
    let mut chars = value.chars();
    let mut text = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => text.push('\n'),
                Some(c @ ('\\' | ',' | ';')) => text.push(c),
                Some(other) => {
                    text.push('\\');
                    text.push(other);
                }
                None => text.push('\\'),
            }
        } else {
            text.push(c);
        }
    }
    text
}

impl FeedEvent {
    fn property(&mut self, line: &str) {
        // A quoted parameter (e.g. ALTREP="cid:...") may contain a colon.
        let mut quoted = false;
        let Some(sep) = line.char_indices().find_map(|(i, ch)| {
            if ch == '"' {
                quoted = !quoted;
            }
            (ch == ':' && !quoted).then_some(i)
        }) else {
            return;
        };
        let mut header = line[..sep].split(';');
        let key = header.next().unwrap_or_default();
        let value = &line[sep + 1..];
        let tzid = header
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("TZID"))
            .map(|(_, v)| v);
        match key.to_ascii_uppercase().as_str() {
            "UID" => self.uid = value.into(),
            "SUMMARY" => self.title = unescape(value),
            "LOCATION" if !value.is_empty() => self.location = Some(unescape(value)),
            "DESCRIPTION" if !value.is_empty() => self.notes = Some(unescape(value)),
            "DTSTART" => self.start = FeedDate::parse(value, tzid),
            "DTEND" => self.end = FeedDate::parse(value, tzid),
            "RRULE" => self.rule = Some(value.to_owned()),
            "RECURRENCE-ID" => {
                self.recurrence_id = FeedDate::parse(value, tzid).and_then(FeedDate::key)
            }
            "EXDATE" => self.exclusions.extend(
                value
                    .split(',')
                    .filter_map(|v| FeedDate::parse(v, tzid)?.key()),
            ),
            "RDATE" => self
                .additions
                .extend(value.split(',').filter_map(|v| FeedDate::parse(v, tzid))),
            "STATUS" => self.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }

    fn duration(&self, start: FeedDate, key: NaiveDateTime) -> Option<chrono::Duration> {
        match self.end {
            Some(end) => Some(end.key()? - key),
            None if start.all_day => Some(chrono::Duration::days(1)),
            None => Some(chrono::Duration::zero()),
        }
    }

    fn expand(
        &self,
        source: &CalendarSource,
        range: Range,
        overrides: &std::collections::HashSet<(&str, NaiveDateTime)>,
        budget: &mut usize,
        output_bytes: &mut usize,
        items: &mut Vec<CalendarEventItem>,
    ) -> Result<()> {
        let Some(start) = self.start.filter(|_| !self.cancelled) else {
            return Ok(());
        };
        let Some(first) = start.key() else {
            return Ok(());
        };
        let Some(duration) = self
            .duration(start, first)
            .filter(|d| *d >= chrono::Duration::zero())
        else {
            return Ok(());
        };
        let mut seen = std::collections::HashSet::new();
        let mut emit = |date: FeedDate, key: NaiveDateTime| -> Result<()> {
            let Some(end) = key.checked_add_signed(duration) else {
                return Ok(());
            };
            let start_time = date.display_time(key);
            let end_time = date.display_time(end);
            if !range.overlaps(start_time, end_time)
                || self.exclusions.contains(&key)
                || (self.recurrence_id.is_none() && overrides.contains(&(self.uid.as_str(), key)))
                || !seen.insert(key)
            {
                return Ok(());
            }
            // A long description can otherwise be cloned thousands of times from a small feed.
            let size = 256
                + self.uid.len()
                + self.title.len()
                + source.name.len()
                + self.notes.as_ref().map_or(0, String::len)
                + self.location.as_ref().map_or(0, String::len);
            *output_bytes = output_bytes
                .checked_sub(size)
                .ok_or("Слишком много событий для выбранного периода.")?;
            let uid = if self.uid.is_empty() {
                &self.title
            } else {
                &self.uid
            };
            let time = |dt: NaiveDateTime| {
                if date.all_day {
                    String::new()
                } else {
                    dt.format("%H:%M").to_string()
                }
            };
            items.push(CalendarEventItem {
                id: identifier(&[
                    &source.id,
                    uid,
                    &self.recurrence_id.unwrap_or(key).to_string(),
                ]),
                title: if self.title.is_empty() {
                    "Без названия".into()
                } else {
                    self.title.clone()
                },
                date: start_time.date().to_string(),
                start_time: time(start_time),
                end_time: time(end_time),
                start_at: date.instant(key),
                end_at: date.instant(end),
                end_date: date.all_day.then(|| end_time.date().to_string()),
                calendar_name: source.name.clone(),
                provider: Some(if source.kind == "google_ics" {
                    CalendarProvider::Google
                } else {
                    CalendarProvider::Ical
                }),
                calendar_color: None,
                source_title: None,
                conference_url: None,
                location: self.location.clone(),
                notes: self.notes.clone(),
                all_day: date.all_day,
            });
            Ok(())
        };
        emit(start, first)?;
        if let Some(rule) = self
            .rule
            .as_deref()
            .and_then(|value| recurrence::Rule::parse(value, start))
        {
            rule.visit(start, duration, range, budget, &mut emit)?;
        }
        for &date in &self.additions {
            if let Some(key) = date.key() {
                emit(date, key)?;
            }
        }
        Ok(())
    }
}

fn parse_feed(
    bytes: &[u8],
    source: &CalendarSource,
    range: Range,
) -> Result<Vec<CalendarEventItem>> {
    // RFC 5545 unfolding comes before UTF-8 decoding: some servers split a codepoint.
    let mut unfolded = Vec::with_capacity(bytes.len());
    for line in bytes.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some((b' ' | b'\t', rest)) = line.split_first() {
            unfolded.extend_from_slice(rest);
        } else {
            unfolded.push(b'\n');
            unfolded.extend_from_slice(line);
        }
    }
    let text = std::str::from_utf8(&unfolded).map_err(|_| "Файл календаря должен быть в UTF-8.")?;
    let mut stack: Vec<&str> = Vec::new();
    let mut current = None;
    let mut events = Vec::new();
    let mut valid_calendar = false;
    let invalid = "По этой ссылке не удалось прочитать календарь ICS.";
    for line in text
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}'))
        .filter(|l| !l.is_empty())
    {
        let component = |s: &str| {
            line.get(..s.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(s))
        };
        if component("BEGIN:") {
            let name = &line[6..];
            if name.eq_ignore_ascii_case("VEVENT")
                && stack
                    .last()
                    .is_some_and(|v| v.eq_ignore_ascii_case("VCALENDAR"))
            {
                current = Some(FeedEvent::default());
            }
            stack.push(name);
        } else if component("END:") {
            let name = &line[4..];
            if !stack.pop().is_some_and(|v| v.eq_ignore_ascii_case(name)) {
                return Err(invalid.into());
            }
            if name.eq_ignore_ascii_case("VEVENT") {
                if let Some(event) = current.take() {
                    events.push(event);
                }
            } else if name.eq_ignore_ascii_case("VCALENDAR") && stack.is_empty() {
                valid_calendar = true;
            }
        } else if stack
            .last()
            .is_some_and(|v| v.eq_ignore_ascii_case("VEVENT"))
        {
            if let Some(event) = current.as_mut() {
                event.property(line);
            }
        }
    }
    if !valid_calendar || !stack.is_empty() {
        return Err(invalid.into());
    }
    // Detached instances may precede the master or move into a different query window.
    let overrides = events
        .iter()
        .filter_map(|e| Some((e.uid.as_str(), e.recurrence_id?)))
        .collect();
    let mut items = Vec::new();
    let mut day_budget = 1_000_000;
    let mut output_bytes = 32 * 1024 * 1024;
    for event in &events {
        event.expand(
            source,
            range,
            &overrides,
            &mut day_budget,
            &mut output_bytes,
            &mut items,
        )?;
    }
    Ok(items)
}

fn feed_events(source: &CalendarSource, range: Range) -> Result<Vec<CalendarEventItem>> {
    let error = "Не удалось загрузить календарь. Проверьте ссылку и подключение.";
    let url = feed_url(source.url.as_deref().unwrap_or(""))?;
    let response = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| error)?
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| error)?;
    let mut bytes = Vec::new();
    response
        .take(MAX_FEED + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| error)?;
    if bytes.len() as u64 > MAX_FEED {
        return Err("Файл календаря больше 16 МБ.".into());
    }
    parse_feed(&bytes, source, range)
}

#[cfg(target_os = "macos")]
mod eventkit;

#[cfg(target_os = "macos")]
use eventkit::apple_events;

pub(super) fn start_observer(_app: tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    eventkit::start_observer(_app);
}

#[tauri::command]
pub(super) async fn list_apple_calendars() -> Result<Vec<AppleCalendarInfo>> {
    #[cfg(target_os = "macos")]
    return tauri::async_runtime::spawn_blocking(eventkit::calendars)
        .await
        .map_err(|_| "Не удалось прочитать список календарей.")?;
    #[cfg(not(target_os = "macos"))]
    Ok(Vec::new())
}

fn external_url(value: &str) -> Result<reqwest::Url> {
    let invalid = "Введите полную ссылку HTTPS.";
    let authority = value
        .strip_prefix("https://")
        .ok_or(invalid)?
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || value.contains('\\')
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(invalid.into());
    }
    let url = reqwest::Url::parse(value).map_err(|_| invalid)?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(invalid.into());
    }
    Ok(url)
}

#[tauri::command]
pub(super) async fn open_external_url(url: String) -> Result<()> {
    let url = external_url(&url)?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        #[cfg(target_os = "macos")]
        let opener = "/usr/bin/open";
        #[cfg(target_os = "linux")]
        let opener = "xdg-open";
        tauri::async_runtime::spawn_blocking(move || {
            let opened = std::process::Command::new(opener)
                .arg(url.as_str())
                .status()
                .is_ok_and(|status| status.success());
            if opened {
                Ok(())
            } else {
                Err("Не удалось открыть ссылку в браузере.".to_owned())
            }
        })
        .await
        .map_err(|_| "Не удалось открыть браузер.")?
    }
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            let opened = std::process::Command::new("rundll32.exe")
                .args(["url.dll,FileProtocolHandler", url.as_str()])
                .creation_flags(0x08000000)
                .spawn()
                .is_ok();
            if opened {
                Ok(())
            } else {
                Err("Не удалось открыть ссылку в браузере.".to_owned())
            }
        })
        .await
        .map_err(|_| "Не удалось открыть браузер.")?
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = url;
        Err("Открытие браузера недоступно на этой системе.".into())
    }
}

#[cfg(not(target_os = "macos"))]
fn apple_events(_: Range) -> Result<Vec<CalendarEventItem>> {
    // Synced vaults from macOS may contain an Apple Calendar entry; skip silently on other OSes.
    Ok(Vec::new())
}

#[derive(Serialize)]
pub(super) struct CalendarAgenda {
    events: Vec<CalendarEventItem>,
    warnings: Vec<String>,
}

fn duplicate_key(event: &CalendarEventItem) -> (String, String, bool, String) {
    let title = event
        .title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    (
        event.date.clone(),
        event.start_time.clone(),
        event.all_day,
        title,
    )
}

fn merge_apple(
    google: &[CalendarEventItem],
    apple: Vec<CalendarEventItem>,
) -> Vec<CalendarEventItem> {
    let google_keys: std::collections::HashSet<_> = google.iter().map(duplicate_key).collect();
    apple
        .into_iter()
        .filter(|item| !google_keys.contains(&duplicate_key(item)))
        .collect()
}

fn agenda(root: &Path, range: Range) -> Result<CalendarAgenda> {
    let mut warnings = Vec::new();
    let mut result = google::events(root, range, &mut warnings);
    let google_count = result.len();
    let mut counts = HashMap::new();
    let sources = match sources(root) {
        Ok(sources) => sources,
        Err(e) => {
            warnings.push(e);
            Vec::new()
        }
    };
    for source in sources.into_iter().filter(|s| s.enabled) {
        let items = match source.kind.as_str() {
            "apple" => apple_events(range),
            "google_ics" | "custom_ics" => feed_events(&source, range),
            _ => Err("Неизвестный источник календаря.".into()),
        };
        match items {
            Ok(events) => {
                counts.insert(source.id, events.len());
                if source.kind == "apple" {
                    let unique = merge_apple(&result[..google_count], events);
                    result.extend(unique);
                } else {
                    result.extend(events);
                }
            }
            Err(e) => warnings.push(format!("{} — {e}", source.name)),
        }
    }
    if !counts.is_empty() {
        if let Err(e) = update_sources(root, |items| {
            for item in items {
                if let Some(count) = counts.get(&item.id) {
                    item.event_count = *count;
                }
            }
        }) {
            warnings.push(e);
        }
    }
    result.sort_by(|a, b| {
        (&a.date, &a.start_time, &a.title, &a.id).cmp(&(&b.date, &b.start_time, &b.title, &b.id))
    });
    Ok(CalendarAgenda {
        events: result,
        warnings,
    })
}

fn events(root: &Path, range: Range) -> Result<Vec<CalendarEventItem>> {
    let agenda = agenda(root, range)?;
    if agenda.events.is_empty() && !agenda.warnings.is_empty() {
        return Err(agenda.warnings.join("\n"));
    }
    Ok(agenda.events)
}

#[tauri::command]
pub(super) async fn list_google_calendars(
    state: State<'_, Shared>,
    account_id: String,
) -> Result<Vec<google::GoogleCalendar>> {
    on_vault(state, move |root| google::calendars(root, &account_id)).await
}

#[tauri::command]
pub(super) async fn get_calendar_agenda(
    state: State<'_, Shared>,
    start_date: String,
    end_date: String,
) -> Result<CalendarAgenda> {
    let range = Range::new(&start_date, &end_date)?;
    on_vault(state, move |root| agenda(root, range)).await
}

#[tauri::command]
pub(super) async fn get_calendar_events(
    state: State<'_, Shared>,
    start_date: String,
    end_date: String,
) -> Result<Vec<CalendarEventItem>> {
    let range = Range::new(&start_date, &end_date)?;
    on_vault(state, move |root| events(root, range)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, thread};

    #[test]
    fn browser_opener_requires_an_absolute_https_url() {
        let settings = "https://calendar.google.com/calendar/u/0/r/settings";
        assert_eq!(external_url(settings).unwrap().as_str(), settings);
        for invalid in [
            "http://example.test",
            "file:///tmp/test",
            "javascript:alert(1)",
            "--args",
            "https:example.test",
            "https:///example.test",
            "https://",
            "https://user@example.test",
            "https://example.test/\n--args",
            "https://example.test\\path",
        ] {
            assert!(external_url(invalid).is_err());
        }
    }

    fn source() -> CalendarSource {
        CalendarSource {
            id: "fixture".into(),
            kind: "custom_ics".into(),
            name: "Работа".into(),
            enabled: true,
            url: None,
            event_count: 0,
        }
    }

    #[test]
    fn accepts_public_google_group_ids_and_rejects_path_and_address_injection() {
        let id = "team_1@group.calendar.google.com";
        let url = feed_url(id).unwrap();
        assert_eq!(
            url.as_str(),
            format!("https://calendar.google.com/calendar/ical/{id}/public/basic.ics")
        );
        for invalid in [
            "team/../../other@group.calendar.google.com",
            "team?secret@group.calendar.google.com",
            "team%2Ftest@group.calendar.google.com",
            "@group.calendar.google.com",
            "me@example.test",
        ] {
            assert!(feed_url(invalid).is_err());
        }
        let secret = "https://calendar.google.com/calendar/ical/team/private-fixture/basic.ics";
        assert_eq!(feed_url(secret).unwrap().as_str(), secret);
    }

    #[test]
    fn deduplicates_apple_against_google_only_and_keeps_other_meetings() {
        let range = Range::new("2026-12-11", "2026-12-11").unwrap();
        let items = parse_feed(b"BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261211T123000\nSUMMARY:Weekly sync\nEND:VEVENT\nEND:VCALENDAR", &source(), range).unwrap();
        let mut synced = items[0].clone();
        synced.title = "  WEEKLY   Sync ".into();
        let mut other = synced.clone();
        other.start_time = "13:00".into();
        let remaining = merge_apple(&items, vec![synced.clone(), other, synced.clone()]);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].start_time, "13:00");
        assert_eq!(merge_apple(&[], vec![synced.clone(), synced]).len(), 2);
    }

    #[test]
    fn all_day_timed_overlap_and_exclusive_end() {
        let ics = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;VALUE=DATE:20261210\r\nDTEND;VALUE=DATE:20261212\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nDTSTART:20261210T210000\r\nDTEND:20261211T000000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261211T000000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:d\r\nDTSTART:20261212T000000\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let range = Range::new("2026-12-11", "2026-12-11").unwrap();
        let items = parse_feed(ics, &source(), range).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].all_day);
        assert!(items[0].start_time.is_empty());
        assert_eq!(items[0].date, "2026-12-10");
        assert_eq!(items[0].provider, Some(CalendarProvider::Ical));
        assert_eq!(items[0].end_date.as_deref(), Some("2026-12-12"));
        assert!(items[0].start_at.is_none() && items[0].end_at.is_none());
        assert!(!items[1].all_day);
        assert_eq!(items[1].end_time, "00:00");
        assert!(items[1].start_at.is_some());
        assert_eq!(items[1].start_at, items[1].end_at);
        assert_ne!(items[0].id, items[1].id);
        assert!(Range::new("2026-12-11", "2026-12-10").is_err());
    }

    #[test]
    fn unfolds_utf8_decodes_text_and_ignores_nested_alarms() {
        let mut ics = b"BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261211T120000\nDTEND:20261211T123000\nSUMMARY:".to_vec();
        let utf = "Созвон".as_bytes();
        ics.extend_from_slice(&utf[..1]);
        ics.extend_from_slice(b"\r\n ");
        ics.extend_from_slice(&utf[1..]);
        ics.extend_from_slice("\nDESCRIPTION;ALTREP=\"cid:notes\":Раз\\nДва\nLOCATION:Зал\\, 2\nBEGIN:VALARM\nDESCRIPTION:Другой текст\nEND:VALARM\nEND:VEVENT\nEND:VCALENDAR".as_bytes());
        let item = parse_feed(
            &ics,
            &source(),
            Range::new("2026-12-11", "2026-12-11").unwrap(),
        )
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(item.title, "Созвон");
        assert_eq!(item.notes.as_deref(), Some("Раз\nДва"));
        assert_eq!(item.location.as_deref(), Some("Зал, 2"));
        assert_eq!(item.start_time, "12:00");
        assert_eq!(item.end_time, "12:30");
        assert_eq!(item.calendar_name, "Работа");
        let wire = serde_json::to_value(item).unwrap();
        assert_eq!(wire["allDay"], false);
        assert_eq!(wire["startTime"], "12:00");
    }

    #[test]
    fn utc_and_iana_zones_are_converted_to_local_time() {
        let utc = Utc
            .with_ymd_and_hms(2026, 12, 11, 5, 45, 0)
            .unwrap()
            .with_timezone(&Local)
            .naive_local();
        let local = |date: FeedDate| Some(date.display_time(date.key()?));
        assert_eq!(
            FeedDate::parse("20261211T054500Z", None).and_then(local),
            Some(utc)
        );
        assert_eq!(
            FeedDate::parse("20261210T214500", Some("America/Los_Angeles")).and_then(local),
            Some(utc)
        );
    }

    fn recurring(properties: &str, from: &str, until: &str) -> Vec<CalendarEventItem> {
        let text = format!(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:series\n{properties}\nEND:VEVENT\nEND:VCALENDAR"
        );
        parse_feed(text.as_bytes(), &source(), Range::new(from, until).unwrap()).unwrap()
    }

    fn dates(items: &[CalendarEventItem]) -> Vec<&str> {
        items.iter().map(|item| item.date.as_str()).collect()
    }

    #[test]
    fn expands_weekly_interval_count_and_inclusive_until() {
        let series =
            "DTSTART;VALUE=DATE:20260105\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=4";
        let all = recurring(series, "2026-01-01", "2026-02-28");
        assert_eq!(
            dates(&all),
            ["2026-01-05", "2026-01-07", "2026-01-19", "2026-01-21"]
        );
        let one = recurring(series, "2026-01-19", "2026-01-19");
        assert_eq!(one[0].id, all[2].id);
        assert_ne!(all[0].id, all[1].id);
        let until = recurring(
            "DTSTART;VALUE=DATE:20260101\nRRULE:FREQ=DAILY;INTERVAL=3;UNTIL=20260107",
            "2026-01-01",
            "2026-01-31",
        );
        assert_eq!(dates(&until), ["2026-01-01", "2026-01-04", "2026-01-07"]);
    }

    #[test]
    fn old_open_ended_series_keeps_overnight_occurrences_and_deduplicates_rdates() {
        let items = recurring("DTSTART:19000101T230000\nDTEND:19000102T010000\nRRULE:FREQ=DAILY\nRDATE:20260302T230000,20260302T120000", "2026-03-02", "2026-03-02");
        assert_eq!(dates(&items), ["2026-03-01", "2026-03-02", "2026-03-02"]);
        assert_eq!(items[0].end_time, "01:00");
        let at = |value: &Option<String>| {
            chrono::DateTime::parse_from_rfc3339(value.as_deref().unwrap()).unwrap()
        };
        assert_eq!(
            at(&items[0].end_at) - at(&items[0].start_at),
            chrono::Duration::hours(2)
        );
        assert_eq!(items[2].start_time, "12:00");
    }

    #[test]
    fn utc_until_includes_last_zoned_occurrence_across_dst() {
        let items = recurring("DTSTART;TZID=America/New_York:20260301T090000\nRRULE:FREQ=WEEKLY;UNTIL=20260315T130000Z", "2026-02-28", "2026-03-31");
        assert_eq!(items.len(), 3);
        for (item, (day, hour)) in items.iter().zip([(1, 14), (8, 13), (15, 13)]) {
            let expected = Utc
                .with_ymd_and_hms(2026, 3, day, hour, 0, 0)
                .unwrap()
                .with_timezone(&Local);
            assert_eq!(item.start_time, expected.format("%H:%M").to_string());
            assert_eq!(item.date, expected.date_naive().to_string());
        }
    }

    #[test]
    fn monthly_and_yearly_rules_skip_invalid_dates_before_counting() {
        let months = recurring(
            "DTSTART:20260131T120000\nRRULE:FREQ=MONTHLY;COUNT=3",
            "2026-01-01",
            "2026-06-01",
        );
        assert_eq!(dates(&months), ["2026-01-31", "2026-03-31", "2026-05-31"]);
        let years = recurring(
            "DTSTART;VALUE=DATE:20200229\nRRULE:FREQ=YEARLY;COUNT=3",
            "2023-01-01",
            "2032-12-31",
        );
        assert_eq!(dates(&years), ["2024-02-29", "2028-02-29"]);
        let last = recurring(
            "DTSTART:20260130T120000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;COUNT=3",
            "2026-02-01",
            "2026-03-31",
        );
        assert_eq!(dates(&last), ["2026-02-27", "2026-03-27"]);
    }

    #[test]
    fn recurring_zoned_time_skips_dst_gap_without_using_up_count() {
        let items = recurring("DTSTART;TZID=America/New_York:20260307T023000\nDTEND;TZID=America/New_York:20260307T033000\nRRULE:FREQ=DAILY;COUNT=3", "2026-03-06", "2026-03-12");
        let expected = [(7, 7), (9, 6), (10, 6)];
        assert_eq!(items.len(), expected.len());
        for (item, (day, hour)) in items.iter().zip(expected) {
            let start = Utc.with_ymd_and_hms(2026, 3, day, hour, 30, 0).unwrap();
            assert_eq!(
                item.start_time,
                start.with_timezone(&Local).format("%H:%M").to_string()
            );
            assert_eq!(
                item.date,
                start.with_timezone(&Local).date_naive().to_string()
            );
            assert_eq!(
                item.end_time,
                (start + chrono::Duration::hours(1))
                    .with_timezone(&Local)
                    .format("%H:%M")
                    .to_string()
            );
        }
    }

    #[test]
    fn exclusions_moves_and_cancellations_apply_in_any_feed_order() {
        let base = "DTSTART:20260101T100000\nRRULE:FREQ=DAILY;COUNT=5";
        let original = recurring(base, "2026-01-03", "2026-01-03");
        let properties = format!("RECURRENCE-ID:20260103T100000\nDTSTART:20260201T110000\nSUMMARY:Moved\nEND:VEVENT\nBEGIN:VEVENT\nUID:series\n{base}\nEXDATE:20260102T100000,20260104T100000\nEND:VEVENT\nBEGIN:VEVENT\nUID:series\nRECURRENCE-ID:20260105T100000\nSTATUS:CANCELLED");
        let january = recurring(&properties, "2026-01-01", "2026-01-31");
        assert_eq!(dates(&january), ["2026-01-01"]);
        let moved = recurring(&properties, "2026-02-01", "2026-02-01");
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].title, "Moved");
        assert_eq!(moved[0].id, original[0].id);
    }

    #[test]
    fn concurrent_connections_and_retry_preserve_other_sources() {
        let dir = tempfile::tempdir().unwrap();
        thread::scope(|scope| {
            for n in 0..5 {
                let root = dir.path();
                scope.spawn(move || {
                    connect(
                        root,
                        "custom_ics".into(),
                        format!("Календарь {n}"),
                        Some(format!("https://example.test/{n}")),
                    )
                    .unwrap();
                });
            }
        });
        let values = connect(
            dir.path(),
            "custom_ics".into(),
            "Обновлённый".into(),
            Some("https://example.test/2".into()),
        )
        .unwrap();
        assert_eq!(values.len(), 5);
        let json: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join(cloud::CALENDARS)).unwrap()).unwrap();
        assert_eq!(json[0]["eventCount"], 0);
        let id = values
            .iter()
            .find(|s| s.name == "Обновлённый")
            .unwrap()
            .id
            .clone();
        update_sources(dir.path(), |items| items.retain(|s| s.id != id)).unwrap();
        assert_eq!(sources(dir.path()).unwrap().len(), 4);
        assert!(connect(
            dir.path(),
            "custom_ics".into(),
            "Файл".into(),
            Some("file:///tmp/feed".into())
        )
        .is_err());
        assert_eq!(
            feed_url("webcal://example.test/feed").unwrap().as_str(),
            "https://example.test/feed"
        );
    }

    #[test]
    fn http_source_count_and_events_survive_new_read() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/test.ics", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let count = stream.read(&mut request).unwrap();
            assert!(request[..count].starts_with(b"GET /test.ics "));
            let body = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261211\r\nSUMMARY:Встреча\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        connect(dir.path(), "google_ics".into(), "Google".into(), Some(url)).unwrap();
        update_sources(dir.path(), |items| {
            let mut broken = items[0].clone();
            broken.id = "broken".into();
            broken.name = "Other feed".into();
            broken.url = Some("bad-url".into());
            items.push(broken);
        })
        .unwrap();
        let result = agenda(dir.path(), Range::new("2026-12-11", "2026-12-11").unwrap()).unwrap();
        server.join().unwrap();
        assert_eq!(result.events[0].title, "Встреча");
        assert_eq!(result.events[0].provider, Some(CalendarProvider::Google));
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].contains("Other feed"));
        assert_eq!(sources(dir.path()).unwrap()[0].event_count, 1);
    }
}
