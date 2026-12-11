use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{FromRequestParts, Path, State},
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse},
    Json,
};
use chrono::{Days, Duration, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{ApiError, App, Body, Result};

const MIN_ADMIN_TOKEN_LEN: usize = 16;
const COOKIE_NAME: &str = "bandito_admin";
const COOKIE_TTL_SECS: i64 = 604_800; // 7 days
const COOKIE_DOMAIN_PREFIX: &str = "bandito_admin_v1:";

pub(crate) fn normalize_token(raw: Option<String>) -> Option<Arc<String>> {
    let token = raw?;
    let trimmed = token.trim();
    if trimmed.len() < MIN_ADMIN_TOKEN_LEN {
        return None;
    }
    Some(Arc::new(trimmed.to_owned()))
}

pub(crate) fn token_from_env() -> Option<Arc<String>> {
    normalize_token(std::env::var("ADMIN_TOKEN").ok())
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn ct_eq_token(candidate: &str, expected: &str) -> bool {
    let a = Sha256::digest(candidate.as_bytes());
    let b = Sha256::digest(expected.as_bytes());
    ct_eq(&a, &b)
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut block_key = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        block_key[..32].copy_from_slice(&hashed);
    } else {
        block_key[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= block_key[i];
        opad[i] ^= block_key[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let mut out = [0u8; 32];
    out.copy_from_slice(&outer.finalize());
    out
}

fn sign_cookie(admin_token: &str, now_ts: i64) -> String {
    let exp = now_ts.saturating_add(COOKIE_TTL_SECS);
    let payload = format!("{COOKIE_DOMAIN_PREFIX}{exp}");
    let sig = hmac_sha256(admin_token.as_bytes(), payload.as_bytes());
    format!("{exp}.{}", hex::encode(sig))
}

fn verify_cookie(cookie_value: &str, admin_token: &str, now_ts: i64) -> bool {
    let Some((exp_str, sig_hex)) = cookie_value.split_once('.') else {
        return false;
    };
    let Ok(exp) = exp_str.parse::<i64>() else {
        return false;
    };
    if exp <= now_ts {
        return false;
    }
    let Ok(provided) = hex::decode(sig_hex) else {
        return false;
    };
    if provided.len() != 32 {
        return false;
    }
    let payload = format!("{COOKIE_DOMAIN_PREFIX}{exp_str}");
    let expected = hmac_sha256(admin_token.as_bytes(), payload.as_bytes());
    ct_eq(&provided, &expected)
}

fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

fn admin_disabled() -> ApiError {
    ApiError(StatusCode::SERVICE_UNAVAILABLE, "admin_disabled")
}

pub(crate) struct AdminAuth;

impl FromRequestParts<App> for AdminAuth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &App) -> Result<Self> {
        let Some(admin_token) = state.admin_token.as_deref() else {
            return Err(admin_disabled());
        };

        if let Some((scheme, candidate)) = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split_once(' '))
        {
            if scheme.eq_ignore_ascii_case("bearer") && ct_eq_token(candidate.trim(), admin_token) {
                return Ok(Self);
            }
        }

        if let Some(cookie) = extract_cookie(&parts.headers, COOKIE_NAME) {
            if verify_cookie(cookie, admin_token, Utc::now().timestamp()) {
                return Ok(Self);
            }
        }

        Err(ApiError::unauthorized())
    }
}

pub(crate) fn normalize_referer(raw: Option<&str>) -> String {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return "direct".to_owned();
    };
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .or_else(|| value.strip_prefix("//"))
        .unwrap_or(value);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
    // Strip optional userinfo and port.
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let normalized = host
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let stripped = normalized.strip_prefix("www.").unwrap_or(&normalized);
    if stripped.is_empty() {
        return "direct".to_owned();
    }
    stripped.chars().take(128).collect()
}

pub(crate) fn truncate_user_agent(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(256).collect())
}

pub(crate) async fn page() -> impl IntoResponse {
    (
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::HeaderName::from_static("x-robots-tag"),
                HeaderValue::from_static("noindex, nofollow"),
            ),
        ],
        Html(include_str!("../static/admin.html")),
    )
}

#[derive(Deserialize)]
pub(crate) struct LoginRequest {
    token: String,
}

#[derive(Serialize)]
pub(crate) struct OkResponse {
    ok: bool,
}

