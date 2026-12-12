import { backend, isDesktop } from "../lib/backend";
import { whatsNew } from "../lib/changelog";
import { ChangelogModal } from "./ChangelogModal";
import { McpTest } from "./Connections";
import { getTheme, setTheme, type Theme } from "../lib/theme";
import { AutoHarvestSettings } from "./AutoHarvestSettings";
import { LanguageSelector } from "./LanguageSelector";
import { SelectDropdown } from "./SelectDropdown";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowUpRight,
  HardDrive,
  MessageSquarePlus,
  PanelLeft,
  RefreshCw,
  SlidersHorizontal,
  Sparkles,
  UserRound,
} from "lucide-react";
import { APP_NAME, APP_VERSION } from "../config/brand";
import { useI18n } from "../lib/i18n";
import { sectionTitle, sections, type SettingsTab } from "../lib/navigation";
import { formatShortcut, usePlatform } from "../lib/platform";
import { openChangelogModal, useUpdater } from "../lib/updater";
import {
  getTypingEnabled,
  getTypingStyle,
  previewTyping,
  setTypingEnabled,
  setTypingStyle,
  typingLabels,
  type TypingStyle,
} from "../lib/sound";
import { SoundPackSelector } from "./AuthScreen";
import { BrandIcon } from "./BrandIcons";
import { FeedbackModal } from "./FeedbackModal";
import { Toggle } from "./shared";
import "./settings-view.css";

function ThemeSelector() {
  const { tr } = useI18n();
  const [selected, select] = useState(getTheme);
  const choices: [Theme, string, string][] = [
    ["dark", tr("Тёплый графит", "Warm Graphite"), tr("Тёмная", "Dark")],
    ["light", tr("Тёплая бумага", "Warm Paper"), tr("Светлая", "Light")],
    ["system", tr("Как в системе", "System"), tr("Авто", "Auto")],
  ];
  return (
    <fieldset className="theme-picker">
      <legend>{tr("Тема", "Theme")}</legend>
      {choices.map(([id, name, mode]) => (
        <label key={id}>
          <input
            type="radio"
            name="theme"
            value={id}
            checked={selected === id}
            onChange={() => {
              setTheme(id);
              select(id);
            }}
          />
          <span className={`theme-preview theme-${id}`} aria-hidden="true" />
          <strong>{name}</strong>
          <small>{mode}</small>
        </label>
      ))}
    </fieldset>
  );
}

interface Assistant {
  id: "codex" | "claude" | "gemini" | "antigravity" | "local";
  name: string;
  connected: boolean;
  available: boolean;
}

function TypingSoundSettings() {
  const { tr } = useI18n();
  const [enabled, setEnabled] = useState(getTypingEnabled);
  const [style, setStyle] = useState(getTypingStyle);
  const localizedTypingLabels: Record<TypingStyle, string> = {
    soft: tr("Мягкий тактильный", "Soft tactile"),
    thock: tr("Механика Thock", "Mechanical Thock"),
    typewriter: tr("Печатная машинка", "Typewriter"),
    subtle: tr("Тихий шёпот", "Subtle whisper"),
  };
  const typingLabel = tr("Звук клавиш при печати", "Typing sound");
  return (
    <>
      <div className="settings-option">
        <strong>{typingLabel}</strong>
        <Toggle
          label={typingLabel}
          checked={enabled}
          onChange={() => {
            setTypingEnabled(!enabled);
            setEnabled(!enabled);
          }}
        />
      </div>
      <div
        className="settings-option"
        style={{ flexWrap: "wrap" }}
        data-sound-preview
      >
        <SelectDropdown
          label={tr("Стиль звука клавиш", "Typing sound style")}
          value={style}
          options={(Object.keys(typingLabels) as TypingStyle[]).map(
            (value) => ({
              value,
              label: localizedTypingLabels[value] ?? typingLabels[value],
            }),
          )}
          onChange={(value) => {
            const next = value as TypingStyle;
            setTypingStyle(next);
            setStyle(next);
          }}
        />
        <button type="button" className="pill" onClick={previewTyping}>
          {tr("Проверить звук", "Test sound")}
        </button>
      </div>
    </>
  );
}

