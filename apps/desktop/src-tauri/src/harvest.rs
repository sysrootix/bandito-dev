mod sources;
mod synthesis;

use crate::{with_services, Result, Shared};
use bandito_core::{model::VaultSnapshot, Vault};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

#[derive(Default, Serialize)]
pub(super) struct HarvestCounts {
    matching: usize,
    total: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Reading,
    Redacting,
    Synthesizing,
    Done,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    run_id: Option<&'a str>,
    stage: Stage,
    processed: usize,
    total: usize,
    label: &'static str,
}

fn harvest(
    home: &std::path::Path,
    files: &[sources::SessionFile],
    topics: &[(String, String)],
    contexts: &[ProviderContext],
    use_ai: bool,
    run_id: Option<&str>,
    mut emit: impl FnMut(Progress<'_>),
) -> HarvestExtractResult {
    let total = files.len();
    // Keep the webview responsive during fast scans while always announcing
    // stage boundaries and the final count, including unreadable files.
    let stride = total.div_ceil(100).max(1);
    let mut progress = |stage, processed| {
        let label = match stage {
            Stage::Reading => "Читаем переписки и встречи",
            Stage::Redacting => "Проверяем выдержки на ключи и пароли",
            Stage::Synthesizing => "Готовим карточки",
            Stage::Done => "Карточки готовы",
        };
        if stage != Stage::Reading && stage != Stage::Redacting
            || processed == total
            || processed % stride == 0
        {
            emit(Progress {
                run_id,
                stage,
                processed,
                total,
                label,
            });
        }
    };
    progress(Stage::Reading, 0);
    let sessions = sources::read_sessions(home, files, |done| progress(Stage::Reading, done));
    let result = synthesis::extract(&sessions, topics, contexts, use_ai, &mut progress);
    progress(Stage::Done, result.scanned_sessions);
    result
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HarvestSourceInfo {
    id: String,
    name: String,
    session_count: usize,
    available: bool,
    hint: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HarvestCandidate {
    id: String,
    title: String,
    body: String,
    suggested_topic_title: String,
    suggested_topic_id: Option<String>,
    source_label: String,
    selected: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HarvestExtractResult {
    candidates: Vec<HarvestCandidate>,
    used_ai: bool,
    provider_label: String,
    scanned_sessions: usize,
    warning: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ApprovedHarvestItem {
    title: String,
    body: String,
    topic_id: Option<String>,
    new_topic_title: Option<String>,
    source_label: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HarvestApplyResult {
    added_notes: usize,
    created_topics: usize,
    skipped_duplicates: usize,
}

struct ProviderContext {
    binary: &'static str,
    label: &'static str,
    topics: Vec<(String, String)>,
    existing_titles: Vec<String>,
    options: crate::ai::ModelOptions,
}

fn provider_contexts(snapshot: &VaultSnapshot) -> Vec<ProviderContext> {
    let mut providers = [
        ("codex", "chatgpt", "Codex (ChatGPT)"),
        ("claude", "claude", "Claude Code"),
        ("gemini", "gemini", "Gemini"),
    ];
    let connection = |id: &str, alias: &str| {
        snapshot
            .settings
            .ai_connections
            .iter()
            .find(|c| c.enabled && (c.id == id || c.id == alias))
    };
    providers.sort_by_key(|(id, alias, _)| connection(id, alias).is_none());
    providers
        .into_iter()
        .map(|(binary, alias, label)| {
            let current = connection(binary, alias);
            let allowed = snapshot
                .topics
                .iter()
                .filter(|t| !t.private_by_default && current.is_some_and(|c| c.allows_topic(t)));
            ProviderContext {
                binary,
                label,
                options: crate::ai::ModelOptions::from_connection(current),
                topics: allowed
                    .clone()
                    .map(|t| (t.id.clone(), t.title.clone()))
                    .collect(),
                existing_titles: allowed
                    .flat_map(|t| &t.notes)
                    .map(|n| n.title.clone())
                    .collect(),
            }
        })
        .collect()
}

#[tauri::command]
pub(super) async fn scan_device_memories() -> Result<Vec<HarvestSourceInfo>> {
    let home = dirs::home_dir().ok_or("Не удалось найти домашнюю папку.")?;
    tauri::async_runtime::spawn_blocking(move || sources::inventory(&home))
        .await
        .map_err(|_| "Не удалось проверить источники чатов.".into())
}

#[tauri::command]
pub(super) async fn count_matching_sessions(
    source_ids: Vec<String>,
    max_sessions: Option<usize>,
    date_from: Option<String>,
    date_to: Option<String>,
) -> Result<HarvestCounts> {
    let home = dirs::home_dir().ok_or("Не удалось найти домашнюю папку.")?;
    let filter = sources::Filter::new(max_sessions, date_from.as_deref(), date_to.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || sources::counts(&home, &source_ids, &filter))
        .await
        .map_err(|_| "Не удалось подсчитать выбранные файлы.".into())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri exposes each flat argument to the webview.
pub(super) async fn extract_device_memories(
    app_handle: AppHandle,
    state: State<'_, Shared>,
    source_ids: Vec<String>,
    use_ai: bool,
    max_sessions: Option<usize>,
    date_from: Option<String>,
    date_to: Option<String>,
    run_id: Option<String>,
) -> Result<HarvestExtractResult> {
    let home = dirs::home_dir().ok_or("Не удалось найти домашнюю папку.")?;
    let filter = sources::Filter::new(max_sessions, date_from.as_deref(), date_to.as_deref())?;
    let vault_context = with_services(state, move |s| {
        let snapshot = s
            .vault
            .snapshot()
            .map_err(|_| "Не удалось прочитать темы памяти.")?;
        let contexts = if use_ai {
            provider_contexts(&snapshot)
        } else {
            vec![]
        };
        let topics: Vec<_> = snapshot
            .topics
            .into_iter()
            .map(|t| (t.id, t.title))
            .collect();
        Ok((topics, contexts))
    })
    .await;
    // A temporarily unreadable vault should not prevent a local preview.
    let vault_unavailable = vault_context.is_err();
    let (topics, contexts) = vault_context.unwrap_or_default();
    // Release the service lock before disk scanning and CLI timeouts.
    tauri::async_runtime::spawn_blocking(move || {
        let files = sources::files(&home, &source_ids, &filter);
        let mut result = harvest(
            &home,
            &files,
            &topics,
            &contexts,
            use_ai && !vault_unavailable,
            run_id.as_deref(),
            |progress| {
                let _ = app_handle.emit("harvest-progress", progress);
            },
        );
        if vault_unavailable {
            result.warning =
                Some("Не удалось прочитать темы памяти. Карточки подготовлены на этом Mac.".into());
        }
        result
    })
    .await
    .map_err(|_| "Не удалось завершить разбор чатов.".into())
}

fn icon_for_topic(title: &str) -> &'static str {
    match title.to_lowercase().as_str() {
        "о себе" => "house",
        "мои проекты" => "🚀",
        "предпочтения" => "lightbulb",
        "текущие задачи" => "compass",
        _ => "layers",
    }
}

fn apply(vault: &Vault, items: &[ApprovedHarvestItem]) -> Result<HarvestApplyResult> {
    let mut topics = vault
        .list_topics()
        .map_err(|_| "Не удалось проверить темы памяти.")?;
    // Validate the entire review, including stale selections, before the first write.
    for item in items {
        if item.title.trim().is_empty()
            || item.title.trim().chars().count() > 90
            || item.body.trim().is_empty()
        {
            return Err("Проверьте текст карточек и заголовки длиной до 90 символов.".into());
        }
        match (
            &item.topic_id,
            item.new_topic_title.as_deref().map(str::trim),
        ) {
            (Some(id), None) if topics.iter().any(|t| &t.id == id) => {}
            (None, Some(title)) if !title.is_empty() => {}
            _ => return Err("Тема недоступна. Выберите тему для каждой карточки.".into()),
        }
    }
    let mut result = HarvestApplyResult::default();
    for item in items {
        let topic_index = match &item.topic_id {
            Some(id) => topics
                .iter()
                .position(|t| &t.id == id)
                .ok_or("Тема недоступна.")?,
            None => {
                let title = item.new_topic_title.as_deref().unwrap_or_default().trim();
                let key = title.to_lowercase();
                match topics
                    .iter()
                    .position(|t| t.title.trim().to_lowercase() == key)
                {
                    Some(index) => index,
                    None => {
                        let topic = vault
                            .create_topic_custom(title, "Мои темы", icon_for_topic(title), false)
                            .map_err(|_| "Не удалось создать тему. Можно повторить сохранение.")?;
                        topics.push(topic);
                        result.created_topics += 1;
                        topics.len() - 1
                    }
                }
            }
        };
        let topic = &mut topics[topic_index];
        let title = item.title.trim();
        if topic.notes.iter().any(|note| note.title == title) {
            result.skipped_duplicates += 1;
            continue;
        }
        let note = vault
            .create_note(&topic.id, title, item.body.trim(), item.source_label.trim())
            .map_err(|_| {
                "Не удалось сохранить все записи. При повторе сохранённые карточки будут пропущены."
            })?;
        topic.notes.push(note);
        result.added_notes += 1;
    }
    Ok(result)
}

#[tauri::command]
pub(super) async fn apply_harvested_memories(
    state: State<'_, Shared>,
    items: Vec<ApprovedHarvestItem>,
) -> Result<HarvestApplyResult> {
    with_services(state, move |s| apply(&s.vault, &items)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, topic: &str) -> ApprovedHarvestItem {
        ApprovedHarvestItem {
            title: title.into(),
            body: "Согласовать сроки макета.".into(),
            topic_id: None,
            new_topic_title: Some(topic.into()),
            source_label: "Codex · 1 чат".into(),
        }
    }

    #[test]
    fn review_is_retryable_and_deduplicates_only_within_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let mut existing = card("Макет", "Проект");
        existing.topic_id = Some("today".into());
        existing.new_topic_title = None;
        let items = [card("Макет", "Проект"), card("Макет", "ПРОЕКТ"), existing];
        let result = apply(&vault, &items).unwrap();
        assert_eq!(
            (
                result.added_notes,
                result.created_topics,
                result.skipped_duplicates
            ),
            (2, 1, 1)
        );
        let repeat = apply(&vault, &items).unwrap();
        assert_eq!(
            (
                repeat.added_notes,
                repeat.created_topics,
                repeat.skipped_duplicates
            ),
            (0, 0, 3)
        );
        let note = vault
            .get_topic("today")
            .unwrap()
            .unwrap()
            .notes
            .pop()
            .unwrap();
        assert_eq!(note.body, items[2].body);
        assert_eq!(note.source, items[2].source_label);
    }

    #[test]
    fn local_preview_only_writes_the_edited_approved_card() {
        let home = tempfile::tempdir().unwrap();
        let vault = Vault::open(home.path().join("memory")).unwrap();
        let dir = home.path().join(".claude/projects/example");
        std::fs::create_dir_all(&dir).unwrap();
        let record = serde_json::json!({
            "type":"user", "cwd":"/example/planner",
            "message":{"content":"Запланировать встречу редакторов на пятницу, token=EXAMPLE_TEST_VALUE."}
        });
        std::fs::write(dir.join("session.jsonl"), record.to_string()).unwrap();
        let info = sources::inventory(home.path());
        assert_eq!(
            info.iter()
                .find(|s| s.id == "claude")
                .unwrap()
                .session_count,
            1
        );
        let files = sources::files(home.path(), &["claude".into()], &sources::Filter::default());
        let preview = harvest(home.path(), &files, &[], &[], false, None, |_| {});
        assert_eq!(preview.scanned_sessions, 1);
        assert!(!preview.used_ai);
        assert!(!serde_json::to_string(&preview)
            .unwrap()
            .contains("EXAMPLE_TEST_VALUE"));
        assert!(vault.get_topic("today").unwrap().unwrap().notes.is_empty());
        let candidate = &preview.candidates[0];
        let approved = ApprovedHarvestItem {
            title: "Встреча редакторов".into(),
            body: "В пятницу обсудить план выпуска.".into(),
            topic_id: Some("today".into()),
            new_topic_title: None,
            source_label: candidate.source_label.clone(),
        };
        assert_eq!(apply(&vault, &[approved]).unwrap().added_notes, 1);
        let notes = vault.get_topic("today").unwrap().unwrap().notes;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Встреча редакторов");
        assert_eq!(notes[0].body, "В пятницу обсудить план выпуска.");
    }

    #[test]
    fn gemini_import_filters_each_user_turn_and_scrubs_both_formats() {
        use serde_json::json;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let transcript = home.join(".gemini/antigravity-cli/brain/one/.system_generated/logs");
        let chats = home.join(".gemini/tmp/sample/chats");
        std::fs::create_dir_all(&transcript).unwrap();
        std::fs::create_dir_all(&chats).unwrap();
        let date = "2026-01-02T12:00:00Z";
        let outside = "2026-01-05T12:00:00Z";
        let events = [
            json!({"type":"USER_INPUT","created_at":date,"content":"Подготовить макет token=FAKE_TEST_TOKEN"}),
            json!({"type":"USER_INPUT","created_at":outside,"content":"Пропустить старый запрос"}),
            json!({"type":"PLANNER_RESPONSE","created_at":date,"content":"Пропустить ответ помощника"}),
        ];
        std::fs::write(
            transcript.join("transcript.jsonl"),
            events
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let messages = [
            json!({"type":"user","content":[{"text":"Согласовать обложку"},{"text":"до пятницы api_key=FAKE_TEST_KEY"},{"inlineData":{"data":"Пропустить вложение"}}]}),
            json!({"type":"user","timestamp":outside,"content":"Пропустить старое решение"}),
            json!({"type":"gemini","timestamp":date,"content":"Пропустить ответ Gemini"}),
            json!({"type":"tool","timestamp":date,"content":"Пропустить вывод команды"}),
        ];
        std::fs::write(
            chats.join("chat.json"),
            json!({"sessionId":"two","messages":messages,"startTime":date}).to_string(),
        )
        .unwrap();
        std::fs::write(chats.join("unmatched.json"), json!({"sessionId":"three","messages":[{"type":"user","timestamp":outside,"content":"Пропустить весь разговор"}]}).to_string()).unwrap();

        let ids = ["gemini".into()];
        let found = sources::inventory(home)
            .into_iter()
            .find(|s| s.id == "gemini")
            .unwrap();
        assert_eq!(
            (found.name.as_str(), found.session_count, found.available),
            ("Gemini", 3, true)
        );
        let day = chrono::DateTime::parse_from_rfc3339(date)
            .unwrap()
            .with_timezone(&chrono::Local)
            .date_naive()
            .to_string();
        let filter = sources::Filter::new(None, Some(&day), Some(&day)).unwrap();
        let counts = sources::counts(home, &ids, &filter);
        assert_eq!((counts.total, counts.matching), (3, 2));
        let files = sources::files(home, &ids, &filter);
        let mut progress = Vec::new();
        let preview = harvest(home, &files, &[], &[], false, None, |p| {
            progress.push((p.stage, p.processed, p.total))
        });
        assert_eq!(preview.scanned_sessions, 2);
        for stage in [Stage::Reading, Stage::Redacting, Stage::Done] {
            assert!(progress.contains(&(stage, 2, 2)));
        }
        assert_eq!(preview.candidates.len(), 1);
        let card = &preview.candidates[0];
        assert_eq!(card.source_label, "Gemini · 2 чата");
        assert!(card.body.contains("Подготовить макет [скрыто]"));
        assert!(card
            .body
            .contains("Согласовать обложку до пятницы [скрыто]"));
        assert!(!card.body.contains("Пропустить") && !card.body.contains("FAKE_TEST"));
    }

    #[test]
    fn reports_actual_work_across_1400_files_even_when_one_disappears() {
        use std::{fs, time::Instant};
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join(".claude/projects/sample");
        fs::create_dir_all(&dir).unwrap();
        for i in 0..1400 {
            let json = serde_json::json!({"type":"user","cwd":"/demo/sample","message":{"content":format!("Вариант плана встречи {i}.") }});
            fs::write(dir.join(format!("{i}.jsonl")), json.to_string()).unwrap();
        }
        let start = Instant::now();
        let ids = ["claude".into()];
        for cap in [25, 50, 100, 500, 1400] {
            let filter = sources::Filter::new(Some(cap), None, None).unwrap();
            let count = sources::counts(temp.path(), &ids, &filter);
            assert_eq!((count.matching, count.total), (cap, 1400));
        }
        let files = sources::files(temp.path(), &ids, &sources::Filter::default());
        assert_eq!(files.len(), 1400);
        fs::remove_file(dir.join("639.jsonl")).unwrap();
        let mut events = Vec::new();
        let preview = harvest(
            temp.path(),
            &files,
            &[],
            &[],
            false,
            Some("test-run"),
            |p| {
                assert_eq!(p.total, 1400);
                assert_eq!(p.run_id, Some("test-run"));
                assert!(!p.label.is_empty());
                events.push((p.stage, p.processed));
            },
        );
        assert_eq!(preview.scanned_sessions, 1399);
        assert_eq!(preview.candidates.len(), 1);
        assert!(preview.candidates[0].source_label.contains("1399"));
        assert_eq!(events.first(), Some(&(Stage::Reading, 0)));
        assert!(events.contains(&(Stage::Redacting, 0)));
        assert!(events.contains(&(Stage::Synthesizing, 1399)));
        assert_eq!(events.last(), Some(&(Stage::Done, 1399)));
        assert!(events.len() < 220);
        assert!(events.iter().all(|e| e.1 <= 1399));
        for stage in [Stage::Reading, Stage::Redacting] {
            let counts: Vec<_> = events
                .iter()
                .filter(|e| e.0 == stage)
                .map(|e| e.1)
                .collect();
            assert!(counts.len() > 2 && counts.windows(2).all(|w| w[0] < w[1]));
        }
        eprintln!(
            "1400 synthetic files, five counts and local extraction: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn stale_review_does_not_partially_apply() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let invalid = ApprovedHarvestItem {
            topic_id: Some("deleted".into()),
            new_topic_title: None,
            ..card("Заметка", "Проект")
        };
        assert!(apply(&vault, &[card("Макет", "Проект"), invalid]).is_err());
        assert!(!vault
            .list_topics()
            .unwrap()
            .iter()
            .any(|t| t.title == "Проект"));
    }

    #[test]
    fn fallback_provider_has_no_access_to_other_connections_vault_titles() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        vault
            .create_note("home", "Личная запись", "Текст", "Тест")
            .unwrap();
        vault
            .create_note("today", "Общая запись", "Текст", "Тест")
            .unwrap();
        let mut snapshot = vault.snapshot().unwrap();
        for id in ["claude", "gemini"] {
            for connection in &mut snapshot.settings.ai_connections {
                connection.enabled = connection.id == id;
                if connection.enabled {
                    connection.allowed_topics = vec!["today".into(), "home".into()];
                }
            }
            let contexts = provider_contexts(&snapshot);
            assert_eq!(contexts[0].binary, id);
            assert_eq!(contexts[0].existing_titles, ["Общая запись"]);
            assert_eq!(contexts[0].topics.len(), 1);
            for other in &contexts[1..] {
                assert!(other.topics.is_empty() && other.existing_titles.is_empty());
            }
        }
    }
}
