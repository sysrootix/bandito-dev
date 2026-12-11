# Kora Architecture

## Core Principles
1. **Local-first & human-readable:** Canonical data lives in plain Markdown files (`~/KoraVault/`) organized by topics. SQLite (`index.db`) is a disposable search cache.
2. **Human-friendly surface, powerful core:** Everyday users interact with calm Topics, Notes, Tasks, AI Connections, and Backup Status — never raw MCP JSON or Git commands on the home screen.
3. **Brand-decoupled:** Display name is centralized in `apps/desktop/src/config/brand.ts` (and Rust defaults) so the final public product name can be changed cleanly.
4. **Zero-knowledge secrets:** Secrets live encrypted locally via `kora-secrets`; LLMs only see `secret:<name>` references and stdout is redacted before returning to callers.

## Crate Boundaries
- `kora-core`: Domain types (`model.rs`), Markdown vault persistence, starter vault onboarding, SQLite FTS5 search index, connection/device preferences.
- `kora-sync`: Git-backed backup and sync engine (init, status, auto-commit, push/pull, restore from remote URL).
- `kora-secrets`: Local encrypted secret store + command runner with stdout/stderr secret redaction.
- `kora-mcp`: Model Context Protocol (JSON-RPC 2.0 over stdio) server enforcing per-topic visibility scopes.
- `kora-cli`: Thin CLI wrapping core, sync, mcp, and secrets (`kora`).
- `apps/desktop`: Tauri v2 shell (`src-tauri`) exposing Rust commands to the React + TypeScript + Tailwind v4 UI (`src/`).
- `plugins/`: Out-of-process / declarative connectors that emit normalized JSON notes & tasks into `kora-core`.
