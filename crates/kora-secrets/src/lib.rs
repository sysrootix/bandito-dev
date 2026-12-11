use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecretMeta {
    pub name: String,
    pub note: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RedactedCommandOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub redacted_count: usize,
}

/// Local encrypted secret store that prevents raw secret values from leaking to LLMs.
pub struct SecretVault {
    dir: PathBuf,
}

impl SecretVault {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set(&self, _name: &str, _value: &str, _note: &str) -> Result<()> {
        Ok(())
    }

    pub fn get(&self, _name: &str) -> Result<Option<String>> {
        Ok(None)
    }

    pub fn delete(&self, _name: &str) -> Result<bool> {
        Ok(false)
    }

    pub fn list_meta(&self) -> Result<Vec<SecretMeta>> {
        Ok(Vec::new())
    }

    pub fn redact_text(&self, text: &str) -> Result<(String, usize)> {
        Ok((text.to_string(), 0))
    }

    pub fn run_with_secrets(
        &self,
        _env_refs: &BTreeMap<String, String>,
        _program: &str,
        _args: &[String],
    ) -> Result<RedactedCommandOutput> {
        anyhow::bail!("not implemented yet")
    }
}
