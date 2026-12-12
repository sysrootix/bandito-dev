use super::*;
use crate::model::PluginImportItem;
use tempfile::tempdir;

#[test]
fn settings_without_an_avatar_keep_their_original_wire_format() -> Result<()> {
    let legacy = serde_json::json!({
        "ai_connections": [], "app_sources": [], "devices": [], "touch_id_secrets": true
    });
    let settings: VaultSettings = serde_json::from_value(legacy.clone())?;
    assert_eq!(settings.avatar_data_url, None);
    assert_eq!(VaultSettings::default().avatar_data_url, None);
    assert_eq!(serde_json::to_value(settings)?, legacy);
    Ok(())
}

#[test]
fn legacy_manual_access_survives_round_trip_without_widening() -> Result<()> {
    let mut value = serde_json::to_value(&VaultSettings::default().ai_connections[0])?;
    value.as_object_mut().unwrap().remove("allow_all_public");
    value["allowed_topics"] = serde_json::json!(["today"]);
    let connection: crate::model::AiConnection = serde_json::from_value(value.clone())?;
    assert!(!connection.allow_all_public);
    assert_eq!(serde_json::to_value(&connection)?, value);
    let topics = crate::starter::topics();
    assert!(connection.allows_topic(&topics[0]));
    let mut later = topics[0].clone();
    later.id = "new-folder".into();
    assert!(!connection.allows_topic(&later));
    Ok(())
}

#[test]
fn onboarding_roundtrips_and_rebuilds_a_damaged_index() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let mut snapshot = vault.snapshot()?;
    let ids: Vec<_> = snapshot.topics.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["today", "home"]);
    assert_eq!(snapshot.topics[0].title, "Вся моя память");
    assert_eq!(snapshot.topics[0].icon, "layers");
    assert!(!snapshot.topics[0].private_by_default);
    assert_eq!(snapshot.topics[1].title, "Личное");
    assert_eq!(snapshot.topics[1].icon, "home");
    assert!(snapshot.topics[1].private_by_default);
    for topic in &snapshot.topics {
        assert_eq!(topic.group, "Главное");
        assert!(topic.notes.is_empty() && topic.tasks.is_empty());
        assert_eq!(topic.unread, 0);
    }
    for ai in &snapshot.settings.ai_connections {
        let allowed: &[&str] = if ai.id == "local" {
            &["today", "home"]
        } else {
            &[]
        };
        assert_eq!(ai.allow_all_public, ai.id != "local");
        assert_eq!(ai.allowed_topics, allowed);
    }
    assert_eq!(snapshot.settings.ai_connections.len(), 5);
    assert_eq!(snapshot.settings.app_sources.len(), 5);
    assert_eq!(snapshot.settings.devices.len(), 4);
    assert!(vault.search("Токио", None)?.is_empty());
    let note = vault.create_note("today", "Поездка", "Токио", "test")?;
    snapshot = vault.snapshot()?;
    snapshot.settings.touch_id_secrets = false;
    vault.save_settings(&snapshot.settings)?;
    fs::write(dir.path().join(".bandito/index.db"), b"damaged cache")?;
    let reopened = Vault::open(dir.path())?;
    assert_eq!(snapshot, reopened.snapshot()?);
    assert_eq!(reopened.search("Токио", None)?[0].note_id, note.id);
    Ok(())
}

#[test]
fn human_readable_files_and_exact_note_updates() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    vault.create_topic("product", "Мои темы", "Продукт")?;
    let title = "Заголовок: \"идея\"\nи продолжение";
    let body = "\nГипотеза\r\n---\nбез перевода строки";
    let note = vault.create_note("product", title, body, "источник")?;
    let file = dir.path().join(storage::note_file("product", &note.id)?);
    let md = fs::read_to_string(&file)?;
    let header: serde_yaml::Value = serde_yaml::from_str(
        md.strip_prefix("---\n")
            .unwrap()
            .split_once("---\n")
            .unwrap()
            .0,
    )?;
    assert_eq!(header.as_mapping().unwrap().len(), 5);
    assert_eq!(header["title"], title);
    assert!(md.ends_with(body));
    let meta: serde_yaml::Value = serde_yaml::from_str(&fs::read_to_string(
        dir.path().join("topics/product/topic.yaml"),
    )?)?;
    assert!(meta.get("notes").is_none());
    assert_eq!(vault.search("гипотез", None)?[0].note_id, note.id);
    let edited = vault.update_note("product", &note.id, "Проверенный вывод")?;
    assert_eq!(edited.created_at, note.created_at);
    assert_eq!(edited.source, note.source);
    assert!(vault.search("гипотез", None)?.is_empty());
    assert_eq!(vault.search("вывод", None)?.len(), 1);
    // A Markdown editor using CRLF can change both header and body.
    let external = fs::read_to_string(&file)?
        .replace("Проверенный вывод", "Ручная правка")
        .replace('\n', "\r\n");
    fs::write(file, external)?;
    let reopened = Vault::open(dir.path())?;
    assert!(reopened.search("вывод", None)?.is_empty());
    assert_eq!(reopened.search("ручная", None)?[0].note_id, note.id);
    Ok(())
}

