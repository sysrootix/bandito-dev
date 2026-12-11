<div align="center">

<p>
  <a href="../README.md">English</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.es.md">Español</a> ·
  <strong>Deutsch</strong> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.zh.md">中文</a> ·
  <a href="README.ja.md">日本語</a>
</p>

<br />

<img src="../apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>Ein lokaler Speicher für alle deine KI-Agenten.</strong></p>

<p>
  Privater Markdown-Wissenstresor, 1-Klick-MCP-Hub, automatisches Sammeln mit Kontingent-Failover, vereintes Gmail &amp; Kalender, Live-KI-Kontingente und ein per Touch ID geschützter Tresor — in einer schnellen nativen Mac-App.
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/F%C3%BCr_macOS_laden-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Für macOS laden" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/Website-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=Release" alt="Aktuelles Release" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/Lizenz-MIT-18181b?style=flat-square" alt="MIT-Lizenz" /></a>
</p>

<sub>macOS Apple Silicon (Public Beta) — Open-Source-Rust-Kern + Tauri-v2-Desktop-App.</sub>

</div>

---

## Warum Bandito

Jedes KI-Tool beginnt bei null. Meeting-Notizen liegen in Granola, Entscheidungen in Claude- und Codex-Chats, Projekte in GitHub oder Obsidian — und beim Wechsel zwischen Tools kopierst du denselben Kontext immer wieder neu.

**Bandito** gibt all deinen KI-Agenten denselben privaten Local-First-Speicher — als reine Markdown-Dateien auf deinem Mac, in Millisekunden durchsuchbar und unabhängig von einzelnen Anbietern.

## Alles Wichtige in 30 Sekunden

- **Lokaler Speicher + Zwei-Wege-Sync für GitHub & Obsidian** — Klartext-Markdown-Tresor (`~/BanditoVault`) mit sofortiger SQLite-FTS5-Suche, privaten Themen-Sperren, voller Git-Historie und optionalem Bandito Cloud / VPS-Backup.
- **1-Klick-MCP für jeden KI-Agenten** — Verbinde **Claude**, **Codex**, **Cursor**, **Windsurf**, **Antigravity**, **Gemini** und lokales **Ollama** mit einem Klick und feingranularen Themenrechten (gesperrte Ordner bleiben für KI unsichtbar).
- **Automatisches Sammeln mit Kontingent-Failover** — Extrahiert Projekte, Entscheidungen und Aufgaben aus lokalen KI-Chats und Granola-Meetings, schwärzt Geheimnisse lokal und wechselt automatisch zum Agenten mit dem höchsten Restkontingent.
- **Live-5-Stunden- & Wochenkontingente** — Echtzeit-Tracking der verbleibenden Limits und lokale API-Gegenwert-Analyse für Claude, Codex und Gemini.
- **Multi-Account-Gmail + Kalender + Änderungsprotokoll** — Lies und antworte über mehrere Gmail-Konten hinweg mit der passenden Adresse, vereine Apple- & Google-Kalender und sieh jede hinzugefügte, verschobene oder entfernte Besprechung im Protokoll.
- **Touch-ID-verschlüsselter Tresor** — Speichere Passwörter, API-Schlüssel und 2FA-Codes verschlüsselt auf dem Gerät mit Touch ID sowie gezielter MCP-Freigabe pro Eintrag.
- **7 Sprachen integriert** — Sofortiges Umschalten ohne Neustart zwischen **English**, **Русский**, **Español**, **Deutsch**, **Français**, **中文** und **日本語**.

## Architektur

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · 7-Sprachen-i18n          │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  MCP-Server +   │  │  Verschlüsselter Tresor + │  │
│  │  SQLite FTS5   │  │  Themen-Scopes  │  │  Touch ID & Schwärzung    │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ Auto-Setup MCP  │  │  CLI & Automatisierung    │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · Kalender · GitHub
  (Reines Markdown)  Windsurf · Gemini · Antigravity  Granola · Apple Notizen
```

Weitere Infos: [Architektur](ARCHITECTURE.md) · [Design-System](DESIGN_SYSTEM.md) · [Plugin erstellen](BUILDING_A_PLUGIN.md)

## Aus dem Quellcode bauen

Voraussetzungen: **Rust 1.85+**, **Node 22+**, **pnpm 9+**.

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

Standardmäßig nutzt Bandito `~/BanditoVault`. Mit `BANDITO_VAULT` oder `--vault PFAD` im CLI lässt sich ein anderer Ordner wählen.

Vollständige Prüfung ausführen:

```bash
./scripts/verify.sh
```

## Mitwirken, Sicherheit & Datenschutz

- **Mitwirken:** Pull Requests sind willkommen — besonders neue Quellen-Plugins in `plugins/`. Siehe [CONTRIBUTING.md](../CONTRIBUTING.md) und [BUILDING_A_PLUGIN.md](BUILDING_A_PLUGIN.md).
- **Sicherheit:** Sicherheitslücke entdeckt? Bitte lies [SECURITY.md](../SECURITY.md), bevor du ein öffentliches Issue eröffnest.
- **Datenschutz:** [bandito.dev/policy](https://bandito.dev/policy)
- **Lizenz:** [MIT](../LICENSE)
