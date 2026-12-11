mod sources;
mod synthesis;

use crate::{with_services, Result, Shared};
use bandito_core::{model::VaultSnapshot, Vault};
use serde::{Deserialize, Serialize};
use tauri::State;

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
    topics: Vec<(String, String)>,
    existing_titles: Vec<String>,
}

fn provider_contexts(snapshot: &VaultSnapshot) -> Vec<ProviderContext> {
    let mut providers = [("codex", "chatgpt"), ("claude", "claude")];
    let connection = |id: &str, alias: &str| {
        snapshot
            .settings
            .ai_connections
            .iter()
            .find(|c| c.enabled && (c.id == id || c.id == alias))
    };
    providers.sort_by_key(|(id, alias)| connection(id, alias).is_none());
    providers
        .into_iter()
        .map(|(binary, alias)| {
            let current = connection(binary, alias);
            let allowed = snapshot.topics.iter().filter(|t| {
                !t.private_by_default && current.is_some_and(|c| c.allowed_topics.contains(&t.id))
            });
            ProviderContext {
                binary,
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
pub(super) async fn extract_device_memories(
    state: State<'_, Shared>,
    source_ids: Vec<String>,
    use_ai: bool,
) -> Result<HarvestExtractResult> {
    let home = dirs::home_dir().ok_or("Не удалось найти домашнюю папку.")?;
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
        let sessions = sources::read_sessions(&home, &source_ids);
        let mut result =
            synthesis::extract(&sessions, &topics, &contexts, use_ai && !vault_unavailable);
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
        let sessions = sources::read_sessions(home.path(), &["claude".into()]);
        let preview = synthesis::extract(&sessions, &[], &[], false);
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
        let claude = snapshot
            .settings
            .ai_connections
            .iter_mut()
            .find(|c| c.id == "claude")
            .unwrap();
        claude.enabled = true;
        claude.allowed_topics = vec!["today".into(), "home".into()];
        let contexts = provider_contexts(&snapshot);
        assert_eq!(contexts[0].binary, "claude");
        assert_eq!(contexts[0].existing_titles, ["Общая запись"]);
        assert_eq!(contexts[0].topics.len(), 1);
        assert!(contexts[1].topics.is_empty());
        assert!(contexts[1].existing_titles.is_empty());
    }
}
