mod index;
pub mod model;
mod starter;
mod storage;
mod transaction;

use anyhow::{ensure, Context, Result};
use chrono::Utc;
use model::{Note, PluginOutput, SearchHit, TaskItem, Topic, VaultSettings, VaultSnapshot};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use transaction::Batch;
use uuid::Uuid;

/// Coordinates Git operations on the working tree with concurrent Vault users.
/// Drop the guard before calling methods on Vault, which take the same lock.
pub struct VaultFileGuard {
    root: PathBuf,
    _lock: fs::File,
}

impl VaultFileGuard {
    pub fn acquire(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let lock = transaction::lock(&root)?;
        Ok(Self { root, _lock: lock })
    }

    /// Refresh derived data after Git checks out new documents.
    pub fn rebuild_index(&self) -> Result<()> {
        transaction::rebuild(&self.root)
    }
}

/// Local-first Markdown vault backed by a rebuildable SQLite FTS5 index.
pub struct Vault {
    root: PathBuf,
}

impl Vault {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        fs::create_dir_all(root.as_ref())?;
        let vault = Self {
            root: root.as_ref().canonicalize()?,
        };
        let _guard = transaction::lock(&vault.root)?;
        let new_vault = !storage::path(&vault.root, Path::new("topics"))?.try_exists()?;
        let mut batch = Batch::default();
        if new_vault {
            for topic in starter::topics() {
                batch.topic(&topic)?;
                for note in &topic.notes {
                    batch.note(&topic.title, note)?;
                }
            }
        }
        if storage::path(&vault.root, Path::new(".kora/settings.json"))?.try_exists()? {
            vault.read_settings()?;
        } else {
            batch.settings(&starter::settings())?;
        }
        transaction::rebuild(&vault.root)?;
        batch.apply(&vault.root)?;
        Ok(vault)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn snapshot(&self) -> Result<VaultSnapshot> {
        let _guard = transaction::lock(&self.root)?;
        Ok(VaultSnapshot {
            vault_path: self.root.display().to_string(),
            topics: storage::list_topics(&self.root)?,
            settings: self.read_settings()?,
        })
    }

    pub fn list_topics(&self) -> Result<Vec<Topic>> {
        let _guard = transaction::lock(&self.root)?;
        storage::list_topics(&self.root)
    }

    pub fn get_topic(&self, topic_id: &str) -> Result<Option<Topic>> {
        let _guard = transaction::lock(&self.root)?;
        storage::get_topic(&self.root, topic_id)
    }

    /// Create an empty topic. The stable ID is also its directory name.
    pub fn create_topic(&self, id: &str, group: &str, title: &str) -> Result<Topic> {
        let _guard = transaction::lock(&self.root)?;
        let file = storage::topic_file(id)?;
        let directory = storage::path(
            &self.root,
            file.parent().context("missing topic directory")?,
        )?;
        ensure!(
            !directory.try_exists()?,
            "topic directory already exists: {id}"
        );
        ensure!(!title.trim().is_empty(), "topic title is empty");
        let topic = Topic {
            id: id.into(),
            title: title.into(),
            group: group.into(),
            subtitle: String::new(),
            icon: "✦".into(),
            icon_bg: "#453425".into(),
            updated_at: Utc::now().to_rfc3339(),
            unread: 0,
            summary: String::new(),
            private_by_default: false,
            tasks: Vec::new(),
            notes: Vec::new(),
        };
        let mut batch = Batch::default();
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(topic)
    }

    fn metadata(&self, id: &str) -> Result<Topic> {
        storage::metadata(&self.root, id)?.with_context(|| format!("unknown topic: {id}"))
    }

    pub fn create_note(
        &self,
        topic_id: &str,
        title: &str,
        body: &str,
        source: &str,
    ) -> Result<Note> {
        let _guard = transaction::lock(&self.root)?;
        let mut topic = self.metadata(topic_id)?;
        let mut batch = Batch::default();
        let note = append_note(&mut batch, &mut topic, title, body, source)?;
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(note)
    }

