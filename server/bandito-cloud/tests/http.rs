use bandito_cloud::{router, router_with_admin_token, MAX_PAYLOAD_BYTES};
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
        Self::open_with_admin(dir, None).await
    }

    async fn open_with_admin(dir: TempDir, admin_token: Option<String>) -> Self {
        let app = match admin_token {
            Some(_) => router_with_admin_token(dir.path(), admin_token).unwrap(),
            None => router(dir.path()).unwrap(),
        };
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
                "href=\"/download?os=macos\"",
                "href=\"/download?os=windows",
                "href=\"/download?os=linux",
                "macOS 13+, Windows 10/11, Linux",
                "/api/v1/latest-release",
                r#"<html lang="en">"#,
                r#"href="/ru/" hreflang="ru""#,
                r#"rel="canonical" href="https://bandito.dev/""#,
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
async fn landing_languages_are_indexable_without_javascript() {
    let s = Server::new().await;
    for (path, lang, heading) in [
        ("/", "en", "Inside Bandito"),
        ("/ru/", "ru", "Что внутри Bandito"),
    ] {
        let page = s
            .http
            .get(format!("{}{path}", s.origin))
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), StatusCode::OK);
        let html = page.text().await.unwrap();
        let url = format!("https://bandito.dev{path}");
        let (head, body) = html.split_once("<body>").unwrap();
        assert!(head.contains(&format!(r#"<html lang="{lang}">"#)));
        assert!(head.contains(&format!(r#"rel="canonical" href="{url}""#)));
        assert!(head.contains(&format!(r#"property="og:url" content="{url}""#)));
        assert!(head.contains(r#"hreflang="ru" href="https://bandito.dev/ru/""#));
        assert!(head.contains(r#"hreflang="en" href="https://bandito.dev/""#));
        let visible = body.split("<script").next().unwrap();
        assert!(visible.contains(&format!(">{heading}</h2>")));
        let raw = head
            .split_once(r#"<script type="application/ld+json">"#)
            .unwrap()
            .1;
        let data: Value = serde_json::from_str(raw.split("</script>").next().unwrap()).unwrap();
        let graph = data["@graph"].as_array().unwrap();
        let app = graph
            .iter()
            .find(|v| v["@type"] == "SoftwareApplication")
            .unwrap();
        assert_eq!(app["inLanguage"], lang);
        assert_eq!(app["url"], url);
        let faq = graph.iter().find(|v| v["@type"] == "FAQPage").unwrap();
        let entries = faq["mainEntity"].as_array().unwrap();
        assert_eq!(entries.len(), visible.matches("class=\"faq-q\"").count());
        assert!(entries.len() >= 6);
        for question in entries {
            assert!(visible.contains(question["name"].as_str().unwrap()));
        }
    }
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

    // Use a fresh IP budget for the five validation failures.
    let validation = Server::new().await;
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
            validation.api(Method::POST, "feedback").json(&payload),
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

    for path in [
        "/download",
        "/download?os=macos",
        "/download?os=windows",
        "/download?os=windows&format=msi",
        "/download?os=linux",
        "/download?os=linux&format=deb",
    ] {
        let download = no_redirect
            .get(format!("{}{path}", server.origin))
            .send()
            .await
            .unwrap();
        assert_eq!(download.status(), StatusCode::FOUND, "{path}");
        let location = download.headers()["location"].to_str().unwrap();
        assert!(
            location.starts_with("https://github.com/sysrootix/bandito-dev/releases"),
            "unexpected redirect location for {path}: {location}"
        );
    }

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
    assert!(meta.get("tag").is_some());
    assert!(meta.get("downloads").and_then(|d| d.as_object()).is_some());
    for key in [
        "macos_arm64",
        "windows_exe",
        "windows_msi",
        "linux_appimage",
        "linux_deb",
    ] {
        assert!(
            meta["downloads"].as_object().unwrap().contains_key(key),
            "missing downloads.{key}"
        );
    }

    server.task.abort();
}

#[tokio::test]
async fn admin_disabled_when_token_missing_or_short_and_page_has_no_store_headers() {
    let dir = TempDir::new().unwrap();
    let app = router_with_admin_token(dir.path(), Some("too-short".into())).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::new();

    let page = client.get(format!("{origin}/admin")).send().await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()["cache-control"], "no-store");
    assert_eq!(page.headers()["x-robots-tag"], "noindex, nofollow");
    let html = page.text().await.unwrap();
    assert!(html.contains("Панель владельца Bandito"));

    let stats = check(
        client.get(format!("{origin}/api/v1/admin/stats")),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(stats["error"], "admin_disabled");

    let login = check(
        client
            .post(format!("{origin}/api/v1/admin/login"))
            .json(&json!({"token": "too-short"})),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(login["error"], "admin_disabled");

    task.abort();
}

#[tokio::test]
async fn admin_auth_downloads_analytics_and_feedback_management() {
    let admin_token = "founder-secret-token-0123456789";
    let server =
        Server::open_with_admin(TempDir::new().unwrap(), Some(admin_token.into())).await;

    // 1. Unauthenticated stats request is rejected with 401.
    let unauth = check(
        server.api(Method::GET, "admin/stats"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(unauth["error"], "unauthorized");

    // Wrong login token is rejected with 401.
    check(
        server
            .api(Method::POST, "admin/login")
            .json(&json!({"token": "wrong-token-0000000000"})),
        StatusCode::UNAUTHORIZED,
    )
    .await;

    // 2. Valid login sets HttpOnly/Secure/SameSite=Strict cookie.
    let login_resp = server
        .api(Method::POST, "admin/login")
        .json(&json!({"token": admin_token}))
        .send()
        .await
        .unwrap();
    assert_eq!(login_resp.status(), StatusCode::OK);
    let set_cookie = login_resp.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(set_cookie.starts_with("bandito_admin="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("Secure"));
    assert!(set_cookie.contains("SameSite=Strict"));
    assert!(set_cookie.contains("Path=/"));
    assert!(set_cookie.contains("Max-Age=604800"));
    let cookie_pair = set_cookie.split(';').next().unwrap().to_owned();

    // 3. Record downloads with referers, register a user, push snapshot, submit feedback.
    let no_redirect = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for (referer, ua) in [
        (Some("https://x.com/sysrootix/status/42"), "Mozilla/5.0 Mac"),
        (
            Some("https://www.github.com/sysrootix/bandito-dev"),
            "Mozilla/5.0",
        ),
        (None, "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"),
    ] {
        let mut req = no_redirect
            .get(format!("{}/download", server.origin))
            .header("user-agent", ua);
        if let Some(r) = referer {
            req = req.header("referer", r);
        }
        let resp = req.send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::FOUND);
    }

    let user = server.register("founder-user@example.org").await;
    check(
        server.push(token(&user), 0, "MacBook", r#"{"secret":"do-not-leak"}"#),
        StatusCode::OK,
    )
    .await;

    let fb = check(
        server
            .api(Method::POST, "feedback")
            .bearer_auth(token(&user))
            .json(&json!({
                "kind": "idea",
                "title": "Добавить горячую клавишу",
                "body": "Быстрый захват по Cmd+Shift+N",
                "app_version": "1.2.1",
                "os_info": "macos aarch64"
            })),
        StatusCode::CREATED,
    )
    .await;
    let fb_id = fb["id"].as_str().unwrap().to_owned();

    // 4. Cookie grants access to /api/v1/admin/stats.
    let stats = check(
        server
            .api(Method::GET, "admin/stats")
            .header("cookie", &cookie_pair),
        StatusCode::OK,
    )
    .await;

    assert_eq!(stats["overview"]["total_users"], 1);
    assert_eq!(stats["overview"]["users_today"], 1);
    assert_eq!(stats["overview"]["total_downloads"], 3);
    assert_eq!(stats["overview"]["downloads_today"], 3);
    assert_eq!(stats["overview"]["active_sync_24h"], 1);
    assert_eq!(stats["overview"]["total_devices"], 1);
    assert_eq!(
        stats["overview"]["total_storage_bytes"],
        r#"{"secret":"do-not-leak"}"#.len() as i64
    );
    assert_eq!(stats["overview"]["total_feedback"], 1);
    assert_eq!(stats["overview"]["new_feedback"], 1);
    assert_eq!(stats["daily_14d"].as_array().unwrap().len(), 14);

    let referrers = stats["referrers"].as_array().unwrap();
    let sources: Vec<&str> = referrers
        .iter()
        .map(|r| r["source"].as_str().unwrap())
        .collect();
    assert!(sources.contains(&"x.com"));
    assert!(sources.contains(&"github.com"));
    assert!(sources.contains(&"direct"));

    // Verify no password_hash or note contents are leaked.
    let raw_stats = stats.to_string();
    assert!(!raw_stats.contains("password_hash"));
    assert!(!raw_stats.contains("do-not-leak"));
    assert_eq!(stats["users"][0]["email"], "founder-user@example.org");
    assert_eq!(stats["users"][0]["device_count"], 1);
    assert_eq!(stats["users"][0]["sync_version"], 1);

    // 5. Bearer token also works and updates feedback status.
    let invalid_status = check(
        server
            .api(Method::POST, &format!("admin/feedback/{fb_id}/status"))
            .bearer_auth(admin_token)
            .json(&json!({"status": "bogus"})),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(invalid_status["error"], "invalid_feedback_status");

    let updated = check(
        server
            .api(Method::POST, &format!("admin/feedback/{fb_id}/status"))
            .bearer_auth(admin_token)
            .json(&json!({"status": "done"})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(updated["ok"], true);
    assert_eq!(updated["status"], "done");

    let after_update = check(
        server
            .api(Method::GET, "admin/stats")
            .bearer_auth(admin_token),
        StatusCode::OK,
    )
    .await;
    assert_eq!(after_update["overview"]["new_feedback"], 0);
    assert_eq!(after_update["feedback"][0]["status"], "done");

    // 6. Delete feedback item.
    let deleted = check(
        server
            .api(Method::DELETE, &format!("admin/feedback/{fb_id}"))
            .header("cookie", &cookie_pair),
        StatusCode::OK,
    )
    .await;
    assert_eq!(deleted["ok"], true);

    check(
        server
            .api(Method::DELETE, &format!("admin/feedback/{fb_id}"))
            .header("cookie", &cookie_pair),
        StatusCode::NOT_FOUND,
    )
    .await;

    let after_delete = check(
        server
            .api(Method::GET, "admin/stats")
            .header("cookie", &cookie_pair),
        StatusCode::OK,
    )
    .await;
    assert_eq!(after_delete["overview"]["total_feedback"], 0);
    assert!(after_delete["feedback"].as_array().unwrap().is_empty());

    // 7. Logout clears cookie.
    let logout = server
        .api(Method::POST, "admin/logout")
        .send()
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::OK);
    assert!(logout.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));

    server.task.abort();
}

#[tokio::test]
async fn legacy_db_without_feedback_status_migrates_safely() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bandito-cloud.sqlite3");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE feedback (
                id TEXT PRIMARY KEY NOT NULL,
                user_email TEXT,
                kind TEXT NOT NULL,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                app_version TEXT NOT NULL,
                os_info TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            INSERT INTO feedback(id, user_email, kind, title, body, app_version, os_info, created_at)
            VALUES('legacy-1', NULL, 'bug', 'Old bug', 'Details', '1.1.0', 'macos', '2026-01-01T00:00:00.000Z');",
        )
        .unwrap();
    }

    let admin_token = "migration-test-token-1234567890";
    let server = Server::open_with_admin(dir, Some(admin_token.into())).await;
    let stats = check(
        server
            .api(Method::GET, "admin/stats")
            .bearer_auth(admin_token),
        StatusCode::OK,
    )
    .await;
    assert_eq!(stats["overview"]["total_feedback"], 1);
    assert_eq!(stats["overview"]["new_feedback"], 1);
    assert_eq!(stats["feedback"][0]["id"], "legacy-1");
    assert_eq!(stats["feedback"][0]["status"], "new");

    server.task.abort();
}

#[tokio::test]
async fn seo_assets_og_image_sitemap_robots_and_structured_data() {
    let server = Server::new().await;

    let og = server
        .http
        .get(format!("{}/og-image.jpg", server.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(og.status(), StatusCode::OK);
    assert_eq!(og.headers()["content-type"], "image/jpeg");
    assert_eq!(og.headers()["cache-control"], "public, max-age=86400");
    let og_bytes = og.bytes().await.unwrap();
    assert!(og_bytes.len() > 10_000);
    assert!(og_bytes.starts_with(b"\xff\xd8\xff"));

    let sitemap = server
        .http
        .get(format!("{}/sitemap.xml", server.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(sitemap.status(), StatusCode::OK);
    assert_eq!(
        sitemap.headers()["content-type"],
        "application/xml; charset=utf-8"
    );
    let sitemap_body = sitemap.text().await.unwrap();
    for loc in [
        "https://bandito.dev/",
        "https://bandito.dev/ru/",
        "https://bandito.dev/llms.txt",
        "https://bandito.dev/llms-full.txt",
        "https://bandito.dev/policy",
        "https://bandito.dev/service",
    ] {
        assert!(sitemap_body.contains(loc), "sitemap missing {loc}");
    }

    let robots = server
        .http
        .get(format!("{}/robots.txt", server.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(robots.status(), StatusCode::OK);
    let robots_body = robots.text().await.unwrap();
    assert!(robots_body.contains("Sitemap: https://bandito.dev/sitemap.xml"));

    let home = server
        .http
        .get(format!("{}/", server.origin))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for marker in [
        r#"rel="canonical" href="https://bandito.dev/""#,
        r#"hreflang="en""#,
        r#"hreflang="ru""#,
        r#"hreflang="x-default""#,
        r##"name="theme-color" content="#0d0d10""##,
        r#"property="og:image" content="https://bandito.dev/og-image.jpg""#,
        r#"name="twitter:card" content="summary_large_image""#,
        r#"name="twitter:image" content="https://bandito.dev/og-image.jpg""#,
        r#"type="application/ld+json""#,
        r#""@type": "SoftwareApplication""#,
        r#""@type": "FAQPage""#,
    ] {
        assert!(home.contains(marker), "index.html missing {marker}");
    }

    server.task.abort();
}

#[tokio::test]
async fn privacy_first_visit_analytics_separates_humans_and_bots_and_computes_funnel() {
    let admin_token = "analytics-secret-token-0123456789";
    let server =
        Server::open_with_admin(TempDir::new().unwrap(), Some(admin_token.into())).await;

    // Human visitor #1 (macOS, Russian, utm_source=twitter) visits / and /policy.
    let mac_ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 Safari/605.1.15";
    let resp = server
        .http
        .get(format!("{}/?utm_source=Twitter&utm_campaign=launch", server.origin))
        .header("x-forwarded-for", "203.0.113.11, 10.0.0.1")
        .header("user-agent", mac_ua)
        .header("referer", "https://t.co/xyz123")
        .header("accept-language", "ru-RU,ru;q=0.9,en-US;q=0.8")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = server
        .http
        .get(format!("{}/policy", server.origin))
        .header("x-forwarded-for", "203.0.113.11")
        .header("user-agent", mac_ua)
        .header("accept-language", "ru-RU,ru;q=0.9")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Human visitor #2 (Windows, English, referer=github.com) visits /.
    let win_ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/128.0.0.0";
    let resp = server
        .http
        .get(format!("{}/", server.origin))
        .header("x-real-ip", "198.51.100.22")
        .header("user-agent", win_ua)
        .header("referer", "https://www.github.com/sysrootix/bandito-dev")
        .header("accept-language", "en-US,en;q=0.9")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Human visitor #3 (iOS, English, direct) visits /llms.txt.
    let ios_ua = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15";
    let resp = server
        .http
        .get(format!("{}/llms.txt", server.origin))
        .header("x-real-ip", "198.51.100.33")
        .header("user-agent", ios_ua)
        .header("accept-language", "en-GB,en;q=0.8")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // AI bots & crawlers: must NOT pollute human counts or funnel.
    for (path, ua) in [
        ("/", "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; GPTBot/1.2)"),
        ("/llms.txt", "ClaudeBot/1.0; +claudebot@anthropic.com"),
        ("/llms-full.txt", "ClaudeBot/1.0; +claudebot@anthropic.com"),
        ("/", "Twitterbot/1.0"),
    ] {
        let resp = server
            .http
            .get(format!("{}{path}", server.origin))
            .header("x-real-ip", "192.0.2.99")
            .header("user-agent", ua)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // 2 downloads + 1 registered user to verify funnel percentages:
    // 4 human visits -> 2 downloads = 50.0%
    // 2 downloads -> 1 user = 50.0%
    let no_redirect = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for _ in 0..2 {
        let dl = no_redirect
            .get(format!("{}/download", server.origin))
            .header(
                "user-agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36",
            )
            .header("referer", "https://bandito.dev/")
            .send()
            .await
            .unwrap();
        assert_eq!(dl.status(), StatusCode::FOUND);
    }
    server.register("funnel@example.org").await;

    // Verify raw IP addresses are NEVER stored anywhere in page_views.
    {
        let db = Connection::open(server.dir.path().join("bandito-cloud.sqlite3")).unwrap();
        let leaked: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM page_views WHERE visitor_hash LIKE '%203.0.113.11%' OR visitor_hash LIKE '%198.51.100.%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leaked, 0);
        let hash_len: i64 = db
            .query_row("SELECT LENGTH(visitor_hash) FROM page_views LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(hash_len, 64);
    }

    let stats = check(
        server
            .api(Method::GET, "admin/stats")
            .bearer_auth(admin_token),
        StatusCode::OK,
    )
    .await;

    assert_eq!(stats["overview"]["total_visits"], 4);
    assert_eq!(stats["overview"]["visits_today"], 4);
    assert_eq!(stats["overview"]["visits_7d"], 4);
    assert_eq!(stats["overview"]["unique_visitors_today"], 3);
    assert_eq!(stats["overview"]["unique_visitors_7d"], 3);
    assert_eq!(stats["overview"]["bot_visits_7d"], 4);
    assert_eq!(stats["overview"]["visit_to_download_pct"], 50.0);
    assert_eq!(stats["overview"]["download_to_reg_pct"], 50.0);

    // Last entry of daily_14d is today.
    let today_point = stats["daily_14d"].as_array().unwrap().last().unwrap();
    assert_eq!(today_point["visits"], 4);
    assert_eq!(today_point["unique_visitors"], 3);
    assert_eq!(today_point["downloads"], 2);
    assert_eq!(today_point["registrations"], 1);

    // UTM overrides t.co referer cleanly.
    let traffic_sources: Vec<(&str, i64)> = stats["traffic_sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["source"].as_str().unwrap(), r["count"].as_i64().unwrap()))
        .collect();
    assert!(traffic_sources.contains(&("twitter", 1)));
    assert!(traffic_sources.contains(&("github.com", 1)));
    assert!(traffic_sources.contains(&("direct", 2)));

    let os_breakdown: Vec<(&str, i64)> = stats["os_breakdown"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["os"].as_str().unwrap(), r["count"].as_i64().unwrap()))
        .collect();
    assert!(os_breakdown.contains(&("macOS", 2)));
    assert!(os_breakdown.contains(&("Windows", 1)));
    assert!(os_breakdown.contains(&("iOS", 1)));

    let lang_breakdown: Vec<(&str, i64)> = stats["lang_breakdown"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["lang"].as_str().unwrap(), r["count"].as_i64().unwrap()))
        .collect();
    assert!(lang_breakdown.contains(&("ru", 2)));
    assert!(lang_breakdown.contains(&("en", 2)));

    let top_pages: Vec<(&str, i64)> = stats["top_pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["path"].as_str().unwrap(), r["count"].as_i64().unwrap()))
        .collect();
    assert!(top_pages.contains(&("/", 2)));
    assert!(top_pages.contains(&("/policy", 1)));
    assert!(top_pages.contains(&("/llms.txt", 1)));

    let ai_bots: Vec<(&str, i64)> = stats["ai_bots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["bot"].as_str().unwrap(), r["count"].as_i64().unwrap()))
        .collect();
    assert!(ai_bots.contains(&("ClaudeBot", 2)));
    assert!(ai_bots.contains(&("GPTBot", 1)));
    assert!(ai_bots.contains(&("Twitterbot", 1)));

    server.task.abort();
}

mod vault {
    use super::*;
    use axum::{
        body::{to_bytes, Body},
        http::Request,
        response::Response,
        Router,
    };
    use flate2::{read::GzDecoder, write::GzEncoder, Compression};
    use futures_util::StreamExt;
    use std::time::Duration;
    use tokio::time::timeout;
    use tower::ServiceExt;

    async fn send(app: &Router, request: Request<Body>, expected: StatusCode) -> Response {
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected);
        response
    }

    async fn json_body(response: Response) -> Value {
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn register(app: &Router, email: &str) -> String {
        let request = Request::post("/api/v1/auth/register")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"email": email,"password":"test-password"}).to_string(),
            ))
            .unwrap();
        token(&json_body(send(app, request, StatusCode::CREATED).await).await).to_owned()
    }

    fn push(token: &str, base: u64) -> Request<Body> {
        let body = json!({"base_version":base, "device_name":"Mac", "payload_json":"[]"});
        Request::post("/api/v1/sync/push")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn gzip_negotiation_and_legacy_routes() {
        let dir = TempDir::new().unwrap();
        let app = router(dir.path()).unwrap();
        let token = register(&app, "gzip@example.org").await;
        let payload = "# Папка\n".repeat(4096);
        let upload = |method: Method, path: &str, body: Body| {
            Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"))
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .header("content-encoding", "gzip")
                .body(body)
                .unwrap()
        };
        let bad = upload(Method::POST, "vault", "broken".into());
        let error = json_body(send(&app, bad, StatusCode::BAD_REQUEST).await).await;
        assert_eq!(error["error"], "invalid_gzip");

        for (base, method, path) in [
            (0, Method::PUT, "vault"),
            (1, Method::POST, "vault"),
            (2, Method::POST, "sync/push"),
        ] {
            let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
            let update = json!({"base_version":base, "device_name":"Mac", "payload_json":payload});
            serde_json::to_writer(&mut gzip, &update).unwrap();
            let request = upload(method, path, gzip.finish().unwrap().into());
            let saved = json_body(send(&app, request, StatusCode::OK).await).await;
            assert_eq!(saved["version"], base + 1);
        }
        for path in ["vault", "sync/pull"] {
            let get = || {
                Request::get(format!("/api/v1/{path}"))
                    .header("authorization", format!("Bearer {token}"))
            };
            let plain = send(&app, get().body(Body::empty()).unwrap(), StatusCode::OK).await;
            assert!(!plain.headers().contains_key("content-encoding"));
            let snapshot = json_body(plain).await;
            assert_eq!(snapshot["payload_json"], payload);
            let encoded = |coding: &str| {
                get()
                    .header("accept-encoding", coding)
                    .body(Body::empty())
                    .unwrap()
            };
            let declined = send(&app, encoded("gzip;q=0"), StatusCode::OK).await;
            assert!(!declined.headers().contains_key("content-encoding"));
            let zipped = send(&app, encoded("br, gzip"), StatusCode::OK).await;
            assert_eq!(zipped.headers()["content-encoding"], "gzip");
            let bytes = to_bytes(zipped.into_body(), payload.len() / 4)
                .await
                .unwrap();
            let decoded: Value = serde_json::from_reader(GzDecoder::new(&bytes[..])).unwrap();
            assert_eq!(decoded, snapshot);
        }
    }

    #[tokio::test]
    async fn events_are_authenticated_user_scoped_and_resume_at_latest_version() {
        let dir = TempDir::new().unwrap();
        let app = router(dir.path()).unwrap();
        let events = || Request::get("/api/v1/events");
        send(
            &app,
            events().body(Body::empty()).unwrap(),
            StatusCode::UNAUTHORIZED,
        )
        .await;
        let a = register(&app, "a@example.org").await;
        let b = register(&app, "b@example.org").await;
        let subscribe = || {
            send(
                &app,
                events()
                    .header("authorization", format!("Bearer {a}"))
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::OK,
            )
        };
        let response = subscribe().await;
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        let mut stream = response.into_body().into_data_stream();
        send(&app, push(&b, 0), StatusCode::OK).await;
        send(&app, push(&a, 1), StatusCode::CONFLICT).await;
        assert!(timeout(Duration::from_millis(150), stream.next())
            .await
            .is_err());

        send(&app, push(&a, 0), StatusCode::OK).await;
        let first = timeout(Duration::from_secs(3), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(first, "event: vault_updated\ndata: {\"version\":1}\n\n");
        drop(stream);
        send(&app, push(&a, 1), StatusCode::OK).await;
        let mut resumed = subscribe().await.into_body().into_data_stream();
        let latest = timeout(Duration::from_secs(3), resumed.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(latest, "event: vault_updated\ndata: {\"version\":2}\n\n");
    }
}

#[tokio::test]
async fn admin_period_filters_breakdowns_and_preserves_default_history() {
    let token = "test-period-admin-123456";
    let s = Server::open_with_admin(TempDir::new().unwrap(), Some(token.into())).await;
    let db = Connection::open(s.dir.path().join("bandito-cloud.sqlite3")).unwrap();
    for (path, offset, bot) in [("/ru/", 0, 0), ("/old", 8, 0), ("/bot", 1, 1)] {
        db.execute(
            "INSERT INTO page_views(path, visitor_hash, is_bot, created_at)
             VALUES (?1, 'test', ?2, strftime('%Y-%m-%dT12:00:00.000Z', 'now', ?3))",
            rusqlite::params![path, bot, format!("-{offset} days")],
        )
        .unwrap();
    }
    let get = |path| s.api(Method::GET, path).bearer_auth(token);
    let original = check(get("admin/stats"), StatusCode::OK).await;
    assert_eq!(original["top_pages"].as_array().unwrap().len(), 2);
    assert!(original.get("period").is_none());
    for days in [7, 14, 30] {
        let path = format!("admin/stats?days={days}");
        let data = check(s.api(Method::GET, &path).bearer_auth(token), StatusCode::OK).await;
        assert_eq!(data["daily_14d"], original["daily_14d"]);
        assert_eq!(data["period"]["bots"], 1);
        for key in ["current", "previous"] {
            assert_eq!(data["period"][key].as_array().unwrap().len(), days);
        }
        if days == 7 {
            assert_eq!(data["period"]["previous"][5]["visits"], 1);
            assert_eq!(data["top_pages"], json!([{"path":"/ru/", "count":1}]));
            assert_eq!(data["traffic_sources"][0]["count"], 1);
        } else {
            assert_eq!(data["top_pages"].as_array().unwrap().len(), 2);
        }
    }
    check(get("admin/stats?days=9999"), StatusCode::BAD_REQUEST).await;
    check(
        s.api(Method::GET, "admin/stats?days=7"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
}
