mod replay;
pub(crate) use replay::replay;

use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GeminiFormat {
    Antigravity,
    Cli,
    CliJsonl,
}

pub(crate) struct GeminiSession {
    pub path: PathBuf,
    pub format: GeminiFormat,
    pub start_time: Option<String>,
}

fn directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

fn entries(path: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(path).into_iter().flatten().flatten()
}

fn subdirectories(path: &Path) -> impl Iterator<Item = PathBuf> {
    entries(path).filter_map(|e| e.file_type().ok()?.is_dir().then(|| e.path()))
}

fn candidates(home: &Path) -> impl Iterator<Item = (PathBuf, GeminiFormat)> {
    let root = home.join(".gemini");
    let agy = root.join("antigravity-cli");
    let brain = agy.join("brain");
    let tmp = root.join("tmp");
    let real_root = directory(&root);
    let transcripts = (real_root && directory(&agy) && directory(&brain))
        .then(|| subdirectories(&brain))
        .into_iter()
        .flatten()
        .filter_map(|session| {
            let generated = session.join(".system_generated");
            let logs = generated.join("logs");
            let path = logs.join("transcript.jsonl");
            (directory(&generated)
                && directory(&logs)
                && path.symlink_metadata().is_ok_and(|m| m.is_file()))
            .then_some((path, GeminiFormat::Antigravity))
        });
    let chats = (real_root && directory(&tmp))
        .then(|| subdirectories(&tmp))
        .into_iter()
        .flatten()
        .map(|project| project.join("chats"))
        .filter(|path| directory(path))
        .flat_map(|dir| entries(&dir))
        .filter_map(|entry| {
            let path = entry.path();
            let format = match path.extension()?.to_str()? {
                "json" => GeminiFormat::Cli,
                "jsonl" => GeminiFormat::CliJsonl,
                _ => return None,
            };
            entry.file_type().ok()?.is_file().then_some((path, format))
        });
    transcripts.chain(chats)
}

// The cold dock can show pending activity before loading or indexing message bodies.
pub(crate) fn has_candidate(home: &Path) -> bool {
    candidates(home).next().is_some()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatHeader {
    session_id: Option<String>,
    start_time: Option<String>,
    // IgnoredAny has zero size. Validate the array and count messages without retaining text.
    messages: Option<Vec<serde::de::IgnoredAny>>,
}

struct CachedHeader {
    size: u64,
    modified: SystemTime,
    header: ChatHeader,
    populated: bool,
}

#[derive(Default)]
pub(crate) struct Catalog {
    headers: HashMap<PathBuf, CachedHeader>,
}

// A timestamp update or a partially written first turn is not a migration of the chat.
fn journal_has_history(mut reader: impl BufRead) -> std::io::Result<bool> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(false);
        }
        let Ok(row) = serde_json::from_slice::<serde_json::Value>(&line) else {
            continue;
        };
        if (row["id"].is_string() && matches!(row["type"].as_str(), Some("user" | "gemini")))
            || row["$set"]["messages"].is_array()
            || row["$rewindTo"].is_string()
        {
            return Ok(true);
        }
    }
}

impl CachedHeader {
    fn load(path: &Path, format: GeminiFormat, cached: Option<Self>) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        let size = meta.len();
        let modified = meta.modified().ok()?;
        if let Some(entry) = cached.filter(|e| e.size == size && e.modified == modified) {
            return Some(entry);
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut reader = BufReader::new(file);
        let (header, populated) = match format {
            GeminiFormat::Cli => {
                let header: ChatHeader = serde_json::from_reader(reader).ok()?;
                let populated = !header.messages.as_ref()?.is_empty();
                (header, populated)
            }
            GeminiFormat::CliJsonl => {
                let mut first = Vec::new();
                reader.read_until(b'\n', &mut first).ok()?;
                let header: ChatHeader = serde_json::from_slice(&first).ok()?;
                header.session_id.as_ref().filter(|s| !s.is_empty())?;
                let populated = header.messages.as_ref().is_some_and(|m| !m.is_empty())
                    || journal_has_history(reader).ok()?;
                (header, populated)
            }
            GeminiFormat::Antigravity => return None,
        };
        Some(Self {
            size,
            modified,
            header,
            populated,
        })
    }
}

