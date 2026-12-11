use super::{HarvestCounts, HarvestSourceInfo};
use chrono::{DateTime, Local, NaiveDate};
use regex::Regex;
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

pub(super) struct Session {
    pub(super) source: &'static str,
    pub(super) project: Option<String>,
    pub(super) snippets: Vec<String>,
}

struct Source {
    id: &'static str,
    name: &'static str,
    roots: &'static [&'static str],
    // A width of zero accepts any project directory; date components use exact widths.
    levels: &'static [usize],
    extension: &'static str,
}

const SOURCES: [Source; 3] = [
    Source {
        id: "codex",
        name: "Codex",
        roots: &[".codex/sessions"],
        levels: &[4, 2, 2],
        extension: "jsonl",
    },
    Source {
        id: "claude",
        name: "Claude Code",
        roots: &[".claude/projects"],
        levels: &[0],
        extension: "jsonl",
    },
    Source {
        id: "granola",
        name: "Granola",
        roots: &[
            "Documents/Granola",
            "Granola",
            "Notes/Granola",
            "brain/00-inbox/granola",
        ],
        levels: &[],
        extension: "md",
    },
];

#[derive(Default)]
pub(super) struct Filter {
    cap: Option<usize>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
}

impl Filter {
    pub(super) fn new(
        cap: Option<usize>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> crate::Result<Self> {
        fn date(value: &str) -> crate::Result<NaiveDate> {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .filter(|date| date.format("%Y-%m-%d").to_string() == value && value.len() == 10)
                .ok_or_else(|| "Введите дату в формате ГГГГ-ММ-ДД.".into())
        }
        let from = from.map(date).transpose()?;
        let to = to.map(date).transpose()?;
        if from.zip(to).is_some_and(|(start, end)| start > end) {
            return Err("Дата окончания раньше даты начала.".into());
        }
        Ok(Self { cap, from, to })
    }

    fn matches(&self, modified: SystemTime) -> bool {
        if self.from.is_none() && self.to.is_none() {
            return true;
        }
        let day = DateTime::<Local>::from(modified).date_naive();
        self.from.is_none_or(|from| day >= from) && self.to.is_none_or(|to| day <= to)
    }
}

pub(super) struct SessionFile {
    source: &'static Source,
    modified: SystemTime,
    path: PathBuf,
}

// Check every directory under the supplied home, including parents of the configured roots.
fn directory_under(home: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else {
        return false;
    };
    let mut dir = home.to_owned();
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return false;
    }
    for component in relative.components() {
        dir.push(component);
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return false;
        }
    }
    true
}

fn collect(
    dir: &Path,
    levels: &[usize],
    source: &Source,
    visit: &mut impl FnMut(PathBuf, SystemTime),
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if let Some((&width, rest)) = levels.split_first() {
            let name = entry.file_name();
            if kind.is_dir()
                && (width == 0
                    || name
                        .to_str()
                        .is_some_and(|s| s.len() == width && s.bytes().all(|b| b.is_ascii_digit())))
            {
                collect(&path, rest, source, visit);
            }
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(source.extension))
        {
            let Ok(meta) = entry.metadata() else { continue };
            if source.id == "claude" && meta.len() == 0 {
                continue;
            }
            if let Ok(modified) = meta.modified() {
                visit(path, modified);
            }
        }
    }
}

fn visit_source(home: &Path, source: &Source, mut visit: impl FnMut(PathBuf, SystemTime)) {
    for root in source.roots {
        let dir = home.join(root);
        if directory_under(home, &dir) {
            collect(&dir, source.levels, source, &mut visit);
        }
    }
}

