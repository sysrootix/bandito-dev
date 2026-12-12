//! Linked repositories live outside the vault backup. Only mapped Markdown is published.
mod checkout;
mod edits;
mod history;
mod import;
#[cfg(test)]
mod tests;

use super::{cloud, with_services, Result, Shared};
use bandito_core::{model::Note, Vault};
use checkout::{checkout_path, git, git_clean, verify_checkout};
use chrono::Utc;
use edits::QueuedEdit;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, State};

#[cfg(test)]
pub(super) use edits::save_note;
pub(super) use edits::{create_folder, save_note_deferred};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedRepo {
    pub id: String,
    pub slug: String,
    pub remote_url: String,
    pub local_path: String,
    pub root_topic_id: String,
    pub branch: String,
    pub note_count: usize,
    pub topic_count: usize,
    pub last_synced_at: Option<String>,
    pub last_head: Option<String>,
    pub status: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedRepoSyncResult {
    pub repo: LinkedRepo,
    pub imported_notes: usize,
    pub updated_notes: usize,
    pub removed_notes: usize,
    pub created_topics: usize,
    pub pushed_commits: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct FileEntry {
    topic_id: String,
    note_id: String,
    content_sha256: String,
    note_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dates: Option<history::FileDates>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct RepoMap {
    folder_map: HashMap<String, String>,
    file_map: HashMap<String, FileEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outbox: Vec<QueuedEdit>,
    // Git cannot represent an empty directory. Keep local folders until the
    // first note has been committed and the directory appears in a Git tree.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    draft_folders: std::collections::BTreeSet<String>,
    // An explicitly deleted folder can still exist in Git because the
    // sparse checkout excludes attachments and placeholders.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    removed_folders: std::collections::BTreeSet<String>,
}

struct RepoTarget {
    slug: String,
    url: String,
    use_gh: bool,
}

const MAX_FILES: usize = 25_000;
const REGISTRY: &str = ".bandito/linked-repos.json";
const META_ERROR: &str = "Не удалось прочитать данные связи GitHub.";
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn repo_id(slug: &str) -> String {
    digest(slug.to_ascii_lowercase().as_bytes())
}
fn meta_path(vault: &Vault, rel: &Path) -> Result<PathBuf> {
    cloud::storage::safe_path(vault.root(), rel).map_err(|_| META_ERROR.into())
}
fn map_rel(id: &str) -> Result<PathBuf> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(META_ERROR.into());
    }
    Ok(Path::new(".bandito/linked-maps").join(format!("{id}.json")))
}
fn load_json<T: DeserializeOwned>(vault: &Vault, rel: &Path) -> Result<Option<T>> {
    let path = meta_path(vault, rel)?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| META_ERROR.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(META_ERROR.into()),
    }
}
fn store_json(vault: &Vault, rel: &Path, value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value).map_err(|_| META_ERROR)?;
    cloud::storage::replace(vault.root(), rel, &data)
        .map_err(|_| "Не удалось сохранить данные связи GitHub.".into())
}
fn list(vault: &Vault) -> Result<Vec<LinkedRepo>> {
    Ok(load_json(vault, Path::new(REGISTRY))?.unwrap_or_default())
}
fn lookup(vault: &Vault, id: &str) -> Result<LinkedRepo> {
    list(vault)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| "Связь с этим репозиторием не найдена.".into())
}
fn update_registry(vault: &Vault, repo: &LinkedRepo) -> Result<()> {
    let mut all = list(vault)?;
    if let Some(old) = all.iter_mut().find(|r| r.id == repo.id) {
        old.clone_from(repo);
    } else {
        all.push(repo.clone());
    }
    store_json(vault, Path::new(REGISTRY), &all)
}
const MAP_MISSING_ERROR: &str =
    "Карта связанного репозитория ещё не синхронизирована. Выполните синхронизацию с облаком или GitHub.";
fn load_map_optional(vault: &Vault, id: &str) -> Result<Option<RepoMap>> {
    load_json(vault, &map_rel(id)?)
}
fn load_map(vault: &Vault, id: &str) -> Result<RepoMap> {
    load_map_optional(vault, id)?.ok_or_else(|| MAP_MISSING_ERROR.into())
}
fn save_map(vault: &Vault, id: &str, map: &RepoMap) -> Result<()> {
    store_json(vault, &map_rel(id)?, map)
}

// This lock also coordinates multiple desktop processes. Never hold the Services
// mutex across checkout I/O: search, snapshots and other vault commands stay live.
fn lock_file(vault: &Vault, name: &str) -> Result<File> {
    let path = meta_path(vault, &Path::new(".bandito").join(name))?;
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| META_ERROR.into())
}
fn acquire_lock(vault: &Vault, name: &str) -> Result<File> {
    let lock = lock_file(vault, name)?;
    lock.lock().map_err(|_| META_ERROR)?;
    Ok(lock)
}
const CHECKOUT_LOCK: &str = "index.db-linked-checkout-lock";
const EDIT_LOCK: &str = "index.db-linked-edit-lock";

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum RepoStage {
    Cloning,
    Pulling,
    Importing,
    Pushing,
}