#[test]
fn cyrillic_prefix_substring_and_punctuation_respect_topic_scope() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    vault.create_topic("product", "Мои темы", "Продукт")?;
    for topic in ["today", "home"] {
        vault.create_note(
            topic,
            "Письмо",
            "Перепланировка   квартиры\nв этом месяце",
            "ручная запись",
        )?;
    }
    for q in ["ПЕРЕПЛАН* квар", "ПЛАНИРОВ", "(квартиры) !?"] {
        assert_eq!(vault.search(q, None)?.len(), 2, "{q}");
        let allowed = vault.search(q, Some(&["today".into()]))?;
        assert_eq!(allowed.len(), 1, "{q}");
        assert_eq!(allowed[0].topic_id, "today");
        assert!(!allowed[0].snippet.contains('\n'));
        assert!(vault.search(q, Some(&[]))?.is_empty());
        assert!(vault.search(q, Some(&["product".into()]))?.is_empty());
    }
    for q in ["", "%", "_", "\"() -- !?"] {
        assert!(vault.search(q, None)?.is_empty());
    }
    Ok(())
}

#[test]
fn plugin_batch_tasks_and_read_state_are_persistent() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    assert!(vault.get_topic("calls")?.is_none());
    let item = |topic: &str, title: &str| PluginImportItem {
        topic_id: topic.into(),
        title: title.into(),
        body: "Сентябрьский обзор".into(),
        source_label: "Granola".into(),
        tasks: vec!["Позвонить".into()],
    };
    let mut output = PluginOutput {
        plugin_id: "granola".into(),
        items: vec![
            item("calls", "Первая встреча"),
            item("missing", "Вторая встреча"),
        ],
    };
    assert!(vault.import_plugin_output(&output).is_err());
    assert!(vault.get_topic("calls")?.is_none());
    assert!(vault.search("сентябрь", None)?.is_empty());
    output.items[1].topic_id = "calls".into();
    assert_eq!(vault.import_plugin_output(&output)?, 2);
    assert_eq!(vault.search("сентябрь", None)?.len(), 2);
    let after = vault.get_topic("calls")?.unwrap();
    assert_eq!(after.tasks.len(), 2);
    assert_eq!(after.unread, 2);
    let task = vault.add_task("calls", "Проверить итоги", "Вручную")?;
    assert!(vault.toggle_task("calls", &task.id)?.done);
    vault.mark_topic_read("calls")?;
    let reopened = Vault::open(dir.path())?;
    let topic = reopened.get_topic("calls")?.unwrap();
    assert_eq!(topic.unread, 0);
    assert!(topic.tasks.iter().any(|t| t.id == task.id && t.done));
    assert!(!reopened.toggle_task("calls", &task.id)?.done);
    Ok(())
}

#[test]
fn deleting_a_task_persists_only_the_requested_removal() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let note = vault.create_note("today", "Заметка", "Контрольная запись", "test")?;
    let removed = vault.add_task("today", "Позвонить", "test")?;
    let kept = vault.add_task("today", "Позвонить", "test")?;
    let kept = vault.toggle_task("today", &kept.id)?;
    let other = vault.add_task("home", "Купить чай", "test")?;
    let metadata = dir.path().join(storage::topic_file("today")?);
    let markdown = dir.path().join(storage::note_file("today", &note.id)?);
    let original_metadata = fs::read_to_string(&metadata)?;
    let original_note = fs::read(&markdown)?;
    assert!(original_metadata.contains(&removed.id));
    assert!(vault.delete_task("today", "missing").is_err());
    assert!(vault.delete_task("today", &other.id).is_err());
    assert_eq!(fs::read_to_string(&metadata)?, original_metadata);

    vault.delete_task("today", &removed.id)?;
    assert!(vault.delete_task("today", &removed.id).is_err());
    let saved = fs::read_to_string(metadata)?;
    assert!(!saved.contains(&removed.id));
    assert!(saved.contains(&kept.id));
    assert_eq!(fs::read(markdown)?, original_note);
    assert_eq!(vault.search("Контрольная", None)?[0].note_id, note.id);
    let snapshot = Vault::open(dir.path())?.snapshot()?;
    let today = snapshot.topics.iter().find(|t| t.id == "today").unwrap();
    let home = snapshot.topics.iter().find(|t| t.id == "home").unwrap();
    assert_eq!(today.tasks, [kept]);
    assert_eq!(home.tasks, [other]);
    Ok(())
}

#[test]
fn concurrent_writers_preserve_tasks_and_notes() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let vault = Vault::open(root)?;
    let before = vault.get_topic("today")?.unwrap();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|i| {
                scope.spawn(move || -> Result<()> {
                    let vault = Vault::open(root)?;
                    vault.add_task("today", &format!("task {i}"), "test")?;
                    vault.create_note("today", "Parallel", "Конкурентная запись", "test")?;
                    Ok(())
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap()?;
        }
        anyhow::Ok(())
    })?;
    let after = vault.get_topic("today")?.unwrap();
    assert_eq!(after.tasks.len(), before.tasks.len() + 4);
    assert_eq!(after.notes.len(), before.notes.len() + 4);
    assert_eq!(after.unread, before.unread + 4);
    assert_eq!(vault.search("конкурентная", None)?.len(), 4);
    Ok(())
}

