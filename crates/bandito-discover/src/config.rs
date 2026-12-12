use crate::{files, DiscoveryEnv};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::ErrorKind, path::Path};
use toml_edit::{Array, DocumentMut, Item, Table};

const SERVER: &str = "bandito";
const LEGACY: &str = "kora";

#[derive(Clone, Copy)]
pub(crate) enum Client {
    Claude,
    ClaudeDesktop,
    Codex,
    Cursor,
    Windsurf,
    Gemini,
    Antigravity,
}

impl Client {
    fn from_id(id: &str) -> Result<Self> {
        match id {
            "claude-code" => Ok(Self::Claude),
            "claude-desktop" => Ok(Self::ClaudeDesktop),
            "codex" => Ok(Self::Codex),
            "cursor" => Ok(Self::Cursor),
            "windsurf" => Ok(Self::Windsurf),
            "gemini" => Ok(Self::Gemini),
            "antigravity" => Ok(Self::Antigravity),
            _ => bail!("Unsupported MCP client: {id}"),
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude-code",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Windsurf => "windsurf",
            Self::Gemini => "gemini",
            Self::Antigravity => "antigravity",
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Codex => "Codex CLI",
            Self::Cursor => "Cursor",
            Self::Windsurf => "Windsurf",
            Self::Gemini => "Gemini",
            Self::Antigravity => "Antigravity (agy)",
        }
    }
    pub(crate) fn path(self, env: &DiscoveryEnv) -> Option<std::path::PathBuf> {
        match self {
            Self::ClaudeDesktop => env.config_path("Claude/claude_desktop_config.json"),
            Self::Claude => env.home_path(".claude.json"),
            Self::Codex => env.home_path(".codex/config.toml"),
            Self::Cursor => env.home_path(".cursor/mcp.json"),
            Self::Windsurf => env.home_path(".codeium/windsurf/mcp_config.json"),
            Self::Gemini => env.home_path(".gemini/settings.json"),
            Self::Antigravity => env.home_path(".gemini/config/mcp_config.json"),
        }
    }
    pub(crate) fn connected(self, path: &Path, id: &str, memory_cli: Option<&Path>) -> bool {
        let Ok(text) = files::read(path) else {
            return false;
        };
        match self {
            Self::Codex => text.parse::<DocumentMut>().ok().is_some_and(|doc| {
                doc.get("mcp_servers")
                    .and_then(|s| s.get(id))
                    .is_some_and(|entry| {
                        if id == SERVER {
                            toml_cli(entry, memory_cli) == Some(SERVER)
                        } else {
                            entry.is_table_like()
                        }
                    })
            }),
            _ => serde_json::from_str::<Value>(&text)
                .ok()
                .is_some_and(|doc| {
                    doc.get("mcpServers")
                        .and_then(|s| s.get(id))
                        .is_some_and(|entry| {
                            if id == SERVER {
                                json_cli(entry, memory_cli) == Some(SERVER)
                            } else {
                                entry.is_object()
                            }
                        })
                }),
        }
    }
}

// Both old server keys were shipped. Only recognize the product CLI running
// its MCP subcommand: users may have an unrelated server with the same key.
fn cli_name(command: &str) -> Option<&'static str> {
    let base = command.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    match base.as_str() {
        "kora" | "kora.exe" => Some(LEGACY),
        "bandito" | "bandito.exe" | "bandito-desktop" | "bandito-desktop.exe" => Some(SERVER),
        _ => None,
    }
}

fn product_cli<'a>(
    command: Option<&'a str>,
    mut args: impl Iterator<Item = Option<&'a str>>,
    memory_cli: Option<&Path>,
) -> Option<&'static str> {
    let command = command?;
    let cli = cli_name(command)?;
    let mut mcp = false;
    let mut scoped = false;
    while let Some(arg) = args.next() {
        match arg? {
            "mcp" if !mcp => mcp = true,
            "--vault" => {
                args.next()??;
                scoped = true;
            }
            "--topics" if mcp => {
                args.next()??;
                scoped = true;
            }
            arg if arg.starts_with("--vault=") || (mcp && arg.starts_with("--topics=")) => {
                scoped = true
            }
            _ => return None,
        }
    }
    let verified = memory_cli.is_some_and(|path| path.is_absolute() && path == Path::new(command));
    (mcp && (cli == LEGACY || scoped || verified)).then_some(cli)
}