pub(crate) async fn login(
    State(app): State<App>,
    Body(req): Body<LoginRequest>,
) -> Result<impl IntoResponse> {
    let Some(admin_token) = app.admin_token.as_deref() else {
        return Err(admin_disabled());
    };
    if !ct_eq_token(req.token.trim(), admin_token) {
        return Err(ApiError::unauthorized());
    }
    let signed = sign_cookie(admin_token, Utc::now().timestamp());
    let cookie = format!(
        "{COOKIE_NAME}={signed}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age={COOKIE_TTL_SECS}"
    );
    let header_value = HeaderValue::from_str(&cookie).map_err(ApiError::internal)?;
    Ok((
        [(header::SET_COOKIE, header_value)],
        Json(OkResponse { ok: true }),
    ))
}

pub(crate) async fn logout() -> impl IntoResponse {
    let cookie = format!(
        "{COOKIE_NAME}=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0"
    );
    (
        [(
            header::SET_COOKIE,
            HeaderValue::from_str(&cookie).expect("static cookie header is valid"),
        )],
        Json(OkResponse { ok: true }),
    )
}

#[derive(Serialize)]
pub(crate) struct OverviewStats {
    total_users: i64,
    users_today: i64,
    users_7d: i64,
    total_downloads: i64,
    downloads_today: i64,
    downloads_7d: i64,
    active_sync_24h: i64,
    active_sync_7d: i64,
    total_devices: i64,
    total_storage_bytes: i64,
    total_feedback: i64,
    new_feedback: i64,
}

#[derive(Serialize)]
pub(crate) struct DailyPoint {
    date: String,
    downloads: i64,
    registrations: i64,
    active_syncs: i64,
}

#[derive(Serialize)]
pub(crate) struct ReferrerStat {
    source: String,
    count: i64,
}

#[derive(Serialize)]
pub(crate) struct AdminUserRow {
    id: String,
    email: String,
    display_name: String,
    created_at: String,
    device_count: i64,
    sync_version: i64,
    updated_at: Option<String>,
    payload_bytes: i64,
}

#[derive(Serialize)]
pub(crate) struct AdminFeedbackRow {
    id: String,
    user_email: Option<String>,
    kind: String,
    title: String,
    body: String,
    app_version: String,
    os_info: String,
    status: String,
    created_at: String,
}

#[derive(Serialize)]
pub(crate) struct AdminStatsResponse {
    overview: OverviewStats,
    daily_14d: Vec<DailyPoint>,
    referrers: Vec<ReferrerStat>,
    users: Vec<AdminUserRow>,
    feedback: Vec<AdminFeedbackRow>,
}

