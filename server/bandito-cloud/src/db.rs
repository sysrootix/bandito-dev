use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use rusqlite::{Connection, TransactionBehavior};
use tokio::sync::Semaphore;

use crate::{ApiError, Result};

#[derive(Clone)]
pub(crate) struct Db {
    path: Arc<PathBuf>,
    slots: Arc<Semaphore>,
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
        };
        let conn = db.connect()?;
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
            f(&mut db.connect()?)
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
