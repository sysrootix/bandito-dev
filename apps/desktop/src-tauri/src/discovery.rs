use super::{sync_vault, with_services, Result, Shared};
use kora_core::model::SyncStatus;
use kora_discover::{DiscoveryEnv, DiscoveryReport, GranolaImportReport};
use std::{
    io::{Read, Seek},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};
use tauri::State;
use wait_timeout::ChildExt;

pub(super) fn executable(name: &str) -> Option<PathBuf> {
    which::which(name).ok().or_else(|| {
        let home = dirs::home_dir()?;
        [
            home.join(".local/bin"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
        ]
        .into_iter()
        .find_map(|dir| which::which(dir.join(name)).ok())
    })
}

fn kora_binary() -> Option<PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .map(|path| path.with_file_name("kora"));
    let home = dirs::home_dir();
    [
        sibling,
        home.as_ref().map(|h| h.join("code/kora/target/debug/kora")),
        home.as_ref()
            .map(|h| h.join("code/kora/target/release/kora")),
    ]
    .into_iter()
    .flatten()
    .find_map(|path| which::which(path).ok())
    .or_else(|| executable("kora"))
}

// Discovery returns repo names without visibility. Keep the one-click destination
// picker private, including a fresh visibility check before the first push.
fn github_query(args: &[&str]) -> Option<String> {
    let mut stdout = tempfile::tempfile().ok()?;
    let mut child = Command::new(executable("gh")?)
        .args(args)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(stdout.try_clone().ok()?)
        .spawn()
        .ok()?;
    if !matches!(child.wait_timeout(Duration::from_secs(4)), Ok(Some(status)) if status.success()) {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    stdout.rewind().ok()?;
    let mut response = String::new();
    stdout.take(65536).read_to_string(&mut response).ok()?;
    Some(response)
}

pub(super) fn verify_private_repo(url: &str) -> Result<()> {
    let slug = url
        .strip_prefix("https://github.com/")
        .map(|slug| slug.strip_suffix(".git").unwrap_or(slug))
        .filter(|slug| {
            slug.split_once('/').is_some_and(|(owner, repo)| {
                [owner, repo].into_iter().all(|part| {
                    !part.is_empty()
                        && !part.starts_with('-')
                        && part != "."
                        && part != ".."
                        && part
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                })
            })
        })
        .ok_or("Проверьте адрес репозитория GitHub.")?;
    let visibility = github_query(&[
        "repo",
        "view",
        slug,
        "--json",
        "visibility",
        "--jq",
        ".visibility",
    ]);
    if visibility.is_some_and(|v| v.trim() == "PRIVATE") {
        return Ok(());
    }
    Err("Не удалось подтвердить, что репозиторий приватный. Проверьте доступ на GitHub.".into())
}

#[tauri::command]
pub(super) async fn discover_environment() -> Result<DiscoveryReport> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut report = DiscoveryEnv::system().discover_all("bandito");
        if report.github.authenticated {
            let private = github_query(&[
                "repo",
                "list",
                "--limit",
                "15",
                "--visibility",
                "private",
                "--json",
                "nameWithOwner",
                "--jq",
                ".[].nameWithOwner",
            ]);
            report.github.repos = private
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect();
        }
        report
    })
    .await
    .map_err(|_| "Не удалось проверить приложения на этом Mac.".into())
}

#[tauri::command]
pub(super) async fn connect_discovered_tool(
    state: State<'_, Shared>,
    tool_id: String,
    allowed_topics: Vec<String>,
) -> Result<String> {
    with_services(state, move |s| {
        let binary =
            kora_binary().ok_or("Для подключения установите команду kora и повторите попытку.")?;
        let topics = s
            .vault
            .list_topics()
            .map_err(|_| "Не удалось проверить темы.")?;
        if !allowed_topics
            .iter()
            .all(|id| topics.iter().any(|t| &t.id == id && !t.private_by_default))
        {
            return Err("Выберите доступные темы из списка.".into());
        }
        DiscoveryEnv::system()
            .connect_tool(
                &tool_id,
                binary.to_str().ok_or("Не удалось открыть kora.")?,
                s.vault.root(),
                &allowed_topics,
            )
            .map_err(|_| {
                "Не удалось изменить настройки приложения. Проверьте доступ к его файлам.".into()
            })
    })
    .await
}

#[tauri::command]
pub(super) async fn disconnect_discovered_tool(
    state: State<'_, Shared>,
    tool_id: String,
) -> Result<String> {
    with_services(state, move |_| {
        DiscoveryEnv::system()
            .disconnect_tool(&tool_id)
            .map_err(|_| {
                "Не удалось отключить приложение. Проверьте доступ к его настройкам.".into()
            })
    })
    .await
}

#[tauri::command]
pub(super) async fn import_granola_now(
    state: State<'_, Shared>,
    custom_dir: Option<String>,
) -> Result<GranolaImportReport> {
    with_services(state, move |s| {
        let env = DiscoveryEnv::system();
        let dir = custom_dir
            .filter(|p| !p.trim().is_empty())
            .map(|p| {
                p.strip_prefix("~/")
                    .map(|relative| env.home_dir.join(relative))
                    .unwrap_or_else(|| PathBuf::from(p))
            })
            .or_else(|| {
                ["brain/00-inbox/granola", "Documents/Granola"]
                    .iter()
                    .filter(|_| !env.home_dir.as_os_str().is_empty())
                    .map(|p| env.home_dir.join(p))
                    .find(|p| p.is_dir())
            })
            .ok_or("Укажите папку с экспортом созвонов из Granola.")?;
        env.import_granola_from_dir(&dir, &s.vault, 12)
            .map_err(|_| {
                "Не удалось импортировать созвоны. Проверьте папку с файлами Markdown.".into()
            })
    })
    .await
}

#[tauri::command]
pub(super) async fn github_create_repo_and_attach(
    state: State<'_, Shared>,
    repo_name: String,
) -> Result<SyncStatus> {
    with_services(state, move |s| {
        let url = kora_discover::github_create_private_repo(repo_name.trim())
            .map_err(|_| "Проверьте имя, доступ к GitHub и список репозиториев перед повтором.")?;
        sync_vault(s, Some(&url)).map_err(|_| {
            "Репозиторий создан. Для повторной отправки выберите его в списке существующих.".into()
        })
    })
    .await
}
