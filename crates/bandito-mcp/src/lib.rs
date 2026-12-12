use anyhow::Result;
use bandito_core::{model::Topic, Vault};
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};

mod tools;

struct RpcError(i32, String);

impl RpcError {
    fn params(reason: &str) -> Self {
        Self(-32602, reason.to_owned())
    }

    fn response(&self, id: &Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "error": {"code": self.0, "message": self.1}})
    }
}

const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

type RpcResult = std::result::Result<Value, RpcError>;

/// Model Context Protocol (JSON-RPC 2.0) server backed by a Bandito Vault.
pub struct McpServer {
    vault: Vault,
    allowed_topics: Option<Vec<String>>,
}

impl McpServer {
    pub fn new(vault: Vault, allowed_topics: Option<Vec<String>>) -> Self {
        Self {
            vault,
            allowed_topics,
        }
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn allowed_topics(&self) -> Option<&[String]> {
        self.allowed_topics.as_deref()
    }

    fn secrets(&self) -> std::result::Result<bandito_secrets::SecretVault, RpcError> {
        let lock = self.vault.root().join(".bandito/password-lock.json");
        if !matches!(std::fs::symlink_metadata(lock), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(RpcError(-32001, "Password vault is locked".into()));
        }
        bandito_secrets::SecretVault::for_vault(self.vault.root())
            .map_err(|_| RpcError(-32603, "Could not open the credential vault".into()))
    }

    fn visible(&self, topic: &Topic) -> bool {
        match self.allowed_topics() {
            Some(allowed) => allowed.contains(&topic.id),
            None => !topic.private_by_default,
        }
    }

    fn dispatch(&self, method: &str, params: &Map<String, Value>) -> RpcResult {
        match method {
            "initialize" => Ok(json!({
                "protocolVersion": "2024-11-05",
                "serverInfo": {"name":"bandito","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"tools":{}}
            })),
            "ping" => Ok(json!({})),
            "tools/list" if params.contains_key("cursor") => {
                Err(RpcError::params("Invalid tools cursor"))
            }
            "tools/list" => Ok(json!({"tools":tools::definitions()})),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| RpcError::params("Expected tool name"))?;
                let empty = Map::new();
                let args = match params.get("arguments") {
                    Some(value) => value
                        .as_object()
                        .ok_or_else(|| RpcError::params("Expected arguments object"))?,
                    None => &empty,
                };
                self.call(name, args)
            }
            _ => Err(RpcError(-32601, "Method not found".into())),
        }
    }

    pub fn handle_json_line(&self, line: &str) -> Result<Option<String>> {
        Ok(self.handle_frame(line.as_bytes()))
    }

    fn handle_frame(&self, frame: &[u8]) -> Option<String> {
        let error = |code, reason: &str| {
            Some(
                RpcError(code, reason.into())
                    .response(&Value::Null)
                    .to_string(),
            )
        };
        if frame.len() > MAX_MESSAGE_BYTES {
            return error(-32600, "Message exceeds 4 MiB");
        }
        let message: Value = match serde_json::from_slice(frame) {
            Ok(message) => message,
            Err(_) => return error(-32700, "Parse error"),
        };
        let id = message.get("id");
        let Some(method) = message["method"].as_str() else {
            return error(-32600, "Invalid request");
        };
        if message["jsonrpc"] != "2.0"
            || id.is_some_and(|id| !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            return error(-32600, "Invalid request");
        }
        // MCP notifications have no ID. They do not execute tools or receive replies.
        let id = id?;
        let empty = Map::new();
        let result = match message.get("params") {
            None => self.dispatch(method, &empty),
            Some(Value::Object(params)) => self.dispatch(method, params),
            Some(_) => Err(RpcError::params("Expected params object")),
        };
        let reply = match result {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(error) => error.response(id),
        };
        Some(reply.to_string())
    }

    pub fn run_stdio<R: BufRead, W: Write>(&self, mut reader: R, mut writer: W) -> Result<()> {
        let mut frame = Vec::new();
        loop {
            frame.clear();
            let mut oversized = false;
            loop {
                let buf = reader.fill_buf()?;
                if buf.is_empty() {
                    if frame.is_empty() && !oversized {
                        return Ok(());
                    }
                    break;
                }
                let end = buf.iter().position(|&b| b == b'\n');
                let n = end.unwrap_or(buf.len());
                oversized |= n > MAX_MESSAGE_BYTES - frame.len();
                if !oversized {
                    frame.extend_from_slice(&buf[..n]);
                }
                reader.consume(n + usize::from(end.is_some()));
                if end.is_some() {
                    break;
                }
            }
            let reply = if oversized {
                Some(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Message exceeds 4 MiB"}}).to_string())
            } else {
                self.handle_frame(&frame)
            };
            if let Some(reply) = reply {
                writeln!(writer, "{reply}")?;
                writer.flush()?;
            }
        }
    }
}

#[cfg(test)]
mod tests;
