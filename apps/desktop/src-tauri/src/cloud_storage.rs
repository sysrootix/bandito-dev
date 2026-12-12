//! Import the wire snapshot under the same file lock as CLI, MCP and Git.
//! The undo document uses bandito-core's on-disk journal so even another client
//! can roll back an interrupted import before opening the vault.
use anyhow::{bail, ensure, Context, Result};
use bandito_core::{model::VaultSnapshot, Vault, VaultFileGuard};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

const SETTINGS: &str = ".bandito/settings.json";
const SECRETS_MASTER_KEY: &str = ".bandito/secrets/master.key";
const SECRETS_DB: &str = ".bandito/secrets/secrets.enc.json";
const CREDENTIALS_DB: &str = ".bandito/secrets/credentials.enc.json";
const LINKED_MAPS_DIR: &str = ".bandito/linked-maps";
const LINKED_MAPS_PREFIX: &str = ".bandito/linked-maps/";
const LINKED_GENERATION: &str = ".bandito/index.db-linked-generation";
const MAX_LINKED_MAP_BYTES: usize = 5 * 1024 * 1024;

pub(super) const SYNCED_WORKSPACE_FILES: &[&str] = &[
    ".bandito/google-accounts.json",
    ".bandito/calendars.json",
    ".bandito/linked-repos.json",
    SECRETS_MASTER_KEY,
    SECRETS_DB,
    CREDENTIALS_DB,
];

