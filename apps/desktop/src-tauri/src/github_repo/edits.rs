use super::*;
use std::{
    collections::{BTreeMap, HashSet},
    io::Write,
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
enum Change {
    Add,
    Update,
    Remove,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub(super) enum QueuedEdit {
    // Preserve the original note edit wire format.
    Note(Box<NoteChange>),
    RemoveFolder {
        remove_files: BTreeMap<String, String>,
    },
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct NoteChange {
    change: Change,
    note: Note,
    prepared: Option<Prepared>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Prepared {
    path: String,
    before: Option<String>,
    content: Option<String>,
}

#[derive(Default)]
struct TopicIndex {
    generation: String,
    folders: HashMap<String, (String, String)>,
}

static INDEX: LazyLock<Mutex<HashMap<PathBuf, TopicIndex>>> = LazyLock::new(Mutex::default);
const GENERATION: &str = ".bandito/index.db-linked-generation";
pub(super) fn invalidate(vault: &Vault) -> Result<()> {
    store_json(vault, Path::new(GENERATION), &Utc::now().to_rfc3339())
}

fn folder(vault: &Vault, topic: &str) -> Result<Option<(String, String)>> {
    let generation = load_json::<String>(vault, Path::new(GENERATION))?;
    let Some(generation) = generation else {
        if list(vault)?.is_empty() {
            return Ok(None);
        }
        invalidate(vault)?;
        return folder(vault, topic);
    };
    let mut cache = INDEX.lock().map_err(|_| META_ERROR)?;
    let index = cache.entry(vault.root().into()).or_default();
    if index.generation != generation {
        let mut folders = HashMap::new();
        for repo in list(vault)? {
            let Some(map) = load_map_optional(vault, &repo.id)? else {
                continue;
            };
            for (rel, id) in map.folder_map {
                if !import::allowed_dir(Path::new(&rel))
                    || folders.insert(id, (repo.id.clone(), rel)).is_some()
                {
                    return Err(META_ERROR.into());
                }
            }
        }
        *index = TopicIndex {
            generation,
            folders,
        };
    }
    Ok(index.folders.get(topic).cloned())
}

pub(crate) fn create_folder(
    vault: &Vault,
    title: &str,
    group: &str,
    icon: &str,
    private: bool,
    parent: Option<&str>,
) -> Result<bandito_core::model::Topic> {
    let _local = acquire_lock(vault, EDIT_LOCK)?;
    let location = parent
        .map(|topic| folder(vault, topic))
        .transpose()?
        .flatten();
    let Some((id, parent_dir)) = location else {
        return vault
            .create_topic_nested(title, group, icon, private, parent)
            .map_err(|_| "Не удалось создать тему".into());
    };
    let name = title.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        return Err("Укажите название одной папки.".into());
    }
    let rel = if parent_dir.is_empty() {
        name.to_string()
    } else {
        format!("{parent_dir}/{name}")
    };
    let mut map = load_map(vault, &id)?;
    if !import::allowed_dir(Path::new(&rel))
        || map.folder_map.keys().any(|p| p.eq_ignore_ascii_case(&rel))
    {
        return Err("Это имя папки занято или недоступно для синхронизации.".into());
    }
    let mut repo = lookup(vault, &id)?;
    let dir = checkout_path(vault, &repo.slug)?;
    let has_checkout = dir.join(".git").is_dir();
    if has_checkout {
        check_directory(&dir, Path::new(&rel))?;
    }
    let display = if parent_dir.is_empty() {
        bandito_core::brain_section_title(name).unwrap_or(name)
    } else {
        name
    };
    invalidate(vault)?;
    let topic = vault
        .create_topic_nested_with_map(
            display,
            "GitHub",
            icon,
            private || bandito_core::private_folder_name(name),
            parent,
            |topic| {
                map.folder_map.insert(rel.clone(), topic.into());
                map.removed_folders.remove(&rel);
                map.draft_folders.insert(rel);
                Ok(Some((id.clone(), serde_json::to_string(&map)?)))
            },
        )
        .map_err(|_| "Не удалось создать связанную папку.".to_string())?;
    repo.topic_count = map.folder_map.len();
    if !has_checkout {
        repo.status = "pending".into();
        repo.last_error = None;
    }
    update_registry(vault, &repo)?;
    Ok(topic)
}

pub(super) fn remove_folder(vault: &Vault, topic: &str) -> Result<Option<String>> {
    let _local = acquire_lock(vault, EDIT_LOCK)?;
    let repos = list(vault)?;
    if repos.iter().any(|repo| repo.root_topic_id == topic) {
        return Err(
            "Чтобы удалить связанную папку, сначала отключите репозиторий в «Связях».".into(),
        );
    }
    let Some((id, rel)) = folder(vault, topic)? else {
        vault
            .delete_topic(topic)
            .map_err(|_| "Не удалось удалить тему")?;
        return Ok(None);
    };
    let mut map = load_map(vault, &id)?;
    let mut repo = lookup(vault, &id)?;
    if rel.is_empty() || map.folder_map.get(&rel).is_none_or(|t| t != topic) {
        return Err(META_ERROR.into());
    }
    let inside = |path: &str| Path::new(path).starts_with(&rel);
    let mut remove_files = BTreeMap::new();
    for (path, file) in &map.file_map {
        if inside(path) {
            let parent = Path::new(path)
                .parent()
                .and_then(Path::to_str)
                .ok_or(META_ERROR)?;
            if !import::allowed_file(Path::new(path))
                || map.folder_map.get(parent) != Some(&file.topic_id)
            {
                return Err(META_ERROR.into());
            }
            remove_files.insert(path.clone(), file.content_sha256.clone());
        }
    }
    invalidate(vault)?;
    vault
        .edit_linked_repo(&id, |edit| {
            let removed = edit.remove_subtree(topic)?;
            anyhow::ensure!(
                !repos
                    .iter()
                    .any(|repo| removed.contains(&repo.root_topic_id))
                    && map
                        .folder_map
                        .iter()
                        .all(|(path, id)| inside(path) == removed.contains(id)),
                META_ERROR
            );
            // Unsent changes disappear with the subtree. A prepared operation
            // may already be staged or committed; finish it before deleting.
            map.outbox.retain(|item| {
                let QueuedEdit::Note(change) = item else {
                    return true;
                };
                if !removed.contains(&change.note.topic_id) {
                    return true;
                }
                let Some(prepared) = &change.prepared else {
                    return false;
                };
                if let Some(content) = &prepared.content {
                    remove_files.insert(prepared.path.clone(), digest(content.as_bytes()));
                } else {
                    remove_files.remove(&prepared.path);
                }
                true
            });
            if !remove_files.is_empty() {
                map.outbox.push(QueuedEdit::RemoveFolder { remove_files });
            }
            map.removed_folders.extend(
                map.folder_map
                    .keys()
                    .filter(|path| inside(path) && !map.draft_folders.contains(*path))
                    .cloned(),
            );
            map.folder_map.retain(|path, _| !inside(path));
            map.draft_folders.retain(|path| !inside(path));
            map.file_map.retain(|path, _| !inside(path));
            Ok(serde_json::to_string(&map)?)
        })
        .map_err(|_| "Не удалось удалить папку и сохранить изменения для GitHub.")?;
    repo.topic_count = map.folder_map.len();
    repo.note_count = map.file_map.len();
    repo.status = "pending".into();
    repo.last_error = None;
    update_registry(vault, &repo)?;
    Ok(Some(id))
}

fn enqueue(map: &mut RepoMap, change: Change, note: &Note) {
    let prior = map.outbox.iter().rposition(|item| {
        matches!(item, QueuedEdit::Note(e) if e.note.id == note.id && e.note.topic_id == note.topic_id)
    });
    if let Some(i) = prior {
        if let QueuedEdit::Note(previous) = &mut map.outbox[i] {
            if previous.prepared.is_none() {
                if matches!((previous.change, change), (Change::Add, Change::Remove)) {
                    map.outbox.remove(i);
                    return;
                }
                if !matches!(previous.change, Change::Add) {
                    previous.change = change;
                }
                previous.note = note.clone();
                return;
            }
        }
    }
    if matches!(change, Change::Remove)
        && prior.is_none()
        && !map
            .file_map
            .values()
            .any(|f| f.note_id == note.id && f.topic_id == note.topic_id)
    {
        // A CLI/plugin-created local note has no repository file to remove.
        return;
    }
    map.outbox.push(QueuedEdit::Note(Box::new(NoteChange {
        change,
        note: note.clone(),
        prepared: None,
    })));
}

#[cfg(test)]
pub(crate) fn save_note(
    vault: &Vault,
    topic_id: &str,
    edit: bandito_core::NoteEdit<'_>,
) -> Result<(Note, Option<String>)> {
    save_note_mode(vault, topic_id, edit, true)
}

pub(crate) fn save_note_deferred(
    vault: &Vault,
    topic_id: &str,
    edit: bandito_core::NoteEdit<'_>,
) -> Result<(Note, Option<String>)> {
    save_note_mode(vault, topic_id, edit, false)
}

fn save_note_mode(
    vault: &Vault,
    topic_id: &str,
    edit: bandito_core::NoteEdit<'_>,
    flush_now: bool,
) -> Result<(Note, Option<String>)> {
    use bandito_core::NoteEdit;
    let _local = acquire_lock(vault, EDIT_LOCK)?;
    let change = match &edit {
        NoteEdit::Create { .. } => Change::Add,
        NoteEdit::Update { .. } => Change::Update,
        NoteEdit::Delete { .. } => Change::Remove,
    };
    let Some((id, _)) = folder(vault, topic_id)? else {
        let note = vault
            .edit_note_with_map(topic_id, edit, |_| Ok(None))
            .map_err(|_| "Не удалось сохранить изменение заметки.")?;
        return Ok((note, None));
    };
    let mut repo = lookup(vault, &id)?;
    let mut map = load_map(vault, &id)?;
    let note = vault
        .edit_note_with_map(topic_id, edit, |note| {
            enqueue(&mut map, change, note);
            Ok(Some((id.clone(), serde_json::to_string(&map)?)))
        })
        .map_err(|_| "Не удалось сохранить заметку и её изменение для GitHub.")?;
    // A pull/push or git flush on large repositories can take seconds.
    // Interactive UI saves use flush_now=false so the durable outbox intent
    // returns immediately (<20ms) and the background sync worker drains it.
    let result = if flush_now {
        let has_checkout =
            checkout_path(vault, &repo.slug).is_ok_and(|dir| dir.join(".git").is_dir());
        if !has_checkout {
            Ok(())
        } else {
            let checkout = lock_file(vault, CHECKOUT_LOCK)?;
            match checkout.try_lock() {
                Ok(()) => {
                    verify_checkout(vault, &repo).and_then(|dir| flush(vault, &dir, &id, &mut map))
                }
                Err(std::fs::TryLockError::WouldBlock) => Ok(()),
                Err(std::fs::TryLockError::Error(_)) => Err(META_ERROR.to_string()),
            }
        }
    } else {
        Ok(())
    };
    repo.note_count = map.file_map.len();
    repo.status = "pending".into();
    repo.last_error = result.err();
    update_registry(vault, &repo)?;
    Ok((note, Some(id)))
}

const CONFLICT:&str="Файл в локальной копии изменился. Правка Bandito сохранена. Проверьте обе версии перед синхронизацией.";
fn destination(dir: &Path, rel: &str) -> Result<PathBuf> {
    let p = Path::new(rel);
    if !import::allowed_file(p) {
        return Err(META_ERROR.into());
    }
    cloud::storage::safe_path(dir, p).map_err(|_| CONFLICT.into())
}
fn read_markdown(path: &Path) -> Result<Option<String>> {
    let meta = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(CONFLICT.into()),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(CONFLICT.into());
        }
    }
    if !meta.is_file() || meta.len() > 512 * 1024 {
        return Err(CONFLICT.into());
    }
    let text = fs::read_to_string(path).map_err(|_| CONFLICT)?;
    if text.contains('\0') {
        return Err(CONFLICT.into());
    }
    Ok(Some(text))
}

// Sparse checkout hides tracked non-Markdown blobs. A new directory must
// never displace one of those blobs in HEAD or in somebody else's index.
fn check_directory(dir: &Path, relative: &Path) -> Result<()> {
    if relative.as_os_str().is_empty() {
        return Ok(());
    }
    let ancestors: std::collections::HashSet<_> = relative
        .ancestors()
        .filter_map(Path::to_str)
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect();
    let collides = |paths: &str| {
        paths
            .split_terminator('\0')
            .any(|path| ancestors.contains(&path.to_lowercase()))
    };
    if collides(&git(dir, &["ls-files", "-z"])?)
        || (checkout::head(dir)?.is_some()
            && collides(&git(dir, &["ls-tree", "-r", "-z", "--name-only", "HEAD"])?))
    {
        return Err("В репозитории по пути папки находится файл. Выберите другое имя.".into());
    }
    Ok(())
}

fn new_path(dir: &Path, folder: &str, note: &Note, map: &RepoMap) -> Result<String> {
    let slug: String = note
        .title
        .to_lowercase()
        .chars()
        .take(60)
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let slug = slug
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let stem = if slug.is_empty() || !import::allowed_file(Path::new(&format!("{slug}.md"))) {
        "note"
    } else {
        &slug
    };
    for suffix in 1..=1001 {
        let name = if suffix == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem}-{suffix}.md")
        };
        let path = if folder.is_empty() {
            name
        } else {
            format!("{folder}/{name}")
        };
        let dest = destination(dir, &path)?;
        if !map.file_map.contains_key(&path)
            && !dest.try_exists().map_err(|_| CONFLICT)?
            && git(dir, &["ls-files", "--", &path])?.is_empty()
        {
            return Ok(path);
        }
    }
    Err("Не удалось подобрать свободное имя файла.".into())
}

