<div align="center">

<p>
  <a href="../README.md">English</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <strong>Français</strong> ·
  <a href="README.zh.md">中文</a> ·
  <a href="README.ja.md">日本語</a>
</p>

<br />

<img src="../apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>Une seule mémoire locale pour tous vos agents IA.</strong></p>

<p>
  Coffre de connaissances privé en Markdown, hub MCP en un clic, collecte automatique avec bascule par quota, Gmail et Calendrier unifiés, quotas IA en direct et coffre chiffré Touch ID — dans une seule application native rapide pour Mac.
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/T%C3%A9l%C3%A9charger_pour_macOS-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Télécharger pour macOS" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/Site-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=Version" alt="Dernière version" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/Licence-MIT-18181b?style=flat-square" alt="Licence MIT" /></a>
</p>

<sub>macOS Apple Silicon (Bêta publique) — cœur open-source en Rust + application de bureau Tauri v2.</sub>

</div>

---

## Pourquoi Bandito

Chaque outil d'IA repart de zéro. Vos notes de réunion dorment dans Granola, vos décisions dans les chats Claude et Codex, vos projets sur GitHub ou Obsidian, et vous copiez-collez sans cesse le même contexte d'une application à l'autre.

**Bandito** donne à tous vos agents IA la même mémoire privée et locale — stockée en simples fichiers Markdown sur votre Mac, interrogeable en quelques millisecondes et libre de tout enfermement propriétaire.

## En 30 secondes

- **Mémoire locale + synchro bidirectionnelle GitHub & Obsidian** — coffre en Markdown pur (`~/BanditoVault`) avec recherche instantanée SQLite FTS5, verrous privés par thème, historique Git complet et sauvegarde optionnelle Bandito Cloud / VPS.
- **MCP en un clic pour chaque agent IA** — connectez **Claude**, **Codex**, **Cursor**, **Windsurf**, **Antigravity**, **Gemini** et **Ollama** local en un clic avec contrôle d'accès par thème (les dossiers privés verrouillés restent invisibles à l'IA).
- **Collecte automatique avec bascule par quota** — extrait automatiquement projets, décisions et tâches depuis vos chats Mac et réunions Granola, masque les secrets localement et bascule automatiquement vers l'agent ayant le plus de quota restant.
- **Quotas en direct sur 5 h et à la semaine** — suivi en temps réel des limites restantes et estimation locale de l'équivalent API pour Claude, Codex et Gemini.
- **Gmail multi-comptes + Calendrier + Journal des modifications** — lisez et répondez depuis plusieurs boîtes Gmail avec la bonne adresse, réunissez vos calendriers Apple & Google et suivez chaque réunion ajoutée, déplacée ou supprimée.
- **Coffre chiffré avec Touch ID** — conservez mots de passe, clés API et codes 2FA chiffrés sur l'appareil avec Touch ID, plus un accès MCP granulaire par entrée pour les agents autorisés.
- **7 langues intégrées** — bascule instantanée sans redémarrage entre **English**, **Русский**, **Español**, **Deutsch**, **Français**, **中文** et **日本語**.

## Architecture

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · i18n en 7 langues        │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  Serveur MCP +  │  │  Coffre local chiffré +   │  │
│  │  SQLite FTS5   │  │  droits thèmes  │  │  Touch ID & masquage      │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ Config auto MCP │  │  CLI & automatisation     │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · Calendrier · GitHub
  (Markdown pur)     Windsurf · Gemini · Antigravity  Granola · Apple Notes
```

Plus de détails : [Architecture](ARCHITECTURE.md) · [Design System](DESIGN_SYSTEM.md) · [Créer un plugin](BUILDING_A_PLUGIN.md)

## Compiler depuis les sources

Prérequis : **Rust 1.85+**, **Node 22+**, **pnpm 9+**.

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

Bandito utilise `~/BanditoVault` par défaut. Définissez `BANDITO_VAULT` pour un autre dossier ou passez `--vault CHEMIN` au CLI.

Lancer la suite complète de vérification :

```bash
./scripts/verify.sh
```

## Contribuer, sécurité et confidentialité

- **Contribuer :** les PR sont les bienvenues — en particulier de nouveaux plugins de sources dans `plugins/`. Voir [CONTRIBUTING.md](../CONTRIBUTING.md) et [BUILDING_A_PLUGIN.md](BUILDING_A_PLUGIN.md).
- **Sécurité :** une vulnérabilité à signaler ? Lisez [SECURITY.md](../SECURITY.md) avant d'ouvrir une issue publique.
- **Politique de confidentialité :** [bandito.dev/policy](https://bandito.dev/policy)
- **Licence :** [MIT](../LICENSE)
