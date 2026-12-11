//! Local usage accounting. Only aggregate counters and message IDs enter the app cache.
mod claude_live;
mod codex_live;
mod gemini_live;
mod index;
mod parser;
mod pricing;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, Utc};
use parser::{QuotaSnapshot, QuotaWindow, TokenUsage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaStatus {
    remaining_percent: f64,
    window_label: String,
    resets_in_label: String,
    resets_at_iso: Option<String>,
    used_percent: f64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentUsageSummary {
    id: String,
    name: String,
    brand: String,
    cost_usd: f64,
    share_percent: f64,
    tokens_no_cache_read: u64,
    cache_hit_rate: f64,
    session_count: usize,
    quota: Option<QuotaStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    additional_quota: Option<QuotaStatus>,
    #[serde(default)]
    pending: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DailyUsagePoint {
    date: String,
    label: String,
    cost_usd: f64,
    tokens: u64,
    by_agent: BTreeMap<String, f64>,
    tokens_by_agent: BTreeMap<String, u64>,
    cache_hit_rate: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BreakdownRow {
    key: String,
    label: String,
    brand: String,
    cost_usd: f64,
    share_percent: f64,
    tokens_no_cache_read: u64,
    cache_hit_rate: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UsageReport {
    total_cost_usd: f64,
    session_count: usize,
    cache_hit_rate: f64,
    tokens_no_cache_read: u64,
    tokens_total_with_cache: u64,
    input_cached_tokens: u64,
    input_uncached_tokens: u64,
    cache_write_tokens: u64,
    output_tokens: u64,
    user_messages: u64,
    assistant_messages: u64,
    agents: Vec<AgentUsageSummary>,
    monthly_agents: Vec<AgentUsageSummary>,
    daily: Vec<DailyUsagePoint>,
    models: Vec<BreakdownRow>,
    collection_started_at: Option<String>,
    updated_at: String,
    pricing: Vec<pricing::Rate>,
}

#[derive(Clone, Default)]
struct Totals {
    input: u64,
    read: u64,
    write: u64,
    output: u64,
    cost: f64,
}

impl Totals {
    fn from_usage(tokens: &TokenUsage, model: &str, date: &str, long_prompt: bool) -> Self {
        Self {
            input: tokens.input,
            read: tokens.cached_input,
            write: tokens.cache_write,
            output: tokens.output,
            cost: pricing::lookup(model, date, long_prompt).map_or(0., |rate| rate.cost(tokens)),
        }
    }

    fn add(&mut self, other: &Self) {
        self.cost += other.cost;
        self.input = self.input.saturating_add(other.input);
        self.read = self.read.saturating_add(other.read);
        self.write = self.write.saturating_add(other.write);
        self.output = self.output.saturating_add(other.output);
    }

    fn hit_rate(&self) -> f64 {
        percent(
            self.read as f64,
            self.input as f64 + self.read as f64 + self.write as f64,
        )
    }

    fn no_cache_read(&self) -> u64 {
        self.input
            .saturating_add(self.write)
            .saturating_add(self.output)
    }
}

fn percent(part: f64, total: f64) -> f64 {
    if total > 0. {
        100. * part / total
    } else {
        0.
    }
}

fn quota_windows(
    snapshot: &QuotaSnapshot,
    _agent: &str,
    now: i64,
) -> (Option<QuotaStatus>, Option<QuotaStatus>) {
    let mut windows = [&snapshot.primary, &snapshot.secondary]
        .into_iter()
        .flatten()
        .filter(|w| w.resets_at.is_none_or(|reset| reset > now));
    let mut first = windows.next();
    let mut second = windows.next();
    let priority = |w: &QuotaWindow| match w.window_minutes {
        Some(10080) => 2, // Weekly plan limit
        Some(1440..) => 1,
        _ => 0,
    };
    if second.map(priority) > first.map(priority) {
        std::mem::swap(&mut first, &mut second);
    }
    (
        first.map(|w| quota_status(w, now)),
        second.map(|w| quota_status(w, now)),
    )
}

fn quota_status(w: &QuotaWindow, now: i64) -> QuotaStatus {
    let reset = w.resets_at.and_then(|ts| DateTime::from_timestamp(ts, 0));
    let countdown = reset
        .map(|ts| {
            let seconds = ts.timestamp() - now;
            match seconds {
                86400.. => format!("{} д {} ч", seconds / 86400, seconds % 86400 / 3600),
                3600.. => format!("{} ч {} мин", seconds / 3600, seconds % 3600 / 60),
                _ => format!("{} мин", (seconds + 59) / 60),
            }
        })
        .unwrap_or_default();
    let window_label = match w.window_minutes {
        Some(10080) => "Неделя".into(),
        Some(1440) => "Сутки".into(),
        Some(m) if m % 1440 == 0 => format!("{} д", m / 1440),
        Some(m) if m % 60 == 0 => format!("{} ч", m / 60),
        Some(m) => format!("{m} мин"),
        None => "Квота".into(),
    };
    let used = w.used_percent.clamp(0., 100.);
    QuotaStatus {
        used_percent: used,
        remaining_percent: 100. - used,
        resets_in_label: countdown,
        resets_at_iso: reset.map(|v| v.to_rfc3339()),
        window_label,
    }
}

#[derive(Default)]
struct AgentTotals {
    totals: Totals,
    sessions: usize,
}

#[derive(Default)]
struct Day {
    totals: Totals,
    costs: BTreeMap<String, f64>,
    tokens: BTreeMap<String, u64>,
}

#[derive(Default)]
struct Period {
    total: Totals,
    agents: BTreeMap<String, AgentTotals>,
    days: BTreeMap<String, Day>,
    models: BTreeMap<(String, String), Totals>,
    users: u64,
    assistants: u64,
}

fn summarize_agents(
    agents: &BTreeMap<String, AgentTotals>,
    quotas: &HashMap<&str, &QuotaSnapshot>,
    filter: Option<&str>,
    now: i64,
) -> Vec<AgentUsageSummary> {
    let cost = agents.values().map(|a| a.totals.cost).sum();
    [
        ("codex", "Codex (ChatGPT)"),
        ("claude", "Claude"),
        ("gemini", "Gemini"),
    ]
    .into_iter()
    .filter(|(id, _)| filter.is_none_or(|f| f == *id))
    .filter_map(|(id, name)| {
        let empty = AgentTotals::default();
        let agent = agents.get(id).unwrap_or(&empty);
        let (quota, additional_quota) = quotas
            .get(id)
            .map(|q| quota_windows(q, id, now))
            .unwrap_or_default();
        if agent.sessions == 0 && quota.is_none() {
            return None;
        }
        Some(AgentUsageSummary {
            id: id.into(),
            name: name.into(),
            brand: id.into(),
            cost_usd: agent.totals.cost,
            share_percent: percent(agent.totals.cost, cost),
            tokens_no_cache_read: agent.totals.no_cache_read(),
            cache_hit_rate: agent.totals.hit_rate(),
            session_count: agent.sessions,
            quota,
            additional_quota,
            pending: false,
        })
    })
    .collect()
}

fn apply_live_agent(
    agents: &mut Vec<AgentUsageSummary>,
    id: &str,
    name: &str,
    live: Option<&QuotaSnapshot>,
    now: i64,
) {
    let Some((Some(quota), additional)) = live.map(|s| quota_windows(s, id, now)) else {
        return;
    };
    let agent = if let Some(index) = agents.iter().position(|a| a.id == id) {
        &mut agents[index]
    } else {
        let order = |agent_id: &str| match agent_id {
            "codex" => 0,
            "claude" => 1,
            "gemini" => 2,
            _ => 3,
        };
        let target_order = order(id);
        let pos = agents
            .iter()
            .position(|a| order(&a.id) > target_order)
            .unwrap_or(agents.len());
        agents.insert(
            pos,
            AgentUsageSummary {
                id: id.into(),
                name: name.into(),
                brand: id.into(),
                ..Default::default()
            },
        );
        &mut agents[pos]
    };
    agent.quota = Some(quota);
    agent.additional_quota = additional;
}

#[cfg(test)]
fn apply_live_codex(agents: &mut Vec<AgentUsageSummary>, live: Option<&QuotaSnapshot>, now: i64) {
    apply_live_agent(agents, "codex", "Codex (ChatGPT)", live, now);
}

fn daily_label(date: &str) -> String {
    let months = [
        "янв.",
        "февр.",
        "мар.",
        "апр.",
        "мая",
        "июн.",
        "июл.",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ];
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| format!("{} {}", d.day(), months[d.month0() as usize]))
        .unwrap_or_else(|_| date.into())
}

// Days and costs are computed from individual dated events, even when a session crossed midnight.
fn report(
    index: &index::Sessions,
    days: Option<u32>,
    filter: Option<&str>,
    now: DateTime<Local>,
) -> UsageReport {
    let today = now.date_naive();
    let today_str = today.to_string();
    let since = days.map(|n| (today - Days::new(u64::from(n) - 1)).to_string());
    let month = (today - Days::new(29)).to_string();
    let mut period = Period::default();
    let mut monthly = BTreeMap::<String, AgentTotals>::new();
    let mut quotas = HashMap::<&str, &QuotaSnapshot>::new();
    let mut earliest: Option<&str> = None;

    let mut rates = BTreeMap::new();
    for session in index {
        let id = session.agent;
        let selected = filter.is_none_or(|f| f == id);
        if let Some(q) = &session.quota {
            if quotas.get(id).is_none_or(|old| q.timestamp > old.timestamp) {
                quotas.insert(id, q);
            }
        }
        if selected {
            if let Some(d) = session.started.as_deref() {
                earliest = Some(earliest.map_or(d, |old| old.min(d)));
            }
        }
        let mut active = false;
        let mut active_month = false;
        for (date, day) in &session.days {
            if date > &today_str {
                continue;
            }
            let in_period = selected && since.as_ref().is_none_or(|start| date >= start);
            let in_month = date >= &month;
            active |= in_period;
            active_month |= in_month;
            if in_period {
                period.days.entry(date.clone()).or_default();
                period.users += day.users;
                period.assistants += day.assistants;
            }
            for ((model, long_prompt), amount) in &day.models {
                if in_month {
                    monthly.entry(id.into()).or_default().totals.add(amount);
                }
                if !in_period {
                    continue;
                }
                if let Some(rate) = pricing::lookup(model, date, *long_prompt) {
                    rates.insert(rate.label, rate);
                }
                period.total.add(amount);
                period
                    .agents
                    .entry(id.into())
                    .or_default()
                    .totals
                    .add(amount);
                period
                    .models
                    .entry((id.into(), model.clone()))
                    .or_default()
                    .add(amount);
                let d = period.days.entry(date.clone()).or_default();
                d.totals.add(amount);
                *d.costs.entry(id.into()).or_default() += amount.cost;
                let tokens = d.tokens.entry(id.into()).or_default();
                *tokens = tokens.saturating_add(amount.no_cache_read());
            }
        }
        if active {
            period.agents.entry(id.into()).or_default().sessions += 1;
        }
        if active_month {
            monthly.entry(id.into()).or_default().sessions += 1;
        }
    }
    if let Some(count) = days {
        for n in 0..count {
            period
                .days
                .entry((today - Days::new(n.into())).to_string())
                .or_default();
        }
    }
    let total = &period.total;
    let mut models: Vec<_> = period
        .models
        .into_iter()
        .map(|((id, model), m)| BreakdownRow {
            key: format!("{id}/{model}"),
            label: model,
            brand: id,
            cost_usd: m.cost,
            share_percent: percent(m.cost, total.cost),
            tokens_no_cache_read: m.no_cache_read(),
            cache_hit_rate: m.hit_rate(),
        })
        .collect();
    models.sort_by(|a, b| {
        b.cost_usd
            .total_cmp(&a.cost_usd)
            .then_with(|| a.key.cmp(&b.key))
    });
    let session_count = period.agents.values().map(|a| a.sessions).sum();
    UsageReport {
        total_cost_usd: total.cost,
        session_count,
        cache_hit_rate: total.hit_rate(),
        tokens_no_cache_read: total.no_cache_read(),
        tokens_total_with_cache: total.no_cache_read().saturating_add(total.read),
        input_cached_tokens: total.read,
        input_uncached_tokens: total.input,
        cache_write_tokens: total.write,
        output_tokens: total.output,
        user_messages: period.users,
        assistant_messages: period.assistants,
        agents: summarize_agents(&period.agents, &quotas, filter, now.timestamp()),
        monthly_agents: summarize_agents(&monthly, &quotas, None, now.timestamp()),
        daily: period
            .days
            .into_iter()
            .map(|(date, d)| DailyUsagePoint {
                label: daily_label(&date),
                date,
                cost_usd: d.totals.cost,
                tokens: d.totals.no_cache_read(),
                by_agent: d.costs,
                tokens_by_agent: d.tokens,
                cache_hit_rate: d.totals.hit_rate(),
            })
            .collect(),
        models,
        pricing: rates.into_values().collect(),
        collection_started_at: earliest.map(str::to_owned),
        updated_at: now.with_timezone(&Utc).to_rfc3339(),
    }
}

pub(crate) use index::setup;

#[tauri::command]
pub(crate) async fn get_usage_report(
    app: tauri::AppHandle,
    days: Option<u32>,
    agent: Option<String>,
) -> Result<UsageReport, String> {
    if !matches!(days, None | Some(7 | 30))
        || !matches!(agent.as_deref(), None | Some("codex" | "claude" | "gemini"))
    {
        return Err("Неизвестный период или помощник".into());
    }
    let service = index::service(&app)?;
    let requested = std::time::Instant::now();
    tauri::async_runtime::spawn_blocking(move || {
        service.refresh(&app, days, agent.as_deref(), requested)
    })
    .await
    .map_err(|_| "Не удалось прочитать статистику".to_owned())?
}

#[tauri::command]
pub(crate) async fn get_quota_dock(
    app: tauri::AppHandle,
) -> Result<Vec<AgentUsageSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || index::dock(app))
        .await
        .map_err(|_| "Не удалось прочитать квоту".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::{json, Value};
    use std::{fs, path::Path};

    fn file(home: &Path, relative: &str, events: &[Value]) {
        let path = home.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            events
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    }

    fn now() -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, 11, 12, 0, 0)
            .single()
            .unwrap()
    }

    #[test]
    fn cross_file_claude_billing_cache_hits_and_weighted_daily_totals() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let today = now().to_rfc3339();
        let message = |output| {
            json!({"type":"assistant","timestamp":today,"message":{"id":"same","model":"claude-sonnet-4-5","usage":{
                "input_tokens":100,"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_1h_input_tokens":200},
                "cache_read_input_tokens":600,"output_tokens":output
            }}})
        };
        file(home.path(), ".claude/projects/a/a.jsonl", &[message(5)]);
        file(home.path(), ".claude/projects/b/b.jsonl", &[message(50)]);
        file(
            home.path(),
            ".claude/projects/a/ignored.txt",
            &[message(1000)],
        );
        file(
            home.path(),
            ".codex/sessions/2026/12/11/c.jsonl",
            &[
                json!({"type":"turn_context","timestamp":today,"payload":{"model":"gpt-5.4"}}),
                json!({"type":"event_msg","timestamp":today,"payload":{"type":"token_count","info":{"total_token_usage":{
                "input_tokens":200,"cached_input_tokens":150,"output_tokens":40,"reasoning_output_tokens":10}}}}),
            ],
        );
        let sessions = index::scan_for_test(home.path(), cache.path());
        let r = report(&sessions, Some(7), None, now());
        assert_eq!(
            (
                r.assistant_messages,
                r.input_uncached_tokens,
                r.input_cached_tokens,
                r.cache_write_tokens,
                r.output_tokens
            ),
            (1, 150, 750, 300, 90)
        );
        assert_eq!(
            (r.tokens_no_cache_read, r.tokens_total_with_cache),
            (540, 1290)
        );
        assert!((r.cache_hit_rate - 62.5).abs() < 1e-10);
        let claude_cost = (100. * 3. + 100. * 3.75 + 200. * 6. + 600. * 0.3 + 50. * 15.) / 1e6;
        let codex_cost = (50. * 2.5 + 150. * 0.25 + 40. * 15.) / 1e6;
        assert!((r.total_cost_usd - (claude_cost + codex_cost)).abs() < 1e-10);
        assert_eq!(r.daily.len(), 7);
        let day = r.daily.last().unwrap();
        assert_eq!(
            (
                day.tokens,
                day.tokens_by_agent["claude"],
                day.tokens_by_agent["codex"]
            ),
            (540, 450, 90)
        );
        assert!((day.by_agent["claude"] - claude_cost).abs() < 1e-10);
        assert_eq!(r.models.len(), 2);
        assert_eq!(r.pricing.len(), 2);
        let filtered = report(&sessions, Some(7), Some("codex"), now());
        assert_eq!(filtered.agents.len(), 1);
        assert_eq!(filtered.monthly_agents.len(), 2);
        assert_eq!(filtered.models.len(), 1);
        assert_eq!(filtered.daily[0].label, "5 дек.");
        assert_eq!(filtered.session_count, 1);
        let restored = index::scan_for_test(home.path(), cache.path());
        assert_eq!(
            report(&restored, None, None, now()).tokens_total_with_cache,
            1290
        );
    }

    #[test]
    fn period_boundaries_count_sessions_once_and_keep_latest_live_quota() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let now = now();
        let reset = now.timestamp() + 5 * 86400 + 19 * 3600;
        for (n, age, used) in [(1, 40, 95), (2, 10, 50), (3, 1, 14)] {
            let time = (now - Days::new(age)).to_rfc3339();
            let message = json!({"type":"response_item","timestamp":time,"payload":{"type":"message","role":"user"}});
            let quota = json!({"type":"event_msg","timestamp":time,"payload":{"type":"token_count","rate_limits":{
                "primary":{"window_minutes":300,"used_percent":93,"resets_at":now.timestamp()+7200},
                "secondary":{"window_minutes":10080,"used_percent":used,"resets_at":reset}}}});
            file(
                home.path(),
                &format!(".codex/sessions/2026/11/01/{n}.jsonl"),
                &[message.clone(), message, quota],
            );
        }
        let sessions = index::scan_for_test(home.path(), cache.path());
        let r = report(&sessions, Some(7), None, now);
        assert_eq!((r.session_count, r.user_messages), (1, 2));
        assert_eq!(
            r.collection_started_at,
            Some((now.date_naive() - Days::new(40)).to_string())
        );
        let mut local_agents = r.agents;
        apply_live_codex(&mut local_agents, None, now.timestamp());
        assert_eq!(
            local_agents[0]
                .additional_quota
                .as_ref()
                .unwrap()
                .remaining_percent,
            7.
        );
        let quota = local_agents[0].quota.as_ref().unwrap();
        assert_eq!(
            (
                quota.remaining_percent,
                quota.window_label.as_str(),
                quota.resets_in_label.as_str()
            ),
            (86., "Неделя", "5 д 19 ч")
        );
        let r = report(&sessions, Some(30), None, now);
        assert_eq!(
            (r.session_count, r.user_messages, r.daily.len()),
            (2, 4, 30)
        );
        let r = report(&sessions, None, None, now);
        assert_eq!((r.session_count, r.user_messages), (3, 6));
        assert!(report(&sessions, None, None, now + Days::new(7)).agents[0]
            .quota
            .is_none());
    }

    #[test]
    fn gemini_reports_each_request_at_its_own_price_and_local_date() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let today = now().to_rfc3339();
        let yesterday = (now() - Days::new(1)).to_rfc3339();
        let cli = json!({"sessionId":"cli","startTime":yesterday,"messages":[
            {"type":"user","timestamp":yesterday,"content":"private question"},
            {"type":"gemini","timestamp":today,"model":"gemini-2.5-pro","tokens":{"input":200000,"cached":80000,"output":100,"thoughts":60,"total":200160}},
            {"type":"gemini","timestamp":today,"model":"gemini-2.5-pro","tokens":{"input":200001,"cached":100000,"output":200,"total":200201}},
            {"type":"gemini","timestamp":today,"model":"gemini-2.5-pro","tokens":{"input":100000,"cached":0,"output":0,"total":100000}}
        ]});
        file(
            home.path(),
            ".gemini/tmp/project/chats/session-one.json",
            &[cli],
        );
        let planner = json!({"type":"PLANNER_RESPONSE","created_at":yesterday,"model":"gemini-3-flash-preview",
            "input_tokens":50,"cache_read_tokens":1000,"output_tokens":30});
        file(
            home.path(),
            ".gemini/antigravity-cli/brain/agy/.system_generated/logs/transcript.jsonl",
            &[
                json!({"type":"USER_INPUT","created_at":yesterday}),
                planner.clone(),
                json!({"type":"RUN_COMMAND","created_at":today,"input_tokens":999}),
                json!({"type":"PLANNER_RESPONSE","created_at":today,"model":"gemini-experimental","output_tokens":2}),
            ],
        );
        // Structured chat wins over its parallel transcript.
        file(
            home.path(),
            ".gemini/antigravity-cli/brain/cli/.system_generated/logs/transcript.jsonl",
            &[planner],
        );
        for _ in 0..2 {
            let sessions = index::scan_for_test(home.path(), cache.path());
            let r = report(&sessions, Some(7), Some("gemini"), now());
            assert_eq!(
                (r.session_count, r.user_messages, r.assistant_messages),
                (2, 2, 5)
            );
            assert_eq!(
                (
                    r.input_uncached_tokens,
                    r.input_cached_tokens,
                    r.output_tokens
                ),
                (320051, 181000, 392)
            );
            assert_eq!(
                (r.tokens_no_cache_read, r.tokens_total_with_cache),
                (320443, 501443)
            );
            let cost = (220000. * 1.25
                + 80000. * 0.125
                + 160. * 10.
                + 100001. * 2.50
                + 100000. * 0.25
                + 200. * 15.
                + 50. * 0.5
                + 1000. * 0.05
                + 30. * 3.
                + 2. * 2.5)
                / 1e6;
            assert!((r.total_cost_usd - cost).abs() < 1e-10);
            assert_eq!(r.daily[5].tokens_by_agent["gemini"], 80);
            assert_eq!(r.daily[6].tokens_by_agent["gemini"], 320363);
            assert!((r.daily[5].by_agent["gemini"] - 165. / 1e6).abs() < 1e-10);
            assert_eq!(r.models.len(), 3);
            assert!(r.models.iter().all(|m| m.brand == "gemini"));
            assert_eq!(r.pricing.len(), 4);
            assert!(r.pricing.iter().any(|p| p.label.contains("оценка")));
            for a in [&r.agents[0], &r.monthly_agents[0]] {
                assert_eq!(
                    (a.id.as_str(), a.name.as_str(), a.brand.as_str()),
                    ("gemini", "Gemini", "gemini")
                );
                assert!(a.quota.is_none());
                assert!(!a.pending);
            }
        }
    }

    #[test]
    fn gemini_cli_jsonl_keeps_billed_calls_after_edits_removals_and_rewinds() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let start = now().to_rfc3339();
        let response = |id, output| {
            json!({
                "id":id,"type":"gemini","model":"gemini-2.5-flash",
                "tokens":{"input":60,"cached":20,"output":output,"thoughts":4}
            })
        };
        let mut rewound = response("rewound", 100);
        rewound["timestamp"] = json!((now() - Days::new(1)).to_rfc3339());
        file(
            home.path(),
            ".gemini/tmp/project/chats/session-example.jsonl",
            &[
                json!({"sessionId":"native","projectHash":"example","startTime":start,"kind":"main","messages":[response("header", 8)]}),
                json!({"id":"discarded","type":"user"}),
                json!({"id":"tool","type":"user","content":[{"functionResponse":{"name":"search"}},{"text":"tool output"}]}),
                json!({"$set":{"messages":[{"id":"question","type":"user"}, response("snapshot", 10)]}}),
                response("answer", 1),
                response("answer", 30),
                json!({"$patch":{"id":"answer","content":"corrected"}}),
                response("removed", 150),
                rewound,
                json!({"id":"answer","type":"gemini","content":"saved copy without counters"}),
                json!({"$patch":{"removeIds":["removed"]}}),
                json!({"$rewindTo":"rewound"}),
                json!({"id":"status","type":"info"}),
            ],
        );
        let sessions = index::scan_for_test(home.path(), cache.path());
        let r = report(&sessions, Some(7), Some("gemini"), now());
        assert_eq!(
            (r.session_count, r.user_messages, r.assistant_messages),
            (1, 2, 5)
        );
        assert_eq!(
            (
                r.input_uncached_tokens,
                r.input_cached_tokens,
                r.output_tokens
            ),
            (200, 100, 318)
        );
        assert_eq!(r.daily[6].tokens_by_agent["gemini"], 374);
        assert_eq!(r.daily[5].tokens_by_agent["gemini"], 144);
        let rewound_cost = (40. * 0.3 + 20. * 0.03 + 104. * 2.5) / 1e6;
        assert!((r.daily[5].by_agent["gemini"] - rewound_cost).abs() < 1e-10);
        assert!((r.total_cost_usd - (200. * 0.3 + 100. * 0.03 + 318. * 2.5) / 1e6).abs() < 1e-10);
    }

    #[test]
    fn missing_folders_yield_empty_padded_report() {
        let t = tempfile::tempdir().unwrap();
        let sessions = index::scan_for_test(t.path(), t.path());
        let r = report(&sessions, Some(30), None, now());
        assert_eq!(r.cache_hit_rate, 0.);
        assert_eq!(r.daily.len(), 30);
        assert!(r.agents.is_empty());
        assert!(r.collection_started_at.is_none());
    }
}
