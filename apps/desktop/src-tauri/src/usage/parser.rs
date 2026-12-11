//! Read just the accounting fields from local JSONL. Conversation text, tool arguments,
//! and tool output never enter the report or its on-disk cache.
use chrono::{DateTime, FixedOffset, Local};
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, BufRead};

/// Input, cached input, cache write and output are disjoint. Output includes reasoning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TokenUsage {
    pub input: u64,
    pub cached_input: u64,
    pub cache_write: u64,
    /// Subset of cache_write using the one-hour retention rate.
    #[serde(default)]
    pub long_cache_write: u64,
    pub output: u64,
}

impl TokenUsage {
    fn max_assign(&mut self, newer: Self) {
        self.input = self.input.max(newer.input);
        self.cached_input = self.cached_input.max(newer.cached_input);
        self.cache_write = self.cache_write.max(newer.cache_write);
        self.long_cache_write = self.long_cache_write.max(newer.long_cache_write);
        self.output = self.output.max(newer.output);
    }

    fn accumulate(&mut self, extra: Self) {
        self.input = self.input.saturating_add(extra.input);
        self.cached_input = self.cached_input.saturating_add(extra.cached_input);
        self.cache_write = self.cache_write.saturating_add(extra.cache_write);
        self.long_cache_write = self.long_cache_write.saturating_add(extra.long_cache_write);
        self.output = self.output.saturating_add(extra.output);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct QuotaWindow {
    pub used_percent: f64,
    pub resets_at: Option<i64>,
    pub window_minutes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct QuotaSnapshot {
    /// Observation time in Unix milliseconds. Window reset times are Unix seconds.
    pub timestamp: i64,
    pub primary: Option<QuotaWindow>,
    pub secondary: Option<QuotaWindow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct ClaudeMessage {
    pub day: String,
    pub model: String,
    pub usage: TokenUsage,
}

type Buckets = BTreeMap<(String, String), TokenUsage>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct ParsedSession {
    #[serde(with = "bucket_rows")]
    pub buckets: Buckets,
    /// Kept separate because Google selects the Pro price per request, before aggregation.
    #[serde(
        default,
        with = "bucket_rows",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub long_prompt_buckets: Buckets,
    /// Claude aggregates above and below include each assistant ID once per file.
    /// Merge claude_messages across files before computing provider-wide totals.
    #[serde(default)]
    pub claude_messages: BTreeMap<String, ClaudeMessage>,
    pub started: Option<String>,
    pub messages_by_day: BTreeMap<String, (u64, u64)>,
    pub user_messages: u64,
    pub assistant_messages: u64,
    pub quota: Option<QuotaSnapshot>,
}

// JSON object keys cannot be tuples. Keep the cache representation compact.
mod bucket_rows {
    use super::{Buckets, TokenUsage};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(buckets: &Buckets, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(buckets.iter())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Buckets, D::Error> {
        Ok(Vec::<((String, String), TokenUsage)>::deserialize(d)?
            .into_iter()
            .collect())
    }
}

impl ParsedSession {
    fn activity(&mut self, day: &str) {
        if self.started.as_deref().is_none_or(|first| day < first) {
            self.started = Some(day.to_owned());
        }
    }

    fn message(&mut self, day: String, role: &str) {
        let count = self.messages_by_day.entry(day).or_default();
        match role {
            "user" => {
                count.0 += 1;
                self.user_messages += 1;
            }
            "assistant" => {
                count.1 += 1;
                self.assistant_messages += 1;
            }
            _ => {}
        }
    }

    fn record_quota(&mut self, quota: QuotaSnapshot) {
        if (quota.primary.is_some() || quota.secondary.is_some())
            && self
                .quota
                .as_ref()
                .is_none_or(|q| q.timestamp <= quota.timestamp)
        {
            self.quota = Some(quota);
        }
    }
}

fn parse_time(time: Option<&str>) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(time?).ok()
}

fn day(time: DateTime<FixedOffset>) -> String {
    time.with_timezone(&Local).date_naive().to_string()
}

// Common high-volume records start with an unambiguous, compact, top-level type.
// Consume those straight from BufRead, including multi-megabyte request blobs.
// Other key orders and pretty spacing go through normal serde deserialization.
fn for_rows<R: BufRead>(
    mut reader: R,
    relevant_type: impl Fn(&[u8]) -> bool,
    mut consume: impl FnMut(&[u8]),
) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        let prefix = reader.fill_buf()?;
        if prefix.is_empty() {
            return Ok(());
        }
        let first_type = prefix.strip_prefix(br#"{"type":""#).and_then(|rest| {
            let end = rest.iter().take(64).position(|&b| b == b'"')?;
            Some(&rest[..end])
        });
        if first_type.is_some_and(|kind| !relevant_type(kind)) {
            reader.skip_until(b'\n')?;
        } else {
            line.clear();
            reader.read_until(b'\n', &mut line)?;
            consume(&line);
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CodexUsage {
    total_tokens: Option<u64>,
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_input_tokens: u64,
    output_tokens: u64,
}

impl CodexUsage {
    /// Each event is a repeated snapshot for the entire session, including previous turns.
    fn delta(&mut self, next: Self) -> TokenUsage {
        fn advance(previous: &mut u64, next: u64) -> u64 {
            let delta = next.saturating_sub(*previous);
            *previous = next;
            delta
        }
        let io = next.input_tokens.saturating_add(next.output_tokens);
        let total = next.total_tokens.unwrap_or(io);
        let new_tokens = total.saturating_sub(self.total_tokens.unwrap_or(0));
        if new_tokens == 0 {
            return TokenUsage::default();
        }
        self.total_tokens = Some(total);
        // Some providers report cache writes within input, others separately. The
        // cumulative total determines how much is additional to input + output.
        let extra_write = total.saturating_sub(io).min(next.cache_write_input_tokens);
        let input = advance(
            &mut self.input_tokens,
            next.input_tokens.saturating_add(extra_write),
        );
        let output = advance(&mut self.output_tokens, next.output_tokens).min(new_tokens);
        // After a rollback, component counters can change mix. Never allocate more
        // than the net growth of the session's cumulative high-water mark.
        let input = input.min(new_tokens - output);
        let cached_input =
            advance(&mut self.cached_input_tokens, next.cached_input_tokens).min(input);
        let cache_write = advance(
            &mut self.cache_write_input_tokens,
            next.cache_write_input_tokens,
        )
        .min(input - cached_input);
        TokenUsage {
            input: input - cached_input - cache_write,
            cached_input,
            cache_write,
            long_cache_write: 0,
            output,
        }
    }
}

#[derive(Deserialize)]
struct CodexInfo {
    total_token_usage: Option<CodexUsage>,
}

#[derive(Deserialize)]
struct CodexPayload<'a> {
    timestamp: Option<&'a str>,
    #[serde(rename = "type")]
    kind: Option<&'a str>,
    role: Option<&'a str>,
    model: Option<&'a str>,
    info: Option<CodexInfo>,
    rate_limits: Option<Value>,
}

#[derive(Deserialize)]
struct CodexRow<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    timestamp: Option<&'a str>,
    #[serde(borrow)]
    payload: CodexPayload<'a>,
}

pub(super) fn parse_codex<R: BufRead>(reader: R) -> io::Result<ParsedSession> {
    let mut result = ParsedSession::default();
    let mut model = String::from("unknown");
    let mut previous = CodexUsage::default();
    for_rows(
        reader,
        |kind| {
            matches!(
                kind,
                b"turn_context" | b"event_msg" | b"response_item" | b"session_meta"
            )
        },
        |line| {
            let Ok(row) = serde_json::from_slice::<CodexRow>(line) else {
                return;
            };
            let p = row.payload;
            if row.kind == "turn_context" || (row.kind == "session_meta" && model == "unknown") {
                if let Some(name) = p.model.filter(|name| !name.is_empty()) {
                    model.clear();
                    model.push_str(name);
                }
            }
            let message = row.kind == "response_item"
                && p.kind == Some("message")
                && matches!(p.role, Some("user" | "assistant"));
            let token_event = row.kind == "event_msg" && p.kind == Some("token_count");
            if !(message || token_event || row.kind == "session_meta" || row.kind == "turn_context")
            {
                return;
            }
            let time = if row.kind == "session_meta" {
                // The envelope may be dated at resume/import; metadata carries the actual start.
                parse_time(p.timestamp).or_else(|| parse_time(row.timestamp))
            } else {
                parse_time(row.timestamp).or_else(|| parse_time(p.timestamp))
            };
            let Some(time) = time else { return };
            let day = day(time);
            result.activity(&day);
            if message {
                result.message(day, p.role.unwrap_or_default());
            } else if token_event {
                if let Some(limits) = p.rate_limits.filter(|limits| {
                    // Older logs omit the ID. Newer logs also report model-specific buckets.
                    let id = limits.get("limit_id").or_else(|| limits.get("limitId"));
                    id.is_none_or(|v| v.is_null() || v.as_str() == Some("codex"))
                }) {
                    result.record_quota(quota_windows(&limits, time.timestamp_millis()));
                }
                if let Some(total) = p.info.and_then(|info| info.total_token_usage) {
                    let delta = previous.delta(total);
                    if delta != TokenUsage::default() {
                        result
                            .buckets
                            .entry((day, model.clone()))
                            .or_default()
                            .accumulate(delta);
                    }
                }
            }
        },
    )?;
    Ok(result)
}

fn gemini_message(
    session: &mut ParsedSession,
    time: Option<DateTime<FixedOffset>>,
    role: &str,
    model: Option<&str>,
    usage: TokenUsage,
) {
    let Some(date) = time.map(day) else {
        return;
    };
    session.activity(&date);
    session.message(date.clone(), role);
    if role == "assistant" && usage != TokenUsage::default() {
        let model = model.filter(|name| !name.is_empty()).unwrap_or("unknown");
        let buckets = if usage.input.saturating_add(usage.cached_input) > 200_000 {
            &mut session.long_prompt_buckets
        } else {
            &mut session.buckets
        };
        buckets
            .entry((date, model.to_owned()))
            .or_default()
            .accumulate(usage);
    }
}

#[derive(Deserialize)]
struct PlannerRow<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    created_at: Option<&'a str>,
    model: Option<&'a str>,
    input_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

pub(super) fn parse_antigravity<R: BufRead>(reader: R) -> io::Result<ParsedSession> {
    let mut session = ParsedSession::default();
    for_rows(
        reader,
        |kind| matches!(kind, b"USER_INPUT" | b"PLANNER_RESPONSE"),
        |line| {
            let Ok(row) = serde_json::from_slice::<PlannerRow>(line) else {
                return;
            };
            let role = match row.kind {
                "USER_INPUT" => "user",
                "PLANNER_RESPONSE" => "assistant",
                _ => return,
            };
            // Antigravity reports uncached input and cache reads as disjoint counters.
            let usage = TokenUsage {
                input: row.input_tokens.unwrap_or_default(),
                cached_input: row.cache_read_tokens.unwrap_or_default(),
                output: row.output_tokens.unwrap_or_default(),
                ..Default::default()
            };
            gemini_message(
                &mut session,
                parse_time(row.created_at),
                role,
                row.model,
                usage,
            );
        },
    )?;
    Ok(session)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct GeminiCliTokens {
    input: u64,
    cached: u64,
    output: u64,
    thoughts: u64,
    tool: u64,
}

// Gemini stores tool output under the user role. Keep just the classification,
// including when a function response has an adjacent text part.
fn gemini_tool_result<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let content = Value::deserialize(d)?;
    Ok(content
        .as_array()
        .is_some_and(|parts| parts.iter().any(|part| !part["functionResponse"].is_null())))
}

#[derive(Deserialize)]
struct GeminiCliMessage {
    #[serde(rename = "content", default, deserialize_with = "gemini_tool_result")]
    tool_result: bool,
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    model: Option<String>,
    tokens: Option<GeminiCliTokens>,
}

#[derive(Deserialize)]
struct GeminiCliSession {
    #[serde(rename = "startTime")]
    start: Option<String>,
    messages: Vec<GeminiCliMessage>,
}

pub(super) fn parse_gemini_cli<R: BufRead>(reader: R) -> io::Result<ParsedSession> {
    let chat: GeminiCliSession = serde_json::from_reader(reader)?;
    Ok(gemini_cli_usage(chat.start.as_deref(), chat.messages))
}

pub(super) fn parse_gemini_cli_jsonl<R: BufRead>(reader: R) -> io::Result<ParsedSession> {
    let mut start = None;
    let mut calls = BTreeMap::<String, GeminiCliMessage>::new();
    // A rewind or removal changes the visible chat, but does not refund billed usage.
    // Keep only accounting fields and replace a call's snapshot when the CLI re-emits its ID.
    let mut observe = |record: &Value| {
        let Some(id) = record.get("id").and_then(Value::as_str) else {
            return;
        };
        let Ok(mut message) = GeminiCliMessage::deserialize(record) else {
            return;
        };
        if !matches!(message.kind.as_str(), "user" | "gemini") {
            return;
        }
        if let Some(previous) = calls.get_mut(id) {
            message.tokens = message.tokens.or_else(|| previous.tokens.take());
            message.model = message.model.or_else(|| previous.model.take());
            message.timestamp = message.timestamp.or_else(|| previous.timestamp.take());
            *previous = message;
        } else {
            calls.insert(id.to_owned(), message);
        }
    };
    for_rows(
        reader,
        |kind| matches!(kind, b"user" | b"gemini"),
        |line| {
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                return;
            };
            if record.get("id").is_some() {
                observe(&record);
            } else {
                let metadata = record.get("$set").unwrap_or(&record);
                if let Some(date) = metadata.get("startTime").and_then(Value::as_str) {
                    start = Some(date.to_owned());
                }
                if let Some(messages) = metadata.get("messages").and_then(Value::as_array) {
                    for message in messages {
                        observe(message);
                    }
                }
            }
        },
    )?;
    Ok(gemini_cli_usage(start.as_deref(), calls.into_values()))
}

fn gemini_cli_usage(
    start: Option<&str>,
    messages: impl IntoIterator<Item = GeminiCliMessage>,
) -> ParsedSession {
    let mut session = ParsedSession::default();
    let start = parse_time(start);
    if let Some(start) = start {
        session.activity(&day(start));
    }
    for message in messages {
        let role = match message.kind.as_str() {
            "user" if !message.tool_result => "user",
            "gemini" => "assistant",
            _ => continue,
        };
        let t = message.tokens.unwrap_or_default();
        // Gemini CLI input includes cached prompt tokens. Tool-use prompt tokens
        // and thinking tokens are separate from prompt and candidate counts.
        let cached_input = t.cached.min(t.input);
        let usage = TokenUsage {
            input: (t.input - cached_input).saturating_add(t.tool),
            cached_input,
            output: t.output.saturating_add(t.thoughts),
            ..Default::default()
        };
        gemini_message(
            &mut session,
            parse_time(message.timestamp.as_deref()).or(start),
            role,
            message.model.as_deref(),
            usage,
        );
    }
    session
}

fn quota_window(v: &Value, minutes: Option<u64>) -> Option<QuotaWindow> {
    let used = ["used_percent", "used_percentage", "utilization"]
        .iter()
        .find_map(|k| v.get(k)?.as_f64())?;
    if !used.is_finite() || used < 0.0 {
        return None;
    }
    let reset = v.get("resets_at").or_else(|| v.get("resetsAt"));
    Some(QuotaWindow {
        used_percent: used,
        resets_at: reset.and_then(|v| {
            v.as_i64()
                .or_else(|| parse_time(v.as_str()).map(|t| t.timestamp()))
        }),
        window_minutes: v.get("window_minutes").and_then(Value::as_u64).or(minutes),
    })
}

fn quota_windows(limits: &Value, timestamp: i64) -> QuotaSnapshot {
    QuotaSnapshot {
        timestamp,
        primary: limits
            .get("primary")
            .and_then(|v| quota_window(v, None))
            .or_else(|| quota_window(&limits["five_hour"], Some(300))),
        secondary: limits
            .get("secondary")
            .and_then(|v| quota_window(v, None))
            .or_else(|| quota_window(&limits["seven_day"], Some(10080))),
    }
}

// Only the user content's shape matters. Skip all text, images and tool results.
#[derive(Default)]
struct HumanContent(bool);

impl<'de> Deserialize<'de> for HumanContent {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Shape;
        impl<'de> Visitor<'de> for Shape {
            type Value = HumanContent;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("message content as a string or block array")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<HumanContent, E> {
                Ok(HumanContent(!v.is_empty()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<HumanContent, A::Error> {
                #[derive(Deserialize)]
                struct Block<'a> {
                    #[serde(rename = "type")]
                    kind: Option<&'a str>,
                }
                while let Some(block) = seq.next_element::<Block>()? {
                    if block.kind.is_some_and(|kind| kind != "tool_result") {
                        while seq.next_element::<IgnoredAny>()?.is_some() {}
                        return Ok(HumanContent(true));
                    }
                }
                Ok(HumanContent(false))
            }
        }
        d.deserialize_any(Shape)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CacheCreation {
    ephemeral_1h_input_tokens: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ClaudeUsage {
    cache_creation: Option<CacheCreation>,
    input_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    output_tokens: u64,
}

impl From<ClaudeUsage> for TokenUsage {
    fn from(v: ClaudeUsage) -> Self {
        Self {
            input: v.input_tokens,
            cached_input: v.cache_read_input_tokens,
            cache_write: v.cache_creation_input_tokens,
            long_cache_write: v
                .cache_creation
                .map_or(0, |c| c.ephemeral_1h_input_tokens)
                .min(v.cache_creation_input_tokens),
            output: v.output_tokens,
        }
    }
}

#[derive(Deserialize)]
struct ClaudePayload<'a> {
    id: Option<&'a str>,
    model: Option<&'a str>,
    content: Option<HumanContent>,
    usage: Option<ClaudeUsage>,
}

#[derive(Deserialize)]
struct ClaudeRow<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    timestamp: Option<&'a str>,
    #[serde(borrow)]
    message: Option<ClaudePayload<'a>>,
    #[serde(default, rename = "isApiErrorMessage")]
    api_error: bool,
    #[serde(default, rename = "isSynthetic")]
    synthetic: bool,
    #[serde(alias = "rateLimits")]
    rate_limits: Option<Value>,
    #[serde(alias = "rateLimitInfo")]
    rate_limit_info: Option<Value>,
}

pub(super) fn parse_claude<R: BufRead>(reader: R) -> io::Result<ParsedSession> {
    let mut result = ParsedSession::default();
    // Claude SDK rate_limit_event can carry one window at a time.
    let mut sdk_windows = BTreeMap::<u64, (i64, QuotaWindow)>::new();
    for_rows(
        reader,
        |kind| {
            matches!(
                kind,
                b"assistant" | b"user" | b"rate_limit_event" | b"rate_limits" | b"system"
            )
        },
        |line| {
            let Ok(row) = serde_json::from_slice::<ClaudeRow>(line) else {
                return;
            };
            let Some(time) = parse_time(row.timestamp) else {
                return;
            };
            if let Some(limits) = row.rate_limits.as_ref() {
                result.record_quota(quota_windows(limits, time.timestamp_millis()));
            }
            if let Some(info) = row.rate_limit_info.as_ref() {
                let minutes = match info["rateLimitType"].as_str() {
                    Some("five_hour") => Some(300),
                    Some("seven_day") => Some(10080),
                    _ => None,
                };
                if let Some((minutes, mut window)) =
                    minutes.and_then(|m| Some((m, quota_window(info, Some(m))?)))
                {
                    // SDK events express utilization as a fraction; status-line windows use percent.
                    if info.get("utilization").is_some()
                        && info.get("used_percent").is_none()
                        && info.get("used_percentage").is_none()
                    {
                        window.used_percent *= 100.0;
                    }
                    if sdk_windows
                        .get(&minutes)
                        .is_none_or(|(at, _)| *at <= time.timestamp_millis())
                    {
                        sdk_windows.insert(minutes, (time.timestamp_millis(), window));
                        result.record_quota(QuotaSnapshot {
                            timestamp: sdk_windows
                                .values()
                                .map(|(at, _)| *at)
                                .max()
                                .unwrap_or(time.timestamp_millis()),
                            primary: sdk_windows.get(&300).map(|(_, w)| w.clone()),
                            secondary: sdk_windows.get(&10080).map(|(_, w)| w.clone()),
                        });
                    }
                }
            }
            let Some(message) = row.message else { return };
            if row.api_error || row.synthetic {
                return;
            }
            match row.kind {
                "user" if message.content.is_some_and(|content| content.0) => {
                    let day = day(time);
                    result.activity(&day);
                    result.message(day, "user");
                }
                "assistant" => {
                    let model = message.model.unwrap_or("unknown");
                    let Some(id) = message.id.filter(|id| !id.is_empty()) else {
                        return;
                    };
                    if matches!(model, "<synthetic>" | "synthetic") {
                        return;
                    }
                    let usage = message.usage.map(TokenUsage::from).unwrap_or_default();
                    if usage == TokenUsage::default() {
                        return;
                    }
                    let day = day(time);
                    result.activity(&day);
                    if let Some(prior) = result.claude_messages.get_mut(id) {
                        prior.usage.max_assign(usage);
                    } else {
                        result.claude_messages.insert(
                            id.to_owned(),
                            ClaudeMessage {
                                day,
                                model: model.to_owned(),
                                usage,
                            },
                        );
                    }
                }
                _ => {}
            }
        },
    )?;
    for msg in result.claude_messages.values() {
        result
            .buckets
            .entry((msg.day.clone(), msg.model.clone()))
            .or_default()
            .accumulate(msg.usage);
        result.messages_by_day.entry(msg.day.clone()).or_default().1 += 1;
    }
    result.assistant_messages = result.claude_messages.len() as u64;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufReader, Cursor};

