# Bandito Architecture

## Core Principles
1. **Local-first & human-readable:** Canonical data lives in plain Markdown files (`~/BanditoVault/`) organized by topics. SQLite (`index.db`) is a disposable search cache.
2. **Human-friendly surface, powerful core:** Everyday users interact with calm Topics, Notes, Tasks, AI Connections, and Backup Status — never raw MCP JSON or Git commands on the home screen.
3. **Brand-decoupled:** Display name is centralized in `apps/desktop/src/config/brand.ts` (and Rust defaults) so the final public product name can be changed cleanly.
4. **Zero-knowledge secrets:** Secrets live encrypted locally via `bandito-secrets`; LLMs only see `secret:<name>` references and stdout is redacted before returning to callers.

## Crate Boundaries
- `bandito-core`: Domain types (`model.rs`), Markdown vault persistence, starter vault onboarding, SQLite FTS5 search index, connection/device preferences.
- `bandito-sync`: Git-backed backup and sync engine (init, status, auto-commit, push/pull, restore from remote URL).
- `bandito-secrets`: Local encrypted secret store + command runner with stdout/stderr secret redaction.
- `bandito-mcp`: Model Context Protocol (JSON-RPC 2.0 over stdio) server enforcing per-topic visibility scopes.
- `bandito-discover`: Local tool discovery and MCP client configuration.
- `bandito-cli`: Thin CLI wrapping core, sync, mcp, and secrets (`bandito`).
- `apps/desktop`: Tauri v2 shell (`src-tauri`) exposing Rust commands to the React + TypeScript + Tailwind v4 UI (`src/`).
- `plugins/`: Out-of-process / declarative connectors that emit normalized JSON notes & tasks into `bandito-core`.
