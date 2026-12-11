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
    search_path: Option<OsString>,
    mac_applications: bool,
    memory_cli: Option<PathBuf>,
}

impl DiscoveryEnv {
    /// Isolated home. Host executables and system-wide apps are not probed.
    pub fn new(home_dir: PathBuf) -> Self {
        Self {
            home_dir,
            search_path: None,
            mac_applications: false,
            memory_cli: None,
        }
    }

    pub fn system() -> Self {
        let home_dir = dirs::home_dir().unwrap_or_default();
        let mut search_path = std::env::var_os("PATH");
        // Finder-launched apps often inherit only the system search path.
        if cfg!(target_os = "macos") {
            let mut dirs: Vec<_> = search_path
                .as_ref()
                .into_iter()
                .flat_map(std::env::split_paths)
                .collect();
            if !home_dir.as_os_str().is_empty() {
                dirs.push(home_dir.join(".local/bin"));
            }
            dirs.extend([
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/local/bin"),
            ]);
            if let Ok(paths) = std::env::join_paths(dirs) {
                search_path = Some(paths);
            }
        }
        Self {
            // An empty home disables home-relative discovery and configuration.
            home_dir,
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
                    .or_else(|| self.home_item(".cursor", true)),
            ),
        ]
        .into_iter()
        .map(|(client, installed)| {
            let path = self.home_item(client.file(), false);
            let connected = path
                .as_deref()
                .is_some_and(|p| client.connected(p, bandito_mcp_id, self.memory_cli.as_deref()));
            tool(
                client.id(),
                client.name(),
                ToolKind::Ai,
                installed.or(path),
                connected,
                true,
            )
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
    }
}

#[cfg(test)]
mod tests;
