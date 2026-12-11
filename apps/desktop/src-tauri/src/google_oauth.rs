//! Loopback authorization runs in the system browser. The webview receives
//! only account metadata; Google credentials stay in the encrypted vault.
use crate::{cloud, with_services, Result, Shared};
use bandito_cloud::{
    client::CloudClient,
    model::{GoogleAccessToken, GoogleAccountTokens, GoogleExchange, GoogleRefresh},
};
use bandito_secrets::SecretVault;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use rand::{rngs::OsRng, RngCore};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::State;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const CALLBACK: &str = "/oauth/google/callback";
const SCOPES: &str = "openid email profile https://www.googleapis.com/auth/gmail.modify https://www.googleapis.com/auth/gmail.send https://www.googleapis.com/auth/calendar.readonly";
const LOCAL_ERROR: &str = "Не удалось открыть данные аккаунта Google.";
const RECONNECT: &str = "Подключите аккаунт Google ещё раз.";
const CONFIG_ERROR: &str = "Вход через Google не настроен на сервере Bandito.";
const EXCHANGE_ERROR: &str = "Google не подтвердил вход. Попробуйте подключить аккаунт ещё раз.";
const COLORS: &[&str] = &[
    "#E8A174", "#86B5AD", "#AF9FD2", "#DEA1AA", "#92B2D5", "#B9BB83", "#C1A291", "#8EBBCA",
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GoogleAccount {
    pub id: String,
    pub email: String,
    pub name: Option<String>,
    pub picture: Option<String>,
    pub color: String,
    pub scopes: Vec<String>,
    pub connected_at: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Issuer {
    client_id: String,
    // Bind refreshes to the same broker that exchanged the code.
    server: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: String,
    expires_at_unix: i64,
    issuer: Issuer,
}

fn key(id: &str) -> String {
    format!("google_oauth:{id}")
}

fn store(root: &Path) -> Result<SecretVault> {
    cloud::storage::safe_path(root, Path::new(".bandito/secrets"))
        .and_then(SecretVault::open)
        .map_err(|_| LOCAL_ERROR.into())
}

fn account_lock(root: &Path) -> Result<File> {
    bandito_core::prepare_metadata(root).map_err(|_| LOCAL_ERROR)?;
    let path = cloud::storage::safe_path(root, Path::new(".bandito/index.db-google-lock"))
        .map_err(|_| LOCAL_ERROR)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| LOCAL_ERROR)?;
    lock.lock().map_err(|_| LOCAL_ERROR)?;
    Ok(lock)
}

pub(crate) fn accounts(root: &Path) -> Result<Vec<GoogleAccount>> {
    let path = cloud::storage::safe_path(root, Path::new(cloud::GOOGLE_ACCOUNTS))
        .map_err(|_| LOCAL_ERROR)?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| LOCAL_ERROR.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(vec![]),
        Err(_) => Err(LOCAL_ERROR.into()),
    }
}

fn save_accounts(root: &Path, accounts: &[GoogleAccount]) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(accounts).map_err(|_| LOCAL_ERROR)?;
    cloud::storage::replace(root, Path::new(cloud::GOOGLE_ACCOUNTS), &bytes)
        .map_err(|_| LOCAL_ERROR.into())
}

fn save_tokens(store: &SecretVault, id: &str, tokens: &Tokens) -> Result<()> {
    let json = serde_json::to_string(tokens).map_err(|_| LOCAL_ERROR)?;
    store
        .set(&key(id), &json, "Google OAuth")
        .map_err(|_| LOCAL_ERROR.into())
}

fn expiry(seconds: u64) -> Result<i64> {
    i64::try_from(seconds)
        .ok()
        .filter(|s| *s > 0)
        .and_then(|s| Utc::now().timestamp().checked_add(s))
        .ok_or(EXCHANGE_ERROR.into())
}

