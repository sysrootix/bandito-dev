use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use rusqlite::{Connection, TransactionBehavior};
use tokio::sync::Semaphore;

use crate::{ApiError, Result};

#[derive(Clone)]
pub(crate) struct Db {
    path: Arc<PathBuf>,
    slots: Arc<Semaphore>,
    idle: Arc<Mutex<Vec<Connection>>>,
}

impl Db {
    pub fn new(dir: &Path) -> Result<Self> {
        let mut directory = std::fs::DirBuilder::new();
        directory.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            directory.mode(0o700);
        }
        directory.create(dir).map_err(ApiError::internal)?;
        let path = dir.join("bandito-cloud.sqlite3");
        // SQLite inherits the database permissions for its WAL and journal files.
        let mut file = std::fs::OpenOptions::new();
        file.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            file.mode(0o600);
        }
        file.open(&path).map_err(ApiError::internal)?;
        let db = Self {
            path: Arc::new(path),
            slots: Arc::new(Semaphore::new(8)),
            idle: Arc::default(),
        };
        let mut conn = db.connect()?;
        conn.execute_batch(include_str!("schema.sql"))?;
        // Idempotent migration for existing databases created before feedback.status existed.
        if let Err(err) = conn.execute(
            "ALTER TABLE feedback ADD COLUMN status TEXT NOT NULL DEFAULT 'new'",
            [],
        ) {
            if !err.to_string().contains("duplicate column name") {
                return Err(err.into());
            }
        }
        // Idempotent migration for existing databases created before downloads.platform existed.
        if let Err(err) = conn.execute("ALTER TABLE downloads ADD COLUMN platform TEXT", []) {
            if !err.to_string().contains("duplicate column name") {
                return Err(err.into());
            }
        }
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for column in ["expires_at", "device_id"] {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name=?)",
                [column],
                |row| row.get(0),
            )?;
            if !exists {
                tx.execute(
                    &format!("ALTER TABLE sessions ADD COLUMN {column} TEXT"),
                    [],
                )?;
            }
        }
        // Anchor old tokens to issuance. Invalid dates fail closed.
        tx.execute_batch(
            "
            UPDATE sessions SET expires_at=strftime('%Y-%m-%dT%H:%M:%fZ',created_at,'+30 days')
                WHERE expires_at IS NULL;
            UPDATE sessions SET device_id=lower(hex(randomblob(16))) WHERE device_id IS NULL;
            CREATE UNIQUE INDEX IF NOT EXISTS sessions_device ON sessions(device_id);
            CREATE VIEW IF NOT EXISTS active_sessions AS SELECT * FROM sessions
                WHERE julianday(expires_at)>julianday('now')
                AND julianday(last_seen_at)>julianday('now','-14 days');
        ",
        )?;
        tx.commit()?;
        db.idle.lock().unwrap().push(conn);
        Ok(db)
    }

    fn connect(&self) -> Result<Connection> {
        let conn = Connection::open(self.path.as_path())?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(conn)
    }

    pub async fn run<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        let slot = self
            .slots
            .clone()
            .acquire_owned()
            .await
            .map_err(ApiError::internal)?;
        let db = self.clone();
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let idle = db.idle.lock().unwrap().pop();
            let mut conn = match idle {
                Some(conn) => conn,
                None => db.connect()?,
            };
            let result = f(&mut conn);
            if conn.is_autocommit() {
                db.idle.lock().unwrap().push(conn);
            }
            result
        })
        .await
        .map_err(ApiError::internal)?
    }

    pub async fn write<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        self.run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let value = f(&tx)?;
            tx.commit()?;
            Ok(value)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn upgrade_preserves_issuance_and_reuses_connections() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("bandito-cloud.sqlite3")).unwrap();
        conn.execute_batch("
            CREATE TABLE sessions(token_hash TEXT PRIMARY KEY, user_id TEXT, device_name TEXT,
                platform TEXT, created_at TEXT, last_seen_at TEXT);
            INSERT INTO sessions VALUES('old','u','dev','Mac',datetime('now','-31 days'),datetime('now'));
            INSERT INTO sessions VALUES('recent','u','dev','Mac',datetime('now','-1 day'),datetime('now'));
        ").unwrap();
        drop(Db::new(dir.path()).unwrap());
        let id: String = conn
            .query_row(
                "SELECT device_id FROM active_sessions WHERE token_hash='recent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        conn.execute(
            "UPDATE sessions SET expires_at=NULL WHERE token_hash='old'",
            [],
        )
        .unwrap();
        let db = Db::new(dir.path()).unwrap();
        db.run(move |c| {
            assert_eq!(c.query_row("SELECT count(*) FROM active_sessions",[],|r|r.get::<_,i64>(0))?,1);
            assert_eq!(c.query_row("SELECT device_id FROM active_sessions",[],|r|r.get::<_,String>(0))?,id);
            assert_eq!(c.query_row("SELECT julianday(expires_at)-julianday(created_at) FROM sessions WHERE token_hash='old'",[],|r|r.get::<_,f64>(0))?,30.0);
            c.execute_batch("CREATE TEMP TABLE reused(x);")?;
            Ok(())
        }).await.unwrap();
        db.run(|c| {
            c.execute("INSERT INTO reused VALUES(1)", [])?;
            Ok(())
        })
        .await
        .unwrap();
    }
}
