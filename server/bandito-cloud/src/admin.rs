use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{FromRequestParts, Path, Query, State},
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

pub(crate) fn extract_client_ip(headers: &HeaderMap) -> &str {
    if let Some(xff) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
    {
        if let Some(first) = xff.split(',').next().map(str::trim).filter(|s| !s.is_empty()) {
            return first;
        }
    }
    if let Some(real_ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return real_ip;
    }
    ""
}

pub(crate) fn compute_visitor_hash(date_yyyy_mm_dd: &str, client_ip: &str, user_agent: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(date_yyyy_mm_dd.as_bytes());
    hasher.update(b"|");
    hasher.update(client_ip.as_bytes());
    hasher.update(b"|");
    hasher.update(user_agent.as_bytes());
    hex::encode(hasher.finalize())
}

pub(crate) fn normalize_utm_source(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned: String = trimmed
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

pub(crate) fn extract_utm_source(raw_query: Option<&str>) -> Option<String> {
    let query = raw_query?;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k.eq_ignore_ascii_case("utm_source") {
            let decoded = percent_decode_simple(v);
            return normalize_utm_source(Some(&decoded));
        }
    }
    None
}

fn percent_decode_simple(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn parse_os(user_agent: Option<&str>) -> &'static str {
    let Some(ua) = user_agent else {
        return "Other";
    };
    let lower = ua.to_ascii_lowercase();
    if lower.contains("iphone")
        || lower.contains("ipad")
        || lower.contains("ipod")
        || lower.contains("cpu os")
        || lower.contains("crios")
        || lower.contains("fxios")
    {
        "iOS"
    } else if lower.contains("android") {
        "Android"
    } else if lower.contains("macintosh")
        || lower.contains("mac os x")
        || lower.contains("macos")
        || lower.contains("darwin")
    {
        "macOS"
    } else if lower.contains("windows") || lower.contains("win64") || lower.contains("win32") {
        "Windows"
    } else if lower.contains("linux")
        || lower.contains("ubuntu")
        || lower.contains("fedora")
        || lower.contains("x11")
    {
        "Linux"
    } else {
        "Other"
    }
}

pub(crate) fn parse_lang(accept_language: Option<&str>) -> String {
    let Some(raw) = accept_language else {
        return "other".to_owned();
    };
    for part in raw.split(',') {
        let tag = part.split(';').next().unwrap_or("").trim();
        if tag.is_empty() || tag == "*" {
            continue;
        }
        let primary = tag.split(['-', '_']).next().unwrap_or("").trim();
        if primary.len() == 2 && primary.bytes().all(|b| b.is_ascii_alphabetic()) {
            return primary.to_ascii_lowercase();
        }
    }
    "other".to_owned()
}

pub(crate) fn detect_bot(user_agent: Option<&str>) -> Option<String> {
    let ua = user_agent?.trim();
    if ua.is_empty() {
        return None;
    }
    let lower = ua.to_ascii_lowercase();
    const KNOWN_BOTS: &[(&str, &str)] = &[
        ("gptbot", "GPTBot"),
        ("oai-searchbot", "OAI-SearchBot"),
        ("chatgpt-user", "ChatGPT-User"),
        ("claudebot", "ClaudeBot"),
        ("claude-web", "Claude-Web"),
        ("anthropic-ai", "Anthropic-AI"),
        ("perplexitybot", "PerplexityBot"),
        ("perplexity-user", "Perplexity-User"),
        ("google-extended", "Google-Extended"),
        ("googlebot", "Googlebot"),
        ("bingbot", "Bingbot"),
        ("yandexbot", "YandexBot"),
        ("duckduckbot", "DuckDuckBot"),
        ("applebot", "Applebot"),
        ("telegrambot", "TelegramBot"),
        ("twitterbot", "Twitterbot"),
        ("discordbot", "Discordbot"),
        ("slackbot", "Slackbot"),
        ("linkedinbot", "LinkedInBot"),
        ("facebookexternalhit", "MetaBot"),
        ("meta-externalagent", "MetaBot"),
        ("whatsapp", "WhatsApp"),
        ("ahrefsbot", "AhrefsBot"),
        ("semrushbot", "SemrushBot"),
        ("bytespider", "Bytespider"),
    ];
    for &(needle, label) in KNOWN_BOTS {
        if lower.contains(needle) {
            return Some(label.to_owned());
        }
    }
    if lower.contains("bot")
        || lower.contains("crawler")
        || lower.contains("spider")
        || lower.contains("slurp")
        || ["curl", "wget", "headless", "health", "probe", "uptime", "monitoring",
            "pingdom", "python-requests", "go-http-client", "httpclient", "httpie"]
            .iter().any(|marker| lower.contains(marker))
        || (lower.contains("iphone") && lower.contains("13_2_3"))
    {
        return Some("Other Bot".to_owned());
    }
    None
}

