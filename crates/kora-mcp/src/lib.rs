use anyhow::Result;
use kora_core::Vault;
use std::io::{BufRead, Write};

/// Model Context Protocol (JSON-RPC 2.0) server backed by a Kora Vault.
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

    pub fn handle_json_line(&self, _line: &str) -> Result<Option<String>> {
        Ok(None)
    }

    pub fn run_stdio<R: BufRead, W: Write>(&self, _reader: R, _writer: W) -> Result<()> {
        Ok(())
    }
}
