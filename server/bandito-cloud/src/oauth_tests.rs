use super::*;
use axum::{
    extract::{Form, State},
    http::{header, HeaderMap},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::{net::TcpListener, task::JoinHandle};

const VERIFIER: &str = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG";
const CALLBACK: &str = "http://127.0.0.1:43210/oauth/callback";

struct Server {
    origin: String,
    task: JoinHandle<()>,
}

impl Server {
    async fn spawn(routes: Router) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        Self { origin, task }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn token(
    State(calls): State<Arc<AtomicUsize>>,
    Form(fields): Form<HashMap<String, String>>,
) -> Response {
    calls.fetch_add(1, Ordering::Relaxed);
    assert_eq!(fields["client_id"], "test-id");
    assert_eq!(fields["client_secret"], "test-secret");
    if fields["grant_type"] == "refresh_token" {
        return match fields["refresh_token"].as_str() {
            "ask-redirect" => Redirect::temporary("/unexpected").into_response(),
            "revoked" => (
                StatusCode::BAD_REQUEST,
                Json(
                    json!({"error":"invalid_grant","error_description":"sensitive upstream body"}),
                ),
            )
                .into_response(),
            "refresh" => {
                Json(json!({"access_token":"renewed","expires_in":3600,"scope":"mail calendar"}))
                    .into_response()
            }
            _ => StatusCode::BAD_REQUEST.into_response(),
        };
    }
    assert_eq!(fields["grant_type"], "authorization_code");
    assert_eq!(fields["code_verifier"], VERIFIER);
    assert_eq!(fields["redirect_uri"], CALLBACK);
    Json(json!({"access_token":fields["code"],"expires_in":3600,"refresh_token":"refresh","scope":"mail calendar"})).into_response()
}

async fn profile(State(calls): State<Arc<AtomicUsize>>, headers: HeaderMap) -> Response {
    calls.fetch_add(1, Ordering::Relaxed);
    match headers[header::AUTHORIZATION].to_str().unwrap() {
        "Bearer valid-code" => Json(
            json!({"email":"test@example.com","name":"Test","picture":"https://example.com/p.png"}),
        )
        .into_response(),
        "Bearer bad-profile" => {
            (StatusCode::UNAUTHORIZED, "sensitive upstream body").into_response()
        }
        "Bearer missing-email" => Json(json!({"name":"Test"})).into_response(),
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

async fn call(request: reqwest::RequestBuilder, status: StatusCode) -> Value {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["cache-control"], "no-store");
    response.json().await.unwrap()
}

async fn session(http: &Client, base: &str) -> String {
    let signed = call(
        http.post(format!("{base}/auth/register")).json(&json!({
            "email":"test@example.com","password":"test-password"
        })),
        StatusCode::CREATED,
    )
    .await;
    signed["token"].as_str().unwrap().to_owned()
}

#[test]
fn only_explicit_http_loopback_redirects() {
    for valid in [
        CALLBACK,
        "http://localhost:80",
        "http://localhost:65535/a/b",
    ] {
        assert!(loopback_redirect(valid), "{valid}");
    }
    for invalid in [
        "https://localhost:8080",
        "http://localhost",
        "http://localhost:0/a",
        "http://localhost:65536/a",
        "http://localhost:+80/a",
        "http://localhost.example:123/a",
        "http://localhost.:123",
        "http://localhost:80@remote.example/a",
        "http://user@localhost:80",
        "http://127.0.0.2:80",
        "http://127.1:80",
        "http://0x7f000001:80",
        "http://[::1]:80",
        "http://localhost:123/?token=oops",
        "http://localhost:123/#secret",
        "http://localhost:123\\@example.org",
    ] {
        assert!(!loopback_redirect(invalid), "{invalid}");
    }
}

#[tokio::test]
async fn disabled_broker_and_incomplete_config() {
    for (id, secret) in [("", ""), ("test-id", ""), (" ", "test-secret")] {
        assert!(matches!(
            GoogleOAuth::new(id.into(), secret.into()),
            Err(GoogleOAuthError::NotConfigured)
        ));
    }
    let dir = tempfile::tempdir().unwrap();
    let cloud = Server::spawn(crate::router_with_google(dir.path(), None).unwrap()).await;
    let base = format!("{}/api/v1", cloud.origin);
    let http = Client::new();
    assert_eq!(
        call(
            http.get(format!("{base}/oauth/google/config")),
            StatusCode::OK
        )
        .await,
        json!({"enabled":false,"client_id":null})
    );
    let bearer = session(&http, &base).await;
    let refresh = http
        .post(format!("{base}/oauth/google/refresh"))
        .bearer_auth(&bearer)
        .json(&json!({"refresh_token":"refresh"}));
    assert_eq!(
        call(refresh, StatusCode::SERVICE_UNAVAILABLE).await,
        json!({"error":"google_oauth_disabled"})
    );
}

#[tokio::test]
async fn authenticated_exchange_refresh_and_sanitized_failures() {
    let calls = Arc::new(AtomicUsize::new(0));
    let google = Server::spawn(
        Router::new()
            .route("/token", post(token))
            .route("/profile", get(profile))
            .route(
                "/unexpected",
                post(|State(calls): State<Arc<AtomicUsize>>| async move {
                    calls.fetch_add(1, Ordering::Relaxed);
                    StatusCode::OK
                }),
            )
            .with_state(calls.clone()),
    )
    .await;
    let provider = GoogleOAuth::with_endpoints(
        "test-id".into(),
        "test-secret".into(),
        &format!("{}/token", google.origin),
        &format!("{}/profile", google.origin),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cloud = Server::spawn(crate::router_with_google(dir.path(), Some(provider)).unwrap()).await;
    let base = format!("{}/api/v1", cloud.origin);
    let http = Client::new();
    let broker = format!("{base}/oauth/google");
    assert_eq!(
        call(http.get(format!("{broker}/config")), StatusCode::OK).await,
        json!({"enabled":true,"client_id":"test-id"})
    );
    for path in ["exchange", "refresh"] {
        // Auth must precede even deserializing the request.
        let req = http
            .post(format!("{broker}/{path}"))
            .header("content-type", "application/json")
            .body("{");
        assert_eq!(
            call(req, StatusCode::UNAUTHORIZED).await,
            json!({"error":"unauthorized"})
        );
    }
    let bearer = session(&http, &base).await;
    let exchange = |code: &str, redirect: &str| {
        http.post(format!("{broker}/exchange"))
            .bearer_auth(&bearer)
            .json(&json!({"code":code,"code_verifier":VERIFIER,"redirect_uri":redirect}))
    };
    let refresh = |value: &str| {
        http.post(format!("{broker}/refresh"))
            .bearer_auth(&bearer)
            .json(&json!({"refresh_token":value}))
    };
    assert_eq!(
        call(
            exchange("valid-code", "https://example.com/cb"),
            StatusCode::BAD_REQUEST
        )
        .await,
        json!({"error":"invalid_redirect_uri"})
    );
    let bad_pkce = http
        .post(format!("{broker}/exchange"))
        .bearer_auth(&bearer)
        .json(&json!({"code":"valid-code","code_verifier":"short","redirect_uri":CALLBACK}));
    assert_eq!(
        call(bad_pkce, StatusCode::BAD_REQUEST).await,
        json!({"error":"invalid_oauth_request"})
    );
    let forged_session = http
        .post(format!("{broker}/refresh"))
        .bearer_auth("b".repeat(64))
        .json(&json!({"refresh_token":"refresh"}));
    assert_eq!(
        call(forged_session, StatusCode::UNAUTHORIZED).await,
        json!({"error":"unauthorized"})
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        call(exchange("valid-code", CALLBACK), StatusCode::OK).await,
        json!({
            "access_token":"valid-code","refresh_token":"refresh","expires_in":3600,"scope":"mail calendar",
            "email":"test@example.com","name":"Test","picture":"https://example.com/p.png"
        })
    );
    assert_eq!(
        call(refresh("refresh"), StatusCode::OK).await,
        json!({"access_token":"renewed","expires_in":3600,"scope":"mail calendar"})
    );
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert_eq!(
        call(refresh("revoked"), StatusCode::BAD_REQUEST).await,
        json!({"error":"google_invalid_grant"})
    );
    assert_eq!(
        call(refresh("ask-redirect"), StatusCode::BAD_GATEWAY).await,
        json!({"error":"google_oauth_failed"})
    );
    assert_eq!(calls.load(Ordering::Relaxed), 5);
    for code in ["bad-profile", "missing-email"] {
        assert_eq!(
            call(exchange(code, CALLBACK), StatusCode::BAD_GATEWAY).await,
            json!({"error":"google_oauth_failed"})
        );
    }

    #[cfg(feature = "client")]
    {
        let client = crate::client::CloudClient::new(&cloud.origin).unwrap();
        assert_eq!(
            client.google_config().await.unwrap().client_id.as_deref(),
            Some("test-id")
        );
        let exchanged = client
            .google_exchange(
                &bearer,
                &GoogleExchange {
                    code: "valid-code".into(),
                    code_verifier: VERIFIER.into(),
                    redirect_uri: CALLBACK.into(),
                },
            )
            .await
            .unwrap();
        let renewed = client
            .google_refresh(
                &bearer,
                &GoogleRefresh {
                    refresh_token: exchanged.refresh_token.unwrap(),
                },
            )
            .await
            .unwrap();
        assert_eq!(renewed.access_token, "renewed");
    }
}
