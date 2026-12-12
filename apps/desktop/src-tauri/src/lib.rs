mod ai;
mod apple_notes;
mod attachments;
mod calendar;
mod cloud;
mod diagnostics;
mod discovery;
mod export_zip;
mod folder;
mod gemini_logs;
mod github_repo;
mod google_oauth;
mod harvest;
mod history;
mod mail;
mod passwords;
mod speech;
mod tray;
mod updater;
mod usage;

use bandito_core::model::{
    Note, SearchHit, SyncStatus, TaskItem, Topic, VaultSettings, VaultSnapshot,
};
use bandito_core::{NoteEdit, Vault};
use bandito_secrets::{SecretMeta, SecretVault};
use bandito_sync::{github_slug, BackupTarget, SyncEngine};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::State;

const DEFAULT_VAULT_DIR: &str = "BanditoVault";
const DEFAULT_CLOUD_SERVER: &str = "https://api.bandito.dev";
const GITHUB_RELEASES_URL: &str =
    "https://api.github.com/repos/sysrootix/bandito-dev/releases?per_page=5";

type Result<T> = std::result::Result<T, String>;
struct Services {
    unlocked: Option<String>,
    default_root: PathBuf,
    vault: Vault,
    sync: SyncEngine,
}
impl Services {
    fn open(default_root: PathBuf, active_root: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            unlocked: None,
            default_root,
            vault: Vault::open(active_root)?,
            sync: SyncEngine::new(active_root).with_github_cli(discovery::executable("gh")),
        })
    }

    fn switch_vault(&mut self, next_root: &Path) -> Result<()> {
        let vault = Vault::open(next_root)
            .map_err(|_| "Не удалось открыть локальное хранилище аккаунта.".to_owned())?;
        self.sync = SyncEngine::new(next_root).with_github_cli(discovery::executable("gh"));
        self.unlocked = None;
        self.vault = vault;
        Ok(())
    }

    fn secrets(&self) -> Result<SecretVault> {
        let root = self.vault.root();
        bandito_core::prepare_metadata(root)
            .and_then(|()| SecretVault::for_vault(root))
            .map_err(|_| "Не удалось открыть секреты. Проверьте доступ к папке и ключу.".into())
    }
}
type Shared = Arc<Mutex<Services>>;

async fn with_services<T: Send + 'static>(
    state: State<'_, Shared>,
    work: impl FnOnce(&Services) -> Result<T> + Send + 'static,
) -> Result<T> {
    let services = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let guard = services.lock().map_err(|_| "Хранилище занято")?;
        work(&guard)
    })
    .await
    .map_err(|_| "Не удалось завершить операцию".to_owned())?
}

// Snapshot the policy, release Services during the OS prompt, then verify
// that neither the account nor its authorization policy changed.
async fn protected<T: Send + 'static>(
    state: State<'_, Shared>,
    new_policy: Option<bool>,
    work: impl FnOnce(&Services) -> Result<T> + Send + 'static,
) -> Result<T> {
    let services = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        run_protected(&services, new_policy, authenticate, work)
    })
    .await
    .map_err(|_| "Не удалось подтвердить доступ")?
}

fn run_protected<T>(
    services: &Mutex<Services>,
    new_policy: Option<bool>,
    verify: impl FnOnce() -> Result<()>,
    work: impl FnOnce(&Services) -> Result<T>,
) -> Result<T> {
    let policy = |s: &Services| -> Result<_> {
        if new_policy.is_none() {
            passwords::lock::check(s)?;
        }
        Ok((
            s.vault.root().to_owned(),
            s.vault
                .load_settings()
                .map_err(|_| "Не удалось прочитать настройки")?
                .touch_id_secrets,
        ))
    };
    let before = {
        let s = services.lock().map_err(|_| "Хранилище занято")?;
        policy(&s)?
    };
    if new_policy.map_or(before.1, |next| next != before.1) {
        verify()?;
    }
    let s = services.lock().map_err(|_| "Хранилище занято")?;
    if policy(&s)? != before {
        return Err("Хранилище изменилось. Повторите действие.".into());
    }
    work(&s)
}

#[tauri::command]
async fn get_snapshot(
    state: State<'_, Shared>,
) -> Result<VaultSnapshot<bandito_core::model::local::VaultSettings>> {
    with_services(state, |s| {
        s.vault
            .desktop_snapshot()
            .map_err(|_| "Не удалось прочитать память".into())
    })
    .await
}