fn matching(
    home: &Path,
    ids: &[String],
    filter: &Filter,
    mut visit: impl FnMut(SessionFile),
) -> HarvestCounts {
    let mut counts = HarvestCounts::default();
    for source in SOURCES.iter().filter(|s| ids.iter().any(|id| id == s.id)) {
        visit_source(home, source, |path, modified| {
            counts.total += 1;
            if filter.matches(modified) {
                counts.matching += 1;
                visit(SessionFile {
                    source,
                    modified,
                    path,
                });
            }
        });
    }
    if let Some(cap) = filter.cap {
        counts.matching = counts.matching.min(cap);
    }
    counts
}

pub(super) fn counts(home: &Path, ids: &[String], filter: &Filter) -> HarvestCounts {
    matching(home, ids, filter, |_| {})
}

pub(super) fn files(home: &Path, ids: &[String], filter: &Filter) -> Vec<SessionFile> {
    let mut files = Vec::new();
    let counts = matching(home, ids, filter, |file| files.push(file));
    files.sort_unstable_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    files.truncate(counts.matching);
    files
}

fn hint(source: &Source, count: usize) -> String {
    let meetings = source.id == "granola";
    if count == 0 {
        return if meetings {
            "Пока нет сохранённых встреч"
        } else {
            "Пока нет сохранённых чатов"
        }
        .into();
    }
    let forms = if meetings {
        ["встреча", "встречи", "встреч"]
    } else {
        ["чат", "чата", "чатов"]
    };
    let index = match (count % 100, count % 10) {
        (11..=14, _) => 2,
        (_, 1) => 0,
        (_, 2..=4) => 1,
        _ => 2,
    };
    format!("На устройстве {count} {}", forms[index])
}

pub(super) fn inventory(home: &Path) -> Vec<HarvestSourceInfo> {
    SOURCES
        .iter()
        .map(|source| {
            let mut count = 0;
            visit_source(home, source, |_, _| count += 1);
            HarvestSourceInfo {
                id: source.id.into(),
                name: source.name.into(),
                hint: hint(source, count),
                session_count: count,
                available: count > 0,
            }
        })
        .collect()
}

fn open_file(home: &Path, path: &Path) -> Option<File> {
    if !directory_under(home, path.parent()?) || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    file.metadata().ok()?.is_file().then_some(file)
}

// Bound IO per chat while reserving room to inspect every selected file.
// Small batches retain the full 8 MiB window; 1,400 chats share ~96 MiB.
const BATCH_BYTES: usize = 96 * 1024 * 1024;
fn byte_budget(count: usize) -> u64 {
    (BATCH_BYTES / count.max(1)).clamp(16 * 1024, 8 * 1024 * 1024) as u64
}

pub(super) fn read_sessions(
    home: &Path,
    files: &[SessionFile],
    mut on_read: impl FnMut(usize),
) -> Vec<Session> {
    let mut sessions = Vec::new();
    let bytes = byte_budget(files.len());
    let snippets = (2400 / files.len().max(1)).clamp(3, 24);
    for selected in files {
        if let Some(file) = open_file(home, &selected.path) {
            let session = if selected.source.id == "granola" {
                meeting(file, &selected.path, bytes.min(64 * 1024))
            } else {
                chat(file, selected.source, bytes, snippets)
            };
            if let Some(session) = session {
                sessions.push(session);
                on_read(sessions.len());
            }
        }
    }
    sessions
}

const HIDDEN: &str = "[скрыто]";

pub(super) fn sanitize(text: &str) -> String {
    // Scrub structured credentials first. An assignment can contain a whole PEM
    // or Bearer value; consuming its first word would expose the remainder.
    static PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [
            r"(?is:-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z))",
            r#"(?i:(?:[a-z][a-z0-9+.\-]*)?://[^\s/:@]*:[^\s/@]+@)"#,
            r"sk-[A-Za-z0-9_-]{12,}|gh[po]_[A-Za-z0-9]{12,}|AIza[A-Za-z0-9_-]{16,}|xox[baprs]-[A-Za-z0-9_-]+",
            r"(?i:\bBearer\s+[A-Za-z0-9._~+/=-]+)",
            r#"(?i:[\w.-]*(?:password|passwd|pwd|token|api[_-]?key|secret)[\w.-]*["']?\s*[:=]\s*(?:"(?:\\.|[^"\\])*(?:"|\z)|'(?:\\.|[^'\\])*(?:'|\z)|[^\s]+))"#,
        ].iter().map(|p| Regex::new(p).expect("valid harvest secret pattern")).collect()
    });
    let mut result = text.to_owned();
    for pattern in PATTERNS.iter() {
        if let std::borrow::Cow::Owned(redacted) = pattern.replace_all(&result, HIDDEN) {
            result = redacted;
        }
    }
    result
}

