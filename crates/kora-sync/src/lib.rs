use anyhow::Result;
use kora_core::model::SyncStatus;
use std::path::{Path, PathBuf};

/// Git-backed backup & multi-device sync engine for a Kora vault.
pub struct SyncEngine {
    root: PathBuf,
}

impl SyncEngine {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn init_repo(&self) -> Result<()> {
        Ok(())
    }

    pub fn set_remote(&self, _url: &str) -> Result<()> {
        Ok(())
    }

    pub fn status(&self) -> Result<SyncStatus> {
        Ok(SyncStatus {
            is_git_repo: false,
            remote_url: None,
            branch: "main".to_string(),
            last_commit: None,
            dirty_files: 0,
            synced: true,
        })
    }

    pub fn commit_all(&self, _message: &str) -> Result<Option<String>> {
        Ok(None)
    }

    pub fn sync_remote(&self) -> Result<SyncStatus> {
        self.status()
    }

    pub fn restore_from_remote(_remote_url: &str, _target_dir: impl AsRef<Path>) -> Result<()> {
        Ok(())
    }
}
