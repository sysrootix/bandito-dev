mod brain_index;
mod incremental;
pub use brain_index::is_managed_document;
mod index;
mod linked_import;
pub use linked_import::LinkedImport;
mod metadata;
pub mod model;
mod starter;
mod storage;
pub mod tombstones;
mod transaction;
mod tree_import;
pub use tree_import::{brain_section_title, private_folder_name, TreeImportReport};

use anyhow::{ensure, Context, Result};
use chrono::Utc;
pub use metadata::prepare_metadata;
use model::{Note, PluginOutput, SearchHit, TaskItem, Topic, VaultSettings, VaultSnapshot};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use transaction::Batch;
use uuid::Uuid;

pub fn utc_timestamp() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The renamed variable takes precedence over the legacy CLI/desktop setting.
pub fn vault_path_from_env() -> Option<PathBuf> {
    std::env::var_os("BANDITO_VAULT")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("KORA_VAULT").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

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

    pub fn backup_snapshot(&self) -> Result<VaultSnapshot> {
        Vault {
            root: self.root.clone(),
        }
        .read_snapshot()
    }

    pub fn backup_settings(&self) -> Result<model::local::VaultSettings> {
        let path = storage::path(&self.root, Path::new(".bandito/personal-backups.json"))?;
        if path.try_exists()? {
            return Ok(serde_json::from_slice(&fs::read(path)?)?);
        }
        // Older builds could store a single URL alongside their general settings.
        let document: serde_json::Value = serde_json::from_slice(&fs::read(storage::path(
            &self.root,
            Path::new(".bandito/settings.json"),
        )?)?)?;
        let mut settings: model::local::VaultSettings = serde_json::from_value(document.clone())?;
        if let Some(url) = document
            .get("remote_url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            let slot = if model::github_backup_url(url) {
                &mut settings.github_backup_remote
            } else {
                &mut settings.vps_backup_remote
            };
            slot.get_or_insert_with(|| url.to_owned());
        }
        Ok(settings)
    }

    pub fn update_backup_settings(
        &self,
        update: impl FnOnce(&mut model::local::VaultSettings),
    ) -> Result<()> {
        use std::io::Write;
        let mut settings = self.backup_settings()?;
        update(&mut settings);
        let path = storage::path(&self.root, Path::new(".bandito/personal-backups.json"))?;
        let mut file = tempfile::Builder::new()
            .prefix("index.db-tmp-")
            .tempfile_in(self.root.join(".bandito"))?;
        file.write_all(&serde_json::to_vec_pretty(&settings)?)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        transaction::sync_dir(&self.root.join(".bandito"))
    }

    /// Publish canonical document changes from a validated remote snapshot.
    /// Unknown local files inside remotely deleted topics must survive the import.
    pub fn apply_documents(
        &self,
        files: BTreeMap<PathBuf, Option<String>>,
        deleted_topics: BTreeSet<String>,
    ) -> Result<()> {
        self.apply_workspace(files, deleted_topics, BTreeMap::new())
    }

    pub fn apply_workspace(
        &self,
        files: BTreeMap<PathBuf, Option<String>>,
        deleted_topics: BTreeSet<String>,
        workspace: BTreeMap<PathBuf, Option<Vec<u8>>>,
    ) -> Result<()> {
        for id in &deleted_topics {
            ensure!(
                !storage::has_extra_files(&self.root, id)?,
                "topic contains local files"
            );
        }
        Batch::documents(files, deleted_topics, workspace).apply(&self.root)
    }

    /// Refresh derived data after Git checks out new documents.
    pub fn rebuild_index(&self) -> Result<()> {
        transaction::rebuild(&self.root)?;
        Batch::default().apply(&self.root)
    }
}

/// A note mutation, optionally published with a linked repository's local map.
pub enum NoteEdit<'a> {
    Create {
        title: &'a str,
        body: &'a str,
        source: &'a str,
    },
    Update {
        id: &'a str,
        body: &'a str,
    },
    Delete {
        id: &'a str,
    },
}