fn json_cli(entry: &Value, memory_cli: Option<&Path>) -> Option<&'static str> {
    product_cli(
        entry.get("command")?.as_str(),
        entry.get("args")?.as_array()?.iter().map(Value::as_str),
        memory_cli,
    )
}

fn toml_cli(entry: &Item, memory_cli: Option<&Path>) -> Option<&'static str> {
    product_cli(
        entry.get("command")?.as_str(),
        entry
            .get("args")?
            .as_array()?
            .iter()
            .map(toml_edit::Value::as_str),
        memory_cli,
    )
}

#[derive(Clone, Copy)]
enum Edit<'a> {
    Connect(&'a Server<'a>),
    Disconnect,
    Migrate(Option<&'a str>),
}

#[derive(Clone, Copy)]
enum LegacyEdit {
    Keep,
    Rename,
    Remove,
}

// Decide on ownership and conflicts identically for JSON and TOML, before
// either entry is changed. Unrecognized entries belong to the client user.
fn legacy_edit<T>(
    old: Option<&T>,
    current: Option<&T>,
    edit: Edit,
    cli: impl Fn(&T) -> Option<&'static str>,
    equivalent: fn(&T, &T) -> bool,
) -> Result<LegacyEdit> {
    if matches!(edit, Edit::Connect(_)) {
        ensure!(
            current.is_none_or(|entry| cli(entry).is_some()),
            "Another MCP server already uses the name bandito"
        );
    }
    let Some(old) = old.filter(|entry| cli(entry).is_some()) else {
        return Ok(LegacyEdit::Keep);
    };
    if matches!(edit, Edit::Disconnect) {
        return Ok(LegacyEdit::Remove);
    }
    let Some(current) = current else {
        return Ok(LegacyEdit::Rename);
    };
    if cli(current).is_some() && equivalent(old, current) {
        return Ok(LegacyEdit::Remove);
    }
    ensure!(
        !matches!(edit, Edit::Connect(_)),
        "Conflicting MCP definitions under kora and bandito"
    );
    Ok(LegacyEdit::Keep)
}

struct Server<'a> {
    command: &'a str,
    args: Vec<&'a str>,
}

impl DiscoveryEnv {
    pub fn connect_agent(&self, tool_id: &str, binary: &str, vault: &Path) -> Result<String> {
        self.edit_agent(tool_id, true, || {
            self.connect_scoped_tool(tool_id, binary, vault, None)
        })
    }

    pub fn disconnect_agent(&self, tool_id: &str) -> Result<String> {
        self.edit_agent(tool_id, false, || self.disconnect_tool(tool_id))
    }

    fn edit_agent(
        &self,
        id: &str,
        enabled: bool,
        edit: impl FnOnce() -> Result<String>,
    ) -> Result<String> {
        if matches!(
            Client::from_id(id)?,
            Client::ClaudeDesktop | Client::Cursor | Client::Windsurf | Client::Antigravity
        ) {
            return edit();
        }
        let previous = self.memory_instruction_enabled(id)?;
        self.set_memory_instruction(id, enabled)?;
        let result = edit();
        if result.is_err() && previous != enabled {
            self.set_memory_instruction(id, previous)?;
        }
        result
    }

    pub fn connect_tool(
        &self,
        tool_id: &str,
        bandito_bin: &str,
        vault_path: &Path,
        allowed_topics: &[String],
    ) -> Result<String> {
        self.connect_scoped_tool(tool_id, bandito_bin, vault_path, Some(allowed_topics))
    }

