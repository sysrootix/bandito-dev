//! Apply a linked repository's notes and sync baseline in one vault transaction.
use crate::{
    empty_topic, model::Note, model::Topic, remove_topic_access, storage, transaction,
    unread_after_removal, Batch, Vault,
};
use anyhow::{ensure, Context, Result};
use chrono::Utc;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub struct LinkedImport<'a> {
    vault: &'a Vault,
    group: &'a str,
    batch: Batch,
    topics: BTreeMap<String, Topic>,
    dirty: BTreeSet<String>,
    removals: BTreeMap<String, BTreeSet<String>>,
    removed_topics: BTreeSet<String>,
}

impl Vault {
    /// Keep the conflict check, document changes, search index and baseline under
    /// the same lock. A callback error drops all staged modifications.
    pub fn edit_linked_repo(
        &self,
        repo_id: &str,
        edit: impl FnOnce(&mut LinkedImport<'_>) -> Result<String>,
    ) -> Result<()> {
        self.import_from_source("GitHub", |import| {
            let map = edit(import)?;
            import.batch.linked_map(repo_id, map)
        })
    }

    /// Stage source folders and notes under one lock, including duplicate checks.
    pub fn import_from_source<T>(
        &self,
        group: &str,
        edit: impl FnOnce(&mut LinkedImport<'_>) -> Result<T>,
    ) -> Result<T> {
        let _guard = transaction::lock(self.root())?;
        let mut import = LinkedImport {
            group,
            vault: self,
            batch: Batch::default(),
            topics: BTreeMap::new(),
            dirty: BTreeSet::new(),
            removals: BTreeMap::new(),
            removed_topics: BTreeSet::new(),
        };
        let result = edit(&mut import)?;
        for (id, removed) in import.removals {
            let old = storage::get_topic(self.root(), &id)?.context("missing topic")?;
            let retained = unread_after_removal(&old, |n| removed.contains(&n.id));
            let topic = import.topics.get_mut(&id).context("missing topic")?;
            topic.unread = topic.unread.saturating_sub(old.unread - retained);
        }
        if !import.removed_topics.is_empty() {
            let mut settings = self.read_settings()?;
            let mut changed = false;
            for id in &import.removed_topics {
                changed |= remove_topic_access(&mut settings, id);
            }
            if changed {
                import.batch.settings(&settings)?;
            }
        }
        for id in import.dirty {
            import.batch.topic(&import.topics[&id])?;
        }
        import.batch.apply(self.root())?;
        Ok(result)
    }
    /// Explicit disconnect with removal. Validate all affected topics before
    /// moving any directories to the undo journal's trash.
    pub fn detach_linked_repo(
        &self,
        repo_id: &str,
        registry: String,
        ids: &BTreeSet<String>,
        allow_note: impl Fn(&Note) -> bool,
    ) -> Result<()> {
        let _guard = transaction::lock(self.root())?;
        let mut batch = Batch::default();
        batch.unlink_repo(repo_id, registry)?;
        if ids.is_empty() {
            return batch.apply(self.root());
        }
        let mut metadata = storage::list_metadata(self.root())?;
        storage::visible_metadata(&mut metadata)?;
        let parents: BTreeMap<_, _> = metadata
            .iter()
            .map(|topic| (topic.id.clone(), topic.parent_id.clone()))
            .collect();
        let mut settings = self.read_settings()?;
        let mut settings_changed = false;
        for id in ids {
            let Some(topic) = storage::get_topic(self.root(), id)? else {
                continue;
            };
            ensure!(
                topic.group == "GitHub"
                    && !storage::RESERVED_TOPIC_IDS.contains(&id.as_str())
                    && topic.tasks.is_empty()
                    && topic.notes.iter().all(&allow_note)
                    && !storage::has_extra_files(self.root(), id)?,
                "В теме «{}» есть локальные данные. Отключите репозиторий с сохранением заметок.",
                topic.title
            );
            settings_changed |= remove_topic_access(&mut settings, id);
            batch.delete_topic(id)?;
        }
        for mut topic in metadata {
            if ids.contains(&topic.id) || !topic.parent_id.as_ref().is_some_and(|p| ids.contains(p))
            {
                continue;
            }
            while let Some(id) = topic.parent_id.as_ref().filter(|id| ids.contains(*id)) {
                topic.parent_id = parents.get(id).context("missing parent folder")?.clone();
            }
            // visible_metadata recorded the child's effective privacy before
            // removing any ancestor. Persist it with the new parent.
            topic.updated_at = Utc::now().to_rfc3339();
            batch.topic(&topic)?;
        }
        if settings_changed {
            batch.settings(&settings)?;
        }
        batch.apply(self.root())
    }
}

impl LinkedImport<'_> {
    /// Keeping notes on disconnect leaves the previous tree in place.
    /// A fresh link receives its own IDs and cannot claim those notes.
    pub fn vacant_folder_id(&self, base: &str) -> Result<String> {
        let mut id = base.to_owned();
        let mut suffix = 2;
        while self.topics.contains_key(&id) || self.vault.topic_dir(&id)?.try_exists()? {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        Ok(id)
    }

    /// Register folders in parent-first order. A mapped folder that a user
    /// deleted or moved is a conflict, even if its title is still available.
    pub fn ensure_folder(
        &mut self,
        id: &str,
        title: &str,
        parent: Option<&str>,
        private: bool,
        allow_create: bool,
    ) -> Result<bool> {
        if self.topics.contains_key(id) {
            return Ok(false);
        }
        let private = private
            || parent
                .map(|id| {
                    self.topics
                        .get(id)
                        .map(|topic| topic.private_by_default)
                        .context("missing parent folder")
                })
                .transpose()?
                .unwrap_or_default();
        let (topic, created) = match storage::metadata(self.vault.root(), id)? {
            Some(topic) => {
                ensure!(
                    topic.parent_id.as_deref() == parent,
                    "Папка «{title}» перемещена в другое место."
                );
                (topic, false)
            }
            None => {
                ensure!(allow_create, "Папка «{title}» удалена из памяти.");
                ensure!(
                    !self.vault.topic_dir(id)?.try_exists()?,
                    "folder ID is in use"
                );
                ensure!(!title.trim().is_empty(), "empty folder title");
                let mut topic = empty_topic(id, self.group, title, "folder", private);
                topic.parent_id = parent.map(str::to_owned);
                self.dirty.insert(id.into());
                (topic, true)
            }
        };
        self.topics.insert(id.into(), topic);
        Ok(created)
    }

    /// Follow a source folder's stable ID across renames and moves.
    /// Existing notes and local edits stay in the same topic directory.
    pub fn sync_source_folder(
        &mut self,
        id: &str,
        title: &str,
        parent: Option<&str>,
    ) -> Result<()> {
        if self.topics.contains_key(id) {
            return Ok(());
        }
        let Some(mut topic) = storage::metadata(self.vault.root(), id)? else {
            return self.ensure_folder(id, title, parent, false, true).map(drop);
        };
        ensure!(
            topic.group == self.group,
            "folder ID belongs to a different source"
        );
        ensure!(!title.trim().is_empty(), "empty folder title");
        let parent_private = parent
            .map(|p| {
                self.topics
                    .get(p)
                    .map(|t| t.private_by_default)
                    .context("missing parent folder")
            })
            .transpose()?
            .unwrap_or(false);
        let moved = topic.parent_id.as_deref() != parent;
        let renamed = topic.title != title;
        if moved || renamed || (parent_private && !topic.private_by_default) {
            // Moving out of a private ancestor must preserve its protection.
            topic.private_by_default |=
                parent_private || (moved && storage::inherited_private(self.vault.root(), id)?);
            topic.parent_id = parent.map(str::to_owned);
            if renamed {
                topic.title = title.to_owned();
                self.batch.update_search_title(id, title);
            }
            topic.updated_at = Utc::now().to_rfc3339();
            self.dirty.insert(id.to_owned());
        }
        self.topics.insert(id.to_owned(), topic);
        Ok(())
    }

    /// Explicit removal of a linked subtree, including its local descendants.
    /// Return the affected IDs so the caller can validate its path mapping
    /// before the changes and outbound intent are committed together.
    pub fn remove_subtree(&mut self, root: &str) -> Result<BTreeSet<String>> {
        let topics = storage::list_metadata(self.vault.root())?;
        let order = storage::tree_order(&topics, |t| {
            (&t.id, t.parent_id.as_deref(), t.private_by_default)
        })?;
        let mut ids = BTreeSet::new();
        for (index, _, _) in order {
            let topic = &topics[index];
            if topic.id == root || topic.parent_id.as_ref().is_some_and(|id| ids.contains(id)) {
                ensure!(topic.id != "today", "cannot delete the main topic");
                ids.insert(topic.id.clone());
                self.batch.delete_topic(&topic.id)?;
                self.removed_topics.insert(topic.id.clone());
            }
        }
        ensure!(!ids.is_empty(), "unknown topic");
        Ok(ids)
    }

    /// Candidates are ordered deepest first. Only remove empty leaves of the
    /// actual vault tree, including staged note deletions from this pull.
    pub fn prune_empty_folders(&mut self, candidates: &[String]) -> Result<BTreeSet<String>> {
        let mut removed = BTreeSet::new();
        if candidates.is_empty() {
            return Ok(removed);
        }
        let mut children: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for topic in storage::list_metadata(self.vault.root())?
            .iter()
            .chain(self.topics.values())
        {
            if let Some(parent) = &topic.parent_id {
                children
                    .entry(parent.clone())
                    .or_default()
                    .insert(topic.id.clone());
            }
        }
        for id in candidates {
            if children.get(id).is_some_and(|kids| !kids.is_empty()) {
                continue;
            }
            let Some(topic) = storage::get_topic(self.vault.root(), id)? else {
                removed.insert(id.clone());
                continue;
            };
            if !topic.tasks.is_empty()
                || topic.notes.iter().any(|n| {
                    !self
                        .removals
                        .get(id)
                        .is_some_and(|removed| removed.contains(&n.id))
                })
                || storage::has_extra_files(self.vault.root(), id)?
            {
                continue;
            }
            if let Some(kids) = topic.parent_id.as_ref().and_then(|p| children.get_mut(p)) {
                kids.remove(id);
            }
            self.batch.delete_topic(id)?;
            self.dirty.remove(id);
            self.removals.remove(id);
            self.removed_topics.insert(id.clone());
            removed.insert(id.clone());
        }
        Ok(removed)
    }

    pub fn note(&self, topic: &str, id: &str) -> Result<Option<Note>> {
        let root = self.vault.root();
        if storage::path(root, &storage::note_file(topic, id)?)?.try_exists()? {
            return Ok(Some(storage::read_note(root, topic, id)?));
        }
        Ok(None)
    }

    /// The stable ID and original creation time come from the caller's comparison.
    pub fn put_note(&mut self, note: &Note, is_new: bool) -> Result<()> {
        ensure!(!note.title.trim().is_empty(), "empty note title");
        let topic = self
            .topics
            .get_mut(&note.topic_id)
            .context("unknown folder")?;
        topic.updated_at = Utc::now().to_rfc3339();
        if is_new {
            topic.unread = topic.unread.saturating_add(1);
        }
        self.dirty.insert(topic.id.clone());
        self.batch.note(&topic.title, note)
    }

    pub fn remove_note(&mut self, topic_id: &str, id: &str) -> Result<()> {
        let topic = match self.topics.entry(topic_id.into()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry
                .insert(storage::metadata(self.vault.root(), topic_id)?.context("unknown folder")?),
        };
        topic.updated_at = Utc::now().to_rfc3339();
        self.dirty.insert(topic_id.into());
        self.removals
            .entry(topic_id.into())
            .or_default()
            .insert(id.into());
        self.batch.delete_note(topic_id, id)
    }
}

/// The only non-document paths the linked import journal can recover.
pub(crate) fn map_path(id: &str) -> Result<std::path::PathBuf> {
    ensure!(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "invalid linked repository ID"
    );
    Ok(Path::new(".bandito/linked-maps").join(format!("{id}.json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnect_checks_the_whole_tree_then_preserves_private_children() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let vault = Vault::open(temp.path())?;
        let repo = "a".repeat(64);
        vault.edit_linked_repo(&repo, |edit| {
            edit.ensure_folder("linked", "Repo", None, false, true)?;
            edit.ensure_folder("mine", "Приватное", Some("linked"), true, true)?;
            Ok("{}".into())
        })?;
        let keep =
            vault.create_topic_nested("Локальная", "Мои темы", "folder", false, Some("mine"))?;
        let note = vault.create_note("linked", "Запись", "ExamplePayload", "GitHub")?;
        let ids = BTreeSet::from(["linked".into(), "mine".into()]);
        assert!(vault
            .detach_linked_repo(&repo, "[]".into(), &ids, |_| false)
            .is_err());
        assert!(vault.get_topic("mine")?.is_some());
        let extra = temp.path().join("topics/mine/file.bin");
        std::fs::write(&extra, b"mine")?;
        assert!(vault
            .detach_linked_repo(&repo, "[]".into(), &ids, |n| n.id == note.id)
            .is_err());
        assert_eq!(vault.search("ExamplePayload", None)?.len(), 1);
        std::fs::remove_file(extra)?;
        let mut settings = vault.load_settings()?;
        settings.ai_connections[0]
            .allowed_topics
            .push("linked".into());
        vault.save_settings(&settings)?;
        vault.detach_linked_repo(&repo, "[]".into(), &ids, |n| n.id == note.id)?;
        let kept = vault.get_topic(&keep.id)?.unwrap();
        assert!(kept.private_by_default);
        assert!(kept.parent_id.is_none());
        assert!(vault.get_topic("linked")?.is_none());
        assert!(vault.get_topic("mine")?.is_none());
        assert!(vault.search("ExamplePayload", None)?.is_empty());
        assert!(!vault.load_settings()?.ai_connections[0]
            .allowed_topics
            .contains(&"linked".into()));
        Ok(())
    }
}
