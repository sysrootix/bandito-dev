import { useEffect, useId, useState, type CSSProperties } from "react";
import { ArrowRight, Gauge } from "lucide-react";
import { BrandIcon } from "./BrandIcons";
import {
  fetchQuotaDock,
  getQuotaCountdown,
  listenQuotaDock,
  useUsagePlans,
  type AgentUsageSummary,
  type UsageAgent,
} from "../lib/usageData";
import "./usage-dock.css";

const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 2,
  minimumFractionDigits: 0,
});
const percent = (value: number) =>
  Math.round(value).toLocaleString("ru-RU") + " %";
const clamp = (value: number) => Math.max(0, Math.min(100, value));

function reading(
  agent: AgentUsageSummary | undefined,
  plan: number | undefined,
  loading: boolean,
  now: number,
) {
  if (!agent || (agent.pending && !agent.quota))
    return {
      value: null,
      tone: "neutral",
      label: "За 30 дней",
      detail: loading || agent?.pending ? "Загрузка статистики…" : "Нет данных",
      reset: "",
    };
  const quota = agent.quota;
  if (quota && !(Date.parse(quota.resetsAtIso ?? "") <= now)) {
    const remaining = clamp(quota.remainingPercent);
    return {
      value: remaining,
      tone: remaining > 40 ? "good" : remaining >= 15 ? "warn" : "low",
      label: quota.windowLabel,
      detail: `Осталось ${percent(remaining)}`,
      reset: getQuotaCountdown(quota, now),
    };
  }
  if (plan && plan > 0) {
    const utilization = (100 * agent.costUsd) / plan;
    return {
      value: clamp(utilization),
      tone: agent.id === "claude" ? "terra" : "spend",
      label: "За 30 дней · по ценам API",
      detail: `${money.format(agent.costUsd)} / ${money.format(plan)}`,
      reset: `${percent(utilization)} от цены подписки`,
    };
  }
  return {
    value: null,
    tone: "neutral",
    label: "За 30 дней · по ценам API",
    detail: money.format(agent.costUsd),
    reset: "",
  };
}

export function useDockSnapshot() {
  const [agents, setAgents] = useState<AgentUsageSummary[]>([]);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let active = true;
    let fetching = false;
    let revision = 0;
    let unlisten: (() => void) | undefined;
    let interval: number | undefined;
    function receive(snapshot: AgentUsageSummary[]) {
      if (!active) return;
      revision++;
      setAgents(snapshot);
      setLoading(false);
    }
    async function refresh() {
      if (fetching || !active) return;
      const before = revision;
      fetching = true;
      try {
        const snapshot = await fetchQuotaDock();
        if (before === revision) receive(snapshot);
      } catch {
        if (active) setLoading(false);
      } finally {
        fetching = false;
      }
    }
    async function start() {
      try {
        unlisten = await listenQuotaDock(receive);
      } catch {
        // Polling also works if native event delivery is unavailable.
      }
      if (!active) {
        unlisten?.();
        return;
      }
      void refresh();
      window.addEventListener("focus", refresh);
      interval = window.setInterval(refresh, 60_000);
    }
    void start();
    return () => {
      active = false;
      unlisten?.();
      window.clearInterval(interval);
      window.removeEventListener("focus", refresh);
    };
  }, []);
  return { agents, loading };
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
  const plans = useUsagePlans();
  const [hoveredAgentId, setHoveredAgentId] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now);
  const [focusedAgentId, setFocusedAgentId] = useState<string | null>(null);
  const panelId = useId();
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  const ids = new Set([...agents.map((agent) => agent.id), ...connected]);
  const rows = Array.from(ids, (id) => {
    const agent = agents.find((item) => item.id === id);
    return {
      id,
      name:
        id === "codex"
          ? "Codex"
          : agent?.name || (id === "claude" ? "Claude" : id),
      brand: agent?.brand ?? (id === "claude" ? "claude" : "codex"),
      ...reading(
        agent,
        id === "codex" || id === "claude" ? plans[id] : undefined,
        loading,
        now,
      ),
    };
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
                  <div className="usage-dock-meter" aria-hidden="true">
                    {row.value !== null && (
                      <i
                        style={
                          { "--fill": clamp(row.value) + "%" } as CSSProperties
                        }
                      />
                    )}
                  </div>
                  <div className="usage-dock-detail">{row.detail}</div>
                  {row.reset && (
                    <div className="usage-dock-reset">{row.reset}</div>
                  )}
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
