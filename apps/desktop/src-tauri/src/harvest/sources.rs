use super::{HarvestCounts, HarvestSourceInfo};
use crate::gemini_logs::{self, GeminiFormat};
use chrono::{DateTime, Local, NaiveDate};
use regex::Regex;
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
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

const SOURCES: [Source; 4] = [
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
    Source {
        id: "gemini",
        name: "Gemini",
        // Both Gemini layouts are discovered and deduplicated by gemini_logs.
        roots: &[],
        levels: &[],
        extension: "",
    },
];

#[derive(Default, Clone, Copy)]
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

    fn any_date(&self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    fn matches(&self, day: NaiveDate) -> bool {
        self.from.is_none_or(|from| day >= from) && self.to.is_none_or(|to| day <= to)
    }
}

struct GeminiLog {
    format: GeminiFormat,
    start: Option<String>,
}

pub(super) struct SessionFile {
    source: &'static Source,
    gemini: Option<GeminiLog>,
    filter: Filter,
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

fn visit_source(
    home: &Path,
    source: &Source,
    mut visit: impl FnMut(PathBuf, SystemTime, Option<GeminiLog>),
) {
    if source.id == "gemini" {
        for session in gemini_logs::sessions(home) {
            if let Ok(modified) = session
                .path
                .symlink_metadata()
                .and_then(|meta| meta.modified())
            {
                visit(
                    session.path,
                    modified,
                    Some(GeminiLog {
                        format: session.format,
                        start: session.start_time,
                    }),
                );
            }
        }
        return;
    }
    for root in source.roots {
        let dir = home.join(root);
        if directory_under(home, &dir) {
            collect(&dir, source.levels, source, &mut |path, time| {
                visit(path, time, None)
            });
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
        visit_source(home, source, |path, modified, gemini| {
            counts.total += 1;
            let matches = filter.any_date()
                || match &gemini {
                    Some(format) => open_file(home, &path)
                        .and_then(|file| gemini_excerpt(file, format, filter, 0, u64::MAX))
                        .is_some_and(|(_, matched)| matched),
                    None => filter.matches(DateTime::<Local>::from(modified).date_naive()),
                };
            if matches {
                counts.matching += 1;
                visit(SessionFile {
                    source,
                    gemini,
                    filter: *filter,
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
            visit_source(home, source, |_, _, _| count += 1);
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
            let session = if let Some(format) = &selected.gemini {
                gemini_excerpt(file, format, &selected.filter, snippets, bytes)
                    .map(|(session, _)| session)
            } else if selected.source.id == "granola" {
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
    read_jsonl(reader, bytes, at_eof, |record| {
        let msg = if codex {
            let payload = &record["payload"];
            if record["type"] == "session_meta" {
                session.project = project(&payload["cwd"]);
                return false;
            }
            if record["type"] != "response_item"
                || payload["type"] != "message"
                || payload["role"] != "user"
            {
                return false;
            }
            payload
        } else {
            if record["type"] != "user" || record["isMeta"] == true || record["isSidechain"] == true
            {
                return false;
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
                return true;
            }
        }
        false
    })
}

fn read_jsonl(
    reader: impl Read,
    bytes: u64,
    at_eof: bool,
    mut visit: impl FnMut(&Value) -> bool,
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
        if visit(&record) {
            break;
        }
    }
    Some(())
}

// Gemini CLI records a tool result as a synthetic user message. Text parts in
// that same message belong to the tool as well.
fn cli_tool_result(content: &Value) -> bool {
    content
        .as_array()
        .is_some_and(|parts| parts.iter().any(|part| !part["functionResponse"].is_null()))
}

fn gemini_text(content: &Value) -> Option<String> {
    // CLI may store expanded @file/MCP contents even without displayContent.
    // Both its interactive and ACP paths append these sections after the prompt.
    let parts = content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| {
            (part["type"].is_null() || part["type"] == "text") && part["thought"] != true
        })
        .filter_map(|part| part["text"].as_str());
    let mut visible = Vec::new();
    for text in content.as_str().into_iter().chain(parts) {
        let stop = [
            "--- Content from referenced files ---",
            "--- Content from referenced context ---",
        ]
        .iter()
        .filter_map(|marker| text.find(marker))
        .min();
        let prefix = &text[..stop.unwrap_or(text.len())];
        if !prefix.is_empty() && !instruction_text(prefix) && !prefix.contains("<system_note>") {
            visible.push(prefix);
        }
        if stop.is_some() {
            break;
        }
    }
    (!visible.is_empty()).then(|| visible.join("\n"))
}

// Each CLI file is a single JSON object. Visit messages individually, ignoring
// unrelated fields (including tools and their output) and stop after the sample.
#[derive(Deserialize)]
struct CliMessage {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    content: Value,
    #[serde(rename = "displayContent")]
    display_content: Option<Value>,
}

struct CliReader<'a>(&'a mut dyn FnMut(Option<&str>, &Value) -> bool);

impl<'de> DeserializeSeed<'de> for CliReader<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for CliReader<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a Gemini chat or its messages")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if key == "messages" {
                map.next_value_seed(CliReader(self.0))?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(msg) = seq.next_element::<CliMessage>()? {
            let visible = msg.display_content.as_ref().unwrap_or(&msg.content);
            if msg.kind == "user"
                && !cli_tool_result(&msg.content)
                && (self.0)(msg.timestamp.as_deref(), visible)
            {
                return Err(serde::de::Error::custom("sample complete"));
            }
        }
        Ok(())
    }
}

fn gemini_date_matches(filter: &Filter, time: Option<&str>, start: Option<&str>) -> bool {
    filter.any_date()
        || time
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .or_else(|| start.and_then(|s| DateTime::parse_from_rfc3339(s).ok()))
            .is_some_and(|t| filter.matches(t.with_timezone(&Local).date_naive()))
}

// The journal stores the original prompt separately when the CLI has added
// file contents or other context. Its display text survives patches to content.
struct VisibleTurn {
    time: Option<String>,
    snippet: Option<String>,
    has_display: bool,
    tool_result: bool,
}

fn read_cli_journal(
    file: File,
    log: &GeminiLog,
    filter: &Filter,
    limit: usize,
    session: &mut Session,
) -> Option<bool> {
    let extract = |content: &Value| {
        if limit == 0 {
            None
        } else {
            gemini_text(content).and_then(|text| snippet(&text))
        }
    };
    let (start, turns) = gemini_logs::replay(
        BufReader::new(file),
        |msg| {
            if msg["type"] != "user" {
                return None;
            }
            let display = msg.get("displayContent").filter(|v| !v.is_null());
            let tool_result = cli_tool_result(&msg["content"]);
            let visible = display.or_else(|| (!tool_result).then_some(&msg["content"]));
            Some(VisibleTurn {
                time: msg["timestamp"].as_str().map(str::to_owned),
                snippet: visible.and_then(extract),
                has_display: display.is_some(),
                tool_result,
            })
        },
        |turn, patch| {
            if let Some(turn) = turn {
                if let Some(content) = patch.get("content") {
                    turn.tool_result = cli_tool_result(content);
                    if !turn.has_display {
                        turn.snippet = (!turn.tool_result).then_some(content).and_then(extract);
                    }
                }
            }
        },
    )
    .ok()?;
    let start = start.as_deref().or(log.start.as_deref());
    let mut matched = false;
    for turn in turns.into_iter().flatten() {
        if turn.tool_result || !gemini_date_matches(filter, turn.time.as_deref(), start) {
            continue;
        }
        matched = true;
        if let Some(text) = turn.snippet {
            if !session.snippets.contains(&text) {
                session.snippets.push(text);
            }
        }
        if session.snippets.len() >= limit {
            break;
        }
    }
    Some(matched)
}

// A zero limit is the date-only count pass, even if there is too
// little text in a matching user turn to produce a memory card.
fn gemini_excerpt(
    file: File,
    log: &GeminiLog,
    filter: &Filter,
    limit: usize,
    bytes: u64,
) -> Option<(Session, bool)> {
    let mut matched = false;
    let mut session = Session {
        source: "Gemini",
        project: None,
        snippets: Vec::new(),
    };
    let mut complete = false;
    let mut on_user = |time: Option<&str>, content: &Value| {
        if !gemini_date_matches(filter, time, log.start.as_deref()) {
            return false;
        }
        matched = true;
        if limit > 0 {
            if let Some(text) = gemini_text(content).and_then(|text| snippet(&text)) {
                if !session.snippets.contains(&text) {
                    session.snippets.push(text);
                }
            }
        }
        complete = session.snippets.len() >= limit;
        complete
    };
    // A dated search must be able to reach a matching turn in the middle
    // of a long conversation. Otherwise the normal per-chat budget applies.
    let size = file.metadata().ok()?.len();
    let bytes = if filter.any_date() {
        size.min(bytes)
    } else {
        size
    };
    match log.format {
        GeminiFormat::CliJsonl => {
            // A later record may edit or remove any earlier turn.
            matched = read_cli_journal(file, log, filter, limit, &mut session)?;
        }
        GeminiFormat::Antigravity => {
            read_jsonl(file, bytes, bytes == size, |msg| {
                msg["type"] == "USER_INPUT" && on_user(msg["created_at"].as_str(), &msg["content"])
            })?;
        }
        GeminiFormat::Cli => {
            let mut parser =
                serde_json::Deserializer::from_reader(BufReader::new(file.take(bytes)));
            let result = (&mut parser).deserialize_map(CliReader(&mut on_user));
            if !complete {
                match result {
                    Ok(()) => parser.end().ok()?,
                    Err(error) if bytes < size && error.is_eof() => (),
                    Err(_) => return None,
                }
            }
        }
    }
    Some((session, matched))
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
            let gemini = write(
                home,
                &format!(".gemini/tmp/sample/chats/{name}.json"),
                &json!({"sessionId":name,"messages":[{"type":"user","content":title}]}).to_string(),
            );
            for path in [codex, claude, granola, gemini] {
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
    fn bounded_gemini_cli_keeps_complete_messages_and_reaches_dated_turns() {
        let home = tempfile::tempdir().unwrap();
        let chat = json!({"messages":[
            {"type":"user","content":"Первая договорённость перед встречей."},
            {"type":"gemini","content":"x".repeat(1024)},
            {"type":"user","timestamp":"2026-06-20T12:00:00Z","content":"Последняя договорённость по итогам встречи."}
        ]});
        let path = write(home.path(), "chat.json", &chat.to_string());
        let log = GeminiLog {
            format: GeminiFormat::Cli,
            start: None,
        };
        let extract = |filter| {
            gemini_excerpt(File::open(&path).unwrap(), &log, &filter, 2, 200)
                .unwrap()
                .0
                .snippets
        };
        assert_eq!(
            extract(Filter::default()),
            ["Первая договорённость перед встречей."]
        );
        let dated = Filter::new(None, Some("2026-06-19"), Some("2026-06-21")).unwrap();
        assert_eq!(
            extract(dated),
            ["Последняя договорённость по итогам встречи."]
        );
    }

    #[test]
    fn gemini_cli_harvest_preserves_the_displayed_prompt() {
        let home = tempfile::tempdir().unwrap();
        let chat = json!({"messages":[
            {"type":"user", "displayContent":[{"text":"Изучи @brief перед встречей."}],
             "content":[{"text":"Приватный текст из файла."}]},
            {"type":"user", "displayContent":[], "content":"Ещё один закрытый фрагмент."},
            {"type":"user", "content":[{"text":"Прочитай @memo перед обсуждением."},
              {"text":"\n--- Content from referenced files ---"}, {"text":"Вложение пользователя."}]},
            {"type":"user", "content":"Проверь ссылку на документ.\n--- Content from referenced context ---\nПриватные данные."},
            {"type":"user", "content":[{"functionResponse":{"name":"read_file"}},{"text":"Закрытый вывод инструмента."}]}
        ]});
        let path = write(home.path(), "chat.json", &chat.to_string());
        let log = GeminiLog {
            format: GeminiFormat::Cli,
            start: None,
        };
        let (session, matched) = gemini_excerpt(
            File::open(path).unwrap(),
            &log,
            &Filter::default(),
            10,
            u64::MAX,
        )
        .unwrap();
        assert!(matched);
        assert_eq!(
            session.snippets,
            [
                "Изучи @brief перед встречей.",
                "Прочитай @memo перед обсуждением.",
                "Проверь ссылку на документ."
            ]
        );
    }

    #[test]
    fn gemini_cli_journal_harvest_uses_final_visible_turns_and_dates() {
        let home = tempfile::tempdir().unwrap();
        let rows = [
            json!({"sessionId":"fixture","projectHash":"demo","startTime":"2026-06-20T12:00:00Z"}),
            json!({"id":"a","type":"user","content":"Закрытое вложение из файла.","displayContent":"Проверь @brief перед встречей."}),
            json!({"$patch":{"id":"a","content":"Обновлённое закрытое вложение."}}),
            json!({"id":"b","type":"user","content":"Старое сообщение пользователя."}),
            json!({"id":"b","type":"user","content":"Промежуточное сообщение пользователя."}),
            json!({"$patch":{"updates":[{"id":"b","content":"Сохрани решение token=demo-fixture"}]}}),
            json!({"id":"c","type":"user","timestamp":"2026-02-05T12:00:00Z","content":"Встреча за другой период."}),
            json!({"id":"tool","type":"user","timestamp":"2026-03-05T12:00:00Z","content":[{"functionResponse":{"name":"shell"}},{"text":"Личный результат выполнения."}]}),
            json!({"id":"d","type":"gemini","content":"Ответ модели."}),
            json!({"id":"e","type":"user","timestamp":"2026-03-05T12:00:00Z","content":"Пользователь отменил эту запись."}),
            json!({"$rewindTo":"d"}),
        ];
        let path = write(home.path(), "chat.jsonl", &jsonl(&rows));
        let log = GeminiLog {
            format: GeminiFormat::CliJsonl,
            start: None,
        };
        let extract = |filter, limit| {
            gemini_excerpt(File::open(&path).unwrap(), &log, &filter, limit, 10).unwrap()
        };
        let june = Filter::new(None, Some("2026-06-19"), Some("2026-06-21")).unwrap();
        let (session, matched) = extract(june, 10);
        assert!(matched);
        assert_eq!(
            session.snippets,
            ["Проверь @brief перед встречей.", "Сохрани решение [скрыто]"]
        );
        let march = Filter::new(None, Some("2026-03-04"), Some("2026-03-06")).unwrap();
        assert!(!extract(march, 0).1);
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