fn prepare(dir: &Path, map: &RepoMap, edit: &NoteChange) -> Result<Prepared> {
    let note = &edit.note;
    let folder = map
        .folder_map
        .iter()
        .find(|(_, topic)| **topic == note.topic_id)
        .map(|(rel, _)| rel)
        .ok_or(META_ERROR)?;
    let entry = map
        .file_map
        .iter()
        .find(|(_, f)| f.topic_id == note.topic_id && f.note_id == note.id);
    let (path, before) = match (entry, edit.change) {
        (Some((rel, f)), _) => (rel.clone(), Some(f.content_sha256.clone())),
        (None, Change::Remove) => {
            return Err("Файл заметки отсутствует в карте репозитория.".into())
        }
        (None, _) => {
            if map.file_map.len() >= super::MAX_FILES {
                return Err("В репозитории уже подключено 25 000 заметок.".into());
            }
            (new_path(dir, folder, note, map)?, None)
        }
    };
    let parent = Path::new(&path).parent().ok_or(META_ERROR)?;
    if parent != Path::new(folder) {
        return Err(META_ERROR.into());
    }
    let dest = destination(dir, &path)?;
    let old = read_markdown(&dest)?;
    if !git(dir, &["status", "--porcelain=v1", "--ignored", "--", &path])?.is_empty()
        || old.as_ref().map(|s| digest(s.as_bytes())) != before
        || (before.is_some() && git(dir, &["ls-files", "--", &path])?.is_empty())
    {
        return Err(CONFLICT.into());
    }
    let content = if matches!(edit.change, Change::Remove) {
        None
    } else {
        let value = import::render_note(note, old.as_deref());
        if value
            .bytes()
            .any(|b| b < 32 && !matches!(b, b'\n' | b'\r' | b'\t'))
            || value.len() > 512 * 1024
        {
            return Err("Для отправки нужен текстовый Markdown до 512 КБ.".into());
        }
        Some(value)
    };
    Ok(Prepared {
        path,
        before,
        content,
    })
}

