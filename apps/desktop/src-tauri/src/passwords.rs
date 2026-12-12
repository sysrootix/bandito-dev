use super::{authenticate, with_services, Result, Services, Shared};
use bandito_secrets::{
    PasswordBulkAction, PasswordDetails, PasswordSummary, SavePasswordInput, SecretVault, TotpCodes,
};
use serde::Serialize;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use tauri::State;
use tauri_plugin_clipboard_manager::ClipboardExt;

mod brain;
mod import;

fn authorize(s: &Services, verify: fn() -> Result<()>) -> Result<()> {
    if s.vault
        .load_settings()
        .map_err(|_| "Не удалось прочитать настройки Touch ID.")?
        .touch_id_secrets
    {
        verify()?;
    }
    Ok(())
}

#[tauri::command]
pub(super) async fn list_passwords(state: State<'_, Shared>) -> Result<Vec<PasswordSummary>> {
    with_services(state, |s| {
        s.secrets()?
            .list_passwords()
            .map_err(|_| "Не удалось прочитать список паролей.".into())
    })
    .await
}

#[tauri::command]
pub(super) async fn save_password(
    state: State<'_, Shared>,
    input: SavePasswordInput,
) -> Result<PasswordSummary> {
    with_services(state, move |s| {
        authorize(s, authenticate)?;
        s.secrets()?
            .save_password(input)
            .map_err(|_| "Не удалось сохранить запись. Проверьте название, сайт и пароль.".into())
    })
    .await
}

fn reveal(s: &Services, id: &str, verify: fn() -> Result<()>) -> Result<PasswordDetails> {
    authorize(s, verify)?;
    s.secrets()?
        .reveal_password(id)
        .map_err(|_| "Не удалось открыть запись.".into())
}

#[tauri::command]
pub(super) async fn reveal_password(
    state: State<'_, Shared>,
    id: String,
) -> Result<PasswordDetails> {
    with_services(state, move |s| reveal(s, &id, authenticate)).await
}

#[tauri::command]
pub(super) async fn copy_password(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    id: String,
) -> Result<()> {
    with_services(state, move |s| {
        app.clipboard()
            .write_text(reveal(s, &id, authenticate)?.password)
            .map_err(|_| "Не удалось скопировать пароль.".into())
    })
    .await
}

#[tauri::command]
pub(super) async fn delete_password(state: State<'_, Shared>, id: String) -> Result<()> {
    with_services(state, move |s| {
        authorize(s, authenticate)?;
        s.secrets()?
            .delete_password(&id)
            .map_err(|_| "Не удалось удалить запись.".into())
    })
    .await
}

#[tauri::command]
pub(super) async fn set_password_agent_access(
    state: State<'_, Shared>,
    id: String,
    allow_agents: bool,
) -> Result<()> {
    with_services(state, move |s| {
        if allow_agents {
            authorize(s, authenticate)?;
        }
        s.secrets()?
            .set_password_agent_access(&id, allow_agents)
            .map_err(|_| "Не удалось изменить доступ.".into())
    })
    .await
}

fn totp(s: &Services, id: &str, verify: fn() -> Result<()>) -> Result<Option<TotpCodes>> {
    authorize(s, verify)?;
    s.secrets()?
        .password_totp(id)
        .map_err(|_| "Не удалось получить код 2FA.".into())
}

#[tauri::command]
pub(super) async fn get_password_totp(
    state: State<'_, Shared>,
    id: String,
) -> Result<Option<TotpCodes>> {
    with_services(state, move |s| totp(s, &id, authenticate)).await
}

#[tauri::command]
pub(super) async fn bulk_update_passwords(
    state: State<'_, Shared>,
    ids: Vec<String>,
    action: PasswordBulkAction,
) -> Result<()> {
    with_services(state, move |s| {
        if !ids.is_empty() && action != PasswordBulkAction::DenyAgents {
            authorize(s, authenticate)?;
        }
        s.secrets()?
            .bulk_update_passwords(&ids, action)
            .map_err(|_| "Не удалось обновить выбранные записи.".into())
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportReport {
    format_detected: &'static str,
    imported_count: usize,
    skipped_duplicates: usize,
    failed_rows: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    failed_files: Option<usize>,
}

fn read_export(path: &Path, hint: &str) -> Result<import::Parsed> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|_| "Не удалось открыть файл экспорта.")?;
    let metadata = file.metadata().map_err(|_| "Не удалось проверить файл.")?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err("Выберите файл размером до 64 МБ.".into());
    }
    let mut text = String::new();
    file.take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Выберите файл экспорта в кодировке UTF-8.")?;
    if text.len() as u64 > LIMIT {
        return Err("Файл превышает 64 МБ.".into());
    }
    let file_name = path.file_name().and_then(|v| v.to_str()).unwrap_or("");
    let hint = if hint.is_empty()
        && (file_name == ".env" || file_name.starts_with(".env.") || file_name.ends_with(".env"))
    {
        "env"
    } else {
        hint
    };
    import::parse(&text, hint)
}