pub(super) fn is_linked_map_path(rel: &str) -> bool {
    let Some(name) = rel.strip_prefix(LINKED_MAPS_PREFIX) else {
        return false;
    };
    if name.contains(['/', '\\', '\0']) {
        return false;
    }
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    !stem.is_empty()
        && !stem.starts_with('.')
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

type Documents = BTreeMap<PathBuf, String>;

pub(crate) fn safe_path(root: &Path, relative: &Path) -> Result<PathBuf> {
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

pub(crate) fn replace(root: &Path, relative: &Path, bytes: &[u8]) -> Result<()> {
    let dest = safe_path(root, relative)?;
    let state = safe_path(root, Path::new(".bandito"))?;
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

// The canonical serializers in bandito-core are private to that crate. Verify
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
    use sha2::{Digest, Sha256};
    // Exact normalized built-in snapshot from c0f7398. An edited example,
    // a changed AI scope, or a user-created topic must block the first pull.
    const LEGACY_SEED_SHA256: &str =
        "76349c6b9c1993544f71c386515da49552d4ad5a2fcbff797335095b2c0a4af6";
    let snapshot = ignore_seed_times(snapshot.clone());
    let temp = tempfile::tempdir()?;
    let seed = Vault::open(temp.path())?.snapshot()?;
    let mut seed = ignore_seed_times(seed);
    if seed == snapshot {
        return Ok(true);
    }
    // Before dynamic public access, each remote assistant started with only today.
    for ai in &mut seed.settings.ai_connections {
        if ai.allow_all_public {
            ai.allow_all_public = false;
            ai.allowed_topics = vec!["today".into()];
        }
    }
    if seed == snapshot {
        return Ok(true);
    }
    let digest = Sha256::digest(serde_json::to_vec(&snapshot)?);
    Ok(format!("{digest:x}") == LEGACY_SEED_SHA256)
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

    let mut deleted_topics = BTreeSet::new();
    for topic in &expected.topics {
        let metadata = Path::new("topics").join(&topic.id).join("topic.yaml");
        if !next.contains_key(&metadata) {
            deleted_topics.insert(topic.id.clone());
        }
    }
    let paths: BTreeSet<_> = current.keys().chain(next.keys()).collect();
    let mut changes = BTreeMap::new();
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
        // The core journal moves a removed topic as one directory, including its notes.
        let removed_with_topic = path
            .strip_prefix("topics")
            .ok()
            .and_then(|relative| relative.iter().next())
            .and_then(|name| name.to_str())
            .is_some_and(|id| deleted_topics.contains(id));
        if !removed_with_topic {
            changes.insert(path.clone(), next.get(path).cloned());
        }
    }
    guard.apply_documents(changes, deleted_topics)
}

pub(crate) fn read_workspace_files(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut raw = BTreeMap::new();
    for &rel in SYNCED_WORKSPACE_FILES {
        let path = safe_path(root, Path::new(rel))?;
        match fs::read(&path) {
            Ok(bytes) => {
                raw.insert(rel.to_owned(), bytes);
            }
            Err(err) if err.kind() == ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
        }
    }
    // Also include small JSON map files under .bandito/linked-maps/*.json so
    // GitHub-linked folder mappings sync alongside .bandito/linked-repos.json.
    let linked_maps_dir = safe_path(root, Path::new(LINKED_MAPS_DIR))?;
    if linked_maps_dir.try_exists()? {
        for entry in fs::read_dir(&linked_maps_dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() || !kind.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let rel = format!("{LINKED_MAPS_PREFIX}{name}");
            if !is_linked_map_path(&rel) {
                continue;
            }
            let bytes = fs::read(entry.path())?;
            if bytes.len() <= MAX_LINKED_MAP_BYTES {
                raw.insert(rel, bytes);
            }
        }
    }
    // Opening an empty Passwords tab creates a random master.key before any secrets
    // or credentials exist. Omit a lone master.key so a fresh device stays pristine.
    if !raw.contains_key(SECRETS_DB) && !raw.contains_key(CREDENTIALS_DB) {
        raw.remove(SECRETS_MASTER_KEY);
    }
    Ok(raw
        .into_iter()
        .map(|(rel, bytes)| (rel, STANDARD.encode(bytes)))
        .collect())
}

pub(super) fn validate_workspace_files(
    files: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut decoded = BTreeMap::new();
    for (rel, encoded) in files {
        let is_map = is_linked_map_path(rel);
        ensure!(
            SYNCED_WORKSPACE_FILES.contains(&rel.as_str()) || is_map,
            "unexpected workspace file: {rel}"
        );
        let bytes = STANDARD
            .decode(encoded.as_bytes())
            .with_context(|| format!("invalid base64 for {rel}"))?;
        if rel == SECRETS_MASTER_KEY {
            ensure!(bytes.len() == 32, "invalid master.key size");
        }
        if is_map {
            ensure!(
                bytes.len() <= MAX_LINKED_MAP_BYTES,
                "linked map file too large: {rel}"
            );
        }
        decoded.insert(rel.clone(), bytes);
    }
    Ok(decoded)
}

pub(super) fn apply_workspace_files(
    root: &Path,
    files: &BTreeMap<String, String>,
) -> Result<()> {
    let decoded = validate_workspace_files(files)?;
    bandito_core::prepare_metadata(root)?;
    let _guard = VaultFileGuard::acquire(root)?;

    let needs_secrets_dir = decoded
        .keys()
        .any(|rel| rel.starts_with(".bandito/secrets/"));
    if needs_secrets_dir {
        let secrets_dir = safe_path(root, Path::new(".bandito/secrets"))?;
        if !secrets_dir.try_exists()? {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&secrets_dir)?;
            sync_dir(&safe_path(root, Path::new(".bandito"))?)?;
        }
    }

    let needs_linked_maps_dir = decoded.keys().any(|rel| is_linked_map_path(rel));
    let linked_maps_dir = safe_path(root, Path::new(LINKED_MAPS_DIR))?;
    if needs_linked_maps_dir && !linked_maps_dir.try_exists()? {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&linked_maps_dir)?;
        sync_dir(&safe_path(root, Path::new(".bandito"))?)?;
    }

    for &rel in SYNCED_WORKSPACE_FILES {
        if let Some(bytes) = decoded.get(rel) {
            replace(root, Path::new(rel), bytes)?;
        } else {
            let path = safe_path(root, Path::new(rel))?;
            match fs::remove_file(&path) {
                Ok(()) => {
                    if let Some(parent) = path.parent() {
                        let _ = sync_dir(parent);
                    }
                }
                Err(err) if err.kind() == ErrorKind::NotFound => (),
                Err(err) => return Err(err.into()),
            }
        }
    }

    // Write incoming linked map files and remove stale synced maps not in the payload.
    for (rel, bytes) in &decoded {
        if is_linked_map_path(rel) {
            replace(root, Path::new(rel), bytes)?;
        }
    }
    if linked_maps_dir.try_exists()? {
        for entry in fs::read_dir(&linked_maps_dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() || !kind.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let rel = format!("{LINKED_MAPS_PREFIX}{name}");
            if is_linked_map_path(&rel) && !decoded.contains_key(&rel) {
                match fs::remove_file(entry.path()) {
                    Ok(()) => {
                        let _ = sync_dir(&linked_maps_dir);
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => (),
                    Err(err) => return Err(err.into()),
                }
            }
        }
    }

    // Invalidate the linked-repo folder index generation so in-memory caches reload
    // the updated linked-repos.json and linked-maps/*.json immediately.
    let gen_path = safe_path(root, Path::new(LINKED_GENERATION))?;
    let _ = fs::remove_file(gen_path);
    Ok(())
}

