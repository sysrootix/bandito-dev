use serde::Serialize;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tauri::Emitter;

type Result<T> = std::result::Result<T, String>;

const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://github.com/sysrootix/bandito-dev/releases/download/";
const ALLOWED_PATH_PREFIX: &str = "/sysrootix/bandito-dev/releases/download/";
const PROGRESS_EVENT_NAME: &str = "app-update-progress";

#[derive(Debug, Clone, Serialize)]
struct UpdateProgressEvent {
    stage: &'static str,
    percent: u8,
}

fn emit_progress(app: &tauri::AppHandle, stage: &'static str, percent: u8) {
    let _ = app.emit(PROGRESS_EVENT_NAME, UpdateProgressEvent { stage, percent });
}

pub(crate) fn validate_update_url(raw: &str) -> Result<tauri::Url> {
    if raw.is_empty()
        || raw.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        || !raw.starts_with(ALLOWED_DOWNLOAD_PREFIX)
    {
        return Err("Недопустимый адрес загрузки обновления.".to_owned());
    }

    if raw.contains("..")
        || raw.contains('\\')
        || raw.contains('?')
        || raw.contains('#')
        || raw.contains('%')
    {
        return Err("Недопустимый адрес загрузки обновления.".to_owned());
    }

    let url = tauri::Url::parse(raw)
        .map_err(|_| "Недопустимый адрес загрузки обновления.".to_owned())?;

    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Недопустимый адрес загрузки обновления.".to_owned());
    }

    let tail = url
        .path()
        .strip_prefix(ALLOWED_PATH_PREFIX)
        .ok_or_else(|| "Недопустимый адрес загрузки обновления.".to_owned())?;

    let mut segments = tail.split('/');
    let tag = segments.next().unwrap_or_default();
    let filename = segments.next().unwrap_or_default();
    if tag.is_empty()
        || filename.is_empty()
        || segments.next().is_some()
        || tag == "."
        || tag == ".."
        || filename == "."
        || filename == ".."
        || !filename.to_ascii_lowercase().ends_with(".dmg")
    {
        return Err("Ожидался установщик формата .dmg из релизов Bandito.".to_owned());
    }

    Ok(url)
}

pub(crate) fn find_enclosing_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let mut current = exe_path.parent();
    while let Some(dir) = current {
        if dir
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

#[cfg(target_os = "macos")]
struct MountGuard {
    mount_point: PathBuf,
}

#[cfg(target_os = "macos")]
impl Drop for MountGuard {
    fn drop(&mut self) {
        let _ = std::process::Command::new("hdiutil")
            .arg("detach")
            .arg(&self.mount_point)
            .args(["-force", "-quiet"])
            .status();
    }
}

#[cfg(target_os = "macos")]
fn locate_app_bundle_in_mount(mount_dir: &Path) -> Result<PathBuf> {
    let preferred = mount_dir.join("Bandito.app");
    if preferred.is_dir() && preferred.join("Contents").join("Info.plist").is_file() {
        return Ok(preferred);
    }

    let entries = std::fs::read_dir(mount_dir)
        .map_err(|_| "Не удалось прочитать содержимое образа обновления.".to_owned())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            && path.join("Contents").join("Info.plist").is_file()
        {
            return Ok(path);
        }
    }

    Err("В образе обновления не найдено приложение Bandito.app.".to_owned())
}

#[cfg(target_os = "macos")]
fn resolve_target_app_path() -> Result<PathBuf> {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(bundle) = find_enclosing_app_bundle(&exe_path) {
            return Ok(bundle);
        }
    }
    let home = dirs::home_dir()
        .ok_or_else(|| "Не удалось определить домашнюю папку для установки.".to_owned())?;
    let apps_dir = home.join("Applications");
    std::fs::create_dir_all(&apps_dir)
        .map_err(|_| "Не удалось подготовить папку ~/Applications.".to_owned())?;
    Ok(apps_dir.join("Bandito.app"))
}