    fn reader(rows: Vec<Value>) -> impl BufRead {
        let lines = rows
            .into_iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        BufReader::with_capacity(17, Cursor::new(lines.into_bytes()))
    }

    const T1: &str = "2025-03-01T12:00:00Z";
    const T2: &str = "2025-03-05T12:00:00Z";

    #[test]
    fn gemini_cli_uses_session_start_when_messages_have_no_timestamp() {
        let chat = json!({
            "sessionId": "gemini-cli", "startTime": T1,
            "messages": [
                {"type": "user", "content": "hello"},
                {"type": "user", "content": [{"text": "tool text"}, {"functionResponse":{"response":{"result":"ok"}}}]},
                {"type": "gemini", "model": "gemini-2.5-pro",
                 "tokens": {"input": 100, "cached": 60, "output": 20, "thoughts": 5, "total": 125}}
            ]
        });
        let session = parse_gemini_cli(Cursor::new(chat.to_string())).unwrap();
        let date = day(parse_time(Some(T1)).unwrap());
        assert_eq!(session.messages_by_day[&date], (1, 1));
        assert_eq!(
            session.buckets[&(date, "gemini-2.5-pro".into())],
            TokenUsage {
                input: 40,
                cached_input: 60,
                output: 25,
                ..Default::default()
            }
        );
    }