#[test]
fn interrupted_batch_is_rolled_back_before_search_and_read() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let note = vault.create_note("today", "Черновик", "первоначальный", "test")?;
    let file = storage::note_file("today", &note.id)?;
    let old = fs::read_to_string(dir.path().join(&file))?;
    vault.update_note("today", &note.id, "незаконченный")?;
    // Simulate process death after both stores changed, before journal removal.
    let journal = serde_json::json!({"previous":{file.to_str().unwrap():old},"created_dirs":[]});
    fs::write(
        dir.path().join(".bandito/index.db-undo"),
        serde_json::to_vec(&journal)?,
    )?;
    assert!(vault.search("незаконченный", None)?.is_empty());
    assert_eq!(vault.search("первоначальный", None)?[0].note_id, note.id);
    assert!(vault.get_topic("today")?.unwrap().notes.contains(&note));
    assert!(!dir.path().join(".bandito/index.db-undo").exists());
    Ok(())
}

#[test]
fn failed_cloud_document_commit_restores_binary_workspace_and_tombstones() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let before = vault.snapshot()?;
    let key = ".bandito/secrets/master.key";
    fs::create_dir(dir.path().join(".bandito/secrets"))?;
    fs::write(dir.path().join(key), [255; 32])?;
    let guard = VaultFileGuard::acquire(dir.path())?;
    // The invalid YAML causes index rebuild to fail after the binary writes.
    let result = guard.apply_workspace(
        [(PathBuf::from("topics/today/topic.yaml"), Some("[".into()))].into(),
        BTreeSet::new(),
        [
            (key.into(), Some(vec![1; 32])),
            (crate::tombstones::PATH.into(), Some(vec![42])),
        ]
        .into(),
    );
    assert!(result.is_err());
    drop(guard);
    assert_eq!(fs::read(dir.path().join(key))?, [255; 32]);
    assert!(!dir.path().join(crate::tombstones::PATH).exists());
    assert_eq!(vault.snapshot()?, before);
    Ok(())
}

#[test]
fn existing_empty_topics_stays_empty_and_ids_are_confined() -> Result<()> {
    let dir = tempdir()?;
    fs::create_dir(dir.path().join("topics"))?;
    let vault = Vault::open(dir.path())?;
    assert!(vault.list_topics()?.is_empty());
    assert!(vault
        .create_note("../outside", "Title", "body", "test")
        .is_err());
    assert!(vault.get_topic(".git").is_err());
    Ok(())
}

#[test]
fn custom_topic_rejects_duplicate_and_failed_index_write_leaves_no_note() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let topic = vault.create_topic("garden", "Мои темы", "Сад")?;
    assert!(vault
        .create_topic("garden", "Мои темы", "Другой сад")
        .is_err());
    let before = vault.get_topic("garden")?;
    assert_eq!(before, Some(topic));
    let db = transaction::connection(dir.path())?;
    db.execute_batch("DROP TABLE notes_fts")?;
    assert!(vault
        .create_note("garden", "Цветы", "Фиалки", "test")
        .is_err());
    assert_eq!(vault.get_topic("garden")?, before);
    drop(db);
    let reopened = Vault::open(dir.path())?;
    let note = reopened.create_note("garden", "Цветы", "Фиалки", "test")?;
    assert_eq!(reopened.search("фиал", None)?[0].note_id, note.id);
    Ok(())
}

#[cfg(unix)]
#[test]
fn import_rolls_back_files_already_written_when_later_directory_is_read_only() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    vault.create_topic("calls", "Главное", "Созвоны")?;
    vault.create_topic("product", "Мои темы", "Продукт")?;
    vault.create_note("product", "Existing", "keep me", "test")?;
    let before = vault.snapshot()?;
    // Files are replaced in path order: calls/ is written before product/.
    let blocked = dir.path().join("topics/product/notes");
    let original = fs::metadata(&blocked)?.permissions();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o555))?;
    if fs::File::create(blocked.join("permission-probe")).is_ok() {
        // Running as root bypasses the filesystem failure used by this test.
        fs::set_permissions(blocked, original)?;
        return Ok(());
    }
    let output = PluginOutput {
        plugin_id: "fixture".into(),
        items: ["calls", "product"]
            .into_iter()
            .map(|id| PluginImportItem {
                topic_id: id.into(),
                title: "Проверка сбоя".into(),
                body: "Транзакция".into(),
                source_label: "test".into(),
                tasks: vec!["Проверить".into()],
            })
            .collect(),
    };
    let result = vault.import_plugin_output(&output);
    fs::set_permissions(blocked, original)?;
    assert!(result.is_err());
    assert!(!dir.path().join(".bandito/index.db-undo").exists());
    assert_eq!(vault.snapshot()?, before);
    assert!(vault.search("транзакция", None)?.is_empty());
    assert_eq!(vault.import_plugin_output(&output)?, 2);
    assert_eq!(vault.search("транзакция", None)?.len(), 2);
    Ok(())
}

#[test]
fn custom_topics_use_unique_safe_names_and_persist_options() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let make = |title| vault.create_topic_custom(title, "Команда", "🌱", true);
    let topic = make("  ../План / 2027!  ")?;
    assert_eq!(topic.id, "план-2027");
    assert_eq!(topic.title, "../План / 2027!");
    assert_eq!(topic.group, "Команда");
    assert_eq!(topic.icon, "🌱");
    assert!(topic.private_by_default);
    assert_eq!(make("План-2027")?.id, "план-2027-2");
    assert_eq!(make("...")?.id, "topic");
    assert_eq!(make("COM1")?.id, "topic-com1");
    assert!(make(" \t ").is_err());
    vault.create_topic("tokyo", "Мои темы", "Токио")?;
    vault.delete_topic("tokyo")?;
    assert_eq!(make("Tokyo")?.id, "tokyo-2");
    let reopened = Vault::open(dir.path())?;
    assert_eq!(reopened.get_topic(&topic.id)?, Some(topic));
    Ok(())
}