fn persist_account(
    root: &Path,
    grant: GoogleAccountTokens,
    issuer: Issuer,
) -> Result<GoogleAccount> {
    let _lock = account_lock(root)?;
    cloud::prepare_ignore(root)?;
    let mut list = accounts(root)?;
    let scopes: Vec<_> = grant.scope.split_whitespace().map(str::to_owned).collect();
    if ![
        "https://www.googleapis.com/auth/gmail.modify",
        "https://www.googleapis.com/auth/calendar.readonly",
    ]
    .iter()
    .all(|required| scopes.iter().any(|scope| scope == required))
    {
        return Err("Разрешите доступ к Gmail и Google Календарю при подключении.".into());
    }
    let email = grant.email.trim();
    if email.is_empty() || email.chars().any(char::is_control) || grant.access_token.is_empty() {
        return Err(EXCHANGE_ERROR.into());
    }
    // A stable opaque identifier also keeps email addresses out of secret metadata.
    let id = URL_SAFE_NO_PAD.encode(Sha256::digest(email.to_lowercase().as_bytes()));
    let existing = list.iter().find(|a| a.id == id);
    let color = existing.map(|a| a.color.clone()).unwrap_or_else(|| {
        COLORS
            .iter()
            .min_by_key(|color| list.iter().filter(|a| &a.color == *color).count())
            .unwrap()
            .to_string()
    });
    let store = store(root)?;
    let previous = store.get(&key(&id)).map_err(|_| LOCAL_ERROR)?;
    let refresh = grant
        .refresh_token
        .filter(|s| !s.is_empty())
        .or_else(|| {
            serde_json::from_str::<Tokens>(previous.as_deref()?)
                .ok()
                .filter(|old| old.issuer == issuer)
                .map(|old| old.refresh_token)
        })
        .ok_or(RECONNECT)?;
    let account = GoogleAccount {
        id: id.clone(),
        email: email.into(),
        name: grant.name,
        picture: grant.picture,
        color,
        scopes,
        connected_at: existing
            .map(|a| a.connected_at.clone())
            .unwrap_or_else(|| Utc::now().to_rfc3339()),
    };
    let tokens = Tokens {
        access_token: grant.access_token,
        refresh_token: refresh,
        expires_at_unix: expiry(grant.expires_in)?,
        issuer,
    };
    save_tokens(&store, &id, &tokens)?;
    if let Some(old) = list.iter_mut().find(|a| a.id == id) {
        *old = account.clone();
    } else {
        list.push(account.clone());
    }
    if let Err(e) = save_accounts(root, &list) {
        if let Some(old) = previous {
            store
                .set(&key(&id), &old, "Google OAuth")
                .map_err(|_| LOCAL_ERROR)?;
        } else {
            store.delete(&key(&id)).map_err(|_| LOCAL_ERROR)?;
        }
        return Err(e);
    }
    Ok(account)
}

fn disconnect(root: &Path, id: &str) -> Result<()> {
    let _lock = account_lock(root)?;
    let mut list = accounts(root)?;
    list.retain(|a| a.id != id);
    save_accounts(root, &list)?;
    store(root)?.delete(&key(id)).map_err(|_| LOCAL_ERROR)?;
    Ok(())
}

fn random_string() -> Result<String> {
    let mut bytes = [0; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| "Не удалось начать безопасный вход.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn authorization_url(client_id: &str, redirect: &str, verifier: &str, state: &str) -> Url {
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        (
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
        ),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("access_type", "offline"),
        ("prompt", "consent select_account"),
        ("scope", SCOPES),
    ]);
    url
}

fn callback(line: &str, state: &str) -> Option<Result<String>> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let (path, query) = parts.next()?.split_once('?')?;
    if path != CALLBACK || parts.next()? != "HTTP/1.1" || parts.next().is_some() {
        return None;
    }
    let url = Url::parse(&format!("http://127.0.0.1{CALLBACK}?{query}")).ok()?;
    let one = |key| {
        let mut entries = url
            .query_pairs()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned());
        let value = entries.next()?;
        entries.next().is_none().then_some(value)
    };
    if one("state").as_deref() != Some(state) {
        return None;
    }
    if one("error").is_some() {
        return Some(Err("Вход через Google отменён.".into()));
    }
    Some(
        one("code")
            .filter(|v| !v.is_empty())
            .ok_or(EXCHANGE_ERROR.into()),
    )
}

async fn browser_reply(socket: &mut TcpStream, success: bool) {
    let message = if success {
        "Готово! Аккаунт Google подключён — можно вернуться в Bandito"
    } else {
        "Вход не завершён. Вернитесь в Bandito."
    };
    let html = format!(
        r#"<!doctype html><html lang="ru"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Bandito · Google</title><style>body{{color:#f3efea;background:#171719;font:18px system-ui;display:grid;place-content:center;min-height:90vh;margin:0}}main{{max-width:32em;margin:1em;padding:2em;border-radius:18px;background:#242426}}b{{color:#eba366}}h1{{font-size:1.5em}}</style><main><b>Bandito</b><h1>{message}</h1></main></html>"#
    );
    let status = if success { "200 OK" } else { "400 Bad Request" };
    let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n{html}", html.len());
    let _ = timeout(
        Duration::from_secs(2),
        socket.write_all(response.as_bytes()),
    )
    .await;
}