impl Catalog {
    pub(crate) fn sessions(&mut self, home: &Path) -> Vec<GeminiSession> {
        let mut previous = std::mem::take(&mut self.headers);
        let mut found = BTreeMap::<String, (_, GeminiSession)>::new();
        for (path, format) in candidates(home) {
            let (id, start_time, rank, modified) = match format {
                GeminiFormat::Antigravity => {
                    let Some(id) = path.ancestors().nth(3).and_then(Path::file_name) else {
                        continue;
                    };
                    (id.to_string_lossy().into_owned(), None, 1, None)
                }
                GeminiFormat::Cli | GeminiFormat::CliJsonl => {
                    let Some(entry) = CachedHeader::load(&path, format, previous.remove(&path))
                    else {
                        continue;
                    };
                    let id = entry
                        .header
                        .session_id
                        .clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    let start = entry.header.start_time.clone();
                    let modified = entry.modified;
                    // An empty CLI stub should never hide a captured transcript.
                    let rank = match (entry.populated, format) {
                        (false, _) => 0,
                        (true, GeminiFormat::CliJsonl) => 3,
                        _ => 2,
                    };
                    self.headers.insert(path.clone(), entry);
                    (id, start, rank, Some(modified))
                }
            };
            // Prefer a populated structured chat, then the newest copy. Path breaks timestamp ties.
            let priority = (rank, modified);
            let session = GeminiSession {
                path,
                format,
                start_time,
            };
            if found.get(&id).is_none_or(|(old_priority, old)| {
                (priority, &session.path) > (*old_priority, &old.path)
            }) {
                found.insert(id, (priority, session));
            }
        }
        found.into_values().map(|(_, session)| session).collect()
    }
}

pub(crate) fn sessions(home: &Path) -> Vec<GeminiSession> {
    Catalog::default().sessions(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_valid_cli_copy_and_ignores_unrelated_files() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".gemini");
        assert!(sessions(home.path()).is_empty());
        let logs = root.join("antigravity-cli/brain/shared/.system_generated/logs");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("transcript.jsonl"), "").unwrap();
        let chats = root.join("tmp/project/chats");
        fs::create_dir_all(&chats).unwrap();
        fs::write(chats.join("unfinished.json"), "{").unwrap();
        fs::write(chats.join("other.json"), "{}").unwrap();
        let only = sessions(home.path());
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].format, GeminiFormat::Antigravity);
        fs::write(
            chats.join("saved.json"),
            r#"{"messages":[{"type":"user"}],"sessionId":"shared"}"#,
        )
        .unwrap();
        fs::write(
            chats.join("copy.json"),
            r#"{"sessionId":"shared","messages":[]}"#,
        )
        .unwrap();
        let only = sessions(home.path());
        assert_eq!(only.len(), 1);
        assert!(only[0].path.starts_with(chats));
        assert_eq!(only[0].format, GeminiFormat::Cli);
        let native = root.join("tmp/project/chats/saved.jsonl");
        fs::write(
            &native,
            "{\"sessionId\":\"shared\"}\n{\"type\":\"user\",\"id\":\"m\"}\n",
        )
        .unwrap();
        let mut catalog = Catalog::default();
        assert_eq!(
            catalog.sessions(home.path())[0].format,
            GeminiFormat::CliJsonl
        );
        fs::write(
            &native,
            r#"{"sessionId":"shared"}
{"$set":{"lastUpdated":"now"}}
{"id":"incomplete""#,
        )
        .unwrap();
        assert_eq!(catalog.sessions(home.path())[0].format, GeminiFormat::Cli);
        fs::write(&native, "{").unwrap();
        assert_eq!(catalog.sessions(home.path())[0].format, GeminiFormat::Cli);
    }
}
