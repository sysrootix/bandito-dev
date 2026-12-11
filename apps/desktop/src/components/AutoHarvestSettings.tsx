import {
  requestHarvestNow,
  updateAutoHarvestSettings,
  useAutoHarvestSettings,
  type AgentMode,
  type HarvestInterval,
} from "../lib/autoHarvest";
import { SelectDropdown } from "./SelectDropdown";
import { Toggle } from "./shared";

const names = {
  auto: "Авто — где больше лимитов",
  codex: "Codex (ChatGPT)",
  claude: "Claude",
  gemini: "Gemini",
  local: "На устройстве",
};
const agentOptions = (["auto", "codex", "claude", "gemini"] as const).map(
  (value) => ({ value, label: names[value] }),
);
const intervals = [
  { value: "60", label: "Каждый час" },
  { value: "180", label: "Каждые 3 часа" },
  { value: "1440", label: "Раз в день" },
];
const toggleLabel = "Автоматически собирать память из новых чатов и Granola";

export function AutoHarvestSettings() {
  const settings = useAutoHarvestSettings();
  const running = settings.lastStatus === "running";
  const lastRun =
    settings.lastRunAt &&
    new Date(settings.lastRunAt).toLocaleString("ru-RU", {
      dateStyle: "short",
      timeStyle: "short",
    });
  return (
    <section className="settings-card" aria-label="Авто-пополнение памяти">
      <h3>Авто-пополнение памяти</h3>
      <div className="settings-option">
        <strong>{toggleLabel}</strong>
        <Toggle
          label={toggleLabel}
          checked={settings.enabled}
          onChange={() =>
            updateAutoHarvestSettings({ enabled: !settings.enabled })
          }
        />
      </div>
      <div className="settings-option">
        <strong>ИИ-агент</strong>
        <SelectDropdown
          label="ИИ-агент"
          options={agentOptions}
          value={settings.agentMode}
          onChange={(value) =>
            updateAutoHarvestSettings({ agentMode: value as AgentMode })
          }
        />
      </div>
      <div className="settings-option">
        <strong>Частота</strong>
        <SelectDropdown
          label="Частота"
          options={intervals}
          value={settings.interval}
          onChange={(value) =>
            updateAutoHarvestSettings({ interval: value as HarvestInterval })
          }
        />
      </div>
      <div className="settings-option">
        <div role="status">
          <small>
            {lastRun
              ? [
                  lastRun,
                  settings.lastAgentUsed && names[settings.lastAgentUsed],
                  "Добавлено записей: " + settings.lastAddedCount,
                ]
                  .filter(Boolean)
                  .join(" · ")
              : "Сбора ещё не было"}
          </small>
          {running && <small>Проверяем новые чаты и встречи…</small>}
          {settings.lastStatus === "error" && (
            <small>{settings.lastError}</small>
          )}
        </div>
        <button
          type="button"
          className="pill"
          disabled={running}
          onClick={requestHarvestNow}
        >
          Проверить сейчас
        </button>
      </div>
    </section>
  );
}
