# Bandito (`bandito.dev`)

**One private, local-first memory for every AI tool you use.**

> Website: [bandito.dev](https://bandito.dev) · Read in Russian: [README.ru.md](README.ru.md) · Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · Build a plugin: [docs/BUILDING_A_PLUGIN.md](docs/BUILDING_A_PLUGIN.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-white.svg)](LICENSE)
[![CI](https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml/badge.svg)](https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml)

---

## Why this exists

Every AI tool you use today starts from zero. Your meeting notes sit in Granola, ideas sit in Telegram or Apple Notes, projects live on GitHub, and every time you switch between **Claude**, **ChatGPT**, **Gemini**, **Cursor**, or a local model — you copy-paste the same context all over again.

**Bandito** fixes this with a single, calm desktop app:

- **One place for everything important** — topics, notes, tasks, meeting summaries, files, and quick thoughts stored as plain local Markdown files on your device.
- **Every AI shares the same memory** — connect Claude, ChatGPT, Gemini, Claude Code, Cursor, Codex, or local Ollama via built-in MCP, with per-topic privacy controls (keep personal life out of work tools).
- **Your data never dies with your laptop** — works offline at 0 ms locally, silently backs up to your private GitHub repo (full version history) and/or your own server/cloud.
- **Zero-knowledge secrets** — store API keys and passwords locally encrypted; AI tools can run actions through Bandito without ever seeing the raw secret.
- **Built for community plugins** — drop a tiny connector into `plugins/` to sync any app (Granola, Apple Notes, Notion, Slack, Telegram, browser bookmarks).

---

## Tech Stack

- **Core, Search, Sync, MCP, Secrets:** Rust (`crates/`) — ~12 MB native footprint, SQLite FTS5 instant search, Git sync, local encrypted vault.
- **Desktop App (macOS first → Windows, Linux, iOS, Android):** Tauri v2 + React + TypeScript + Tailwind CSS v4 using the unified **Warm Graphite** design system ([docs/DESIGN_SYSTEM.md](docs/DESIGN_SYSTEM.md)).
- **Plugins:** Simple open contract in [`plugins/`](plugins/).

---

## Repository Layout

```text
crates/
  bandito-core/      # Local Markdown vault, topics, tasks, SQLite FTS5 search
  bandito-sync/      # Multi-target Git sync & 1-command restore
  bandito-secrets/   # Local encrypted secrets & stdout redaction
  bandito-mcp/       # Model Context Protocol server with per-topic scopes
  bandito-cli/       # CLI tool (`bandito`)
  bandito-discover/  # Tool discovery and MCP client setup
apps/
  desktop/        # Tauri v2 macOS / cross-platform app (Warm Graphite UI)
plugins/
  _template/      # Start your own plugin PR in 15 minutes
  granola/        # Meeting notes & action items importer
  folder-drop/    # Local PDF/text drop importer
docs/             # Architecture, design system, plugin guide
```

---

## Quick Start (Development)

Requirements: Rust 1.85+, Node 22+, pnpm 9+.

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --filter @bandito/desktop dev
```

The desktop app and CLI use `~/BanditoVault` by default. Set `BANDITO_VAULT` to use another folder, or pass `--vault PATH` for a single CLI command. Existing vaults migrate on first open.

To run the full verification suite:

```bash
./scripts/verify.sh
```

---

## Contributing

We love pull requests — especially new **source plugins** in `plugins/`! See [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/BUILDING_A_PLUGIN.md](docs/BUILDING_A_PLUGIN.md).

## Security

Found a security issue? Please read [SECURITY.md](SECURITY.md) before opening a public issue.

## License

[MIT](LICENSE)