fn import_parsed(
    store: &SecretVault,
    parsed: import::Parsed,
    preview: bool,
) -> Result<ImportReport> {
    let (imported_count, skipped_duplicates) = store
        .import_passwords(parsed.inputs, preview)
        .map_err(|_| "Не удалось обработать записи в сейфе.")?;
    Ok(ImportReport {
        format_detected: parsed.format,
        imported_count,
        skipped_duplicates,
        failed_rows: parsed.failed,
        failed_files: None,
    })
}

fn import_folder(store: &SecretVault, root: &Path, keys: bool) -> Result<ImportReport> {
    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    let mut folders = vec![(root.to_owned(), 0)];
    let mut parsed = import::Parsed {
        format: if keys { "Brain / .env" } else { "CSV / JSON" },
        inputs: Vec::new(),
        failed: 0,
    };
    let mut failed_files = 0;
    let mut visited = 0;
    let mut total_bytes = 0;
    while let Some((folder, depth)) = folders.pop() {
        let entries =
            std::fs::read_dir(folder).map_err(|_| "Не удалось прочитать папку экспорта.")?;
        for entry in entries {
            visited += 1;
            if visited > 10000 {
                return Err("В папке больше 10 000 объектов. Выберите меньшую папку.".into());
            }
            let entry = entry.map_err(|_| "Не удалось проверить содержимое папки.")?;
            let kind = entry
                .file_type()
                .map_err(|_| "Не удалось проверить тип файла.")?;
            let path = entry.path();
            if kind.is_dir() {
                if matches!(
                    path.file_name().and_then(|name| name.to_str()),
                    Some(".git" | "node_modules" | "target")
                ) || (keys && entry.file_name() == "dist")
                {
                    continue;
                }
                if !keys && depth >= 16 {
                    return Err("Слишком много уровней вложенности. Выберите подпапку.".into());
                }
                folders.push((path, depth + 1));
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let key_format = if keys {
                let Some(format) = brain::KeyFormat::detect(&path) else {
                    continue;
                };
                Some(format)
            } else {
                if !path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("csv") || ext.eq_ignore_ascii_case("json")
                    })
                {
                    continue;
                }
                None
            };
            let size = entry
                .metadata()
                .map_err(|_| "Не удалось проверить размер файла.")?
                .len();
            if keys && size > brain::MAX_KEY_BYTES {
                continue;
            }
            if size > MAX_BYTES {
                failed_files += 1;
                continue;
            }
            total_bytes += size;
            if total_bytes > MAX_BYTES {
                return Err(
                    "Общий размер экспортов превышает 64 МБ. Выберите меньшую папку.".into(),
                );
            }
            let result = match key_format {
                Some(format) => format.read(&path),
                None => read_export(&path, "generic"),
            };
            match result {
                Ok(file) => {
                    parsed.failed += file.failed;
                    parsed.inputs.extend(file.inputs);
                }
                Err(_) => failed_files += 1,
            }
        }
    }
    let mut report = import_parsed(store, parsed, false)?;
    report.failed_files = Some(failed_files);
    Ok(report)
}

#[tauri::command]
pub(super) async fn preview_password_import(
    state: State<'_, Shared>,
    path: String,
) -> Result<ImportReport> {
    process_export(state, path.into(), String::new(), true).await
}

