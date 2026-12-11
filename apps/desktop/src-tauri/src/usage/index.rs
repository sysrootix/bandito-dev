use super::{
    apply_live_agent, claude_live, codex_live, gemini_live, parser, quota_windows, report,
    AgentUsageSummary, Totals, UsageReport,
};
use crate::gemini_logs::{self, GeminiFormat};
use chrono::{Local, NaiveDate};
use parser::{ClaudeMessage, ParsedSession, QuotaSnapshot};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use tauri::{Emitter, Manager};

// The cached files contain counters, dates, model names and opaque IDs only.
// Changing parsing semantics requires a new index filename.
const INDEX: &str = "sessions-v4.json";
const DOCK: &str = "dock-v5.json";
const LIVE_QUOTAS: &str = "live-quotas.json";
const LIVE_STALE_GRACE_SECS: i64 = 24 * 3600;
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Source {
    Codex,
    Claude,
    Antigravity,
    GeminiCli,
    GeminiCliJsonl,
}

impl Source {
    fn agent(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Antigravity | Self::GeminiCli | Self::GeminiCliJsonl => "gemini",
        }
    }
}

const SOURCES: [(Source, &str, u8); 2] = [
    (Source::Codex, ".codex/sessions", 3),
    (Source::Claude, ".claude/projects", 1),
];

#[derive(Default)]
pub(super) struct SessionDay {
    pub users: u64,
    pub assistants: u64,
    pub models: BTreeMap<(String, bool), Totals>,
}

pub(super) struct Session {
    pub agent: &'static str,
    pub started: Option<String>,
    pub days: BTreeMap<String, SessionDay>,
    pub quota: Option<QuotaSnapshot>,
}

pub(super) type Sessions = Vec<Session>;

#[derive(Serialize, Deserialize)]
struct CachedFile {
    source: Source,
    size: u64,
    mtime: SystemTime,
    parsed: ParsedSession,
}

type Files = BTreeMap<PathBuf, CachedFile>;

#[derive(Default)]
struct Index {
    gemini: gemini_logs::Catalog,
    files: Files,
    sessions: Sessions,
    loaded: bool,
    last_scan: Option<Instant>,
}

#[derive(Serialize, Deserialize)]
struct DockSnapshot {
    date: NaiveDate,
    agents: Vec<AgentUsageSummary>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct PersistedLiveQuotas {
    #[serde(default)]
    codex: Option<QuotaSnapshot>,
    #[serde(default)]
    claude: Option<QuotaSnapshot>,
    #[serde(default)]
    gemini: Option<QuotaSnapshot>,
}

fn is_fresh_live_snapshot(snapshot: &QuotaSnapshot, now: i64) -> bool {
    [&snapshot.primary, &snapshot.secondary]
        .into_iter()
        .flatten()
        .any(|w| {
            w.resets_at
                .is_none_or(|ts| now.saturating_sub(ts) <= LIVE_STALE_GRACE_SECS)
        })
}

impl PersistedLiveQuotas {
    fn load(dir: &Path, now: i64) -> Self {
        let mut loaded = read_json::<Self>(&dir.join(LIVE_QUOTAS)).unwrap_or_default();
        loaded.prune_stale(now);
        loaded
    }

    fn prune_stale(&mut self, now: i64) {
        for slot in [&mut self.codex, &mut self.claude, &mut self.gemini] {
            if slot
                .as_ref()
                .is_some_and(|s| !is_fresh_live_snapshot(s, now))
            {
                *slot = None;
            }
        }
    }

