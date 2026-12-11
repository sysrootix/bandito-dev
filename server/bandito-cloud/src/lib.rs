mod auth;
mod db;
mod feedback;
pub mod model;
pub mod oauth;
mod sync;

#[cfg(feature = "client")]
pub mod client;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, FromRequest, Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{from_fn_with_state, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::{fmt::Display, path::Path, sync::Arc};
use tokio::sync::Semaphore;
use tower_http::{cors::CorsLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer};

pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024 * 1024;
// Allow generous JSON-escape headroom for large UTF-8 snapshots.
const MAX_PUSH_BODY: usize = 2 * MAX_PAYLOAD_BYTES + 4 * 1024 * 1024;

#[derive(Clone)]
struct App {
    db: db::Db,
    google: Option<oauth::GoogleOAuth>,
    passwords: Arc<Semaphore>,
    dummy_hash: Arc<String>,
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
    router_with_google(data_dir, oauth::routes::from_env()?)
}

fn router_with_google(data_dir: &Path, google: Option<oauth::GoogleOAuth>) -> Result<Router> {
    let state = App {
        google,
        db: db::Db::new(data_dir)?,
        passwords: Arc::new(Semaphore::new(2)),
        dummy_hash: Arc::new(auth::hash_password(&uuid::Uuid::new_v4().to_string())?),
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
        .route("/", get(|| async { Html(include_str!("../static/index.html")) }))
        .route("/policy", get(|| async { Html(include_str!("../static/policy.html")) }))
        .route("/service", get(|| async { Html(include_str!("../static/service.html")) }))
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
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &Request| {
            tracing::info_span!("http", method = %req.method(), route = req.extensions().get::<axum::extract::MatchedPath>().map(|p| p.as_str()).unwrap_or("unmatched"))
        }))
        .with_state(state))
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