#[tauri::command]
async fn get_sync_status(state: State<'_, Shared>) -> Result<SyncStatus> {
    with_services(state, |s| {
        if !s.vault.root().join(".git").exists() {
            return Ok(SyncStatus {
                github: None,
                vps: None,
                is_git_repo: false,
                remote_url: None,
                branch: String::new(),
                last_commit: None,
                dirty_files: 0,
                synced: true,
            });
        }
        Ok(s.sync.backup_status().unwrap_or(SyncStatus {
            github: None,
            vps: None,
            is_git_repo: false,
            remote_url: None,
            branch: String::new(),
            last_commit: None,
            dirty_files: 0,
            synced: true,
        }))
    })
    .await
}

#[tauri::command]
async fn create_note(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    topic_id: String,
    title: String,
    body: String,
    source: String,
) -> Result<Note> {
    github_repo::edit_note(app, state, move |vault| {
        github_repo::save_note_deferred(
            vault,
            &topic_id,
            NoteEdit::Create {
                title: &title,
                body: &body,
                source: &source,
            },
        )
    })
    .await
}

#[tauri::command]
async fn create_topic_custom(
    state: State<'_, Shared>,
    title: String,
    group: String,
    icon: String,
    private_by_default: bool,
    parent_id: Option<String>,
) -> Result<Topic> {
    with_services(state, move |s| {
        github_repo::create_folder(
            &s.vault,
            &title,
            &group,
            &icon,
            private_by_default,
            parent_id.as_deref(),
        )
    })
    .await
}

#[tauri::command]
async fn set_topic_privacy(
    state: State<'_, Shared>,
    topic_id: String,
    private_by_default: bool,
) -> Result<Topic> {
    with_services(state, move |s| {
        s.vault
            .set_topic_privacy(&topic_id, private_by_default)
            .map_err(|_| {
                "Не удалось изменить доступ к теме. Проверьте приватность родительской папки."
                    .into()
            })
    })
    .await
}

#[tauri::command]
async fn apply_brain_structure(state: State<'_, Shared>) -> Result<Vec<Topic>> {
    with_services(state, |s| {
        s.vault
            .apply_brain_structure()
            .map_err(|_| "Не удалось создать структуру Brain.".into())
    })
    .await
}

#[tauri::command]
async fn delete_note(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    topic_id: String,
    note_id: String,
) -> Result<()> {
    github_repo::edit_note(app, state, move |vault| {
        github_repo::save_note_deferred(vault, &topic_id, NoteEdit::Delete { id: &note_id })
    })
    .await
    .map(drop)
}

#[tauri::command]
async fn delete_topic(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    topic_id: String,
) -> Result<()> {
    github_repo::remove_topic(app, state, topic_id).await
}

#[tauri::command]
async fn clear_sample_data(state: State<'_, Shared>) -> Result<VaultSnapshot> {
    with_services(state, |s| {
        s.vault
            .clear_sample_data()
            .map_err(|_| "Не удалось убрать примеры".into())
    })
    .await
}

#[tauri::command]
async fn update_note(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    topic_id: String,
    note_id: String,
    body: String,
) -> Result<Note> {
    github_repo::edit_note(app, state, move |vault| {
        history::record(vault, &topic_id, &note_id, &body).map_err(|e| e.to_string())?;
        github_repo::save_note_deferred(
            vault,
            &topic_id,
            NoteEdit::Update {
                id: &note_id,
                body: &body,
            },
        )
    })
    .await
}

#[tauri::command]
async fn add_task(
    state: State<'_, Shared>,
    topic_id: String,
    text: String,
    source: String,
) -> Result<TaskItem> {
    with_services(state, move |s| {
        s.vault
            .add_task(&topic_id, &text, &source)
            .map_err(|_| "Не удалось добавить задачу".into())
    })
    .await
}

#[tauri::command]
async fn toggle_task(
    state: State<'_, Shared>,
    topic_id: String,
    task_id: String,
) -> Result<TaskItem> {
    with_services(state, move |s| {
        s.vault
            .toggle_task(&topic_id, &task_id)
            .map_err(|_| "Не удалось изменить задачу".into())
    })
    .await
}

#[tauri::command]
async fn delete_task(state: State<'_, Shared>, topic_id: String, task_id: String) -> Result<()> {
    with_services(state, move |s| {
        s.vault
            .delete_task(&topic_id, &task_id)
            .map_err(|_| "Не удалось удалить задачу".into())
    })
    .await
}

