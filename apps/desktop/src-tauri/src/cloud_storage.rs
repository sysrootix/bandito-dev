//! Import the wire snapshot under the same file lock as CLI, MCP and Git.
//! The undo document uses kora-core's on-disk journal so even another client
//! can roll back an interrupted import before opening the vault.
use anyhow::{bail, ensure, Context, Result};
use kora_core::{model::VaultSnapshot, Vault, VaultFileGuard};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

const SETTINGS: &str = ".kora/settings.json";
const JOURNAL: &str = ".kora/index.db-undo";
type Documents = BTreeMap<PathBuf, String>;

pub(super) fn safe_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            bail!("invalid path")
        };
        path.push(name);
        match fs::symlink_metadata(&path) {
            Ok(m) => ensure!(!m.is_symlink(), "symlink in vault path"),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}

pub(super) fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub(super) fn replace(root: &Path, relative: &Path, bytes: &[u8]) -> Result<()> {
    let dest = safe_path(root, relative)?;
    let state = safe_path(root, Path::new(".kora"))?;
    // tempfile creates with 0600 on Unix, including before the rename.
    let mut file = tempfile::Builder::new()
        .prefix("index.db-cloud-")
        .tempfile_in(state)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(&dest)?;
    sync_dir(dest.parent().context("missing parent")?)
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', ':', '\0']),
        "invalid ID"
    );
    Ok(())
}

// The canonical serializers in kora-core are private to that crate. Verify
// every rendered document using its public reader before touching live files.
fn render(snapshot: &VaultSnapshot) -> Result<Documents> {
    #[derive(Serialize)]
    struct Frontmatter<'a> {
        id: &'a str,
        title: &'a str,
        created_at: &'a str,
        updated_at: &'a str,
        source: &'a str,
    }
    let mut docs = Documents::from([(
        SETTINGS.into(),
        serde_json::to_string_pretty(&snapshot.settings)? + "\n",
    )]);
    for topic in &snapshot.topics {
        check_id(&topic.id)?;
        let dir = Path::new("topics").join(&topic.id);
        let mut metadata = serde_yaml::to_value(topic)?;
        metadata
            .as_mapping_mut()
            .context("topic metadata")?
            .remove("notes");
        ensure!(
            docs.insert(dir.join("topic.yaml"), serde_yaml::to_string(&metadata)?)
                .is_none(),
            "duplicate topic"
        );
        for n in &topic.notes {
            check_id(&n.id)?;
            ensure!(n.topic_id == topic.id, "incorrect topic");
            let meta = Frontmatter {
                id: &n.id,
                title: &n.title,
                created_at: &n.created_at,
                updated_at: &n.updated_at,
                source: &n.source,
            };
            let data = format!("---\n{}---\n{}", serde_yaml::to_string(&meta)?, n.body);
            ensure!(
                docs.insert(dir.join("notes").join(format!("{}.md", n.id)), data)
                    .is_none(),
                "duplicate note"
            );
        }
    }
    Ok(docs)
}

fn read_docs(root: &Path) -> Result<Documents> {
    let mut docs = Documents::new();
    let mut read = |rel: &Path| -> Result<()> {
        docs.insert(rel.to_owned(), fs::read_to_string(safe_path(root, rel)?)?);
        Ok(())
    };
    read(Path::new(SETTINGS))?;
    for entry in fs::read_dir(safe_path(root, Path::new("topics"))?)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(!kind.is_symlink(), "symlink in topics");
        if !kind.is_dir() {
            continue;
        }
        let dir = Path::new("topics").join(entry.file_name());
        read(&dir.join("topic.yaml"))?;
        let notes = dir.join("notes");
        let path = safe_path(root, &notes)?;
        if path.try_exists()? {
            for entry in fs::read_dir(path)? {
                let name = entry?.file_name();
                let rel = notes.join(name);
                if rel.extension().is_some_and(|e| e == "md") {
                    read(&rel)?;
                }
            }
        }
    }
    Ok(docs)
}

fn read_staged(docs: &Documents) -> Result<VaultSnapshot> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("bandito-import-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let tmp = builder.tempdir()?;
    fs::create_dir(tmp.path().join("topics"))?;
    for (rel, content) in docs {
        let path = safe_path(tmp.path(), rel)?;
        fs::create_dir_all(path.parent().context("missing parent")?)?;
        File::create_new(path)?.write_all(content.as_bytes())?;
    }
    Vault::open(tmp.path())?.snapshot()
}

