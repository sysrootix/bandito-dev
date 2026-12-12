use std::time::Duration;

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{auth, now, ApiError, App, Body, Result};

const MAX_TITLE_CHARS: usize = 200;
const MAX_BODY_CHARS: usize = 5000;
const MAX_VERSION_CHARS: usize = 64;
const MAX_OS_CHARS: usize = 256;
const TELEGRAM_MAX_TEXT_CHARS: usize = 3900;

#[derive(Deserialize)]
pub(crate) struct FeedbackRequest {
    pub kind: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub os_info: String,
}

#[derive(Serialize)]
pub(crate) struct FeedbackResponse {
    pub ok: bool,
    pub id: String,
}

fn cap_chars(value: &str, max: usize, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    trimmed.chars().take(max).collect()
}

pub(crate) async fn submit(
    State(app): State<App>,
    headers: HeaderMap,
    Body(req): Body<FeedbackRequest>,
) -> Result<(StatusCode, Json<FeedbackResponse>)> {
    let kind = req.kind.trim().to_ascii_lowercase();
    if kind != "bug" && kind != "idea" {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_feedback_kind"));
    }

    let title = req.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_feedback_title"));
    }

    let body = req.body.trim().to_owned();
    if body.is_empty() || body.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_feedback_body"));
    }

    let app_version = cap_chars(&req.app_version, MAX_VERSION_CHARS, "unknown");
    let os_info = cap_chars(&req.os_info, MAX_OS_CHARS, "unknown");
    let user_email = auth::optional_user_email(&headers, &app).await?;
    let id = uuid::Uuid::new_v4().to_string();
    let created_at = now();
    let record_id = id.clone();
    let tg_payload = TelegramFeedback {
        id: id.clone(),
        kind: kind.clone(),
        title: title.clone(),
        body: body.clone(),
        user_email: user_email.clone(),
        app_version: app_version.clone(),
        os_info: os_info.clone(),
    };

    app.db
        .write(move |conn| {
            conn.execute(
                "INSERT INTO feedback(id, user_email, kind, title, body, app_version, os_info, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    record_id,
                    user_email,
                    kind,
                    title,
                    body,
                    app_version,
                    os_info,
                    created_at
                ],
            )?;
            Ok(())
        })
        .await?;

    maybe_forward_to_telegram(tg_payload);

    Ok((StatusCode::CREATED, Json(FeedbackResponse { ok: true, id })))
}

struct TelegramFeedback {
    id: String,
    kind: String,
    title: String,
    body: String,
    user_email: Option<String>,
    app_version: String,
    os_info: String,
}

fn format_telegram_message(item: &TelegramFeedback) -> String {
    let header = if item.kind == "bug" {
        "🐛 Bandito Bug"
    } else {
        "💡 Bandito Idea"
    };
    let user = item.user_email.as_deref().unwrap_or("anonymous");
    let full = format!(
        "{header}\n\n{}\n\n{}\n\nUser: {user}\nVersion: {}\nOS: {}\nID: {}",
        item.title, item.body, item.app_version, item.os_info, item.id
    );
    if full.chars().count() <= TELEGRAM_MAX_TEXT_CHARS {
        full
    } else {
        let mut truncated: String = full.chars().take(TELEGRAM_MAX_TEXT_CHARS - 1).collect();
        truncated.push('…');
        truncated
    }
}

pub(crate) fn read_telegram_config() -> Option<(String, String)> {
    let token = std::env::var("TELEGRAM_BOT_TOKEN").ok()?;
    let chat_id = std::env::var("TELEGRAM_CHAT_ID").ok()?;
    let token = token.trim();
    let chat_id = chat_id.trim();
    if token.is_empty() || chat_id.is_empty() {
        return None;
    }
    Some((token.to_owned(), chat_id.to_owned()))
}

fn maybe_forward_to_telegram(item: TelegramFeedback) {
    let Some((bot_token, chat_id)) = read_telegram_config() else {
        return;
    };
    let text = format_telegram_message(&item);
    send_telegram((bot_token, chat_id), text, item.id);
}

pub(crate) fn send_telegram(
    (bot_token, chat_id): (String, String),
    text: String,
    notification_id: String,
) {
    tokio::spawn(async move {
        let Ok(client) = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
        else {
            tracing::warn!(notification_id = %notification_id, "telegram client init failed");
            return;
        };
        let url = format!("https://api.telegram.org/bot{bot_token}/sendMessage");
        let response = client
            .post(url)
            .json(&json!({
                "chat_id": chat_id,
                "text": text,
                "disable_web_page_preview": true
            }))
            .send()
            .await;
        match response {
            Ok(resp) if resp.status().is_success() => {
                tracing::info!(notification_id = %notification_id, "sent telegram notification");
            }
            Ok(resp) => {
                tracing::warn!(
                    notification_id = %notification_id,
                    status = %resp.status(),
                    "telegram notification rejected"
                );
            }
            Err(_) => {
                // Intentionally omit reqwest::Error details so the bot token in the URL is never logged.
                tracing::warn!(
                    notification_id = %notification_id,
                    "telegram notification failed"
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bug_and_idea_messages_cleanly() {
        let bug = format_telegram_message(&TelegramFeedback {
            id: "fb-1".into(),
            kind: "bug".into(),
            title: "Crash on launch".into(),
            body: "Steps to reproduce".into(),
            user_email: Some("dev@example.org".into()),
            app_version: "1.2.0".into(),
            os_info: "macos aarch64".into(),
        });
        assert!(bug.starts_with("🐛 Bandito Bug\n\nCrash on launch"));
        assert!(bug.contains("User: dev@example.org"));
        assert!(bug.contains("Version: 1.2.0"));
        assert!(bug.contains("OS: macos aarch64"));

        let idea = format_telegram_message(&TelegramFeedback {
            id: "fb-2".into(),
            kind: "idea".into(),
            title: "Export to PDF".into(),
            body: "Would be handy".into(),
            user_email: None,
            app_version: "1.2.0".into(),
            os_info: "macos aarch64".into(),
        });
        assert!(idea.starts_with("💡 Bandito Idea\n\nExport to PDF"));
        assert!(idea.contains("User: anonymous"));
    }

    #[test]
    fn truncates_long_telegram_messages_to_safe_limit() {
        let msg = format_telegram_message(&TelegramFeedback {
            id: "fb-3".into(),
            kind: "bug".into(),
            title: "Huge log".into(),
            body: "Ж".repeat(5000),
            user_email: None,
            app_version: "1.2.0".into(),
            os_info: "macos".into(),
        });
        assert_eq!(msg.chars().count(), TELEGRAM_MAX_TEXT_CHARS);
        assert!(msg.ends_with('…'));
    }
}
