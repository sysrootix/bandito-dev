<div align="center">

<p>
  <a href="../README.md">English</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.zh.md">中文</a> ·
  <strong>日本語</strong>
</p>

<br />

<img src="../apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>すべての AI エージェントのための、ひとつのローカルメモリ。</strong></p>

<p>
  プライベートな Markdown ナレッジ保管庫、1クリック MCP ハブ、クォータ自動切替付きオートハーベスト、統合 Gmail・カレンダー、リアルタイム AI クォータ監視、Touch ID 暗号化ボールトを、高速なネイティブ Mac アプリに凝縮。
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/macOS_%E7%89%88%E3%82%92%E3%83%80%E3%82%A6%E3%83%B3%E3%83%AD%E3%83%BC%E3%83%89-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="macOS 版をダウンロード" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/Web-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=Release" alt="最新リリース" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/License-MIT-18181b?style=flat-square" alt="MIT ライセンス" /></a>
</p>

<sub>macOS Apple Silicon（パブリックベータ）— オープンソース Rust コア + Tauri v2 デスクトップアプリ。</sub>

</div>

---

## なぜ Bandito が必要なのか

今の AI ツールはどれも毎回ゼロから始まります。会議メモは Granola、意思決定は Claude や Codex のチャット、プロジェクトは GitHub や Obsidian に散らばり、アプリを切り替えるたびに同じ文脈をコピー＆ペーストし直す羽目になります。

**Bandito** は、あなたが使うすべての AI エージェントに共通のプライベートなローカルファースト・メモリを提供します。Mac 上のプレーンな Markdown ファイルとして保存され、ミリ秒単位で検索でき、特定のベンダーに縛られません。

## 30秒でわかる主な機能

- **ローカルメモリ + GitHub & Obsidian 双方向同期** — プレーンな Markdown 保管庫（`~/BanditoVault`）、SQLite FTS5 による瞬時検索、トピックごとのプライバシーロック、Git の完全履歴、任意の Bandito Cloud / VPS バックアップ。
- **全 AI エージェントへ 1 クリック MCP 接続** — **Claude**、**Codex**、**Cursor**、**Windsurf**、**Antigravity**、**Gemini**、ローカルの **Ollama** を 1 クリックで接続。ロックされたプライベートフォルダは AI から自動的に隠されます。
- **クォータ自動フェイルオーバー付きオートハーベスト** — Mac 上の AI チャットや Granola の会議からプロジェクト・決定事項・タスクを自動抽出し、機密情報をローカルでマスクしたうえで、残りクォータが最も多いエージェントへ自動切替します。
- **5時間・週間クォータをリアルタイム監視** — Claude、Codex、Gemini の残り上限と API 換算コストをローカルでリアルタイム集計します。
- **マルチアカウント Gmail + カレンダー + 変更履歴** — 複数 Gmail の統合受信トレイから正しいアドレスで返信でき、Apple・Google カレンダーと連動して予定の追加・変更・削除を専用ログで確認できます。
- **Touch ID 暗号化ボールト** — パスワード・API キー・2FA コードを Touch ID 保護のもとデバイス上に暗号化保存し、信頼するエージェントへ項目単位で MCP アクセスを許可できます。
- **7言語を標準搭載** — 再起動なしで **English**、**Русский**、**Español**、**Deutsch**、**Français**、**中文**、**日本語** を即座に切り替えられます。

## アーキテクチャ

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · 7言語 i18n 対応          │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  MCP サーバー + │  │  ローカル暗号化ボールト + │  │
│  │  SQLite FTS5   │  │  トピック権限   │  │  Touch ID & 自動マスク    │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ MCP 自動設定    │  │  CLI & 自動化スクリプト   │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · カレンダー · GitHub
  (プレーン Markdown) Windsurf · Gemini · Antigravity  Granola · Apple メモ
```

詳細ドキュメント: [アーキテクチャ](ARCHITECTURE.md) · [デザインシステム](DESIGN_SYSTEM.md) · [プラグイン作成ガイド](BUILDING_A_PLUGIN.md)

## ソースからビルド

必要な環境: **Rust 1.85+**、**Node 22+**、**pnpm 9+**。

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

Bandito はデフォルトで `~/BanditoVault` を使用します。別のフォルダを使う場合は `BANDITO_VAULT` 環境変数、または CLI の `--vault PATH` を指定してください。

フル検証スイートの実行:

```bash
./scripts/verify.sh
```

## コントリビューション・セキュリティ・プライバシー

- **コントリビューション:** PR を歓迎します — 特に `plugins/` への新しいソースプラグインを募集しています。[CONTRIBUTING.md](../CONTRIBUTING.md) と [BUILDING_A_PLUGIN.md](BUILDING_A_PLUGIN.md) をご覧ください。
- **セキュリティ:** 脆弱性を発見した場合は、公開 Issue を立てる前に [SECURITY.md](../SECURITY.md) をご確認ください。
- **プライバシーポリシー:** [bandito.dev/policy](https://bandito.dev/policy)
- **ライセンス:** [MIT](../LICENSE)
