import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { ArrowRight, Gauge } from "lucide-react";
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
    };
  }
  const detail =
    (!agent && loading) || agent?.pending
      ? "Загрузка лимитов…"
      : "Лимиты недоступны · войдите в CLI";
  return {
    value: null,
    tone: "neutral",
    label: "Лимиты",
    detail,
    reset: "",
    additional: undefined,
  };
}

export function useDockSnapshot() {
  const [agents, setAgents] = useState<AgentUsageSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const revision = useRef(0);
  const receive = useCallback((snapshot: AgentUsageSummary[]) => {
    revision.current++;
    setAgents(snapshot);
    setLoading(false);
  }, []);
  useEffect(() => {
    let active = true;
    let fetching = false;
    let unlisten: (() => void) | undefined;
    let timer: number | undefined;
    async function refresh() {
      if (fetching || !active) return;
      const before = revision.current;
      fetching = true;
      try {
        const snapshot = await fetchQuotaDock();
        if (active && before === revision.current) receive(snapshot);
      } catch {
        if (active) setLoading(false);
      } finally {
        fetching = false;
      }
    }
    async function poll() {
      await refresh();
      // Start the next poll after the backend has filled its 60-second cache.
      if (active) timer = window.setTimeout(poll, 60_000);
    }
    async function start() {
      try {
        unlisten = await listenQuotaDock((snapshot) => {
          if (active) receive(snapshot);
        });
      } catch {
        // Polling also works if native event delivery is unavailable.
      }
      if (!active) {
        unlisten?.();
        return;
      }
      void poll();
      window.addEventListener("focus", refresh);
    }
    void start();
    return () => {
      active = false;
      unlisten?.();
      window.clearTimeout(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [receive]);
  return { agents, loading, receive };
}

export function UsageDock({
  onOpen,
  agents,
  loading,
  connected = [],
}: {
  onOpen: (agentId: string) => void;
  agents: AgentUsageSummary[];
  loading: boolean;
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
                  <span className="usage-dock-window">{row.label}</span>
                  {row.value !== null && (
                    <div className="usage-dock-meter" aria-hidden="true">
                      <i
                        style={
                          { "--fill": clamp(row.value) + "%" } as CSSProperties
                        }
                      />
                    </div>
                  )}
                  <div className="usage-dock-detail">{row.detail}</div>
                  {row.reset && (
                    <div className="usage-dock-reset">{row.reset}</div>
                  )}
                  {row.additional && (() => {
                    const extraRemaining = clamp(row.additional.remainingPercent);
                    const extraReset = getQuotaCountdown(row.additional, now);
                    return (
                      <div
                        className={`usage-dock-agent ud-${quotaTone(extraRemaining)}`}
                        style={{ marginTop: 10 }}
                      >
                        <span className="usage-dock-window">
                          {row.additional.windowLabel}
                        </span>
                        <div className="usage-dock-meter" aria-hidden="true">
                          <i
                            style={
                              { "--fill": extraRemaining + "%" } as CSSProperties
                            }
                          />
                        </div>
                        <div className="usage-dock-detail">
                          Осталось {percent(extraRemaining)}
                        </div>
                        {extraReset && (
                          <div className="usage-dock-reset">{extraReset}</div>
                        )}
                      </div>
                    );
                  })()}
                </div>
                <button
                  type="button"
                  className="usage-dock-link"
                  onClick={() => navigate(row.id)}
                >
                  Подробнее о {row.name} <ArrowRight size={14} />
                </button>
              </section>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
