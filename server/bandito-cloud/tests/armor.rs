use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::{Request, StatusCode},
    Router,
};
use bandito_cloud::router;
use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    token: &str,
    body: Value,
    status: u16,
) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{path}"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), status, "{method} {path}");
    let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

async fn register(app: &Router, email: &str) -> String {
    call(
        app,
        "POST",
        "auth/register",
        "",
        json!({"email":email,"password":"test-password","device_name":"phone"}),
        201,
    )
    .await["token"]
        .as_str()
        .unwrap()
        .into()
}

#[tokio::test]
async fn limits_apply_before_validation_and_across_ips_for_one_email() {
    let dir = TempDir::new().unwrap();
    let app = router(dir.path()).unwrap();
    for (path, max) in [("auth/register", 10), ("feedback", 5), ("auth/login", 10)] {
        for i in 0..=max {
            let login = path == "auth/login";
            let email = if i == max {
                " TEST@example.org "
            } else {
                "test@example.org"
            };
            let ip = if login { i + 1 } else { 100 };
            let req = Request::post(format!("/api/v1/{path}"))
                .extension(ConnectInfo(
                    "127.0.0.1:4410".parse::<std::net::SocketAddr>().unwrap(),
                ))
                .header("x-forwarded-for", format!("192.0.2.{i}, 203.0.113.{ip}"))
                .header("content-type", "application/json")
                .body(Body::from(if login {
                    json!({"email":email,"password":"wrong"}).to_string()
                } else {
                    "{}".into()
                }))
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            if i == max {
                assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
                assert!(
                    res.headers()["retry-after"]
                        .to_str()
                        .unwrap()
                        .parse::<u64>()
                        .unwrap()
                        > 0
                );
            } else if login {
                assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
            } else {
                assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
            }
        }
    }
}

#[tokio::test]
async fn sessions_batch_activity_expire_and_revoke() {
    let dir = TempDir::new().unwrap();
    let app = router(dir.path()).unwrap();
    let token = register(&app, "test@example.org").await;
    let db = Connection::open(dir.path().join("bandito-cloud.sqlite3")).unwrap();
    db.execute_batch("CREATE TABLE touches(x);
        CREATE TRIGGER count_updates AFTER UPDATE OF last_seen_at ON sessions BEGIN INSERT INTO touches VALUES(1); END;
        UPDATE sessions SET last_seen_at=datetime('now','-6 minutes');").unwrap();
    for _ in 0..3 {
        call(&app, "GET", "auth/me", &token, Value::Null, 200).await;
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM touches", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    let login = call(
        &app,
        "POST",
        "auth/login",
        "",
        json!({"email":"test@example.org","password":"test-password"}),
        200,
    )
    .await;
    let other = login["token"].as_str().unwrap();
    let device = login["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["is_current"] == false)
        .unwrap();
    let path = format!("devices/{}", device["id"].as_str().unwrap());
    call(&app, "DELETE", &path, &token, Value::Null, 404).await;
    call(&app, "DELETE", &path, other, Value::Null, 204).await;
    call(&app, "GET", "auth/me", &token, Value::Null, 401).await;
    db.execute_batch("UPDATE sessions SET last_seen_at=datetime('now','-15 days')")
        .unwrap();
    call(&app, "GET", "auth/me", other, Value::Null, 401).await;
    db.execute_batch(
        "UPDATE sessions SET last_seen_at=datetime('now'),expires_at=datetime('now','-1 second')",
    )
    .unwrap();
    call(&app, "GET", "auth/me", other, Value::Null, 401).await;
}

#[tokio::test]
async fn restore_is_scoped_monotonic_and_pruned() {
    let dir = TempDir::new().unwrap();
    let app = router(dir.path()).unwrap();
    let token = register(&app, "test@example.org").await;
    for i in 1..=7 {
        call(
            &app,
            "POST",
            "sync/push",
            &token,
            json!({"device_name":"Mac","payload_json":format!("Я{i}"),"base_version":i-1}),
            200,
        )
        .await;
    }
    let list = call(&app, "GET", "sync/revisions", &token, Value::Null, 200).await;
    assert_eq!(list.as_array().unwrap().len(), 5);
    assert_eq!(list[0]["version"], 7);
    assert_eq!(list[4]["version"], 3);
    assert_eq!(list[4]["size_bytes"], 3);
    assert!(list[0].get("payload_json").is_none());
    let other = register(&app, "other@example.org").await;
    call(&app, "POST", "sync/restore/3", &other, Value::Null, 404).await;
    call(&app, "POST", "sync/restore/2", &token, Value::Null, 404).await;
    let saved = call(&app, "POST", "sync/restore/3", &token, Value::Null, 200).await;
    assert_eq!(saved["version"], 8);
    let head = call(&app, "GET", "sync/pull", &token, Value::Null, 200).await;
    assert_eq!(head["payload_json"], "Я3");
    assert_eq!(head["updated_by_device"], "phone");
    call(&app, "POST", "sync/restore/3", &token, Value::Null, 404).await;
    let db = Connection::open(dir.path().join("bandito-cloud.sqlite3")).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM vault_revisions", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        5
    );
}
