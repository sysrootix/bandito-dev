<div align="center">

<p>
  <a href="../README.md">English</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.fr.md">Français</a> ·
  <strong>中文</strong> ·
  <a href="README.ja.md">日本語</a>
</p>

<br />

<img src="../apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>为所有 AI 代理打造的统一本地记忆库。</strong></p>

<p>
  私密 Markdown 知识库、一键 MCP 连接中心、支持配额故障转移的自动记忆收集、多账号 Gmail 与日历聚合、实时 AI 配额监控与 Touch ID 加密保险箱 —— 全部集成在一款轻快的原生 Mac 应用中。
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/下载_macOS_版本-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="下载 macOS 版本" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/官网-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=版本" alt="最新版本" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/许可证-MIT-18181b?style=flat-square" alt="MIT 许可证" /></a>
</p>

<sub>macOS Apple Silicon（公测版）— 开源 Rust 核心 + Tauri v2 桌面应用。</sub>

</div>

---

## 为什么需要 Bandito

如今每个 AI 工具都是从零开始的。你的会议纪要在 Granola，决策在 Claude 和 Codex 对话里，项目文档在 GitHub 或 Obsidian，每次切换工具都得反复复制粘贴上下文。

**Bandito** 让你的每一个 AI 代理共享同一份私密、本地优先的记忆 —— 以纯 Markdown 文件保存在你的 Mac 上，毫秒级检索，且不被任何单一厂商锁定。

## 30 秒了解核心功能

- **本地记忆 + GitHub / Obsidian 双向同步** — 纯 Markdown 知识库（`~/BanditoVault`），内置 SQLite FTS5 即时全文检索、按主题加锁隐私控制、完整 Git 版本历史，以及可选的 Bandito Cloud / 私人 VPS 备份。
- **一键为所有 AI 代理接入 MCP** — 一键连接 **Claude**、**Codex**、**Cursor**、**Windsurf**、**Antigravity**、**Gemini** 与本地 **Ollama**，支持按主题授权（加锁私密文件夹自动对 AI 隐藏）。
- **自动收集与配额故障转移** — 自动从本机 AI 聊天记录和 Granola 会议中提取项目、决策与任务，在本地自动脱敏密钥和密码，并在额度不足时自动切换至剩余配额最高的代理。
- **实时 5 小时与每周配额监控** — 实时追踪 Claude、Codex 与 Gemini 的剩余限额，并在本地核算等价 API 成本。
- **多账号 Gmail + 日历 + 变更日志** — 统一收件箱聚合多个 Gmail 账号并自动以正确地址回复，整合 Apple 与 Google 日历，并在独立变更日志中记录每条新增、改期或取消的会议。
- **Touch ID 加密密码保险箱** — 在本机加密保存密码、API 密钥与 2FA 验证码，受 Touch ID 保护，并可按条目精细授权给受信任的 MCP 代理。
- **内置 7 种语言** — 无需重启即可在 **English**、**Русский**、**Español**、**Deutsch**、**Français**、**中文** 与 **日本語** 之间即时切换。

## 架构概览

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · 7 种语言国际化           │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  MCP 服务器 +   │  │  本地加密保险箱 +         │  │
│  │  SQLite FTS5   │  │  主题权限范围   │  │  Touch ID 与密钥脱敏      │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ 代理自动配置    │  │  命令行与脚本自动化       │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · 日历 · GitHub
  (纯 Markdown)      Windsurf · Gemini · Antigravity  Granola · Apple 备忘录
```

更多文档：[架构说明](ARCHITECTURE.md) · [设计系统](DESIGN_SYSTEM.md) · [插件开发指南](BUILDING_A_PLUGIN.md)

## 从源码构建

环境要求：**Rust 1.85+**、**Node 22+**、**pnpm 9+**。

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

Bandito 默认使用 `~/BanditoVault`。可通过环境变量 `BANDITO_VAULT` 或 CLI 参数 `--vault PATH` 指定其他目录。

运行完整验证套件：

```bash
./scripts/verify.sh
```

## 参与贡献、安全与隐私

- **参与贡献：** 欢迎提交 PR —— 特别欢迎在 `plugins/` 中新增数据源插件。详见 [CONTRIBUTING.md](../CONTRIBUTING.md) 与 [BUILDING_A_PLUGIN.md](BUILDING_A_PLUGIN.md)。
- **安全反馈：** 发现安全漏洞？请在提交公开 issue 前阅读 [SECURITY.md](../SECURITY.md)。
- **隐私政策：** [bandito.dev/policy](https://bandito.dev/policy)
- **开源协议：** [MIT](../LICENSE)