pub(crate) fn apply_payload(
    root: &Path,
    expected: &VaultSnapshot,
    incoming: VaultSnapshot,
    workspace_files: BTreeMap<String, String>,
) -> Result<()> {
    // Validate workspace files before mutating any vault documents.
    validate_workspace_files(&workspace_files)?;
    apply(root, expected, incoming)?;
    apply_workspace_files(root, &workspace_files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_pull_accepts_original_vaults_and_protects_edits_to_legacy_examples() -> Result<()> {
        use bandito_core::model::Note;
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path())?;
        let fresh = vault.snapshot()?;
        assert!(pristine(&fresh)?);
        let mut legacy = fresh.clone();
        for ai in &mut legacy.settings.ai_connections {
            ai.allow_all_public = false;
            ai.allowed_topics = ["today", "calls", "tokyo", "product"]
                .map(String::from)
                .into();
            if ai.id == "local" {
                ai.allowed_topics.push("home".into());
            }
        }
        legacy.topics.clear();
        for (id, group, title, icon, color, subtitle, note_title, body) in [
        (
            "today", "Главное", "Вся моя память", "✦", "#453425",
            "Мысли и быстрые заметки", "С чего начать",
            "Сохраните сюда мысль, к которой хотите вернуться. Чтобы отыскать её позже, введите в поиск несколько слов из заметки.",
        ),
        (
            "calls", "Главное", "Созвоны (Granola)", "🎙", "#383445",
            "Решения и договорённости", "Итоги созвона о первой версии",
            "На встрече договорились показать команде короткую демонстрацию продукта. После созвона соберём вопросы в одной заметке.",
        ),
        (
            "tokyo", "Мои темы", "Поездка в Токио", "✈️", "#253a43",
            "Маршрут и места", "Первый день в Токио",
            "Утром прогуляться по парку Уэно, днём зайти в музей, а вечером встретиться у станции Сибуя. Сохранить маршрут на телефон.",
        ),
        (
            "product", "Мои темы", "Мой продукт", "🚀", "#2d3b32",
            "Идеи и обратная связь", "Что спросить после демонстрации",
            "Попросить участников найти заметку по памяти. Записать, какие слова они вводят в поиск и как понимают, что нашли нужное.",
        ),
        (
            "home", "Мои темы", "Дом и личное", "🏠", "#423135",
            "Планы для дома", "Растения на балконе",
            "На выходных пересадить базилик и мяту. Понадобятся два горшка, свежая земля и место у окна.",
        ),
    ] {
            let mut topic = fresh.topics[0].clone();
            topic.id = id.into();
            topic.group = group.into();
            topic.title = title.into();
            topic.icon = icon.into();
            topic.icon_bg = color.into();
            topic.subtitle = subtitle.into();
            topic.summary = subtitle.into();
            topic.private_by_default = id == "home";
            topic.notes.push(Note {
                id: format!("{id}-welcome"),
                topic_id: id.into(),
                title: note_title.into(),
                body: body.into(),
                source: "Пример".into(),
                created_at: topic.updated_at.clone(),
                updated_at: topic.updated_at.clone(),
            });
            legacy.topics.push(topic);
        }
        apply(dir.path(), &fresh, legacy.clone())?;
        let reopened = Vault::open(dir.path())?.snapshot()?;
        assert_eq!(portable(reopened.clone()), portable(legacy.clone()));
        assert!(pristine(&reopened)?);
        let mut edited = reopened.clone();
        edited.topics[0].notes[0].body.push('!');
        assert!(!pristine(&edited)?);
        apply(dir.path(), &reopened, fresh.clone())?;
        assert_eq!(vault.snapshot()?, fresh);
        Ok(())
    }

    #[test]
    fn remote_topic_deletion_survives_reopen_and_protects_local_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path())?;
        vault.create_topic("tokyo", "Мои темы", "Поездка")?;
        vault.create_note("tokyo", "Токио", "билеты", "test")?;
        assert_eq!(vault.search("Токио", None)?.len(), 1);
        let local = vault.snapshot()?;
        let mut remote = local.clone();
        remote.topics.retain(|topic| topic.id != "tokyo");
        let tickets = dir.path().join("topics/tokyo/notes/tickets.pdf");
        fs::write(&tickets, b"personal attachment")?;
        assert!(apply(dir.path(), &local, remote.clone()).is_err());
        assert_eq!(vault.snapshot()?, local);
        assert_eq!(fs::read(&tickets)?, b"personal attachment");
        let retained = dir.path().join("topics/home/tickets.pdf");
        fs::rename(tickets, &retained)?;
        apply(dir.path(), &local, remote.clone())?;
        assert_eq!(
            portable(Vault::open(dir.path())?.snapshot()?),
            portable(remote)
        );
        assert!(!dir.path().join("topics/tokyo").exists());
        assert!(vault.search("Токио", None)?.is_empty());
        assert_eq!(fs::read(retained)?, b"personal attachment");
        Ok(())
    }
}