async fn wait_for_code(listener: TcpListener, state: &str) -> Result<(TcpStream, String)> {
    let wait = async {
        loop {
            let (mut socket, _) = listener.accept().await.map_err(|_| EXCHANGE_ERROR)?;
            // Limit each connection as well as the overall authorization window.
            let read = async {
                let mut request = Vec::new();
                let mut buf = [0; 1024];
                while request.len() < 8192 {
                    let count = socket.read(&mut buf).await.ok()?;
                    if count == 0 {
                        break;
                    }
                    request.extend_from_slice(&buf[..count]);
                    if request.windows(4).any(|s| s == b"\r\n\r\n") {
                        break;
                    }
                }
                callback(std::str::from_utf8(&request).ok()?.lines().next()?, state)
            };
            if let Ok(Some(result)) = timeout(Duration::from_secs(2), read).await {
                match result {
                    Ok(code) => return Ok((socket, code)),
                    Err(e) => {
                        browser_reply(&mut socket, false).await;
                        return Err(e);
                    }
                }
            }
            browser_reply(&mut socket, false).await;
        }
    };
    timeout(Duration::from_secs(180), wait)
        .await
        .map_err(|_| "Время входа истекло. Попробуйте ещё раз.")?
}

enum Provider {
    Broker {
        client: CloudClient,
        session: String,
    },
    Direct(bandito_cloud::oauth::GoogleOAuth),
}

impl Provider {
    async fn exchange(&self, request: &GoogleExchange) -> Result<GoogleAccountTokens> {
        match self {
            Self::Broker { client, session } => client
                .google_exchange(session, request)
                .await
                .map_err(|_| EXCHANGE_ERROR.into()),
            Self::Direct(client) => client
                .exchange(request)
                .await
                .map_err(|_| EXCHANGE_ERROR.into()),
        }
    }

    async fn refresh(&self, request: &GoogleRefresh) -> Result<GoogleAccessToken> {
        match self {
            Self::Broker { client, session } => client
                .google_refresh(session, request)
                .await
                .map_err(|e| match e {
                    bandito_cloud::client::Error::Api { error, .. } if error == "google_invalid_grant" => RECONNECT.into(),
                    _ => "Не удалось обновить доступ к Google. Проверьте сеть и вход в облако Bandito.".into(),
                }),
            Self::Direct(client) => client.refresh(request).await.map_err(|_| RECONNECT.into()),
        }
    }
}

fn local_provider() -> Result<(Issuer, Provider)> {
    let env = |name| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or(CONFIG_ERROR)
    };
    let client_id = env("BANDITO_GOOGLE_CLIENT_ID")?;
    let secret = env("BANDITO_GOOGLE_CLIENT_SECRET")?;
    let client = bandito_cloud::oauth::GoogleOAuth::new(client_id.clone(), secret)
        .map_err(|_| CONFIG_ERROR)?;
    Ok((
        Issuer {
            client_id,
            server: None,
        },
        Provider::Direct(client),
    ))
}

async fn connect_provider(root: PathBuf) -> Result<(Issuer, Provider)> {
    let session = tauri::async_runtime::spawn_blocking(move || cloud::google_session(&root))
        .await
        .map_err(|_| LOCAL_ERROR)??;
    if let Some((server, session)) = session {
        let client = CloudClient::new(&server).map_err(|_| CONFIG_ERROR)?;
        match client.google_config().await {
            Ok(config) if config.enabled => {
                let client_id = config
                    .client_id
                    .filter(|id| !id.is_empty())
                    .ok_or(CONFIG_ERROR)?;
                return Ok((
                    Issuer {
                        client_id,
                        server: Some(server),
                    },
                    Provider::Broker { client, session },
                ));
            }
            Err(_) => {
                return local_provider().map_err(|_| {
                    "Не удалось получить настройки входа Google с сервера Bandito.".into()
                })
            }
            _ => (),
        }
    }
    local_provider()
}

