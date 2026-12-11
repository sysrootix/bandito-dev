<div align="center">

<p>
  <strong>English</strong> ·
  <a href="docs/README.ru.md">Русский</a> ·
  <a href="docs/README.es.md">Español</a> ·
  <a href="docs/README.de.md">Deutsch</a> ·
  <a href="docs/README.fr.md">Français</a> ·
  <a href="docs/README.zh.md">中文</a> ·
  <a href="docs/README.ja.md">日本語</a>
</p>

<br />

<img src="apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>One local memory for all your AI agents.</strong></p>

<p>
  Private Markdown knowledge vault, 1-click MCP hub, auto-harvest with quota failover, unified Gmail &amp; Calendar, live AI usage quotas, and a Touch ID encrypted vault — in one fast native Mac app.
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/Download_for_macOS-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/Website-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=Release" alt="Latest Release" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-18181b?style=flat-square" alt="MIT License" /></a>
</p>

<sub>macOS Apple Silicon (Public Beta) — open-source Rust core + Tauri v2 desktop app.</sub>

</div>

---

## Why Bandito

Every AI tool starts from zero. Your meeting notes live in Granola, decisions live in Claude and Codex chats, projects live in GitHub or Obsidian, and context gets copy-pasted over and over across apps.

**Bandito** gives every AI agent you use the same private, local-first memory — stored as plain Markdown on your Mac, searchable in milliseconds, and never locked into a single vendor.

## What You Get in 30 Seconds

- **Local Memory + 2-Way GitHub & Obsidian Sync** — Plain Markdown vault (`~/BanditoVault`) with instant SQLite FTS5 search, topic privacy locks, full Git version history, and optional Bandito Cloud / VPS backup.
- **1-Click MCP for Every AI Agent** — Connect **Claude**, **Codex**, **Cursor**, **Windsurf**, **Antigravity**, **Gemini**, and local **Ollama** in one click with per-topic access control (locked private folders stay invisible to AI).
- **Auto-Harvest with Quota Failover** — Automatically extracts projects, decisions, and tasks from your Mac's AI chats and Granola meetings, redacting secrets locally and automatically failing over to the agent with the highest remaining quota.
- **Live 5-Hour & Weekly Quotas** — Real-time remaining limit tracking and local API-equivalent cost analytics across Claude, Codex, and Gemini.
- **Unified Multi-Account Gmail + Calendar + Changelog** — Read and reply across multiple Gmail inboxes from the right address, track Apple & Google calendars, and see every added, rescheduled, or removed meeting in a dedicated Changelog.
- **Touch ID Encrypted Vault** — Store passwords, API keys, and 2FA codes encrypted on-device with Touch ID protection, plus granular per-entry MCP access for trusted agents.
- **7 Languages Built In** — Instant zero-restart switching across **English**, **Русский**, **Español**, **Deutsch**, **Français**, **中文**, and **日本語**.

## Architecture

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · 7-Language i18n          │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  MCP server +   │  │  Encrypted local vault +  │  │
│  │  SQLite FTS5   │  │  topic scopes   │  │  Touch ID & redaction     │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ Agent auto-setup│  │  Headless & scripting     │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · Calendar · GitHub
  (Plain Markdown)   Windsurf · Gemini · Antigravity  Granola · Apple Notes
```

More details: [Architecture](docs/ARCHITECTURE.md) · [Design System](docs/DESIGN_SYSTEM.md) · [Building a Plugin](docs/BUILDING_A_PLUGIN.md)

## Build from Source

Requirements: **Rust 1.85+**, **Node 22+**, **pnpm 9+**.

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

Bandito uses `~/BanditoVault` by default. Set `BANDITO_VAULT` to point to another folder, or pass `--vault PATH` to the CLI.

To run the full verification suite:

```bash
./scripts/verify.sh
```

## Contributing, Security & Privacy

- **Contributing:** PRs are welcome — especially new source plugins in `plugins/`. See [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/BUILDING_A_PLUGIN.md](docs/BUILDING_A_PLUGIN.md).
- **Security:** Found a vulnerability? Please review [SECURITY.md](SECURITY.md) before opening a public issue.
- **Privacy Policy:** [bandito.dev/policy](https://bandito.dev/policy)
- **License:** [MIT](LICENSE)
