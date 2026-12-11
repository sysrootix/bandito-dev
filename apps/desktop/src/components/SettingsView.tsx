import { AutoHarvestSettings } from "./AutoHarvestSettings";
import { SelectDropdown } from "./SelectDropdown";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowUpRight,
  HardDrive,
  PanelLeft,
  SlidersHorizontal,
  Sparkles,
  UserRound,
} from "lucide-react";
import { APP_NAME, APP_VERSION } from "../config/brand";
import { sections, type SettingsTab } from "../lib/navigation";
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
import { Toggle } from "./shared";
import "./settings-view.css";

const tabs = [
  { id: "profile", title: "Профиль", icon: UserRound },
  { id: "appearance", title: "Внешний вид и звуки", icon: SlidersHorizontal },
  { id: "storage", title: "Хранилище и копии", icon: HardDrive },
  { id: "models", title: "Модели AI", icon: Sparkles },
] as const;

export function rememberedSettingsTab(): SettingsTab {
  try {
    const value = localStorage.getItem("bandito.settings.tab");
    return tabs.find((item) => item.id === value)?.id ?? "appearance";
  } catch {
    return "appearance";
  }
}

const shortcuts = [
  ["Быстрый поиск", "⌘K"],
  ["Назад", "⌘["],
  ["Вперёд", "⌘]"],
  ["Показать или скрыть темы", "⌘\\"],
  ["Настройки", "⌘,"],
  ["Новая заметка или разговор", "⌘N"],
  ...sections.map((section, index) => [section.title, `⌘${index + 1}`]),
];

interface Assistant {
  id: "codex" | "claude" | "gemini" | "local";
  name: string;
  connected: boolean;
  available: boolean;
}

function TypingSoundSettings() {
  const [enabled, setEnabled] = useState(getTypingEnabled);
  const [style, setStyle] = useState(getTypingStyle);
  return (
    <>
      <div className="settings-option">
        <strong>Звук клавиш при печати</strong>
        <Toggle
          label="Звук клавиш при печати"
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
          label="Стиль звука клавиш"
          value={style}
          options={Object.entries(typingLabels).map(([value, label]) => ({ value, label }))}
          onChange={(value) => {
            const next = value as TypingStyle;
            setTypingStyle(next);
            setStyle(next);
          }}
        />
        <button type="button" className="pill" onClick={previewTyping}>
          Проверить звук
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
  const panel = useRef<HTMLElement>(null);
  const active = tabs.find((item) => item.id === tab)!;
  useEffect(() => {
    try {
      localStorage.setItem("bandito.settings.tab", tab);
    } catch {
      // Navigation still works when storage is unavailable.
    }
    if (panel.current) panel.current.scrollTop = 0;
  }, [tab]);

  return (
    <div className="settings-view">
      <h1>Настройки</h1>
      <div className="settings-layout">
        <nav aria-label="Разделы настроек" className="settings-nav">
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
          <div
            className="settings-version"
            style={{
              marginTop: "auto",
              padding: "12px 10px 4px",
              fontSize: 11,
              color: "var(--faint)",
              fontVariantNumeric: "tabular-nums",
            }}
          >
            {APP_NAME} · v{APP_VERSION}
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
              <div className="settings-card">
                <SoundPackSelector label="Звук нажатия" />
                <TypingSoundSettings />
                <div className="settings-option">
                  <div>
                    <strong>Сворачивать список тем</strong>
                    <small>
                      На широком экране темы можно снова открыть кнопкой{" "}
                      <PanelLeft size={12} />.
                    </small>
                  </div>
                  <Toggle
                    label="Сворачивать список тем"
                    checked={collapsed}
                    onChange={() => setCollapsed(!collapsed)}
                  />
                </div>
              </div>
              <div className="settings-card">
                <h3>Сочетания клавиш</h3>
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
          {tab === "storage" && storage}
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
                          ? "Проверяем…"
                          : discoveryStatus === "error"
                            ? "Статус недоступен"
                            : assistant.connected
                              ? "Подключён"
                              : assistant.available
                                ? "Доступен"
                                : "Не подключён"}
                      </span>
                    </div>
                  ),
              )}
              <div className="settings-chat-default">
                <h3>Помощник в чате</h3>
                <p>
                  Сейчас выбран «{activeAssistant}». Сменить его можно в
                  «Памяти». По умолчанию чат открывает первого подключённого
                  помощника. Если их нет, в чате работает локальный поиск.
                </p>
                <button className="pill" onClick={openLinks}>
                  Открыть связи <ArrowUpRight size={15} />
                </button>
              </div>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
