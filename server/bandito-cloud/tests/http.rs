use bandito_cloud::{router, MAX_PAYLOAD_BYTES};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use rusqlite::Connection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::{net::TcpListener, task::JoinHandle};

struct Server {
    dir: TempDir,
    origin: String,
    http: Client,
    task: JoinHandle<()>,
}

impl Server {
    async fn new() -> Self {
        Self::open(TempDir::new().unwrap()).await
    }

    async fn open(dir: TempDir) -> Self {
        let app = router(dir.path()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            dir,
            origin,
            http: Client::new(),
            task,
        }
    }

    fn api(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}/api/v1/{path}", self.origin))
    }

    async fn register(&self, email: &str) -> Value {
        check(
            self.api(Method::POST, "auth/register").json(&json!({
                "email":email,"password":"test-password","device_name":"MacBook","platform":"macOS"
            })),
            StatusCode::CREATED,
        )
        .await
    }

    fn push(&self, token: &str, base: u64, device: &str, payload: &str) -> RequestBuilder {
        self.api(Method::POST, "sync/push")
            .bearer_auth(token)
            .json(&json!({
                "base_version":base,"device_name":device,"payload_json":payload
            }))
    }

    fn get(&self, path: &str, token: &str) -> RequestBuilder {
        self.api(Method::GET, path).bearer_auth(token)
    }
}

async fn check(request: RequestBuilder, status: StatusCode) -> Value {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), status);
    response.json().await.unwrap()
}

fn token(account: &Value) -> &str {
    account["token"].as_str().unwrap()
}