pub(crate) async fn record_page_view(
    app: &App,
    path: &'static str,
    headers: &HeaderMap,
    raw_query: Option<&str>,
) {
    let now_utc = Utc::now();
    let date_key = now_utc.date_naive().format("%Y-%m-%d").to_string();
    let created_at = now_utc.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let ua_raw = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let client_ip = extract_client_ip(headers);
    let visitor_hash = compute_visitor_hash(&date_key, client_ip, ua_raw.unwrap_or(""));
    let referer = normalize_referer(headers.get(header::REFERER).and_then(|v| v.to_str().ok()));
    let utm_source = extract_utm_source(raw_query);
    let os = parse_os(ua_raw).to_owned();
    let lang = parse_lang(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok()),
    );
    let bot_name = detect_bot(ua_raw);
    let is_bot: i64 = if bot_name.is_some() { 1 } else { 0 };

    if let Err(err) = app
        .db
        .write(move |conn| {
            conn.execute(
                "INSERT INTO page_views(path, visitor_hash, referer, utm_source, os, lang, is_bot, bot_name, created_at) \
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![path, visitor_hash, referer, utm_source, os, lang, is_bot, bot_name, created_at],
            )?;
            Ok(())
        })
        .await
    {
        tracing::warn!(error = %err, path, "failed to record page view");
    }
}

fn round_pct(numerator: i64, denominator: i64) -> f64 {
    if denominator <= 0 || numerator <= 0 {
        return 0.0;
    }
    ((numerator as f64 / denominator as f64) * 1000.0).round() / 10.0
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
    total_visits: i64,
    unique_visitors_today: i64,
    unique_visitors_7d: i64,
    visits_today: i64,
    visits_7d: i64,
    bot_visits_7d: i64,
    visit_to_download_pct: f64,
    download_to_reg_pct: f64,
}

#[derive(Clone, Serialize)]
pub(crate) struct DailyPoint {
    date: String,
    visits: i64,
    unique_visitors: i64,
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
pub(crate) struct PageStat {
    path: String,
    count: i64,
}

#[derive(Serialize)]
pub(crate) struct OsStat {
    os: String,
    count: i64,
}

#[derive(Serialize)]
pub(crate) struct PlatformStat {
    platform: String,
    count: i64,
}

#[derive(Serialize)]
pub(crate) struct LangStat {
    lang: String,
    count: i64,
}

#[derive(Serialize)]
pub(crate) struct BotStat {
    bot: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    period: Option<SitePeriod>,
    referrers: Vec<ReferrerStat>,
    traffic_sources: Vec<ReferrerStat>,
    top_pages: Vec<PageStat>,
    os_breakdown: Vec<OsStat>,
    download_platforms: Vec<PlatformStat>,
    lang_breakdown: Vec<LangStat>,
    ai_bots: Vec<BotStat>,
    users: Vec<AdminUserRow>,
    feedback: Vec<AdminFeedbackRow>,
}

#[derive(Deserialize)]
pub(crate) struct StatsQuery {
    days: Option<u64>,
}

#[derive(Serialize)]
struct SitePeriod {
    current: Vec<DailyPoint>,
    previous: Vec<DailyPoint>,
    bots: i64,
}

pub(crate) async fn stats(
    _auth: AdminAuth,
    State(app): State<App>,
    Query(query): Query<StatsQuery>,
) -> Result<Json<AdminStatsResponse>> {
    if !matches!(query.days, None | Some(7 | 14 | 30)) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_period"));
    }
    let now_utc = Utc::now();
    let today_date = now_utc.date_naive();
    let today_start = format!("{}T00:00:00.000Z", today_date.format("%Y-%m-%d"));
    let cutoff_24h = (now_utc - Duration::hours(24))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let cutoff_7d = (now_utc - Duration::days(7))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    // Keep the legacy all-time breakdowns for clients without a period.
    let days = query.days.unwrap_or(7);
    let start = today_date - Days::new(2 * days - 1);
    let history_cutoff = format!("{start}T00:00:00.000Z");
    let since = query.days.map_or_else(String::new, |n| {
        format!("{}T00:00:00.000Z", today_date - Days::new(n - 1))
    });
    let day_keys = (0..2 * days).map(move |i| (start + Days::new(i)).to_string());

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
                conn.query_row("SELECT COUNT(*) FROM active_sessions", [], |r| r.get(0))?;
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

