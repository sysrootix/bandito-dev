//! Reconcile the disposable cache under the vault lock. Only changed Markdown
//! needs parsing. SQLite owns the association between file paths and FTS rows.
use crate::{index, model::Note, storage};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use std::{collections::HashMap, fs, path::Path};

#[derive(PartialEq)]
struct Stamp(i64, u32, u64, String);

fn stamp(meta: &fs::Metadata) -> Result<Stamp> {
    ensure!(meta.is_file(), "expected regular Markdown file");
    let modified: chrono::DateTime<chrono::Utc> = meta.modified()?.into();
    // Also catch same-size replacements that preserve mtime on Unix.
    #[cfg(unix)]
    let change = {
        use std::os::unix::fs::MetadataExt;
        format!("{}:{}:{}", meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(not(unix))]
    let change = format!("{:?}", meta.created().ok());
    Ok(Stamp(
        modified.timestamp(),
        modified.timestamp_subsec_nanos(),
        meta.len(),
        change,
    ))
}

pub(crate) fn forget(db: &Connection, path: &Path) -> Result<()> {
    db.prepare_cached("DELETE FROM fingerprints WHERE path=?1")?
        .execute([path.to_string_lossy()])?;
    Ok(())
}

pub(crate) fn store(db: &Connection, root: &Path, title: &str, note: &Note) -> Result<()> {
    let path = storage::note_file(&note.topic_id, &note.id)?;
    let fingerprint = stamp(&fs::symlink_metadata(root.join(&path))?)?;
    forget(db, &path)?;
    insert(db, &path, title, note, fingerprint)
}

fn insert(db: &Connection, path: &Path, title: &str, note: &Note, stamp: Stamp) -> Result<()> {
    index::insert(db, title, note)?;
    db.prepare_cached(
        "INSERT INTO fingerprints(path,topic_id,fts_id,mtime_secs,nanos,size_bytes,change_stamp)
        VALUES (?1,?2,?3,?4,?5,?6,?7)",
    )?
    .execute(params![
        path.to_string_lossy(),
        note.topic_id,
        db.last_insert_rowid(),
        stamp.0,
        stamp.1,
        stamp.2,
        stamp.3
    ])?;
    Ok(())
}

pub(crate) fn refresh(db: &Connection, root: &Path) -> Result<()> {
    let mut cached = db
        .prepare("SELECT path,mtime_secs,nanos,size_bytes,change_stamp FROM fingerprints")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Stamp(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
            ))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let mut titles = db
        .prepare("SELECT id,title FROM topics")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let topics = storage::list_metadata(root)?;
    storage::tree_order(&topics, |t| {
        (&t.id, t.parent_id.as_deref(), t.private_by_default)
    })?;
    for topic in topics {
        if titles
            .remove(&topic.id)
            .is_some_and(|old| old != topic.title)
        {
            db.execute(
                "UPDATE notes_fts SET topic_title=?1 WHERE topic_id=?2",
                [&topic.title, &topic.id],
            )?;
        }
        index::put_topic(db, &topic)?;
        let dir = storage::path(root, &Path::new("topics").join(&topic.id).join("notes"))?;
        let mut count = 0;
        if dir.try_exists()? {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let file = entry.path();
                if file.extension().is_none_or(|ext| ext != "md") {
                    continue;
                }
                let id = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("invalid note filename")?;
                let path = storage::note_file(&topic.id, id)?;
                let current = stamp(&entry.metadata()?)?;
                count += 1;
                if cached.remove(path.to_string_lossy().as_ref()).as_ref() == Some(&current) {
                    continue;
                }
                let note = storage::read_note(root, &topic.id, id)?;
                forget(db, &path)?;
                insert(db, &path, &topic.title, &note, current)?;
            }
        }
        db.execute(
            "UPDATE topics SET note_count=?1 WHERE id=?2 AND note_count<>?1",
            params![count, topic.id],
        )?;
    }
    for path in cached.keys() {
        forget(db, Path::new(path))?;
    }
    for id in titles.keys() {
        db.execute("DELETE FROM topics WHERE id=?1", [id])?;
    }
    Ok(())
}