export function SettingsView({
  tab,
  openTab,
  profile,
  storage,
  collapsed,
  setCollapsed,
  assistants,
  activeAssistant,
  openLinks,
  discoveryStatus,
}: {
  tab: SettingsTab;
  openTab: (tab: SettingsTab) => void;
  profile: ReactNode;
  storage: ReactNode;
  collapsed: boolean;
  setCollapsed: (value: boolean) => void;
  assistants: Assistant[];
  activeAssistant: string;
  openLinks: () => void;
  discoveryStatus: "loading" | "ready" | "error";
}) {
  const { tr, locale } = useI18n();
  const platform = usePlatform();
  const panel = useRef<HTMLElement>(null);
  const tabs = [
    { id: "profile" as const, title: tr("Профиль", "Profile"), icon: UserRound },
    {
      id: "appearance" as const,
      title: tr("Внешний вид и звуки", "Appearance & sounds"),
      icon: SlidersHorizontal,
    },
    {
      id: "storage" as const,
      title: tr("Хранилище и копии", "Storage & backups"),
      icon: HardDrive,
    },
    {
      id: "models" as const,
      title: tr("Модели AI", "AI models"),
      icon: Sparkles,
    },
  ];
  const shortcuts: [string, string][] = [
    [tr("Быстрый поиск", "Quick search"), formatShortcut("K", platform)],
    [tr("Назад", "Back"), formatShortcut("[", platform)],
    [tr("Вперёд", "Forward"), formatShortcut("]", platform)],
    [
      tr("Показать или скрыть темы", "Toggle topics sidebar"),
      formatShortcut("\\", platform),
    ],
    [tr("Настройки", "Settings"), formatShortcut(",", platform)],
    [
      tr("Новая заметка или разговор", "New note or conversation"),
      formatShortcut("N", platform),
    ],
    ...sections.map(
      (section, index) =>
        [
          sectionTitle(section.id, locale),
          formatShortcut(String(index + 1), platform),
        ] as [string, string],
    ),
  ];
  const active = tabs.find((item) => item.id === tab)!;
  const [showNews, setShowNews] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [exportStatus, setExportStatus] = useState("");
  async function exportZip() {
    setExporting(true);
    setExportStatus("");
    try {
      if (await backend.exportVaultObsidianZip())
        setExportStatus(tr("Архив сохранён", "Archive saved"));
    } catch (e) {
      setExportStatus(String(e));
    } finally {
      setExporting(false);
    }
  }
  const updater = useUpdater(APP_VERSION);
  const [manualCheckDone, setManualCheckDone] = useState(false);
  const [feedbackOpen, setFeedbackOpen] = useState(false);

  async function handleCheckUpdates() {
    if (updater.release) {
      openChangelogModal();
      return;
    }
    setManualCheckDone(false);
    const found = await updater.checkNow();
    setManualCheckDone(true);
    if (found) openChangelogModal();
  }
  useEffect(() => {
    try {
      localStorage.setItem("bandito.settings.tab", tab);
    } catch {
      // Navigation still works when storage is unavailable.
    }
    if (panel.current) panel.current.scrollTop = 0;
  }, [tab]);

  const collapseSidebarLabel = tr(
    "Сворачивать список тем",
    "Collapse topics sidebar",
  );

  return (
    <div className="settings-view">
      <h1>{tr("Настройки", "Settings")}</h1>
      <div className="settings-layout">
        <nav
          aria-label={tr("Разделы настроек", "Settings sections")}
          className="settings-nav"
        >
          {tabs.map(({ id, icon: Icon, title }) => (
            <button
              key={id}
              aria-current={id === tab ? "page" : undefined}
              onClick={() => openTab(id)}
            >
              <Icon size={16} strokeWidth={1.7} />
              <span>{title}</span>
            </button>
          ))}
          <div className="settings-nav-footer">
            <div className="settings-version-row" style={{ flexWrap: "wrap" }}>
              <span className="settings-version">
                {APP_NAME} · v{APP_VERSION}
              </span>
              <button
                type="button"
                style={{ color: "var(--accent)", fontSize: 12 }}
                onClick={() => setShowNews(true)}
              >
                {whatsNew[locale]}
              </button>
              {showNews && <ChangelogModal close={() => setShowNews(false)} />}
            </div>
            <div className="settings-footer-actions">
              <button
                type="button"
                className={
                  "settings-footer-action" +
                  (updater.release ? " settings-footer-update-ready" : "")
                }
                disabled={updater.status === "checking"}
                onClick={() => void handleCheckUpdates()}
              >
                <RefreshCw
                  size={13}
                  className={
                    updater.status === "checking" ? "settings-spin" : ""
                  }
                />
                <span>
                  {updater.release
                    ? tr(
                        `Доступно v${updater.release.version}`,
                        `v${updater.release.version} available`,
                      )
                    : updater.status === "checking"
                      ? tr("Проверяем…", "Checking…")
                      : tr("Проверить обновления", "Check for updates")}
                </span>
              </button>
              <button
                type="button"
                className="settings-footer-action"
                onClick={() => setFeedbackOpen(true)}
              >
                <MessageSquarePlus size={13} />
                <span>{tr("Написать разработчику", "Send feedback")}</span>
              </button>
            </div>
            {manualCheckDone && updater.status === "up-to-date" && (
              <p className="settings-update-note ok" role="status">
                {tr("Установлена последняя версия", "You're up to date")}
              </p>
            )}
            {manualCheckDone && updater.status === "error" && (
              <p className="settings-update-note error" role="status">
                {updater.error ||
                  tr(
                    "Не удалось проверить обновления",
                    "Couldn't check for updates",
                  )}
              </p>
            )}
          </div>
        </nav>
        <section
          className="settings-panel"
          ref={panel}
          aria-labelledby="settings-heading"
        >
          <h2 id="settings-heading">{active.title}</h2>
          {tab === "profile" && profile}
          {tab === "appearance" && (
            <>
              <ThemeSelector />
              <LanguageSelector variant="card" />
              <div className="settings-card">
                <SoundPackSelector label={tr("Звук нажатия", "Click sound")} />
                <TypingSoundSettings />
                <div className="settings-option">
                  <div>
                    <strong>{collapseSidebarLabel}</strong>
                    <small>
                      {locale === "en" ? (
                        <>
                          On wide screens, you can reopen topics anytime with{" "}
                          <PanelLeft size={12} />.
                        </>
                      ) : (
                        <>
                          На широком экране темы можно снова открыть кнопкой{" "}
                          <PanelLeft size={12} />.
                        </>
                      )}
                    </small>
                  </div>
                  <Toggle
                    label={collapseSidebarLabel}
                    checked={collapsed}
                    onChange={() => setCollapsed(!collapsed)}
                  />
                </div>
              </div>
              <div className="settings-card">
                <h3>{tr("Сочетания клавиш", "Keyboard shortcuts")}</h3>
                <dl className="settings-shortcuts">
                  {shortcuts.map(([action, keys]) => (
                    <div key={keys}>
                      <dt>{action}</dt>
                      <dd>
                        <kbd>{keys}</kbd>
                      </dd>
                    </div>
                  ))}
                </dl>
              </div>
            </>
          )}
          {tab === "storage" && (
            <>
              <div
                className="settings-card"
                style={{
                  display: "flex",
                  gap: 12,
                  alignItems: "center",
                  flexWrap: "wrap",
                  padding: 16,
                }}
              >
                <button
                  type="button"
                  className="primary"
                  style={{ color: "#ffffff" }}
                  disabled={exporting || !isDesktop}
                  onClick={exportZip}
                >
                  {exporting
                    ? "…"
                    : tr(
                        "Экспорт в Obsidian (.zip)",
                        "Export to Obsidian (.zip)",
                      )}
                </button>
                {exportStatus && <small role="status">{exportStatus}</small>}
                <McpTest />
              </div>
              {storage}
            </>
          )}
          {tab === "models" && <AutoHarvestSettings />}
          {tab === "models" && (
            <div className="settings-card settings-models">
              {assistants.map(
                (assistant) =>
                  assistant.id !== "local" && (
                    <div className="settings-model" key={assistant.id}>
                      <span className="settings-model-icon">
                        <BrandIcon id={assistant.id} size={20} />
                      </span>
                      <strong>{assistant.name}</strong>
                      <span
                        className="settings-model-status"
                        data-connected={assistant.connected}
                      >
                        {discoveryStatus === "loading"
                          ? tr("Проверяем…", "Checking…")
                          : discoveryStatus === "error"
                            ? tr("Статус недоступен", "Status unavailable")
                            : assistant.connected
                              ? tr("Подключён", "Connected")
                              : assistant.available
                                ? tr("Доступен", "Available")
                                : tr("Не подключён", "Not connected")}
                      </span>
                    </div>
                  ),
              )}
              <div className="settings-chat-default">
                <h3>{tr("Помощник в чате", "Chat assistant")}</h3>
                <p>
                  {tr(
                    `Сейчас выбран «${activeAssistant}». Сменить его можно в «Памяти». По умолчанию чат открывает первого подключённого помощника. Если их нет, в чате работает локальный поиск.`,
                    `Currently selected: "${activeAssistant}". You can switch it in Memory. By default, chat uses the first connected assistant, or local search if none are connected.`,
                  )}
                </p>
                <button className="pill" onClick={openLinks}>
                  {tr("Открыть связи", "Open connections")}{" "}
                  <ArrowUpRight size={15} />
                </button>
              </div>
            </div>
          )}
        </section>
      </div>
      {feedbackOpen && (
        <FeedbackModal onClose={() => setFeedbackOpen(false)} />
      )}
    </div>
  );
}