            let total_visits: i64 = conn.query_row(
                "SELECT COUNT(*) FROM page_views WHERE is_bot = 0",
                [],
                |r| r.get(0),
            )?;
            let visits_today: i64 = conn.query_row(
                "SELECT COUNT(*) FROM page_views WHERE is_bot = 0 AND created_at >= ?1",
                [&today_start],
                |r| r.get(0),
            )?;
            let visits_7d: i64 = conn.query_row(
                "SELECT COUNT(*) FROM page_views WHERE is_bot = 0 AND created_at >= ?1",
                [&cutoff_7d],
                |r| r.get(0),
            )?;
            let unique_visitors_today: i64 = conn.query_row(
                "SELECT COUNT(DISTINCT visitor_hash) FROM page_views WHERE is_bot = 0 AND created_at >= ?1",
                [&today_start],
                |r| r.get(0),
            )?;
            let unique_visitors_7d: i64 = conn.query_row(
                "SELECT COUNT(DISTINCT visitor_hash) FROM page_views WHERE is_bot = 0 AND created_at >= ?1",
                [&cutoff_7d],
                |r| r.get(0),
            )?;
            let bot_visits_7d: i64 = conn.query_row(
                "SELECT COUNT(*) FROM page_views WHERE is_bot = 1 AND created_at >= ?1",
                [&cutoff_7d],
                |r| r.get(0),
            )?;
            let visit_to_download_pct = round_pct(total_downloads, total_visits);
            let download_to_reg_pct = round_pct(total_users, total_downloads);