#[tauri::command]
async fn mark_topic_read(state: State<'_, Shared>, topic_id: String) -> Result<()> {
    with_services(state, move |s| {
        s.vault
            .mark_topic_read(&topic_id)
            .map_err(|_| "Не удалось отметить тему".into())
    })
    .await
}

#[tauri::command]
async fn search_notes_fts(
    state: State<'_, Shared>,
    query: String,
    topic_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>> {
    with_services(state, move |s| {
        s.vault
            .search_notes_fts(&query, topic_id.as_deref(), limit.unwrap_or(30))
            .map_err(|_| "Не удалось найти записи".into())
    })
    .await
}

#[tauri::command]
async fn search_memory(state: State<'_, Shared>, query: String) -> Result<Vec<SearchHit>> {
    with_services(state, move |s| {
        s.vault
            .search(&query, None)
            .map_err(|_| "Не удалось найти записи".into())
    })
    .await
}

fn authenticate() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn bandito_authenticate() -> i32;
        }
        // No arguments or borrowed state cross the FFI boundary.
        if unsafe { bandito_authenticate() } == 1 {
            return Ok(());
        }
        Err("Подтвердите доступ с помощью Touch ID на этом Mac.".into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct PlatformInfo {
    os: String,
    arch: String,
    supports_biometrics: bool,
    supports_apple_calendar: bool,
    supports_apple_notes: bool,
    supports_dictation: bool,
}

#[tauri::command]
fn get_platform_info() -> PlatformInfo {
    let is_macos = cfg!(target_os = "macos");
    PlatformInfo {
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        supports_biometrics: is_macos,
        supports_apple_calendar: is_macos,
        supports_apple_notes: is_macos,
        supports_dictation: is_macos,
    }
}

#[tauri::command]
async fn save_settings(state: State<'_, Shared>, settings: VaultSettings) -> Result<()> {
    protected(state, Some(settings.touch_id_secrets), move |s| {
        s.vault
            .save_settings(&settings)
            .map_err(|_| "Не удалось сохранить настройки")?;
        if s.vault
            .load_settings()
            .map_err(|_| "Не удалось проверить настройки")?
            != settings
        {
            return Err("Хранилище пока не подтвердило новые настройки.".into());
        }
        Ok(())
    })
    .await
}

fn valid_remote(url: &str) -> bool {
    if url.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return false;
    }
    if url.starts_with("ssh://") {
        return bandito_sync::valid_ssh_remote(url);
    }
    if let Some(path) = url.strip_prefix("git@github.com:") {
        return path
            .split_once('/')
            .is_some_and(|(owner, repo)| !owner.is_empty() && !repo.is_empty());
    }
    tauri::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.password().is_none()
            && u.username().is_empty()
            && u.path().len() > 1
            && u.query().is_none()
            && u.fragment().is_none()
    })
}

#[tauri::command]
async fn sync_now(
    state: State<'_, Shared>,
    remote_url: Option<String>,
    private_github: Option<bool>,
    target: Option<BackupTarget>,
) -> Result<SyncStatus> {
    with_services(state, move |s| {
        if private_github == Some(true) {
            discovery::verify_private_repo(remote_url.as_deref().unwrap_or_default())?;
        }
        sync_targets(s, remote_url.as_deref(), target)
    })
    .await
}

fn sync_vault(s: &Services, remote_url: Option<&str>) -> Result<SyncStatus> {
    sync_targets(s, remote_url, None)
}