    fn merge(
        &mut self,
        codex: Option<QuotaSnapshot>,
        claude: Option<QuotaSnapshot>,
        gemini: Option<QuotaSnapshot>,
        now: i64,
    ) -> bool {
        let mut dirty = false;
        for (slot, fresh) in [
            (&mut self.codex, codex),
            (&mut self.claude, claude),
            (&mut self.gemini, gemini),
        ] {
            if let Some(snapshot) = fresh {
                *slot = Some(snapshot);
                dirty = true;
            } else if slot
                .as_ref()
                .is_some_and(|s| !is_fresh_live_snapshot(s, now))
            {
                *slot = None;
                dirty = true;
            }
        }
        dirty
    }
}

pub(crate) struct Service {
    home: PathBuf,
    dir: PathBuf,
    index: Mutex<Index>,
    dock: Mutex<Vec<AgentUsageSummary>>,
    persisted_live: Mutex<PersistedLiveQuotas>,
    live_codex: codex_live::LiveQuota,
    live_claude: claude_live::LiveQuota,
    live_gemini: gemini_live::LiveQuota,
    refreshing: std::sync::atomic::AtomicBool,
}

fn entries(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
}

fn visit_jsonl(dir: &Path, depth: u8, callback: &mut impl FnMut(PathBuf)) {
    for entry in entries(dir) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if depth > 0 && kind.is_dir() {
            visit_jsonl(&entry.path(), depth - 1, callback);
        } else if depth == 0
            && kind.is_file()
            && entry.path().extension().is_some_and(|e| e == "jsonl")
        {
            callback(entry.path());
        }
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_reader(BufReader::new(File::open(path).ok()?)).ok()
}

fn write_json(dir: &Path, name: &str, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut w = BufWriter::new(temp.as_file());
    serde_json::to_writer(&mut w, value)?;
    w.flush()?;
    drop(w);
    temp.persist(dir.join(name))?;
    Ok(())
}

fn message_size(m: &ClaudeMessage) -> u128 {
    let t = &m.usage;
    u128::from(t.input)
        + u128::from(t.cached_input)
        + u128::from(t.cache_write)
        + u128::from(t.output)
}

fn normalize(files: &Files) -> Sessions {
    let mut sessions = Vec::with_capacity(files.len());
    // Forks and resumed Claude chats can repeat a completed message across files.
    let mut winners = HashMap::<&str, (usize, &ClaudeMessage)>::new();
    for file in files.values() {
        let parsed = &file.parsed;
        let is_claude = file.source == Source::Claude;
        let mut days = BTreeMap::<String, SessionDay>::new();
        for (day, &(users, assistants)) in &parsed.messages_by_day {
            if users > 0 || (!is_claude && assistants > 0) {
                let d = days.entry(day.clone()).or_default();
                d.users = users;
                if !is_claude {
                    d.assistants = assistants;
                }
            }
        }
        if is_claude {
            for (id, msg) in &parsed.claude_messages {
                let winner = winners.entry(id).or_insert((sessions.len(), msg));
                if message_size(msg) > message_size(winner.1) {
                    *winner = (sessions.len(), msg);
                }
            }
        } else {
            for (long_prompt, buckets) in [
                (false, &parsed.buckets),
                (true, &parsed.long_prompt_buckets),
            ] {
                for ((date, model), tokens) in buckets {
                    days.entry(date.clone()).or_default().models.insert(
                        (model.clone(), long_prompt),
                        Totals::from_usage(tokens, model, date, long_prompt),
                    );
                }
            }
        }
        sessions.push(Session {
            agent: file.source.agent(),
            days,
            started: parsed.started.clone(),
            quota: parsed.quota.clone(),
        });
    }
    for (idx, msg) in winners.into_values() {
        let day = sessions[idx].days.entry(msg.day.clone()).or_default();
        day.assistants += 1;
        day.models
            .entry((msg.model.clone(), false))
            .or_default()
            .add(&Totals::from_usage(&msg.usage, &msg.model, &msg.day, false));
    }
    sessions
}

impl Index {
    fn refresh(&mut self, home: &Path, dir: &Path, requested_at: Instant) {
        // A refresh that finished while we waited on the same lock already covers this request.
        if self.last_scan.is_some_and(|last| last >= requested_at) {
            return;
        }
        let first = !self.loaded;
        if first {
            self.files = read_json(&dir.join(INDEX)).unwrap_or_default();
            self.loaded = true;
        }
        let mut present = HashSet::new();
        let mut changed = false;
        let mut visit = |source: Source, path: PathBuf| {
            let Ok(meta) = fs::metadata(&path) else {
                return;
            };
            let Ok(mtime) = meta.modified() else { return };
            let size = meta.len();
            present.insert(path.clone());
            if self
                .files
                .get(&path)
                .is_some_and(|c| c.source == source && c.size == size && c.mtime == mtime)
            {
                return;
            }
            let Ok(file) = File::open(&path) else { return };
            let reader = BufReader::with_capacity(128 * 1024, file);
            let parsed = match source {
                Source::Codex => parser::parse_codex(reader),
                Source::Claude => parser::parse_claude(reader),
                Source::Antigravity => parser::parse_antigravity(reader),
                Source::GeminiCli => parser::parse_gemini_cli(reader),
                Source::GeminiCliJsonl => parser::parse_gemini_cli_jsonl(reader),
            };
            if let Ok(parsed) = parsed {
                self.files.insert(
                    path,
                    CachedFile {
                        source,
                        size,
                        mtime,
                        parsed,
                    },
                );
                changed = true;
            }
        };
        for (source, rel, depth) in SOURCES {
            visit_jsonl(&home.join(rel), depth, &mut |path| visit(source, path));
        }
        for chat in self.gemini.sessions(home) {
            let source = match chat.format {
                GeminiFormat::Antigravity => Source::Antigravity,
                GeminiFormat::Cli => Source::GeminiCli,
                GeminiFormat::CliJsonl => Source::GeminiCliJsonl,
            };
            visit(source, chat.path);
        }
        let before = self.files.len();
        self.files.retain(|path, _| present.contains(path));
        changed |= before != self.files.len();
        if changed || first {
            self.sessions = normalize(&self.files);
            if changed {
                let _ = write_json(dir, INDEX, &self.files);
            }
        }
        self.last_scan = Some(Instant::now());
    }
}

// Only on first launch, while the complete index is warming. Inspect bounded tails of
// recent Codex logs; the full scan reconciles the result across every file by event time.
fn initial_dock(home: &Path) -> Vec<AgentUsageSummary> {
    let mut files = Vec::new();
    visit_jsonl(&home.join(".codex/sessions"), 3, &mut |path| {
        if let Ok(t) = fs::metadata(&path).and_then(|m| m.modified()) {
            files.push((t, path));
        }
    });
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let now = Local::now().timestamp();
    let has_codex = !files.is_empty();
    let quota = files
        .into_iter()
        .take(3)
        .filter_map(|(_, path)| {
            let mut file = File::open(path).ok()?;
            let size = file.metadata().ok()?.len();
            file.seek(SeekFrom::Start(size.saturating_sub(128 * 1024)))
                .ok()?;
            parser::parse_codex(BufReader::new(file)).ok()?.quota
        })
        .max_by_key(|q| q.timestamp)
        .map(|q| quota_windows(&q, "codex", now))
        .unwrap_or_default();
    // Until accounting completes, show a pending ring rather than zero spend.
    let has_claude = entries(&home.join(".claude/projects"))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .any(|project| {
            entries(&project.path()).any(|entry| {
                entry.path().extension().is_some_and(|ext| ext == "jsonl")
                    && entry.file_type().is_ok_and(|kind| kind.is_file())
            })
        });
    [
        (has_codex, "codex", "Codex (ChatGPT)", quota),
        (has_claude, "claude", "Claude", (None, None)),
        (
            gemini_logs::has_candidate(home),
            "gemini",
            "Gemini",
            (None, None),
        ),
    ]
    .into_iter()
    .filter(|(found, ..)| *found)
    .map(
        |(_, id, name, (quota, additional_quota))| AgentUsageSummary {
            id: id.into(),
            name: name.into(),
            brand: id.into(),
            quota,
            additional_quota,
            pending: true,
            ..Default::default()
        },
    )
    .collect()
}

impl Service {
    fn new(home: PathBuf, dir: PathBuf) -> Self {
        let now = Local::now();
        let persisted = PersistedLiveQuotas::load(&dir, now.timestamp());
        let saved =
            read_json::<DockSnapshot>(&dir.join(DOCK)).filter(|s| s.date == now.date_naive());
        let mut dock = saved
            .map(|s| s.agents)
            .unwrap_or_else(|| initial_dock(&home));
        Self::apply_live_quotas(
            &mut dock,
            None,
            persisted.codex.as_ref(),
            persisted.claude.as_ref(),
            persisted.gemini.as_ref(),
            now.timestamp(),
        );
        Self {
            home,
            dir,
            index: Mutex::default(),
            dock: Mutex::new(dock),
            persisted_live: Mutex::new(persisted),
            live_codex: codex_live::LiveQuota::default(),
            live_claude: claude_live::LiveQuota::default(),
            live_gemini: gemini_live::LiveQuota::default(),
            refreshing: false.into(),
        }
    }

