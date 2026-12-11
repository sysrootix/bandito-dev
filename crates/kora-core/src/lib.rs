pub mod model;

use anyhow::Result;
use model::{Note, PluginOutput, SearchHit, TaskItem, Topic, VaultSettings, VaultSnapshot};
use std::path::{Path, PathBuf};

/// Local-first Markdown vault backed by a rebuildable SQLite FTS5 index.
pub struct Vault {
    root: PathBuf,
}

impl Vault {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn snapshot(&self) -> Result<VaultSnapshot> {
        Ok(VaultSnapshot {
            vault_path: self.root.display().to_string(),
            topics: self.list_topics()?,
            settings: self.load_settings()?,
        })
    }

    pub fn list_topics(&self) -> Result<Vec<Topic>> {
        Ok(Vec::new())
    }

    pub fn get_topic(&self, _topic_id: &str) -> Result<Option<Topic>> {
        Ok(None)
    }

    pub fn create_note(
        &self,
        topic_id: &str,
        title: &str,
        body: &str,
        source: &str,
    ) -> Result<Note> {
        Ok(Note {
            id: uuid::Uuid::new_v4().to_string(),
            topic_id: topic_id.to_string(),
            title: title.to_string(),
            body: body.to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            source: source.to_string(),
        })
    }

    pub fn update_note(&self, _topic_id: &str, _note_id: &str, _body: &str) -> Result<Note> {
        anyhow::bail!("not implemented yet")
    }

    pub fn add_task(&self, _topic_id: &str, text: &str, source: &str) -> Result<TaskItem> {
        Ok(TaskItem {
            id: uuid::Uuid::new_v4().to_string(),
            text: text.to_string(),
            done: false,
            source: source.to_string(),
        })
    }

    pub fn toggle_task(&self, _topic_id: &str, _task_id: &str) -> Result<TaskItem> {
        anyhow::bail!("not implemented yet")
    }

    pub fn mark_topic_read(&self, _topic_id: &str) -> Result<()> {
        Ok(())
    }

    pub fn search(
        &self,
        _query: &str,
        _allowed_topics: Option<&[String]>,
    ) -> Result<Vec<SearchHit>> {
        Ok(Vec::new())
    }

    pub fn import_plugin_output(&self, _output: &PluginOutput) -> Result<usize> {
        Ok(0)
    }

    pub fn load_settings(&self) -> Result<VaultSettings> {
        Ok(VaultSettings {
            ai_connections: Vec::new(),
            app_sources: Vec::new(),
            devices: Vec::new(),
            touch_id_secrets: true,
        })
    }

    pub fn save_settings(&self, _settings: &VaultSettings) -> Result<()> {
        Ok(())
    }
}
