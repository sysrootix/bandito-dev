# Contributing to Bandito

Thank you for helping build Bandito!

## Ways to contribute
1. **Add a plugin** in `plugins/` (Notion, Slack, Apple Notes, Linear, Telegram, Chrome bookmarks, etc.) — see [docs/BUILDING_A_PLUGIN.md](docs/BUILDING_A_PLUGIN.md).
2. **Improve the desktop UI** in `apps/desktop/` — keep it calm, simple, and free of developer jargon on the main screens ([docs/DESIGN_SYSTEM.md](docs/DESIGN_SYSTEM.md)).
3. **Improve the Rust core** in `crates/` (search quality, sync reliability, MCP tools, OS integrations).
4. **Translations & docs.**

## Development workflow
1. Fork the repository and create a branch (`feat/...` or `fix/...`).
2. Keep changes focused and add unit tests for Rust logic.
3. Run `./scripts/verify.sh` before opening a Pull Request.
4. Fill out the PR template clearly.

## Design principle
Every feature must be understandable by someone who uses ChatGPT or Claude daily but has never opened a terminal. Technical power belongs under the hood or in dedicated settings.