fn apply(dir: &Path, change: Change, p: &Prepared) -> Result<()> {
    let path = &p.path;
    let dest = destination(dir, path)?;
    if p.before.is_none() {
        check_directory(dir, Path::new(path).parent().ok_or(CONFLICT)?)?;
    }
    let current = read_markdown(&dest)?;
    let hash = current.as_ref().map(|s| digest(s.as_bytes()));
    let desired = p.content.as_deref();
    if current.as_deref() != desired && hash != p.before {
        return Err(CONFLICT.into());
    }

    // A resumed operation can own a staged version of this file. Refuse
    // any other staged contents, even if the worktree was subsequently reset.
    let staged = git(dir, &["diff", "--cached", "--name-only", "--", path])?;
    if !staged.is_empty() {
        let staged_oid = git(dir, &["ls-files", "--stage", "--", path])?;
        if let Some(wanted) = desired {
            if current.as_deref() != Some(wanted)
                || staged_oid
                    .split_whitespace()
                    .nth(1)
                    .is_none_or(|oid| git(dir, &["hash-object", "--", path]).as_deref() != Ok(oid))
            {
                return Err(CONFLICT.into());
            }
        } else if !staged_oid.is_empty() {
            return Err(CONFLICT.into());
        }
    }

    if let Some(content) = desired {
        if current.as_deref() != Some(content) {
            let parent = dest.parent().ok_or(CONFLICT)?;
            fs::create_dir_all(parent).map_err(|_| CONFLICT)?;
            let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|_| CONFLICT)?;
            if let Ok(meta) = dest.metadata() {
                tmp.as_file()
                    .set_permissions(meta.permissions())
                    .map_err(|_| CONFLICT)?;
            }
            tmp.write_all(content.as_bytes()).map_err(|_| CONFLICT)?;
            tmp.as_file().sync_all().map_err(|_| CONFLICT)?;
            if p.before.is_none() {
                tmp.persist_noclobber(&dest).map_err(|_| CONFLICT)?;
            } else {
                tmp.persist(&dest).map_err(|_| CONFLICT)?;
            }
        }
        git(dir, &["add", "--", path])?;
    } else if !git(dir, &["ls-files", "--", path])?.is_empty() {
        git(dir, &["rm", "--", path])?;
    }
    if !git(dir, &["diff", "--cached", "--name-only", "--", path])?.is_empty() {
        let action = match change {
            Change::Add => "add",
            Change::Update => "update",
            Change::Remove => "remove",
        };
        git(
            dir,
            &[
                "commit",
                "--only",
                "-m",
                &format!("bandito: {action} {path}"),
                "--",
                path,
            ],
        )?;
    }
    Ok(())
}