fn project(cwd: &Value) -> Option<String> {
    let path = sanitize(cwd.as_str()?);
    Some(
        Path::new(&path)
            .file_name()?
            .to_str()?
            .chars()
            .take(100)
            .collect(),
    )
}

fn user_text(content: &Value, codex: bool) -> Option<String> {
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    let parts: Vec<_> = content
        .as_array()?
        .iter()
        .filter_map(|block| match block["type"].as_str()? {
            "text" => block["text"].as_str(),
            "input_text" if codex => block["text"].as_str(),
            _ => None,
        })
        .filter(|text| !instruction_text(text))
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn instruction_text(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    [
        "<system-reminder",
        "<command-message",
        "<command-name",
        "<local-command",
        "<environment_context",
        "<instructions>",
        "# bandito",
        "# agents.md",
        "<tool_result",
        "<turn_aborted",
        "<user_instructions",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || lower.starts_with("agents.md")
}

fn technical_line(line: &str) -> bool {
    let s = line.trim();
    [
        "```",
        "~~~",
        "{",
        "[\"",
        "[{",
        "//",
        "fn ",
        "pub fn ",
        "def ",
        "class ",
        "function ",
        "const ",
        "let ",
        "import ",
        "use ",
        "Traceback (",
        "File \"",
        "at ",
        "$ ",
        "error[",
        "error:",
        "ERROR ",
        "WARN ",
        "INFO ",
        "DEBUG ",
        "[ERROR]",
        "[INFO]",
        "[WARN]",
    ]
    .iter()
    .any(|prefix| s.starts_with(prefix))
        || s.ends_with(';')
        || s.ends_with('{')
        || s == "}"
        || s.contains(" => ")
        || s.contains(" | ")
        || s.get(..10).is_some_and(|date| {
            date.as_bytes().get(4) == Some(&b'-')
                && date.as_bytes().get(7) == Some(&b'-')
                && date.as_bytes()[..4].iter().all(u8::is_ascii_digit)
        })
}

fn snippet(raw: &str) -> Option<String> {
    if instruction_text(raw) {
        return None;
    }
    let clean = sanitize(raw);
    let mut fenced = None;
    let mut prose = Vec::new();
    for line in clean.lines().map(str::trim) {
        if let Some(marker) = ["```", "~~~"].into_iter().find(|m| line.starts_with(m)) {
            if fenced.is_none() {
                fenced = Some(marker);
            } else if fenced == Some(marker) {
                fenced = None;
            }
            continue;
        }
        if fenced.is_none() && !line.is_empty() && !technical_line(line) {
            prose.push(line);
        }
    }
    let text = prose.join(" ");
    let len = text.chars().count();
    if text.split_whitespace().nth(1).is_none()
        || text.chars().filter(|c| c.is_alphabetic()).take(5).count() < 5
    {
        return None;
    }
    if len > 1200 {
        Some(text.chars().take(350).collect())
    } else {
        Some(text)
    }
}

fn chat(mut file: File, source: &Source, bytes: u64, limit: usize) -> Option<Session> {
    let mut session = Session {
        source: source.name,
        project: None,
        snippets: Vec::new(),
    };
    let size = file.metadata().ok()?.len();
    let codex = source.id == "codex";
    if size <= bytes {
        read_messages(&mut file, size, true, codex, &mut session, limit)?;
    } else {
        // A long conversation often starts with setup and ends with decisions.
        // Split the byte allowance between both ends and parse only whole records.
        let tail = bytes / 2;
        read_messages(
            &mut file,
            bytes - tail,
            false,
            codex,
            &mut session,
            limit.div_ceil(2),
        )?;
        file.seek(SeekFrom::Start(size - tail - 1)).ok()?;
        let mut reader = BufReader::new(file.take(tail + 1));
        reader.skip_until(b'\n').ok()?;
        read_messages(reader, tail, true, codex, &mut session, limit)?;
    }
    Some(session)
}

fn read_messages(
    reader: impl Read,
    bytes: u64,
    at_eof: bool,
    codex: bool,
    session: &mut Session,
    limit: usize,
) -> Option<()> {
    const LINE_BYTES: usize = 256 * 1024;
    let mut reader = BufReader::new(reader.take(bytes));
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = (&mut reader)
            .take(LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut line)
            .ok()?;
        if size == 0 || (!at_eof && size <= LINE_BYTES && !line.ends_with(b"\n")) {
            break;
        }
        if size > LINE_BYTES {
            if line.last() != Some(&b'\n') {
                reader.skip_until(b'\n').ok()?;
            }
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        let msg = if codex {
            let payload = &record["payload"];
            if record["type"] == "session_meta" {
                session.project = project(&payload["cwd"]);
                continue;
            }
            if record["type"] != "response_item"
                || payload["type"] != "message"
                || payload["role"] != "user"
            {
                continue;
            }
            payload
        } else {
            if record["type"] != "user" || record["isMeta"] == true || record["isSidechain"] == true
            {
                continue;
            }
            if session.project.is_none() {
                session.project = project(&record["cwd"]);
            }
            &record["message"]
        };
        if let Some(s) = user_text(&msg["content"], codex).and_then(|s| snippet(&s)) {
            if !session.snippets.contains(&s) {
                session.snippets.push(s);
            }
            if session.snippets.len() >= limit {
                break;
            }
        }
    }
    Some(())
}

fn meeting(file: File, path: &Path, budget: u64) -> Option<Session> {
    let mut bytes = Vec::new();
    file.take(budget).read_to_end(&mut bytes).ok()?;
    let clean = sanitize(&String::from_utf8_lossy(&bytes));
    let snippets = meeting_excerpt(&clean, path).into_iter().collect();
    Some(Session {
        source: "Granola",
        project: None,
        snippets,
    })
}

fn meeting_excerpt(clean: &str, path: &Path) -> Option<String> {
    let mut lines = clean.trim_start_matches('\u{feff}').lines().peekable();
    if lines.peek().is_some_and(|line| line.trim() == "---") {
        lines.next();
        if !lines.any(|line| matches!(line.trim(), "---" | "...")) {
            return None;
        }
    }
    let mut title = None;
    let mut body = Vec::new();
    for line in lines.map(str::trim).filter(|line| !line.is_empty()) {
        if title.is_none() {
            if let Some(heading) = line.strip_prefix("# ").filter(|s| !s.trim().is_empty()) {
                title = Some(heading.trim().to_owned());
                continue;
            }
        }
        body.push(line);
    }
    if title.is_none() && body.is_empty() {
        return None;
    }
    let title =
        title.unwrap_or_else(|| sanitize(&path.file_stem().unwrap_or_default().to_string_lossy()));
    let title: String = title.chars().take(150).collect();
    let excerpt: String = body.join("\n").chars().take(400).collect();
    let text = if excerpt.is_empty() {
        title
    } else {
        format!("{title}\n{excerpt}")
    };
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{Duration, UNIX_EPOCH};

    fn write(home: &Path, relative: &str, text: &str) -> PathBuf {
        let path = home.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn read_all(home: &Path, ids: &[String]) -> Vec<Session> {
        read_sessions(home, &files(home, ids, &Filter::default()), |_| {})
    }

    fn jsonl(records: &[Value]) -> String {
        records
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn codex_message(role: &str, content: Value) -> Value {
        json!({"type":"response_item","payload":{"type":"message","role":role,"content":content}})
    }

    #[test]
    fn redacts_credentials_before_any_clipping() {
        for credential in [
            "sk-1234_1234-1234",
            "ghp_123456789012",
            "gho_123456789012",
            "AIza1234567890123456",
            "xoxb-111-testfixture",
            "Bearer abc.def+/ghi=",
            "TOKEN=Bearer abc.def+/ghi=",
            "MY_DB_PASSWORD=\"a long value\"",
            "refresh_token: 'a b c'",
            "token=abc,def;ghi",
            "://user:pass@",
            "token=-----BEGIN OPENSSH PRIVATE KEY-----\nexample\n-----END OPENSSH PRIVATE KEY-----",
            "-----BEGIN PRIVATE KEY-----\nexample",
        ] {
            assert_eq!(sanitize(credential), HIDDEN, "{credential}");
        }
        assert_eq!(
            sanitize("ссылка postgres://test:fake_p%40ss@localhost/demo"),
            "ссылка [скрыто]localhost/demo"
        );
        assert_eq!(
            sanitize("redis://:fixture_password@localhost"),
            "[скрыто]localhost"
        );
        let intent = format!(
            "{}ghp_123456789012 {}",
            "а".repeat(345),
            "пример ".repeat(150)
        );
        let clipped = snippet(&intent).unwrap();
        assert_eq!(clipped.chars().count(), 350);
        assert!(!clipped.contains("ghp_"));
    }

    #[test]
    fn reads_only_user_messages_and_sanitizes_projects_and_meetings() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        write(
            home,
            ".codex/sessions/2026/01/02/a.jsonl",
            &jsonl(&[
                json!({"type":"session_meta","payload":{"cwd":"/work/ghp_123456789012"}}),
                codex_message("assistant", json!("private assistant answer")),
                codex_message("user", json!("# AGENTS.md instructions for /demo")),
                codex_message("user", json!("AGENTS.md instructions for /demo")),
                codex_message("user", json!("<environment_context>hidden environment")),
                codex_message("user", json!("# Bandito\nrule to ignore")),
                json!({"type":"event_msg","payload":{"type":"user_message","message":"ignore this event"}}),
                codex_message(
                    "user",
                    json!([{"type":"input_text","text":"Собери пробную версию"},{"type":"text","text":"для команды"},{"type":"input_image","text":"ignore image"}]),
                ),
                codex_message("user", json!("Проверь запуск без сети")),
            ]),
        );
        write(
            home,
            ".claude/projects/demo/a.jsonl",
            &jsonl(&[
                json!({"type":"user","cwd":"/work/demo","message":{"content":[{"type":"tool_result","content":"ignore tool text"}]}}),
                json!({"type":"user","message":{"content":"<system-reminder>ignore system"}}),
                json!({"type":"user","message":{"content":"<command-message>ignore command"}}),
                json!({"type":"user","message":{"content":"да"}}),
                json!({"type":"user","message":{"content":"ERROR stdout should be skipped"}}),
                json!({"type":"user","message":{"content":[{"type":"text","text":"Мы всегда проверяем локальный режим"},{"type":"tool_result","content":"ignore this tool output"}]}}),
                json!({"type":"user","message":{"content":"Обнови тестовые данные\n```rust\nprintln!(\"debug\");\n```"}}),
            ]),
        );
        write(home, "brain/00-inbox/granola/meeting.md", &format!("---\ntags: hidden metadata\n---\n# Обсуждаем ghp_123456789012\n{}gho_123456789012{}", "б".repeat(396), "в".repeat(30)));
        write(
            home,
            "Documents/Granola/sk-000000000000.md",
            "Встречаемся в пятницу",
        );
        let mut all = read_all(home, &["codex".into(), "claude".into(), "granola".into()]);
        all.sort_by_key(|s| SOURCES.iter().position(|source| source.name == s.source));
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].source, "Codex");
        assert_eq!(all[0].project.as_deref(), Some(HIDDEN));
        assert_eq!(
            all[0].snippets,
            [
                "Собери пробную версию для команды",
                "Проверь запуск без сети"
            ]
        );
        assert_eq!(all[1].source, "Claude Code");
        assert_eq!(all[1].project.as_deref(), Some("demo"));
        assert_eq!(
            all[1].snippets,
            [
                "Мы всегда проверяем локальный режим",
                "Обнови тестовые данные"
            ]
        );
        let notes: Vec<_> = all[2..].iter().map(|s| s.snippets[0].as_str()).collect();
        assert!(notes.contains(&"[скрыто]\nВстречаемся в пятницу"));
        let meeting = notes
            .iter()
            .find(|s| s.starts_with("Обсуждаем [скрыто]\n"))
            .unwrap();
        assert_eq!(meeting.split_once('\n').unwrap().1.chars().count(), 400);
        assert!(!meeting.contains("gho_"));
        assert_eq!(read_all(home, &["claude".into()]).len(), 1);
        assert!(read_all(home, &[]).is_empty());
    }

    #[test]
    fn counts_all_files_and_limits_reads_by_mtime() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        for i in 0..30 {
            let title = format!("Test session number {i}");
            // Name order opposes mtime order.
            let name = format!("{:02}", 30 - i);
            let codex = write(
                home,
                &format!(".codex/sessions/2026/01/01/{name}.jsonl"),
                &codex_message("user", json!(title)).to_string(),
            );
            let claude = write(
                home,
                &format!(".claude/projects/work/{name}.jsonl"),
                &json!({"type":"user","message":{"content":title}}).to_string(),
            );
            let root = SOURCES[2].roots[i % 4];
            let granola = write(home, &format!("{root}/{name}.md"), &format!("# {title}"));
            for path in [codex, claude, granola] {
                File::open(path)
                    .unwrap()
                    .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000 + i as u64))
                    .unwrap();
            }
        }
        write(home, ".claude/projects/work/empty.jsonl", "");
        write(home, ".codex/sessions/other/01/01/fake.jsonl", "{}");
        for info in inventory(home) {
            assert!(info.available);
            assert_eq!(info.session_count, 30);
            assert!(info.hint.contains("30 "));
            let cap = 12;
            let files = files(
                home,
                &[info.id],
                &Filter::new(Some(cap), None, None).unwrap(),
            );
            let sessions = read_sessions(home, &files, |_| {});
            assert_eq!(sessions.len(), cap);
            assert_eq!(sessions[0].snippets, ["Test session number 29"]);
            assert_eq!(
                sessions[cap - 1].snippets,
                [format!("Test session number {}", 30 - cap)]
            );
        }
    }

    #[test]
    fn counts_and_selects_the_global_newest_with_inclusive_local_calendar_dates() {
        use chrono::TimeZone;
        let home = tempfile::tempdir().unwrap();
        let dates = [
            ("Granola/before.md", 1, 23, 59, 59),
            (".claude/projects/example/first.jsonl", 2, 0, 0, 0),
            (".codex/sessions/2026/01/01/second.jsonl", 2, 23, 59, 59),
            ("Granola/last.md", 3, 0, 0, 0),
        ];
        for (name, day, h, m, s) in dates {
            let file = write(home.path(), name, "example");
            let time = Local.with_ymd_and_hms(2026, 1, day, h, m, s).unwrap();
            File::open(&file)
                .unwrap()
                .set_modified(time.into())
                .unwrap();
        }
        let all = [
            "codex".into(),
            "claude".into(),
            "granola".into(),
            "codex".into(),
        ];
        for (cap, from, to, names) in [
            (
                None,
                Some("2026-01-02"),
                Some("2026-01-02"),
                vec!["second.jsonl", "first.jsonl"],
            ),
            (Some(2), None, None, vec!["last.md", "second.jsonl"]),
            (None, Some("2026-01-03"), None, vec!["last.md"]),
            (None, None, Some("2026-01-01"), vec!["before.md"]),
            (Some(0), None, None, vec![]),
        ] {
            let filter = Filter::new(cap, from, to).unwrap();
            let count = counts(home.path(), &all, &filter);
            let selected = files(home.path(), &all, &filter);
            assert_eq!((count.matching, count.total), (names.len(), 4));
            assert_eq!(
                selected
                    .iter()
                    .map(|f| f.path.file_name().unwrap().to_str().unwrap())
                    .collect::<Vec<_>>(),
                names
            );
        }
        for bad in [
            "2026-1-2",
            "2026-02-29",
            "",
            "2026/01/02",
            "2026-01-02T00:00",
        ] {
            assert!(Filter::new(None, Some(bad), None).is_err());
        }
        assert!(Filter::new(None, Some("2026-01-03"), Some("2026-01-02")).is_err());
    }

    #[test]
    fn large_chat_reads_complete_messages_from_both_ends_within_its_batch_budget() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let start = codex_message("user", json!("Начали проект сада."));
        let end = codex_message("user", json!("Утвердили финальный список растений."));
        let path = write(temp.path(), "chat.jsonl", &format!("{start}\n"));
        let mut file = OpenOptions::new()
            .append(false)
            .write(true)
            .open(&path)
            .unwrap();
        file.seek(SeekFrom::Start(128 * 1024 * 1024)).unwrap();
        write!(file, "\n{end}").unwrap();
        let budget = byte_budget(1400);
        assert!(budget * 1400 <= BATCH_BYTES as u64);
        let result = chat(File::open(path).unwrap(), &SOURCES[0], budget, 3).unwrap();
        assert_eq!(
            result.snippets,
            [
                "Начали проект сада.",
                "Утвердили финальный список растений."
            ]
        );
    }

    #[test]
    fn counts_read_files_even_without_useful_text_and_resumes_after_oversize_lines() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        write(home, ".codex/sessions/2026/01/02/empty.jsonl", "");
        write(
            home,
            ".claude/projects/demo/control.jsonl",
            &json!({"type":"user","message":{"content":"<system-reminder>internal"}}).to_string(),
        );
        write(home, "Granola/empty.md", "---\ntags: []\n---\n");
        let oversized = "x".repeat(270 * 1024);
        let records = format!(
            "{oversized}\n{}",
            codex_message("user", json!("Проверяем запуск приложения офлайн"))
        );
        write(home, ".codex/sessions/2026/01/02/large.jsonl", &records);
        let sessions = read_all(home, &["codex".into(), "claude".into(), "granola".into()]);
        assert_eq!(sessions.len(), 4);
        assert_eq!(sessions.iter().filter(|s| s.snippets.is_empty()).count(), 3);
        assert!(sessions
            .iter()
            .any(|s| s.snippets == ["Проверяем запуск приложения офлайн"]));
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinks_at_root_directory_and_file() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let file = write(
            outside.path(),
            "projects/demo/leak.jsonl",
            r#"{"type":"user","message":{"content":"do not harvest this"}}"#,
        );
        symlink(outside.path(), home.path().join(".claude")).unwrap();
        fs::create_dir_all(home.path().join(".codex/sessions/2026/01")).unwrap();
        symlink(
            file.parent().unwrap(),
            home.path().join(".codex/sessions/2026/01/01"),
        )
        .unwrap();
        fs::create_dir(home.path().join("Granola")).unwrap();
        symlink(file, home.path().join("Granola/leak.md")).unwrap();
        assert!(inventory(home.path())
            .iter()
            .all(|s| !s.available && s.session_count == 0));
        assert!(read_all(
            home.path(),
            &["codex".into(), "claude".into(), "granola".into()]
        )
        .is_empty());
    }
}
