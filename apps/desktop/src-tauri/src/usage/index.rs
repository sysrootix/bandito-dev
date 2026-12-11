use super::{parser, quota_status, report, AgentUsageSummary, Totals, UsageReport};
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
const INDEX: &str = "sessions-v1.json";
const DOCK: &str = "dock-v1.json";
const SOURCES: [(&str, &str, u8); 2] = [
    ("codex", ".codex/sessions", 3),
    ("claude", ".claude/projects", 1),
];

#[derive(Default)]
pub(super) struct SessionDay {
    pub users: u64,
    pub assistants: u64,
    pub models: BTreeMap<String, Totals>,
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
    size: u64,
    mtime: SystemTime,
    parsed: ParsedSession,
}

type Files = BTreeMap<PathBuf, CachedFile>;

#[derive(Default)]
struct Index {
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

pub(crate) struct Service {
    home: PathBuf,
    dir: PathBuf,
    index: Mutex<Index>,
    dock: Mutex<Vec<AgentUsageSummary>>,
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

fn normalize(files: &Files, home: &Path) -> Sessions {
    let claude = home.join(".claude/projects");
    let mut sessions = Vec::with_capacity(files.len());
    // Forks and resumed Claude chats can repeat a completed message across files.
    let mut winners = HashMap::<&str, (usize, &ClaudeMessage)>::new();
    for (path, file) in files {
        let parsed = &file.parsed;
        let is_claude = path.starts_with(&claude);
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
            for ((date, model), tokens) in &parsed.buckets {
                days.entry(date.clone())
                    .or_default()
                    .models
                    .insert(model.clone(), Totals::from_usage(tokens, model));
            }
        }
        sessions.push(Session {
            agent: if is_claude { "claude" } else { "codex" },
            days,
            started: parsed.started.clone(),
            quota: parsed.quota.clone(),
        });
    }
    for (idx, msg) in winners.into_values() {
        let day = sessions[idx].days.entry(msg.day.clone()).or_default();
        day.assistants += 1;
        day.models
            .entry(msg.model.clone())
            .or_default()
            .add(&Totals::from_usage(&msg.usage, &msg.model));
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
        for (agent, rel, depth) in SOURCES {
            visit_jsonl(&home.join(rel), depth, &mut |path| {
                let Ok(meta) = fs::metadata(&path) else {
                    return;
                };
                let Ok(mtime) = meta.modified() else { return };
                let size = meta.len();
                present.insert(path.clone());
                if self
                    .files
                    .get(&path)
                    .is_some_and(|c| c.size == size && c.mtime == mtime)
                {
                    return;
                }
                let Ok(file) = File::open(&path) else { return };
                let reader = BufReader::with_capacity(128 * 1024, file);
                let parsed = if agent == "codex" {
                    parser::parse_codex(reader)
                } else {
                    parser::parse_claude(reader)
                };
                if let Ok(parsed) = parsed {
                    self.files.insert(
                        path,
                        CachedFile {
                            size,
                            mtime,
                            parsed,
                        },
                    );
                    changed = true;
                }
            });
        }
        let before = self.files.len();
        self.files.retain(|path, _| present.contains(path));
        changed |= before != self.files.len();
        if changed || first {
            self.sessions = normalize(&self.files, home);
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
        .and_then(|q| quota_status(&q, now));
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
        (has_claude, "claude", "Claude", None),
    ]
    .into_iter()
    .filter(|(found, ..)| *found)
    .map(|(_, id, name, quota)| AgentUsageSummary {
        id: id.into(),
        name: name.into(),
        brand: id.into(),
        cost_usd: 0.,
        share_percent: 0.,
        tokens_no_cache_read: 0,
        cache_hit_rate: 0.,
        session_count: 0,
        quota,
        pending: true,
    })
    .collect()
}

impl Service {
    fn new(home: PathBuf, dir: PathBuf) -> Self {
        let saved = read_json::<DockSnapshot>(&dir.join(DOCK))
            .filter(|s| s.date == Local::now().date_naive());
        let dock = saved
            .map(|s| s.agents)
            .unwrap_or_else(|| initial_dock(&home));
        Self {
            home,
            dir,
            index: Mutex::default(),
            dock: Mutex::new(dock),
            refreshing: false.into(),
        }
    }

    fn snapshot(&self) -> Vec<AgentUsageSummary> {
        self.dock.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(super) fn refresh(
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
        let result = report(&index.sessions, days, agent, now);
        let agents = result.monthly_agents.clone();
        *self.dock.lock().unwrap_or_else(|e| e.into_inner()) = agents.clone();
        let _ = write_json(
            &self.dir,
            DOCK,
            &DockSnapshot {
                date: now.date_naive(),
                agents: agents.clone(),
            },
        );
        let _ = app.emit("usage-updated", agents);
        Ok(result)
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
    let current = svc.snapshot();
    if !svc.refreshing.swap(true, Ordering::AcqRel) {
        tauri::async_runtime::spawn_blocking(move || {
            let requested = Instant::now();
            let fresh = svc.index.lock().is_ok_and(|i| {
                i.last_scan
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
            });
            if !fresh {
                let _ = svc.refresh(&app, Some(30), None, requested);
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