// Only mapped Markdown may be removed. Never recursively remove a directory:
// it may contain untracked work or sparse, non-Markdown files. A retry after
// interruption can encounter already staged or committed deletions.
fn remove_mapped_files(dir: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    let index = git(dir, &["ls-files", "-z"])?;
    let tracked: HashSet<_> = index.split_terminator('\0').collect();
    let changes = git(
        dir,
        &["diff", "--cached", "--no-renames", "--name-only", "-z"],
    )?;
    let staged: HashSet<_> = changes.split_terminator('\0').collect();
    let mut paths = Vec::new();
    for (path, expected) in files {
        let dest = destination(dir, path)?;
        let current = read_markdown(&dest)?;
        let path = path.as_str();
        if tracked.contains(path) {
            if staged.contains(path) || current.is_none_or(|s| digest(s.as_bytes()) != *expected) {
                return Err(CONFLICT.into());
            }
            paths.push(path);
        } else if current.is_some() {
            return Err(CONFLICT.into());
        } else if staged.contains(path) {
            paths.push(path);
        }
    }
    for chunk in paths.chunks(64) {
        let mut rm = vec!["rm", "--ignore-unmatch", "--"];
        rm.extend_from_slice(chunk);
        git(dir, &rm)?;
        let mut commit = vec!["commit", "--only", "-m", "bandito: remove folder", "--"];
        commit.extend_from_slice(chunk);
        git(dir, &commit)?;
    }
    Ok(())
}

