use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{auth, now, ApiError, App, Body, Result};

const MAX_TITLE_CHARS: usize = 200;
const MAX_BODY_CHARS: usize = 5000;
const MAX_VERSION_CHARS: usize = 64;
const MAX_OS_CHARS: usize = 256;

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

    Ok((StatusCode::CREATED, Json(FeedbackResponse { ok: true, id })))
}