#[test]
fn deleting_documents_updates_search_scope_and_canonical_files() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    vault.create_topic("calls", "Главное", "Созвоны")?;
    vault.create_note("calls", "Итоги созвона", "встреча", "test")?;
    vault.mark_topic_read("calls")?;
    let mut settings = vault.load_settings()?;
    settings.ai_connections[0]
        .allowed_topics
        .push("calls".into());
    vault.save_settings(&settings)?;
    let note = vault.create_note("calls", "Разработка", "unique-query", "Ручная")?;
    for id in ["../calls", ".git", "calls/../today", "calls\\notes"] {
        assert!(vault.delete_note(id, &note.id).is_err());
        assert!(vault.delete_note("calls", id).is_err());
        assert!(vault.delete_topic(id).is_err());
    }
    assert!(vault.delete_topic("today").is_err());
    assert!(vault.delete_note("home", &note.id).is_err());
    assert_eq!(vault.search("unique-query", None)?.len(), 1);
    vault.delete_note("calls", &note.id)?;
    assert_eq!(vault.get_topic("calls")?.unwrap().unread, 0);
    assert!(!dir
        .path()
        .join(storage::note_file("calls", &note.id)?)
        .exists());
    assert!(vault.search("unique-query", None)?.is_empty());
    vault.delete_topic("calls")?;
    assert!(!dir.path().join("topics/calls").exists());
    for current in [&vault, &Vault::open(dir.path())?] {
        assert!(current.get_topic("calls")?.is_none());
        assert!(current
            .search("созвона", Some(&["calls".into()]))?
            .is_empty());
        assert!(current
            .load_settings()?
            .ai_connections
            .iter()
            .all(|connection| !connection.allowed_topics.contains(&"calls".to_string())));
        assert!(current.get_topic("today")?.is_some());
    }
    Ok(())
}

fn seed_legacy_tokyo(vault: &Vault) -> Result<()> {
    let mut topic = vault.create_topic("tokyo", "Мои темы", "Поездка в Токио")?;
    topic.subtitle = "Маршрут и места".into();
    let mut batch = Batch::default();
    batch.topic(&topic)?;
    batch.apply(vault.root())?;
    vault.create_note("tokyo", "Первый день в Токио", "Маршрут", "Пример")?;
    Ok(())
}

#[test]
fn sample_cleanup_targets_exact_source_and_is_idempotent_after_reopen() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    seed_legacy_tokyo(&vault)?;
    vault.create_topic("calls", "Главное", "Созвоны")?;
    vault.create_topic("product", "Мои темы", "Продукт")?;
    let note = vault.create_note("home", "Личное", "мои фиалки", "пример")?;
    let custom = vault.create_topic_custom("Сад", "Мои темы", "🌱", true)?;
    let sample = vault.create_note(&custom.id, "Образец", "герань", "Пример")?;
    let task = vault.add_task("calls", "Моя задача", "Примеры")?;
    vault.add_task("calls", "Убрать меня", "Пример")?;
    let clean = vault.clear_sample_data()?;
    assert_eq!(clean.topics.len(), 5);
    for id in ["today", "calls", "product", "home", &custom.id] {
        assert!(clean.topics.iter().any(|topic| topic.id == id));
    }
    assert!(clean
        .topics
        .iter()
        .all(|topic| topic.notes.iter().all(|n| n.source != "Пример")));
    assert_eq!(vault.get_topic("home")?.unwrap().notes, vec![note]);
    assert_eq!(vault.get_topic("calls")?.unwrap().tasks, vec![task]);
    assert!(vault.get_topic("tokyo")?.is_none());
    assert!(!dir
        .path()
        .join(storage::note_file(&custom.id, &sample.id)?)
        .exists());
    assert!(vault.search("герань", None)?.is_empty());
    assert_eq!(vault.search("фиалки", None)?.len(), 1);
    assert_eq!(clean, Vault::open(dir.path())?.clear_sample_data()?);
    Ok(())
}

#[test]
fn sample_cleanup_keeps_demo_topic_with_user_notes_tasks_or_attachments() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    seed_legacy_tokyo(&vault)?;
    let note = vault.create_note("tokyo", "Своё", "билеты", "Вручную")?;
    let task = vault.add_task("tokyo", "Купить", "Вручную")?;
    vault.clear_sample_data()?;
    let tokyo = vault.get_topic("tokyo")?.unwrap();
    assert_eq!(tokyo.notes, vec![note.clone()]);
    assert_eq!(tokyo.tasks, vec![task.clone()]);
    vault.delete_note("tokyo", &note.id)?;
    vault.clear_sample_data()?;
    assert_eq!(vault.get_topic("tokyo")?.unwrap().tasks, vec![task]);
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    seed_legacy_tokyo(&vault)?;
    let attachment = dir.path().join("topics/tokyo/notes/tickets.pdf");
    fs::write(&attachment, b"my attachment")?;
    vault.clear_sample_data()?;
    assert!(vault.get_topic("tokyo")?.unwrap().notes.is_empty());
    assert_eq!(fs::read(attachment)?, b"my attachment");
    Ok(())
}