#[cfg(target_os = "macos")]
fn install_dmg_macos(dmg_path: &Path) -> Result<PathBuf> {
    use std::process::Command;

    let mount_dir = tempfile::Builder::new()
        .prefix("bandito-mount-")
        .tempdir()
        .map_err(|_| "Не удалось создать временную папку для монтирования.".to_owned())?;

    let attach = Command::new("hdiutil")
        .arg("attach")
        .arg(dmg_path)
        .args(["-nobrowse", "-readonly", "-quiet", "-mountpoint"])
        .arg(mount_dir.path())
        .output()
        .map_err(|_| "Не удалось запустить hdiutil для открытия образа.".to_owned())?;

    if !attach.status.success() {
        return Err("Не удалось смонтировать образ обновления (.dmg).".to_owned());
    }

    // Declared after `mount_dir` so `MountGuard::drop` detaches before `TempDir` removes the folder.
    let _mount_guard = MountGuard {
        mount_point: mount_dir.path().to_path_buf(),
    };

    let src_app = locate_app_bundle_in_mount(mount_dir.path())?;
    let target_app = resolve_target_app_path()?;
    let parent_dir = target_app
        .parent()
        .ok_or_else(|| "Не удалось определить папку установки приложения.".to_owned())?;

    let bundle_name = target_app
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Bandito.app");
    let staging_app = parent_dir.join(format!(".{bundle_name}.updating"));
    let backup_app = parent_dir.join(format!(".{bundle_name}.backup"));

    if staging_app.exists() {
        let _ = std::fs::remove_dir_all(&staging_app);
    }
    if backup_app.exists() {
        let _ = std::fs::remove_dir_all(&backup_app);
    }

    let ditto = Command::new("ditto")
        .arg(&src_app)
        .arg(&staging_app)
        .output()
        .map_err(|_| "Не удалось скопировать новую версию приложения.".to_owned())?;

    if !ditto.status.success() {
        let _ = std::fs::remove_dir_all(&staging_app);
        return Err(
            "Не удалось записать новую версию приложения. Проверьте права доступа к папке установки."
                .to_owned(),
        );
    }

    let _ = Command::new("xattr")
        .args(["-cr"])
        .arg(&staging_app)
        .status();

    let had_existing = target_app.exists();
    if had_existing {
        if let Err(err) = std::fs::rename(&target_app, &backup_app) {
            let _ = std::fs::remove_dir_all(&staging_app);
            return Err(format!("Не удалось заменить текущую версию приложения: {err}"));
        }
    }

    if let Err(err) = std::fs::rename(&staging_app, &target_app) {
        if had_existing && backup_app.exists() {
            let _ = std::fs::rename(&backup_app, &target_app);
        }
        let _ = std::fs::remove_dir_all(&staging_app);
        return Err(format!("Не удалось активировать новую версию приложения: {err}"));
    }

    if backup_app.exists() {
        let _ = std::fs::remove_dir_all(&backup_app);
    }

    Ok(target_app)
}