pub(crate) async fn stats(
    _auth: AdminAuth,
    State(app): State<App>,
) -> Result<Json<AdminStatsResponse>> {
    let now_utc = Utc::now();
    let today_date = now_utc.date_naive();
    let today_start = format!("{}T00:00:00.000Z", today_date.format("%Y-%m-%d"));
    let cutoff_24h = (now_utc - Duration::hours(24))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let cutoff_7d = (now_utc - Duration::days(7))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let start_14d_date = today_date
        .checked_sub_days(Days::new(13))
        .unwrap_or(today_date);
    let cutoff_14d = format!("{}T00:00:00.000Z", start_14d_date.format("%Y-%m-%d"));

    let mut day_keys = Vec::with_capacity(14);
    for offset in 0..14u64 {
        if let Some(d) = start_14d_date.checked_add_days(Days::new(offset)) {
            day_keys.push(d.format("%Y-%m-%d").to_string());
        }
    }

    let response = app
        .db
        .run(move |conn| {
            let total_users: i64 =
                conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
            let users_today: i64 = conn.query_row(
                "SELECT COUNT(*) FROM users WHERE created_at >= ?1",
                [&today_start],
                |r| r.get(0),
            )?;
            let users_7d: i64 = conn.query_row(
                "SELECT COUNT(*) FROM users WHERE created_at >= ?1",
                [&cutoff_7d],
                |r| r.get(0),
            )?;

            let total_downloads: i64 =
                conn.query_row("SELECT COUNT(*) FROM downloads", [], |r| r.get(0))?;
            let downloads_today: i64 = conn.query_row(
                "SELECT COUNT(*) FROM downloads WHERE created_at >= ?1",
                [&today_start],
                |r| r.get(0),
            )?;
            let downloads_7d: i64 = conn.query_row(
                "SELECT COUNT(*) FROM downloads WHERE created_at >= ?1",
                [&cutoff_7d],
                |r| r.get(0),
            )?;

            let active_sync_24h: i64 = conn.query_row(
                "SELECT COUNT(*) FROM vault_snapshots WHERE updated_at >= ?1",
                [&cutoff_24h],
                |r| r.get(0),
            )?;
            let active_sync_7d: i64 = conn.query_row(
                "SELECT COUNT(*) FROM vault_snapshots WHERE updated_at >= ?1",
                [&cutoff_7d],
                |r| r.get(0),
            )?;

            let total_devices: i64 =
                conn.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?;
            let total_storage_bytes: i64 = conn.query_row(
                "SELECT COALESCE(SUM(LENGTH(CAST(payload_json AS BLOB))), 0) FROM vault_snapshots",
                [],
                |r| r.get(0),
            )?;
            let total_feedback: i64 =
                conn.query_row("SELECT COUNT(*) FROM feedback", [], |r| r.get(0))?;
            let new_feedback: i64 = conn.query_row(
                "SELECT COUNT(*) FROM feedback WHERE status = 'new'",
                [],
                |r| r.get(0),
            )?;

            let mut dl_by_day: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT substr(created_at, 1, 10) AS day, COUNT(*) \
                     FROM downloads WHERE created_at >= ?1 GROUP BY day",
                )?;
                for row in stmt.query_map([&cutoff_14d], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })? {
                    let (day, count) = row?;
                    dl_by_day.insert(day, count);
                }
            }

            let mut reg_by_day: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT substr(created_at, 1, 10) AS day, COUNT(*) \
                     FROM users WHERE created_at >= ?1 GROUP BY day",
                )?;
                for row in stmt.query_map([&cutoff_14d], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })? {
                    let (day, count) = row?;
                    reg_by_day.insert(day, count);
                }
            }

            let mut sync_by_day: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT substr(updated_at, 1, 10) AS day, COUNT(*) \
                     FROM vault_snapshots WHERE updated_at >= ?1 GROUP BY day",
                )?;
                for row in stmt.query_map([&cutoff_14d], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })? {
                    let (day, count) = row?;
                    sync_by_day.insert(day, count);
                }
            }

            let daily_14d = day_keys
                .into_iter()
                .map(|date| DailyPoint {
                    downloads: *dl_by_day.get(&date).unwrap_or(&0),
                    registrations: *reg_by_day.get(&date).unwrap_or(&0),
                    active_syncs: *sync_by_day.get(&date).unwrap_or(&0),
                    date,
                })
                .collect();

            let referrers = {
                let mut stmt = conn.prepare(
                    "SELECT COALESCE(NULLIF(referer, ''), 'direct') AS source, COUNT(*) AS cnt \
                     FROM downloads GROUP BY source ORDER BY cnt DESC, source ASC LIMIT 12",
                )?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok(ReferrerStat {
                            source: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let users = {
                let mut stmt = conn.prepare(
                    "SELECT u.id, u.email, u.display_name, u.created_at, \
                            (SELECT COUNT(*) FROM sessions s WHERE s.user_id = u.id) AS device_count, \
                            COALESCE(v.version, 0) AS sync_version, \
                            v.updated_at, \
                            COALESCE(LENGTH(CAST(v.payload_json AS BLOB)), 0) AS payload_bytes \
                     FROM users u \
                     LEFT JOIN vault_snapshots v ON v.user_id = u.id \
                     ORDER BY u.created_at DESC \
                     LIMIT 50",
                )?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok(AdminUserRow {
                            id: r.get(0)?,
                            email: r.get(1)?,
                            display_name: r.get(2)?,
                            created_at: r.get(3)?,
                            device_count: r.get(4)?,
                            sync_version: r.get(5)?,
                            updated_at: r.get(6)?,
                            payload_bytes: r.get(7)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let feedback = {
                let mut stmt = conn.prepare(
                    "SELECT id, user_email, kind, title, body, app_version, os_info, status, created_at \
                     FROM feedback \
                     ORDER BY created_at DESC \
                     LIMIT 100",
                )?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok(AdminFeedbackRow {
                            id: r.get(0)?,
                            user_email: r.get(1)?,
                            kind: r.get(2)?,
                            title: r.get(3)?,
                            body: r.get(4)?,
                            app_version: r.get(5)?,
                            os_info: r.get(6)?,
                            status: r.get(7)?,
                            created_at: r.get(8)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            Ok(AdminStatsResponse {
                overview: OverviewStats {
                    total_users,
                    users_today,
                    users_7d,
                    total_downloads,
                    downloads_today,
                    downloads_7d,
                    active_sync_24h,
                    active_sync_7d,
                    total_devices,
                    total_storage_bytes,
                    total_feedback,
                    new_feedback,
                },
                daily_14d,
                referrers,
                users,
                feedback,
            })
        })
        .await?;

    Ok(Json(response))
}

#[derive(Deserialize)]
pub(crate) struct UpdateFeedbackStatusRequest {
    status: String,
}

#[derive(Serialize)]
pub(crate) struct UpdateFeedbackStatusResponse {
    ok: bool,
    id: String,
    status: String,
}

pub(crate) async fn update_feedback_status(
    _auth: AdminAuth,
    State(app): State<App>,
    Path(id): Path<String>,
    Body(req): Body<UpdateFeedbackStatusRequest>,
) -> Result<Json<UpdateFeedbackStatusResponse>> {
    let status = req.status.trim().to_ascii_lowercase();
    if !matches!(status.as_str(), "new" | "in_progress" | "done" | "dismissed") {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_feedback_status"));
    }
    let id_clone = id.clone();
    let status_clone = status.clone();
    let updated = app
        .db
        .write(move |conn| {
            let count = conn.execute(
                "UPDATE feedback SET status = ?1 WHERE id = ?2",
                params![status_clone, id_clone],
            )?;
            Ok(count)
        })
        .await?;
    if updated == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "not_found"));
    }
    Ok(Json(UpdateFeedbackStatusResponse {
        ok: true,
        id,
        status,
    }))
}

#[derive(Serialize)]
pub(crate) struct DeleteFeedbackResponse {
    ok: bool,
    id: String,
}

pub(crate) async fn delete_feedback(
    _auth: AdminAuth,
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<Json<DeleteFeedbackResponse>> {
    let id_clone = id.clone();
    let deleted = app
        .db
        .write(move |conn| {
            let count = conn.execute("DELETE FROM feedback WHERE id = ?1", [id_clone])?;
            Ok(count)
        })
        .await?;
    if deleted == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "not_found"));
    }
    Ok(Json(DeleteFeedbackResponse { ok: true, id }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc4231_vector() {
        // RFC 4231 Test Case 2: Key = "Jefe", Data = "what do ya want for nothing?"
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex::encode(mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn ct_eq_and_signed_cookies_validate_strictly() {
        let token = "super-secret-founder-token-123456";
        assert!(ct_eq_token(token, token));
        assert!(!ct_eq_token("wrong", token));
        assert!(!ct_eq_token("super-secret-founder-token-123457", token));

        let now_ts = 1_700_000_000;
        let cookie = sign_cookie(token, now_ts);
        assert!(verify_cookie(&cookie, token, now_ts + 10));
        assert!(!verify_cookie(&cookie, token, now_ts + COOKIE_TTL_SECS));
        assert!(!verify_cookie(&cookie, "other-secret-founder-token-123456", now_ts + 10));
        let tampered = format!("{cookie}0");
        assert!(!verify_cookie(&tampered, token, now_ts + 10));
    }

    #[test]
    fn normalize_token_enforces_minimum_length() {
        assert!(normalize_token(None).is_none());
        assert!(normalize_token(Some("short-15-chars!".into())).is_none());
        assert_eq!(
            normalize_token(Some("  exact-16-char-ok  ".into())).as_deref().map(String::as_str),
            Some("exact-16-char-ok")
        );
    }

    #[test]
    fn normalizes_referers_to_clean_hosts() {
        assert_eq!(normalize_referer(None), "direct");
        assert_eq!(normalize_referer(Some("   ")), "direct");
        assert_eq!(normalize_referer(Some("https://x.com/sysrootix/status/123")), "x.com");
        assert_eq!(normalize_referer(Some("https://t.co/abc123")), "t.co");
        assert_eq!(normalize_referer(Some("https://www.github.com/sysrootix/bandito-dev")), "github.com");
        assert_eq!(normalize_referer(Some("https://bandito.dev:443/?ref=nav")), "bandito.dev");
    }
}