#[test]
fn interrupted_topic_removal_recovers_notes_attachments_and_index() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let vault = Vault::open(root)?;
    seed_legacy_tokyo(&vault)?;
    let before = vault.snapshot()?;
    let attachment = root.join("topics/tokyo/tickets.pdf");
    fs::write(&attachment, b"tickets")?;
    let trash = root.join(".bandito/index.db-trash");
    fs::create_dir(&trash)?;
    fs::rename(root.join("topics/tokyo"), trash.join("tokyo"))?;
    fs::write(
        root.join(".bandito/index.db-undo"),
        br#"{"previous":{},"created_dirs":[],"deleted_topics":["tokyo"]}"#,
    )?;
    transaction::rebuild(root)?;
    assert_eq!(vault.snapshot()?, before);
    assert!(!vault.search("Токио", None)?.is_empty());
    assert_eq!(fs::read(attachment)?, b"tickets");
    assert!(!trash.exists());
    Ok(())
}

#[test]
fn legacy_vault_preserves_documents_credentials_settings_and_ignores() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let vault = Vault::open(root)?;
    let note = vault.create_note("today", "Migrated", "searchable legacy text", "test")?;
    let mut settings = vault.load_settings()?;
    settings.touch_id_secrets = false;
    vault.save_settings(&settings)?;
    let current = root.join(".bandito");
    let legacy = root.join(".kora");
    fs::rename(&current, &legacy)?;
    fs::create_dir(legacy.join("secrets"))?;
    let samples: &[(&str, &[u8])] = &[
        ("cloud-session.json", br#"{"token":"test-only"}"#),
        ("calendars.json", br#"["fixture"]"#),
        ("secrets/master.key", &[0xA5; 32]),
        ("secrets/secrets.enc.json", b"fixture encrypted store"),
        ("unrecognized", b"future metadata"),
    ];
    for (path, contents) in samples {
        fs::write(legacy.join(path), contents)?;
    }
    let custom = b"# owner's rules\r\nlocal-\xff\r\n!/cloud-session.json";
    fs::write(legacy.join(".gitignore"), custom)?;
    let reopened = Vault::open(root)?;
    assert_eq!(reopened.load_settings()?, settings);
    assert_eq!(
        reopened.get_topic("today")?.unwrap().notes.as_slice(),
        std::slice::from_ref(&note)
    );
    assert_eq!(reopened.search("searchable", None)?[0].note_id, note.id);
    assert!(!legacy.exists());
    for (path, contents) in samples {
        assert_eq!(fs::read(current.join(path))?, *contents);
    }
    let rules = fs::read(current.join(".gitignore"))?;
    assert!(rules.starts_with(custom));
    for rule in [
        "/.gitignore",
        "/cloud-session.json",
        "/calendars.json",
        "/index.db*",
        "*.key",
    ] {
        assert!(rules
            .split(|b| *b == b'\n')
            .any(|line| line == rule.as_bytes()));
    }
    prepare_metadata(root)?;
    assert_eq!(fs::read(current.join(".gitignore"))?, rules);
    Ok(())
}

#[test]
fn git_guard_recovers_pending_legacy_settings_journal() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let settings = Vault::open(root)?.load_settings()?;
    let legacy = root.join(".kora");
    fs::rename(root.join(".bandito"), &legacy)?;
    fs::write(legacy.join("settings.json"), "interrupted")?;
    let undo = serde_json::json!({
        "previous": {".kora/settings.json": serde_json::to_string(&settings)?},
        "created_dirs": []
    });
    fs::write(legacy.join("index.db-undo"), serde_json::to_vec(&undo)?)?;
    drop(VaultFileGuard::acquire(root)?);
    assert!(!legacy.exists());
    assert!(!root.join(".bandito/index.db-undo").exists());
    assert_eq!(Vault::open(root)?.load_settings()?, settings);
    Ok(())
}

#[test]
fn current_metadata_takes_priority_when_git_restores_the_old_directory() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let settings = Vault::open(root)?.load_settings()?;
    let legacy = root.join(".kora");
    fs::create_dir(&legacy)?;
    fs::write(legacy.join("settings.json"), b"unused legacy settings")?;
    assert_eq!(Vault::open(root)?.load_settings()?, settings);
    assert_eq!(
        fs::read(legacy.join("settings.json"))?,
        b"unused legacy settings"
    );
    assert!(!legacy.join("index.db-lock").exists());
    Ok(())
}

#[test]
fn simultaneous_legacy_openers_preserve_one_metadata_tree() -> Result<()> {
    use std::sync::Barrier;
    let dir = tempdir()?;
    let root = dir.path();
    let legacy = root.join(".kora");
    fs::create_dir(&legacy)?;
    fs::write(legacy.join("marker"), b"original")?;
    let start = Barrier::new(8);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    Vault::open(root)
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap()?;
        }
        Ok::<(), anyhow::Error>(())
    })?;
    assert!(!legacy.exists());
    assert_eq!(fs::read(root.join(".bandito/marker"))?, b"original");
    Ok(())
}

