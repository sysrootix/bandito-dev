//! Local discovery and opt-in connectors. Discovery never modifies client configs.
mod config;
mod files;
mod github;
mod granola;
mod ssh;

pub use github::github_create_private_repo;
pub use granola::DEFAULT_MAX_FILES;

use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ToolKind {
    Ai,
    App,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DiscoveredTool {
    pub id: String,
    pub name: String,
    pub kind: ToolKind,
    pub installed: bool,
    pub connected: bool,
    pub detected_path: Option<String>,
    pub detail: String,
    pub can_auto_connect: bool,
    #[serde(default)]
    pub memory_instruction_enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct GithubDiscovery {
    pub gh_installed: bool,
    pub authenticated: bool,
    pub username: Option<String>,
    pub repos: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SshHostEntry {
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DiscoveryReport {
    pub ai_tools: Vec<DiscoveredTool>,
    pub apps: Vec<DiscoveredTool>,
    pub github: GithubDiscovery,
    pub ssh_hosts: Vec<SshHostEntry>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GranolaImportReport {
    pub scanned_files: usize,
    pub imported_notes: usize,
    pub imported_tasks: usize,
    pub source_dir: String,
}

#[derive(Clone, Debug)]
pub struct DiscoveryEnv {
    pub home_dir: PathBuf,
    config_dir: Option<PathBuf>,
    search_path: Option<OsString>,
    mac_applications: bool,
    memory_cli: Option<PathBuf>,
}

impl DiscoveryEnv {
    /// Isolated home. Host executables and system-wide apps are not probed.
    pub fn new(home_dir: PathBuf) -> Self {
        Self {
            home_dir,
            config_dir: None,
            search_path: None,
            mac_applications: false,
            memory_cli: None,
        }
    }

    pub fn with_config_dir(mut self, dir: PathBuf) -> Self {
        self.config_dir = Some(dir);
        self
    }

    pub fn system() -> Self {
        let home_dir = dirs::home_dir().unwrap_or_default();
        let config_dir = dirs::config_dir();
        let mut search_path = std::env::var_os("PATH");
        // GUI-launched apps often inherit only a minimal system search path.
        let mut dirs: Vec<_> = search_path
            .as_ref()
            .into_iter()
            .flat_map(std::env::split_paths)
            .collect();
        if !home_dir.as_os_str().is_empty() {
            dirs.push(home_dir.join(".local/bin"));
            dirs.push(home_dir.join(".cargo/bin"));
            if cfg!(unix) {
                dirs.push(home_dir.join(".npm-global/bin"));
            }
        }
        if cfg!(target_os = "macos") {
            dirs.extend([
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/local/bin"),
            ]);
        } else if cfg!(target_os = "linux") {
            dirs.push(PathBuf::from("/usr/local/bin"));
        } else if cfg!(target_os = "windows") {
            if let Some(ref cfg_dir) = config_dir {
                dirs.push(cfg_dir.join("npm"));
            }
            if let Some(local_data) = dirs::data_local_dir() {
                dirs.push(local_data.join("Programs/cursor/resources/app/bin"));
                dirs.push(local_data.join("Programs/windsurf/bin"));
            }
        }
        if let Ok(paths) = std::env::join_paths(dirs) {
            search_path = Some(paths);
        }
        Self {
            // An empty home disables home-relative discovery and configuration.
            home_dir,
            config_dir,
            search_path,
            mac_applications: cfg!(target_os = "macos"),
            memory_cli: None,
        }
    }

    /// Path verified by the desktop as the memory CLI. Another product also
    /// accepts bare `bandito mcp`, so the command name alone is ambiguous.
    pub fn with_memory_cli(mut self, path: Option<&Path>) -> Self {
        self.memory_cli = path.map(Path::to_owned);
        self
    }

    fn executable(&self, name: &str) -> Option<PathBuf> {
        let paths = self.search_path.as_ref()?;
        which::which_in(name, Some(paths), &self.home_dir).ok()
    }

    /// Find the Gemini CLI itself. Antigravity is also evidence for discovery,
    /// but its executable does not implement the Gemini chat command.
    pub fn gemini_executable(&self) -> Option<PathBuf> {
        // Finder can put an older system-wide npm install first on PATH.
        self.home_path(".npm-global/bin/gemini")
            .and_then(|path| which::which(path).ok())
            .or_else(|| self.executable("gemini"))
    }

    fn home_path(&self, relative: &str) -> Option<PathBuf> {
        (!self.home_dir.as_os_str().is_empty()).then(|| self.home_dir.join(relative))
    }

    pub(crate) fn config_path(&self, relative: &str) -> Option<PathBuf> {
        if let Some(dir) = self
            .config_dir
            .as_ref()
            .filter(|d| !d.as_os_str().is_empty())
        {
            return Some(dir.join(relative));
        }
        if self.home_dir.as_os_str().is_empty() {
            return None;
        }
        let base = if cfg!(target_os = "macos") {
            self.home_dir.join("Library/Application Support")
        } else if cfg!(target_os = "windows") {
            self.home_dir.join("AppData/Roaming")
        } else {
            self.home_dir.join(".config")
        };
        Some(base.join(relative))
    }

    fn home_item(&self, relative: &str, is_dir: bool) -> Option<PathBuf> {
        self.home_path(relative)
            .filter(|p| if is_dir { p.is_dir() } else { p.is_file() })
    }

    fn app(&self, path: &str) -> Option<PathBuf> {
        (self.mac_applications && Path::new(path).is_dir()).then(|| PathBuf::from(path))
    }

    /// Synchronous snapshot. Run on a background worker in a UI. GitHub queries
    /// have a shared deadline and never request interactive authentication.
    pub fn discover_all(&self, bandito_mcp_id: &str) -> DiscoveryReport {
        use config::Client;
        let ai_tools = [
            (
                Client::Claude,
                self.executable("claude")
                    .or_else(|| self.home_item(".claude", true)),
            ),
            (
                Client::ClaudeDesktop,
                self.app("/Applications/Claude.app")
                    .or_else(|| self.config_path("Claude").filter(|p| p.is_dir())),
            ),
            (Client::Codex, self.executable("codex")),
            (
                Client::Gemini,
                self.gemini_executable()
                    .or_else(|| self.executable("agy"))
                    .or_else(|| which::which(self.home_path(".local/bin/agy")?).ok())
                    .or_else(|| self.home_item(".gemini/antigravity-cli", true)),
            ),
            (
                Client::Cursor,
                self.app("/Applications/Cursor.app")
                    .or_else(|| self.home_item(".cursor", true))
                    .or_else(|| self.executable("cursor")),
            ),
            (
                Client::Windsurf,
                self.app("/Applications/Windsurf.app")
                    .or_else(|| self.home_item(".codeium/windsurf", true))
                    .or_else(|| self.executable("windsurf")),
            ),
            (
                Client::Antigravity,
                self.executable("agy")
                    .or_else(|| which::which(self.home_path(".local/bin/agy")?).ok())
                    .or_else(|| self.home_item(".gemini/antigravity-cli", true))
                    .or_else(|| self.home_item(".gemini/antigravity", true)),
            ),
        ]
        .into_iter()
        .map(|(client, installed)| {
            let path = client.path(self).filter(|p| p.is_file());
            let connected = path
                .as_deref()
                .is_some_and(|p| client.connected(p, bandito_mcp_id, self.memory_cli.as_deref()));
            let mut entry = tool(
                client.id(),
                client.name(),
                ToolKind::Ai,
                installed.or(path),
                connected,
                true,
            );
            entry.memory_instruction_enabled = self
                .memory_instruction_enabled(client.id())
                .unwrap_or(false);
            entry
        })
        .chain(std::iter::once(tool(
            "ollama",
            "Ollama",
            ToolKind::Ai,
            self.executable("ollama")
                .or_else(|| self.home_item(".ollama", true)),
            false,
            false,
        )))
        .collect();

        let exports = self
            .home_item("brain/00-inbox/granola", true)
            .or_else(|| self.home_item("Documents/Granola", true));
        let can_import = exports.is_some();
        let granola = exports
            .or_else(|| self.app("/Applications/Granola.app"))
            .or_else(|| self.home_item("Library/Application Support/Granola", true));
        DiscoveryReport {
            ai_tools,
            apps: vec![
                tool(
                    "granola",
                    "Granola",
                    ToolKind::App,
                    granola,
                    false,
                    can_import,
                ),
                tool(
                    "apple-notes",
                    "Apple Notes",
                    ToolKind::App,
                    self.app("/System/Applications/Notes.app"),
                    false,
                    false,
                ),
            ],
            github: github::discover(self),
            ssh_hosts: self
                .home_path(".ssh/config")
                .and_then(|p| ssh::read(&p).ok())
                .unwrap_or_default(),
        }
    }
}

fn tool(
    id: &str,
    name: &str,
    kind: ToolKind,
    path: Option<PathBuf>,
    connected: bool,
    automatic: bool,
) -> DiscoveredTool {
    let installed = path.is_some();
    DiscoveredTool {
        id: id.into(),
        name: name.into(),
        kind,
        installed,
        connected,
        detected_path: path.map(|p| p.display().to_string()),
        detail: if connected {
            "Connected to Bandito"
        } else if installed {
            "Found on this computer"
        } else {
            "Not found"
        }
        .into(),
        can_auto_connect: installed && automatic,
        memory_instruction_enabled: false,
    }
}

#[cfg(test)]
mod tests;

const MEMORY_START: &str = "<!-- bandito:memory-start -->";
const MEMORY_END: &str = "<!-- bandito:memory-end -->";
const MEMORY_HINT: &str = "If you need personal context about the user, their projects, meetings, tasks, or notes, search the Bandito MCP memory server first before asking.";

/// Match whole marker lines only. Refuse ambiguous or incomplete blocks before writing.
fn memory_range(text: &str) -> anyhow::Result<Option<std::ops::Range<usize>>> {
    let mut start = None;
    let mut end = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        match line.trim_end_matches(['\r', '\n']) {
            MEMORY_START => {
                anyhow::ensure!(start.is_none(), "Duplicate Bandito instruction marker");
                start = Some(offset);
            }
            MEMORY_END => {
                anyhow::ensure!(
                    start.is_some() && end.is_none(),
                    "Unexpected Bandito end marker"
                );
                end = Some(offset + line.len());
            }
            _ => {}
        }
        offset += line.len();
    }
    anyhow::ensure!(
        start.is_none() || end.is_some(),
        "Incomplete Bandito instruction"
    );
    Ok(start.zip(end).map(|(start, end)| start..end))
}

impl DiscoveryEnv {
    fn memory_instruction_path(&self, tool_id: &str) -> anyhow::Result<PathBuf> {
        let relative = match tool_id {
            "claude-code" => ".claude/CLAUDE.md",
            "codex" => ".codex/AGENTS.md",
            "gemini" | "antigravity" => ".gemini/GEMINI.md",
            _ => anyhow::bail!("Unsupported instruction file for {tool_id}"),
        };
        anyhow::Context::context(self.home_path(relative), "Home directory unavailable")
    }

    pub fn memory_instruction_enabled(&self, tool_id: &str) -> anyhow::Result<bool> {
        let path = self.memory_instruction_path(tool_id)?;
        match files::read(&path) {
            Ok(text) => Ok(memory_range(text.trim_start_matches('\u{feff}'))?.is_some()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    pub fn set_memory_instruction(&self, tool_id: &str, enabled: bool) -> anyhow::Result<()> {
        let path = self.memory_instruction_path(tool_id)?;
        if enabled {
            std::fs::create_dir_all(path.parent().expect("instruction path has a parent"))?;
        } else if !path.try_exists()? {
            return Ok(());
        }
        let _lock = files::lock(&path.with_added_extension("bandito-lock"))?;
        let read = || match files::read(&path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        };
        let previous = read()?;
        let original = previous.as_deref().unwrap_or_default();
        let text = original.trim_start_matches('\u{feff}');
        let bom_len = original.len() - text.len();
        let range = memory_range(text)?;
        let mut updated = original.to_owned();
        if enabled {
            let eol = if text
                .split_once('\n')
                .is_some_and(|(first_line, _)| first_line.ends_with('\r'))
            {
                "\r\n"
            } else {
                "\n"
            };
            // Appending to an unterminated last line would change the user's
            // trailing newline on removal. Insert before the text in that case.
            let at = if text.ends_with('\n') { text.len() } else { 0 };
            let range = range.unwrap_or(at..at);
            updated.replace_range(
                bom_len + range.start..bom_len + range.end,
                &format!("{MEMORY_START}{eol}{MEMORY_HINT}{eol}{MEMORY_END}{eol}"),
            );
        } else if let Some(range) = range {
            updated.replace_range(bom_len + range.start..bom_len + range.end, "");
        }
        if updated == original {
            return Ok(());
        }
        let permissions = if previous.is_some() {
            Some(path.metadata()?.permissions())
        } else {
            None
        };
        anyhow::ensure!(
            read()? == previous,
            "Instruction file changed while editing"
        );
        files::replace(&path, updated.as_bytes(), permissions)
    }
}

#[cfg(test)]
mod instruction_tests {
    use super::*;
    use std::fs;

    #[test]
    fn round_trip_instructions_for_each_client() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let env = DiscoveryEnv::new(dir.path().to_owned());
        for (id, filename) in [
            ("codex", ".codex/AGENTS.md"),
            ("claude-code", ".claude/CLAUDE.md"),
            ("gemini", ".gemini/GEMINI.md"),
        ] {
            let path = dir.path().join(filename);
            env.set_memory_instruction(id, false)?;
            assert!(!path.exists());
            env.set_memory_instruction(id, true)?;
            assert!(path.is_file());
            for original in ["", "local instructions", "\u{feff}описание\r\nправила\r\n"]
            {
                fs::write(&path, original)?;
                env.set_memory_instruction(id, true)?;
                let inserted = fs::read_to_string(&path)?;
                env.set_memory_instruction(id, true)?;
                assert_eq!(fs::read_to_string(&path)?, inserted);
                assert!(env.memory_instruction_enabled(id)?);
                env.set_memory_instruction(id, false)?;
                env.set_memory_instruction(id, false)?;
                assert_eq!(fs::read_to_string(&path)?, original);
                assert!(!env.memory_instruction_enabled(id)?);
            }
            fs::write(
                &path,
                format!("prefix\n{MEMORY_START}\nold hint\n{MEMORY_END}\nsuffix"),
            )?;
            env.set_memory_instruction(id, true)?;
            assert_eq!(
                fs::read_to_string(&path)?,
                format!("prefix\n{MEMORY_START}\n{MEMORY_HINT}\n{MEMORY_END}\nsuffix")
            );
            env.set_memory_instruction(id, false)?;
            assert_eq!(fs::read_to_string(&path)?, "prefix\nsuffix");

            let broken = format!("prefix\n{MEMORY_START}\nuser notes");
            fs::write(&path, &broken)?;
            for enabled in [false, true] {
                assert!(env.set_memory_instruction(id, enabled).is_err());
                assert_eq!(fs::read_to_string(&path)?, broken);
            }
        }
        Ok(())
    }
}