#[cfg(target_os = "macos")]
fn spawn_relaunch(target_app: &Path) -> Result<()> {
    use std::process::{Command, Stdio};

    let target_str = target_app
        .to_str()
        .ok_or_else(|| "Некорректный путь к установленному приложению.".to_owned())?;

    Command::new("sh")
        .args(["-c", "sleep 0.6 && open -n \"$1\"", "_", target_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Обновление установлено, но не удалось перезапустить приложение.".to_owned())?;

    Ok(())
}

#[tauri::command]
pub async fn install_app_update(app: tauri::AppHandle, download_url: String) -> Result<()> {
    let url = validate_update_url(&download_url)?;

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, url);
        return Err("Автоматическое обновление поддерживается только на macOS.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        emit_progress(&app, "downloading", 0);

        let client = reqwest::Client::builder()
            .user_agent("Bandito")
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|_| "Не удалось подготовить загрузку обновления.".to_owned())?;

        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|_| "Не удалось скачать обновление. Проверьте подключение к сети.".to_owned())?;

        if !response.status().is_success() {
            return Err(format!(
                "Сервер вернул ошибку при загрузке обновления (код {}).",
                response.status().as_u16()
            ));
        }

        let total_bytes = response.content_length();
        let mut temp_file = tempfile::Builder::new()
            .prefix("bandito-update-")
            .suffix(".dmg")
            .tempfile()
            .map_err(|_| "Не удалось создать временный файл для загрузки.".to_owned())?;

        let mut downloaded: u64 = 0;
        let mut last_percent: u8 = 0;
        let mut last_emit = Instant::now();

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Загрузка обновления прервалась. Попробуйте ещё раз.".to_owned())?
        {
            temp_file
                .write_all(&chunk)
                .map_err(|_| "Не удалось сохранить загруженные данные на диск.".to_owned())?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);

            let percent = match total_bytes {
                Some(total) if total > 0 => ((downloaded.saturating_mul(100)) / total).min(100) as u8,
                _ => ((downloaded / (512 * 1024)).min(95)) as u8,
            };

            if percent != last_percent
                && (percent == 100 || last_emit.elapsed() >= Duration::from_millis(80))
            {
                last_percent = percent;
                last_emit = Instant::now();
                emit_progress(&app, "downloading", percent);
            }
        }

        temp_file
            .flush()
            .map_err(|_| "Не удалось завершить запись файла обновления.".to_owned())?;

        if last_percent < 100 {
            emit_progress(&app, "downloading", 100);
        }

        let dmg_temp_path = temp_file.into_temp_path();
        emit_progress(&app, "installing", 100);

        let target_app = tauri::async_runtime::spawn_blocking(move || {
            let result = install_dmg_macos(&dmg_temp_path);
            drop(dmg_temp_path);
            result
        })
        .await
        .map_err(|_| "Не удалось завершить установку обновления.".to_owned())??;

        emit_progress(&app, "restarting", 100);
        spawn_relaunch(&target_app)?;

        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            app_handle.exit(0);
        });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{find_enclosing_app_bundle, validate_update_url};
    use std::path::{Path, PathBuf};

    #[test]
    fn accepts_valid_bandito_release_dmg_urls() {
        for url in [
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.0-beta.1/Bandito_1.2.0-beta.1_universal.dmg",
        ] {
            assert!(validate_update_url(url).is_ok(), "should accept {url}");
        }
    }

    #[test]
    fn rejects_invalid_or_unsafe_update_urls() {
        for url in [
            "",
            "http://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg",
            "https://github.com/other/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg",
            "https://github.com/sysrootix/other-repo/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg",
            "https://github.com/sysrootix/bandito-dev/releases/download/../../evil/repo/Bandito.dmg",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/%2e%2e/Bandito.dmg",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg?redirect=https://evil.com",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg#frag",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito.zip",
            "https://github.com/sysrootix/bandito-dev/releases/download/",
            "https://user:pass@github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito.dmg",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/sub/Bandito.dmg",
        ] {
            assert!(validate_update_url(url).is_err(), "should reject {url}");
        }
    }

    #[test]
    fn finds_enclosing_macos_app_bundle() {
        assert_eq!(
            find_enclosing_app_bundle(Path::new(
                "/Applications/Bandito.app/Contents/MacOS/bandito-desktop"
            )),
            Some(PathBuf::from("/Applications/Bandito.app"))
        );
        assert_eq!(
            find_enclosing_app_bundle(Path::new(
                "/Users/demo/Applications/Bandito.app/Contents/MacOS/Bandito"
            )),
            Some(PathBuf::from("/Users/demo/Applications/Bandito.app"))
        );
        assert_eq!(
            find_enclosing_app_bundle(Path::new(
                "/Users/demo/code/bandito/target/debug/bandito-desktop"
            )),
            None
        );
    }
}