// Callers run token access on a blocking worker. A stable interprocess lock
// keeps a refresh from racing a disconnect or replacing a newer grant.
pub(crate) fn valid_access_token(root: &Path, account_id: &str) -> Result<String> {
    let _lock = account_lock(root)?;
    if !accounts(root)?.iter().any(|a| a.id == account_id) {
        return Err(RECONNECT.into());
    }
    let store = store(root)?;
    let json = store
        .get(&key(account_id))
        .map_err(|_| LOCAL_ERROR)?
        .ok_or(RECONNECT)?;
    let mut tokens: Tokens = serde_json::from_str(&json).map_err(|_| RECONNECT)?;
    if tokens.expires_at_unix <= Utc::now().timestamp() + 60 {
        let provider = if let Some(origin) = &tokens.issuer.server {
            let (server, session) = cloud::google_session(root)?
                .filter(|(server, _)| server == origin)
                .ok_or("Войдите в тот сервер Bandito, через который подключён аккаунт Google.")?;
            Provider::Broker {
                client: CloudClient::new(&server).map_err(|_| CONFIG_ERROR)?,
                session,
            }
        } else {
            let (issuer, client) = local_provider()?;
            if issuer != tokens.issuer {
                return Err(RECONNECT.into());
            }
            client
        };
        let fresh = tauri::async_runtime::block_on(provider.refresh(&GoogleRefresh {
            refresh_token: tokens.refresh_token.clone(),
        }))?;
        if fresh.access_token.is_empty() {
            return Err(RECONNECT.into());
        }
        tokens.access_token = fresh.access_token;
        tokens.expires_at_unix = expiry(fresh.expires_in)?;
        save_tokens(&store, account_id, &tokens)?;
    }
    Ok(tokens.access_token)
}

#[tauri::command]
pub(crate) async fn list_google_accounts(state: State<'_, Shared>) -> Result<Vec<GoogleAccount>> {
    with_services(state, |s| accounts(s.vault.root())).await
}

#[tauri::command]
pub(crate) async fn disconnect_google_account(
    state: State<'_, Shared>,
    account_id: String,
) -> Result<()> {
    let root = with_services(state, |s| Ok(s.vault.root().to_owned())).await?;
    tauri::async_runtime::spawn_blocking(move || disconnect(&root, &account_id))
        .await
        .map_err(|_| LOCAL_ERROR)?
}

