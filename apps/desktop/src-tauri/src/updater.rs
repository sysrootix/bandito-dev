use crate::UpdateReleaseAsset;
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

fn asset_rank(name: &str, os: &str, arch: &str) -> Option<u8> {
    let lower = name.to_ascii_lowercase();
    match os {
        "macos" => {
            if !lower.ends_with(".dmg") {
                return None;
            }
            let arch_match = match arch {
                "aarch64" => lower.contains("aarch64") || lower.contains("arm64"),
                "x86_64" => lower.contains("x64") || lower.contains("x86_64"),
                _ => false,
            };
            if arch_match {
                Some(0)
            } else if lower.contains("universal") {
                Some(1)
            } else {
                Some(2)
            }
        }
        "windows" => {
            if lower.ends_with("-setup.exe") {
                Some(0)
            } else if lower.ends_with(".exe") {
                Some(1)
            } else if lower.ends_with(".msi") {
                Some(2)
            } else {
                None
            }
        }
        "linux" => {
            if lower.ends_with(".appimage") {
                Some(0)
            } else if lower.ends_with(".deb") {
                Some(1)
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
pub(crate) fn select_asset_for_platform<'a>(
    assets: &'a [UpdateReleaseAsset],
    os: &str,
    arch: &str,
) -> Option<&'a UpdateReleaseAsset> {
    assets
        .iter()
        .filter_map(|asset| asset_rank(&asset.name, os, arch).map(|rank| (rank, asset)))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, asset)| asset)
}

pub(crate) fn prioritize_assets_for_current_platform(assets: &mut [UpdateReleaseAsset]) {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    assets.sort_by_key(|asset| asset_rank(&asset.name, os, arch).unwrap_or(u8::MAX));
}

pub(crate) fn validate_update_url(raw: &str) -> Result<tauri::Url> {
    validate_update_url_for_os(raw, std::env::consts::OS)
}