    /// Without explicit IDs, the MCP server resolves all non-private topics per request.
    pub fn connect_scoped_tool(
        &self,
        tool_id: &str,
        bandito_bin: &str,
        vault_path: &Path,
        allowed_topics: Option<&[String]>,
    ) -> Result<String> {
        ensure!(!bandito_bin.trim().is_empty(), "Missing Bandito executable");
        ensure!(!vault_path.as_os_str().is_empty(), "Missing vault path");
        ensure!(
            allowed_topics
                .unwrap_or_default()
                .iter()
                .all(|s| !s.is_empty() && !s.contains(',')),
            "Topics must be individual topic IDs"
        );
        let topics = allowed_topics.map(|ids| ids.join(","));
        let mut args = vec![
            "--vault",
            vault_path.to_str().context("Vault path must be UTF-8")?,
            "mcp",
        ];
        if let Some(topics) = topics.as_deref() {
            args.extend(["--topics", topics]);
        }
        let server = Server {
            command: bandito_bin,
            args,
        };
        self.edit_client(Client::from_id(tool_id)?, Edit::Connect(&server))?;
        Ok(format!("{tool_id} connected"))
    }

    pub fn disconnect_tool(&self, tool_id: &str) -> Result<String> {
        self.edit_client(Client::from_id(tool_id)?, Edit::Disconnect)?;
        Ok(format!("{tool_id} disconnected"))
    }

    /// Upgrade installed clients independently. Leave unrelated configurations
    /// and conflicting server definitions intact for the user to reconcile.
    pub fn migrate_mcp_configs(&self, bandito_bin: &str) -> Result<()> {
        ensure!(!bandito_bin.trim().is_empty(), "Missing Bandito executable");
        self.refresh_mcp_configs(Some(bandito_bin))
    }

    pub fn refresh_mcp_configs(&self, bandito_bin: Option<&str>) -> Result<()> {
        let mut errors = Vec::new();
        for client in [
            Client::Claude,
            Client::ClaudeDesktop,
            Client::Codex,
            Client::Cursor,
            Client::Windsurf,
            Client::Gemini,
            Client::Antigravity,
        ] {
            if let Err(error) = self.edit_client(client, Edit::Migrate(bandito_bin)) {
                errors.push(format!("{}: {error}", client.name()));
            }
        }
        ensure!(errors.is_empty(), "{}", errors.join("; "));
        Ok(())
    }

    fn edit_client(&self, client: Client, edit: Edit) -> Result<()> {
        let path = client.path(self).context("Home directory unavailable")?;
        let parent = path.parent().context("Missing config directory")?;
        if matches!(edit, Edit::Connect(_)) {
            fs::create_dir_all(parent)?;
        } else if !path.try_exists()? {
            return Ok(());
        }
        let memory_cli = match edit {
            Edit::Connect(server) => Some(Path::new(server.command)),
            Edit::Migrate(binary) => binary.map(Path::new),
            Edit::Disconnect => self.memory_cli.as_deref(),
        };
        let update = |previous: Option<&str>| {
            match client {
                Client::Codex => edit_toml(previous.unwrap_or(""), edit, memory_cli),
                _ => edit_json(previous.unwrap_or("{}"), edit, memory_cli),
            }
            .with_context(|| format!("Cannot edit {}", path.display()))
        };
        if matches!(edit, Edit::Migrate(_)) && update(Some(&files::read(&path)?))?.is_none() {
            return Ok(()); // Common case on startup; do not create a lock file.
        }
        let _lock = files::lock(&path.with_added_extension("bandito-lock"))?;
        let previous = match files::read(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e).with_context(|| format!("Cannot read {}", path.display())),
        };
        let updated = update(previous.as_deref())?;
        let Some(updated) = updated else {
            return Ok(());
        };
        let mut permissions = None;
        if let Some(previous) = previous {
            // Other editors do not take our advisory lock.
            ensure!(
                files::read(&path)? == previous,
                "Configuration changed during connection setup"
            );
            permissions = Some(path.metadata()?.permissions());
            files::replace(&path.with_added_extension("bak"), previous.as_bytes(), None)?;
        } else {
            ensure!(
                !path.try_exists()?,
                "Configuration appeared during connection setup"
            );
        }
        files::replace(&path, updated.as_bytes(), permissions)
    }
}

