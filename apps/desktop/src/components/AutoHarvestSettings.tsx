import {
  requestHarvestNow,
  updateAutoHarvestSettings,
  useAutoHarvestSettings,
  type AgentMode,
  type HarvestInterval,
} from "../lib/autoHarvest";
import { formatLocaleTag, useI18n } from "../lib/i18n";
import { SelectDropdown } from "./SelectDropdown";
import { Toggle } from "./shared";

export function AutoHarvestSettings() {
  const { tr, locale } = useI18n();
  const settings = useAutoHarvestSettings();
  const running = settings.lastStatus === "running";
  const names = {
    auto: tr("Авто — где больше лимитов", "Auto — highest remaining quota"),
    codex: "Codex (ChatGPT)",
    claude: "Claude",
    gemini: "Gemini",
    local: tr("На устройстве", "On device"),
  };
  const agentOptions = (["auto", "codex", "claude", "gemini"] as const).map(
    (value) => ({ value, label: names[value] }),
  );
  const intervals = [
    { value: "60", label: tr("Каждый час", "Every hour") },
    { value: "180", label: tr("Каждые 3 часа", "Every 3 hours") },
    { value: "1440", label: tr("Раз в день", "Once a day") },
  ];
  const toggleLabel = tr(
    "Автоматически собирать память из новых чатов и Granola",
    "Automatically harvest memory from new chats and Granola",
  );
  const lastRun =
    settings.lastRunAt &&
    new Date(settings.lastRunAt).toLocaleString(formatLocaleTag(locale), {
      dateStyle: "short",
      timeStyle: "short",
    });
  const heading = tr("Авто-пополнение памяти", "Auto-harvest memory");
  const agentLabel = tr("ИИ-агент", "AI agent");
  const intervalLabel = tr("Частота", "Frequency");
  return (
    <section className="settings-card" aria-label={heading}>
      <h3>{heading}</h3>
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
        <strong>{agentLabel}</strong>
        <SelectDropdown
          label={agentLabel}
          options={agentOptions}
          value={settings.agentMode}
          onChange={(value) =>
            updateAutoHarvestSettings({ agentMode: value as AgentMode })
          }
        />
      </div>
      <div className="settings-option">
        <strong>{intervalLabel}</strong>
        <SelectDropdown
          label={intervalLabel}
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
                  tr("Добавлено записей: ", "Notes added: ") +
                    settings.lastAddedCount,
                ]
                  .filter(Boolean)
                  .join(" · ")
              : tr("Сбора ещё не было", "No harvest runs yet")}
          </small>
          {running && (
            <small>
              {tr(
                "Проверяем новые чаты и встречи…",
                "Checking new chats and meetings…",
              )}
            </small>
          )}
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
          {tr("Проверить сейчас", "Check now")}
        </button>
      </div>
    </section>
  );
}
