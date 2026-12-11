<div align="center">

<p>
  <a href="../README.md">English</a> ·
  <a href="README.ru.md">Русский</a> ·
  <strong>Español</strong> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.zh.md">中文</a> ·
  <a href="README.ja.md">日本語</a>
</p>

<br />

<img src="../apps/desktop/src-tauri/icons/icon.png" alt="Bandito" width="88" height="88" />

<h1>Bandito</h1>

<p><strong>Una sola memoria local para todos tus agentes de IA.</strong></p>

<p>
  Bóveda privada en Markdown, hub MCP en un clic, recopilación automática con conmutación por cuota, Gmail y Calendario unificados, cuotas de IA en directo y bóveda cifrada con Touch ID — todo en una app nativa rápida para Mac.
</p>

<p>
  <a href="https://bandito.dev/download">
    <img src="https://img.shields.io/badge/Descargar_para_macOS-Apple_Silicon-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Descargar para macOS" />
  </a>
</p>

<p>
  <a href="https://bandito.dev"><img src="https://img.shields.io/badge/Web-bandito.dev-18181b?style=flat-square" alt="bandito.dev" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/releases/latest"><img src="https://img.shields.io/github/v/release/sysrootix/bandito-dev?include_prereleases&style=flat-square&color=18181b&label=Versi%C3%B3n" alt="Última versión" /></a>
  <a href="https://github.com/sysrootix/bandito-dev/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sysrootix/bandito-dev/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/Licencia-MIT-18181b?style=flat-square" alt="Licencia MIT" /></a>
</p>

<sub>macOS Apple Silicon (Beta pública) — núcleo open-source en Rust + app de escritorio en Tauri v2.</sub>

</div>

---

## Por qué existe Bandito

Cada herramienta de IA empieza desde cero. Tus notas de reuniones están en Granola, las decisiones en chats de Claude y Codex, los proyectos en GitHub u Obsidian, y acabas copiando y pegando el mismo contexto una y otra vez.

**Bandito** ofrece a todos tus agentes de IA una misma memoria privada y local — guardada en archivos Markdown planos en tu Mac, con búsqueda en milisegundos y sin ataduras a un solo proveedor.

## Qué obtienes en 30 segundos

- **Memoria local + sincronización bidireccional con GitHub y Obsidian** — bóveda en Markdown plano (`~/BanditoVault`) con búsqueda instantánea SQLite FTS5, candados de privacidad por tema, historial completo en Git y copia opcional en Bandito Cloud / VPS.
- **MCP en un clic para cada agente de IA** — conecta **Claude**, **Codex**, **Cursor**, **Windsurf**, **Antigravity**, **Gemini** y **Ollama** local con un clic y control de acceso por tema (las carpetas privadas con candado permanecen ocultas para la IA).
- **Recopilación automática con respaldo por cuota** — extrae proyectos, decisiones y tareas de los chats de tu Mac y reuniones de Granola, ocultando secretos localmente y cambiando automáticamente al agente con mayor cuota restante.
- **Cuotas en directo de 5 horas y semanales** — seguimiento en tiempo real de límites restantes y estimación local del equivalente API para Claude, Codex y Gemini.
- **Gmail multicuenta + Calendario + Historial de cambios** — lee y responde desde varias cuentas de Gmail con la dirección correcta, unifica calendarios de Apple y Google, y consulta cada reunión añadida, reprogramada o eliminada en un historial dedicado.
- **Bóveda cifrada con Touch ID** — guarda contraseñas, claves API y códigos 2FA cifrados en el dispositivo con Touch ID, más permisos MCP granulares por entrada para agentes de confianza.
- **7 idiomas integrados** — cambio instantáneo sin reiniciar entre **English**, **Русский**, **Español**, **Deutsch**, **Français**, **中文** y **日本語**.

## Arquitectura

```text
┌──────────────────────────────────────────────────────────────────────────┐
│                        Bandito Desktop (Tauri v2)                        │
│      React 19 · TypeScript · Warm Graphite UI · i18n en 7 idiomas        │
└───────────────────────────────┬──────────────────────────────────────────┘
                                │ IPC
┌───────────────────────────────▼──────────────────────────────────────────┐
│                         Rust Workspace (`crates/`)                       │
│  ┌────────────────┐  ┌─────────────────┐  ┌───────────────────────────┐  │
│  │  bandito-core  │  │  bandito-mcp    │  │  bandito-secrets          │  │
│  │  Markdown +    │  │  Servidor MCP + │  │  Bóveda local cifrada +   │  │
│  │  SQLite FTS5   │  │  permisos tema  │  │  Touch ID y ocultación    │  │
│  └───────┬────────┘  └────────┬────────┘  └─────────────┬─────────────┘  │
│  ┌───────▼────────┐  ┌────────▼────────┐  ┌─────────────▼─────────────┐  │
│  │  bandito-sync  │  │ bandito-discover│  │  bandito-cli (`bandito`)  │  │
│  │  Git / Cloud   │  │ Detección MCP   │  │  CLI y automatización     │  │
│  └────────────────┘  └─────────────────┘  └───────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
         │                      │                          │
         ▼                      ▼                          ▼
  ~/BanditoVault     Claude · Codex · Cursor       Gmail · Calendario · GitHub
  (Markdown plano)   Windsurf · Gemini · Antigravity  Granola · Apple Notes
```

Más detalles: [Arquitectura](ARCHITECTURE.md) · [Sistema de diseño](DESIGN_SYSTEM.md) · [Crear un plugin](BUILDING_A_PLUGIN.md)

## Compilar desde el código fuente

Requisitos: **Rust 1.85+**, **Node 22+**, **pnpm 9+**.

```bash
git clone https://github.com/sysrootix/bandito-dev.git
cd bandito-dev
pnpm install
cargo test --workspace
pnpm --dir apps/desktop run test
pnpm --filter @bandito/desktop dev
```

Bandito usa `~/BanditoVault` por defecto. Define `BANDITO_VAULT` para usar otra carpeta o pasa `--vault RUTA` al CLI.

Para ejecutar la verificación completa:

```bash
./scripts/verify.sh
```

## Contribuir, seguridad y privacidad

- **Contribuir:** los PR son bienvenidos, especialmente nuevos plugins de fuentes en `plugins/`. Consulta [CONTRIBUTING.md](../CONTRIBUTING.md) y [BUILDING_A_PLUGIN.md](BUILDING_A_PLUGIN.md).
- **Seguridad:** ¿encontraste una vulnerabilidad? Lee [SECURITY.md](../SECURITY.md) antes de abrir un issue público.
- **Política de privacidad:** [bandito.dev/policy](https://bandito.dev/policy)
- **Licencia:** [MIT](../LICENSE)