fn edit_json(text: &str, edit: Edit, memory_cli: Option<&Path>) -> Result<Option<String>> {
    let mut doc: Value = serde_json::from_str(text)?;
    let root = doc.as_object_mut().context("Expected a JSON object")?;
    if !matches!(edit, Edit::Connect(_)) && !root.contains_key("mcpServers") {
        return Ok(None);
    }
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("mcpServers must be an object")?;
    let legacy = legacy_edit(
        servers.get(LEGACY),
        servers.get(SERVER),
        edit,
        |entry| json_cli(entry, memory_cli),
        same_json_server,
    )?;
    let mut changed = !matches!(legacy, LegacyEdit::Keep);
    if changed {
        let old = servers.shift_remove(LEGACY).unwrap();
        if matches!(legacy, LegacyEdit::Rename) {
            servers.insert(SERVER.into(), old);
        }
    }
    match edit {
        Edit::Connect(server) => {
            let entry = servers.entry(SERVER).or_insert_with(|| json!({}));
            let entry = entry
                .as_object_mut()
                .context("Bandito server must be an object")?;
            let args = json!(server.args);
            if entry.get("command").and_then(Value::as_str) != Some(server.command)
                || entry.get("args") != Some(&args)
            {
                entry.insert("command".into(), json!(server.command));
                entry.insert("args".into(), args);
                changed = true;
            }
        }
        Edit::Disconnect => {
            if servers
                .get(SERVER)
                .and_then(|entry| json_cli(entry, memory_cli))
                .is_some()
            {
                servers.shift_remove(SERVER);
                changed = true;
            }
        }
        Edit::Migrate(binary) => {
            let conflict = servers
                .get(LEGACY)
                .and_then(|v| json_cli(v, memory_cli))
                .is_some();
            if let Some(entry) = servers.get_mut(SERVER).filter(|_| !conflict) {
                if let Some(cli) = json_cli(entry, memory_cli) {
                    let args = entry["args"].as_array().unwrap();
                    let Some((command, indexes)) =
                        public_scope_edit(cli, args.iter().map(|v| v.as_str().unwrap()), binary)
                    else {
                        return Ok(None);
                    };
                    if command.is_some() || !indexes.is_empty() {
                        if let Some(binary) = command {
                            entry["command"] = json!(binary);
                        }
                        let args = entry["args"].as_array_mut().unwrap();
                        for index in indexes.into_iter().rev() {
                            args.remove(index);
                        }
                        changed = true;
                    }
                }
            }
        }
    }
    if !changed {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string_pretty(&doc)? + "\n"))
}

fn edit_toml(text: &str, edit: Edit, memory_cli: Option<&Path>) -> Result<Option<String>> {
    let mut doc: DocumentMut = text.parse()?;
    if !doc.contains_key("mcp_servers") {
        if !matches!(edit, Edit::Connect(_)) {
            return Ok(None);
        }
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert("mcp_servers", Item::Table(table));
    }
    let servers = doc["mcp_servers"]
        .as_table_like_mut()
        .context("mcp_servers must be a table")?;
    let legacy = legacy_edit(
        servers.get(LEGACY),
        servers.get(SERVER),
        edit,
        |entry| toml_cli(entry, memory_cli),
        same_toml_server,
    )?;
    let mut changed = !matches!(legacy, LegacyEdit::Keep);
    if changed {
        let old = servers.remove(LEGACY).unwrap();
        if matches!(legacy, LegacyEdit::Rename) {
            servers.insert(SERVER, old);
        }
    }
    match edit {
        Edit::Connect(server) => {
            if !servers.contains_key(SERVER) {
                servers.insert(SERVER, Item::Table(Table::new()));
            }
            let entry = servers
                .get_mut(SERVER)
                .unwrap()
                .as_table_like_mut()
                .context("Bandito server must be a table")?;
            if entry.get("command").and_then(Item::as_str) != Some(server.command)
                || !entry
                    .get("args")
                    .and_then(Item::as_array)
                    .is_some_and(|args| {
                        args.iter()
                            .map(|v| v.as_str())
                            .eq(server.args.iter().copied().map(Some))
                    })
            {
                entry.insert("command", toml_edit::value(server.command));
                entry.insert(
                    "args",
                    toml_edit::value(server.args.iter().copied().collect::<Array>()),
                );
                changed = true;
            }
        }
        Edit::Disconnect => {
            if servers
                .get(SERVER)
                .and_then(|entry| toml_cli(entry, memory_cli))
                .is_some()
            {
                servers.remove(SERVER);
                changed = true;
            }
        }
        Edit::Migrate(binary) => {
            let conflict = servers
                .get(LEGACY)
                .and_then(|v| toml_cli(v, memory_cli))
                .is_some();
            if let Some(entry) = servers.get_mut(SERVER).filter(|_| !conflict) {
                if let Some(cli) = toml_cli(entry, memory_cli) {
                    let args = entry["args"].as_array().unwrap();
                    let Some((command, indexes)) =
                        public_scope_edit(cli, args.iter().map(|v| v.as_str().unwrap()), binary)
                    else {
                        return Ok(None);
                    };
                    if command.is_some() || !indexes.is_empty() {
                        if let Some(binary) = command {
                            set_toml_command(entry, binary);
                        }
                        let args = entry["args"].as_array_mut().unwrap();
                        for index in indexes.into_iter().rev() {
                            args.remove(index);
                        }
                        changed = true;
                    }
                }
            }
        }
    }
    Ok(changed.then(|| doc.to_string()))
}

