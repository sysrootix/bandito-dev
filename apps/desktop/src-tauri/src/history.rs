use super::{github_repo, with_services, Note, NoteEdit, Result, Shared, State, Vault};
use anyhow::{ensure, Context};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(serde::Serialize)]
pub(super) struct Revision {
    revision_id: String,
    note: Note,
}

fn directory(vault: &Vault, id: &str) -> anyhow::Result<PathBuf> {
    ensure!(
        !id.is_empty()
            && !id.starts_with('.')
            && !id.ends_with([' ', '.'])
            && !id.contains(['/', '\\', ':', '\0']),
        "Invalid note ID"
    );
    let mut path = vault.root().to_owned();
    for (level, component) in [".bandito", "history", id].into_iter().enumerate() {
        path.push(component);
        if !path.try_exists()? {
            fs::create_dir(&path)?;
        }
        ensure!(
            path.symlink_metadata()?.is_dir(),
            "Unsafe history directory"
        );
        if level == 1 {
            let ignore = path.join(".gitignore");
            if !ignore.try_exists()? {
                fs::File::create_new(&ignore)?.write_all(b"*\n")?;
            }
            ensure!(
                ignore.symlink_metadata()?.is_file() && fs::read_to_string(ignore)?.trim() == "*",
                "History must stay local"
            );
        }
    }
    Ok(path)
}

fn ids(path: &Path) -> anyhow::Result<Vec<u64>> {
    let mut list = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            if let Some(id) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_suffix(".json"))
                .and_then(|s| s.parse::<u64>().ok())
            {
                list.push(id);
            }
        }
    }
    list.sort_unstable_by(|a, b| b.cmp(a));
    Ok(list)
}

pub(super) fn record(vault: &Vault, topic: &str, id: &str, next: &str) -> anyhow::Result<()> {
    let note = vault
        .get_topic(topic)?
        .and_then(|t| t.notes.into_iter().find(|n| n.id == id))
        .context("Note not found")?;
    if note.body == next {
        return Ok(());
    }
    let dir = directory(vault, id)?;
    let list = ids(&dir)?;
    let stamp = (chrono::Utc::now().timestamp_millis() as u64)
        .max(list.first().copied().unwrap_or_default().saturating_add(1));
    let tmp = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer(tmp.as_file(), &note)?;
    tmp.persist_noclobber(dir.join(format!("{stamp}.json")))?;
    for old in list.iter().skip(19) {
        fs::remove_file(dir.join(format!("{old}.json")))?;
    }
    Ok(())
}

fn read(dir: &Path, id: &str, stamp: u64) -> anyhow::Result<Note> {
    let file = dir.join(format!("{stamp}.json"));
    ensure!(file.symlink_metadata()?.is_file(), "Invalid revision");
    let note: Note = serde_json::from_reader(fs::File::open(file)?)?;
    ensure!(note.id == id, "Wrong note");
    Ok(note)
}

#[tauri::command]
pub(super) async fn get_note_history(
    state: State<'_, Shared>,
    note_id: String,
) -> Result<Vec<Revision>> {
    with_services(state, move |s| {
        let dir = directory(&s.vault, &note_id).map_err(|e| e.to_string())?;
        ids(&dir)
            .map_err(|e| e.to_string())?
            .into_iter()
            .take(20)
            .map(|stamp| {
                Ok(Revision {
                    revision_id: stamp.to_string(),
                    note: read(&dir, &note_id, stamp).map_err(|e| e.to_string())?,
                })
            })
            .collect()
    })
    .await
}

fn restore(vault: &Vault, topic: &str, id: &str, revision: &str) -> Result<(Note, Option<String>)> {
    let dir = directory(vault, id).map_err(|e| e.to_string())?;
    let note = read(&dir, id, revision.parse().map_err(|_| "Invalid revision")?)
        .map_err(|e| e.to_string())?;
    if note.topic_id != topic {
        return Err("Wrong topic".into());
    }
    record(vault, topic, id, &note.body).map_err(|e| e.to_string())?;
    github_repo::save_note_deferred(
        vault,
        topic,
        NoteEdit::Update {
            id,
            body: &note.body,
        },
    )
}

#[tauri::command]
pub(super) async fn restore_note_version(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    topic_id: String,
    note_id: String,
    revision_id: String,
) -> Result<Note> {
    github_repo::edit_note(app, state, move |vault| {
        restore(vault, &topic_id, &note_id, &revision_id)
    })
    .await
}

#[test]
fn retained_versions_restore_and_undo() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let vault = Vault::open(tmp.path())?;
    vault.create_topic("historytest", "group", "Test")?;
    let note = vault.create_note("historytest", "Title", "0", "test")?;
    for n in 1..=22 {
        record(&vault, &note.topic_id, &note.id, &n.to_string())?;
        vault.update_note(&note.topic_id, &note.id, &n.to_string())?;
    }
    let dir = directory(&vault, &note.id)?;
    let versions = ids(&dir)?;
    assert_eq!(versions.len(), 20);
    assert_eq!(
        restore(&vault, &note.topic_id, &note.id, &versions[19].to_string())
            .unwrap()
            .0
            .body,
        "2"
    );
    assert_eq!(read(&dir, &note.id, ids(&dir)?[0])?.body, "22");
    assert!(directory(&vault, "../").is_err());
    assert!(restore(&vault, "other", &note.id, &versions[0].to_string()).is_err());
    assert!(restore(&vault, &note.topic_id, &note.id, "../0").is_err());
    assert_eq!(
        fs::read_to_string(dir.parent().unwrap().join(".gitignore"))?.trim(),
        "*"
    );
    Ok(())
}