#[tauri::command]
pub(super) async fn pick_and_import_passwords(
    state: State<'_, Shared>,
    source_hint: String,
) -> Result<Option<ImportReport>> {
    let dialog = rfd::AsyncFileDialog::new().set_title("Импортировать пароли");
    if matches!(source_hint.as_str(), "folder" | "env-folder") {
        let Some(folder) = dialog.pick_folder().await else {
            return Ok(None);
        };
        return with_services(state, move |s| {
            authorize(s, authenticate)?;
            import_folder(&s.secrets()?, folder.path(), source_hint == "env-folder").map(Some)
        })
        .await;
    }
    let dialog = if matches!(source_hint.as_str(), "env" | "brain") {
        match dirs::home_dir()
            .map(|home| home.join("brain"))
            .filter(|dir| dir.is_dir())
        {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        }
    } else {
        dialog.add_filter("CSV / JSON", &["csv", "json"])
    };
    let file = dialog.pick_file().await;
    let Some(file) = file else { return Ok(None) };
    if matches!(source_hint.as_str(), "env" | "brain") && brain::is_key_file(file.path()) {
        let path = file.path().to_owned();
        return with_services(state, move |s| {
            authorize(s, authenticate)?;
            let home = dirs::home_dir().ok_or("Не удалось определить домашнюю папку.")?;
            import_parsed(&s.secrets()?, brain::read_selected(&home, &path)?, false).map(Some)
        })
        .await;
    }
    process_export(state, file.path().to_owned(), source_hint, false)
        .await
        .map(Some)
}

async fn process_export(
    state: State<'_, Shared>,
    path: PathBuf,
    hint: String,
    preview: bool,
) -> Result<ImportReport> {
    let parsed = tauri::async_runtime::spawn_blocking(move || read_export(&path, &hint))
        .await
        .map_err(|_| "Не удалось обработать файл экспорта.")??;
    with_services(state, move |s| {
        if !preview {
            authorize(s, authenticate)?;
        }
        import_parsed(&s.secrets()?, parsed, preview)
    })
    .await
}