    fn cached_live_quotas(&self, now: i64) -> PersistedLiveQuotas {
        let mut guard = self
            .persisted_live
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.prune_stale(now);
        guard.clone()
    }

    fn record_live_quotas(
        &self,
        codex: Option<QuotaSnapshot>,
        claude: Option<QuotaSnapshot>,
        gemini: Option<QuotaSnapshot>,
        now: i64,
    ) -> PersistedLiveQuotas {
        let (merged, dirty) = {
            let mut guard = self
                .persisted_live
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let dirty = guard.merge(codex, claude, gemini, now);
            (guard.clone(), dirty)
        };
        if dirty {
            let _ = write_json(&self.dir, LIVE_QUOTAS, &merged);
        }
        merged
    }

    fn fetch_live_quotas(&self) -> PersistedLiveQuotas {
        let (codex, claude, gemini) = std::thread::scope(|s| {
            let codex = s.spawn(|| self.live_codex.get(&self.home));
            let claude = s.spawn(|| self.live_claude.get(&self.home));
            let gemini = s.spawn(|| self.live_gemini.get(&self.home));
            (
                codex.join().ok().flatten(),
                claude.join().ok().flatten(),
                gemini.join().ok().flatten(),
            )
        });
        self.record_live_quotas(codex, claude, gemini, Local::now().timestamp())
    }