            let mut visits_by_day: HashMap<String, (i64, i64)> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT substr(created_at, 1, 10) AS day, COUNT(*), COUNT(DISTINCT visitor_hash) \
                     FROM page_views WHERE is_bot = 0 AND created_at >= ?1 GROUP BY day",
                )?;
                for row in stmt.query_map([&history_cutoff], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })? {
                    let (day, count, unique) = row?;
                    visits_by_day.insert(day, (count, unique));
                }
            }

            let mut dl_by_day: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT substr(created_at, 1, 10) AS day, COUNT(*) \
                     FROM downloads WHERE created_at >= ?1 GROUP BY day",
                )?;
                for row in stmt.query_map([&history_cutoff], |r| {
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
                for row in stmt.query_map([&history_cutoff], |r| {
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
                for row in stmt.query_map([&history_cutoff], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })? {
                    let (day, count) = row?;
                    sync_by_day.insert(day, count);
                }
            }

            let history: Vec<DailyPoint> = day_keys
                .map(|date| {
                    let (visits, unique_visitors) =
                        visits_by_day.get(&date).copied().unwrap_or((0, 0));
                    DailyPoint {
                        visits,
                        unique_visitors,
                        downloads: *dl_by_day.get(&date).unwrap_or(&0),
                        registrations: *reg_by_day.get(&date).unwrap_or(&0),
                        active_syncs: *sync_by_day.get(&date).unwrap_or(&0),
                        date,
                    }
                })
                .collect();

            let daily_14d = history[history.len() - 14..].to_vec();
            let period = if query.days.is_some() {
                let (previous, current) = history.split_at(days as usize);
                let bots = conn.query_row(
                    "SELECT COUNT(*) FROM page_views WHERE is_bot = 1 AND created_at >= ?1",
                    [&since],
                    |r| r.get(0),
                )?;
                Some(SitePeriod {
                    current: current.to_vec(),
                    previous: previous.to_vec(),
                    bots,
                })
            } else {
                None
            };

            let referrers = {
                let mut stmt = conn.prepare(
                    "SELECT COALESCE(NULLIF(referer, ''), 'direct') AS source, COUNT(*) AS cnt \
                     FROM downloads WHERE created_at >= ?1 GROUP BY source ORDER BY cnt DESC, source ASC LIMIT 12",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(ReferrerStat {
                            source: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let traffic_sources = {
                let mut stmt = conn.prepare(
                    "SELECT COALESCE(NULLIF(utm_source, ''), NULLIF(referer, ''), 'direct') AS source, COUNT(*) AS cnt \
                     FROM page_views WHERE is_bot = 0 AND created_at >= ?1 \
                     GROUP BY source ORDER BY cnt DESC, source ASC LIMIT 12",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(ReferrerStat {
                            source: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let top_pages = {
                let mut stmt = conn.prepare(
                    "SELECT path, COUNT(*) AS cnt \
                     FROM page_views WHERE is_bot = 0 AND created_at >= ?1 \
                     GROUP BY path ORDER BY cnt DESC, path ASC LIMIT 12",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(PageStat {
                            path: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let os_breakdown = {
                let mut stmt = conn.prepare(
                    "SELECT os, COUNT(*) AS cnt \
                     FROM page_views WHERE is_bot = 0 AND created_at >= ?1 \
                     GROUP BY os ORDER BY cnt DESC, os ASC LIMIT 10",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(OsStat {
                            os: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let download_platforms = {
                let mut stmt = conn.prepare(
                    "SELECT COALESCE(NULLIF(platform, ''), 'unknown') AS platform, COUNT(*) AS cnt \
                     FROM downloads WHERE created_at >= ?1 \
                     GROUP BY platform ORDER BY cnt DESC, platform ASC LIMIT 10",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(PlatformStat {
                            platform: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let lang_breakdown = {
                let mut stmt = conn.prepare(
                    "SELECT lang, COUNT(*) AS cnt \
                     FROM page_views WHERE is_bot = 0 AND created_at >= ?1 \
                     GROUP BY lang ORDER BY cnt DESC, lang ASC LIMIT 12",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(LangStat {
                            lang: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let ai_bots = {
                let mut stmt = conn.prepare(
                    "SELECT COALESCE(NULLIF(bot_name, ''), 'Other Bot') AS bot, COUNT(*) AS cnt \
                     FROM page_views WHERE is_bot = 1 AND created_at >= ?1 \
                     GROUP BY bot ORDER BY cnt DESC, bot ASC LIMIT 12",
                )?;
                let rows = stmt
                    .query_map([&since], |r| {
                        Ok(BotStat {
                            bot: r.get(0)?,
                            count: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };

            let users = {
                let mut stmt = conn.prepare(
                    "SELECT u.id, u.email, u.display_name, u.created_at, \
                            (SELECT COUNT(*) FROM active_sessions s WHERE s.user_id = u.id) AS device_count, \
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
                    total_visits,
                    unique_visitors_today,
                    unique_visitors_7d,
                    visits_today,
                    visits_7d,
                    bot_visits_7d,
                    visit_to_download_pct,
                    download_to_reg_pct,
                },
                daily_14d,
                period,
                referrers,
                traffic_sources,
                top_pages,
                os_breakdown,
                download_platforms,
                lang_breakdown,
                ai_bots,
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

    #[test]
    fn parses_os_from_user_agent() {
        assert_eq!(
            parse_os(Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36")),
            "macOS"
        );
        assert_eq!(
            parse_os(Some("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15")),
            "iOS"
        );
        assert_eq!(
            parse_os(Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")),
            "Windows"
        );
        assert_eq!(
            parse_os(Some("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36")),
            "Android"
        );
        assert_eq!(
            parse_os(Some("Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:131.0) Gecko/20100101 Firefox/131.0")),
            "Linux"
        );
        assert_eq!(parse_os(None), "Other");
        assert_eq!(parse_os(Some("curl/8.7.1")), "Other");
    }

    #[test]
    fn parses_primary_lang_from_accept_language() {
        assert_eq!(parse_lang(Some("ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7")), "ru");
        assert_eq!(parse_lang(Some("en-US,en;q=0.9")), "en");
        assert_eq!(parse_lang(Some("de;q=0.8, en;q=0.7")), "de");
        assert_eq!(parse_lang(Some("zh-CN,zh;q=0.9")), "zh");
        assert_eq!(parse_lang(Some("*")), "other");
        assert_eq!(parse_lang(Some("")), "other");
        assert_eq!(parse_lang(None), "other");
    }

    #[test]
    fn detects_ai_crawlers_and_generic_bots() {
        assert_eq!(detect_bot(Some("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; GPTBot/1.2)")).as_deref(), Some("GPTBot"));
        assert_eq!(detect_bot(Some("OAI-SearchBot/1.0; +https://openai.com/searchbot")).as_deref(), Some("OAI-SearchBot"));
        assert_eq!(detect_bot(Some("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; ChatGPT-User/1.0")).as_deref(), Some("ChatGPT-User"));
        assert_eq!(detect_bot(Some("ClaudeBot/1.0; +claudebot@anthropic.com")).as_deref(), Some("ClaudeBot"));
        assert_eq!(detect_bot(Some("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; PerplexityBot/1.0")).as_deref(), Some("PerplexityBot"));
        assert_eq!(detect_bot(Some("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)")).as_deref(), Some("Googlebot"));
        assert_eq!(detect_bot(Some("Mozilla/5.0 (compatible; bingbot/2.0)")).as_deref(), Some("Bingbot"));
        assert_eq!(detect_bot(Some("Twitterbot/1.0")).as_deref(), Some("Twitterbot"));
        assert_eq!(detect_bot(Some("TelegramBot (like TwitterBot)")).as_deref(), Some("TelegramBot"));
        assert_eq!(detect_bot(Some("Mozilla/5.0 (compatible; Discordbot/2.0)")).as_deref(), Some("Discordbot"));
        assert_eq!(detect_bot(Some("CustomCrawler/1.0")).as_deref(), Some("Other Bot"));
        assert_eq!(detect_bot(Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36")), None);
        assert_eq!(detect_bot(None), None);
    }

    #[test]
    fn extracts_utm_source_and_client_ip_safely() {
        assert_eq!(extract_utm_source(Some("foo=1&utm_source=Twitter&utm_medium=social")).as_deref(), Some("twitter"));
        assert_eq!(extract_utm_source(Some("utm_source=product%20hunt")).as_deref(), Some("producthunt"));
        assert_eq!(extract_utm_source(Some("ref=home")), None);
        assert_eq!(extract_utm_source(None), None);

        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.10, 10.0.0.1"));
        headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.5"));
        assert_eq!(extract_client_ip(&headers), "203.0.113.10");

        let mut headers2 = HeaderMap::new();
        headers2.insert("x-real-ip", HeaderValue::from_static("198.51.100.5"));
        assert_eq!(extract_client_ip(&headers2), "198.51.100.5");

        let h1 = compute_visitor_hash("2026-12-11", "203.0.113.10", "Mozilla/5.0");
        let h2 = compute_visitor_hash("2026-12-11", "203.0.113.10", "Mozilla/5.0");
        let h3 = compute_visitor_hash("2026-12-12", "203.0.113.10", "Mozilla/5.0");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1.len(), 64);
    }
}