#[tauri::command]
pub(super) async fn open_apple_passwords_app() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(|| {
            use std::process::{Command, Stdio};
            let open = |args: &[&str]| {
                Command::new("/usr/bin/open")
                    .args(args)
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success())
            };
            if open(&["-a", "Passwords"])
                || open(&["x-apple.systempreferences:com.apple.Passwords"])
            {
                Ok(())
            } else {
                Err("Не удалось открыть «Пароли» Apple.".into())
            }
        })
        .await
        .map_err(|_| "Не удалось открыть «Пароли» Apple.")?
    }
    #[cfg(not(target_os = "macos"))]
    Err("Приложение «Пароли» Apple доступно на macOS.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reveal_checks_current_settings_before_opening_private_fields() {
        let dir = tempfile::tempdir().unwrap();
        let vault = bandito_core::Vault::open(dir.path()).unwrap();
        let s = Services {
            default_root: dir.path().to_path_buf(),
            vault,
            sync: bandito_sync::SyncEngine::new(dir.path()),
        };
        let input = serde_json::from_value(
            json!({"title":"Fixture","category":"api","password":"example", "totpSecret":"JBSWY3DPEHPK3PXP"}),
        )
        .unwrap();
        let id = s.secrets().unwrap().save_password(input).unwrap().id;
        let mut settings = s.vault.load_settings().unwrap();
        settings.touch_id_secrets = true;
        s.vault.save_settings(&settings).unwrap();
        assert_eq!(
            reveal(&s, &id, || Err("denied".into())).err().unwrap(),
            "denied"
        );
        assert_eq!(
            totp(&s, &id, || Err("denied".into())).err().unwrap(),
            "denied"
        );
        let codes = serde_json::to_value(totp(&s, &id, || Ok(())).unwrap()).unwrap();
        assert_eq!(codes["code"].as_str().unwrap().len(), 6);
        assert_eq!(codes["nextCode"].as_str().unwrap().len(), 6);
        assert!(!codes.to_string().contains("JBSWY3DPEHPK3PXP"));
        assert_eq!(reveal(&s, &id, || Ok(())).unwrap().password, "example");
        settings.touch_id_secrets = false;
        s.vault.save_settings(&settings).unwrap();
        assert_eq!(
            reveal(&s, &id, || panic!("unexpected prompt"))
                .unwrap()
                .password,
            "example"
        );
    }

    #[test]
    fn nested_key_folder_ignores_unrelated_files_and_reports_real_errors() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretVault::open(dir.path().join("vault")).unwrap();
        let root = dir.path().join("keys");
        let nested = root.join("one/two");
        std::fs::create_dir_all(nested.join("dist")).unwrap();
        for (name, text) in [
            (".env.local", "A=sample"),
            ("one/two/keys.json", r#"{"A":"sample","B":"fixture"}"#),
            ("one/two/keys.yml", "C: 'test'"),
            ("one/two/api-token.key", "fixture=="),
            ("one/two/service.txt", "abc123456-fixture-token"),
            ("one/two/README.md", "IGNORE=me"),
            ("one/two/dist/.env", "IGNORE=me"),
            ("notes.txt", "ordinary prose"),
        ] {
            std::fs::write(root.join(name), text).unwrap();
        }
        std::fs::write(nested.join("binary.json"), [0xff]).unwrap();
        let run = || import_folder(&store, &root, true).unwrap();
        let first = run();
        assert_eq!(
            (
                first.imported_count,
                first.skipped_duplicates,
                first.failed_rows,
                first.failed_files
            ),
            (5, 1, 0, Some(0))
        );
        std::fs::write(nested.join("broken.json"), "{").unwrap();
        let retry = run();
        assert_eq!(
            (
                retry.imported_count,
                retry.skipped_duplicates,
                retry.failed_rows,
                retry.failed_files
            ),
            (0, 6, 0, Some(1))
        );
    }

    #[test]
    fn folder_import_skips_duplicates_across_nested_exports_and_retries() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretVault::open(dir.path().join("storage")).unwrap();
        let root = dir.path().join("exports");
        let nested = root.join("one/two");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        let export = "title,username,password\nExample,test,fixture\n";
        std::fs::write(root.join("first.csv"), export).unwrap();
        std::fs::write(nested.join("another.csv"), export).unwrap();
        std::fs::write(nested.join("invalid.json"), [0xff]).unwrap();
        std::fs::write(root.join(".git/ignored.csv"), export).unwrap();
        let report = import_folder(&store, &root, false).unwrap();
        assert_eq!(
            (
                report.imported_count,
                report.skipped_duplicates,
                report.failed_files
            ),
            (1, 1, Some(1))
        );
        let retry = import_folder(&store, &root, false).unwrap();
        assert_eq!((retry.imported_count, retry.skipped_duplicates), (0, 2));
    }

    #[test]
    fn env_export_imports_literal_values_without_agent_grants() {
        let export = "# test\nexport APP_KEY='abc=#123' # comment\nTOKEN=literal${HOME} # tail\n!invalid=x\nEMPTY=\n";
        let parsed = import::parse(export, "env").unwrap();
        assert_eq!((parsed.failed, parsed.inputs.len()), (2, 2));
        assert!(parsed
            .inputs
            .iter()
            .all(|i| i.category == "api" && !i.allow_agents));
        assert_eq!(parsed.inputs[0].title, "APP_KEY");
        assert_eq!(parsed.inputs[0].password, "abc=#123");
        assert_eq!(parsed.inputs[1].password, "literal${HOME}");
    }

    #[test]
    fn generic_items_can_use_login_as_a_username() {
        let parsed = import::parse(
            r#"{"items":[{"title":"Demo","login":"user","password":"fixture"}]}"#,
            "",
        )
        .unwrap();
        assert_eq!(parsed.format, "JSON");
        assert_eq!(parsed.inputs[0].username, "user");
    }

    #[test]
    fn supported_csv_exports_preserve_quoted_passwords_and_multiline_notes() {
        for (headers, row, format) in [
            ("Title,URL,Username,Password,Notes,OTPAuth", "Site,https://example.invalid,login,{pw},{notes},JBSWY3DPEHPK3PXP", "Apple Passwords CSV"),
            ("folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp", ",0,login,Site,{notes},,0,https://example.invalid,login,{pw},JBSWY3DPEHPK3PXP", "Bitwarden CSV"),
            ("Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes", "Site,https://example.invalid,login,{pw},,false,false,,{notes}", "1Password CSV"),
            ("Title,Website,Username,Password,Notes", "Site,https://example.invalid,login,{pw},{notes}", "1Password CSV"),
            ("name,url,username,password,note", "Site,https://example.invalid,login,{pw},{notes}", "Chrome / Edge / Brave CSV"),
            ("url,username,password,httpRealm,formActionOrigin,guid,timeCreated,timeLastUsed,timePasswordChanged", "https://example.invalid,login,{pw},,,,,,", "Firefox CSV"),
            ("Service;URI;Login;Pass;Comment", "Site;https://example.invalid;login;{pw};{notes}", "CSV"),
        ] {
            let row = row.replace("{pw}", "\"x,\"\"y\"\" \"").replace("{notes}", "\"a, b\nline 2\"");
            let export = format!("\u{feff}{headers}\r\n{row}\r\n");
            let parsed = import::parse(&export, "").unwrap();
            assert_eq!(parsed.format, format);
            assert_eq!((parsed.failed,parsed.inputs.len()),(0,1));
            let imported = &parsed.inputs[0];
            assert_eq!(imported.service_url, "https://example.invalid");
            assert_eq!(imported.username, "login");
            assert_eq!(imported.password, "x,\"y\" ");
            assert!(!imported.allow_agents);
            if format != "Firefox CSV" { assert!(imported.notes.starts_with("a, b\nline 2")); }
            if row.ends_with("JBSWY3DPEHPK3PXP") { assert_eq!(imported.totp_secret.as_deref(),Some("JBSWY3DPEHPK3PXP")); }
        }
    }

    #[test]
    fn bitwarden_json_skips_other_item_types_and_counts_bad_logins() {
        let export = json!({"encrypted":false,"items":[
            {"type":1,"name":"One","notes":"first,\nsecond","login":{
                "uris":[{"uri":"https://one.invalid"},{"uri":"https://two.invalid"}],
                "username":"sample","password":" p,\"q\" ","totp":"JBSWY3DPEHPK3PXP"}},
            {"type":2,"name":"Non-login"}, {"type":1,"login":{}}
        ]});
        let parsed = import::parse(&export.to_string(), "").unwrap();
        assert_eq!(parsed.format, "Bitwarden JSON");
        assert_eq!((parsed.failed, parsed.inputs.len()), (1, 1));
        let first = &parsed.inputs[0];
        assert_eq!(
            (
                &*first.title,
                &*first.service_url,
                &*first.username,
                &*first.password,
                &*first.notes
            ),
            (
                "One",
                "https://one.invalid",
                "sample",
                " p,\"q\" ",
                "first,\nsecond"
            )
        );
        assert_eq!(first.totp_secret.as_deref(), Some("JBSWY3DPEHPK3PXP"));
        assert!(import::parse(r#"{"encrypted":true,"items":[]}"#, "").is_err());
    }

    #[test]
    fn import_preview_and_retry_never_share_or_disclose_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretVault::open(dir.path().join("storage")).unwrap();
        let path = dir.path().join("export.json");
        let entry = json!({"name":"Demo","url":"https://demo.invalid","username":"tester",
            "password":"private fixture value","notes":"private fixture memo","allowAgents":true});
        std::fs::write(&path, json!([entry, entry, {}]).to_string()).unwrap();
        let run =
            |preview| import_parsed(&store, read_export(&path, "").unwrap(), preview).unwrap();
        let report = run(true);
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            json!({"formatDetected":"JSON",
            "importedCount":1,"skippedDuplicates":1,"failedRows":1})
        );
        assert!(store.list_passwords().unwrap().is_empty());
        assert_eq!(run(false).imported_count, 1);
        assert_eq!(run(false).skipped_duplicates, 2);
        let summaries = store.list_passwords().unwrap();
        assert_eq!(summaries.len(), 1);
        let id = &summaries[0].id;
        assert!(!summaries[0].allow_agents);
        assert!(store.list_allowed_passwords().unwrap().is_empty());
        assert!(store.allowed_password(id).unwrap().is_none());
        assert!(store.allowed_password("Demo").unwrap().is_none());
        assert_eq!(
            store.reveal_password(id).unwrap().password,
            "private fixture value"
        );
        let listing = serde_json::to_string(&summaries).unwrap();
        let private_data =
            std::fs::read_to_string(store.dir().join("credentials.enc.json")).unwrap();
        for secret in ["private fixture value", "private fixture memo"] {
            assert!(!listing.contains(secret) && !private_data.contains(secret));
        }
        store.delete_password(id).unwrap();
        assert!(store.reveal_password(id).is_err());
        assert!(store.list_passwords().unwrap().is_empty());
    }
}
