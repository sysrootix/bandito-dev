mod admin;
mod auth;
mod db;
mod events;
mod feedback;
pub mod model;
pub mod oauth;
mod rate_limit;
mod sync;

#[cfg(feature = "client")]
pub mod client;

use axum::{
    extract::{
        rejection::JsonRejection, DefaultBodyLimit, FromRequest, Query, RawQuery, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{from_fn_with_state, Next},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use std::{
    fmt::Display,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, RwLock, Semaphore};
use tower_http::compression::{CompressionLayer, CompressionLevel};
use tower_http::{cors::CorsLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer};

pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024 * 1024;
// Allow generous JSON-escape headroom for large UTF-8 snapshots.
const MAX_PUSH_BODY: usize = 2 * MAX_PAYLOAD_BYTES + 4 * 1024 * 1024;
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/sysrootix/bandito-dev/releases?per_page=10";
const FALLBACK_RELEASES_URL: &str = "https://github.com/sysrootix/bandito-dev/releases/latest";
const RELEASE_CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlatformAsset {
    pub url: String,
    pub filename: String,
    pub size_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PlatformDownloads {
    pub macos_arm64: Option<PlatformAsset>,
    pub windows_exe: Option<PlatformAsset>,
    pub windows_msi: Option<PlatformAsset>,
    pub linux_appimage: Option<PlatformAsset>,
    pub linux_deb: Option<PlatformAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LatestRelease {
    pub version: Option<String>,
    pub tag: Option<String>,
    pub published_at: Option<String>,
    pub download_url: String,
    pub release_url: String,
    pub filename: Option<String>,
    pub size_bytes: Option<u64>,
    pub downloads: PlatformDownloads,
}

#[derive(Clone)]
struct CachedRelease {
    release: LatestRelease,
    fetched_at: Instant,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Deserialize, Default)]
struct DownloadQuery {
    os: Option<String>,
    format: Option<String>,
}

#[derive(Clone)]
struct App {
    limits: rate_limit::Limits,
    db: db::Db,
    changes: broadcast::Sender<events::VaultChanged>,
    google: Option<oauth::GoogleOAuth>,
    admin_token: Option<Arc<String>>,
    passwords: Arc<Semaphore>,
    dummy_hash: Arc<String>,
    http: reqwest::Client,
    releases_api_url: Arc<String>,
    release_cache: Arc<RwLock<Option<CachedRelease>>>,
}

#[derive(Debug)]
pub struct ApiError(StatusCode, &'static str);

impl ApiError {
    fn internal(err: impl Display) -> Self {
        tracing::error!(error = %err, "operation failed");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
    }

    fn unauthorized() -> Self {
        Self(StatusCode::UNAUTHORIZED, "unauthorized")
    }
}
impl Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.1, self.0)
    }
}
impl std::error::Error for ApiError {}
impl From<rusqlite::Error> for ApiError {
    fn from(err: rusqlite::Error) -> Self {
        Self::internal(err)
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
type Result<T> = std::result::Result<T, ApiError>;

struct Body<T>(T);
impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;
    async fn from_request(req: Request, state: &S) -> Result<Self> {
        tokio::time::timeout(
            std::time::Duration::from_secs(120),
            Json::<T>::from_request(req, state),
        )
        .await
        .map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "request_timeout"))?
        .map(|Json(v)| Self(v))
        .map_err(|e: JsonRejection| {
            ApiError(
                e.status(),
                match e.status() {
                    StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
                    StatusCode::UNSUPPORTED_MEDIA_TYPE => "expected_json",
                    _ => "invalid_json",
                },
            )
        })
    }
}

// Bound peak memory independently of how many clients are uploading.
async fn limit_uploads(
    State(slots): State<Arc<Semaphore>>,
    req: Request,
    next: Next,
) -> Result<Response> {
    let _slot = slots
        .try_acquire()
        .map_err(|_| ApiError(StatusCode::SERVICE_UNAVAILABLE, "server_busy"))?;
    Ok(next.run(req).await)
}

pub fn router(data_dir: &Path) -> Result<Router> {
    router_with_options(
        data_dir,
        oauth::routes::from_env()?,
        admin::token_from_env(),
        GITHUB_RELEASES_API,
    )
}

