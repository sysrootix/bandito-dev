//! Markdown is authoritative. All Vault operations take the same advisory file
//! lock. Before replacing any document, persist its previous contents in an
//! undo journal. Removing that journal after the SQLite commit publishes the
//! batch. A surviving journal is rolled back before any subsequent Vault read.
use crate::{
    brain_index, incremental, index,
    model::{Note, Topic},
    storage,
};
use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

const JOURNAL: &str = ".bandito/index.db-undo";
const INDEX: &str = ".bandito/index.db";
const TRASH: &str = ".bandito/index.db-trash";

pub(crate) fn lock(root: &Path) -> Result<File> {
    crate::prepare_metadata(root)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(storage::path(root, Path::new(".bandito/index.db-lock"))?)?;
    lock.lock()?;
    recover(root)?;
    Ok(lock)
}

pub(crate) fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn temporary(root: &Path) -> Result<tempfile::NamedTempFile> {
    Ok(tempfile::Builder::new()
        .prefix("index.db-tmp-")
        .tempfile_in(root.join(".bandito"))?)
}

fn replace(root: &Path, relative: &Path, data: &[u8]) -> Result<()> {
    let dest = storage::path(root, relative)?;
    let mut temp = temporary(root)?;
    temp.write_all(data)?;
    temp.as_file().sync_all()?;
    temp.persist(&dest)?;
    sync_dir(dest.parent().context("missing destination directory")?)
}

pub(crate) fn connection(root: &Path) -> Result<Connection> {
    for suffix in ["-journal", "-wal", "-shm"] {
        storage::path(root, Path::new(&format!("{INDEX}{suffix}")))?;
    }
    Ok(Connection::open(storage::path(root, Path::new(INDEX))?)?)
}

pub(crate) fn rebuild(root: &Path) -> Result<()> {
    let path = storage::path(root, Path::new(INDEX))?;
    if path.try_exists()? {
        match refresh_existing(root) {
            Ok(true) => return Ok(()),
            Ok(false) => (),
            // Never replace a busy database or mask a storage/permission failure.
            Err(err) if invalid_cache(&err) => (),
            Err(err) => return Err(err),
        }
    }
    replace_index(root)
}

fn invalid_cache(err: &anyhow::Error) -> bool {
    use rusqlite::{Error, ErrorCode};
    match err.downcast_ref::<Error>() {
        Some(Error::SqliteFailure(code, _)) => matches!(
            code.code,
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase | ErrorCode::Unknown
        ),
        Some(Error::InvalidColumnType(..) | Error::FromSqlConversionFailure(..)) => true,
        _ => false,
    }
}

fn refresh_existing(root: &Path) -> Result<bool> {
    let mut db = connection(root)?;
    let tx = db.transaction()?;
    if tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i32>(0))? != index::VERSION {
        return Ok(false);
    }
    // Check the FTS schema and row count without reading all stored bodies.
    tx.prepare("SELECT updated_at,source FROM notes_fts LIMIT 0")?;
    if !tx.query_row(
        "SELECT (SELECT count(*) FROM notes_fts_docsize) = (SELECT count(*) FROM fingerprints)",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(false);
    }
    incremental::refresh(&tx, root)?;
    tx.commit()?;
    Ok(true)
}

// Build a fresh database before replacing an obsolete or damaged cache.
fn replace_index(root: &Path) -> Result<()> {
    let temp = temporary(root)?;
    {
        let mut db = Connection::open(temp.path())?;
        let tx = db.transaction()?;
        index::init(&tx)?;
        incremental::refresh(&tx, root)?;
        tx.commit()?;
    }
    for suffix in ["-journal", "-wal", "-shm"] {
        let file = storage::path(root, Path::new(&format!("{INDEX}{suffix}")))?;
        if file.try_exists()? {
            fs::remove_file(file)?;
        }
    }
    temp.persist(storage::path(root, Path::new(INDEX))?)?;
    sync_dir(&root.join(".bandito"))
}

#[derive(Default)]
pub(crate) struct Batch {
    files: BTreeMap<PathBuf, Option<String>>,
    workspace: BTreeMap<PathBuf, Option<Vec<u8>>>,
    deleted_notes: Vec<(String, String)>,
    renamed_topics: BTreeMap<String, String>,
    deleted_topics: BTreeSet<String>,
    notes: Vec<(String, Note)>,
    topics: BTreeMap<String, Topic>,
    rebuild_index: bool,
}

impl Batch {
    pub(crate) fn documents(
        files: BTreeMap<PathBuf, Option<String>>,
        deleted_topics: BTreeSet<String>,
        workspace: BTreeMap<PathBuf, Option<Vec<u8>>>,
    ) -> Self {
        Self {
            files,
            workspace,
            deleted_topics,
            rebuild_index: true,
            ..Self::default()
        }
    }

