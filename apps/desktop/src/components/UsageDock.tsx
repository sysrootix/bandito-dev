import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { ArrowRight, Copy, Gauge, RefreshCw } from "lucide-react";
import { BrandIcon } from "./BrandIcons";
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import {
  activeQuotaWindows,
  fetchQuotaDock,
  getQuotaCountdown,
  listenQuotaDock,
  usageAgents,
  type AgentUsageSummary,
  type QuotaSnapshot,
  type UsageAgent,
} from "../lib/usageData";
import "./usage-dock.css";

const percent = (value: number, locale: Locale) => {
  const formatted = Math.round(value).toLocaleString(formatLocaleTag(locale));
  return locale === "en" ? `${formatted}%` : `${formatted} %`;
};
const clamp = (value: number) => Math.max(0, Math.min(100, value));
const quotaTone = (remaining: number) =>
  remaining > 40 ? "good" : remaining >= 15 ? "warn" : "low";

export function formatQuotaWindowLabel(label: string, locale: Locale): string {
  if (locale !== "en") return label;
  const trimmed = label.trim();
  if (trimmed === "Неделя") return "Weekly";
  if (trimmed === "Сутки") return "Daily";
  if (trimmed === "Лимит" || trimmed === "Лимиты") return "Quota";
  const hours = trimmed.match(/^(\d+)\s*ч$/i);
  if (hours) return `${hours[1]}h`;
  const days = trimmed.match(/^(\d+)\s*д$/i);
  if (days) return `${days[1]}d`;
  const minutes = trimmed.match(/^(\d+)\s*мин$/i);
  if (minutes) return `${minutes[1]}m`;
  return label;
}

export function formatQuotaCountdown(
  quota: QuotaSnapshot,
  now: number,
  locale: Locale,
): string {
  if (locale !== "en") return getQuotaCountdown(quota, now);
  const reset = Date.parse(quota.resetsAtIso ?? "");
  if (!Number.isFinite(reset)) {
    const raw = quota.resetsInLabel || "";
    if (!raw) return "";
    if (raw === "Окно завершилось") return "Window reset";
    return raw
      .replace(/^Сброс через\s+/i, "Resets in ")
      .replace(/(\d+)\s*д\b/g, "$1d")
      .replace(/(\d+)\s*ч\b/g, "$1h")
      .replace(/(\d+)\s*мин\b/g, "$1m");
  }
  const minutes = Math.ceil((reset - now) / 60_000);
  if (minutes <= 0) return "Window reset";
  const hours = Math.floor(minutes / 60);
  if (hours >= 24)
    return `Resets in ${Math.floor(hours / 24)}d ${hours % 24}h`;
  if (hours > 0) return `Resets in ${hours}h ${minutes % 60}m`;
  return `Resets in ${minutes}m`;
}

const QUOTA_AUTH_HINTS: Record<
  UsageAgent,
  {
    textRu: string;
    textEn: string;
    command: string;
    subtextRu?: string;
    subtextEn?: string;
  }
> = {
  gemini: {
    textRu:
      "Сессия Antigravity / Gemini CLI не найдена или истекла. Откройте Терминал и выполните:",
    textEn:
      "Antigravity / Gemini CLI session not found or expired. Open Terminal and run:",
    command: "agy login",
    subtextRu:
      "Войдите в Google-аккаунт (или выполните gemini), затем нажмите «Обновить».",
    subtextEn:
      "Sign in to your Google account (or run gemini), then click Refresh.",
  },
  claude: {
    textRu:
      "Сессия Claude Code не найдена или токен истёк — обновите сессию командой:",
    textEn:
      "Claude Code session not found or token expired — refresh your session with:",
    command: "claude",
    subtextRu:
      "Запустите Claude Code в Терминале, затем нажмите «Обновить».",
    subtextEn:
      "Launch Claude Code in Terminal, then click Refresh.",
  },
  codex: {
    textRu: "Войдите в Codex CLI, чтобы видеть актуальные лимиты:",
    textEn: "Sign in to Codex CLI to view live limits:",
    command: "codex login",
  },
};

async function copyText(value: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(value);
    return true;
  } catch {
    try {
      const input = document.createElement("textarea");
      input.value = value;
      input.style.position = "fixed";
      input.style.opacity = "0";
      document.body.appendChild(input);
      input.select();
      const copied = document.execCommand("copy");
      document.body.removeChild(input);
      return copied;
    } catch {
      return false;
    }
  }
}

