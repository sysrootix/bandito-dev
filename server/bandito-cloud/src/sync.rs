use crate::{
    auth::{label, Session},
    model::*,
    now, ApiError, App, Body, Result, MAX_PAYLOAD_BYTES,
};
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use rusqlite::{params, Connection, OptionalExtension};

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

pub(crate) async fn push(
    State(app): State<App>,
    session: Session,
    Body(req): Body<Push>,
) -> Result<Response> {
    if req.payload_json.len() > MAX_PAYLOAD_BYTES {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"));
    }
    let device = label(&req.device_name)?.to_owned();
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
        Ok(saved) => Json(saved).into_response(),
        Err(conflict) => (StatusCode::CONFLICT, Json(conflict)).into_response(),
    })
}
