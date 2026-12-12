import type { Locale } from "./i18n";

export const whatsNew = {
  en: "What's new",
  ru: "Что нового",
  es: "Novedades",
  de: "Neuigkeiten",
  fr: "Nouveautés",
  zh: "更新内容",
  ja: "新機能",
} satisfies Record<Locale, string>;

export const changelog = {
  "1.3.1": {
    en: [
      "Automatic SQLite index v2 migration — deleting regular topics and GitHub subfolders now works cleanly on upgraded vaults.",
      "Replaced every remaining native system dropdown with Bandito's custom styled SelectDropdown (Quick Capture, Note History, Passwords, Assistant Picker).",
      "Moved Settings version, update check, and feedback buttons to a clean bottom bar so they never crowd top content.",
      "Expanded the 7-language changelog with full release highlights for every version.",
    ],
    ru: [
      "Автоматическая миграция индекса SQLite до v2 — удаление обычных тем и подпапок GitHub теперь работает без ошибок на старых хранилищах.",
      "Заменили все оставшиеся системные выпадающие списки на фирменный SelectDropdown (Быстрый захват, История заметки, Пароли, выбор ассистента).",
      "Кнопки версии, обновлений и обратной связи в Настройках перенесены в аккуратный нижний бар — больше не мешают контенту сверху.",
      "Полный 7-язычный список изменений со всеми функциями каждого релиза.",
    ],
    es: [
      "Migración automática del índice SQLite a v2: borrar temas y subcarpetas de GitHub ahora funciona sin errores.",
      "Todos los menús desplegables nativos del sistema ahora usan el componente personalizado de Bandito (Captura rápida, Historial, Contraseñas y Asistente).",
      "Los botones de versión, actualizaciones y comentarios pasan a una barra inferior limpia en Ajustes.",
      "Historial de cambios ampliado en 7 idiomas con todas las novedades de cada versión.",
    ],
    de: [
      "Automatische SQLite-Index-v2-Migration: Löschen von Themen und GitHub-Unterordnern funktioniert auch in älteren Tresoren.",
      "Alle verbleibenden nativen System-Dropdowns wurden durch Banditos eigenes SelectDropdown ersetzt (Quick Capture, Versionsverlauf, Passwörter, Assistent).",
      "Versions-, Update- und Feedback-Buttons in den Einstellungen sauber nach unten verschoben.",
      "Erweitertes 7-sprachiges Changelog mit allen Highlights jeder Version.",
    ],
    fr: [
      "Migration automatique de l’index SQLite v2 : la suppression des thèmes et sous-dossiers GitHub fonctionne sur les coffres existants.",
      "Tous les menus déroulants natifs ont été remplacés par le SelectDropdown de Bandito (Capture rapide, Historique, Mots de passe, Assistant).",
      "Barre de version, mises à jour et retours déplacée en bas des Paramètres pour libérer le haut de l’écran.",
      "Journal des versions complet en 7 langues.",
    ],
    zh: [
      "SQLite 索引自动升级至 v2，旧资料库删除普通主题和 GitHub 子文件夹不再报错。",
      "将所有原生系统下拉框统一替换为 Bandito 自定义 SelectDropdown（快速捕获、历史版本、密码库、助手选择）。",
      "设置页中的版本、检查更新和反馈按钮移至底部栏，不再遮挡上方内容。",
      "完善 7 种语言的完整版本更新记录。",
    ],
    ja: [
      "SQLite インデックス v2 への自動移行により、既存保管庫でも通常トピックと GitHub サブフォルダを正常に削除できます。",
      "残っていた OS 標準のプルダウンをすべて Bandito 独自の SelectDropdown に置き換えました（Quick Capture・履歴・パスワード・アシスタント選択）。",
      "設定画面のバージョン・更新確認・フィードバックボタンを下部バーに移動しました。",
      "7 言語すべての詳細な変更履歴を拡充しました。",
    ],
  },
  "1.3.0": {
    en: [
      "Zero-Knowledge Cloud E2EE (ChaCha20-Poly1305 + Argon2id + Recovery Key) — passwords and master key never leave your device in plaintext.",
      "Global Quick Capture (⌥Space / Alt+Space) & native System Tray / Menu Bar with live AI quota percentages.",
      "Command Palette 2.0 (⌘K / Ctrl+K): search notes, tasks, cached mail, calendar events, plus quick commands via >.",
      "25× faster startup with incremental file indexing, SQLite FTS5 search, and windowed note lists.",
      "Warm Paper light theme + System auto-switch, React.lazy bundle splitting, and Windows 125–150% DPI & 4K layout polish.",
      "Time Machine note version history (last 20 revisions, line diff, 1-click restore) and clickable [[backlinks]].",
      "1-click Save to Memory from Gmail & Calendar, Daily AI Briefing (Today), live MCP diagnostics ping, and 1-click Obsidian .zip export.",
      "Windows/Linux optional Vault PIN, non-blocking Touch ID, tombstone 3-way merge, and Server Armor (TTL, rate limits, daily backups).",
    ],
    ru: [
      "Zero-Knowledge E2EE для Bandito Cloud (ChaCha20-Poly1305 + Argon2id + Recovery Key) — пароли и мастер-ключ больше никогда не уходят на сервер в открытом виде.",
      "Глобальный Quick Capture (⌥Space / Alt+Space) и системный трей / Menu Bar с живыми % лимитов ИИ.",
      "Command Palette 2.0 (⌘K / Ctrl+K): поиск по заметкам, задачам, почте и календарю + быстрые команды через > со стрелками ↑/↓.",
      "Ускорение старта в 25× (инкрементальный индекс), быстрый поиск SQLite FTS5 и оконный скролл на тысячах заметок.",
      "Светлая тема «Тёплая бумага» (Warm Paper) + «Как в системе», ленивая загрузка разделов и адаптация под Windows DPI 125–150% и 4K.",
      "Time Machine — история последних 20 версий заметки с diff и откатом в 1 клик + кликабельные [[бэклинки]].",
      "Кнопка «В память» в письмах Gmail и встречах Календаря, ИИ-брифинг «Сегодня», живая диагностика MCP («Проверить связь») и экспорт в Obsidian .zip.",
      "Локальный PIN-замок для паролей на Windows/Linux, неблокирующий Touch ID, журнал удалений (tombstones) и серверная броня (TTL, rate-limiting, ежедневные бэкапы).",
    ],
    es: [
      "Cifrado E2EE Zero-Knowledge en Bandito Cloud (ChaCha20-Poly1305 + Argon2id + Recovery Key).",
      "Quick Capture global (⌥Space / Alt+Space) y bandeja del sistema con cuotas de IA en vivo.",
      "Command Palette 2.0 (⌘K / Ctrl+K) para notas, tareas, correo, calendario y comandos rápidos con >.",
      "Inicio 25× más rápido con índice incremental, búsqueda SQLite FTS5 y listas en ventana.",
      "Tema claro Warm Paper + modo Sistema, carga diferida y adaptación para Windows DPI 125–150% y 4K.",
      "Time Machine (historial de 20 versiones con diff y restauración) y [[enlaces]] clicables.",
      "Guardar en memoria desde Gmail y Calendario, resumen diario con IA, diagnóstico MCP y exportación a Obsidian .zip.",
    ],
    de: [
      "Zero-Knowledge-E2EE für Bandito Cloud (ChaCha20-Poly1305 + Argon2id + Recovery Key).",
      "Globales Quick Capture (⌥Space / Alt+Space) & System-Tray mit Live-KI-Kontingenten.",
      "Command Palette 2.0 (⌘K / Ctrl+K) für Notizen, Aufgaben, Mail, Kalender und >-Befehle.",
      "25× schnellerer Start durch inkrementellen Index, SQLite-FTS5-Suche und Fensterlisten.",
      "Helles Design Warm Paper + Systemmodus, Lazy-Loading und Windows-DPI-/4K-Optimierung.",
      "Time Machine (20 Versionen mit Diff & Wiederherstellung) und klickbare [[Backlinks]].",
      "1-Klick «In den Speicher» aus Gmail & Kalender, KI-Tagesbriefing, MCP-Ping-Diagnose und Obsidian-.zip-Export.",
    ],
    fr: [
      "Chiffrement E2EE Zero-Knowledge pour Bandito Cloud (ChaCha20-Poly1305 + Argon2id + clé de récupération).",
      "Quick Capture global (⌥Space / Alt+Space) et icône de barre système avec quotas IA en direct.",
      "Command Palette 2.0 (⌘K / Ctrl+K) sur notes, tâches, e-mails, calendrier et commandes >.",
      "Démarrage 25× plus rapide, recherche SQLite FTS5 et listes fenêtrées.",
      "Thème clair Warm Paper + mode Système, chargement différé et adaptation Windows DPI 125–150% / 4K.",
      "Time Machine (20 versions avec diff et restauration) et [[rétroliens]] cliquables.",
      "Enregistrement en mémoire depuis Gmail & Calendrier, briefing IA du jour, diagnostic MCP et export Obsidian .zip.",
    ],
    zh: [
      "Bandito Cloud 零知识端到端加密（ChaCha20-Poly1305 + Argon2id + 恢复密钥）。",
      "全局快速捕获（⌥Space / Alt+Space）与系统托盘实时 AI 配额显示。",
      "命令面板 2.0（⌘K / Ctrl+K）：统一搜索笔记、任务、邮件、日历及 > 快捷命令。",
      "增量启动索引提速 25 倍、SQLite FTS5 全文搜索与窗口化笔记列表。",
      "Warm Paper 浅色主题与跟随系统、按需加载以及 Windows 125–150% DPI 与 4K 适配。",
      "Time Machine 笔记历史版本（最近 20 版差异对比与一键恢复）与可点击 [[双链]]。",
      "邮件/日历一键存入记忆、每日 AI 简报、MCP 实时连通性检测与 Obsidian .zip 导出。",
    ],
    ja: [
      "Bandito Cloud ゼロ知識 E2EE（ChaCha20-Poly1305 + Argon2id + リカバリキー）に対応。",
      "グローバル Quick Capture（⌥Space / Alt+Space）と AI クォータ表示付きシステムトレイ。",
      "Command Palette 2.0（⌘K / Ctrl+K）でノート・タスク・メール・予定検索と > コマンド。",
      "増分インデックスによる 25 倍高速起動、SQLite FTS5 検索、ウィンドウ化リスト。",
      "Warm Paper ライトテーマ＋システム連動、遅延読み込み、Windows DPI 125–150%・4K 最適化。",
      "Time Machine（直近 20 履歴の差分・ワンクリック復元）とクリック可能な [[バックリンク]]。",
      "Gmail・カレンダーからワンクリック記憶保存、AI 日報、MCP 診断、Obsidian .zip 書き出し。",
    ],
  },
  "1.2.9": {
    en: [
      "Gzip cloud payload compression (6× smaller transfers) and instant SSE push notifications.",
      "Delete subfolders directly inside linked GitHub repositories (while protecting the root repo folder).",
    ],
    ru: [
      "Gzip-сжатие снимков облака (в 6× меньше трафик) и мгновенные SSE push-уведомления об изменениях.",
      "Удаление подпапок внутри подключённых репозиториев GitHub (корневая папка репо остаётся защищённой).",
    ],
    es: [
      "Compresión Gzip en la nube y notificaciones push SSE instantáneas.",
      "Eliminación de subcarpetas en repositorios de GitHub vinculados.",
    ],
    de: [
      "Gzip-Komprimierung in der Cloud und sofortige SSE-Push-Benachrichtigungen.",
      "Löschen von Unterordnern in verknüpften GitHub-Repositories.",
    ],
    fr: [
      "Compression Gzip dans le cloud et notifications push SSE instantanées.",
      "Suppression des sous-dossiers dans les dépôts GitHub liés.",
    ],
    zh: [
      "云端 Gzip 压缩（流量减少 6 倍）与即时 SSE 推送通知。",
      "支持直接删除已连接 GitHub 仓库中的子文件夹。",
    ],
    ja: [
      "クラウド同期の Gzip 圧縮と即時 SSE プッシュ通知。",
      "連携 GitHub リポジトリ内のサブフォルダ削除に対応。",
    ],
  },
  "1.2.8": {
    en: [
      "Fast 5-second cloud polling, lossless smart auto-merge for concurrent edits, and sync progress bar.",
      "Synced GitHub repo maps so creating folders/notes works on a second device before local clone.",
    ],
    ru: [
      "Быстрая проверка облака каждые 5 секунд, умное авто-слияние одновременных правок и прогресс-бар синхронизации.",
      "Синхронизация карт GitHub-репозиториев для работы со второго устройства.",
    ],
    es: [
      "Comprobación cada 5 segundos, fusión inteligente sin pérdida y barra de progreso.",
      "Sincronización de mapas de GitHub para trabajar desde un segundo dispositivo.",
    ],
    de: [
      "5-Sekunden-Prüfung, verlustfreies Auto-Merge und Fortschrittsbalken.",
      "Synchronisierte GitHub-Zuordnungen für Zweitgeräte.",
    ],
    fr: [
      "Vérification toutes les 5 s, fusion automatique sans perte et barre de progression.",
      "Cartes GitHub synchronisées pour créer des notes depuis un second appareil.",
    ],
    zh: [
      "5 秒快速同步检查、并发编辑智能合并与同步进度条。",
      "同步 GitHub 映射文件，第二台设备可直接创建文件夹和笔记。",
    ],
    ja: [
      "5 秒間隔の同期確認、同時編集のスマート自動マージ、進捗バーを追加。",
      "GitHub マップ同期により別端末でもフォルダ・ノート作成が可能に。",
    ],
  },
  "1.2.7": {
    en: [
      "Automatic background Bandito Cloud sync on startup, edits, focus, and interval.",
      "Clean storage status on Windows/Linux machines without Git installed.",
    ],
    ru: [
      "Автоматическая фоновая синхронизация Bandito Cloud при запуске, правках и возврате в окно.",
      "Корректная работа без установленного Git на Windows и Linux.",
    ],
    es: [
      "Sincronización automática en segundo plano con Bandito Cloud.",
      "Estado de almacenamiento limpio en Windows y Linux sin Git.",
    ],
    de: [
      "Automatische Hintergrund-Synchronisierung mit Bandito Cloud.",
      "Sauberer Speicherstatus auf Windows und Linux ohne Git.",
    ],
    fr: [
      "Synchronisation automatique en arrière-plan avec Bandito Cloud.",
      "Fonctionnement propre sous Windows et Linux sans Git installé.",
    ],
    zh: [
      "启动、编辑和切回窗口时自动在后台同步 Bandito Cloud。",
      "未安装 Git 的 Windows/Linux 设备也能正常显示存储状态。",
    ],
    ja: [
      "起動・編集・復帰時に Bandito Cloud をバックグラウンド自動同期。",
      "Git 未導入の Windows / Linux でも正常に動作。",
    ],
  },
  "1.2.6": {
    en: [
      "Strict per-account local vault isolation and full cross-device workspace sync (memory, Gmail, calendars, passwords, linked repos).",
      "Reliable Windows silent updater waiting cleanly for process exit.",
    ],
    ru: [
      "Полная изоляция хранилищ по аккаунтам и перенос всего рабочего пространства между устройствами (память, почта, календари, пароли, репо).",
      "Надёжное тихое автообновление на Windows с ожиданием выхода процесса.",
    ],
    es: [
      "Aislamiento por cuenta y sincronización completa entre dispositivos.",
      "Actualizador silencioso fiable en Windows.",
    ],
    de: [
      "Getrennte Tresore pro Konto und vollständige Geräte-Synchronisierung.",
      "Zuverlässiges stilles Windows-Update.",
    ],
    fr: [
      "Isolation par compte et synchronisation complète entre appareils.",
      "Mise à jour silencieuse fiable sous Windows.",
    ],
    zh: [
      "多账户本地资料库完全隔离，并跨设备同步记忆、邮件、日历、密码与仓库。",
      "改进 Windows 静默更新的进程等待逻辑。",
    ],
    ja: [
      "アカウント別の保管庫分離と端末間の完全同期に対応。",
      "Windows サイレント更新の安定性を向上。",
    ],
  },
  "1.2.5": {
    en: [
      "Antigravity memory hints via GEMINI.md, dedicated Antigravity icon in UsageDock, and continuous post-harvest guide.",
    ],
    ru: [
      "Подсказки памяти для Antigravity через GEMINI.md, иконка Antigravity в панели лимитов и продолжение гида после сбора памяти.",
    ],
    es: ["Instrucciones GEMINI.md para Antigravity, icono propio en UsageDock y guía continua tras recopilar memoria."],
    de: ["GEMINI.md-Hinweise für Antigravity, eigenes UsageDock-Symbol und fortlaufender Einrichtungs-Guide."],
    fr: ["Consignes GEMINI.md pour Antigravity, icône dédiée dans UsageDock et guide continu."],
    zh: ["Antigravity 支持 GEMINI.md 提示、UsageDock 专属图标与收集后的引导衔接。"],
    ja: ["Antigravity の GEMINI.md 対応、UsageDock 専用アイコン、収集後のガイド連携。"],
  },
  "1.2.4": {
    en: [
      "Built-in stdio MCP server inside the desktop app (zero external CLI install), no console window on Windows, full Antigravity chat/harvest, and Claude Desktop card.",
    ],
    ru: [
      "Встроенный MCP-сервер внутри приложения (подключение агентов без отдельного CLI), убрано окно PowerShell на Windows, чат с Antigravity и карточка Claude Desktop.",
    ],
    es: ["Servidor MCP integrado sin CLI externo, sin ventana de consola en Windows, chat con Antigravity y Claude Desktop."],
    de: ["Integrierter MCP-Server ohne separate CLI, kein Konsolenfenster unter Windows, Antigravity-Chat und Claude Desktop."],
    fr: ["Serveur MCP intégré sans CLI externe, plus de fenêtre console sous Windows, chat Antigravity et Claude Desktop."],
    zh: ["内置 MCP 服务器无需单独安装 CLI、修复 Windows 控制台弹窗、全面支持 Antigravity 对话与 Claude Desktop。"],
    ja: ["内蔵 MCP サーバー、Windows コンソール非表示、Antigravity チャットおよび Claude Desktop 対応。"],
  },
  "1.2.2": {
    en: [
      "Native cross-platform builds for macOS (Apple Silicon), Windows (.exe/.msi), and Linux (.AppImage/.deb) with OS-adaptive shortcuts and updates.",
    ],
    ru: [
      "Нативные сборки для macOS (Apple Silicon), Windows (.exe/.msi) и Linux (.AppImage/.deb) с адаптацией шорткатов и обновлений под ОС.",
    ],
    es: ["Compilaciones nativas para macOS, Windows (.exe/.msi) y Linux (.AppImage/.deb)."],
    de: ["Native Builds für macOS, Windows (.exe/.msi) und Linux (.AppImage/.deb)."],
    fr: ["Versions natives pour macOS, Windows (.exe/.msi) et Linux (.AppImage/.deb)."],
    zh: ["发布 macOS、Windows（.exe/.msi）和 Linux（.AppImage/.deb）原生安装包。"],
    ja: ["macOS・Windows（.exe/.msi）・Linux（.AppImage/.deb）のネイティブビルドを公開。"],
  },
  "1.2.1": {
    en: [
      "7-language localization, 5-step interactive onboarding guide, live 5h/weekly quotas, and 1-click MCP discovery.",
    ],
    ru: [
      "Локализация на 7 языков, интерактивный гид из 5 шагов, живые 5-часовые и недельные квоты и подключение MCP в 1 клик.",
    ],
    es: ["Localización en 7 idiomas, guía interactiva de 5 pasos, cuotas en vivo y conexión MCP en 1 clic."],
    de: ["7 Sprachen, interaktiver 5-Schritte-Guide, Live-Kontingente und 1-Klick-MCP."],
    fr: ["7 langues, guide interactif en 5 étapes, quotas en direct et connexion MCP en 1 clic."],
    zh: ["支持 7 种语言、5 步交互式引导、实时配额与一键 MCP 连接。"],
    ja: ["7 言語対応、5 ステップの対話型ガイド、ライブクォータ、ワンクリック MCP 接続。"],
  },
} satisfies Record<string, Record<Locale, string[]>>;

// Run directly with node --experimental-strip-types --test src/lib/changelog.ts
if ((import.meta as ImportMeta & { main?: boolean }).main) {
  const languages = ["en", "ru", "es", "de", "fr", "zh", "ja"] as const;
  for (const [version, notes] of Object.entries(changelog)) {
    if (
      Object.keys(notes).length !== 7 ||
      languages.some(
        (lang) =>
          !whatsNew[lang] ||
          !Array.isArray(notes[lang]) ||
          notes[lang].length === 0 ||
          notes[lang].some((item) => !item.trim()),
      )
    )
      throw Error(version);
  }
}