pub(crate) fn validate_update_url_for_os(raw: &str, os: &str) -> Result<tauri::Url> {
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
    {
        return Err("Недопустимый адрес загрузки обновления.".to_owned());
    }

    let lower = filename.to_ascii_lowercase();
    let valid_ext = match os {
        "macos" => lower.ends_with(".dmg"),
        "windows" => lower.ends_with(".exe") || lower.ends_with(".msi"),
        "linux" => lower.ends_with(".appimage") || lower.ends_with(".deb"),
        _ => false,
    };
    if !valid_ext {
        let msg = match os {
            "macos" => "Ожидался установщик формата .dmg из релизов Bandito.",
            "windows" => "Ожидался установщик формата .exe или .msi из релизов Bandito.",
            "linux" => "Ожидался пакет формата .AppImage или .deb из релизов Bandito.",
            _ => "Автоматическое обновление не поддерживается на этой системе.",
        };
        return Err(msg.to_owned());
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

async fn download_update_to_writer<W: Write>(
    app: &tauri::AppHandle,
    url: tauri::Url,
    writer: &mut W,
) -> Result<()> {
    emit_progress(app, "downloading", 0);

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
    let mut downloaded: u64 = 0;
    let mut last_percent: u8 = 0;
    let mut last_emit = Instant::now();

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Загрузка обновления прервалась. Попробуйте ещё раз.".to_owned())?
    {
        writer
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
            emit_progress(app, "downloading", percent);
        }
    }

    writer
        .flush()
        .map_err(|_| "Не удалось завершить запись файла обновления.".to_owned())?;

    if last_percent < 100 {
        emit_progress(app, "downloading", 100);
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn replace_appimage(downloaded_path: &Path, target_appimage: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let parent = target_appimage
        .parent()
        .ok_or_else(|| "Не удалось определить папку текущего AppImage.".to_owned())?;
    let file_name = target_appimage
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Bandito.AppImage");
    let staging = parent.join(format!(".{file_name}.updating"));
    if staging.exists() {
        let _ = std::fs::remove_file(&staging);
    }
    std::fs::copy(downloaded_path, &staging)
        .map_err(|_| "Не удалось подготовить новый файл AppImage.".to_owned())?;
    std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755))
        .map_err(|_| "Не удалось выставить права запуска на AppImage.".to_owned())?;
    std::fs::rename(&staging, target_appimage).map_err(|err| {
        let _ = std::fs::remove_file(&staging);
        format!("Не удалось заменить текущий AppImage: {err}")
    })?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn spawn_relaunch_appimage(appimage_path: &Path) -> Result<()> {
    use std::process::{Command, Stdio};

    let target_str = appimage_path
        .to_str()
        .ok_or_else(|| "Некорректный путь к AppImage.".to_owned())?;
    Command::new("sh")
        .args(["-c", "sleep 0.6 && \"$1\" >/dev/null 2>&1 &", "_", target_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Обновление установлено, но не удалось перезапустить приложение.".to_owned())?;
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn build_windows_silent_update_script(installer_path: &Path, exe_path: &Path) -> String {
    let installer_str = installer_path.to_string_lossy().replace('"', "");
    let exe_str = exe_path.to_string_lossy().replace('"', "");
    let exe_name = exe_str
        .rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("Bandito.exe");
    format!(
        "@echo off\r\n\
         setlocal\r\n\
         set /a WAIT=0\r\n\
         :wait_exit\r\n\
         tasklist /FI \"IMAGENAME eq {exe_name}\" 2>nul | find /I \"{exe_name}\" >nul\r\n\
         if errorlevel 1 goto run_installer\r\n\
         if %WAIT% GEQ 15 goto run_installer\r\n\
         set /a WAIT+=1\r\n\
         ping -n 2 127.0.0.1 >nul\r\n\
         goto wait_exit\r\n\
         :run_installer\r\n\
         \"{installer_str}\" /S\r\n\
         ping -n 2 127.0.0.1 >nul\r\n\
         start \"\" \"{exe_str}\"\r\n\
         del /f /q \"{installer_str}\" >nul 2>&1\r\n\
         del /f /q \"%~f0\" >nul 2>&1\r\n"
    )
}

#[tauri::command]
pub async fn install_app_update(app: tauri::AppHandle, download_url: String) -> Result<()> {
    let url = validate_update_url(&download_url)?;

    #[cfg(target_os = "macos")]
    {
        let mut temp_file = tempfile::Builder::new()
            .prefix("bandito-update-")
            .suffix(".dmg")
            .tempfile()
            .map_err(|_| "Не удалось создать временный файл для загрузки.".to_owned())?;

        download_update_to_writer(&app, url, &mut temp_file).await?;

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

    #[cfg(target_os = "windows")]
    {
        let filename = url
            .path_segments()
            .and_then(|mut s| s.next_back())
            .unwrap_or("Bandito-setup.exe")
            .to_owned();
        let installer_path = std::env::temp_dir().join(format!("bandito-update-{filename}"));
        let mut file = std::fs::File::create(&installer_path)
            .map_err(|_| "Не удалось создать временный файл для установщика.".to_owned())?;

        download_update_to_writer(&app, url, &mut file).await?;
        drop(file);

        emit_progress(&app, "installing", 100);
        let lower = filename.to_ascii_lowercase();
        let current_exe = std::env::current_exe().ok();

        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if lower.ends_with(".msi") {
            let mut c = std::process::Command::new("msiexec");
            c.args(["/i"])
                .arg(&installer_path)
                .arg("/passive")
                .creation_flags(CREATE_NO_WINDOW);
            c.spawn()
                .map_err(|_| "Не удалось запустить установщик обновления.".to_owned())?;
        } else if let Some(exe_path) = current_exe {
            // Silent NSIS upgrade (/S) + automatic relaunch without showing any wizard or console window.
            let script_path = std::env::temp_dir().join("bandito-silent-update.cmd");
            let script = build_windows_silent_update_script(&installer_path, &exe_path);
            std::fs::write(&script_path, script)
                .map_err(|_| "Не удалось подготовить тихое обновление.".to_owned())?;
            std::process::Command::new("cmd.exe")
                .args(["/C"])
                .arg(&script_path)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|_| "Не удалось запустить тихое обновление.".to_owned())?;
        } else {
            let mut c = std::process::Command::new(&installer_path);
            c.arg("/S").creation_flags(CREATE_NO_WINDOW);
            c.spawn()
                .map_err(|_| "Не удалось запустить установщик обновления.".to_owned())?;
        }

        emit_progress(&app, "restarting", 100);
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            app_handle.exit(0);
        });

        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        let filename = url
            .path_segments()
            .and_then(|mut s| s.next_back())
            .unwrap_or("Bandito.AppImage")
            .to_owned();
        let is_appimage_asset = filename.to_ascii_lowercase().ends_with(".appimage");
        if let Some(current_appimage) = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty() && is_appimage_asset)
        {
            let mut temp_file = tempfile::Builder::new()
                .prefix("bandito-update-")
                .suffix(".AppImage")
                .tempfile()
                .map_err(|_| "Не удалось создать временный файл для загрузки.".to_owned())?;

            download_update_to_writer(&app, url, &mut temp_file).await?;
            let temp_path = temp_file.into_temp_path();
            emit_progress(&app, "installing", 100);

            let target = current_appimage.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let result = replace_appimage(&temp_path, &target);
                drop(temp_path);
                result
            })
            .await
            .map_err(|_| "Не удалось завершить установку обновления.".to_owned())??;

            emit_progress(&app, "restarting", 100);
            spawn_relaunch_appimage(&current_appimage)?;

            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                app_handle.exit(0);
            });

            return Ok(());
        }

        let download_dir = dirs::download_dir().unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&download_dir);
        let dest_path = download_dir.join(&filename);
        let mut file = std::fs::File::create(&dest_path)
            .map_err(|_| "Не удалось сохранить пакет обновления.".to_owned())?;

        download_update_to_writer(&app, url, &mut file).await?;
        drop(file);

        if is_appimage_asset {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest_path, std::fs::Permissions::from_mode(0o755));
        }

        emit_progress(&app, "installing", 100);
        let open_target = dest_path
            .parent()
            .unwrap_or(&dest_path)
            .to_path_buf();
        let _ = std::process::Command::new("xdg-open")
            .arg(&open_target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();

        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (app, url);
        Err("Автоматическое обновление не поддерживается на этой системе.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        find_enclosing_app_bundle, select_asset_for_platform, validate_update_url,
        validate_update_url_for_os,
    };
    use crate::UpdateReleaseAsset;
    use std::path::{Path, PathBuf};

    #[test]
    fn accepts_valid_bandito_release_urls_for_each_os() {
        for url in [
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.0-beta.1/Bandito_1.2.0-beta.1_universal.dmg",
        ] {
            assert!(
                validate_update_url_for_os(url, "macos").is_ok(),
                "should accept {url}"
            );
        }
        for url in [
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64-setup.exe",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64_en-US.msi",
        ] {
            assert!(
                validate_update_url_for_os(url, "windows").is_ok(),
                "should accept {url}"
            );
            assert!(
                validate_update_url_for_os(url, "macos").is_err(),
                "macos should reject {url}"
            );
        }
        for url in [
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.AppImage",
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.deb",
        ] {
            assert!(
                validate_update_url_for_os(url, "linux").is_ok(),
                "should accept {url}"
            );
            assert!(
                validate_update_url_for_os(url, "windows").is_err(),
                "windows should reject {url}"
            );
        }
        if cfg!(target_os = "macos") {
            assert!(validate_update_url(
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.3/Bandito_1.1.3_aarch64.dmg"
            )
            .is_ok());
        }
    }

    #[test]
    fn selects_preferred_release_asset_per_platform() {
        let asset = |name: &str| UpdateReleaseAsset {
            name: name.to_owned(),
            browser_download_url: format!(
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/{name}"
            ),
            size: Some(100),
        };
        let assets = vec![
            asset("Bandito_1.2.2_amd64.deb"),
            asset("Bandito_1.2.2_x64_en-US.msi"),
            asset("Bandito_1.2.2_aarch64.dmg"),
            asset("Bandito_1.2.2_x64-setup.exe"),
            asset("Bandito_1.2.2_amd64.AppImage"),
        ];
        assert_eq!(
            select_asset_for_platform(&assets, "macos", "aarch64")
                .unwrap()
                .name,
            "Bandito_1.2.2_aarch64.dmg"
        );
        assert_eq!(
            select_asset_for_platform(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "Bandito_1.2.2_x64-setup.exe"
        );
        assert_eq!(
            select_asset_for_platform(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "Bandito_1.2.2_amd64.AppImage"
        );
        let linux_deb_only = vec![asset("Bandito_1.2.2_amd64.deb")];
        assert_eq!(
            select_asset_for_platform(&linux_deb_only, "linux", "x86_64")
                .unwrap()
                .name,
            "Bandito_1.2.2_amd64.deb"
        );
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

    #[test]
    fn windows_silent_update_script_waits_for_process_exit() {
        let script = super::build_windows_silent_update_script(
            Path::new("C:\\Temp\\bandito-update-Bandito_1.2.6_x64-setup.exe"),
            Path::new("C:\\Program Files\\Bandito\\Bandito.exe"),
        );
        assert!(script.contains(
            "tasklist /FI \"IMAGENAME eq Bandito.exe\" 2>nul | find /I \"Bandito.exe\" >nul"
        ));
        assert!(script.contains("if %WAIT% GEQ 15 goto run_installer"));
        assert!(script.contains("\"C:\\Temp\\bandito-update-Bandito_1.2.6_x64-setup.exe\" /S"));
        assert!(script.contains("start \"\" \"C:\\Program Files\\Bandito\\Bandito.exe\""));
    }
}