// A vault argument identifies our CLI even when Finder cannot locate the binary.
fn public_scope_edit<'a, 'b>(
    cli: &str,
    args: impl Iterator<Item = &'b str>,
    binary: Option<&'a str>,
) -> Option<(Option<&'a str>, Vec<usize>)> {
    let mut has_vault = false;
    let mut indexes = Vec::new();
    let mut args = args.enumerate();
    while let Some((i, arg)) = args.next() {
        match arg {
            "--vault" => {
                has_vault = true;
                args.next();
            }
            "--topics" => {
                indexes.push(i);
                if let Some((value, _)) = args.next() {
                    indexes.push(value);
                }
            }
            _ if arg.starts_with("--vault=") => has_vault = true,
            _ if arg.starts_with("--topics=") => indexes.push(i),
            _ => {}
        }
    }
    let needs_command = cli == LEGACY || (!indexes.is_empty() && !has_vault);
    let command = if needs_command { Some(binary?) } else { None };
    Some((command, indexes))
}

fn same_json_server(old: &Value, current: &Value) -> bool {
    let Some(old_fields) = old.as_object() else {
        return false;
    };
    let Some(current_fields) = current.as_object() else {
        return false;
    };
    old_fields.len() == current_fields.len()
        && old_fields.iter().all(|(key, value)| {
            (key == "command" && old_fields["command"].as_str().and_then(cli_name) == Some(LEGACY))
                || current_fields.get(key) == Some(value)
        })
}

fn set_toml_command(entry: &mut Item, binary: &str) {
    let current = entry["command"]
        .as_value_mut()
        .expect("recognized CLI command");
    let decor = current.decor().clone();
    *current = binary.into();
    *current.decor_mut() = decor;
}

// Ignore the renamed command and TOML quoting of the CLI arguments. For
// custom client options keep both records whenever the values differ.
fn same_toml_server(old: &Item, current: &Item) -> bool {
    let old_cli = old["command"].as_str().and_then(cli_name);
    let (Some(old), Some(current)) = (old.as_table_like(), current.as_table_like()) else {
        return false;
    };
    old.len() == current.len()
        && old.iter().all(|(key, value)| match key {
            "command" => {
                old_cli == Some(LEGACY) || value.as_str() == current.get(key).and_then(Item::as_str)
            }
            "args" => value
                .as_array()
                .zip(current.get(key).and_then(Item::as_array))
                .is_some_and(|(a, b)| {
                    a.iter()
                        .map(|v| v.as_str())
                        .eq(b.iter().map(|v| v.as_str()))
                }),
            _ => current
                .get(key)
                .and_then(|other| other.clone().into_value().ok())
                .zip(value.clone().into_value().ok())
                .is_some_and(|(a, b)| a.to_string() == b.to_string()),
        })
}
