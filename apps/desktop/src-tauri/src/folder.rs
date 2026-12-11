use super::{with_services, Result, Shared};
use bandito_core::{TreeImportReport, Vault};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use tauri::State;

const MAX_NOTES: usize = 30;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FolderImportResult {
    cancelled: bool,
    folder_path: Option<String>,
    imported_notes: usize,
}

#[cfg(target_os = "macos")]
fn pick_folder() -> Result<Option<PathBuf>> {
    use std::{os::unix::ffi::OsStringExt, process::Command};

    let output = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            r#"POSIX path of (choose folder with prompt "Выберите папку Brain, Obsidian или любую папку с заметками")"#,
        ])
        .output()
        .map_err(|_| "Не удалось открыть окно выбора папки.")?;
    if !output.status.success() {
        return Ok(None);
    }
    let mut path = output.stdout;
    if path.last() == Some(&b'\n') {
        path.pop();
    }
    if path.is_empty() {
        return Err("Не удалось прочитать путь к выбранной папке.".into());
    }
    Ok(Some(std::ffi::OsString::from_vec(path).into()))
}

#[cfg(not(target_os = "macos"))]
fn pick_folder() -> Result<Option<PathBuf>> {
    Ok(rfd::FileDialog::new()
        .set_title("Выберите папку Brain, Obsidian или любую папку с заметками")
        .pick_folder())
}

fn import_folder(vault: &Vault, folder: &Path, topic_id: &str) -> Result<usize> {
    bandito_core::prepare_metadata(vault.root())
        .map_err(|_| "Не удалось открыть папку хранилища.")?;
    // create_note locks each write. Serialize the title check and the whole batch
    // across desktop processes as well, so simultaneous imports stay idempotent.
    let lock_path = super::cloud::storage::safe_path(
        vault.root(),
        Path::new(".bandito/index.db-folder-import-lock"),
    )
    .map_err(|_| "Не удалось открыть папку хранилища.")?;
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|_| "Не удалось открыть хранилище для импорта.")?;
    lock.lock().map_err(|_| "Не удалось начать импорт.")?;
    let topic = vault
        .get_topic(topic_id)
        .map_err(|_| "Не удалось открыть тему для импорта.")?
        .ok_or("Тема для импорта не найдена.")?;
    let mut titles: HashSet<_> = topic.notes.into_iter().map(|n| n.title).collect();
    let mut imported = 0;
    let mut entries = fs::read_dir(folder)
        .and_then(|entries| entries.collect::<std::io::Result<Vec<_>>>())
        .map_err(|_| "Не удалось прочитать выбранную папку.")?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !extension.eq_ignore_ascii_case("md") && !extension.eq_ignore_ascii_case("txt") {
            continue;
        }
        if !entry
            .file_type()
            .map_err(|_| {
                format!(
                    "Не удалось проверить файл «{}». Добавлено заметок: {imported}.",
                    path.display()
                )
            })?
            .is_file()
        {
            continue;
        }
        let title = path.file_stem().and_then(|s| s.to_str()).ok_or_else(|| {
            format!(
                "Не удалось прочитать имя файла «{}». Добавлено заметок: {imported}.",
                path.display()
            )
        })?;
        if !titles.insert(title.to_owned()) {
            continue;
        }
        let content = fs::read_to_string(&path).map_err(|_| {
            format!(
                "Не удалось прочитать «{}» как текст UTF-8. Добавлено заметок: {imported}.",
                path.display()
            )
        })?;
        vault
            .create_note(
                topic_id,
                title,
                content.strip_prefix('\u{feff}').unwrap_or(&content),
                "Импорт из папки",
            )
            .map_err(|_| {
                format!("Не удалось сохранить «{title}». Добавлено заметок: {imported}.")
            })?;
        imported += 1;
        if imported == MAX_NOTES {
            break;
        }
    }
    Ok(imported)
}