pub(super) fn portable(mut value: VaultSnapshot) -> VaultSnapshot {
    value.vault_path.clear();
    // Local authentication policy may only be changed via the Settings command.
    value.settings.touch_id_secrets = true;
    value.topics.sort_by(|a, b| a.id.cmp(&b.id));
    for topic in &mut value.topics {
        topic.notes.sort_by(|a, b| a.id.cmp(&b.id));
    }
    value
}

pub(super) fn pristine(snapshot: &VaultSnapshot) -> Result<bool> {
    fn ignore_seed_times(mut snapshot: VaultSnapshot) -> VaultSnapshot {
        for topic in &mut snapshot.topics {
            topic.updated_at.clear();
            for note in &mut topic.notes {
                note.created_at.clear();
                note.updated_at.clear();
            }
        }
        portable(snapshot)
    }
    let temp = tempfile::tempdir()?;
    let seed = Vault::open(temp.path())?.snapshot()?;
    Ok(ignore_seed_times(seed) == ignore_seed_times(snapshot.clone()))
}

pub(super) fn apply(root: &Path, expected: &VaultSnapshot, incoming: VaultSnapshot) -> Result<()> {
    let guard = VaultFileGuard::acquire(root)?;
    let current = read_docs(root)?;
    let live = read_staged(&current)?;
    let canonical = render(&live)?;
    ensure!(
        live.settings.touch_id_secrets == expected.settings.touch_id_secrets
            && portable(live) == portable(expected.clone()),
        "concurrent edit"
    );
    let mut target = portable(incoming);
    target.settings.touch_id_secrets = expected.settings.touch_id_secrets;
    let next = render(&target)?;
    ensure!(
        portable(read_staged(&next)?) == portable(target),
        "snapshot does not round-trip"
    );

    // kora-core's journal can restore notes but cannot recreate a deleted
    // topic directory. Refuse this shape before modifying either copy.
    ensure!(
        current
            .keys()
            .filter(|p| p.ends_with("topic.yaml"))
            .all(|p| next.contains_key(p)),
        "topic removed remotely"
    );

    #[derive(Serialize)]
    struct Journal {
        previous: BTreeMap<PathBuf, Option<String>>,
        created_dirs: BTreeSet<PathBuf>,
    }
    let paths: BTreeSet<_> = current.keys().chain(next.keys()).collect();
    let mut journal = Journal {
        previous: BTreeMap::new(),
        created_dirs: BTreeSet::new(),
    };
    for path in paths {
        // Preserve the actual bytes of untouched files, including handwritten
        // frontmatter, comments and attributes outside VaultSnapshot.
        if canonical.get(path) == next.get(path) {
            continue;
        }
        ensure!(
            current.get(path) == canonical.get(path),
            "the local document contains formatting or metadata outside the snapshot"
        );
        let dest = safe_path(root, path)?;
        // Reject a collision on a case-insensitive filesystem with an existing
        // document that wasn't found by the exact relative name.
        ensure!(
            current.contains_key(path) || !dest.try_exists()?,
            "ambiguous local path"
        );
        journal
            .previous
            .insert(path.clone(), current.get(path).cloned());
        for parent in path.ancestors().skip(1) {
            if root.join(parent).try_exists()? {
                break;
            }
            journal.created_dirs.insert(parent.into());
        }
    }
    if journal.previous.is_empty() {
        return Ok(());
    }
    replace(root, Path::new(JOURNAL), &serde_json::to_vec(&journal)?)?;
    let result = (|| -> Result<()> {
        for dir in &journal.created_dirs {
            let path = safe_path(root, dir)?;
            fs::create_dir(&path)?;
            sync_dir(path.parent().context("missing parent")?)?;
        }
        for path in journal.previous.keys() {
            if let Some(contents) = next.get(path) {
                replace(root, path, contents.as_bytes())?;
            } else {
                let path = safe_path(root, path)?;
                fs::remove_file(&path)?;
                sync_dir(path.parent().context("missing parent")?)?;
            }
        }
        guard.rebuild_index()?;
        fs::remove_file(root.join(JOURNAL))?;
        sync_dir(&root.join(".kora"))
    })();
    drop(guard);
    if result.is_err() {
        // The same recovery also runs automatically after a process crash.
        VaultFileGuard::acquire(root).context("failed to roll back cloud import")?;
    }
    result
}
