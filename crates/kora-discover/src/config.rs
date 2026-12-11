use crate::{files, DiscoveryEnv};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::ErrorKind, path::Path};
use toml_edit::{Array, DocumentMut, Item, Table};

const SERVER: &str = "bandito";

#[derive(Clone, Copy)]
pub(crate) enum Client {
    Claude,
    Codex,
    Cursor,
}

impl Client {
    fn from_id(id: &str) -> Result<Self> {
        match id {
            "claude-code" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            "cursor" => Ok(Self::Cursor),
            _ => bail!("Unsupported MCP client: {id}"),
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude-code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex CLI",
            Self::Cursor => "Cursor",
        }
    }
    pub(crate) fn file(self) -> &'static str {
        match self {
            Self::Claude => ".claude.json",
            Self::Codex => ".codex/config.toml",
            Self::Cursor => ".cursor/mcp.json",
        }
    }
    pub(crate) fn connected(self, path: &Path, id: &str) -> bool {
        let Ok(text) = files::read(path) else {
            return false;
        };
        match self {
            Self::Codex => text.parse::<DocumentMut>().ok().is_some_and(|doc| {
                doc.get("mcp_servers")
                    .and_then(|s| s.get(id))
                    .is_some_and(Item::is_table_like)
            }),
            _ => serde_json::from_str::<Value>(&text)
                .ok()
                .is_some_and(|doc| {
                    doc.get("mcpServers")
                        .and_then(|s| s.get(id))
                        .is_some_and(Value::is_object)
                }),
        }
    }
}

struct Server<'a> {
    command: &'a str,
    args: [&'a str; 5],
}

impl DiscoveryEnv {
    pub fn connect_tool(
        &self,
        tool_id: &str,
        kora_bin: &str,
        vault_path: &Path,
        allowed_topics: &[String],
    ) -> Result<String> {
        ensure!(!kora_bin.trim().is_empty(), "Missing Kora executable");
        ensure!(!vault_path.as_os_str().is_empty(), "Missing vault path");
        ensure!(
            allowed_topics
                .iter()
                .all(|s| !s.is_empty() && !s.contains(',')),
            "Topics must be individual topic IDs"
        );
        let topics = allowed_topics.join(",");
        let server = Server {
            command: kora_bin,
            args: [
                "--vault",
                vault_path.to_str().context("Vault path must be UTF-8")?,
                "mcp",
                "--topics",
                &topics,
            ],
        };
        self.edit_client(Client::from_id(tool_id)?, Some(&server))?;
        Ok(format!("{tool_id} connected"))
    }

    pub fn disconnect_tool(&self, tool_id: &str) -> Result<String> {
        self.edit_client(Client::from_id(tool_id)?, None)?;
        Ok(format!("{tool_id} disconnected"))
    }

    fn edit_client(&self, client: Client, server: Option<&Server>) -> Result<()> {
        let path = self
            .home_path(client.file())
            .context("Home directory unavailable")?;
        let parent = path.parent().context("Missing config directory")?;
        if server.is_some() {
            fs::create_dir_all(parent)?;
        } else if !path.try_exists()? {
            return Ok(());
        }
        let _lock = files::lock(&path.with_added_extension("bandito-lock"))?;
        let previous = match files::read(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e).with_context(|| format!("Cannot read {}", path.display())),
        };
        let updated = match client {
            Client::Codex => edit_toml(previous.as_deref().unwrap_or(""), server),
            _ => edit_json(previous.as_deref().unwrap_or("{}"), server),
        }
        .with_context(|| format!("Cannot edit {}", path.display()))?;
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

fn edit_json(text: &str, server: Option<&Server>) -> Result<Option<String>> {
    let mut doc: Value = serde_json::from_str(text)?;
    let root = doc.as_object_mut().context("Expected a JSON object")?;
    if server.is_none() && !root.contains_key("mcpServers") {
        return Ok(None);
    }
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("mcpServers must be an object")?;
    if let Some(server) = server {
        let value = json!({"command": server.command, "args": server.args});
        if servers.get(SERVER) == Some(&value) {
            return Ok(None);
        }
        servers.insert(SERVER.into(), value);
    } else if servers.shift_remove(SERVER).is_none() {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string_pretty(&doc)? + "\n"))
}

fn edit_toml(text: &str, server: Option<&Server>) -> Result<Option<String>> {
    let mut doc: DocumentMut = text.parse()?;
    if !doc.contains_key("mcp_servers") {
        if server.is_none() {
            return Ok(None);
        }
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert("mcp_servers", Item::Table(table));
    }
    let servers = doc["mcp_servers"]
        .as_table_like_mut()
        .context("mcp_servers must be a table")?;
    if let Some(server) = server {
        if let Some(entry) = servers.get(SERVER).and_then(Item::as_table_like) {
            if entry.len() == 2
                && entry.get("command").and_then(Item::as_str) == Some(server.command)
                && entry
                    .get("args")
                    .and_then(Item::as_array)
                    .is_some_and(|args| args.iter().map(|v| v.as_str()).eq(server.args.map(Some)))
            {
                return Ok(None);
            }
        }
        let mut entry = Table::new();
        entry.insert("command", toml_edit::value(server.command));
        entry.insert(
            "args",
            toml_edit::value(server.args.into_iter().collect::<Array>()),
        );
        servers.insert(SERVER, Item::Table(entry));
    } else if servers.remove(SERVER).is_none() {
        return Ok(None);
    }
    Ok(Some(doc.to_string()))
}
