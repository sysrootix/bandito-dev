use super::{with_services, Result, Shared};
use bandito_core::{model::Note, Vault};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;

const SOURCE: &str = "Заметки Apple";

// Reading the title or body of a protected note can prompt for a password.
// Check protection first, even if Notes is currently unlocked.
#[cfg(target_os = "macos")]
const READ_NOTES: &str = r#"
function readNotes(app) {
    const accounts = [];
    let skippedLocked = 0;
    for (const account of app.accounts()) {
        const accountId = account.id();
        const folders = [];
        const seen = new Set();
        function visit(folder, parent) {
            if (folder.container().id() !== (parent || accountId)) return;
            const id = folder.id();
            if (seen.has(id)) return;
            seen.add(id);
            const name = folder.name();
            if (["recently deleted", "недавно удаленные"].includes(name.trim().toLowerCase().replace(/ё/g, "е"))) return;
            const notes = [];
            for (const note of folder.notes()) {
                if (note.passwordProtected()) {
                    skippedLocked++;
                    continue;
                }
                if (note.container().id() !== id) continue;
                notes.push({id: note.id(), title: note.name(), html: note.body()});
            }
            folders.push({id, parent, name, notes});
            for (const child of folder.folders()) visit(child, id);
        }
        for (const folder of account.folders()) visit(folder, null);
        accounts.push({id: accountId, name: account.name(), folders});
    }
    return {accounts, skippedLocked};
}
"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    accounts: Vec<Account>,
    skipped_locked: usize,
}

#[derive(Deserialize)]
struct Account {
    id: String,
    name: String,
    folders: Vec<Folder>,
}

#[derive(Deserialize)]
struct Folder {
    id: String,
    parent: Option<String>,
    name: String,
    notes: Vec<AppleNote>,
}

#[derive(Deserialize)]
struct AppleNote {
    id: String,
    title: String,
    html: String,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportReport {
    folders_count: usize,
    imported_notes: usize,
    skipped_duplicates: usize,
    skipped_locked: usize,
}

#[cfg(target_os = "macos")]
fn read_notes() -> Result<Export> {
    let output = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-l",
            "JavaScript",
            "-e",
            READ_NOTES,
            "-e",
            r#"JSON.stringify(readNotes(Application("Notes")))"#,
        ])
        .output()
        .map_err(|_| "Не удалось запустить чтение заметок Apple.")?;
    if !output.status.success() {
        return Err(
            if String::from_utf8_lossy(&output.stderr).contains("-1743") {
                "Разрешите Bandito доступ к «Заметкам» в Системных настройках → Конфиденциальность и безопасность → Автоматизация.".into()
            } else {
                "Не удалось прочитать заметки Apple. Проверьте, открывается ли приложение «Заметки», и повторите импорт.".into()
            },
        );
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Не удалось разобрать заметки Apple.".into())
}

#[cfg(not(target_os = "macos"))]
fn read_notes() -> Result<Export> {
    Err("Импорт заметок Apple доступен в приложении для macOS.".into())
}

// IDs remain valid vault paths regardless of account, folder and note names.
fn source_id(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    format!("apple-{:x}", hash.finalize())
}

fn markdown(html: &str) -> String {
    dom_query::Document::from(html).md(None).trim().to_owned()
}