export function QuotaAuthHint({
  agentId,
  compact = false,
}: {
  agentId: UsageAgent;
  compact?: boolean;
}) {
  const { tr } = useI18n();
  const hint = QUOTA_AUTH_HINTS[agentId];
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    return () => {
      if (timer.current !== undefined) window.clearTimeout(timer.current);
    };
  }, []);

  async function handleCopy(event: React.MouseEvent<HTMLButtonElement>) {
    event.stopPropagation();
    const ok = await copyText(hint.command);
    if (!ok) return;
    setCopied(true);
    if (timer.current !== undefined) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1800);
  }

  return (
    <div
      className={`quota-auth-hint${compact ? " quota-auth-hint--compact" : ""}`}
    >
      <p className="quota-auth-hint-text">{tr(hint.textRu, hint.textEn)}</p>
      <button
        type="button"
        className={`quota-cmd-pill${copied ? " is-copied" : ""}`}
        onClick={handleCopy}
        aria-label={tr(
          `Скопировать команду ${hint.command}`,
          `Copy command ${hint.command}`,
        )}
        title={
          copied
            ? tr("Скопировано", "Copied")
            : tr(`Скопировать «${hint.command}»`, `Copy "${hint.command}"`)
        }
      >
        <code className="quota-cmd-code">{hint.command}</code>
        <span className="quota-cmd-action">
          {copied ? (
            <span>{tr("Скопировано ✓", "Copied ✓")}</span>
          ) : (
            <Copy size={12} aria-hidden="true" />
          )}
        </span>
      </button>
      {hint.subtextRu && hint.subtextEn && (
        <p className="quota-auth-hint-sub">
          {tr(hint.subtextRu, hint.subtextEn)}
        </p>
      )}
    </div>
  );
}

function reading(
  agent: AgentUsageSummary | undefined,
  loading: boolean,
  refreshing: boolean,
  now: number,
  locale: Locale,
  tr: (ru: string, en: string) => string,
) {
  const [quota, additional] = activeQuotaWindows(agent, now);
  if (quota) {
    const remaining = clamp(quota.remainingPercent);
    const pct = percent(remaining, locale);
    return {
      value: remaining,
      tone: quotaTone(remaining),
      label: formatQuotaWindowLabel(quota.windowLabel, locale),
      detail: tr(`Осталось ${pct}`, `${pct} remaining`),
      reset: formatQuotaCountdown(quota, now, locale),
      additional,
      pending: false,
    };
  }
  const pending = loading || refreshing || Boolean(agent?.pending);
  return {
    value: null,
    tone: "neutral",
    label: tr("Лимиты", "Quotas"),
    detail: pending ? tr("Проверяем лимиты…", "Checking limits…") : "",
    reset: "",
    additional: undefined,
    pending,
  };
}

