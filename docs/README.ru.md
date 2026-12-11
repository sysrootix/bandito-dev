<div align="center">

<p>
  <a href="../README.md">English</a> ·
  <strong>Русский</strong> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.zh.md">中文</a> ·
  <a href="README.ja.md">日本語</a>
</p>

<br />

<img src="../apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>Одна локальная память для всех ваших ИИ-агентов.</strong></p>

<p>
  Приватная база знаний в Markdown, подключение MCP в один клик, автосбор памяти с переключением по квотам, единая почта Gmail и календарь, живые лимиты ИИ и сейф паролей с Touch ID — в одном быстром нативном приложении для Mac.
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/Скачать_для_macOS-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Скачать для macOS" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/Сайт-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=Релиз" alt="Последний релиз" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/Лицензия-MIT-18181b?style=flat-square" alt="Лицензия MIT" /></a>
</p>

<sub>macOS Apple Silicon (публичная бета) — открытое ядро на Rust + десктопное приложение на Tauri v2.</sub>

</div>

---

## Зачем нужен Bandito

Каждый ИИ-инструмент начинает с чистого листа. Конспекты встреч лежат в Granola, решения — в чатах Claude и Codex, проекты — в GitHub или Obsidian, и каждый раз приходится заново копировать контекст между приложениями.

**Bandito** даёт всем вашим ИИ-агентам единую приватную локальную память — в обычных файлах Markdown на вашем Mac, с мгновенным поиском и без привязки к одному провайдеру.

## Что внутри за 30 секунд

- **Локальная память + двусторонняя синхронизация с GitHub и Obsidian** — хранилище в обычном Markdown (`~/BanditoVault`), мгновенный поиск SQLite FTS5, замки приватности по темам, полная история Git и опциональный бэкап в Bandito Cloud / VPS.
- **MCP в один клик для всех ИИ-агентов** — подключайте **Claude**, **Codex**, **Cursor**, **Windsurf**, **Antigravity**, **Gemini** и локальную **Ollama** в один клик с разграничением прав по темам (закрытые папки автоматически скрыты от ИИ).
- **Автосбор памяти с отказоустойчивостью по квотам** — сам вытаскивает проекты, решения и задачи из чатов на Mac и встреч Granola, вырезает секреты локально и автоматически переключается на агента с наибольшим остатком квоты.
- **Живые 5-часовые и недельные квоты** — мониторинг остатков лимитов в реальном времени и локальный расчёт API-эквивалента для Claude, Codex и Gemini.
- **Единый Gmail + Календарь + Журнал изменений** — несколько ящиков Gmail в одном окне с ответом с нужного адреса, календари Apple и Google и наглядный журнал всех добавленных, перенесённых и отменённых встреч.
- **Сейф с шифрованием и Touch ID** — пароли, API-ключи и коды 2FA хранятся зашифрованными на устройстве под защитой Touch ID, с точечным доступом по MCP для выбранных агентов.
- **7 языков интерфейса** — мгновенное переключение без перезапуска: **Русский**, **English**, **Español**, **Deutsch**, **Français**, **中文** и **日本語**.

## Архитектура

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · 7 языков интерфейса      │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  MCP-сервер +   │  │  Локальный сейф +         │  │
│  │  SQLite FTS5   │  │  права по темам │  │  Touch ID и маскирование  │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ Автонастройка   │  │  CLI и автоматизация      │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · Календарь · GitHub
  (Файлы Markdown)   Windsurf · Gemini · Antigravity  Granola · Apple Notes
```

Подробнее: [Архитектура](ARCHITECTURE.md) · [Дизайн-система](DESIGN_SYSTEM.md) · [Создание плагина](BUILDING_A_PLUGIN.md)

## Сборка из исходников

Требования: **Rust 1.85+**, **Node 22+**, **pnpm 9+**.

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

По умолчанию Bandito использует `~/BanditoVault`. Переменная `BANDITO_VAULT` или флаг `--vault PATH` в CLI позволяют указать другую папку.

Полная проверка проекта:

```bash
./scripts/verify.sh
```

## Участие, безопасность и приватность

- **Вклад в проект:** будем рады PR — особенно новым плагинам источников в `plugins/`. См. [CONTRIBUTING.md](../CONTRIBUTING.md) и [BUILDING_A_PLUGIN.md](BUILDING_A_PLUGIN.md).
- **Безопасность:** нашли уязвимость? Пожалуйста, прочитайте [SECURITY.md](../SECURITY.md) перед созданием публичного issue.
- **Политика конфиденциальности:** [bandito.dev/policy](https://bandito.dev/policy)
- **Лицензия:** [MIT](../LICENSE)
