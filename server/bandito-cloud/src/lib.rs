mod admin;
mod auth;
mod db;
mod feedback;
pub mod model;
pub mod oauth;
mod sync;

#[cfg(feature = "client")]
pub mod client;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, FromRequest, RawQuery, Request, State},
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
use tokio::sync::{RwLock, Semaphore};
use tower_http::{cors::CorsLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer};

pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024 * 1024;
// Allow generous JSON-escape headroom for large UTF-8 snapshots.
const MAX_PUSH_BODY: usize = 2 * MAX_PAYLOAD_BYTES + 4 * 1024 * 1024;
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/sysrootix/bandito-dev/releases?per_page=5";
const FALLBACK_RELEASES_URL: &str = "https://github.com/sysrootix/bandito-dev/releases";
const RELEASE_CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LatestRelease {
    pub version: Option<String>,
    pub download_url: String,
    pub release_url: String,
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
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone)]
struct App {
    db: db::Db,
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
        db: db::Db::new(data_dir)?,
        passwords: Arc::new(Semaphore::new(2)),
        dummy_hash: Arc::new(auth::hash_password(&uuid::Uuid::new_v4().to_string())?),
        http,
        releases_api_url: Arc::new(releases_api_url.to_owned()),
        release_cache: Arc::new(RwLock::new(None)),
    };
    let api = Router::new()
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/oauth/google/config", get(oauth::routes::config))
        .route("/oauth/google/exchange", post(oauth::routes::exchange))
        .route("/oauth/google/refresh", post(oauth::routes::refresh))
        .route("/feedback", post(feedback::submit))
        .route("/latest-release", get(latest_release))
        .route("/admin/login", post(admin::login))
        .route("/admin/logout", post(admin::logout))
        .route("/admin/stats", get(admin::stats))
        .route(
            "/admin/feedback/{id}/status",
            post(admin::update_feedback_status),
        )
        .route("/admin/feedback/{id}", delete(admin::delete_feedback))
        .route("/sync/pull", get(sync::pull))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .route(
            "/sync/push",
            post(sync::push)
                .layer(DefaultBodyLimit::max(MAX_PUSH_BODY))
                .layer(from_fn_with_state(
                    Arc::new(Semaphore::new(2)),
                    limit_uploads,
                )),
        )
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));
    Ok(Router::new()
        .route(
            "/",
            get(|State(app): State<App>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                admin::record_page_view(&app, "/", &headers, query.as_deref()).await;
                Html(include_str!("../static/index.html"))
            }),
        )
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
            .allow_methods([Method::GET, Method::POST, Method::DELETE])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &Request| {
            tracing::info_span!("http", method = %req.method(), route = req.extensions().get::<axum::extract::MatchedPath>().map(|p| p.as_str()).unwrap_or("unmatched"))
        }))
        .with_state(state))
}

fn fallback_release() -> LatestRelease {
    LatestRelease {
        version: None,
        download_url: FALLBACK_RELEASES_URL.to_owned(),
        release_url: FALLBACK_RELEASES_URL.to_owned(),
    }
}

fn select_latest_release(releases: &[GithubRelease]) -> Option<LatestRelease> {
    let release = releases.iter().find(|r| !r.draft)?;
    let dmg_asset = release
        .assets
        .iter()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".dmg") && (lower.contains("aarch64") || lower.contains("arm64"))
        })
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
        });

    let release_url = if release.html_url.trim().is_empty() {
        FALLBACK_RELEASES_URL.to_owned()
    } else {
        release.html_url.clone()
    };
    let download_url = dmg_asset
        .map(|a| a.browser_download_url.clone())
        .unwrap_or_else(|| release_url.clone());

    Some(LatestRelease {
        version: Some(release.tag_name.clone()),
        download_url,
        release_url,
    })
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

async fn download_latest(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
    let release = resolve_latest_release(&app).await;
    let version = release.version.clone();
    let referer = admin::normalize_referer(headers.get(header::REFERER).and_then(|v| v.to_str().ok()));
    let user_agent =
        admin::truncate_user_agent(headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()));
    let created_at = now();
    if let Err(err) = app
        .db
        .write(move |conn| {
            conn.execute(
                "INSERT INTO downloads(version, referer, user_agent, created_at) VALUES(?1, ?2, ?3, ?4)",
                rusqlite::params![version, referer, user_agent, created_at],
            )?;
            Ok(())
        })
        .await
    {
        tracing::warn!(error = %err, "failed to record download event");
    }
    (
        StatusCode::FOUND,
        [(header::LOCATION, release.download_url)],
    )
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
    fn selects_non_draft_aarch64_dmg_and_falls_back_to_generic_dmg() {
        let releases = vec![
            GithubRelease {
                tag_name: "v1.3.0-draft".into(),
                draft: true,
                html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.3.0-draft"
                    .into(),
                assets: vec![GithubAsset {
                    name: "Bandito-1.3.0-aarch64.dmg".into(),
                    browser_download_url: "https://example.invalid/draft.dmg".into(),
                }],
            },
            GithubRelease {
                tag_name: "v1.2.0".into(),
                draft: false,
                html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.0".into(),
                assets: vec![
                    GithubAsset {
                        name: "Bandito-1.2.0-x86_64.dmg".into(),
                        browser_download_url: "https://example.invalid/intel.dmg".into(),
                    },
                    GithubAsset {
                        name: "Bandito-1.2.0-arm64.dmg".into(),
                        browser_download_url: "https://example.invalid/arm64.dmg".into(),
                    },
                ],
            },
        ];

        let selected = select_latest_release(&releases).unwrap();
        assert_eq!(selected.version.as_deref(), Some("v1.2.0"));
        assert_eq!(selected.download_url, "https://example.invalid/arm64.dmg");
        assert_eq!(
            selected.release_url,
            "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.0"
        );
    }

    #[tokio::test]
    async fn download_and_latest_release_cache_github_response_and_redirect() {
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
                            "tag_name": "v1.2.0",
                            "draft": false,
                            "html_url": "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.0",
                            "assets": [
                                {
                                    "name": "Bandito_1.2.0_aarch64.dmg",
                                    "browser_download_url": "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.0/Bandito_1.2.0_aarch64.dmg"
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
            None,
            &format!("http://{gh_addr}/releases"),
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let no_redirect = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let dl = no_redirect
            .get(format!("{origin}/download"))
            .send()
            .await
            .unwrap();
        assert_eq!(dl.status(), StatusCode::FOUND);
        assert_eq!(
            dl.headers()[header::LOCATION],
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.0/Bandito_1.2.0_aarch64.dmg"
        );

        let meta: serde_json::Value = no_redirect
            .get(format!("{origin}/api/v1/latest-release"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(meta["version"], "v1.2.0");
        assert_eq!(
            meta["download_url"],
            "https://github.com/sysrootix/bandito-dev/releases/download/v1.2.0/Bandito_1.2.0_aarch64.dmg"
        );
        assert_eq!(
            meta["release_url"],
            "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.0"
        );
        // Second call hit the 5-minute in-memory cache.
        assert_eq!(hits.load(Ordering::SeqCst), 1);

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