export function useDockSnapshot() {
  const [agents, setAgents] = useState<AgentUsageSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const revision = useRef(0);
  const fetching = useRef(false);
  const active = useRef(true);

  const receive = useCallback((snapshot: AgentUsageSummary[]) => {
    revision.current++;
    setAgents(snapshot);
    setLoading(false);
  }, []);

  const refresh = useCallback(async () => {
    if (fetching.current || !active.current) return;
    const before = revision.current;
    fetching.current = true;
    setRefreshing(true);
    try {
      const snapshot = await fetchQuotaDock();
      if (active.current && before === revision.current) receive(snapshot);
    } catch {
      if (active.current) setLoading(false);
    } finally {
      fetching.current = false;
      if (active.current) setRefreshing(false);
    }
  }, [receive]);

  useEffect(() => {
    active.current = true;
    let unlisten: (() => void) | undefined;
    let timer: number | undefined;
    async function poll() {
      await refresh();
      // Start the next poll after the backend has filled its 60-second cache.
      if (active.current) timer = window.setTimeout(poll, 60_000);
    }
    async function start() {
      try {
        unlisten = await listenQuotaDock((snapshot) => {
          if (active.current) receive(snapshot);
        });
      } catch {
        // Polling also works if native event delivery is unavailable.
      }
      if (!active.current) {
        unlisten?.();
        return;
      }
      void poll();
      window.addEventListener("focus", refresh);
    }
    void start();
    return () => {
      active.current = false;
      unlisten?.();
      window.clearTimeout(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [receive, refresh]);
  return { agents, loading, refreshing, receive, refresh };
}

export function UsageDock({
  onOpen,
  agents,
  loading,
  refreshing = false,
  refresh,
  connected = [],
  antigravityConnected = false,
}: {
  onOpen: (agentId: string) => void;
  agents: AgentUsageSummary[];
  loading: boolean;
  refreshing?: boolean;
  refresh?: () => void | Promise<void>;
  connected?: UsageAgent[];
  antigravityConnected?: boolean;
}) {
  const { tr, locale } = useI18n();
  const [hoveredAgentId, setHoveredAgentId] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now);
  const [focusedAgentId, setFocusedAgentId] = useState<string | null>(null);
  const panelId = useId();
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  const rows = usageAgents.flatMap(({ id, name, brand }) => {
    const agent = agents.find((item) => item.id === id);
    if (!agent && !connected.includes(id)) return [];
    const showAntigravity = id === "gemini" && antigravityConnected;
    return [
      {
        id,
        name: showAntigravity
          ? "Antigravity (Gemini)"
          : agent?.name || name,
        brand: showAntigravity ? ("antigravity" as const) : agent?.brand || brand,
        ...reading(agent, loading, refreshing, now, locale, tr),
      },
    ];
  });
  const activeId = hoveredAgentId ?? focusedAgentId;
  if (!rows.length) return null;
  function navigate(agentId: string) {
    setHoveredAgentId(null);
    setFocusedAgentId(null);
    onOpen(agentId);
  }
  return (
    <div
      className="usage-dock"
      onMouseLeave={() => setHoveredAgentId(null)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget))
          setFocusedAgentId(null);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !activeId) return;
        event.stopPropagation();
        const ring = event.currentTarget.querySelector<HTMLButtonElement>(
          ".usage-dock-ring[aria-expanded=true]",
        );
        ring?.focus();
        setHoveredAgentId(null);
        setFocusedAgentId(null);
      }}
    >
      <div className="usage-dock-stack">
        {rows.map((row) => (
          <div
            key={row.id}
            className="usage-dock-item"
            onFocus={() => {
              setHoveredAgentId(null);
              setFocusedAgentId(row.id);
            }}
          >
            <button
              type="button"
              className={`usage-dock-ring ud-${row.tone}`}
              aria-label={tr(
                `Использование · ${row.name}`,
                `Usage · ${row.name}`,
              )}
              aria-expanded={row.id === activeId}
              aria-controls={row.id === activeId ? panelId : undefined}
              onMouseEnter={() => setHoveredAgentId(row.id)}
              onClick={() => navigate(row.id)}
            >
              <svg
                viewBox="0 0 34 34"
                aria-hidden="true"
                className="usage-dock-arc"
              >
                <circle
                  className="usage-dock-track"
                  cx="17"
                  cy="17"
                  r="15.25"
                />
                {row.value !== null && row.value > 0 && (
                  <circle
                    pathLength="100"
                    cx="17"
                    cy="17"
                    r="15.25"
                    strokeDasharray={`${row.value} 100`}
                    transform="rotate(-90 17 17)"
                  />
                )}
              </svg>
              <BrandIcon id={row.brand} size={17} />
            </button>
            {activeId === row.id && (
              <section
                className="usage-dock-panel"
                aria-labelledby={panelId + "-heading"}
                id={panelId}
              >
                <h2 id={panelId + "-heading"}>
                  <Gauge size={16} />
                  {tr("Использование", "Usage")}
                </h2>
                <div className={`usage-dock-agent ud-${row.tone}`}>
                  <div className="usage-dock-agent-title">
                    <BrandIcon id={row.brand} size={15} />
                    <strong>{row.name}</strong>
                  </div>
                  {row.value !== null ? (
                    <>
                      <span className="usage-dock-window">{row.label}</span>
                      <div className="usage-dock-meter" aria-hidden="true">
                        <i
                          style={
                            { "--fill": clamp(row.value) + "%" } as CSSProperties
                          }
                        />
                      </div>
                      <div className="usage-dock-detail">{row.detail}</div>
                      {row.reset && (
                        <div className="usage-dock-reset">{row.reset}</div>
                      )}
                      {row.additional &&
                        (() => {
                          const extraRemaining = clamp(
                            row.additional.remainingPercent,
                          );
                          const extraReset = formatQuotaCountdown(
                            row.additional,
                            now,
                            locale,
                          );
                          const extraPct = percent(extraRemaining, locale);
                          return (
                            <div
                              className={`usage-dock-agent ud-${quotaTone(extraRemaining)}`}
                              style={{ marginTop: 10 }}
                            >
                              <span className="usage-dock-window">
                                {formatQuotaWindowLabel(
                                  row.additional.windowLabel,
                                  locale,
                                )}
                              </span>
                              <div
                                className="usage-dock-meter"
                                aria-hidden="true"
                              >
                                <i
                                  style={
                                    {
                                      "--fill": extraRemaining + "%",
                                    } as CSSProperties
                                  }
                                />
                              </div>
                              <div className="usage-dock-detail">
                                {tr(
                                  `Осталось ${extraPct}`,
                                  `${extraPct} remaining`,
                                )}
                              </div>
                              {extraReset && (
                                <div className="usage-dock-reset">
                                  {extraReset}
                                </div>
                              )}
                            </div>
                          );
                        })()}
                    </>
                  ) : row.pending ? (
                    <div className="usage-dock-loading" role="status">
                      <RefreshCw
                        size={13}
                        className="ud-spin"
                        aria-hidden="true"
                      />
                      <span>{row.detail}</span>
                    </div>
                  ) : (
                    <QuotaAuthHint agentId={row.id} compact />
                  )}
                </div>
                <div className="usage-dock-footer">
                  <button
                    type="button"
                    className="usage-dock-link"
                    onClick={() => navigate(row.id)}
                  >
                    <span>
                      {tr(`Подробнее о ${row.name}`, `More about ${row.name}`)}
                    </span>
                    <ArrowRight size={13} />
                  </button>
                  {refresh && (
                    <button
                      type="button"
                      className="usage-dock-refresh"
                      onClick={() => void refresh()}
                      disabled={refreshing}
                      aria-label={tr("Обновить лимиты", "Refresh quotas")}
                      title={tr("Обновить лимиты", "Refresh quotas")}
                    >
                      <RefreshCw
                        size={12}
                        className={refreshing ? "ud-spin" : undefined}
                      />
                      <span>{tr("Обновить", "Refresh")}</span>
                    </button>
                  )}
                </div>
              </section>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