    pub(crate) fn topic(&mut self, topic: &Topic) -> Result<()> {
        let mut metadata = topic.clone();
        metadata.notes.clear();
        self.topics.insert(topic.id.clone(), metadata);
        self.files.insert(
            storage::topic_file(&topic.id)?,
            Some(storage::encode_topic(topic)?),
        );
        Ok(())
    }

    pub(crate) fn update_search_title(&mut self, id: &str, title: &str) {
        self.renamed_topics.insert(id.to_owned(), title.to_owned());
    }

    pub(crate) fn note(&mut self, title: &str, note: &Note) -> Result<()> {
        self.files.insert(
            storage::note_file(&note.topic_id, &note.id)?,
            Some(storage::encode_note(note)?),
        );
        self.notes.push((title.into(), note.clone()));
        Ok(())
    }

    pub(crate) fn delete_note(&mut self, topic_id: &str, note_id: &str) -> Result<()> {
        self.files
            .insert(storage::note_file(topic_id, note_id)?, None);
        self.deleted_notes.push((topic_id.into(), note_id.into()));
        Ok(())
    }

    pub(crate) fn delete_topic(&mut self, topic_id: &str) -> Result<()> {
        storage::check_id(topic_id)?;
        self.deleted_topics.insert(topic_id.into());
        Ok(())
    }

    pub(crate) fn linked_map(&mut self, id: &str, map: String) -> Result<()> {
        self.files
            .insert(crate::linked_import::map_path(id)?, Some(map));
        Ok(())
    }

    pub(crate) fn unlink_repo(&mut self, id: &str, registry: String) -> Result<()> {
        self.files.insert(crate::linked_import::map_path(id)?, None);
        self.files
            .insert(".bandito/linked-repos.json".into(), Some(registry));
        Ok(())
    }
    pub(crate) fn settings(&mut self, settings: &crate::model::VaultSettings) -> Result<()> {
        self.files.insert(
            ".bandito/settings.json".into(),
            Some(serde_json::to_string_pretty(settings)? + "\n"),
        );
        Ok(())
    }

