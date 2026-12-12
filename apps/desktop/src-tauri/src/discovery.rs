use super::{sync_vault, with_services, Result, Shared};
use bandito_core::model::SyncStatus;
use bandito_discover::{DiscoveryEnv, DiscoveryReport, GranolaImportReport};
use std::{
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use tauri::State;
use wait_timeout::ChildExt;

pub(super) fn executable(name: &str) -> Option<PathBuf> {
    which::which(name).ok().or_else(|| {
        let mut dirs = Vec::new();
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".cargo/bin"));
            if cfg!(unix) {
                dirs.push(home.join(".npm-global/bin"));
            }
        }
        if cfg!(target_os = "macos") {
            dirs.push("/opt/homebrew/bin".into());
            dirs.push("/usr/local/bin".into());
        } else if cfg!(target_os = "linux") {
            dirs.push("/usr/local/bin".into());
        } else if cfg!(target_os = "windows") {
            if let Some(config) = dirs::config_dir() {
                dirs.push(config.join("npm"));
            }
        }
        dirs.into_iter()
            .find_map(|dir| which::which(dir.join(name)).ok())
    })
}

fn bandito_binary() -> Option<PathBuf> {
    let name = format!("bandito{}", std::env::consts::EXE_SUFFIX);
    let desktop = std::env::current_exe().ok()?.canonicalize().ok()?;
    let mut candidates = vec![desktop.with_file_name(&name)];
    if cfg!(debug_assertions) {
        if let Some(workspace) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3) {
            candidates.push(workspace.join("target/debug").join(&name));
            candidates.push(workspace.join("target/release").join(&name));
        }
    }
    candidates.extend(executable(&name));
    candidates
        .into_iter()
        .find_map(|path| {
            let path = which::which(path).ok()?;
            if desktop == path.canonicalize().ok()? {
                return None;
            }
            let help = command_stdout(Command::new(&path).arg("--help"))?;
            (help.contains("Manage your local Bandito memory vault") && help.contains("--vault"))
                .then_some(path)
        })
        // Fallback to the desktop binary itself, which serves built-in `mcp` mode.
        .or_else(|| {
            let exe = std::env::current_exe().ok()?;
            Some(exe)
        })
}

// Discovery returns repo names without visibility. Keep the one-click destination
// picker private, including a fresh visibility check before the first push.
fn github_query(args: &[&str]) -> Option<String> {
    command_stdout(
        Command::new(executable("gh")?)
            .args(args)
            .env("GH_HOST", "github.com")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1"),
    )
}

fn command_stdout(command: &mut Command) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut stdout = tempfile::tempfile().ok()?;
    let mut child = command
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
        let binary = bandito_binary();
        let env = DiscoveryEnv::system().with_memory_cli(binary.as_deref());
        if env
            .refresh_mcp_configs(binary.as_deref().and_then(Path::to_str))
            .is_err()
        {
            eprintln!("Не удалось обновить одно или несколько подключений MCP.");
        }
        let mut report = env.discover_all("bandito");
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
    .map_err(|_| "Не удалось проверить приложения на этом компьютере.".into())
}

#[tauri::command]
pub(super) async fn connect_discovered_tool(
    state: State<'_, Shared>,
    tool_id: String,
) -> Result<String> {
    with_services(state, move |s| {
        let binary = bandito_binary()
            .ok_or("Для подключения установите команду bandito и повторите попытку.")?;
        DiscoveryEnv::system()
            .connect_agent(
                &tool_id,
                binary.to_str().ok_or("Не удалось открыть bandito.")?,
                s.vault.root(),
            )
            .map_err(|_| {
                "Не удалось изменить настройки приложения. Проверьте доступ к его файлам.".into()
            })
    })
    .await
}

#[tauri::command]
pub(super) async fn set_memory_instruction(
    state: State<'_, Shared>,
    tool_id: String,
    enabled: bool,
) -> Result<()> {
    with_services(state, move |_| {
        DiscoveryEnv::system()
            .set_memory_instruction(&tool_id, enabled)
            .map_err(|_| {
                "Не удалось сохранить подсказку. Проверьте файл инструкций помощника.".into()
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
            .with_memory_cli(bandito_binary().as_deref())
            .disconnect_agent(&tool_id)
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

#[derive(serde::Serialize)]
pub(super) struct CreatedBackup {
    remote_url: String,
    status: Option<SyncStatus>,
    sync_error: Option<String>,
}

#[tauri::command]
pub(super) async fn github_create_repo_and_attach(
    state: State<'_, Shared>,
    repo_name: String,
) -> Result<CreatedBackup> {
    with_services(state, move |s| create_backup(s, &repo_name)).await
}

fn create_backup(s: &super::Services, repo_name: &str) -> Result<CreatedBackup> {
    let url = bandito_discover::github_create_private_repo(repo_name.trim())
        .map_err(|_| "Проверьте имя, доступ к GitHub и список репозиториев перед повтором.")?;
    let (status, sync_error) = match sync_vault(s, Some(&url)) {
        Ok(status) => (Some(status), None),
        Err(error) => (None, Some(error)),
    };
    Ok(CreatedBackup {
        remote_url: url,
        status,
        sync_error,
    })
}

#[cfg(all(test, unix))]
mod backup_tests;
