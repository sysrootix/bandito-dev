# Bandito Design System — Warm Graphite v1

Unified cross-platform design language (macOS first → Windows, Linux, iOS, Android).

## Philosophy
- **Calm, matte, tactile minimalism** (inspired by OpenBot / Apple native apps).
- **Zero visual clutter:** No neon purple AI gradients, no heavy drop-shadow dashboard grids, no terminal jargon on primary user screens.
- **Clarity for everyone:** Every rail icon has a short human label (`Память`, `Темы`, `Связи`, `Защита` / EN equivalents).

## Color Tokens
| Token | Value | Usage |
|---|---|---|
| `--bg-rail` | `#121213` | Left navigation icon rail |
| `--bg-list` | `#171719` | Middle topic / stream list |
| `--bg-canvas` | `#141416` | Main workspace background |
| `--bg-surface` | `#1d1d20` | Cards, chat bubbles, search input |
| `--bg-surface-hover` | `#242428` | Hover state |
| `--bg-surface-active` | `#27272c` | Active selection |
| `--line` | `rgba(255,255,255,0.065)` | Hairline dividers |
| `--text-1` | `#f4f4f6` | Primary copy |
| `--text-2` | `#9c9ca6` | Secondary copy |
| `--text-3` | `#686872` | Timestamps & subtle labels |
| `--accent` | `#eb8728` | User message bubble, primary warmth |
| `--green` | `#34d399` | Synced / active toggles / done tasks |
| `--sky` | `#38bdf8` | Info / secondary connectors |
| `--rose` | `#fb7185` | Offline / alert states |

## Layout & Motion
- **3-column macOS shell:** `64px` rail · `286px` topic list · `1fr` calm main workspace.
- **Typography:** `Geist` (UI), `JetBrains Mono` (only for optional technical badges/code).
- **Radii:** `10px` (inputs), `14px` (cards), `18px` (chat bubbles/window), `999px` (pills).
- **Motion:** `cubic-bezier(0.32, 0.72, 0, 1)` on transform/opacity only (60/120 FPS).