pub(super) fn flush(vault: &Vault, dir: &Path, id: &str, map: &mut RepoMap) -> Result<()> {
    while let Some(item) = map.outbox.first() {
        match item {
            QueuedEdit::RemoveFolder { remove_files } => {
                remove_mapped_files(dir, remove_files)?;
                for path in remove_files.keys() {
                    map.file_map.remove(path);
                }
            }
            QueuedEdit::Note(edit) => {
                if edit.prepared.is_none() {
                    let prepared = prepare(dir, map, edit)?;
                    if let QueuedEdit::Note(first) = &mut map.outbox[0] {
                        first.prepared = Some(prepared);
                    }
                    save_map(vault, id, map)?;
                    continue;
                }
                let prepared = edit.prepared.as_ref().ok_or(META_ERROR)?;
                apply(dir, edit.change, prepared)?;
                if let Some(content) = &prepared.content {
                    map.file_map.insert(
                        prepared.path.clone(),
                        FileEntry {
                            topic_id: edit.note.topic_id.clone(),
                            note_id: edit.note.id.clone(),
                            content_sha256: digest(content.as_bytes()),
                            note_sha256: import::note_digest(&edit.note),
                            dates: None,
                        },
                    );
                } else {
                    map.file_map.remove(&prepared.path);
                }
            }
        }
        map.outbox.remove(0);
        save_map(vault, id, map)?;
    }
    Ok(())
}