pub fn router_with_admin_token(data_dir: &Path, admin_token: Option<String>) -> Result<Router> {
    router_with_options(
        data_dir,
        oauth::routes::from_env()?,
        admin::normalize_token(admin_token),
        GITHUB_RELEASES_API,
    )
}

#[cfg(test)]
fn router_with_google(data_dir: &Path, google: Option<oauth::GoogleOAuth>) -> Result<Router> {
    router_with_options(data_dir, google, None, GITHUB_RELEASES_API)
}

fn router_with_options(
    data_dir: &Path,
    google: Option<oauth::GoogleOAuth>,
    admin_token: Option<Arc<String>>,
    releases_api_url: &str,
) -> Result<Router> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(ApiError::internal)?;
    let state = App {
        google,
        admin_token,
        limits: Default::default(),
        db: db::Db::new(data_dir)?,
        changes: broadcast::channel(256).0,
        passwords: Arc::new(Semaphore::new(2)),
        dummy_hash: Arc::new(auth::hash_password(&uuid::Uuid::new_v4().to_string())?),
        http,
        releases_api_url: Arc::new(releases_api_url.to_owned()),
        release_cache: Arc::new(RwLock::new(None)),
    };
    let pull = get(sync::pull).layer(CompressionLayer::new().quality(CompressionLevel::Fastest));
    let push = post(sync::push)
        .put(sync::push)
        .layer(DefaultBodyLimit::max(MAX_PUSH_BODY))
        .layer(from_fn_with_state(
            Arc::new(Semaphore::new(2)),
            limit_uploads,
        ));
    let api = Router::new()
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/feedback", post(feedback::submit))
        .route_layer(from_fn_with_state(state.limits.clone(), rate_limit::guard))
        .route("/devices/{id}", delete(auth::revoke))
        .route("/sync/revisions", get(sync::revisions))
        .route("/sync/restore/{version}", post(sync::restore))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/oauth/google/config", get(oauth::routes::config))
        .route("/oauth/google/exchange", post(oauth::routes::exchange))
        .route("/oauth/google/refresh", post(oauth::routes::refresh))
        .route("/latest-release", get(latest_release))
        .route("/admin/login", post(admin::login))
        .route("/admin/logout", post(admin::logout))
        .route("/admin/stats", get(admin::stats))
        .route(
            "/admin/feedback/{id}/status",
            post(admin::update_feedback_status),
        )
        .route("/admin/feedback/{id}", delete(admin::delete_feedback))
        .route("/events", get(events::subscribe))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .route("/sync/pull", pull.clone())
        .route("/sync/push", push.clone())
        .route("/vault", pull.merge(push))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));
    Ok(Router::new()
        .route(
            "/",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/", &headers, query.as_deref()).await;
                Html(include_str!(concat!(env!("OUT_DIR"), "/en.html")))
            }),
        )
        .route("/ru", get(|| async { axum::response::Redirect::permanent("/ru/") }))
        .route(
            "/ru/",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/ru/", &headers, query.as_deref()).await;
                Html(include_str!(concat!(env!("OUT_DIR"), "/ru.html")))
            }),
        )
        .route_layer(CompressionLayer::new())
        .route("/admin", get(admin::page))
        .route("/download", get(download_latest))
        .route(
            "/llms.txt",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/llms.txt", &headers, query.as_deref()).await;
                (
                    [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
                    include_str!("../static/llms.txt"),
                )
            }),
        )
        .route(
            "/llms-full.txt",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/llms-full.txt", &headers, query.as_deref()).await;
                (
                    [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
                    include_str!("../static/llms-full.txt"),
                )
            }),
        )
        .route("/robots.txt", get(|| async {
            ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], include_str!("../static/robots.txt"))
        }))
        .route("/sitemap.xml", get(|| async {
            ([(header::CONTENT_TYPE, "application/xml; charset=utf-8")], include_str!("../static/sitemap.xml"))
        }))
        .route("/og-image.jpg", get(|| async {
            (
                [
                    (header::CONTENT_TYPE, "image/jpeg"),
                    (header::CACHE_CONTROL, "public, max-age=86400"),
                ],
                include_bytes!("../static/og-image.jpg").as_slice(),
            )
        }))
        .route(
            "/policy",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/policy", &headers, query.as_deref()).await;
                Html(include_str!("../static/policy.html"))
            }),
        )
        .route(
            "/service",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/service", &headers, query.as_deref()).await;
                Html(include_str!("../static/service.html"))
            }),
        )
        .route("/legal.css", get(|| async {
            ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../static/legal.css"))
        }))
        .route("/bandito-avatar.png", get(|| async {
            ([(header::CONTENT_TYPE, "image/png")], include_bytes!("../static/bandito-avatar.png").as_slice())
        }))
        .route("/health", get(|| async { Json(json!({"ok": true, "service": "bandito-cloud", "version": env!("CARGO_PKG_VERSION")})) }))
        .nest("/api/v1", api)
        .fallback(|| async { ApiError(StatusCode::NOT_FOUND, "not_found") })
        .method_not_allowed_fallback(|| async { ApiError(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed") })
        .layer(CorsLayer::new()
            .allow_origin(HeaderValue::from_static("https://bandito.dev"))
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::CONTENT_ENCODING]))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &Request| {
            tracing::info_span!("http", method = %req.method(), route = req.extensions().get::<axum::extract::MatchedPath>().map(|p| p.as_str()).unwrap_or("unmatched"))
        }))
        .with_state(state))
}