fn sync_targets(
    s: &Services,
    remote_url: Option<&str>,
    selected: Option<BackupTarget>,
) -> Result<SyncStatus> {
    cloud::verify_local_files_ignored(s.vault.root())?;
    if let Some(url) = remote_url {
        let url = url.trim();
        if !valid_remote(url) {
            return Err("Проверьте адрес хранилища. Используйте HTTPS или SSH.".into());
        }
        let target = BackupTarget::for_url(url);
        if selected.is_some_and(|kind| kind != target) {
            return Err("Адрес не соответствует выбранной копии.".into());
        }
        s.sync
            .set_backup_target(target, Some(url))
            .map_err(|_| "Не удалось сохранить адрес копии")?;
        push_target(s, target, url)?;
    } else {
        let status = s
            .sync
            .backup_status()
            .map_err(|_| "Не удалось проверить копии")?;
        let mut failures = Vec::new();
        for (target, backup, label) in [
            (BackupTarget::Github, status.github, "GitHub"),
            (BackupTarget::Vps, status.vps, "VPS"),
        ] {
            if selected.is_some_and(|kind| kind != target) {
                continue;
            }
            if backup.is_none() && selected.is_some() {
                return Err("Копия отключена.".into());
            }
            if let Some(backup) = backup {
                if let Err(reason) = push_target(s, target, &backup.remote_url) {
                    failures.push(format!("{label} — {reason}"));
                }
            }
        }
        if !failures.is_empty() {
            return Err(failures.join("\n"));
        }
    }
    s.sync
        .backup_status()
        .map_err(|_| "Не удалось проверить копии".into())
}

fn push_target(s: &Services, target: BackupTarget, url: &str) -> Result<()> {
    if !valid_remote(url) {
        return Err("Проверьте адрес хранилища.".into());
    }
    s.sync.push_backup(target, url).map_err(|error| {
        if error.is::<bandito_sync::DestinationMismatch>() {
            "Адрес отправки в Git отличается от выбранного.".to_owned()
        } else {
            "Не удалось отправить копию. Проверьте доступ и историю удалённой ветки.".to_owned()
        }
    })
}

#[tauri::command]
async fn disconnect_backup(state: State<'_, Shared>, target: BackupTarget) -> Result<SyncStatus> {
    with_services(state, move |s| {
        s.sync
            .set_backup_target(target, None)
            .map_err(|_| "Не удалось отключить копию")?;
        s.sync
            .backup_status()
            .map_err(|_| "Не удалось проверить копии".into())
    })
    .await
}

#[tauri::command]
async fn backup_note_selection(
    state: State<'_, Shared>,
    note_ids: Option<Vec<String>>,
) -> Result<Vec<String>> {
    with_services(state, move |s| {
        let guard = bandito_core::VaultFileGuard::acquire(s.vault.root())
            .map_err(|_| "Не удалось открыть настройки")?;
        if let Some(ids) = note_ids {
            guard
                .update_backup_settings(|s| s.backup_note_ids = ids)
                .map_err(|_| "Не удалось сохранить выбор")?;
        }
        guard
            .backup_settings()
            .map(|s| s.backup_note_ids)
            .map_err(|_| "Не удалось прочитать выбор".into())
    })
    .await
}

#[tauri::command]
async fn list_secrets(state: State<'_, Shared>) -> Result<Vec<SecretMeta>> {
    with_services(state, |s| {
        s.secrets()?
            .list_meta()
            .map_err(|_| "Не удалось прочитать список секретов".into())
    })
    .await
}