    pub(crate) fn apply(mut self, root: &Path) -> Result<()> {
        ensure!(
            self.files.keys().all(|p| !brain_index::is_derived(p)),
            "canonical batch contains a derived document"
        );
        if !self.rebuild_index
            && (!self.deleted_notes.is_empty() || !self.deleted_topics.is_empty())
        {
            let mut log = crate::tombstones::Tombstones::load(root)?;
            let now = chrono::Utc::now().to_rfc3339();
            for id in &self.deleted_topics {
                log.deleted_topics.insert(id.clone(), now.clone());
            }
            for (_, id) in &self.deleted_notes {
                log.deleted_notes.insert(id.clone(), now.clone());
            }
            self.files.insert(
                crate::tombstones::PATH.into(),
                Some(serde_json::to_string(&log)?),
            );
        }
        let managed = brain_index::managed_paths(root)?;
        let mut undo = Journal::capture(root, self.files.keys().chain(managed.iter()))?;
        for path in self.workspace.keys() {
            ensure!(
                !undo.previous.contains_key(path),
                "duplicate workspace destination"
            );
            let file = storage::path(root, path)?;
            let bytes = if file.try_exists()? {
                Some(fs::read(file)?)
            } else {
                None
            };
            undo.workspace.insert(path.clone(), bytes);
            if let Some(parent) = path.parent() {
                if !root.join(parent).try_exists()? {
                    undo.created_dirs.insert(parent.into());
                }
            }
        }
        undo.deleted_topics = self.deleted_topics;
        undo.validate()?;
        let mut db = connection(root)?;
        let current_ver: i32 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap_or(0);
        if current_ver != index::VERSION {
            drop(db);
            replace_index(root)?;
            db = connection(root)?;
        }
        let tx = db.transaction()?;
        for topic in self.topics.values() {
            index::put_topic(&tx, topic)?;
        }
        for (id, title) in &self.renamed_topics {
            tx.execute(
                "UPDATE notes_fts SET topic_title = ?1 WHERE topic_id = ?2",
                [title, id],
            )?;
        }
        for (_, note) in &self.notes {
            let path = storage::note_file(&note.topic_id, &note.id)?;
            if undo.previous[&path].is_none() {
                index::count_notes(&tx, &note.topic_id, 1)?;
            }
        }
        for (topic_id, note_id) in self.deleted_notes {
            incremental::forget(&tx, &storage::note_file(&topic_id, &note_id)?)?;
            index::count_notes(&tx, &topic_id, -1)?;
        }
        if !self.rebuild_index {
            for id in &undo.deleted_topics {
                tx.execute("DELETE FROM fingerprints WHERE topic_id=?1", [id])?;
                tx.execute("DELETE FROM topics WHERE id=?1", [id])?;
            }
            let index = brain_index::render_index(&tx)?;
            for path in &managed {
                let contents = brain_index::contents(&index, path)?;
                if undo.previous[path].as_ref() != Some(&contents) {
                    self.files.insert(path.clone(), Some(contents));
                }
            }
        }
        if self.workspace.is_empty() && self.files.is_empty() && undo.deleted_topics.is_empty() {
            return Ok(());
        }
        replace(root, Path::new(JOURNAL), &serde_json::to_vec(&undo)?)?;

        let result = (|| -> Result<()> {
            for dir in &undo.created_dirs {
                let path = storage::path(root, dir)?;
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(&path)?;
                sync_dir(path.parent().context("missing parent directory")?)?;
            }
            for (path, contents) in self.workspace {
                write_workspace_file(root, &path, contents.as_deref())?;
            }
            for (path, contents) in self.files {
                if brain_index::is_derived(&path) && !brain_index::writable(root, &path)? {
                    continue;
                }
                if let Some(contents) = contents {
                    replace(root, &path, contents.as_bytes())?;
                } else {
                    let file = storage::path(root, &path)?;
                    fs::remove_file(&file)?;
                    sync_dir(file.parent().context("missing parent directory")?)?;
                }
            }
            if !undo.deleted_topics.is_empty() {
                let trash = storage::path(root, Path::new(TRASH))?;
                fs::create_dir(&trash)?;
                sync_dir(&root.join(".bandito"))?;
                for id in &undo.deleted_topics {
                    let topic = storage::path(root, &Path::new("topics").join(id))?;
                    fs::rename(topic, trash.join(id))?;
                }
                sync_dir(&trash)?;
                sync_dir(&root.join("topics"))?;
            }
            for (title, note) in &self.notes {
                incremental::store(&tx, root, title, note)?;
            }
            tx.commit()?;
            Ok(())
        })();
        // Windows requires the old SQLite database to be closed before replacement.
        drop(db);
        let result = result.and_then(|()| {
            if self.rebuild_index {
                rebuild(root)?;
                let index = brain_index::render_index(&connection(root)?)?;
                for path in &managed {
                    let contents = brain_index::contents(&index, path)?;
                    if undo.previous[path].as_ref() != Some(&contents)
                        && brain_index::writable(root, path)?
                    {
                        replace(root, path, contents.as_bytes())?;
                    }
                }
            }
            clear_journal(root)
        });
        if let Err(error) = result {
            recover(root)
                .with_context(|| format!("could not roll back vault changes after: {error}"))?;
            return Err(error);
        }
        if !undo.deleted_topics.is_empty() {
            discard_trash(root)?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Journal {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    workspace: BTreeMap<PathBuf, Option<Vec<u8>>>,
    previous: BTreeMap<PathBuf, Option<String>>,
    created_dirs: BTreeSet<PathBuf>,
    #[serde(default)]
    deleted_topics: BTreeSet<String>,
}

impl Journal {
    fn capture<'a>(root: &Path, paths: impl Iterator<Item = &'a PathBuf>) -> Result<Self> {
        let mut journal = Journal {
            workspace: BTreeMap::new(),
            previous: BTreeMap::new(),
            created_dirs: BTreeSet::new(),
            deleted_topics: BTreeSet::new(),
        };
        for rel in paths {
            let file = storage::path(root, rel)?;
            let previous = match fs::read_to_string(file) {
                Ok(data) => Some(data),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            journal.previous.insert(rel.clone(), previous);
            for dir in rel.ancestors().skip(1) {
                if root.join(dir).try_exists()? {
                    break;
                }
                journal.created_dirs.insert(dir.into());
            }
        }
        Ok(journal)
    }

    fn validate(&self) -> Result<()> {
        for id in &self.deleted_topics {
            storage::check_id(id)?;
            ensure!(id != "today", "invalid deleted topic in vault journal");
        }
        let mut parents = BTreeSet::new();
        for file in self.workspace.keys() {
            let parts: Vec<_> = file
                .iter()
                .map(|part| part.to_str().unwrap_or(""))
                .collect();
            let valid = match parts.as_slice() {
                [".bandito", "tombstones.json"
                | "linked-repos.json"
                | "calendars.json"
                | "google-accounts.json"] => true,
                [".bandito", "secrets", "master.key" | "credentials.enc.json" | "secrets.enc.json"] => {
                    true
                }
                [".bandito", "linked-maps", name] => name.strip_suffix(".json").is_some_and(|id| {
                    !id.is_empty()
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                }),
                _ => false,
            };
            ensure!(
                valid && !self.previous.contains_key(file),
                "invalid workspace journal path"
            );
            if parts.len() == 3 {
                parents.insert(file.parent().unwrap());
            }
        }
        for (file, previous) in &self.previous {
            let parts: Vec<_> = file
                .iter()
                .map(|part| part.to_str().unwrap_or(""))
                .collect();
            let valid = match parts.as_slice() {
                [".bandito", "settings.json" | "linked-repos.json" | "tombstones.json"] => true,
                [".bandito", "linked-maps", name] => name
                    .strip_suffix(".json")
                    .is_some_and(|id| crate::linked_import::map_path(id).is_ok_and(|p| p == *file)),
                ["INDEX.md" | "AGENTS.md"] => previous
                    .as_ref()
                    .is_none_or(|text| brain_index::is_managed_document(text.as_bytes())),
                ["topics", id, "topic.yaml"] => storage::topic_file(id)? == *file,
                ["topics", id, "notes", name] => name
                    .strip_suffix(".md")
                    .is_some_and(|n| storage::note_file(id, n).is_ok_and(|p| p == *file)),
                _ => false,
            };
            ensure!(valid, "invalid path in vault journal");
            parents.extend(
                file.ancestors()
                    .skip(1)
                    .filter(|p| p.starts_with("topics") || *p == Path::new(".bandito/linked-maps")),
            );
        }
        ensure!(
            self.created_dirs
                .iter()
                .all(|p| parents.contains(p.as_path())),
            "invalid directory in vault journal"
        );
        Ok(())
    }
}

fn write_workspace_file(root: &Path, file: &Path, bytes: Option<&[u8]>) -> Result<()> {
    let path = storage::path(root, file)?;
    if let Some(data) = bytes {
        if !fs::read(&path).is_ok_and(|old| old == data) {
            replace(root, file, data)?;
        }
    } else if path.try_exists()? {
        fs::remove_file(&path)?;
        sync_dir(path.parent().context("no parent")?)?;
    }
    Ok(())
}

fn clear_journal(root: &Path) -> Result<()> {
    fs::remove_file(root.join(JOURNAL))?;
    sync_dir(&root.join(".bandito"))
}

fn discard_trash(root: &Path) -> Result<()> {
    let trash = storage::path(root, Path::new(TRASH))?;
    if trash.try_exists()? {
        fs::remove_dir_all(trash)?;
        sync_dir(&root.join(".bandito"))?;
    }
    Ok(())
}

fn recover(root: &Path) -> Result<()> {
    let path = storage::path(root, Path::new(JOURNAL))?;
    if !path.try_exists()? {
        // A crash can leave a committed deletion waiting for cleanup.
        return discard_trash(root);
    }
    let mut undo: Journal = serde_json::from_slice(&fs::read(path)?)?;
    // Pre-rename journals reference the same settings file under its old path.
    if let Some(previous) = undo.previous.remove(Path::new(".kora/settings.json")) {
        ensure!(
            undo.previous
                .insert(".bandito/settings.json".into(), previous)
                .is_none(),
            "conflicting settings paths in vault journal"
        );
    }
    undo.validate()?;
    for id in &undo.deleted_topics {
        let backup = storage::path(root, &Path::new(TRASH).join(id))?;
        if backup.try_exists()? {
            let topic = storage::path(root, &Path::new("topics").join(id))?;
            fs::rename(backup, topic)?;
            sync_dir(&root.join("topics"))?;
            sync_dir(&root.join(TRASH))?;
        }
    }
    discard_trash(root)?;
    for (file, previous) in &undo.previous {
        // An owner can take over a generated file while Bandito is stopped.
        if brain_index::is_derived(file) && !brain_index::writable(root, file)? {
            continue;
        }
        let path = storage::path(root, file)?;
        if let Some(contents) = previous {
            // Files later in an interrupted batch may never have been touched.
            if !fs::read(&path).is_ok_and(|current| current == contents.as_bytes()) {
                replace(root, file, contents.as_bytes())?;
            }
        } else if path.try_exists()? {
            fs::remove_file(&path)?;
            sync_dir(path.parent().context("missing parent directory")?)?;
        }
    }
    for (file, bytes) in &undo.workspace {
        write_workspace_file(root, file, bytes.as_deref())?;
    }
    for dir in undo.created_dirs.iter().rev() {
        let path = storage::path(root, dir)?;
        if path.try_exists()? {
            fs::remove_dir(&path)?;
            sync_dir(path.parent().context("missing parent directory")?)?;
        }
    }
    rebuild(root)?;
    clear_journal(root)
}