fn fallback_release() -> LatestRelease {
    LatestRelease {
        version: None,
        tag: None,
        published_at: None,
        download_url: FALLBACK_RELEASES_URL.to_owned(),
        release_url: FALLBACK_RELEASES_URL.to_owned(),
        filename: None,
        size_bytes: None,
        downloads: PlatformDownloads::default(),
    }
}

fn to_platform_asset(asset: &GithubAsset) -> PlatformAsset {
    PlatformAsset {
        url: asset.browser_download_url.clone(),
        filename: asset.name.clone(),
        size_bytes: asset.size,
    }
}

fn match_platform_downloads(assets: &[GithubAsset]) -> PlatformDownloads {
    let macos_arm64 = assets
        .iter()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".dmg") && (lower.contains("aarch64") || lower.contains("arm64"))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
        })
        .map(to_platform_asset);

    let windows_exe = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
        .map(to_platform_asset);

    let windows_msi = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
        .map(to_platform_asset);

    let linux_appimage = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".appimage"))
        .map(to_platform_asset);

    let linux_deb = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".deb"))
        .map(to_platform_asset);

    PlatformDownloads {
        macos_arm64,
        windows_exe,
        windows_msi,
        linux_appimage,
        linux_deb,
    }
}

fn select_latest_release(releases: &[GithubRelease]) -> Option<LatestRelease> {
    let release = releases
        .iter()
        .find(|r| !r.draft && !r.assets.is_empty())
        .or_else(|| releases.iter().find(|r| !r.draft))?;
    let downloads = match_platform_downloads(&release.assets);

    let release_url = if release.html_url.trim().is_empty() {
        FALLBACK_RELEASES_URL.to_owned()
    } else {
        release.html_url.clone()
    };
    let primary = downloads.macos_arm64.as_ref();
    let download_url = primary
        .map(|a| a.url.clone())
        .unwrap_or_else(|| release_url.clone());
    let filename = primary.map(|a| a.filename.clone());
    let size_bytes = primary.and_then(|a| a.size_bytes);
    let tag = release.tag_name.clone();
    let version = tag.strip_prefix('v').unwrap_or(&tag).to_owned();

    Some(LatestRelease {
        version: Some(version),
        tag: Some(tag),
        published_at: release.published_at.clone(),
        download_url,
        release_url,
        filename,
        size_bytes,
        downloads,
    })
}

fn resolve_download_os(query_os: Option<&str>, user_agent: Option<&str>) -> &'static str {
    if let Some(raw) = query_os.map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "windows" | "win" | "win64" | "win32" => return "windows",
            "linux" | "ubuntu" | "debian" => return "linux",
            "macos" | "mac" | "darwin" | "osx" => return "macos",
            _ => {}
        }
    }
    if let Some(ua) = user_agent {
        let lower = ua.to_ascii_lowercase();
        if lower.contains("windows") || lower.contains("win64") || lower.contains("win32") {
            return "windows";
        }
        if (lower.contains("linux")
            || lower.contains("ubuntu")
            || lower.contains("fedora")
            || lower.contains("x11"))
            && !lower.contains("android")
        {
            return "linux";
        }
    }
    "macos"
}