#[tauri::command]
async fn set_secret(
    state: State<'_, Shared>,
    name: String,
    value: String,
    note: String,
) -> Result<()> {
    protected(state, None, move |s| {
        let secrets = s.secrets()?;
        secrets
            .set(&name, &value, &note)
            .map_err(|_| "Не удалось сохранить секрет")?;
        if !secrets
            .list_meta()
            .map_err(|_| "Не удалось проверить запись")?
            .iter()
            .any(|item| item.name == name)
        {
            return Err("Хранилище пока не подтвердило запись секрета.".into());
        }
        Ok(())
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct UpdateReleaseAsset {
    pub(crate) name: String,
    pub(crate) browser_download_url: String,
    #[serde(default)]
    pub(crate) size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
struct UpdateReleaseInfo {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<UpdateReleaseAsset>,
}

#[derive(Deserialize)]
struct GitHubReleaseItem {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<UpdateReleaseAsset>,
}

#[tauri::command]
async fn check_for_updates() -> Result<Option<UpdateReleaseInfo>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("Bandito")
        .build()
        .map_err(|_| "Не удалось инициализировать проверку обновлений.".to_owned())?;

    let response = client
        .get(GITHUB_RELEASES_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| "Не удалось проверить обновления. Проверьте подключение к сети.".to_owned())?;

    if !response.status().is_success() {
        return Err(format!(
            "Не удалось проверить обновления (код {}).",
            response.status().as_u16()
        ));
    }

    let releases: Vec<GitHubReleaseItem> = response
        .json()
        .await
        .map_err(|_| "Не удалось разобрать ответ сервера обновлений.".to_owned())?;

    let latest = releases
        .into_iter()
        .find(|item| !item.draft)
        .map(|mut item| {
            updater::prioritize_assets_for_current_platform(&mut item.assets);
            UpdateReleaseInfo {
                tag_name: item.tag_name,
                name: item.name,
                body: item.body,
                html_url: item.html_url,
                published_at: item.published_at,
                assets: item.assets,
            }
        });

    Ok(latest)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FeedbackSubmitResult {
    ok: bool,
    id: String,
}

#[derive(Serialize)]
struct FeedbackPayload {
    kind: String,
    title: String,
    body: String,
    app_version: String,
    os_info: String,
}

#[tauri::command]
async fn submit_feedback(
    state: State<'_, Shared>,
    kind: String,
    title: String,
    body: String,
    app_version: String,
) -> Result<FeedbackSubmitResult> {
    let kind = kind.trim().to_ascii_lowercase();
    if kind != "bug" && kind != "idea" {
        return Err("Выберите тип обращения: ошибка или идея.".into());
    }
    let title = title.trim().to_owned();
    if title.is_empty() {
        return Err("Укажите короткий заголовок.".into());
    }
    let body = body.trim().to_owned();
    if body.is_empty() {
        return Err("Опишите подробнее проблему или идею.".into());
    }

    let root = with_services(state, |s| Ok(s.vault.root().to_owned())).await?;
    let session = tauri::async_runtime::spawn_blocking(move || cloud::google_session(&root))
        .await
        .ok()
        .and_then(|res| res.ok())
        .flatten();

    let (server_url, token) = match session {
        Some((url, tok)) => (url, Some(tok)),
        None => (DEFAULT_CLOUD_SERVER.to_owned(), None),
    };

    let endpoint = format!("{}/api/v1/feedback", server_url.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("Bandito")
        .build()
        .map_err(|_| "Не удалось подготовить отправку сообщения.".to_owned())?;

    let mut request = client.post(&endpoint).json(&FeedbackPayload {
        kind,
        title,
        body,
        app_version: app_version.trim().to_owned(),
        os_info: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    });
    if let Some(tok) = token {
        request = request.bearer_auth(tok);
    }

    let response = request
        .send()
        .await
        .map_err(|_| "Не удалось отправить сообщение. Проверьте подключение к сети.".to_owned())?;

    if !response.status().is_success() {
        return Err("Сервер не принял сообщение. Попробуйте ещё раз чуть позже.".into());
    }

    response
        .json::<FeedbackSubmitResult>()
        .await
        .map_err(|_| "Не удалось подтвердить отправку сообщения.".into())
}

pub fn run() {
    let env_vault = bandito_core::vault_path_from_env();
    let selected = env_vault
        .clone()
        .unwrap_or_else(|| Path::new("~").join(DEFAULT_VAULT_DIR));
    let default_root = match selected.strip_prefix("~") {
        Ok(relative) => dirs::home_dir()
            .expect("Домашняя папка недоступна")
            .join(relative),
        Err(_) => selected,
    };
    let active_root = if env_vault.is_some() {
        default_root.clone()
    } else {
        cloud::resolve_startup_vault(&default_root)
    };
    let services = Services::open(default_root, &active_root).expect("Не удалось открыть память");
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(Arc::new(Mutex::new(services)))
        .manage(cloud::events::CloudEvents::default())
        .setup(|app| {
            cloud::events::start(app.handle());
            usage::setup(app);
            tray::setup(app);
            calendar::start_observer(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tray::update_tray_quota_summary,
            tray::quick_capture,
            usage::get_usage_report,
            usage::get_quota_dock,
            get_snapshot,
            get_sync_status,
            create_note,
            set_topic_privacy,
            create_topic_custom,
            apply_brain_structure,
            delete_note,
            delete_topic,
            clear_sample_data,
            update_note,
            history::get_note_history,
            history::restore_note_version,
            diagnostics::ping_mcp_server,
            export_zip::export_vault_obsidian_zip,
            attachments::pick_and_save_attachment,
            attachments::read_attachment_preview,
            attachments::download_attachment,
            add_task,
            toggle_task,
            delete_task,
            mark_topic_read,
            search_memory,
            search_notes_fts,
            ai::ask_ai_memory,
            harvest::scan_device_memories,
            harvest::count_matching_sessions,
            harvest::extract_device_memories,
            harvest::apply_harvested_memories,
            speech::start_dictation,
            speech::stop_dictation,
            calendar::list_calendar_sources,
            calendar::list_apple_calendars,
            calendar::open_external_url,
            calendar::connect_calendar_source,
            calendar::disconnect_calendar_source,
            calendar::get_calendar_events,
            calendar::list_google_calendars,
            calendar::get_calendar_agenda,
            google_oauth::connect_google_account,
            google_oauth::list_google_accounts,
            google_oauth::disconnect_google_account,
            mail::list_mail_accounts,
            mail::list_mail_messages,
            mail::get_mail_message,
            mail::send_mail_message,
            mail::pick_mail_attachment,
            mail::mark_mail_read,
            github_repo::list_linked_repos,
            github_repo::connect_github_repo,
            github_repo::sync_linked_repo,
            github_repo::disconnect_linked_repo,
            apple_notes::import_apple_notes_now,
            folder::pick_folder_and_import,
            folder::pick_brain_folder_and_import,
            save_settings,
            sync_now,
            disconnect_backup,
            backup_note_selection,
            discovery::discover_environment,
            discovery::connect_discovered_tool,
            discovery::set_memory_instruction,
            discovery::disconnect_discovered_tool,
            discovery::import_granola_now,
            discovery::github_create_repo_and_attach,
            cloud::events::cloud_events_connected,
            cloud::cloud_status,
            cloud::cloud_register,
            cloud::cloud_login,
            cloud::cloud_logout,
            cloud::cloud_sync_now,
            cloud::cloud_sync_resolve,
            passwords::lock::password_lock_enabled,
            passwords::lock::password_lock,
            cloud::cloud_recovery,
            passwords::list_passwords,
            passwords::save_password,
            passwords::reveal_password,
            passwords::copy_password,
            passwords::bulk_update_passwords,
            passwords::get_password_totp,
            passwords::delete_password,
            passwords::set_password_agent_access,
            passwords::preview_password_import,
            passwords::pick_and_import_passwords,
            passwords::open_apple_passwords_app,
            list_secrets,
            set_secret,
            check_for_updates,
            updater::install_app_update,
            get_platform_info,
            submit_feedback
        ])
        .build(tauri::generate_context!())
        .expect("Не удалось запустить приложение")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                speech::shutdown_dictation();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{valid_remote, DEFAULT_VAULT_DIR};

    #[test]
    fn accepts_repository_addresses_without_embedded_credentials() {
        for url in [
            "https://github.com/example/memory.git",
            "ssh://git@example.org/notes.git",
            "git@github.com:example/notes.git",
        ] {
            assert!(valid_remote(url));
        }
        for url in [
            "",
            "/tmp/notes",
            "file:///tmp/notes",
            "https://user:pass@example.org/notes",
            "https://example.org/notes?token=abc",
            "git@github.com:",
            "git@github.com:owner",
        ] {
            assert!(!valid_remote(url));
        }
    }

    #[test]
    fn changing_the_origin_does_not_push_to_an_old_destination() {
        use super::SyncEngine;
        use std::process::Command;
        let root = tempfile::tempdir().unwrap();
        let git = SyncEngine::new(root.path());
        git.init_repo().unwrap();
        let previous = "https://github.com/example/old.git";
        let selected = "https://github.com/example/new.git";
        git.set_remote(previous).unwrap();
        let status = Command::new("git")
            .current_dir(root.path())
            .args(["remote", "set-url", "--push", "origin", previous])
            .status()
            .unwrap();
        assert!(status.success());
        git.set_remote(selected).unwrap();
        assert!(git.verify_destination(selected).is_err());
        assert!(Command::new("git")
            .current_dir(root.path())
            .args([
                "remote",
                "set-url",
                "--push",
                "origin",
                "git@github.com:example/new.git"
            ])
            .status()
            .unwrap()
            .success());
        git.verify_destination(selected).unwrap();
    }

    #[test]
    fn native_config_matches_frontend_brand() {
        let brand = include_str!("../../src/config/brand.ts");
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        for (key, value) in [
            ("APP_NAME", config["productName"].as_str().unwrap()),
            ("BUNDLE_ID", config["identifier"].as_str().unwrap()),
            ("DEFAULT_VAULT_DIR", DEFAULT_VAULT_DIR),
        ] {
            assert!(brand.contains(&format!("export const {key} = \"{value}\";")));
        }
    }
}