type Progress<'a> = &'a dyn Fn(RepoStage);

fn connect(
    vault: &Vault,
    target: &RepoTarget,
    progress: Progress<'_>,
) -> Result<LinkedRepoSyncResult> {
    let _checkout = acquire_lock(vault, CHECKOUT_LOCK)?;
    let id = repo_id(&target.slug);
    cloud::prepare_ignore(vault.root())?;
    for relative in [".bandito/linked", ".bandito/linked-maps"] {
        fs::create_dir_all(meta_path(vault, Path::new(relative))?).map_err(|_| META_ERROR)?;
    }
    if list(vault)?.iter().any(|r| r.id == id) {
        return sync_locked(vault, &id, progress);
    }
    let dir = checkout_path(vault, &target.slug)?;
    progress(RepoStage::Cloning);
    checkout::clone_or_reuse(target, &dir)?;
    let branch = git(&dir, &["symbolic-ref", "--short", "HEAD"])?;
    let repo = LinkedRepo {
        id: id.clone(),
        slug: target.slug.clone(),
        remote_url: target.url.clone(),
        local_path: dir.to_string_lossy().into_owned(),
        root_topic_id: String::new(),
        branch,
        note_count: 0,
        topic_count: 0,
        last_synced_at: None,
        last_head: None,
        status: "syncing".into(),
        last_error: None,
    };
    verify_checkout(vault, &repo)?;
    let lock = acquire_lock(vault, EDIT_LOCK)?;
    if load_json::<RepoMap>(vault, &map_rel(&id)?)?.is_none() {
        save_map(vault, &id, &RepoMap::default())?;
    }
    update_registry(vault, &repo)?;
    drop(lock);
    sync_locked(vault, &id, progress)
}

fn sync(vault: &Vault, id: &str, progress: Progress<'_>) -> Result<LinkedRepoSyncResult> {
    let _checkout = acquire_lock(vault, CHECKOUT_LOCK)?;
    sync_locked(vault, id, progress)
}

fn sync_locked(vault: &Vault, id: &str, progress: Progress<'_>) -> Result<LinkedRepoSyncResult> {
    let lock = acquire_lock(vault, EDIT_LOCK)?;
    let mut repo = lookup(vault, id)?;
    let mut pending = repo.status == "pending";
    repo.status = "syncing".into();
    update_registry(vault, &repo)?;
    let mut result = LinkedRepoSyncResult {
        repo,
        imported_notes: 0,
        updated_notes: 0,
        removed_notes: 0,
        created_topics: 0,
        pushed_commits: 0,
    };
    drop(lock);
    let work = (|| -> Result<()> {
        progress(RepoStage::Pulling);
        let dir = verify_checkout(vault, &result.repo)?;
        let local = acquire_lock(vault, EDIT_LOCK)?;
        let mut map = load_map(vault, id)?;
        pending = !map.outbox.is_empty() || checkout::ahead(&dir)? > 0;
        edits::flush(vault, &dir, id, &mut map)?;
        pending |= checkout::ahead(&dir)? > 0;
        drop(local);
        git_clean(&dir)?;
        checkout::pull(&dir, &result.repo.branch)?;
        let local = acquire_lock(vault, EDIT_LOCK)?;
        let mut map = load_map(vault, id)?;
        pending |= !map.outbox.is_empty();
        edits::flush(vault, &dir, id, &mut map)?;
        let folders = map.folder_map.clone();
        progress(RepoStage::Importing);
        import::pull_repo_into_vault(vault, &dir, &mut map, &mut result)?;
        if map.folder_map != folders {
            edits::invalidate(vault)?;
        }
        result.repo.note_count = map.file_map.len();
        result.repo.topic_count = map.folder_map.len();
        drop(local);
        let count = checkout::ahead(&dir)?;
        if count > 0 {
            progress(RepoStage::Pushing);
            checkout::check_outgoing(&dir)?;
            let reference = format!("HEAD:refs/heads/{}", result.repo.branch);
            git(
                &dir,
                &[
                    "push",
                    "--no-follow-tags",
                    "--no-recurse-submodules",
                    "origin",
                    &reference,
                ],
            )?;
            result.pushed_commits = count;
        }
        result.repo.last_head = checkout::head(&dir)?;
        result.repo.last_synced_at = Some(Utc::now().to_rfc3339());
        Ok(())
    })();
    let _local = acquire_lock(vault, EDIT_LOCK)?;
    let queued = !load_map(vault, id)?.outbox.is_empty();
    result.repo.last_error = work.as_ref().err().cloned();
    result.repo.status = match (&work, pending || queued) {
        (Ok(_), _) if queued => "pending",
        (Ok(_), _) => "synced",
        (Err(_), true) => "pending",
        (Err(_), false) => "error",
    }
    .into();
    update_registry(vault, &result.repo)?;
    work.map(|_| result)
}