/// Local-first Markdown vault backed by a rebuildable SQLite FTS5 index.
#[derive(Clone)]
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
        let folder_examples =
            storage::path(&vault.root, Path::new(".bandito/brain-folder-examples-v1"))?;
        let needs_examples = !folder_examples.try_exists()?;
        let mut batch = Batch::default();
        if new_vault {
            for topic in starter::topics() {
                batch.topic(&topic)?;
            }
        } else if needs_examples {
            // The original preset created these folders with an empty summary.
            for (id, title, icon, summary) in starter::BRAIN_FOLDERS {
                if let Some(mut topic) = storage::metadata(&vault.root, id)? {
                    if topic.group == "Второй мозг"
                        && topic.title == title
                        && topic.icon == icon
                        && topic.summary.is_empty()
                    {
                        topic.summary = summary.into();
                        batch.topic(&topic)?;
                    }
                }
            }
        }
        let access_marker =
            storage::path(&vault.root, Path::new(".bandito/index.db-agent-access-v1"))?;
        if storage::path(&vault.root, Path::new(".bandito/settings.json"))?.try_exists()? {
            let mut settings = vault.read_settings()?;
            // Earlier versions could retain both a topic list and the broad grant.
            // Never infer consent to expand an existing list.
            if !access_marker.try_exists()? {
                let mut changed = false;
                for ai in &mut settings.ai_connections {
                    if ai.allow_all_public && !ai.allowed_topics.is_empty() {
                        ai.allow_all_public = false;
                        changed = true;
                    }
                }
                if changed {
                    batch.settings(&settings)?;
                }
            }
        } else {
            batch.settings(&starter::settings())?;
        }
        transaction::rebuild(&vault.root)?;
        batch.apply(&vault.root)?;
        if !access_marker.try_exists()? {
            fs::File::create_new(access_marker)?.sync_all()?;
        }
        if needs_examples {
            // Mark only after committing the migration, including for a fresh vault.
            // A user may subsequently choose to leave a folder description blank.
            fs::File::create_new(folder_examples)?.sync_all()?;
        }
        Ok(vault)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn snapshot(&self) -> Result<VaultSnapshot> {
        let _guard = transaction::lock(&self.root)?;
        self.read_snapshot()
    }

    pub fn desktop_snapshot(&self) -> Result<VaultSnapshot<model::local::VaultSettings>> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        let snapshot = self.read_snapshot()?;
        let mut settings = guard.backup_settings()?;
        settings.preferences = Some(snapshot.settings);
        Ok(VaultSnapshot {
            vault_path: snapshot.vault_path,
            topics: snapshot.topics,
            settings,
        })
    }

    fn read_snapshot(&self) -> Result<VaultSnapshot> {
        Ok(VaultSnapshot {
            vault_path: self.root.display().to_string(),
            topics: self.read_topics()?,
            settings: self.read_settings()?,
        })
    }

    pub fn list_topics(&self) -> Result<Vec<Topic>> {
        let _guard = transaction::lock(&self.root)?;
        self.read_topics()
    }

    fn read_topics(&self) -> Result<Vec<Topic>> {
        let mut topics = storage::list_topics(&self.root)?;
        storage::visible_metadata(&mut topics)?;
        Ok(topics)
    }

    pub fn get_topic(&self, topic_id: &str) -> Result<Option<Topic>> {
        let _guard = transaction::lock(&self.root)?;
        let mut topic = storage::get_topic(&self.root, topic_id)?;
        if let Some(topic) = &mut topic {
            if let Some(parent) = &topic.parent_id {
                topic.private_by_default |= storage::inherited_private(&self.root, parent)?;
            }
        }
        Ok(topic)
    }

    /// Create an empty topic. The stable ID is also its directory name.
    pub fn create_topic(&self, id: &str, group: &str, title: &str) -> Result<Topic> {
        let _guard = transaction::lock(&self.root)?;
        self.create_topic_locked(empty_topic(id, group, title, "✦", false), None, |_| {
            Ok(None)
        })
    }

    pub fn create_topic_custom(
        &self,
        title: &str,
        group: &str,
        icon: &str,
        private_by_default: bool,
    ) -> Result<Topic> {
        self.create_topic_nested(title, group, icon, private_by_default, None)
    }

    pub fn create_topic_nested(
        &self,
        title: &str,
        group: &str,
        icon: &str,
        private_by_default: bool,
        parent_id: Option<&str>,
    ) -> Result<Topic> {
        self.create_topic_nested_with_map(title, group, icon, private_by_default, parent_id, |_| {
            Ok(None)
        })
    }

    /// Record a new linked folder before its first Markdown file exists in Git.
    pub fn create_topic_nested_with_map(
        &self,
        title: &str,
        group: &str,
        icon: &str,
        private_by_default: bool,
        parent_id: Option<&str>,
        record: impl FnOnce(&str) -> Result<Option<(String, String)>>,
    ) -> Result<Topic> {
        let _guard = transaction::lock(&self.root)?;
        let base = topic_slug(title);
        let mut id = base.clone();
        let mut suffix = 2;
        while storage::RESERVED_TOPIC_IDS.contains(&id.as_str())
            || self.topic_dir(&id)?.try_exists()?
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.create_topic_locked(
            empty_topic(&id, group, title.trim(), icon, private_by_default),
            parent_id,
            record,
        )
    }

    fn topic_dir(&self, id: &str) -> Result<PathBuf> {
        storage::check_id(id)?;
        storage::path(&self.root, &Path::new("topics").join(id))
    }

    fn create_topic_locked(
        &self,
        mut topic: Topic,
        parent_id: Option<&str>,
        record: impl FnOnce(&str) -> Result<Option<(String, String)>>,
    ) -> Result<Topic> {
        ensure!(
            !self.topic_dir(&topic.id)?.try_exists()?,
            "topic directory already exists: {}",
            topic.id
        );
        ensure!(!topic.title.trim().is_empty(), "topic title is empty");
        if let Some(parent) = parent_id {
            topic.private_by_default |= storage::inherited_private(&self.root, parent)?;
        }
        topic.parent_id = parent_id.map(str::to_owned);
        let mut batch = Batch::default();
        if let Some((id, map)) = record(&topic.id)? {
            batch.linked_map(&id, map)?;
        }
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(topic)
    }

    pub fn set_topic_privacy(&self, topic_id: &str, private_by_default: bool) -> Result<Topic> {
        let _guard = transaction::lock(&self.root)?;
        let mut topic = storage::get_topic(&self.root, topic_id)?
            .with_context(|| format!("unknown topic: {topic_id}"))?;
        if !private_by_default {
            if let Some(parent) = &topic.parent_id {
                ensure!(
                    !storage::inherited_private(&self.root, parent)?,
                    "parent topic is private"
                );
            }
        }
        topic.private_by_default = private_by_default;
        topic.updated_at = Utc::now().to_rfc3339();
        let mut batch = Batch::default();
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(topic)
    }

    pub fn apply_brain_structure(&self) -> Result<Vec<Topic>> {
        let _guard = transaction::lock(&self.root)?;
        let mut sections = Vec::new();
        let mut batch = Batch::default();
        for (id, title, icon, summary) in starter::BRAIN_FOLDERS {
            let topic = if let Some(existing) = storage::get_topic(&self.root, id)? {
                existing
            } else {
                ensure!(
                    !self.topic_dir(id)?.try_exists()?,
                    "existing topic directory has no metadata: {id}"
                );
                let mut topic = empty_topic(id, "Второй мозг", title, icon, id == "me");
                topic.summary = summary.into();
                batch.topic(&topic)?;
                topic
            };
            sections.push(topic);
        }
        batch.apply(&self.root)?;
        Ok(sections)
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
        self.edit_note_with_map(
            topic_id,
            NoteEdit::Create {
                title,
                body,
                source,
            },
            |_| Ok(None),
        )
    }

    pub fn update_note(&self, topic_id: &str, note_id: &str, body: &str) -> Result<Note> {
        self.edit_note_with_map(topic_id, NoteEdit::Update { id: note_id, body }, |_| {
            Ok(None)
        })
    }

    pub fn delete_note(&self, topic_id: &str, note_id: &str) -> Result<()> {
        self.edit_note_with_map(topic_id, NoteEdit::Delete { id: note_id }, |_| Ok(None))
            .map(drop)
    }

    /// Commit the note, its index entry, and any outbound Git intent together.
    /// The callback receives the original note on deletion.
    pub fn edit_note_with_map(
        &self,
        topic_id: &str,
        edit: NoteEdit<'_>,
        record: impl FnOnce(&Note) -> Result<Option<(String, String)>>,
    ) -> Result<Note> {
        let _guard = transaction::lock(&self.root)?;
        let mut topic = self.metadata(topic_id)?;
        let mut batch = Batch::default();
        let note = match edit {
            NoteEdit::Create {
                title,
                body,
                source,
            } => append_note(&mut batch, &mut topic, title, body, source)?,
            NoteEdit::Update { id, body } => {
                let mut note = storage::read_note(&self.root, topic_id, id)?;
                note.body = body.into();
                note.updated_at = Utc::now().to_rfc3339();
                topic.updated_at.clone_from(&note.updated_at);
                batch.note(&topic.title, &note)?;
                note
            }
            NoteEdit::Delete { id } => {
                let full = storage::get_topic(&self.root, topic_id)?.context("unknown topic")?;
                topic.unread = unread_after_removal(&full, |n| n.id == id);
                let note = full
                    .notes
                    .into_iter()
                    .find(|n| n.id == id)
                    .context("unknown note")?;
                batch.delete_note(topic_id, id)?;
                topic.updated_at = Utc::now().to_rfc3339();
                note
            }
        };
        if let Some((repo_id, map)) = record(&note)? {
            batch.linked_map(&repo_id, map)?;
        }
        batch.topic(&topic)?;
        batch.apply(&self.root)?;
        Ok(note)
    }

    pub fn delete_topic(&self, topic_id: &str) -> Result<()> {
        let _guard = transaction::lock(&self.root)?;
        ensure!(topic_id != "today", "cannot delete the main topic");
        let deleted = self.metadata(topic_id)?;
        let mut batch = Batch::default();
        for mut topic in storage::list_metadata(&self.root)? {
            if topic.parent_id.as_deref() == Some(topic_id) {
                topic.parent_id.clone_from(&deleted.parent_id);
                topic.private_by_default |= deleted.private_by_default;
                topic.updated_at = Utc::now().to_rfc3339();
                batch.topic(&topic)?;
            }
        }
        batch.delete_topic(topic_id)?;
        let mut settings = self.read_settings()?;
        if remove_topic_access(&mut settings, topic_id) {
            batch.settings(&settings)?;
        }
        batch.apply(&self.root)
    }

    pub fn clear_sample_data(&self) -> Result<VaultSnapshot> {
        let _guard = transaction::lock(&self.root)?;
        let mut batch = Batch::default();
        let mut settings = self.read_settings()?;
        let topics = storage::list_topics(&self.root)?;
        // A user may have filed real topics under the old demo. Preserve the
        // demo as their folder while removing its sample notes and tasks.
        let parents: BTreeSet<_> = topics
            .iter()
            .filter_map(|topic| topic.parent_id.clone())
            .collect();
        for mut topic in topics {
            let task_count = topic.tasks.len();
            topic
                .tasks
                .retain(|task| task.source != starter::SAMPLE_SOURCE);
            let (samples, remaining): (Vec<_>, Vec<_>) = topic
                .notes
                .iter()
                .partition(|note| note.source == starter::SAMPLE_SOURCE);
            if starter::is_demo_topic(&topic)
                && !parents.contains(&topic.id)
                && remaining.is_empty()
                && topic.tasks.is_empty()
                && !storage::has_extra_files(&self.root, &topic.id)?
            {
                batch.delete_topic(&topic.id)?;
                if remove_topic_access(&mut settings, &topic.id) {
                    batch.settings(&settings)?;
                }
            } else if !samples.is_empty() || task_count != topic.tasks.len() {
                for note in samples {
                    batch.delete_note(&topic.id, &note.id)?;
                }
                topic.unread = unread_after_removal(&topic, |n| n.source == starter::SAMPLE_SOURCE);
                topic.updated_at = Utc::now().to_rfc3339();
                batch.topic(&topic)?;
            }
        }
        batch.apply(&self.root)?;
        self.read_snapshot()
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

    pub fn delete_task(&self, topic_id: &str, task_id: &str) -> Result<()> {
        self.edit_topic(topic_id, |topic| {
            let index = topic
                .tasks
                .iter()
                .position(|task| task.id == task_id)
                .with_context(|| format!("unknown task: {task_id}"))?;
            topic.tasks.remove(index);
            Ok(())
        })
    }

    pub fn mark_topic_read(&self, topic_id: &str) -> Result<()> {
        self.edit_topic(topic_id, |topic| {
            topic.unread = 0;
            Ok(())
        })
    }

    pub fn search_notes_fts(
        &self,
        query: &str,
        topic_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        let _guard = transaction::lock(&self.root)?;
        index::search_notes(
            &transaction::connection(&self.root)?,
            query,
            topic_id,
            limit,
        )
    }

    pub fn search(&self, query: &str, allowed_topics: Option<&[String]>) -> Result<Vec<SearchHit>> {
        let _guard = transaction::lock(&self.root)?;
        index::search(&transaction::connection(&self.root)?, query, allowed_topics)
    }

    /// Find excerpts for a natural-language question inside an explicit access scope.
    pub fn search_question(&self, question: &str, allowed: &[String]) -> Result<Vec<SearchHit>> {
        let _guard = transaction::lock(&self.root)?;
        index::search_question(&transaction::connection(&self.root)?, question, allowed)
    }

    pub fn import_plugin_output(&self, output: &PluginOutput) -> Result<usize> {
        self.import_plugin_items(&output.plugin_id, &output.items, None)
    }

    /// Import a meeting and its tasks in one transaction. Task provenance can
    /// include the meeting title while the note retains the source app's name.
    pub fn import_plugin_item(
        &self,
        plugin_id: &str,
        item: &model::PluginImportItem,
        task_source: &str,
    ) -> Result<()> {
        self.import_plugin_items(plugin_id, std::slice::from_ref(item), Some(task_source))?;
        Ok(())
    }

    fn import_plugin_items(
        &self,
        plugin_id: &str,
        items: &[model::PluginImportItem],
        task_source: Option<&str>,
    ) -> Result<usize> {
        let _guard = transaction::lock(&self.root)?;
        let mut topics = BTreeMap::new();
        let mut batch = Batch::default();
        for item in items {
            use std::collections::btree_map::Entry;
            let topic = match topics.entry(&item.topic_id) {
                Entry::Vacant(e) => {
                    let metadata = storage::metadata(&self.root, &item.topic_id)?;
                    let topic = match metadata {
                        Some(topic) => topic,
                        None if plugin_id == "granola" && item.topic_id == "calls" => {
                            ensure!(
                                !self.topic_dir("calls")?.try_exists()?,
                                "existing calls directory has no metadata"
                            );
                            empty_topic("calls", "Главное", "Созвоны (Granola)", "mic", false)
                        }
                        None => anyhow::bail!("unknown topic: {}", item.topic_id),
                    };
                    e.insert(topic)
                }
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
                    .map(|text| new_task(text, task_source.unwrap_or(&item.source_label))),
            );
        }
        for topic in topics.values() {
            batch.topic(topic)?;
        }
        batch.apply(&self.root)?;
        Ok(items.len())
    }

    fn read_settings(&self) -> Result<VaultSettings> {
        let path = storage::path(&self.root, Path::new(".bandito/settings.json"))?;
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

fn empty_topic(id: &str, group: &str, title: &str, icon: &str, private_by_default: bool) -> Topic {
    Topic {
        id: id.into(),
        parent_id: None,
        title: title.into(),
        group: group.into(),
        subtitle: String::new(),
        icon: icon.into(),
        icon_bg: "#453425".into(),
        updated_at: Utc::now().to_rfc3339(),
        unread: 0,
        summary: String::new(),
        private_by_default,
        tasks: Vec::new(),
        notes: Vec::new(),
    }
}

fn topic_slug(title: &str) -> String {
    let mut slug = String::new();
    let mut separator = false;
    for c in title.chars().flat_map(char::to_lowercase) {
        if !c.is_alphanumeric() {
            separator = true;
            continue;
        }
        if slug.len() + 1 + c.len_utf8() > 180 {
            break;
        }
        if separator && !slug.is_empty() {
            slug.push('-');
        }
        slug.push(c);
        separator = false;
    }
    if slug.is_empty() {
        return "topic".into();
    }
    // Topic directories travel between macOS and Windows.
    if matches!(slug.as_str(), "con" | "prn" | "aux" | "nul")
        || slug
            .strip_prefix("com")
            .or_else(|| slug.strip_prefix("lpt"))
            .is_some_and(|digit| {
                matches!(
                    digit,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
    {
        slug.insert_str(0, "topic-");
    }
    slug
}

// A topic becomes read as a whole. Notes appended since then are the newest
// by creation time, even if an older note has subsequently been edited.
fn unread_after_removal(topic: &Topic, removed: impl Fn(&Note) -> bool) -> u32 {
    let mut notes: Vec<_> = topic.notes.iter().collect();
    notes.sort_unstable_by(|a, b| b.created_at.cmp(&a.created_at).then(a.id.cmp(&b.id)));
    notes
        .into_iter()
        .take(topic.unread as usize)
        .filter(|n| !removed(n))
        .count() as u32
}

fn remove_topic_access(settings: &mut VaultSettings, topic_id: &str) -> bool {
    let mut changed = false;
    for connection in &mut settings.ai_connections {
        let count = connection.allowed_topics.len();
        connection.allowed_topics.retain(|id| id != topic_id);
        changed |= count != connection.allowed_topics.len();
    }
    changed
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

#[cfg(test)]
mod privacy_tests {
    use super::*;

    #[test]
    fn legacy_backup_url_migrates_by_host_and_disconnect_survives_reopen() -> Result<()> {
        for (url, github) in [
            ("git@github.com:owner/notes.git", true),
            ("https://github.com/owner/notes.git", true),
            ("ssh://git@vault.example/notes.git", false),
            ("https://github.com.example/notes.git", false),
        ] {
            let dir = tempfile::tempdir()?;
            let vault = Vault::open(dir.path())?;
            let path = vault.root().join(".bandito/settings.json");
            let mut raw = serde_json::to_value(vault.load_settings()?)?;
            raw["remote_url"] = url.into();
            fs::write(path, serde_json::to_vec(&raw)?)?;
            let guard = VaultFileGuard::acquire(vault.root())?;
            let settings = guard.backup_settings()?;
            assert_eq!(
                settings.github_backup_remote.as_deref(),
                github.then_some(url)
            );
            assert_eq!(
                settings.vps_backup_remote.as_deref(),
                (!github).then_some(url)
            );
            guard.update_backup_settings(|s| {
                s.github_backup_remote = None;
                s.vps_backup_remote = None;
            })?;
            drop(guard);
            let reopened = Vault::open(dir.path())?;
            let saved = VaultFileGuard::acquire(reopened.root())?.backup_settings()?;
            assert!(saved.github_backup_remote.is_none() && saved.vps_backup_remote.is_none());
        }
        Ok(())
    }

    #[test]
    fn snapshot_reads_and_reopen_preserve_manual_agent_scope() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path())?;
        let mut settings = vault.load_settings()?;
        let assistant = &mut settings.ai_connections[0];
        assistant.enabled = true;
        assistant.allow_all_public = false;
        assistant.allowed_topics = vec!["today".into(), "home".into()];
        vault.save_settings(&settings)?;
        let path = dir.path().join(".bandito/settings.json");
        let before = fs::read(&path)?;
        vault.desktop_snapshot()?;
        vault.snapshot()?;
        let reopened = Vault::open(dir.path())?;
        assert_eq!(reopened.load_settings()?, settings);
        assert_eq!(fs::read(path)?, before);
        Ok(())
    }

    #[test]
    fn toggling_privacy_updates_default_agent_search_scope() -> Result<()> {
        let root = tempfile::tempdir()?;
        let vault = Vault::open(root.path())?;
        vault.apply_brain_structure()?;
        let note = vault.create_note("me", "Checklist", "uniqueprivacytoken", "Test")?;
        let reader = Vault::open(root.path())?;
        let visible = || -> Result<bool> {
            let scope: Vec<_> = reader
                .list_topics()?
                .into_iter()
                .filter(|topic| !topic.private_by_default)
                .map(|topic| topic.id)
                .collect();
            Ok(reader
                .search("uniqueprivacytoken", Some(&scope))?
                .iter()
                .any(|hit| hit.note_id == note.id))
        };
        assert!(!visible()?);
        vault.set_topic_privacy("me", false)?;
        assert!(visible()?);
        vault.set_topic_privacy("me", true)?;
        assert!(!visible()?);
        Ok(())
    }
}