fn resolve_download_url(release: &LatestRelease, os: &str, format: Option<&str>) -> String {
    let fmt = format.map(|s| s.trim().to_ascii_lowercase());
    let asset = match os {
        "windows" => match fmt.as_deref() {
            Some("msi") => release.downloads.windows_msi.as_ref(),
            Some("exe") => release.downloads.windows_exe.as_ref(),
            _ => release
                .downloads
                .windows_exe
                .as_ref()
                .or(release.downloads.windows_msi.as_ref()),
        },
        "linux" => match fmt.as_deref() {
            Some("deb") => release.downloads.linux_deb.as_ref(),
            Some("appimage") => release.downloads.linux_appimage.as_ref(),
            _ => release
                .downloads
                .linux_appimage
                .as_ref()
                .or(release.downloads.linux_deb.as_ref()),
        },
        _ => release.downloads.macos_arm64.as_ref(),
    };

    asset
        .map(|a| a.url.clone())
        .unwrap_or_else(|| FALLBACK_RELEASES_URL.to_owned())
}

async fn resolve_latest_release(app: &App) -> LatestRelease {
    {
        let guard = app.release_cache.read().await;
        if let Some(cached) = guard.as_ref() {
            if cached.fetched_at.elapsed() < RELEASE_CACHE_TTL {
                return cached.release.clone();
            }
        }
    }

    let fetched = async {
        let resp = app
            .http
            .get(app.releases_api_url.as_str())
            .header(header::USER_AGENT, "Bandito-Cloud")
            .header(header::ACCEPT, "application/vnd.github+json")
            .send()
            .await?;
        if !resp.status().is_success() {
            tracing::warn!(status = %resp.status(), "github releases API returned non-2xx");
            return Ok::<Option<LatestRelease>, reqwest::Error>(None);
        }
        let releases: Vec<GithubRelease> = resp.json().await?;
        Ok(select_latest_release(&releases))
    }
    .await;

    match fetched {
        Ok(Some(release)) => {
            let mut guard = app.release_cache.write().await;
            *guard = Some(CachedRelease {
                release: release.clone(),
                fetched_at: Instant::now(),
            });
            release
        }
        Ok(None) => fallback_release(),
        Err(err) => {
            tracing::warn!(error = %err, "failed to fetch github releases");
            fallback_release()
        }
    }
}

async fn download_latest(
    method: Method,
    State(app): State<App>,
    Query(query): Query<DownloadQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let release = resolve_latest_release(&app).await;
    let ua_raw = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let platform = resolve_download_os(query.os.as_deref(), ua_raw);
    let target_url = resolve_download_url(&release, platform, query.format.as_deref());
    let version = release.tag.clone().or_else(|| release.version.clone());
    record_download(&app.db, method, &headers, platform, version).await;
    (StatusCode::FOUND, [(header::LOCATION, target_url)])
}

async fn record_download(
    db: &db::Db,
    method: Method,
    headers: &HeaderMap,
    platform: &'static str,
    version: Option<String>,
) {
    let ua_raw = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok());
    if method != Method::GET
        || ua_raw.is_none_or(|ua| ua.trim().is_empty())
        || admin::detect_bot(ua_raw).is_some()
    {
        return;
    }
    let referer = admin::normalize_referer(headers.get(header::REFERER).and_then(|v| v.to_str().ok()));
    let user_agent = admin::truncate_user_agent(ua_raw);
    let created_at = now();
    if let Err(err) = db
        .write(move |conn| {
            conn.execute(
                "INSERT INTO downloads(version, referer, user_agent, platform, created_at) VALUES(?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![version, referer, user_agent, platform, created_at],
            )?;
            Ok(())
        })
        .await
    {
        tracing::warn!(error = %err, "failed to record download event");
    }
}