fn disconnect(vault: &Vault, id: &str, remove_notes: bool) -> Result<()> {
    let _checkout = acquire_lock(vault, CHECKOUT_LOCK)?;
    let _local = acquire_lock(vault, EDIT_LOCK)?;
    let repo = lookup(vault, id)?;
    let dir = verify_checkout(vault, &repo)?;
    let map = load_map(vault, id)?;
    checkout::can_remove(&dir, &repo.branch)?;
    if !map.outbox.is_empty() {
        return Err("В этой связи есть неотправленные правки.".into());
    }
    let mut remaining = list(vault)?;
    remaining.retain(|repo| repo.id != id);
    let registry = serde_json::to_string(&remaining).map_err(|_| META_ERROR)?;
    let trash = tempfile::Builder::new()
        .prefix("disconnect-")
        .tempdir_in(dir.parent().ok_or(META_ERROR)?)
        .map_err(|_| META_ERROR)?;
    edits::invalidate(vault)?;
    // Commit the map, registry and optional note removal before reclaiming
    // the checkout. A crash leaves at worst a clean, reusable copy on disk.
    import::detach(vault, id, registry, &map, remove_notes)?;
    fs::rename(dir, trash.path().join("checkout"))
        .map_err(|_| "Связь отключена, но локальную копию не удалось убрать.")?;
    trash.close().map_err(|_| META_ERROR.into())
}

async fn with_repo_vault<T: Send + 'static>(
    state: State<'_, Shared>,
    work: impl FnOnce(&Vault) -> Result<T> + Send + 'static,
) -> Result<T> {
    let vault = with_services(state, |s| Ok(s.vault.clone())).await?;
    tauri::async_runtime::spawn_blocking(move || work(&vault))
        .await
        .map_err(|_| META_ERROR.to_string())?
}

pub(super) async fn remove_topic(
    app: AppHandle,
    state: State<'_, Shared>,
    topic_id: String,
) -> Result<()> {
    edit_repo(app, state, move |vault| {
        Ok(((), edits::remove_folder(vault, &topic_id)?))
    })
    .await
}

#[tauri::command]
pub(super) async fn list_linked_repos(state: State<'_, Shared>) -> Result<Vec<LinkedRepo>> {
    with_services(state, |s| list(&s.vault)).await
}
fn progress_reporter(
    webview: tauri::Webview,
    id: Option<tauri::ipc::JavaScriptChannelId>,
) -> impl Fn(RepoStage) {
    let channel = id.map(|id| id.channel_on(webview));
    move |stage| {
        if let Some(channel) = &channel {
            let _ = channel.send(stage);
        }
    }
}

#[tauri::command]
pub(super) async fn connect_github_repo(
    state: State<'_, Shared>,
    repo: String,
    webview: tauri::Webview,
    progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<LinkedRepoSyncResult> {
    let target = RepoTarget::parse(&repo)?;
    let report = progress_reporter(webview, progress);
    with_repo_vault(state, move |v| connect(v, &target, &report)).await
}
#[tauri::command]
pub(super) async fn sync_linked_repo(
    state: State<'_, Shared>,
    repo_id: String,
    webview: tauri::Webview,
    progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<LinkedRepoSyncResult> {
    let report = progress_reporter(webview, progress);
    with_repo_vault(state, move |v| sync(v, &repo_id, &report)).await
}
#[tauri::command]
pub(super) async fn disconnect_linked_repo(
    state: State<'_, Shared>,
    repo_id: String,
    remove_notes: bool,
) -> Result<()> {
    with_repo_vault(state, move |v| disconnect(v, &repo_id, remove_notes)).await
}

pub(super) async fn edit_note(
    app: AppHandle,
    state: State<'_, Shared>,
    edit: impl FnOnce(&Vault) -> Result<(Note, Option<String>)> + Send + 'static,
) -> Result<Note> {
    edit_repo(app, state, edit).await
}

async fn edit_repo<T: Send + 'static>(
    app: AppHandle,
    state: State<'_, Shared>,
    edit: impl FnOnce(&Vault) -> Result<(T, Option<String>)> + Send + 'static,
) -> Result<T> {
    let (value, repo) = with_repo_vault(state, move |v| {
        let (value, repo) = edit(v)?;
        Ok((value, repo.map(|id| (v.clone(), id))))
    })
    .await?;
    if let Some((vault, id)) = repo {
        let _ = app.emit("linked-repo-changed", ());
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(_guard) = acquire_lock(&vault, CHECKOUT_LOCK) {
                if let Ok(repo) = lookup(&vault, &id) {
                    let has_checkout = checkout_path(&vault, &repo.slug)
                        .is_ok_and(|dir| dir.join(".git").is_dir());
                    if repo.status == "pending" && has_checkout {
                        let _ = sync_locked(&vault, &id, &|_| {});
                    }
                }
            }
            let _ = app.emit("linked-repo-changed", ());
        });
    }
    Ok(value)
}
