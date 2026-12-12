use crate::{auth::Session, db::Db, App, Result};
use axum::{
    extract::State,
    response::{
        sse::{Event, KeepAlive},
        IntoResponse, Sse,
    },
};
use futures_util::stream;
use rusqlite::OptionalExtension;
use std::{convert::Infallible, time::Duration};
use tokio::sync::broadcast::{error::RecvError, Receiver};

#[derive(Clone)]
pub(crate) struct VaultChanged {
    pub user_id: String,
    pub version: u64,
}

struct Subscription {
    db: Db,
    session: Session,
    changes: Receiver<VaultChanged>,
    last: Option<u64>,
}

impl Subscription {
    // Read only metadata. Checking the session here stops a revoked token
    // receiving updates even if the connection predates logout.
    async fn current_version(&self) -> Result<Option<u64>> {
        let hash = self.session.token_hash.clone();
        self.db
            .run(move |conn| {
                Ok(conn
                    .query_row(
                        "SELECT COALESCE(v.version, 0) FROM active_sessions s
                 LEFT JOIN vault_snapshots v ON s.user_id=v.user_id WHERE s.token_hash=?",
                        [hash],
                        |row| row.get(0),
                    )
                    .optional()?)
            })
            .await
    }

    async fn next(mut self) -> Option<(std::result::Result<Event, Infallible>, Self)> {
        loop {
            if let Some(last) = self.last {
                match self.changes.recv().await {
                    Ok(change)
                        if change.user_id != self.session.user_id || change.version <= last =>
                    {
                        continue
                    }
                    Err(RecvError::Closed) => return None,
                    // Catch up after a slow consumer misses broadcasts.
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                }
            }
            let version = self.current_version().await.ok()??;
            if version <= self.last.replace(version).unwrap_or_default() {
                continue;
            }
            let event = Event::default()
                .event("vault_updated")
                .data(format!(r#"{{"version":{version}}}"#));
            return Some((Ok(event), self));
        }
    }
}

pub(crate) async fn subscribe(State(app): State<App>, session: Session) -> impl IntoResponse {
    // Subscribe before reading the initial version to avoid a reconnect gap.
    let subscription = Subscription {
        db: app.db,
        session,
        changes: app.changes.subscribe(),
        last: None,
    };
    let events = stream::unfold(subscription, Subscription::next);
    let response = Sse::new(events).keep_alive(KeepAlive::new().interval(Duration::from_secs(25)));
    ([("x-accel-buffering", "no")], response)
}