#[cfg(unix)]
#[test]
fn migration_rejects_symlinks_before_touching_external_data() -> Result<()> {
    use std::os::unix::fs::symlink;
    let outside = tempdir()?;
    for path in [
        ".kora",
        ".bandito",
        ".kora/.gitignore",
        ".kora/index.db-lock",
        ".kora/secrets",
    ] {
        let dir = tempdir()?;
        if path.starts_with(".kora/") {
            fs::create_dir(dir.path().join(".kora"))?;
        }
        symlink(outside.path(), dir.path().join(path))?;
        assert!(prepare_metadata(dir.path()).is_err(), "{path}");
        assert!(dir.path().join(path).is_symlink());
        assert_eq!(fs::read_dir(outside.path())?.count(), 0);
    }
    let dir = tempdir()?;
    let legacy = dir.path().join(".kora");
    fs::create_dir(&legacy)?;
    // A dangling link to unrelated user content must survive verbatim.
    let target = outside.path().join("missing");
    symlink(&target, legacy.join("attachments-link"))?;
    prepare_metadata(dir.path())?;
    assert_eq!(
        fs::read_link(dir.path().join(".bandito/attachments-link"))?,
        target
    );
    assert_eq!(fs::read_dir(outside.path())?.count(), 0);
    Ok(())
}

#[test]
fn existing_guard_can_repair_a_missing_or_custom_local_ignore() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let _guard = VaultFileGuard::acquire(root)?;
    let ignore = root.join(".bandito/.gitignore");
    let initial = fs::read(&ignore)?;
    assert!(initial.starts_with(b"/.gitignore\n"));
    for rule in [
        "/secrets/",
        "/secret.key",
        "/cloud-session.json",
        "/calendars.json",
        "/index.db*",
    ] {
        assert!(initial.split(|b| *b == b'\n').any(|s| s == rule.as_bytes()));
    }
    fs::write(&ignore, b"# mine\nprivate.log")?;
    prepare_metadata(root)?;
    let repaired = fs::read(&ignore)?;
    assert!(repaired.starts_with(b"# mine\nprivate.log\n"));
    assert!(repaired.ends_with(&initial));
    prepare_metadata(root)?;
    assert_eq!(fs::read(ignore)?, repaired);
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_migration_waits_for_an_open_legacy_child() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let legacy = root.join(".kora");
    fs::create_dir(&legacy)?;
    let held = fs::File::create(legacy.join("held"))?;
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(held);
        });
        prepare_metadata(root)
    })?;
    assert!(root.join(".bandito/held").is_file());
    Ok(())
}

#[test]
fn nested_topics_keep_flat_disk_paths_and_legacy_wire_format() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let parent = vault.create_topic_custom("Проект", "Работа", "folder", false)?;
    assert!(serde_json::to_value(&parent)?.get("parent_id").is_none());
    let child = vault.create_topic_nested("Встречи", "Работа", "mic", false, Some(&parent.id))?;
    assert_eq!(child.parent_id.as_ref(), Some(&parent.id));
    assert!(vault
        .create_topic_nested("Недоступно", "", "", false, Some("missing"))
        .is_err());
    let metadata = fs::read_to_string(dir.path().join(storage::topic_file(&child.id)?))?;
    assert_eq!(
        serde_yaml::from_str::<Topic>(&metadata)?.parent_id,
        Some(parent.id.clone())
    );
    let reopened = Vault::open(dir.path())?;
    let db = transaction::connection(dir.path())?;
    let indexed_parent: String = db.query_row(
        "SELECT parent_id FROM topics WHERE id=?1",
        [&child.id],
        |r| r.get(0),
    )?;
    assert_eq!(indexed_parent, parent.id);
    assert_eq!(reopened.get_topic(&child.id)?, Some(child));
    Ok(())
}

#[test]
fn applying_brain_structure_is_opt_in_atomic_and_preserves_existing_content() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    assert!(vault.get_topic("projects")?.is_none());
    vault.create_topic("projects", "Работа", "Существующие проекты")?;
    let note = vault.create_note("projects", "Встреча", "Сохрани", "тест")?;
    let first = vault.apply_brain_structure()?;
    assert_eq!(
        first.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["inbox", "me", "projects", "areas", "knowledge", "archive"]
    );
    assert!(first.iter().all(|t| t.parent_id.is_none()));
    assert_eq!(first[0].group, "Второй мозг");
    assert!(first[1].private_by_default);
    assert_eq!(first[2].notes, [note]);
    assert_eq!(first[2].title, "Существующие проекты");
    assert!(first[2].summary.is_empty());
    assert!(first
        .iter()
        .filter(|t| t.id != "projects")
        .all(|t| !t.summary.is_empty()));
    let index = fs::read(dir.path().join("INDEX.md"))?;
    assert_eq!(vault.apply_brain_structure()?, first);
    assert_eq!(fs::read(dir.path().join("INDEX.md"))?, index);
    Ok(())
}

#[test]
fn opening_legacy_brain_folders_adds_examples_once_and_keeps_edits() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let mut topics = vault.apply_brain_structure()?;
    for topic in &mut topics {
        topic.summary.clear();
    }
    topics[1].summary = "Моя памятка".into();
    topics[2].title = "Мои планы".into();
    let mut batch = Batch::default();
    for topic in &topics {
        batch.topic(topic)?;
    }
    batch.apply(dir.path())?;
    fs::remove_file(dir.path().join(".bandito/brain-folder-examples-v1"))?;

    let reopened = Vault::open(dir.path())?;
    for (topic, (_, _, _, example)) in topics.iter_mut().zip(starter::BRAIN_FOLDERS) {
        if topic.id != "me" && topic.id != "projects" {
            topic.summary = example.into();
        }
        assert_eq!(reopened.get_topic(&topic.id)?.as_ref(), Some(&*topic));
    }
    topics[0].summary.clear();
    let mut batch = Batch::default();
    batch.topic(&topics[0])?;
    batch.apply(dir.path())?;
    assert_eq!(
        Vault::open(dir.path())?.get_topic("inbox")?.as_ref(),
        Some(&topics[0])
    );
    Ok(())
}