#[tauri::command]
pub(crate) async fn connect_google_account(state: State<'_, Shared>) -> Result<GoogleAccount> {
    let root = with_services(state, |s| Ok(s.vault.root().to_owned())).await?;
    let (issuer, provider) = connect_provider(root.clone()).await?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "Не удалось открыть локальный порт для входа Google.")?;
    let port = listener.local_addr().map_err(|_| EXCHANGE_ERROR)?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK}");
    let code_verifier = random_string()?;
    let state = random_string()?;
    let url = authorization_url(&issuer.client_id, &redirect_uri, &code_verifier, &state);
    #[cfg(not(target_os = "windows"))]
    crate::calendar::open_external_url(url.into()).await?;
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url.as_str()])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|_| "Не удалось открыть браузер.")?;
    }
    let (mut socket, code) = wait_for_code(listener, &state).await?;
    let result = async {
        let grant = provider
            .exchange(&GoogleExchange {
                code,
                code_verifier,
                redirect_uri,
            })
            .await?;
        tauri::async_runtime::spawn_blocking(move || persist_account(&root, grant, issuer))
            .await
            .map_err(|_| LOCAL_ERROR)?
    }
    .await;
    browser_reply(&mut socket, result.is_ok()).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_uses_s256_and_an_independent_random_state() {
        let verifier = random_string().unwrap();
        let state = random_string().unwrap();
        assert_ne!(verifier, state);
        assert_eq!(verifier.len(), 43);
        let url = authorization_url(
            "example",
            "http://localhost:8000/cb",
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            &state,
        );
        assert!(url
            .query_pairs()
            .any(|(k, v)| k == "code_challenge"
                && v == "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(!url.as_str().contains("code_verifier"));
    }

    #[test]
    fn callback_requires_one_matching_state_and_code() {
        let cb = |q| callback(&format!("GET {CALLBACK}?{q} HTTP/1.1"), "bound");
        assert_eq!(cb("state=bound&code=a%2Bb").unwrap().unwrap(), "a+b");
        assert!(cb("state=other&code=a").is_none());
        assert!(cb("state=bound&state=other&code=a").is_none());
        assert!(cb("state=bound&code=a&code=b").unwrap().is_err());
        assert!(cb("state=bound&error=access_denied").unwrap().is_err());
        assert!(callback("GET /?state=bound&code=a HTTP/1.1", "bound").is_none());
    }

    fn grant(email: &str) -> GoogleAccountTokens {
        GoogleAccountTokens {
            email: email.into(),
            access_token: "mock-access-only".into(),
            refresh_token: Some("mock-refresh-only".into()),
            expires_in: 3600,
            scope: SCOPES.into(),
            name: None,
            picture: None,
        }
    }
    fn issuer() -> Issuer {
        Issuer {
            client_id: "desktop-test".into(),
            server: None,
        }
    }

    #[test]
    fn encrypted_accounts_reconnect_and_disconnect_independently() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let a = persist_account(root, grant("a@example.test"), issuer()).unwrap();
        let b = persist_account(root, grant("b@example.test"), issuer()).unwrap();
        assert_ne!(a.color, b.color);
        let mut next = grant("A@example.test");
        next.refresh_token = None;
        next.access_token = "second-mock-access".into();
        assert_eq!(persist_account(root, next, issuer()).unwrap().id, a.id);
        assert_eq!(
            valid_access_token(root, &a.id).unwrap(),
            "second-mock-access"
        );
        for file in [cloud::GOOGLE_ACCOUNTS, ".bandito/secrets/secrets.enc.json"] {
            let raw = fs::read_to_string(root.join(file)).unwrap();
            assert!(!raw.contains("mock-access") && !raw.contains("mock-refresh"));
        }
        disconnect(root, &a.id).unwrap();
        assert_eq!(accounts(root).unwrap().len(), 1);
        assert!(store(root).unwrap().get(&key(&a.id)).unwrap().is_none());
        assert_eq!(valid_access_token(root, &b.id).unwrap(), "mock-access-only");
    }
    #[tokio::test]
    async fn ignores_unrelated_callback_then_accepts_the_browser() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let worker = tokio::spawn(async move {
            let (mut stream, code) = wait_for_code(listener, "expected-state").await.unwrap();
            browser_reply(&mut stream, true).await;
            code
        });
        let client = reqwest::Client::new();
        let url = format!("http://{address}{CALLBACK}");
        let unrelated = client
            .get(&url)
            .query(&[("state", "wrong"), ("code", "x")])
            .send()
            .await
            .unwrap();
        assert_eq!(unrelated.status(), 400);
        let valid = client
            .get(&url)
            .query(&[("state", "expected-state"), ("code", "code+1")])
            .send()
            .await
            .unwrap();
        assert_eq!(valid.status(), 200);
        assert!(valid
            .text()
            .await
            .unwrap()
            .contains("Аккаунт Google подключён"));
        assert_eq!(worker.await.unwrap(), "code+1");
    }

    #[tokio::test]
    async fn concurrent_expiring_tokens_refresh_once_on_the_original_broker() {
        use axum::{extract::Json, http::HeaderMap, routing::post, Router};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        let router = Router::new().route("/api/v1/oauth/google/refresh", post(move |headers:HeaderMap, Json(input): Json<GoogleRefresh>| async move {
            assert_eq!(headers["authorization"],"Bearer test-session");
            assert_eq!(input.refresh_token,"mock-refresh-only");
            calls.fetch_add(1,Ordering::SeqCst);
            Json(serde_json::json!({"access_token":"new-test-access","expires_in":3600,"scope":SCOPES}))
        }));
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let tmp = tempfile::tempdir().unwrap();
        let session_path = tmp.path().join(".bandito/cloud-session.json");
        let mut grant = grant("owner@example.test");
        grant.expires_in = 45;
        let a = persist_account(
            tmp.path(),
            grant,
            Issuer {
                client_id: "test-client".into(),
                server: Some(origin.clone()),
            },
        )
        .unwrap();
        let session = |url: &str| {
            serde_json::json!({"server_url":url,"token":"test-session","email":"owner@example.test","display_name":"Test","last_version":0}).to_string()
        };
        fs::write(&session_path, session("http://localhost:1")).unwrap();
        assert!(valid_access_token(tmp.path(), &a.id).is_err());
        fs::write(&session_path, session(&origin)).unwrap();
        let refresh = || {
            let path = tmp.path().to_owned();
            let id = a.id.clone();
            tokio::task::spawn_blocking(move || valid_access_token(&path, &id))
        };
        let (one, two) = tokio::join!(refresh(), refresh());
        assert_eq!(one.unwrap().unwrap(), "new-test-access");
        assert_eq!(two.unwrap().unwrap(), "new-test-access");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(
            !fs::read_to_string(tmp.path().join(".bandito/secrets/secrets.enc.json"))
                .unwrap()
                .contains("new-test-access")
        );
        task.abort();
    }
}
