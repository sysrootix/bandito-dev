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
  "1.3.0": {
    en: "Restore earlier drafts, follow [[links]] and export Markdown to Obsidian. Start the day with an AI brief in the new Warm Paper theme.",
    ru: "Возвращайте прошлые версии заметок, переходите по [[ссылкам]] и выгружайте Markdown в Obsidian. Начните день с ИИ-сводки в светлой теме Warm Paper.",
    es: "Recupera versiones, sigue [[enlaces]] y exporta Markdown a Obsidian. Empieza el día con un resumen de IA en el tema claro Warm Paper.",
    de: "Frühere Versionen wiederherstellen, [[Links]] folgen und Markdown für Obsidian exportieren. Mit einer KI-Tagesübersicht im hellen Design Warm Paper starten.",
    fr: "Restaurez vos notes, suivez les [[liens]] et exportez en Markdown vers Obsidian. Commencez la journée avec un résumé IA dans le thème clair Warm Paper.",
    zh: "恢复笔记旧版本，跳转到[[链接]]，并将 Markdown 导出到 Obsidian。使用 Warm Paper 浅色主题阅读 AI 每日简报。",
    ja: "過去のノートを復元し、[[リンク]] をたどり、Markdown を Obsidian に書き出せます。明るい Warm Paper テーマで AI の日報を読めます。",
  },
  "1.2.9": {
    en: "Cloud updates arrive instantly and use less data. You can delete subfolders in linked GitHub repositories.",
    ru: "Облако сразу сообщает об изменениях и экономит трафик. В подключённых репозиториях GitHub можно удалять подпапки.",
    es: "La nube avisa al instante y consume menos datos. Ya puedes borrar subcarpetas en repositorios de GitHub vinculados.",
    de: "Sofortige Cloud-Updates verbrauchen weniger Daten. Unterordner in verknüpften GitHub-Repositories lassen sich löschen.",
    fr: "Les mises à jour du cloud sont instantanées et plus légères. Supprimez des sous-dossiers dans les dépôts GitHub liés.",
    zh: "云端变更即时推送，更节省流量。可删除已连接 GitHub 仓库中的子文件夹。",
    ja: "クラウドの変更がすぐに届き、通信量も削減。連携した GitHub リポジトリのサブフォルダを削除できます。",
  },
  "1.2.8": {
    en: "Cloud sync checks every five seconds, merges concurrent edits and shows progress.",
    ru: "Облако проверяет изменения каждые пять секунд, объединяет одновременные правки и показывает ход синхронизации.",
    es: "La nube comprueba cambios cada cinco segundos, combina ediciones simultáneas y muestra el progreso.",
    de: "Die Cloud prüft alle fünf Sekunden auf Änderungen, führt parallele Bearbeitungen zusammen und zeigt den Fortschritt.",
    fr: "Le cloud vérifie les changements toutes les cinq secondes, fusionne les modifications simultanées et affiche la progression.",
    zh: "云端每五秒检查一次变更，合并同时进行的编辑并显示同步进度。",
    ja: "5 秒ごとに変更を確認し、同時編集を統合。同期の進行状況も表示します。",
  },
  "1.2.7": {
    en: "Cloud sync runs automatically in the background. Windows users can work without Git installed.",
    ru: "Облачная синхронизация работает в фоне. На Windows можно работать без установленного Git.",
    es: "Sincronización automática en segundo plano. En Windows puedes trabajar sin instalar Git.",
    de: "Die Cloud synchronisiert automatisch im Hintergrund. Windows funktioniert auch ohne Git-Installation.",
    fr: "Synchronisation automatique en arrière-plan. Sous Windows, vous pouvez travailler sans installer Git.",
    zh: "云端自动在后台同步。Windows 无需安装 Git 即可使用。",
    ja: "クラウドがバックグラウンドで自動同期。Windows では Git がなくても使えます。",
  },
  "1.2.6": {
    en: "Each account has its own vault. Cloud sync keeps it up to date across devices.",
    ru: "У каждого аккаунта своё хранилище. Облако переносит изменения между устройствами.",
    es: "Cada cuenta tiene su propio espacio. La nube sincroniza los cambios entre dispositivos.",
    de: "Jedes Konto hat einen eigenen Speicher. Die Cloud gleicht ihn zwischen Geräten ab.",
    fr: "Chaque compte dispose de son propre coffre, synchronisé entre vos appareils via le cloud.",
    zh: "每个账户拥有独立的资料库，云端在多台设备间同步变更。",
    ja: "アカウントごとに保管庫を分離し、クラウドで端末間の変更を同期します。",
  },
  "1.2.5": {
    en: "Antigravity reads memory hints from GEMINI.md. Its icon is easier to spot in the usage panel.",
    ru: "Antigravity читает подсказки для работы с памятью из GEMINI.md. В панели расхода появился его значок.",
    es: "Antigravity lee instrucciones de memoria en GEMINI.md y tiene su propio icono en el panel de uso.",
    de: "Antigravity liest Speicherhinweise aus GEMINI.md und hat ein eigenes Symbol in der Nutzungsübersicht.",
    fr: "Antigravity lit les consignes de mémoire dans GEMINI.md et affiche son icône dans le suivi de consommation.",
    zh: "Antigravity 可读取 GEMINI.md 中的记忆提示，用量面板也新增了专属图标。",
    ja: "Antigravity が GEMINI.md のメモリ指示に対応。使用状況パネルに専用アイコンを追加しました。",
  },
  "1.2.4": {
    en: "Chat with Antigravity, collect memories from conversations and track usage.",
    ru: "Общайтесь с Antigravity, собирайте память из диалогов и следите за расходом.",
    es: "Chatea con Antigravity, guarda recuerdos de tus conversaciones y consulta el consumo.",
    de: "Mit Antigravity chatten, Erinnerungen aus Gesprächen sammeln und den Verbrauch verfolgen.",
    fr: "Discutez avec Antigravity, mémorisez les échanges et suivez votre consommation.",
    zh: "与 Antigravity 聊天，从对话中提取记忆并查看用量。",
    ja: "Antigravity とチャットし、会話からメモリを収集して使用量を確認できます。",
  },
  "1.2.2": {
    en: "The desktop beta arrives on Windows and Linux alongside macOS, with native shortcuts and updates.",
    ru: "Бета теперь доступна на Windows и Linux вместе с macOS. Сочетания клавиш и обновления учитывают вашу систему.",
    es: "La beta llega a Windows y Linux además de macOS, con atajos y actualizaciones para cada sistema.",
    de: "Die Beta läuft neben macOS auch auf Windows und Linux, mit passenden Tastenkürzeln und Updates.",
    fr: "La bêta arrive sur Windows et Linux en plus de macOS, avec des raccourcis et mises à jour adaptés.",
    zh: "除 macOS 外，桌面测试版现已支持 Windows 和 Linux，并适配各平台快捷键和更新。",
    ja: "macOS に加え Windows と Linux でもベータ版を公開。各 OS のショートカットと更新に対応しました。",
  },
  "1.2.1": {
    en: "A five-step setup guide tracks your progress from connecting an assistant to collecting memories.",
    ru: "Гид из пяти шагов отмечает прогресс от подключения помощника до сбора памяти.",
    es: "La guía de cinco pasos sigue tu progreso desde la conexión del asistente hasta la recopilación de recuerdos.",
    de: "Die Anleitung zeigt in fünf Schritten den Fortschritt vom Verbinden eines Assistenten bis zum Sammeln von Erinnerungen.",
    fr: "Le guide en cinq étapes suit vos progrès, de la connexion de l’assistant à la collecte de souvenirs.",
    zh: "五步设置指南会记录从连接助手到收集记忆的进度。",
    ja: "アシスタントの接続からメモリの収集まで、5 ステップのガイドで進捗を確認できます。",
  },
} satisfies Record<string, Record<Locale, string>>;

// Run directly with node --experimental-strip-types --test src/lib/changelog.ts
if ((import.meta as ImportMeta & { main?: boolean }).main) {
  const languages = ["en", "ru", "es", "de", "fr", "zh", "ja"] as const;
  if (
    Object.keys(changelog).join() !==
    "1.3.0,1.2.9,1.2.8,1.2.7,1.2.6,1.2.5,1.2.4,1.2.2,1.2.1"
  )
    throw Error("Missing releases");
  for (const [version, notes] of Object.entries(changelog)) {
    if (
      Object.keys(notes).length !== 7 ||
      languages.some((lang) => !notes[lang]?.trim() || !whatsNew[lang])
    )
      throw Error(version);
  }
}
