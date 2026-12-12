use argon2::{
    password_hash::{PasswordHash, SaltString},
    Argon2, PasswordHasher, PasswordVerifier,
};
use axum::{
    extract::{FromRequestParts, State},
    http::{header, request::Parts, StatusCode},
    Json,
};
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::sync::Arc;

use crate::{model::*, now, ApiError, App, Body, Result};

pub(crate) struct Session {
    pub user_id: String,
    pub(crate) token_hash: String,
}

impl FromRequestParts<App> for Session {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &App) -> Result<Self> {
        let (scheme, token) = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split_once(' '))
            .ok_or_else(ApiError::unauthorized)?;
        if !scheme.eq_ignore_ascii_case("bearer")
            || token.len() != 64
            || !token.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(ApiError::unauthorized());
        }
        let token_hash = digest(token);
        state
            .db
            .run(move |conn| {
                let (user_id, stale): (String, bool) = conn
                    .query_row(
                        "SELECT user_id, julianday(last_seen_at)<julianday('now','-5 minutes')
                         FROM active_sessions WHERE token_hash=?",
                        [&token_hash],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?
                    .ok_or_else(ApiError::unauthorized)?;
                if stale {
                    conn.execute(
                        "UPDATE sessions SET last_seen_at=? WHERE token_hash=?
                         AND julianday(last_seen_at)<julianday('now','-5 minutes')
                         AND julianday(last_seen_at)>julianday('now','-14 days')
                         AND julianday(expires_at)>julianday('now')",
                        params![now(), token_hash],
                    )?;
                }
                Ok(Self {
                    user_id,
                    token_hash,
                })
            })
            .await
    }
}

fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub(crate) async fn optional_user_email(
    headers: &axum::http::HeaderMap,
    app: &App,
) -> Result<Option<String>> {
    let Some((scheme, token)) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
    else {
        return Ok(None);
    };
    if !scheme.eq_ignore_ascii_case("bearer")
        || token.len() != 64
        || !token.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(None);
    }
    let token_hash = digest(token);
    app.db
        .run(move |conn| {
            let email = conn
                .query_row(
                    "SELECT u.email FROM active_sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?",
                    [token_hash],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            Ok(email)
        })
        .await
}

pub(crate) fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(ApiError::internal)
}

async fn password_job<T: Send + 'static>(
    app: &App,
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let permit = Arc::clone(&app.passwords)
        .try_acquire_owned()
        .map_err(|_| ApiError(StatusCode::SERVICE_UNAVAILABLE, "server_busy"))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        job()
    })
    .await
    .map_err(ApiError::internal)?
}

fn email(value: &str) -> Result<String> {
    let value = value.trim().to_ascii_lowercase();
    let valid = value.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && local.len() <= 64
            && !local.starts_with('.')
            && !local.ends_with('.')
            && !local.contains("..")
            && local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
            && domain.contains('.')
            && domain.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    });
    if !valid || value.len() > 254 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_email"));
    }
    Ok(value)
}

pub(crate) fn label(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_name"));
    }
    Ok(value)
}

