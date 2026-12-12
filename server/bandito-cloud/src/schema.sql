PRAGMA journal_mode = WAL;

BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY NOT NULL,
    email TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    display_name TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    device_name TEXT NOT NULL,
    platform TEXT NOT NULL,
    created_at TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    device_id TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions(user_id);
CREATE TABLE IF NOT EXISTS vault_snapshots (
    user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK(version > 0),
    payload_json TEXT NOT NULL,
    updated_by_device TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS feedback (
    id TEXT PRIMARY KEY NOT NULL,
    user_email TEXT,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    app_version TEXT NOT NULL,
    os_info TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'new',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS feedback_created ON feedback(created_at);
CREATE TABLE IF NOT EXISTS downloads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    version TEXT,
    referer TEXT,
    user_agent TEXT,
    platform TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS downloads_created ON downloads(created_at);
CREATE TABLE IF NOT EXISTS page_views (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL,
    visitor_hash TEXT NOT NULL,
    referer TEXT NOT NULL DEFAULT 'direct',
    utm_source TEXT,
    os TEXT NOT NULL DEFAULT 'other',
    lang TEXT NOT NULL DEFAULT 'other',
    is_bot INTEGER NOT NULL DEFAULT 0,
    bot_name TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS page_views_created ON page_views(created_at);
CREATE INDEX IF NOT EXISTS page_views_bot_created ON page_views(is_bot, created_at);

CREATE TABLE IF NOT EXISTS vault_revisions (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK(version > 0),
    payload_json TEXT NOT NULL,
    updated_by_device TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(user_id, version)
);
-- Include the current snapshot when upgrading an existing installation.
INSERT INTO vault_revisions(user_id,version,payload_json,updated_by_device,updated_at)
SELECT s.user_id,s.version,s.payload_json,s.updated_by_device,s.updated_at
FROM vault_snapshots s WHERE NOT EXISTS (
    SELECT 1 FROM vault_revisions r WHERE r.user_id=s.user_id AND r.version=s.version
);
COMMIT;