    #[test]
    fn codex_cumulative_high_water_survives_model_change_and_repeated_snapshots() {
        let context =
            |t, model| json!({"type":"turn_context","timestamp":t,"payload":{"model":model}});
        let count = |t, input, cached, out| {
            json!({
                "type":"event_msg","timestamp":t,"payload":{"type":"token_count",
                    "info":{"total_token_usage":{"input_tokens":input,"cached_input_tokens":cached,
                            "output_tokens":out,"reasoning_output_tokens":2,"total_tokens": input+out},
                            "last_token_usage":{"input_tokens":9999,"output_tokens":9999}}
            }})
        };
        let message = |role| json!({"type":"response_item","timestamp":T1,"payload":{"type":"message","role":role}});
        let parsed = parse_codex(reader(vec![
            context(T1, "model-a"),
            count(T1, 100, 30, 40),
            message("user"),
            message("assistant"),
            message("developer"),
            context(T2, "model-b"),
            count(T2, 100, 30, 40),
            count(T2, 90, 20, 30),
            count(T2, 130, 45, 50),
        ]))
        .unwrap();
        let d1 = day(parse_time(Some(T1)).unwrap());
        let d2 = day(parse_time(Some(T2)).unwrap());
        assert_eq!(parsed.started.as_deref(), Some(d1.as_str()));
        assert_eq!(parsed.messages_by_day[&d1], (1, 1));
        assert_eq!(
            parsed.buckets[&(d1, "model-a".into())],
            TokenUsage {
                input: 70,
                cached_input: 30,
                output: 40,
                cache_write: 0,
                long_cache_write: 0
            }
        );
        assert_eq!(
            parsed.buckets[&(d2, "model-b".into())],
            TokenUsage {
                input: 15,
                cached_input: 15,
                output: 10,
                cache_write: 0,
                long_cache_write: 0
            }
        );
        assert_eq!(parsed.buckets.len(), 2);
        let cache: ParsedSession =
            serde_json::from_slice(&serde_json::to_vec(&parsed).unwrap()).unwrap();
        assert_eq!(parsed.buckets, cache.buckets);
    }