    pub fn update_note(&self, topic_id: &str, note_id: &str, body: &str) -> Result<Note> {
        let _guard = transaction::lock(&self.root)?;
        let mut topic = self.metadata(topic_id)?;
        let mut note = storage::read_note(&self.root, topic_id, note_id)?;
        note.body = body.into();
        note.updated_at = Utc::now().to_rfc3339();
        topic.updated_at.clone_from(&note.updated_at);
        let mut batch = Batch::default();
        batch.note(&topic.title, &note)?;
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(note)
    }

    fn edit_topic<T>(&self, id: &str, edit: impl FnOnce(&mut Topic) -> Result<T>) -> Result<T> {
        let _guard = transaction::lock(&self.root)?;
        let mut topic = self.metadata(id)?;
        let result = edit(&mut topic)?;
        topic.updated_at = Utc::now().to_rfc3339();
        let mut batch = Batch::default();
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(result)
    }

    pub fn add_task(&self, topic_id: &str, text: &str, source: &str) -> Result<TaskItem> {
        self.edit_topic(topic_id, |topic| {
            let task = new_task(text, source);
            topic.tasks.push(task.clone());
            Ok(task)
        })
    }

    pub fn toggle_task(&self, topic_id: &str, task_id: &str) -> Result<TaskItem> {
        self.edit_topic(topic_id, |topic| {
            let task = topic
                .tasks
                .iter_mut()
                .find(|t| t.id == task_id)
                .with_context(|| format!("unknown task: {task_id}"))?;
            task.done = !task.done;
            Ok(task.clone())
        })
    }

    pub fn mark_topic_read(&self, topic_id: &str) -> Result<()> {
        self.edit_topic(topic_id, |topic| {
            topic.unread = 0;
            Ok(())
        })
    }

    pub fn search(&self, query: &str, allowed_topics: Option<&[String]>) -> Result<Vec<SearchHit>> {
        let _guard = transaction::lock(&self.root)?;
        index::search(&transaction::connection(&self.root)?, query, allowed_topics)
    }

    pub fn import_plugin_output(&self, output: &PluginOutput) -> Result<usize> {
        let _guard = transaction::lock(&self.root)?;
        let mut topics = BTreeMap::new();
        let mut batch = Batch::default();
        for item in &output.items {
            use std::collections::btree_map::Entry;
            let topic = match topics.entry(&item.topic_id) {
                Entry::Vacant(e) => e.insert(self.metadata(&item.topic_id)?),
                Entry::Occupied(e) => e.into_mut(),
            };
            append_note(
                &mut batch,
                topic,
                &item.title,
                &item.body,
                &item.source_label,
            )?;
            topic.tasks.extend(
                item.tasks
                    .iter()
                    .map(|text| new_task(text, &item.source_label)),
            );
        }
        for topic in topics.values() {
            batch.topic(topic)?;
        }
        batch.apply(&self.root)?;
        Ok(output.items.len())
    }

    fn read_settings(&self) -> Result<VaultSettings> {
        let path = storage::path(&self.root, Path::new(".kora/settings.json"))?;
        serde_json::from_slice(&fs::read(&path)?).with_context(|| path.display().to_string())
    }

    pub fn load_settings(&self) -> Result<VaultSettings> {
        let _guard = transaction::lock(&self.root)?;
        self.read_settings()
    }

    pub fn save_settings(&self, settings: &VaultSettings) -> Result<()> {
        let _guard = transaction::lock(&self.root)?;
        let mut batch = Batch::default();
        batch.settings(settings)?;
        batch.apply(&self.root)
    }
}

fn append_note(
    batch: &mut Batch,
    topic: &mut Topic,
    title: &str,
    body: &str,
    source: &str,
) -> Result<Note> {
    ensure!(!title.trim().is_empty(), "note title is empty");
    let now = Utc::now().to_rfc3339();
    let note = Note {
        id: Uuid::new_v4().to_string(),
        topic_id: topic.id.clone(),
        title: title.into(),
        body: body.into(),
        created_at: now.clone(),
        updated_at: now.clone(),
        source: source.into(),
    };
    topic.updated_at = now;
    topic.unread = topic.unread.saturating_add(1);
    batch.note(&topic.title, &note)?;
    Ok(note)
}

fn new_task(text: &str, source: &str) -> TaskItem {
    TaskItem {
        id: Uuid::new_v4().to_string(),
        text: text.into(),
        source: source.into(),
        done: false,
    }
}

#[cfg(test)]
mod tests;