#[tokio::test]
async fn accounts_devices_sync_and_logout() {
    let server = Server::new().await;
    let mac = server.register("Test@Example.org").await;
    let email = "test@example.org";
    assert_eq!(mac["user"]["email"], email);
    assert_eq!(mac["user"]["display_name"], "test");
    assert_eq!(mac["devices"][0]["device_name"], "MacBook");
    assert_eq!(mac["devices"][0]["is_current"], true);
    let credentials =
        json!({"email":email,"password":"test-password","device_name":"iPhone","platform":"iOS"});
    let conflict = check(
        server.api(Method::POST, "auth/register").json(&credentials),
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(conflict["error"], "email_already_registered");
    let wrong = json!({"email":email,"password":"wrong-password"});
    let denied = check(
        server.api(Method::POST, "auth/login").json(&wrong),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(denied["error"], "unauthorized");
    let phone = check(
        server.api(Method::POST, "auth/login").json(&credentials),
        StatusCode::OK,
    )
    .await;
    assert_eq!(mac["user"], phone["user"]);
    assert_ne!(token(&mac), token(&phone));

    let me = check(server.get("auth/me", token(&phone)), StatusCode::OK).await;
    assert_eq!(me["user"], mac["user"]);
    assert_eq!(me["devices"].as_array().unwrap().len(), 2);
    assert_eq!(me["devices"][0]["is_current"], false);
    assert_eq!(me["devices"][1]["platform"], "iOS");
    assert_eq!(me["devices"][1]["is_current"], true);
    assert_eq!(me["sync_version"], 0);
    assert!(me["updated_at"].is_null());
    let pull = check(server.get("sync/pull", token(&phone)), StatusCode::OK).await;
    assert_eq!(
        pull,
        json!({"version":0,"updated_at":null,"updated_by_device":null,"payload_json":null})
    );

    let v1 = check(
        server.push(token(&mac), 0, "MacBook", r#"{"notes":[1]}"#),
        StatusCode::OK,
    )
    .await;
    assert_eq!(v1["version"], 1);
    let pull = check(server.get("sync/pull", token(&phone)), StatusCode::OK).await;
    assert_eq!(
        pull,
        json!({"version":1,"updated_at":v1["updated_at"],"updated_by_device":"MacBook","payload_json":r#"{"notes":[1]}"#})
    );
    let v2 = check(
        server.push(token(&phone), 1, "iPhone", "[1,2]"),
        StatusCode::OK,
    )
    .await;
    assert_eq!(v2["version"], 2);
    let stale = check(
        server.push(token(&mac), 1, "MacBook", "[1,3]"),
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(
        stale,
        json!({"error":"version_conflict","server_version":2,"payload_json":"[1,2]","updated_at":v2["updated_at"]})
    );
    let pull = check(server.get("sync/pull", token(&mac)), StatusCode::OK).await;
    assert_eq!(pull["updated_by_device"], "iPhone");
    assert_eq!(pull["payload_json"], "[1,2]");
    let v3 = check(
        server.push(
            token(&mac),
            pull["version"].as_u64().unwrap(),
            "MacBook",
            "[1,2,3]",
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(v3["version"], 3);
    let me = check(server.get("auth/me", token(&phone)), StatusCode::OK).await;
    assert_eq!(me["sync_version"], 3);
    assert_eq!(me["updated_at"], v3["updated_at"]);

    let db = Connection::open(server.dir.path().join("bandito-cloud.sqlite3")).unwrap();
    let stored: String = db
        .query_row(
            "SELECT token_hash FROM sessions WHERE device_name='MacBook'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, hex::encode(Sha256::digest(token(&mac))));
    let hash: String = db
        .query_row("SELECT password_hash FROM users", [], |r| r.get(0))
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
    assert_eq!(
        db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    drop(db);

    let logout = server
        .api(Method::POST, "auth/logout")
        .bearer_auth(token(&mac))
        .send()
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    check(
        server.get("sync/pull", token(&mac)),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let me = check(server.get("auth/me", token(&phone)), StatusCode::OK).await;
    assert_eq!(me["devices"].as_array().unwrap().len(), 1);
    server.task.abort();
    let _ = server.task.await;
    let reopened = Server::open(server.dir).await;
    let pull = check(reopened.get("sync/pull", token(&phone)), StatusCode::OK).await;
    assert_eq!(pull["version"], 3);
    assert_eq!(pull["payload_json"], "[1,2,3]");
}

#[tokio::test]
async fn simultaneous_writers_force_and_account_isolation() {
    let s = Server::new().await;
    let a = s.register("a@example.org").await;
    let b = s.register("b@example.org").await;
    let (x, y) = tokio::join!(
        s.push(token(&a), 0, "Mac", "1").send(),
        s.push(token(&a), 0, "Phone", "2").send()
    );
    let (x, y) = (x.unwrap(), y.unwrap());
    let (winner, loser) = if x.status().is_success() {
        (x, y)
    } else {
        (y, x)
    };
    assert_eq!(winner.status(), StatusCode::OK);
    assert_eq!(loser.status(), StatusCode::CONFLICT);
    let stale = loser.json::<Value>().await.unwrap();
    let pull = check(s.get("sync/pull", token(&a)), StatusCode::OK).await;
    assert_eq!(stale["payload_json"], pull["payload_json"]);
    assert_eq!(pull["version"], 1);
    let forced = check(
        s.api(Method::POST, "sync/push")
            .bearer_auth(token(&a))
            .json(&json!({
                "device_name":"Mac","base_version":0,"payload_json":"3","force":true
            })),
        StatusCode::OK,
    )
    .await;
    assert_eq!(forced["version"], 2);
    let other = check(s.get("sync/pull", token(&b)), StatusCode::OK).await;
    assert_eq!(other["version"], 0);
    assert!(other["payload_json"].is_null());
    let empty_conflict = check(s.push(token(&b), 2, "Mac", "4"), StatusCode::CONFLICT).await;
    assert_eq!(
        empty_conflict,
        json!({"error":"version_conflict","server_version":0,"payload_json":null,"updated_at":null})
    );
}

#[tokio::test]
async fn decoded_payload_limit_includes_exact_boundary() {
    let s = Server::new().await;
    let a = s.register("limit@example.org").await;
    let mut payload = "\n".repeat(MAX_PAYLOAD_BYTES);
    check(s.push(token(&a), 0, "Mac", &payload), StatusCode::OK).await;
    payload.push('x');
    let oversized = check(
        s.push(token(&a), 1, "Mac", &payload),
        StatusCode::PAYLOAD_TOO_LARGE,
    )
    .await;
    assert_eq!(oversized["error"], "payload_too_large");
    let me = check(s.get("auth/me", token(&a)), StatusCode::OK).await;
    assert_eq!(me["sync_version"], 1);
}

#[tokio::test]
async fn website_pages_are_public_html() {
    let s = Server::new().await;
    for (path, markers) in [
        (
            "/",
            &[
                "href=\"/download\"",
                "/api/v1/latest-release",
                "bandito.web.lang",
                "Windsurf",
                "Antigravity",
                "github.com/sysrootix/bandito-dev/releases",
                "href=\"/policy\"",
                "href=\"/service\"",
            ][..],
        ),
        (
            "/policy",
            &["Privacy Policy", "sysrootix@gmail.com", "Limited Use"][..],
        ),
        ("/service", &["Terms of Service", "sysrootix@gmail.com"][..]),
    ] {
        let response = s
            .http
            .get(format!("{}{path}", s.origin))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers()["content-type"],
            "text/html; charset=utf-8"
        );
        let html = response.text().await.unwrap();
        for marker in markers {
            assert!(html.contains(marker), "{path} is missing {marker}");
        }
    }
    let css = s
        .http
        .get(format!("{}/legal.css", s.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(css.status(), StatusCode::OK);
    assert_eq!(css.headers()["content-type"], "text/css; charset=utf-8");
    assert!(!css.bytes().await.unwrap().is_empty());
}

#[tokio::test]
async fn public_routes_and_json_errors() {
    let s = Server::new().await;
    let health = check(s.http.get(format!("{}/health", s.origin)), StatusCode::OK).await;
    assert_eq!(
        health,
        json!({"ok":true,"service":"bandito-cloud","version":"0.1.0"})
    );
    let logo = s
        .http
        .get(format!("{}/bandito-avatar.png", s.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(logo.status(), StatusCode::OK);
    assert_eq!(logo.headers()["content-type"], "image/png");
    assert!(logo
        .bytes()
        .await
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
    let error = check(
        s.api(Method::POST, "auth/register")
            .json(&json!({"email":"bad@@example.org","password":"longpassword"})),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(error["error"], "invalid_email");
    let error = check(
        s.api(Method::POST, "auth/register")
            .json(&json!({"email":"test@example.org","password":"1234567"})),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(error["error"], "invalid_password_length");
    let error = check(
        s.api(Method::POST, "auth/login")
            .header("content-type", "application/json")
            .body("{"),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(error["error"], "invalid_json");
    check(
        s.api(Method::POST, "auth/login")
            .json(&json!({"email":"z".repeat(20000),"password":""})),
        StatusCode::PAYLOAD_TOO_LARGE,
    )
    .await;
    for route in ["sync/pull", "auth/me"] {
        check(s.api(Method::GET, route), StatusCode::UNAUTHORIZED).await;
    }
}

#[cfg(feature = "client")]
#[tokio::test]
async fn typed_client_preserves_conflict_for_caller() {
    use bandito_cloud::{
        client::{CloudClient, Error, PushResult},
        model::{Login, Push, Register},
    };
    let s = Server::new().await;
    let c = CloudClient::new(&s.origin).unwrap();
    let account = Register {
        email: "client@example.org".into(),
        password: "test-password".into(),
        display_name: Some("Client".into()),
        device_name: Some("Mac".into()),
        platform: None,
    };
    let mac = c.register(&account).await.unwrap();
    let phone = c
        .login(&Login {
            email: account.email,
            password: account.password,
            device_name: Some("Phone".into()),
            platform: None,
        })
        .await
        .unwrap();
    assert_eq!(c.me(&mac.token).await.unwrap().user.display_name, "Client");
    let push = Push {
        base_version: 0,
        device_name: "Mac".into(),
        payload_json: "[]".into(),
        force: false,
    };
    assert!(
        matches!(c.push(&mac.token,&push).await.unwrap(),PushResult::Saved(v) if v.version == 1)
    );
    assert!(
        matches!(c.push(&phone.token,&push).await.unwrap(),PushResult::Conflict(v) if v.server_version == 1 && v.payload_json.as_deref()==Some("[]"))
    );
    assert_eq!(c.pull(&phone.token).await.unwrap().version, 1);
    c.logout(&mac.token).await.unwrap();
    assert!(matches!(
        c.me(&mac.token).await,
        Err(Error::Api {
            status: StatusCode::UNAUTHORIZED,
            ..
        })
    ));
}

#[tokio::test]
async fn feedback_stores_anonymous_and_authenticated_reports_and_validates_input() {
    let server = Server::new().await;

    let anon = check(
        server.api(Method::POST, "feedback").json(&json!({
            "kind": "bug",
            "title": "Кнопка обновления не отвечает",
            "body": "Нажал проверить обновления и получил ошибку.",
            "app_version": "1.1.1",
            "os_info": "macos aarch64"
        })),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(anon["ok"], true);
    let anon_id = anon["id"].as_str().unwrap().to_owned();
    assert!(!anon_id.is_empty());

    let account = server.register("feedback@example.org").await;
    let authed = check(
        server
            .api(Method::POST, "feedback")
            .bearer_auth(token(&account))
            .json(&json!({
                "kind": "IDEA",
                "title": "Добавить экспорт в PDF",
                "body": "Было бы удобно выгружать заметки.",
                "app_version": "1.1.1",
                "os_info": "macos aarch64"
            })),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(authed["ok"], true);
    let authed_id = authed["id"].as_str().unwrap().to_owned();

    // Invalid bearer token falls back to anonymous submission.
    let bad_tok = check(
        server
            .api(Method::POST, "feedback")
            .bearer_auth("not-a-valid-token")
            .json(&json!({
                "kind": "bug",
                "title": "Expired session",
                "body": "Still works"
            })),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(bad_tok["ok"], true);

    // Validation errors.
    for (payload, expected_err) in [
        (
            json!({"kind": "other", "title": "Hi", "body": "Body"}),
            "invalid_feedback_kind",
        ),
        (
            json!({"kind": "bug", "title": "   ", "body": "Body"}),
            "invalid_feedback_title",
        ),
        (
            json!({"kind": "bug", "title": "x".repeat(201), "body": "Body"}),
            "invalid_feedback_title",
        ),
        (
            json!({"kind": "idea", "title": "Title", "body": "   "}),
            "invalid_feedback_body",
        ),
        (
            json!({"kind": "idea", "title": "Title", "body": "y".repeat(5001)}),
            "invalid_feedback_body",
        ),
    ] {
        let err = check(
            server.api(Method::POST, "feedback").json(&payload),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(err["error"], expected_err);
    }

    let db = Connection::open(server.dir.path().join("bandito-cloud.sqlite3")).unwrap();
    let anon_row: (Option<String>, String, String, String) = db
        .query_row(
            "SELECT user_email, kind, title, app_version FROM feedback WHERE id = ?",
            [anon_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(anon_row.0, None);
    assert_eq!(anon_row.1, "bug");
    assert_eq!(anon_row.2, "Кнопка обновления не отвечает");
    assert_eq!(anon_row.3, "1.1.1");

    let authed_row: (Option<String>, String, String) = db
        .query_row(
            "SELECT user_email, kind, title FROM feedback WHERE id = ?",
            [authed_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(authed_row.0.as_deref(), Some("feedback@example.org"));
    assert_eq!(authed_row.1, "idea");
    assert_eq!(authed_row.2, "Добавить экспорт в PDF");

    server.task.abort();
}

#[tokio::test]
async fn download_redirects_and_latest_release_returns_json() {
    let server = Server::new().await;
    let no_redirect = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    let download = no_redirect
        .get(format!("{}/download", server.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(download.status(), StatusCode::FOUND);
    let location = download.headers()["location"].to_str().unwrap();
    assert!(
        location.starts_with("https://github.com/sysrootix/bandito-dev/releases"),
        "unexpected redirect location: {location}"
    );

    let meta = check(
        server.api(Method::GET, "latest-release"),
        StatusCode::OK,
    )
    .await;
    assert!(meta["download_url"]
        .as_str()
        .unwrap()
        .starts_with("https://github.com/sysrootix/bandito-dev/releases"));
    assert!(meta["release_url"]
        .as_str()
        .unwrap()
        .starts_with("https://github.com/sysrootix/bandito-dev/releases"));
    assert!(meta.get("version").is_some());

    server.task.abort();
}