    #[test]
    fn rewound_counters_do_not_inflate_or_lose_net_growth() {
        let mut previous = CodexUsage::default();
        for (input, output, expected_growth) in
            [(40, 60, 100), (70, 10, 0), (71, 30, 1), (71, 32, 2)]
        {
            let delta = previous.delta(CodexUsage {
                input_tokens: input,
                output_tokens: output,
                total_tokens: Some(input + output),
                ..Default::default()
            });
            assert_eq!(delta.input + delta.output, expected_growth);
        }
    }

    #[test]
    fn codex_cache_writes_are_counted_once_for_both_counter_formats() {
        for (total, expected_input) in [(120, 50), (140, 70)] {
            let raw = CodexUsage {
                input_tokens: 100,
                cached_input_tokens: 30,
                cache_write_input_tokens: 20,
                output_tokens: 20,
                total_tokens: Some(total),
            };
            let delta = CodexUsage::default().delta(raw);
            assert_eq!(delta.input, expected_input);
            assert_eq!(
                delta.input + delta.cached_input + delta.cache_write + delta.output,
                total
            );
        }
    }

    #[test]
    fn codex_session_meta_supplies_start_and_model_when_turn_context_is_missing() {
        let parsed = parse_codex(reader(vec![
            json!({"type":"session_meta","timestamp":T2,"payload":{"timestamp":T1,"model":"legacy"}}),
            json!({"type":"event_msg","timestamp":T2,"payload":{"type":"token_count",
                 "info":{"total_token_usage":{"input_tokens":8,"output_tokens":1}}}}),
        ])).unwrap();
        assert_eq!(parsed.started, Some(day(parse_time(Some(T1)).unwrap())));
        assert_eq!(
            parsed.buckets[&(day(parse_time(Some(T2)).unwrap()), "legacy".into())].input,
            8
        );
    }