    fn apply_live_quotas(
        agents: &mut Vec<AgentUsageSummary>,
        filter: Option<&str>,
        codex: Option<&QuotaSnapshot>,
        claude: Option<&QuotaSnapshot>,
        gemini: Option<&QuotaSnapshot>,
        timestamp: i64,
    ) {
        for (id, name, live) in [
            ("codex", "Codex (ChatGPT)", codex),
            ("claude", "Claude", claude),
            ("gemini", "Gemini", gemini),
        ] {
            if filter.is_none_or(|f| f == id) {
                apply_live_agent(agents, id, name, live, timestamp);
            }
        }
    }

    fn snapshot(&self) -> Vec<AgentUsageSummary> {
        self.dock.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn invalidate_live_quotas(&self) {
        self.live_claude.invalidate();
        self.live_gemini.invalidate();
    }

    pub(super) fn refresh(
        &self,
        app: &tauri::AppHandle,
        days: Option<u32>,
        agent: Option<&str>,
        requested_at: Instant,
    ) -> Result<UsageReport, String> {
        self.invalidate_live_quotas();
        self.refresh_inner(app, days, agent, requested_at)
    }

    fn refresh_inner(
        &self,
        app: &tauri::AppHandle,
        days: Option<u32>,
        agent: Option<&str>,
        requested_at: Instant,
    ) -> Result<UsageReport, String> {
        let mut index = self
            .index
            .lock()
            .map_err(|_| "Не удалось открыть индекс использования")?;
        index.refresh(&self.home, &self.dir, requested_at);
        let now = Local::now();
        let mut result = report(&index.sessions, days, agent, now);
        let agents = result.monthly_agents.clone();
        *self.dock.lock().unwrap_or_else(|e| e.into_inner()) = agents.clone();
        let _ = write_json(
            &self.dir,
            DOCK,
            &DockSnapshot {
                date: now.date_naive(),
                agents,
            },
        );
        drop(index);
        // Persist only aggregates from local logs. Live quotas persist separately in live-quotas.json.
        let live = self.fetch_live_quotas();
        let timestamp = Local::now().timestamp();
        Self::apply_live_quotas(
            &mut result.monthly_agents,
            None,
            live.codex.as_ref(),
            live.claude.as_ref(),
            live.gemini.as_ref(),
            timestamp,
        );
        Self::apply_live_quotas(
            &mut result.agents,
            agent,
            live.codex.as_ref(),
            live.claude.as_ref(),
            live.gemini.as_ref(),
            timestamp,
        );
        let _ = app.emit("usage-updated", &result.monthly_agents);
        Ok(result)
    }

    fn refresh_live_only(&self, app: &tauri::AppHandle) {
        let mut agents = self.snapshot();
        for agent in &mut agents {
            agent.pending = false;
        }
        let live = self.fetch_live_quotas();
        Self::apply_live_quotas(
            &mut agents,
            None,
            live.codex.as_ref(),
            live.claude.as_ref(),
            live.gemini.as_ref(),
            Local::now().timestamp(),
        );
        let _ = app.emit("usage-updated", &agents);
    }
}

pub(crate) fn setup(app: &tauri::App) {
    if let (Some(home), Ok(dir)) = (dirs::home_dir(), app.path().app_cache_dir()) {
        app.manage(Arc::new(Service::new(home, dir.join("usage"))));
    }
}

pub(super) fn service(app: &tauri::AppHandle) -> Result<Arc<Service>, String> {
    app.try_state::<Arc<Service>>()
        .map(|s| Arc::clone(&s))
        .ok_or_else(|| "Домашняя папка недоступна".into())
}

pub(super) fn dock(app: tauri::AppHandle) -> Result<Vec<AgentUsageSummary>, String> {
    use std::sync::atomic::Ordering;
    let svc = service(&app)?;
    let now = Local::now().timestamp();
    let mut current = svc.snapshot();
    let cached = svc.cached_live_quotas(now);
    Service::apply_live_quotas(
        &mut current,
        None,
        cached.codex.as_ref(),
        cached.claude.as_ref(),
        cached.gemini.as_ref(),
        now,
    );
    let started_refresh = !svc.refreshing.swap(true, Ordering::AcqRel);
    if started_refresh || svc.refreshing.load(Ordering::Acquire) {
        for agent in &mut current {
            if agent.quota.is_none() {
                agent.pending = true;
            }
        }
    }
    if started_refresh {
        tauri::async_runtime::spawn_blocking(move || {
            let requested = Instant::now();
            let fresh = svc.index.lock().is_ok_and(|i| {
                i.last_scan
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
            });
            if !fresh {
                let _ = svc.refresh_inner(&app, Some(30), None, requested);
            } else {
                svc.refresh_live_only(&app);
            }
            svc.refreshing.store(false, Ordering::Release);
        });
    }
    Ok(current)
}

#[cfg(test)]
pub(super) fn scan_for_test(home: &Path, dir: &Path) -> Sessions {
    let mut index = Index::default();
    index.refresh(home, dir, Instant::now());
    index.sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_refresh_replaces_changed_logs_and_drops_removed_files() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let folder = home.path().join(".claude/projects/example");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("session.jsonl");
        let event = |out| {
            serde_json::json!({
            "type":"assistant","timestamp":"2026-12-11T12:00:00Z","message":{
                "id":"msg","model":"claude-opus-5-5","content":[{"type":"text","text":"PRIVATE_MESSAGE"}],
                "usage":{"output_tokens":out}
            }
        }).to_string()
        };
        let mut index = Index::default();
        fs::write(&file, event(1)).unwrap();
        index.refresh(home.path(), cache.path(), Instant::now());
        assert_eq!(index.sessions.len(), 1);
        assert!(!fs::read_to_string(cache.path().join(INDEX))
            .unwrap()
            .contains("PRIVATE_MESSAGE"));
        fs::write(&file, event(123)).unwrap();
        index.refresh(home.path(), cache.path(), Instant::now());
        let sum: u64 = index.sessions[0]
            .days
            .values()
            .flat_map(|day| day.models.values())
            .map(|m| m.output)
            .sum();
        assert_eq!(sum, 123);
        fs::remove_file(&file).unwrap();
        index.refresh(home.path(), cache.path(), Instant::now());
        assert!(index.sessions.is_empty());
        assert!(read_json::<Files>(&cache.path().join(INDEX))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn gemini_dock_reports_pending_without_a_quota_until_counts_are_ready() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".gemini/tmp/project/chats");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("sample.json"),
            r#"{"sessionId":"a","messages":[]}"#,
        )
        .unwrap();
        let agents = initial_dock(home.path());
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].id, "gemini");
        assert!(agents[0].pending);
        assert!(agents[0].quota.is_none());
    }

    #[test]
    fn persisted_live_quotas_restore_on_startup_and_survive_transient_failures() {
        use super::parser::QuotaWindow;

        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let now = Local::now().timestamp();

        let fresh_snap = |used: f64| QuotaSnapshot {
            timestamp: now * 1000,
            primary: Some(QuotaWindow {
                used_percent: used,
                resets_at: Some(now + 3600),
                window_minutes: Some(10080),
            }),
            secondary: None,
        };
        let stale_snap = QuotaSnapshot {
            timestamp: (now - 100_000) * 1000,
            primary: Some(QuotaWindow {
                used_percent: 50.0,
                resets_at: Some(now - LIVE_STALE_GRACE_SECS - 60),
                window_minutes: Some(300),
            }),
            secondary: None,
        };

        let svc = Service::new(home.path().into(), cache.path().into());
        let merged = svc.record_live_quotas(
            Some(fresh_snap(20.0)),
            Some(fresh_snap(40.0)),
            Some(fresh_snap(65.0)),
            now,
        );
        assert!(merged.codex.is_some());
        assert!(merged.claude.is_some());
        assert!(merged.gemini.is_some());
        assert!(cache.path().join(LIVE_QUOTAS).is_file());

        // Transient failure (None) keeps the last known good snapshots intact.
        let after_failure = svc.record_live_quotas(None, None, None, now + 10);
        assert_eq!(after_failure, merged);

        // Fresh restart immediately populates dock with persisted live percentages.
        let restarted = Service::new(home.path().into(), cache.path().into());
        let dock = restarted.snapshot();
        assert_eq!(dock.len(), 3);
        let gemini = dock.iter().find(|a| a.id == "gemini").unwrap();
        assert!((gemini.quota.as_ref().unwrap().remaining_percent - 35.0).abs() < 1e-6);

        // Entries whose windows all passed resets_at by >24h are ignored on load.
        write_json(
            cache.path(),
            LIVE_QUOTAS,
            &PersistedLiveQuotas {
                codex: Some(fresh_snap(10.0)),
                claude: Some(stale_snap),
                gemini: None,
            },
        )
        .unwrap();
        let loaded = PersistedLiveQuotas::load(cache.path(), now);
        assert!(loaded.codex.is_some());
        assert!(loaded.claude.is_none());
        assert!(loaded.gemini.is_none());
    }

    #[test]
    #[ignore = "opt-in local performance check, reads the user's session logs"]
    fn real_log_timings() {
        let home = dirs::home_dir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let t = Instant::now();
        let service = Service::new(home.clone(), cache.path().into());
        let initial = service.snapshot();
        eprintln!("Cold dock: {:?}, {} agents", t.elapsed(), initial.len());
        let t = Instant::now();
        let mut index = Index::default();
        index.refresh(&home, cache.path(), Instant::now());
        let now = Local::now();
        let report = report(&index.sessions, Some(30), None, now);
        assert_eq!(
            report.tokens_total_with_cache,
            report.tokens_no_cache_read + report.input_cached_tokens
        );
        assert_eq!(
            report.daily.iter().map(|p| p.tokens).sum::<u64>(),
            report.tokens_no_cache_read
        );
        assert_eq!(report.daily.len(), 30);
        let dock = DockSnapshot {
            date: now.date_naive(),
            agents: report.monthly_agents,
        };
        write_json(cache.path(), DOCK, &dock).unwrap();
        eprintln!(
            "Indexed {} files in {:?}; {} sessions in 30 days.",
            index.files.len(),
            t.elapsed(),
            report.session_count
        );
        let t = Instant::now();
        let service = Service::new(home.clone(), cache.path().into());
        assert_eq!(service.snapshot().len(), dock.agents.len());
        eprintln!("Persisted dock: {:?}", t.elapsed());
        let t = Instant::now();
        index.refresh(&home, cache.path(), Instant::now());
        eprintln!("Incremental scan: {:?}", t.elapsed());
    }
}