fn import(vault: &Vault, export: Export) -> anyhow::Result<ImportReport> {
    vault.import_from_source(SOURCE, |transaction| {
        let mut report = ImportReport {
            skipped_locked: export.skipped_locked,
            ..Default::default()
        };
        let root = source_id(&["root"]);
        for account in export
            .accounts
            .into_iter()
            .filter(|a| !a.folders.is_empty())
        {
            transaction.sync_source_folder(&root, SOURCE, None)?;
            let account_topic = source_id(&["account", &account.id]);
            transaction.sync_source_folder(&account_topic, &account.name, Some(&root))?;
            for folder in account.folders {
                let folder_topic = |id: &str| source_id(&["folder", &account.id, id]);
                let topic = folder_topic(&folder.id);
                let parent = folder.parent.as_deref().map(folder_topic);
                transaction.sync_source_folder(
                    &topic,
                    &folder.name,
                    Some(parent.as_ref().unwrap_or(&account_topic)),
                )?;
                report.folders_count += 1;
                for note in folder.notes {
                    let title = if note.title.trim().is_empty() {
                        "Без названия"
                    } else {
                        &note.title
                    };
                    let body = markdown(&note.html);
                    // Preserve user edits and retain changed versions from the source.
                    let id = source_id(&["note", &account.id, &note.id, title, &body]);
                    if transaction.note(&topic, &id)?.is_some() {
                        report.skipped_duplicates += 1;
                        continue;
                    }
                    let now = Utc::now().to_rfc3339();
                    transaction.put_note(
                        &Note {
                            id,
                            topic_id: topic.clone(),
                            title: title.to_owned(),
                            body,
                            source: SOURCE.into(),
                            created_at: now.clone(),
                            updated_at: now,
                        },
                        true,
                    )?;
                    report.imported_notes += 1;
                }
            }
        }
        Ok(report)
    })
}