fn devices(conn: &Connection, session: &Session) -> Result<Vec<Device>> {
    let mut stmt = conn.prepare(
        "SELECT device_name, platform, created_at, last_seen_at, token_hash=?, device_id FROM active_sessions
         WHERE user_id=? ORDER BY created_at, device_id",
    )?;
    let rows = stmt.query_map(params![session.token_hash, session.user_id], |row| {
        Ok(Device {
            device_name: row.get(0)?,
            platform: row.get(1)?,
            created_at: row.get(2)?,
            last_seen_at: row.get(3)?,
            is_current: row.get(4)?,
            id: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn sign_in(
    conn: &Connection,
    user: User,
    name: Option<String>,
    platform: Option<String>,
) -> Result<SignedIn> {
    let mut bytes = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(ApiError::internal)?;
    let token = hex::encode(bytes);
    let session = Session {
        user_id: user.id.clone(),
        token_hash: digest(&token),
    };
    conn.execute(
        "INSERT INTO sessions(token_hash,user_id,device_name,platform,created_at,last_seen_at,expires_at,device_id)
         VALUES(?1,?2,?3,?4,?5,?5,strftime('%Y-%m-%dT%H:%M:%fZ',?5,'+30 days'),lower(hex(randomblob(16))))",
        params![
            session.token_hash,
            user.id,
            label(name.as_deref().unwrap_or("Unknown device"))?,
            label(platform.as_deref().unwrap_or("unknown"))?,
            now()
        ],
    )?;
    Ok(SignedIn {
        devices: devices(conn, &session)?,
        user,
        token,
    })
}

pub(crate) async fn register(
    State(app): State<App>,
    Body(req): Body<Register>,
) -> Result<(StatusCode, Json<SignedIn>)> {
    let email = email(&req.email)?;
    if req.password.chars().count() < 8 || req.password.len() > 1024 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_password_length"));
    }
    let display_name = label(
        req.display_name
            .as_deref()
            .unwrap_or_else(|| email.split('@').next().unwrap_or(&email)),
    )?
    .to_owned();
    let user = User {
        id: uuid::Uuid::new_v4().to_string(),
        email,
        display_name,
    };
    let hash = password_job(&app, move || hash_password(&req.password)).await?;
    let telegram = crate::feedback::read_telegram_config();
    let notify = telegram.is_some();
    let (signed, total) = app
        .db
        .write(move |conn| {
            let inserted = conn.execute(
            "INSERT INTO users(id,email,password_hash,display_name,created_at) VALUES(?,?,?,?,?)
             ON CONFLICT(email) DO NOTHING",
            params![user.id, user.email, hash, user.display_name, now()],
        )?;
            if inserted == 0 {
                return Err(ApiError(StatusCode::CONFLICT, "email_already_registered"));
            }
            let signed = sign_in(conn, user, req.device_name, req.platform)?;
            let total = notify
                .then(|| {
                    conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get::<_, i64>(0))
                })
                .transpose()?;
            Ok((signed, total))
        })
        .await?;
    if let Some((config, total)) = telegram.zip(total) {
        if let Some(device) = signed.devices.iter().find(|d| d.is_current) {
            let text = format!(
                "Новая регистрация Bandito\nИмя: {}\nПлатформа: {}\nВсего пользователей: {total}",
                signed.user.display_name, device.platform
            );
            crate::feedback::send_telegram(config, text, "registration".into());
        }
    }
    Ok((StatusCode::CREATED, Json(signed)))
}

pub(crate) async fn login(
    State(app): State<App>,
    Body(req): Body<Login>,
) -> axum::response::Result<Json<SignedIn>> {
    let email = email(&req.email).map_err(|_| ApiError::unauthorized())?;
    app.limits.login(&email).map_err(crate::rate_limit::retry)?;
    Ok(authenticate(app, req, email).await?)
}

async fn authenticate(app: App, req: Login, email: String) -> Result<Json<SignedIn>> {
    let account = app
        .db
        .run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT id,email,display_name,password_hash FROM users WHERE email=?",
                    [email],
                    |row| {
                        Ok((
                            User {
                                id: row.get(0)?,
                                email: row.get(1)?,
                                display_name: row.get(2)?,
                            },
                            row.get::<_, String>(3)?,
                        ))
                    },
                )
                .optional()?)
        })
        .await?;
    let dummy = app.dummy_hash.clone();
    let user = password_job(&app, move || {
        let hash = account.as_ref().map(|(_, h)| h.as_str()).unwrap_or(&dummy);
        let parsed = PasswordHash::new(hash).map_err(ApiError::internal)?;
        Argon2::default()
            .verify_password(req.password.as_bytes(), &parsed)
            .map_err(|_| ApiError::unauthorized())?;
        account
            .map(|(user, _)| user)
            .ok_or_else(ApiError::unauthorized)
    })
    .await?;
    app.db
        .write(move |conn| sign_in(conn, user, req.device_name, req.platform))
        .await
        .map(Json)
}

pub(crate) async fn revoke(
    State(app): State<App>,
    session: Session,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<StatusCode> {
    app.db
        .run(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM sessions WHERE user_id=? AND device_id=? AND token_hash<>?",
                params![session.user_id, id, session.token_hash],
            )?;
            if deleted == 0 {
                return Err(ApiError(StatusCode::NOT_FOUND, "device_not_found"));
            }
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub(crate) async fn logout(State(app): State<App>, session: Session) -> Result<StatusCode> {
    app.db
        .run(move |conn| {
            conn.execute(
                "DELETE FROM sessions WHERE token_hash=?",
                [session.token_hash],
            )?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub(crate) async fn me(State(app): State<App>, session: Session) -> Result<Json<Me>> {
    app.db
        .run(move |conn| {
            let tx = conn.transaction()?;
            let (user, sync_version, updated_at) = tx.query_row(
                "SELECT u.id,u.email,u.display_name,coalesce(s.version,0),s.updated_at
             FROM users u LEFT JOIN vault_snapshots s ON s.user_id=u.id WHERE u.id=?",
                [&session.user_id],
                |row| {
                    Ok((
                        User {
                            id: row.get(0)?,
                            email: row.get(1)?,
                            display_name: row.get(2)?,
                        },
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )?;
            Ok(Json(Me {
                user,
                devices: devices(&tx, &session)?,
                sync_version,
                updated_at,
            }))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_email_is_normalized_and_rejects_empty_labels() {
        assert_eq!(
            email(" Alex+Notes@EXAMPLE.org ").unwrap(),
            "alex+notes@example.org"
        );
        for invalid in [
            "",
            "a..b@example.org",
            "a@one..org",
            "a@-host.org",
            "a@local",
            "a b@host.org",
        ] {
            assert!(email(invalid).is_err());
        }
    }

    #[test]
    fn device_labels_preserve_unicode_and_reject_control_characters() {
        assert_eq!(label(" Телефон ").unwrap(), "Телефон");
        for invalid in ["", "    ", "line\nbreak", &"é".repeat(129)] {
            assert!(label(invalid).is_err());
        }
    }
}