#[test]
fn map_tracks_counts_time_and_hides_private_subtrees() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let child = vault.create_topic_nested("Совещания", "", "", false, Some("today"))?;
    let note = vault.create_note(&child.id, "Не выводить текст", "Содержимое", "тест")?;
    let task = vault.add_task(&child.id, "Не выводить задачу", "тест")?;
    let child_after = vault.get_topic(&child.id)?.unwrap();
    let private = vault.create_topic_nested("Скрытая ветвь", "", "", false, Some("home"))?;
    assert!(private.private_by_default);
    // Imported/hand-edited metadata can predate the inherited bit.
    let mut raw = private.clone();
    raw.private_by_default = false;
    fs::write(
        dir.path().join(storage::topic_file(&raw.id)?),
        storage::encode_topic(&raw)?,
    )?;
    let reopened = Vault::open(dir.path())?;
    assert!(reopened.get_topic(&raw.id)?.unwrap().private_by_default);
    assert!(
        reopened
            .list_topics()?
            .iter()
            .find(|t| t.id == raw.id)
            .unwrap()
            .private_by_default
    );
    let map = || fs::read_to_string(dir.path().join("INDEX.md"));
    let text = map()?;
    assert!(text.contains("\n  - Совещания — заметок 1, открытых задач 1"));
    assert!(text.contains(&child_after.updated_at));
    assert!(text.contains(&format!("topics/{}/", child.id)));
    for excluded in [
        "Скрытая ветвь",
        &raw.id,
        "Личное",
        "Не выводить",
        "Содержимое",
    ] {
        assert!(!text.contains(excluded));
    }
    reopened.toggle_task(&child.id, &task.id)?;
    reopened.delete_note(&child.id, &note.id)?;
    assert!(map()?.contains("Совещания — заметок 0, открытых задач 0"));
    reopened.delete_topic(&child.id)?;
    assert!(!map()?.contains("Совещания"));
    let guide = fs::read_to_string(dir.path().join("AGENTS.md"))?;
    for word in [
        "<!-- bandito:managed -->",
        "INDEX.md",
        "list_topics",
        "search_memory",
        "read_topic",
        "add_note",
        "add_task",
        "toggle_task",
    ] {
        assert!(guide.contains(word));
    }
    Ok(())
}

#[test]
fn deleting_a_parent_promotes_children_without_losing_content_or_privacy() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let parent = vault.create_topic_nested("Группа", "", "", true, Some("today"))?;
    let child = vault.create_topic_nested("Дочерняя", "", "", false, Some(&parent.id))?;
    let grandchild = vault.create_topic_nested("Раздел", "", "", false, Some(&child.id))?;
    let note = vault.create_note(&child.id, "Любимая книга", "Содержание", "тест")?;
    vault.delete_topic(&parent.id)?;
    let promoted = vault.get_topic(&child.id)?.unwrap();
    assert_eq!(promoted.parent_id.as_deref(), Some("today"));
    assert!(promoted.private_by_default);
    assert_eq!(promoted.notes, [note]);
    assert_eq!(
        vault.get_topic(&grandchild.id)?.unwrap().parent_id,
        Some(child.id)
    );
    Ok(())
}

#[test]
fn invalid_remote_parent_and_cycles_roll_back_documents_and_search() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let a = vault.create_topic_custom("A", "", "", false)?;
    let b = vault.create_topic_nested("B", "", "", false, Some(&a.id))?;
    let note = vault.create_note(&a.id, "Сохранено", "Поисковый текст", "test")?;
    let before = fs::read(dir.path().join("INDEX.md"))?;
    for parent in ["../outside", "missing", &a.id, &b.id] {
        let mut bad = a.clone();
        bad.parent_id = Some(parent.into());
        let docs = BTreeMap::from([(
            storage::topic_file(&a.id)?,
            Some(storage::encode_topic(&bad)?),
        )]);
        assert!(VaultFileGuard::acquire(dir.path())?
            .apply_documents(docs, BTreeSet::new())
            .is_err());
        assert_eq!(vault.get_topic(&a.id)?.unwrap().parent_id, None);
        assert_eq!(fs::read(dir.path().join("INDEX.md"))?, before);
        assert_eq!(vault.search("Поисковый", None)?[0].note_id, note.id);
    }
    Ok(())
}

#[test]
fn root_documents_preserve_user_files_and_regenerate_only_managed_ones() -> Result<()> {
    let dir = tempdir()?;
    let map = dir.path().join("INDEX.md");
    let guide = dir.path().join("AGENTS.md");
    fs::write(&map, b"# my index\n\xff")?;
    fs::write(&guide, b"# my guide\n<!-- bandito:managed -->\n")?;
    let vault = Vault::open(dir.path())?;
    vault.create_topic("one", "", "Первая")?;
    assert_eq!(fs::read(&map)?, b"# my index\n\xff");
    assert_eq!(fs::read(&guide)?, b"# my guide\n<!-- bandito:managed -->\n");
    fs::write(&map, "<!-- bandito:managed -->\nold\n")?;
    fs::remove_file(&guide)?;
    Vault::open(dir.path())?;
    assert!(fs::read_to_string(map)?.contains("Первая"));
    assert!(fs::read_to_string(guide)?.starts_with("<!-- bandito:managed -->\n"));
    Ok(())
}

