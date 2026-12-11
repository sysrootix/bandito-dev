mod ai;
mod apple_notes;
mod attachments;
mod calendar;
mod cloud;
mod discovery;
mod folder;
mod gemini_logs;
mod github_repo;
mod google_oauth;
mod harvest;
mod mail;
mod passwords;
mod speech;
mod usage;

use bandito_core::model::{
    Note, SearchHit, SyncStatus, TaskItem, Topic, VaultSettings, VaultSnapshot,
};
use bandito_core::{NoteEdit, Vault};
use bandito_secrets::{SecretMeta, SecretVault};
use bandito_sync::SyncEngine;
use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};
use tauri::State;

const DEFAULT_VAULT_DIR: &str = "BanditoVault";

type Result<T> = std::result::Result<T, String>;
struct Services {
    vault: Vault,
    sync: SyncEngine,
}
impl Services {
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

#[tauri::command]
async fn get_snapshot(state: State<'_, Shared>) -> Result<VaultSnapshot> {
    with_services(state, |s| {
        s.vault
            .snapshot()
            .map_err(|_| "Не удалось прочитать память".into())
    })
    .await
}

#[tauri::command]
async fn get_sync_status(state: State<'_, Shared>) -> Result<SyncStatus> {
    with_services(state, |s| {
        s.sync
            .status()
            .map_err(|_| "Не удалось проверить копию".into())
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
        github_repo::save_note(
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
        github_repo::save_note(vault, &topic_id, NoteEdit::Delete { id: &note_id })
    })
    .await
    .map(drop)
}

#[tauri::command]
async fn delete_topic(state: State<'_, Shared>, topic_id: String) -> Result<()> {
    github_repo::remove_topic(state, topic_id).await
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
        github_repo::save_note(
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
    }
    Err("Подтвердите доступ с помощью Touch ID на этом Mac.".into())
}

#[tauri::command]
async fn save_settings(state: State<'_, Shared>, settings: VaultSettings) -> Result<()> {
    with_services(state, move |s| {
        let previous = s
            .vault
            .load_settings()
            .map_err(|_| "Не удалось открыть настройки")?;
        if previous.touch_id_secrets != settings.touch_id_secrets {
            authenticate()?;
        }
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
    if let Some(path) = url.strip_prefix("git@github.com:") {
        return path
            .split_once('/')
            .is_some_and(|(owner, repo)| !owner.is_empty() && !repo.is_empty());
    }
    tauri::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "https" | "ssh")
            && u.host_str().is_some()
            && u.password().is_none()
            && (u.scheme() == "ssh" || u.username().is_empty())
            && u.path().len() > 1
            && u.query().is_none()
            && u.fragment().is_none()
    })
}

fn github_slug(url: &str) -> Option<&str> {
    let slug = [
        "https://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    Some(slug.strip_suffix(".git").unwrap_or(slug))
}

fn verify_git_destination(root: &Path, chosen: &str) -> Result<()> {
    // An existing origin may have its own push URL or a global Git URL rewrite.
    // Check every effective destination before syncing any vault contents.
    for options in [vec!["--all"], vec!["--push", "--all"]] {
        let output = Command::new("git")
            .current_dir(root)
            .args(["--git-dir=.git", "--work-tree=.", "remote", "get-url"])
            .args(options)
            .arg("origin")
            .output()
            .map_err(|_| "Не удалось проверить адрес хранилища.")?;
        let urls = std::str::from_utf8(&output.stdout)
            .map_err(|_| "Не удалось прочитать адрес хранилища.")?;
        if !output.status.success()
            || urls.lines().next().is_none()
            || !urls.lines().all(|url| {
                url == chosen
                    || github_slug(chosen)
                        .zip(github_slug(url))
                        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            })
        {
            return Err("В настройках Git указан другой адрес для этой копии. Проверьте адрес получения и отправки.".into());
        }
    }
    Ok(())
}

#[tauri::command]
async fn sync_now(
    state: State<'_, Shared>,
    remote_url: Option<String>,
    private_github: Option<bool>,
) -> Result<SyncStatus> {
    with_services(state, move |s| {
        if private_github == Some(true) {
            discovery::verify_private_repo(remote_url.as_deref().unwrap_or_default())?;
        }
        sync_vault(s, remote_url.as_deref())
    })
    .await
}

fn sync_vault(s: &Services, remote_url: Option<&str>) -> Result<SyncStatus> {
    let address = remote_url.map(str::trim).filter(|url| !url.is_empty());
    let status = s.sync.status().map_err(|_| "Не удалось проверить копию")?;
    let target = address
        .or(status.remote_url.as_deref())
        .ok_or("Укажите адрес хранилища")?;
    if !valid_remote(target) {
        return Err("Проверьте адрес хранилища. Используйте HTTPS или SSH.".into());
    }
    if !status.is_git_repo {
        s.sync
            .init_repo()
            .map_err(|_| "Не удалось подготовить папку")?;
    }
    cloud::verify_local_files_ignored(s.vault.root())?;
    if let Some(url) = address {
        s.sync
            .set_remote(url)
            .map_err(|_| "Не удалось сохранить адрес")?;
    }
    verify_git_destination(s.vault.root(), target)?;
    let result = s
        .sync
        .sync_remote()
        .map_err(|_| "Копия не отправлена. Проверьте сеть и доступ к хранилищу.")?;
    if !result.is_git_repo || result.remote_url.is_none() || !result.synced {
        return Err("Хранилище пока не подтвердило синхронизацию.".into());
    }
    Ok(result)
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
    with_services(state, move |s| {
        if s.vault
            .load_settings()
            .map_err(|_| "Не удалось прочитать настройки")?
            .touch_id_secrets
        {
            authenticate()?;
        }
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

pub fn run() {
    let selected = bandito_core::vault_path_from_env()
        .unwrap_or_else(|| Path::new("~").join(DEFAULT_VAULT_DIR));
    let root = match selected.strip_prefix("~") {
        Ok(relative) => dirs::home_dir()
            .expect("Домашняя папка недоступна")
            .join(relative),
        Err(_) => selected,
    };
    let services = Services {
        vault: Vault::open(&root).expect("Не удалось открыть память"),
        sync: SyncEngine::new(&root),
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(Arc::new(Mutex::new(services)))
        .setup(|app| {
            usage::setup(app);
            calendar::start_observer(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            usage::get_usage_report,
            usage::get_quota_dock,
            get_snapshot,
            get_sync_status,
            create_note,
            create_topic_custom,
            apply_brain_structure,
            delete_note,
            delete_topic,
            clear_sample_data,
            update_note,
            attachments::pick_and_save_attachment,
            attachments::read_attachment_preview,
            attachments::download_attachment,
            add_task,
            toggle_task,
            delete_task,
            mark_topic_read,
            search_memory,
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
            discovery::discover_environment,
            discovery::connect_discovered_tool,
            discovery::disconnect_discovered_tool,
            discovery::import_granola_now,
            discovery::github_create_repo_and_attach,
            cloud::cloud_status,
            cloud::cloud_register,
            cloud::cloud_login,
            cloud::cloud_logout,
            cloud::cloud_sync_now,
            passwords::list_passwords,
            passwords::save_password,
            passwords::reveal_password,
            passwords::copy_password,
            passwords::delete_password,
            passwords::set_password_agent_access,
            passwords::preview_password_import,
            passwords::pick_and_import_passwords,
            passwords::open_apple_passwords_app,
            list_secrets,
            set_secret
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
        use super::{verify_git_destination, Command, SyncEngine};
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
        assert!(verify_git_destination(root.path(), selected).is_err());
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
        verify_git_destination(root.path(), selected).unwrap();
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