async fn latest_release(State(app): State<App>) -> Json<LatestRelease> {
    Json(resolve_latest_release(&app).await)
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod release_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    #[test]
    fn selects_non_draft_release_with_all_platform_assets() {
        let releases = vec![
            GithubRelease {
                tag_name: "v1.3.0-draft".into(),
                draft: true,
                html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.3.0-draft"
                    .into(),
                published_at: None,
                assets: vec![GithubAsset {
                    name: "Bandito-1.3.0-aarch64.dmg".into(),
                    browser_download_url: "https://example.invalid/draft.dmg".into(),
                    size: Some(10_000_000),
                }],
            },
            GithubRelease {
                tag_name: "v1.2.3-empty".into(),
                draft: false,
                html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.3-empty"
                    .into(),
                published_at: Some("2026-12-12T00:00:00Z".into()),
                assets: vec![],
            },
            GithubRelease {
                tag_name: "v1.2.2".into(),
                draft: false,
                html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.2".into(),
                published_at: Some("2026-12-11T12:00:00Z".into()),
                assets: vec![
                    GithubAsset {
                        name: "Bandito-1.2.2-x86_64.dmg".into(),
                        browser_download_url: "https://example.invalid/intel.dmg".into(),
                        size: Some(14_000_000),
                    },
                    GithubAsset {
                        name: "Bandito-1.2.2-arm64.dmg".into(),
                        browser_download_url: "https://example.invalid/arm64.dmg".into(),
                        size: Some(15_000_000),
                    },
                    GithubAsset {
                        name: "Bandito_1.2.2_x64-setup.exe".into(),
                        browser_download_url: "https://example.invalid/setup.exe".into(),
                        size: Some(12_500_000),
                    },
                    GithubAsset {
                        name: "Bandito_1.2.2_x64_en-US.msi".into(),
                        browser_download_url: "https://example.invalid/setup.msi".into(),
                        size: Some(13_100_000),
                    },
                    GithubAsset {
                        name: "Bandito_1.2.2_amd64.AppImage".into(),
                        browser_download_url: "https://example.invalid/bandito.AppImage".into(),
                        size: Some(16_200_000),
                    },
                    GithubAsset {
                        name: "Bandito_1.2.2_amd64.deb".into(),
                        browser_download_url: "https://example.invalid/bandito.deb".into(),
                        size: Some(11_800_000),
                    },
                ],
            },
        ];

        let selected = select_latest_release(&releases).unwrap();
        assert_eq!(selected.version.as_deref(), Some("1.2.2"));
        assert_eq!(selected.tag.as_deref(), Some("v1.2.2"));
        assert_eq!(
            selected.published_at.as_deref(),
            Some("2026-12-11T12:00:00Z")
        );
        assert_eq!(selected.download_url, "https://example.invalid/arm64.dmg");
        assert_eq!(
            selected.filename.as_deref(),
            Some("Bandito-1.2.2-arm64.dmg")
        );
        assert_eq!(selected.size_bytes, Some(15_000_000));
        assert_eq!(
            selected.release_url,
            "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.2"
        );
        assert_eq!(
            selected.downloads.macos_arm64.as_ref().unwrap().url,
            "https://example.invalid/arm64.dmg"
        );
        assert_eq!(
            selected.downloads.windows_exe.as_ref().unwrap().url,
            "https://example.invalid/setup.exe"
        );
        assert_eq!(
            selected.downloads.windows_msi.as_ref().unwrap().url,
            "https://example.invalid/setup.msi"
        );
        assert_eq!(
            selected.downloads.linux_appimage.as_ref().unwrap().url,
            "https://example.invalid/bandito.AppImage"
        );
        assert_eq!(
            selected.downloads.linux_deb.as_ref().unwrap().url,
            "https://example.invalid/bandito.deb"
        );
    }

    #[tokio::test]
    async fn counts_browser_downloads_only() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::Db::new(dir.path()).unwrap();
        let mut headers = HeaderMap::new();
        record_download(&db, Method::GET, &headers, "macos", None).await;
        for agent in [
            " ", "curl/8", "Wget/1", "RiverBot", "HeadlessChrome", "CustomCrawler",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 13_2_3 like Mac OS X)",
            "kube-probe/1", "ELB-HealthChecker/2",
        ] {
            headers.insert(header::USER_AGENT, HeaderValue::from_static(agent));
            record_download(&db, Method::GET, &headers, "macos", None).await;
        }
        let browser = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Safari/605.1.15";
        headers.insert(header::USER_AGENT, HeaderValue::from_static(browser));
        record_download(&db, Method::HEAD, &headers, "macos", None).await;
        record_download(&db, Method::GET, &headers, "macos", None).await;
        let rows = db.run(|conn| {
            Ok(conn.query_row("SELECT COUNT(*), MIN(user_agent) FROM downloads", [], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?)
        }).await.unwrap();
        assert_eq!(rows, (1, browser.to_owned()));
    }

    #[test]
    fn resolves_os_from_query_or_user_agent() {
        assert_eq!(resolve_download_os(Some("windows"), None), "windows");
        assert_eq!(resolve_download_os(Some("LINUX"), None), "linux");
        assert_eq!(resolve_download_os(Some("macos"), Some("Windows NT 10.0")), "macos");
        assert_eq!(
            resolve_download_os(None, Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")),
            "windows"
        );
        assert_eq!(
            resolve_download_os(None, Some("Mozilla/5.0 (X11; Ubuntu; Linux x86_64)")),
            "linux"
        );
        assert_eq!(
            resolve_download_os(None, Some("Mozilla/5.0 (Linux; Android 14; Pixel 8)")),
            "macos"
        );
        assert_eq!(resolve_download_os(None, None), "macos");
    }

    #[tokio::test]
    async fn download_and_latest_release_cache_github_response_and_route_by_platform() {
        let hits = Arc::new(AtomicUsize::new(0));
        let mock_hits = hits.clone();
        let mock_github = Router::new().route(
            "/releases",
            get(move || {
                let hits = mock_hits.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(json!([
                        {
                            "tag_name": "v1.2.2",
                            "draft": false,
                            "published_at": "2026-12-11T18:00:00Z",
                            "html_url": "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.2",
                            "assets": [
                                {
                                    "name": "Bandito_1.2.2_aarch64.dmg",
                                    "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_aarch64.dmg",
                                    "size": 15000000
                                },
                                {
                                    "name": "Bandito_1.2.2_x64-setup.exe",
                                    "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64-setup.exe",
                                    "size": 12400000
                                },
                                {
                                    "name": "Bandito_1.2.2_x64_en-US.msi",
                                    "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64_en-US.msi",
                                    "size": 13100000
                                },
                                {
                                    "name": "Bandito_1.2.2_amd64.AppImage",
                                    "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.AppImage",
                                    "size": 16200000
                                },
                                {
                                    "name": "Bandito_1.2.2_amd64.deb",
                                    "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.deb",
                                    "size": 11800000
                                }
                            ]
                        }
                    ]))
                }
            }),
        );
        let gh_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gh_addr = gh_listener.local_addr().unwrap();
        let gh_task = tokio::spawn(async move { axum::serve(gh_listener, mock_github).await.unwrap() });

        let dir = tempfile::TempDir::new().unwrap();
        let app = router_with_options(
            dir.path(),
            None,
            Some(Arc::new("test-admin-token-123456".into())),
            &format!("http://{gh_addr}/releases"),
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let no_redirect = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        // Explicit OS & format query params
        for (path, expected) in [
            (
                "/download?os=macos",
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_aarch64.dmg",
            ),
            (
                "/download?os=windows",
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64-setup.exe",
            ),
            (
                "/download?os=windows&format=msi",
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64_en-US.msi",
            ),
            (
                "/download?os=linux",
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.AppImage",
            ),
            (
                "/download?os=linux&format=deb",
                "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.deb",
            ),
        ] {
            let dl = no_redirect
                .get(format!("{origin}{path}"))
                .send()
                .await
                .unwrap();
            assert_eq!(dl.status(), StatusCode::FOUND, "{path}");
            assert_eq!(dl.headers()[header::LOCATION], expected, "{path}");
        }

        // Auto-detect from User-Agent when ?os is omitted
        let win_ua = no_redirect
            .get(format!("{origin}/download"))
            .header(
                header::USER_AGENT,
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
            )
            .send()
            .await
            .unwrap();
        assert_eq!(win_ua.status(), StatusCode::FOUND);
        assert_eq!(
            win_ua.headers()[header::LOCATION],
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_x64-setup.exe"
        );

        let linux_ua = no_redirect
            .get(format!("{origin}/download"))
            .header(
                header::USER_AGENT,
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36",
            )
            .send()
            .await
            .unwrap();
        assert_eq!(linux_ua.status(), StatusCode::FOUND);
        assert_eq!(
            linux_ua.headers()[header::LOCATION],
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_amd64.AppImage"
        );

        let meta: serde_json::Value = no_redirect
            .get(format!("{origin}/api/v1/latest-release"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(meta["version"], "1.2.2");
        assert_eq!(meta["tag"], "v1.2.2");
        assert_eq!(meta["published_at"], "2026-12-11T18:00:00Z");
        assert_eq!(meta["filename"], "Bandito_1.2.2_aarch64.dmg");
        assert_eq!(meta["size_bytes"], 15000000);
        assert_eq!(
            meta["download_url"],
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.2/Bandito_1.2.2_aarch64.dmg"
        );
        assert_eq!(
            meta["downloads"]["windows_exe"]["filename"],
            "Bandito_1.2.2_x64-setup.exe"
        );
        assert_eq!(
            meta["downloads"]["linux_deb"]["size_bytes"],
            11800000
        );
        // All calls hit the 5-minute in-memory cache.
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Admin stats include download_platforms breakdown
        let stats: serde_json::Value = no_redirect
            .get(format!("{origin}/api/v1/admin/stats"))
            .header(header::AUTHORIZATION, "Bearer test-admin-token-123456")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let platforms = stats["download_platforms"].as_array().unwrap();
        assert!(platforms
            .iter()
            .any(|p| p["platform"] == "windows" && p["count"] == 3));
        assert!(platforms
            .iter()
            .any(|p| p["platform"] == "linux" && p["count"] == 3));
        assert!(platforms
            .iter()
            .any(|p| p["platform"] == "macos" && p["count"] == 1));

        app_task.abort();
        gh_task.abort();
    }

    #[tokio::test]
    async fn download_redirects_to_releases_latest_when_requested_platform_missing() {
        let mock_github = Router::new().route(
            "/releases",
            get(|| async {
                Json(json!([
                    {
                        "tag_name": "v1.2.1",
                        "draft": false,
                        "html_url": "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.1",
                        "assets": [
                            {
                                "name": "Bandito_1.2.1_aarch64.dmg",
                                "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.1/Bandito_1.2.1_aarch64.dmg",
                                "size": 15000000
                            }
                        ]
                    }
                ]))
            }),
        );
        let gh_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gh_addr = gh_listener.local_addr().unwrap();
        let gh_task = tokio::spawn(async move { axum::serve(gh_listener, mock_github).await.unwrap() });

        let dir = tempfile::TempDir::new().unwrap();
        let app = router_with_options(
            dir.path(),
            None,
            None,
            &format!("http://{gh_addr}/releases"),
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let no_redirect = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let win_dl = no_redirect
            .get(format!("{origin}/download?os=windows"))
            .send()
            .await
            .unwrap();
        assert_eq!(win_dl.status(), StatusCode::FOUND);
        assert_eq!(win_dl.headers()[header::LOCATION], FALLBACK_RELEASES_URL);

        let linux_dl = no_redirect
            .get(format!("{origin}/download?os=linux"))
            .send()
            .await
            .unwrap();
        assert_eq!(linux_dl.status(), StatusCode::FOUND);
        assert_eq!(linux_dl.headers()[header::LOCATION], FALLBACK_RELEASES_URL);

        let meta: serde_json::Value = no_redirect
            .get(format!("{origin}/api/v1/latest-release"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(meta["downloads"]["macos_arm64"].is_object());
        assert!(meta["downloads"]["windows_exe"].is_null());
        assert!(meta["downloads"]["windows_msi"].is_null());
        assert!(meta["downloads"]["linux_appimage"].is_null());
        assert!(meta["downloads"]["linux_deb"].is_null());

        app_task.abort();
        gh_task.abort();
    }

    #[tokio::test]
    async fn download_falls_back_when_github_is_unreachable() {
        let dir = tempfile::TempDir::new().unwrap();
        let app = router_with_options(dir.path(), None, None, "http://127.0.0.1:1/unreachable").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let no_redirect = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let dl = no_redirect
            .get(format!("{origin}/download"))
            .send()
            .await
            .unwrap();
        assert_eq!(dl.status(), StatusCode::FOUND);
        assert_eq!(dl.headers()[header::LOCATION], FALLBACK_RELEASES_URL);

        app_task.abort();
    }
}
