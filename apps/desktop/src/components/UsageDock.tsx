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
import {
  activeQuotaWindows,
  fetchQuotaDock,
  getQuotaCountdown,
  listenQuotaDock,
  usageAgents,
  type AgentUsageSummary,
  type UsageAgent,
} from "../lib/usageData";
import "./usage-dock.css";

const percent = (value: number) =>
  Math.round(value).toLocaleString("ru-RU") + " %";
const clamp = (value: number) => Math.max(0, Math.min(100, value));
const quotaTone = (remaining: number) =>
  remaining > 40 ? "good" : remaining >= 15 ? "warn" : "low";

const QUOTA_AUTH_HINTS: Record<
  UsageAgent,
  { text: string; command: string; subtext?: string }
> = {
  gemini: {
    text: "Сессия Antigravity / Gemini CLI не найдена или истекла. Откройте Терминал и выполните:",
    command: "agy login",
    subtext: "Войдите в Google-аккаунт (или выполните gemini), затем нажмите «Обновить».",
  },
  claude: {
    text: "Войдите в Claude Code, чтобы видеть 5-часовые и недельные лимиты:",
    command: "claude",
  },
  codex: {
    text: "Войдите в Codex CLI, чтобы видеть актуальные лимиты:",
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
      <p className="quota-auth-hint-text">{hint.text}</p>
      <button
        type="button"
        className={`quota-cmd-pill${copied ? " is-copied" : ""}`}
        onClick={handleCopy}
        aria-label={`Скопировать команду ${hint.command}`}
        title={copied ? "Скопировано" : `Скопировать «${hint.command}»`}
      >
        <code className="quota-cmd-code">{hint.command}</code>
        <span className="quota-cmd-action">
          {copied ? (
            <span>Скопировано ✓</span>
          ) : (
            <Copy size={12} aria-hidden="true" />
          )}
        </span>
      </button>
      {hint.subtext && <p className="quota-auth-hint-sub">{hint.subtext}</p>}
    </div>
  );
}

function reading(
  agent: AgentUsageSummary | undefined,
  loading: boolean,
  now: number,
) {
  const [quota, additional] = activeQuotaWindows(agent, now);
  if (quota) {
    const remaining = clamp(quota.remainingPercent);
    return {
      value: remaining,
      tone: quotaTone(remaining),
      label: quota.windowLabel,
      detail: `Осталось ${percent(remaining)}`,
      reset: getQuotaCountdown(quota, now),
      additional,
      pending: false,
    };
  }
  const pending = (!agent && loading) || Boolean(agent?.pending);
  return {
    value: null,
    tone: "neutral",
    label: "Лимиты",
    detail: pending ? "Загрузка лимитов…" : "",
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
}: {
  onOpen: (agentId: string) => void;
  agents: AgentUsageSummary[];
  loading: boolean;
  refreshing?: boolean;
  refresh?: () => void | Promise<void>;
  connected?: UsageAgent[];
}) {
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
    return [
      {
        id,
        name: agent?.name || name,
        brand: agent?.brand || brand,
        ...reading(agent, loading, now),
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
              aria-label={`Использование · ${row.name}`}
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
                  Использование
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
                          const extraReset = getQuotaCountdown(
                            row.additional,
                            now,
                          );
                          return (
                            <div
                              className={`usage-dock-agent ud-${quotaTone(extraRemaining)}`}
                              style={{ marginTop: 10 }}
                            >
                              <span className="usage-dock-window">
                                {row.additional.windowLabel}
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
                                Осталось {percent(extraRemaining)}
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
                    <>
                      <span className="usage-dock-window">{row.label}</span>
                      <div className="usage-dock-detail">{row.detail}</div>
                    </>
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
                    <span>Подробнее о {row.name}</span>
                    <ArrowRight size={13} />
                  </button>
                  {refresh && (
                    <button
                      type="button"
                      className="usage-dock-refresh"
                      onClick={() => void refresh()}
                      disabled={refreshing}
                      aria-label="Обновить лимиты"
                      title="Обновить лимиты"
                    >
                      <RefreshCw
                        size={12}
                        className={refreshing ? "ud-spin" : undefined}
                      />
                      <span>Обновить</span>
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