#[test]
fn recovery_preserves_a_root_document_taken_over_after_a_crash() -> Result<()> {
    let dir = tempdir()?;
    let vault = Vault::open(dir.path())?;
    let original = fs::read_to_string(dir.path().join("INDEX.md"))?;
    let journal = serde_json::json!({"previous": {"INDEX.md": original}, "created_dirs": []});
    fs::write(
        dir.path().join(".bandito/index.db-undo"),
        serde_json::to_vec(&journal)?,
    )?;
    fs::write(dir.path().join("INDEX.md"), b"Owner's replacement")?;
    vault.add_task("today", "Новое", "test")?;
    assert_eq!(
        fs::read(dir.path().join("INDEX.md"))?,
        b"Owner's replacement"
    );
    fs::write(
        dir.path().join("AGENTS.md"),
        b"<!-- bandito:managed -->\r\noutdated",
    )?;
    Vault::open(dir.path())?;
    assert!(fs::read_to_string(dir.path().join("AGENTS.md"))?.contains("search_memory"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn derived_docs_never_write_through_symlinks() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempdir()?;
    let outside = tempdir()?;
    let target = outside.path().join("guide");
    fs::write(&target, "<!-- bandito:managed -->\nExternally owned")?;
    symlink(&target, dir.path().join("AGENTS.md"))?;
    let vault = Vault::open(dir.path())?;
    vault.apply_brain_structure()?;
    assert!(dir.path().join("AGENTS.md").is_symlink());
    assert_eq!(
        fs::read_to_string(target)?,
        "<!-- bandito:managed -->\nExternally owned"
    );
    Ok(())
}

#[test]
fn reopened_brain_import_preserves_project_paths_and_private_scope() -> Result<()> {
    let tmp = tempdir()?;
    let source = tmp.path().join("Brain");
    for name in ["00-inbox", "10-me", "20-projects/own/bandito", ".git"] {
        fs::create_dir_all(source.join(name))?;
    }
    fs::write(
        source.join("20-projects/own/bandito/README.md"),
        "# Project",
    )?;
    fs::write(source.join("10-me/profile.md"), "Private fixture")?;
    fs::write(source.join(".git/config"), "ignored")?;
    let vault_dir = tmp.path().join("vault");
    Vault::open(&vault_dir)?.import_directory_tree(&source, None)?;
    let vault = Vault::open(&vault_dir)?;
    let report = vault.import_directory_tree(&source, None)?;
    assert_eq!(
        (
            report.created_topics,
            report.imported_notes,
            report.skipped_duplicates
        ),
        (0, 0, 2)
    );
    let project = vault.get_topic("bandito")?.unwrap();
    assert_eq!(project.parent_id.as_deref(), Some("own"));
    assert_eq!(project.notes[0].body, "# Project");
    let map = fs::read_to_string(vault_dir.join("INDEX.md"))?;
    assert!(map.contains("      - bandito"));
    assert!(!map.contains("О себе") && !map.contains("Private fixture"));
    Ok(())
}

#[test]
fn incremental_open_skips_unchanged_notes_and_tracks_external_edits() -> Result<()> {
    let dir = tempdir()?;
    let v = Vault::open(dir.path())?;
    let kept = v.create_note("today", "first", "Космонавтика", "manual")?;
    let edited = v.create_note("today", "second", "oldword", "manual")?;
    let removed = v.create_note("home", "third", "removedword", "manual")?;
    let db = transaction::connection(v.root())?;
    db.execute_batch("CREATE TABLE changes(path TEXT);
        CREATE TRIGGER watch AFTER INSERT ON fingerprints BEGIN INSERT INTO changes VALUES(new.path); END;")?;
    drop(db);
    let v = Vault::open(dir.path())?;
    let db = transaction::connection(v.root())?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM changes", [], |r| r.get::<_, i32>(0))?,
        0
    );
    drop(db);
    let path = storage::note_file("today", &edited.id)?;
    let file = v.root().join(&path);
    fs::write(
        &file,
        fs::read_to_string(&file)?.replace("oldword", "newword"),
    )?;
    fs::remove_file(v.root().join(storage::note_file("home", &removed.id)?))?;
    let v = Vault::open(dir.path())?;
    let db = transaction::connection(v.root())?;
    assert_eq!(
        db.query_row("SELECT path FROM changes", [], |r| r.get::<_, String>(0))?,
        path.to_string_lossy()
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM changes", [], |r| r.get::<_, i32>(0))?,
        1
    );
    let hits = v.search_notes_fts("КОСМО", Some("today"), 1)?;
    assert_eq!(hits[0].note_id, kept.id);
    assert_eq!(hits[0].updated_at, kept.updated_at);
    assert!(v.search_notes_fts("космо", Some("home"), 1)?.is_empty());
    assert_eq!(v.search_notes_fts("newword", None, 10)?.len(), 1);
    assert!(v.search("oldword", None)?.is_empty());
    assert!(v.search("removedword", None)?.is_empty());
    Ok(())
}