    #[test]
    fn codex_quota_is_from_latest_dated_nonempty_snapshot_even_without_usage() {
        let event = |time, percent| {
            json!({"type":"event_msg","timestamp":time,"payload":{"type":"token_count","info":null,
              "rate_limits":{"primary":{"used_percent":percent,"window_minutes":10080,"resets_at":99},"secondary":null}}})
        };
        let parsed = parse_codex(reader(vec![event(T2, 0), event(T1, 80)])).unwrap();
        let quota = parsed.quota.unwrap();
        assert_eq!(
            quota.timestamp,
            parse_time(Some(T2)).unwrap().timestamp_millis()
        );
        assert_eq!(
            quota.primary,
            Some(QuotaWindow {
                used_percent: 0.0,
                window_minutes: Some(10080),
                resets_at: Some(99)
            })
        );
        assert!(quota.secondary.is_none());
        assert!(parsed.buckets.is_empty());
    }

    #[test]
    fn codex_model_bucket_does_not_replace_the_account_quota() {
        let event = |id, time, percent| {
            json!({"type":"event_msg", "timestamp":time, "payload":{"type":"token_count",
                "rate_limits":{"limit_id":id, "primary":{"used_percent":percent,"window_minutes":10080}}}})
        };
        for id in [None, Some("codex")] {
            let parsed = parse_codex(reader(vec![
                event(id, T1, 25),
                event(Some("codex_spark"), T2, 87),
            ]))
            .unwrap();
            assert_eq!(parsed.quota.unwrap().primary.unwrap().used_percent, 25.);
        }
        let model_only = parse_codex(reader(vec![event(Some("codex_spark"), T2, 87)])).unwrap();
        assert!(model_only.quota.is_none());
    }

