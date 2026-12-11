# Bandito Architecture

## Core Principles
1. **Local-first & human-readable:** Canonical data lives in plain Markdown files (`~/BanditoVault/`) organized by topics. SQLite (`index.db`) is a disposable search cache.
2. **Human-friendly surface, powerful core:** Everyday users interact with calm Topics, Notes, Tasks, AI Connections, and Backup Status — never raw MCP JSON or Git commands on the home screen.
3. **Brand-decoupled:** Display name is centralized in `apps/desktop/src/config/brand.ts` (and Rust defaults) so the final public product name can be changed cleanly.
4. **Local secrets.** The command runner injects encrypted environment secrets by reference and redacts its output. Password manager records live in a separate database inside the same local secrets directory, excluded from sync. MCP can list and open only the credentials the user has shared. Desktop search reads the public metadata index. Revealing or copying opens the private fields after the configured biometric check.

## Crate Boundaries
- `bandito-core`: Domain types (`model.rs`), Markdown vault persistence, starter vault onboarding, SQLite FTS5 search index, connection/device preferences.
- `bandito-sync`: Git-backed backup and sync engine (init, status, auto-commit, push/pull, restore from remote URL).
- `bandito-secrets`: Local encrypted secret store + command runner with stdout/stderr secret redaction.
- `bandito-mcp`: Model Context Protocol (JSON-RPC 2.0 over stdio) server enforcing per-topic visibility scopes.
- `bandito-discover`: Local tool discovery and MCP client configuration.
- `bandito-cli`: Thin CLI wrapping core, sync, mcp, and secrets (`bandito`).
- `apps/desktop`: Tauri v2 shell (`src-tauri`) exposing Rust commands to the React + TypeScript + Tailwind v4 UI (`src/`).
- `plugins/`: Out-of-process / declarative connectors that emit normalized JSON notes & tasks into `bandito-core`.

## Vault hierarchy

A topic keeps its stable directory at `topics/<id>/`. The optional `parent_id` in `topic.yaml` links it to its parent. A missing parent field places the topic at the top level. Deleting a topic promotes its direct children to its former parent and preserves their privacy. New children of a private topic inherit its privacy.

The root `INDEX.md` lists visible topics, paths and counts. `AGENTS.md` describes scoped MCP navigation. Bandito updates these files under the vault lock with the topic and note changes. To maintain either file yourself, remove its first-line `<!-- bandito:managed -->` marker.

The desktop tree import reads the selected directory into a matching root topic, including root-level notes and empty subdirectories. It examines up to 500 Markdown files within six directory levels and skips files larger than 512 KiB. Importing again preserves existing notes and keeps a changed file as a new note.