#[tauri::command]
pub(super) async fn import_apple_notes_now(state: State<'_, Shared>) -> Result<ImportReport> {
    let export = tauri::async_runtime::spawn_blocking(read_notes)
        .await
        .map_err(|_| "Не удалось прочитать заметки Apple.")??;
    with_services(state, move |services| {
        import(&services.vault, export)
            .map_err(|e| format!("Не удалось сохранить заметки Apple. {e}"))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_formatting_and_decodes_entities_without_scripts_or_styles() {
        let md = markdown(
            r#"<h2>Книги &amp; кино</h2><ol><li><b>Прочитать</b></li><li><a href="https://example.org/?a=1&amp;b=2">Список</a></li></ol><ul><li>&#x0416;</li></ul><script>secret()</script><style>body {}</style>"#,
        );
        for expected in [
            "## Книги & кино",
            "1. **Прочитать**",
            "2. [Список](https://example.org/?a=1&amp;b=2)",
            "Ж",
        ] {
            assert!(md.contains(expected), "{md}");
        }
        assert!(md.contains("- Ж") || md.contains("* Ж"), "{md}");
        assert!(!md.contains("secret") && !md.contains("body"));
    }

    fn export(body: &str) -> Export {
        let note = |id: &str| AppleNote {
            id: id.into(),
            title: "Запись".into(),
            html: body.into(),
        };
        Export {
            accounts: vec![Account {
                id: "account-1".into(),
                name: "iCloud".into(),
                folders: vec![
                    Folder {
                        id: "folder".into(),
                        name: "Личное".into(),
                        parent: None,
                        notes: vec![],
                    },
                    Folder {
                        id: "child".into(),
                        parent: Some("folder".into()),
                        name: "Поездки".into(),
                        notes: vec![note("a"), note("b")],
                    },
                ],
            }],
            skipped_locked: 1,
        }
    }

    #[test]
    fn reimport_preserves_local_edits_and_same_named_notes_and_adds_changed_versions() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let first = import(&vault, export("<p>Текст</p>")).unwrap();
        assert_eq!(
            serde_json::to_value(first).unwrap(),
            serde_json::json!({
                "foldersCount": 2, "importedNotes": 2, "skippedDuplicates": 0, "skippedLocked": 1
            })
        );
        let topics = vault.list_topics().unwrap();
        let find = |title: &str| {
            topics
                .iter()
                .find(|t| t.title == title && t.group == SOURCE)
                .unwrap()
        };
        let folder = find("Поездки");
        assert_eq!(folder.parent_id.as_ref(), Some(&find("Личное").id));
        assert_eq!(find("Личное").parent_id.as_ref(), Some(&find("iCloud").id));
        assert_eq!(find("iCloud").parent_id.as_ref(), Some(&find(SOURCE).id));
        vault
            .update_note(&folder.id, &folder.notes[0].id, "Моя правка")
            .unwrap();
        let second = import(&vault, export("<div>Текст</div>")).unwrap();
        assert_eq!((second.imported_notes, second.skipped_duplicates), (0, 2));
        assert_eq!(
            import(&vault, export("Обновлено")).unwrap().imported_notes,
            2
        );
        let notes = vault.get_topic(&folder.id).unwrap().unwrap().notes;
        assert_eq!(notes.len(), 4);
        assert!(notes.iter().any(|n| n.body == "Моя правка"));
    }

    #[test]
    fn rename_and_move_keep_source_notes_local_edits_and_search_in_sync() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let source = || export("<p>Источник</p>");
        import(&vault, source()).unwrap();
        let id = source_id(&["folder", "account-1", "child"]);
        let note_id = vault.get_topic(&id).unwrap().unwrap().notes[0].id.clone();
        vault
            .update_note(&id, &note_id, "Локальная правка")
            .unwrap();

        let mut renamed = source();
        renamed.accounts[0].folders[1].name = "Выходные".into();
        let report = import(&vault, renamed).unwrap();
        assert_eq!((report.imported_notes, report.skipped_duplicates), (0, 2));
        let matches = vault
            .search("Выходные", Some(std::slice::from_ref(&id)))
            .unwrap();
        assert_eq!(matches.len(), 2);
        assert!(matches.iter().all(|hit| hit.topic_title == "Выходные"));

        let mut moved = source();
        let mut folder = moved.accounts[0].folders.pop().unwrap();
        folder.name = "Выходные".into();
        folder.parent = Some("new-parent".into());
        moved.accounts[0].folders.push(Folder {
            id: "new-parent".into(),
            name: "Планы".into(),
            parent: None,
            notes: vec![],
        });
        moved.accounts[0].folders.push(folder);
        let report = import(&vault, moved).unwrap();
        assert_eq!((report.imported_notes, report.skipped_duplicates), (0, 2));
        let topic = vault.get_topic(&id).unwrap().unwrap();
        assert_eq!(
            topic.parent_id,
            Some(source_id(&["folder", "account-1", "new-parent"]))
        );
        assert_eq!(topic.notes.len(), 2);
        assert!(topic
            .notes
            .iter()
            .any(|n| n.id == note_id && n.body == "Локальная правка"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_nested_mock_folders_without_accessing_protected_or_deleted_notes() {
        // Only the reader function is supplied to JXA. The test has no app bridge.
        let mock = r#"
        const fail = () => { throw Error("unexpected read"); };
        const account = {id: () => "acc", name: () => "Mac"};
        const folder = (id, name, parent) => ({id: () => id, name: () => name, container: () => parent, notes: () => [], folders: () => []});
        const root = folder("root", "Work", account);
        const child = folder("child", "Team", root);
        const deleted = folder("trash", "Недавно удалённые", account);
        deleted.notes = fail;
        const trash = folder("trash2", "Recently Deleted", root);
        trash.folders = fail;
        root.folders = () => [child, trash];
        child.notes = () => [
            {container: fail, passwordProtected: () => true, id: fail, name: fail, body: fail},
            {container: () => child, passwordProtected: () => false, id: () => "n", name: () => "OK", body: () => "text"}
        ];
        account.folders = () => [child, deleted, root];
        JSON.stringify(readNotes({accounts: () => [account]}));
        "#;
        let output = std::process::Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", READ_NOTES, "-e", mock])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let export: Export = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(export.skipped_locked, 1);
        let folders = &export.accounts[0].folders;
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[1].parent.as_deref(), Some("root"));
        assert_eq!(folders[1].notes.len(), 1);
    }
}