#[tauri::command]
pub(super) async fn pick_folder_and_import(
    state: State<'_, Shared>,
    target_topic_id: Option<String>,
) -> Result<FolderImportResult> {
    let folder = tauri::async_runtime::spawn_blocking(pick_folder)
        .await
        .map_err(|_| "Не удалось выбрать папку.")??;
    let Some(folder) = folder else {
        return Ok(FolderImportResult {
            cancelled: true,
            folder_path: None,
            imported_notes: 0,
        });
    };
    with_services(state, move |services| {
        let imported_notes = import_folder(
            &services.vault,
            &folder,
            target_topic_id.as_deref().unwrap_or("today"),
        )?;
        Ok(FolderImportResult {
            cancelled: false,
            folder_path: Some(folder.display().to_string()),
            imported_notes,
        })
    })
    .await
}

#[tauri::command]
pub(super) async fn pick_brain_folder_and_import(
    state: State<'_, Shared>,
    root_parent_id: Option<String>,
) -> Result<Option<TreeImportReport>> {
    let folder = tauri::async_runtime::spawn_blocking(pick_folder)
        .await
        .map_err(|_| "Не удалось выбрать папку.")??;
    let Some(folder) = folder else {
        return Ok(None);
    };
    with_services(state, move |services| {
        services
            .vault
            .import_directory_tree(&folder, root_parent_id.as_deref())
            .map(Some)
            .map_err(|e| format!("Не удалось импортировать папку: {e}"))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_thirty_at_a_time_without_duplicating_titles() {
        let storage = tempfile::tempdir().unwrap();
        let files = tempfile::tempdir().unwrap();
        let vault = Vault::open(storage.path()).unwrap();
        let folder = files.path();
        vault
            .create_note("today", "00", "Оригинал", "Тест")
            .unwrap();
        for i in 0..33 {
            fs::write(folder.join(format!("{i:02}.MD")), "Текст").unwrap();
        }
        fs::write(folder.join("01.txt"), "Повтор").unwrap();
        fs::write(folder.join("Документ.pdf"), "pdf").unwrap();
        fs::write(folder.join("Планы.TXT"), "Записаться к врачу").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join("00.MD"), folder.join("Ссылка.txt")).unwrap();

        assert_eq!(import_folder(&vault, folder, "today").unwrap(), 30);
        assert_eq!(import_folder(&vault, folder, "today").unwrap(), 3);
        assert_eq!(import_folder(&vault, folder, "today").unwrap(), 0);
        let notes = vault.get_topic("today").unwrap().unwrap().notes;
        assert!(notes
            .iter()
            .any(|n| n.title == "00" && n.body == "Оригинал"));
        assert!(notes
            .iter()
            .any(|n| n.title == "Планы" && n.body == "Записаться к врачу"));
        assert!(!notes
            .iter()
            .any(|n| n.title == "Документ" || n.body == "Повтор"));
    }

    #[test]
    fn concurrent_folder_imports_create_each_note_once() {
        let storage = tempfile::tempdir().unwrap();
        let files = tempfile::tempdir().unwrap();
        let one = Vault::open(storage.path()).unwrap();
        let two = Vault::open(storage.path()).unwrap();
        fs::write(files.path().join("Планы.md"), "Купить билеты").unwrap();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| import_folder(&one, files.path(), "today").unwrap());
            let second = import_folder(&two, files.path(), "today").unwrap();
            assert_eq!(first.join().unwrap() + second, 1);
        });
    }

    #[test]
    fn duplicate_checks_are_scoped_to_the_destination_topic() {
        let storage = tempfile::tempdir().unwrap();
        let files = tempfile::tempdir().unwrap();
        let vault = Vault::open(storage.path()).unwrap();
        vault.create_topic("import", "Тест", "Импорт").unwrap();
        vault
            .create_note("today", "Дела", "Сегодня", "Тест")
            .unwrap();
        fs::write(files.path().join("Дела.md"), "Завтра").unwrap();
        assert_eq!(import_folder(&vault, files.path(), "import").unwrap(), 1);
        let notes = vault.get_topic("import").unwrap().unwrap().notes;
        assert_eq!(notes[0].body, "Завтра");
        assert!(import_folder(&vault, files.path(), "missing").is_err());
    }
}
