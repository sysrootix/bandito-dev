use crate::{
    auth::{label, Session},
    events::VaultChanged,
    model::*,
    now, ApiError, App, Body, Result, MAX_PAYLOAD_BYTES,
};
use axum::{
    body::Bytes,
    extract::{FromRequest, Request, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use flate2::read::MultiGzDecoder;
use rusqlite::{params, Connection, OptionalExtension};
use std::{io::Read, time::Duration};

fn snapshot(conn: &Connection, id: &str) -> Result<Snapshot> {
    Ok(conn.query_row(
        "SELECT version,updated_at,updated_by_device,payload_json FROM vault_snapshots WHERE user_id=?",
        [id], |row| Ok(Snapshot {
            version: row.get(0)?, updated_at: row.get(1)?, updated_by_device: row.get(2)?, payload_json: row.get(3)?,
        }),
    ).optional()?.unwrap_or_default())
}

pub(crate) async fn pull(State(app): State<App>, session: Session) -> Result<Json<Snapshot>> {
    app.db
        .run(move |conn| snapshot(conn, &session.user_id))
        .await
        .map(Json)
}

fn decompress(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    // One extra byte distinguishes an exact fit from an oversized stream,
    // including concatenated gzip members and trailing JSON whitespace.
    let mut output = Vec::new();
    let mut decoder = MultiGzDecoder::new(input);
    decoder
        .by_ref()
        .take(limit as u64)
        .read_to_end(&mut output)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid_gzip"))?;
    if decoder
        .read(&mut [0])
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid_gzip"))?
        != 0
    {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"));
    }
    Ok(output)
}

pub(crate) struct VaultBody(Push);

impl FromRequest<App> for VaultBody {
    type Rejection = ApiError;

    async fn from_request(mut req: Request, state: &App) -> Result<Self> {
        if let Some(encoding) = req.headers_mut().remove(header::CONTENT_ENCODING) {
            if encoding.as_bytes().eq_ignore_ascii_case(b"gzip") {
                req.headers_mut().remove(header::CONTENT_LENGTH);
                let (parts, body) = req.into_parts();
                let bytes = tokio::time::timeout(
                    Duration::from_secs(120),
                    Bytes::from_request(Request::from_parts(parts.clone(), body), state),
                )
                .await
                .map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "request_timeout"))?
                .map_err(|err| ApiError(err.status(), "invalid_body"))?;
                let json =
                    tokio::task::spawn_blocking(move || decompress(&bytes, MAX_PAYLOAD_BYTES))
                        .await
                        .map_err(ApiError::internal)??;
                req = Request::from_parts(parts, json.into());
            } else if !encoding.as_bytes().eq_ignore_ascii_case(b"identity") {
                return Err(ApiError(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "unsupported_encoding",
                ));
            }
        }
        Body::<Push>::from_request(req, state)
            .await
            .map(|Body(push)| Self(push))
    }
}

pub(crate) async fn push(
    State(app): State<App>,
    session: Session,
    VaultBody(req): VaultBody,
) -> Result<Response> {
    if req.payload_json.len() > MAX_PAYLOAD_BYTES {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"));
    }
    let device = label(&req.device_name)?.to_owned();
    let user_id = session.user_id.clone();
    let result = app.db.write(move |conn| {
        let version: u64 = conn.query_row(
            "SELECT version FROM vault_snapshots WHERE user_id=?", [&session.user_id], |row| row.get(0),
        ).optional()?.unwrap_or(0);
        if !req.force && req.base_version != version {
            let latest = snapshot(conn, &session.user_id)?;
            return Ok(Err(Conflict { error: "version_conflict".into(), server_version: version,
                payload_json: latest.payload_json, updated_at: latest.updated_at }));
        }
        let saved = Saved { version: version + 1, updated_at: now() };
        conn.execute(
            "INSERT INTO vault_snapshots(user_id,version,payload_json,updated_by_device,updated_at) VALUES(?,?,?,?,?)
             ON CONFLICT(user_id) DO UPDATE SET version=excluded.version,payload_json=excluded.payload_json,
             updated_by_device=excluded.updated_by_device,updated_at=excluded.updated_at",
            params![session.user_id, saved.version, req.payload_json, device, saved.updated_at],
        )?;
        Ok(Ok(saved))
    }).await?;
    Ok(match result {
        Ok(saved) => {
            let _ = app.changes.send(VaultChanged {
                user_id,
                version: saved.version,
            });
            Json(saved).into_response()
        }
        Err(conflict) => (StatusCode::CONFLICT, Json(conflict)).into_response(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    #[test]
    fn gzip_limit_covers_all_members_and_accepts_exact_size() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&[0; 8192]).unwrap();
        let data = encoder.finish().unwrap();
        assert_eq!(decompress(&data, 8192).unwrap().len(), 8192);
        for (body, limit) in [(&data, 8191), (&data.repeat(2), 8192)] {
            assert_eq!(
                decompress(body, limit).unwrap_err().0,
                StatusCode::PAYLOAD_TOO_LARGE
            );
        }
    }
}