    #[test]
    fn claude_deduplicates_repeated_assistant_entries_and_filters_tool_results() {
        let response = |t, id, model, input, cached, write, out| {
            json!({
                "type":"assistant","timestamp":t,"message":{"id":id,"model":model,
                "content":[{"type":"tool_use","input":{}}],
                "usage":{"input_tokens":input,"cache_read_input_tokens":cached,"cache_creation_input_tokens":write,"cache_creation":{"ephemeral_1h_input_tokens":3},"output_tokens":out}}
            })
        };
        let user = |content| json!({"type":"user","timestamp":T1,"message":{"content":content}});
        let parsed = parse_claude(reader(vec![
            user(json!("hello")),
            user(json!([{"type":"tool_result","content":"response"}])),
            user(json!([{"type":"tool_result"},{"type":"text","text":"next"}])),
            response(T1, "a", "sonnet", 3, 20, 7, 1),
            response(T2, "a", "sonnet", 3, 20, 7, 40),
            response(T2, "b", "sonnet", 0, 0, 0, 0),
            response(T2, "c", "<synthetic>", 20, 20, 2, 1),
        ]))
        .unwrap();
        let d1 = day(parse_time(Some(T1)).unwrap());
        assert_eq!(parsed.user_messages, 2);
        assert_eq!(parsed.assistant_messages, 1);
        assert_eq!(parsed.messages_by_day[&d1], (2, 1));
        let expected = TokenUsage {
            input: 3,
            cached_input: 20,
            cache_write: 7,
            long_cache_write: 3,
            output: 40,
        };
        assert_eq!(parsed.claude_messages["a"].usage, expected);
        assert_eq!(parsed.buckets[&(d1, "sonnet".into())], expected);
    }

    #[test]
    fn claude_rate_events_keep_each_window_and_skip_unrelated_and_damaged_records() {
        let short = json!({"type":"rate_limit_event","timestamp":T2,
              "rate_limit_info":{"rateLimitType":"five_hour","resetsAt":42,"utilization":0.25}});
        let long = json!({"type":"rate_limit_event","timestamp":T1,
              "rate_limit_info":{"rateLimitType":"seven_day","resetsAt":75,"utilization":0.8}});
        let text = format!(
            "{{\"type\":\"api-request-blob\",\"body\":\"{}\"}}\nnot json\n{short}\n{long}\n{{",
            "x".repeat(10000)
        );
        let parsed = parse_claude(BufReader::with_capacity(64, Cursor::new(text))).unwrap();
        let quota = parsed.quota.unwrap();
        assert_eq!(
            quota.timestamp,
            parse_time(Some(T2)).unwrap().timestamp_millis()
        );
        assert_eq!(quota.primary.unwrap().used_percent, 25.0);
        assert_eq!(quota.secondary.unwrap().used_percent, 80.0);
    }
}
