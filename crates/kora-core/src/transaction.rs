//! Markdown is authoritative. All Vault operations take the same advisory file
//! lock. Before replacing any document, persist its previous contents in an
//! undo journal. Removing that journal after the SQLite commit publishes the
//! batch. A surviving journal is rolled back before any subsequent Vault read.
use crate::{
    index,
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

const JOURNAL: &str = ".kora/index.db-undo";
const INDEX: &str = ".kora/index.db";

pub(crate) fn lock(root: &Path) -> Result<File> {
    let state = storage::path(root, Path::new(".kora"))?;
    fs::create_dir_all(&state)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(storage::path(root, Path::new(".kora/index.db-lock"))?)?;
    lock.lock()?;
    recover(root)?;
    Ok(lock)
}

fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn temporary(root: &Path) -> Result<tempfile::NamedTempFile> {
    Ok(tempfile::Builder::new()
        .prefix("index.db-tmp-")
        .tempfile_in(root.join(".kora"))?)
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

// Build a fresh database before replacing the cache. This also handles an
// obsolete schema or damaged SQLite file without touching any user document.
pub(crate) fn rebuild(root: &Path) -> Result<()> {
    let topics = storage::list_topics(root)?;
    let temp = temporary(root)?;
    {
        let mut db = Connection::open(temp.path())?;
        let tx = db.transaction()?;
        index::init(&tx)?;
        for topic in &topics {
            for note in &topic.notes {
                index::insert(&tx, &topic.title, note)?;
            }
        }
        tx.commit()?;
    }
    for suffix in ["-journal", "-wal", "-shm"] {
        let file = storage::path(root, Path::new(&format!("{INDEX}{suffix}")))?;
        if file.try_exists()? {
            fs::remove_file(file)?;
        }
    }
    temp.persist(storage::path(root, Path::new(INDEX))?)?;
    sync_dir(&root.join(".kora"))
}

#[derive(Default)]
pub(crate) struct Batch {
    files: BTreeMap<PathBuf, String>,
    notes: Vec<(String, Note)>,
}

impl Batch {
    pub(crate) fn topic(&mut self, topic: &Topic) -> Result<()> {
        self.files.insert(
            storage::topic_file(&topic.id)?,
            storage::encode_topic(topic)?,
        );
        Ok(())
    }

    pub(crate) fn note(&mut self, title: &str, note: &Note) -> Result<()> {
        self.files.insert(
            storage::note_file(&note.topic_id, &note.id)?,
            storage::encode_note(note)?,
        );
        self.notes.push((title.into(), note.clone()));
        Ok(())
    }

    pub(crate) fn settings(&mut self, settings: &crate::model::VaultSettings) -> Result<()> {
        self.files.insert(
            ".kora/settings.json".into(),
            serde_json::to_string_pretty(settings)? + "\n",
        );
        Ok(())
    }

    pub(crate) fn apply(self, root: &Path) -> Result<()> {
        if self.files.is_empty() {
            return Ok(());
        }
        let undo = Journal::capture(root, self.files.keys())?;
        let mut db = connection(root)?;
        let tx = db.transaction()?;
        for (title, note) in &self.notes {
            let path = storage::note_file(&note.topic_id, &note.id)?;
            if undo.previous[&path].is_some() {
                tx.execute(
                    "DELETE FROM notes_fts WHERE topic_id = ?1 AND note_id = ?2",
                    [&note.topic_id, &note.id],
                )?;
            }
            index::insert(&tx, title, note)?;
        }
        replace(root, Path::new(JOURNAL), &serde_json::to_vec(&undo)?)?;

        let result = (|| -> Result<()> {
            for dir in &undo.created_dirs {
                let path = storage::path(root, dir)?;
                fs::create_dir(&path)?;
                sync_dir(path.parent().context("missing parent directory")?)?;
            }
            for (path, contents) in self.files {
                replace(root, &path, contents.as_bytes())?;
            }
            tx.commit()?;
            clear_journal(root)
        })();
        if let Err(error) = result {
            drop(db);
            recover(root)
                .with_context(|| format!("could not roll back vault changes after: {error}"))?;
            return Err(error);
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Journal {
    previous: BTreeMap<PathBuf, Option<String>>,
    created_dirs: BTreeSet<PathBuf>,
}

impl Journal {
    fn capture<'a>(root: &Path, paths: impl Iterator<Item = &'a PathBuf>) -> Result<Self> {
        let mut journal = Journal {
            previous: BTreeMap::new(),
            created_dirs: BTreeSet::new(),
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
        let mut parents = BTreeSet::new();
        for file in self.previous.keys() {
            let parts: Vec<_> = file
                .iter()
                .map(|part| part.to_str().unwrap_or(""))
                .collect();
            let valid = match parts.as_slice() {
                [".kora", "settings.json"] => true,
                ["topics", id, "topic.yaml"] => storage::topic_file(id)? == *file,
                ["topics", id, "notes", name] => name
                    .strip_suffix(".md")
                    .is_some_and(|n| storage::note_file(id, n).is_ok_and(|p| p == *file)),
                _ => false,
            };
            ensure!(valid, "invalid path in vault journal");
            parents.extend(file.ancestors().skip(1).filter(|p| p.starts_with("topics")));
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

fn clear_journal(root: &Path) -> Result<()> {
    fs::remove_file(root.join(JOURNAL))?;
    sync_dir(&root.join(".kora"))
}

fn recover(root: &Path) -> Result<()> {
    let path = storage::path(root, Path::new(JOURNAL))?;
    if !path.try_exists()? {
        return Ok(());
    }
    let undo: Journal = serde_json::from_slice(&fs::read(path)?)?;
    undo.validate()?;
    for (file, previous) in &undo.previous {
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
