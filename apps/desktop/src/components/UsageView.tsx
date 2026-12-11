import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  BarChart3,
  CalendarDays,
  ChevronDown,
  CreditCard,
  Info,
  Layers,
  RefreshCw,
} from "lucide-react";
import {
  activeQuotaWindows,
  getQuotaCountdown,
  fetchUsageReport,
  hasUsageEstimate,
  setUsagePlan,
  USAGE_PLAN_OPTIONS,
  usageAgents as agents,
  usageDollars,
  useUsagePlans,
  type AgentUsageSummary,
  type UsageDays,
  type UsagePlans,
  type UsageReport,
} from "../lib/usageData";
import { BrandIcon } from "./BrandIcons";
import { SelectDropdown } from "./SelectDropdown";
import { QuotaAuthHint } from "./UsageDock";
import "./usage.css";

type Metric = "cost" | "tokens";
type Group = "model" | "agent" | "day";
type Daily = UsageReport["daily"][number];
const periods: { days: UsageDays; label: string }[] = [
  { days: 7, label: "7 дней" },
  { days: 30, label: "30 дней" },
  { days: null, label: "Всё время" },
];
const decimal = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 1 });
const integer = new Intl.NumberFormat("ru-RU");
const compact = new Intl.NumberFormat("ru-RU", {
  notation: "compact",
  maximumFractionDigits: 2,
});
const axisValue = new Intl.NumberFormat("ru-RU", {
  maximumSignificantDigits: 4,
});
const currency = new Intl.NumberFormat("ru-RU", {
  style: "currency",
  currency: "USD",
  currencyDisplay: "narrowSymbol",
});
const shortDate = new Intl.DateTimeFormat("ru-RU", {
  day: "numeric",
  month: "short",
});
const date = new Intl.DateTimeFormat("ru-RU", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
});
const dateTime = new Intl.DateTimeFormat("ru-RU", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});
const plural = new Intl.PluralRules("ru");
const cost = (n: number) =>
  n > 0 && n < 0.005 ? "< 0,01 $" : currency.format(n);
const percent = (n: number) => decimal.format(n) + " %";
const tokens = (n: number) =>
  n < 1000 ? integer.format(n) : compact.format(n);
function dayDate(value: string) {
  return new Date(value.length === 10 ? value + "T12:00:00" : value);
}
function sessionCount(value: number) {
  const form = plural.select(value);
  return (
    integer.format(value) +
    " " +
    (form === "one" ? "сессия" : form === "few" ? "сессии" : "сессий")
  );
}

function subscriptionPayback(amount: number | undefined, price: number) {
  if (!hasUsageEstimate(amount))
    return "Пока нет оценки для сравнения с подпиской";
  if (amount < price)
    return `До окупаемости подписки — ещё ${usageDollars(price - amount)}`;
  const ratio = Number((amount / price).toFixed(1));
  return ratio === 1
    ? "По вашей подписке — уже окупилась"
    : `По вашей подписке — уже окупилась в ${ratio}×`;
}

function Plans({
  report,
  plans,
}: {
  report: UsageReport | null;
  plans: UsagePlans;
}) {
  return (
    <details className="usage-plans usage-panel">
      <summary>
        <span>
          <CreditCard size={17} />
          Ваши планы
        </span>
        <ChevronDown size={15} />
      </summary>
      <div className="usage-plan-list">
        {agents.map((a) => {
          const price = plans[a.id];
          const amount = report?.monthlyAgents.find(
            (item) => item.id === a.id,
          )?.costUsd;
          return (
            <div className="usage-plan-row" key={a.id} data-agent={a.id}>
              <div className="usage-plan-head">
                <BrandIcon id={a.brand} size={18} />
                <b>{a.name}</b>
              </div>
              <SelectDropdown
                label={"План " + a.name}
                value={price === undefined ? "" : String(price)}
                placeholder="Выберите план"
                options={[
                  { value: "", label: "План не выбран" },
                  ...USAGE_PLAN_OPTIONS[a.id].map((plan) => ({
                    value: String(plan.price),
                    label: plan.price
                      ? plan.label +
                        " · " +
                        integer.format(plan.price) +
                        " $/мес."
                      : "API по факту",
                  })),
                ]}
                onChange={(value) =>
                  setUsagePlan(a.id, value === "" ? null : Number(value))
                }
              />
              <div className="usage-plan-estimate">
                <span>Эквивалент API за 30 дней</span>
                <strong>
                  {hasUsageEstimate(amount) ? usageDollars(amount) : "—"}
                </strong>
                {report && price !== undefined && price > 0 && (
                  <>
                    {hasUsageEstimate(amount) && (
                      <progress
                        aria-label={
                          "Стоимость работы по API относительно цены подписки " +
                          a.name
                        }
                        value={Math.min(amount, price)}
                        max={price}
                      />
                    )}
                    <small>{subscriptionPayback(amount, price)}</small>
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </details>
  );
}

function UsageHero({
  report,
  metric,
  days,
  plans,
}: {
  report: UsageReport;
  metric: Metric;
  days: UsageDays;
  plans: UsagePlans;
}) {
  const rows = report.agents.map((row) => {
    const known = agents.find((a) => a.id === row.id);
    const price = known && plans[known.id];
    const monthlyCost = report.monthlyAgents.find(
      (a) => a.id === row.id,
    )?.costUsd;
    const payback =
      price && price > 0 ? subscriptionPayback(monthlyCost, price) : undefined;
    const month =
      days === 30 || !hasUsageEstimate(monthlyCost)
        ? "За 30 дней"
        : `За 30 дней · ${usageDollars(monthlyCost)} по API`;
    return { ...row, payback, month };
  });
  const singlePlan = rows.length === 1 && rows[0].payback ? rows[0] : undefined;
  const hasEstimate = hasUsageEstimate(report.totalCostUsd);
  return (
    <div className="usage-hero">
      <div className="usage-hero-total">
        <span className="usage-caption">
          {metric === "cost"
            ? singlePlan
              ? "Окупаемость подписки · эквивалент API"
              : "Эквивалент API"
            : "Токены без чтения из кэша"}
        </span>
        <strong
          title={
            metric === "tokens"
              ? integer.format(report.tokensNoCacheRead)
              : undefined
          }
        >
          {metric === "cost"
            ? hasEstimate
              ? usageDollars(report.totalCostUsd)
              : "—"
            : tokens(report.tokensNoCacheRead)}
          {metric === "cost" && (
            <small>
              {hasEstimate ? " по тарифам API" : " Пока нет оценки по API"}
            </small>
          )}
        </strong>
        {metric === "cost" && singlePlan && (
          <div className="usage-payback">
            <small>{singlePlan.month}</small>
            {singlePlan.payback}
          </div>
        )}
        <span className="usage-cache">
          <i />
          {sessionCount(report.sessionCount)} · {percent(report.cacheHitRate)}{" "}
          попаданий в кэш
        </span>
      </div>
      <div className="usage-agent-breakdown">
        {metric === "cost" &&
          !singlePlan &&
          rows.some((row) => row.payback) && (
            <div className="usage-caption">
              Окупаемость подписки · эквивалент API
            </div>
          )}
        {rows.map((a) => (
          <div key={a.id} className="usage-agent-line" data-agent={a.id}>
            <span className="usage-emblem">
              <BrandIcon id={a.brand} size={19} />
            </span>
            <div>
              <b>
                <i className="usage-dot" />
                {a.name}
              </b>
              <small>{tokens(a.tokensNoCacheRead)} токенов</small>
              {metric === "cost" && !singlePlan && a.payback && (
                <div className="usage-payback">
                  <small>{a.month}</small>
                  {a.payback}
                </div>
              )}
            </div>
            <strong>
              {hasUsageEstimate(a.costUsd) ? usageDollars(a.costUsd) : "—"}
            </strong>
          </div>
        ))}
      </div>
    </div>
  );
}

function Chart({
  daily,
  metric,
  rows,
}: {
  daily: Daily[];
  metric: Metric;
  rows: { id: string; name: string }[];
}) {
  const [active, setActive] = useState<number | null>(null);
  const element = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(700);
  useLayoutEffect(() => {
    if (!element.current) return;
    const observer = new ResizeObserver(([entry]) =>
      setWidth(entry.contentRect.width),
    );
    observer.observe(element.current);
    return () => observer.disconnect();
  }, []);
  const selected = active === null ? undefined : daily[active];
  const value = (day: Daily, id: string) =>
    (metric === "cost" ? day.byAgent[id] : day.tokensByAgent[id]) ?? 0;
  const high = daily.reduce(
    (max, day) =>
      Math.max(
        max,
        rows.reduce((sum, a) => sum + value(day, a.id), 0),
      ),
    0,
  );
  const scale = 10 ** Math.floor(Math.log10(high || 1));
  const maxY = Math.ceil((high || 1) / scale) * scale;
  const left = 67,
    right = 12,
    top = 14,
    bottom = 151,
    height = 182;
  // ISO date-only values are UTC midnights, so these day offsets also span DST changes.
  const firstDate = daily.length ? Date.parse(daily[0].date) : 0;
  const offset = (day: Daily) =>
    Math.round((Date.parse(day.date) - firstDate) / 86_400_000);
  const lastOffset = daily.length ? offset(daily[daily.length - 1]) : 0;
  const step = Math.max(1, width - left - right) / (lastOffset + 1);
  const bar = Math.min(51, step * 0.68);
  const center = (day: Daily) => left + (offset(day) + 0.5) * step;
  const selectedX = selected ? center(selected) : left;
  const indexLabels = new Set<number>();
  let lastLabelX = -Infinity;
  daily.forEach((day, i) => {
    const x = center(day);
    if (
      i === daily.length - 1 ||
      (x - lastLabelX >= 61 && width - right - x >= 55)
    ) {
      indexLabels.add(i);
      lastLabelX = x;
    }
  });
  return (
    <section className="usage-section usage-chart-card">
      <div className="usage-section-head">
        <h2>
          {metric === "cost" ? "Эквивалент API по дням" : "Токены по дням"}
        </h2>
        <div className="usage-legend">
          {rows.map((a) => (
            <span data-agent={a.id} key={a.id}>
              <i className="usage-dot" />
              {a.id === "codex" ? "Codex" : a.name}
            </span>
          ))}
        </div>
      </div>
      <div className="usage-chart" ref={element}>
        <svg
          viewBox={`0 0 ${width} ${height}`}
          aria-label={
            metric === "cost"
              ? "Эквивалент API по дням, доллары США"
              : "Токены по дням"
          }
          role="img"
          tabIndex={daily.length ? 0 : undefined}
          onFocus={() => setActive((current) => current ?? daily.length - 1)}
          onBlur={() => setActive(null)}
          onPointerLeave={() => setActive(null)}
          onKeyDown={(e) => {
            if (e.key === "Escape") setActive(null);
            if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key))
              return;
            e.preventDefault();
            if (e.key === "Home") setActive(0);
            else if (e.key === "End") setActive(daily.length - 1);
            else
              setActive(
                Math.max(
                  0,
                  Math.min(
                    daily.length - 1,
                    (active ?? 0) + (e.key === "ArrowRight" ? 1 : -1),
                  ),
                ),
              );
          }}
        >
          {[0, 0.25, 0.5, 0.75, 1].map((f) => {
            const y = bottom - f * (bottom - top);
            const tick = maxY * f;
            return (
              <g key={f}>
                <line
                  x1={left}
                  x2={width - right}
                  y1={y}
                  y2={y}
                  className="usage-gridline"
                />
                <text x={left - 10} y={y + 4} textAnchor="end">
                  {metric === "cost"
                    ? maxY >= 1000
                      ? compact.format(tick) + " $"
                      : axisValue.format(tick) + " $"
                    : compact.format(tick)}
                </text>
              </g>
            );
          })}
          {daily.map((day, index) => {
            const x = center(day);
            let y = bottom;
            return (
              <g
                key={day.date}
                onPointerMove={() => setActive(index)}
                onPointerDown={() => setActive(index)}
              >
                {active === index && (
                  <rect
                    x={x - step / 2}
                    width={step}
                    y={top - 5}
                    height={bottom - top + 5}
                    className="usage-selected-day"
                  />
                )}
                {rows.map((a) => {
                  const size = (value(day, a.id) / maxY) * (bottom - top);
                  y -= size;
                  return (
                    <rect
                      key={a.id}
                      x={x - bar / 2}
                      y={y}
                      width={bar}
                      height={size}
                      rx={Math.min(2, size / 2)}
                      data-agent={a.id}
                      className="usage-bar"
                    />
                  );
                })}
                {indexLabels.has(index) && (
                  <text
                    x={x}
                    y={bottom + 22}
                    textAnchor={
                      step < 55 && index === daily.length - 1 ? "end" : "middle"
                    }
                  >
                    {shortDate.format(dayDate(day.date))}
                  </text>
                )}
                <rect
                  x={x - step / 2}
                  width={step}
                  y={top - 5}
                  height={bottom - top + 12}
                  fill="transparent"
                />
              </g>
            );
          })}
        </svg>
        {selected && (
          <div
            role="status"
            className="usage-tooltip"
            style={{
              left: `clamp(80px, ${(selectedX / width) * 100}%, calc(100% - 80px))`,
            }}
          >
            <b>{date.format(dayDate(selected.date))}</b>
            <span>
              {selected.tokens > 0 && !hasUsageEstimate(selected.costUsd)
                ? "Пока нет оценки по API"
                : cost(selected.costUsd)}
              {" · "}
              {integer.format(selected.tokens)} токенов
            </span>
          </div>
        )}
      </div>
    </section>
  );
}

function Totals({ report }: { report: UsageReport }) {
  const items = [
    ["Токены без чтения из кэша", report.tokensNoCacheRead],
    ["Доля попаданий в кэш", percent(report.cacheHitRate)],
    ["Обработанные токены с кэшем", report.tokensTotalWithCache],
    ["Входные из кэша", report.inputCachedTokens],
    ["Входные без кэша", report.inputUncachedTokens],
    ["Создание кэша", report.cacheWriteTokens],
    ["Выходные", report.outputTokens],
    ["Сообщения пользователя", report.userMessages],
    ["Ответы помощника", report.assistantMessages],
  ] as const;
  return (
    <section className="usage-section">
      <h2>Итого</h2>
      <dl className="usage-totals usage-panel">
        {items.map(([label, number]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd
              title={
                typeof number === "number" ? integer.format(number) : undefined
              }
            >
              {typeof number === "number" ? tokens(number) : number}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function Breakdown({ report }: { report: UsageReport }) {
  const [group, setGroup] = useState<Group>("model");
  const options: [Group, string][] = [
    ["model", "Модель"],
    ["agent", "Агент"],
    ["day", "День"],
  ];
  const rows =
    group === "model"
      ? report.models
      : group === "agent"
        ? report.agents.map((a) => ({ ...a, key: a.id, label: a.name }))
        : [...report.daily].reverse().map((d) => ({
            key: d.date,
            label: date.format(dayDate(d.date)),
            brand: null,
            costUsd: d.costUsd,
            tokensNoCacheRead: d.tokens,
            cacheHitRate: d.cacheHitRate,
            sharePercent: report.totalCostUsd
              ? (d.costUsd / report.totalCostUsd) * 100
              : 0,
          }));
  return (
    <section className="usage-section">
      <div className="usage-section-head">
        <h2>Разбивка</h2>
        <div className="usage-switch" role="group" aria-label="Группировка">
          {options.map(([key, label]) => (
            <button
              type="button"
              aria-pressed={group === key}
              key={key}
              onClick={() => setGroup(key)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      <div className="usage-table-wrap usage-panel">
        <table>
          <thead>
            <tr>
              <th scope="col">Название</th>
              <th scope="col">По тарифам API</th>
              <th scope="col">Доля, %</th>
              <th scope="col">Токены</th>
              <th scope="col">Доля попаданий в кэш</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.key}>
                <th scope="row">
                  <span className="usage-table-name">
                    {row.brand ? (
                      <BrandIcon id={row.brand} size={17} />
                    ) : (
                      <CalendarDays size={15} />
                    )}
                    {row.label}
                  </span>
                </th>
                <td>
                  {hasUsageEstimate(row.costUsd) ||
                  (group === "day" && !row.tokensNoCacheRead)
                    ? cost(row.costUsd)
                    : "—"}
                </td>
                <td>{percent(row.sharePercent)}</td>
                <td title={integer.format(row.tokensNoCacheRead)}>
                  {tokens(row.tokensNoCacheRead)}
                </td>
                <td>{percent(row.cacheHitRate)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function About({ report }: { report: UsageReport }) {
  const rate = (n: number | null) =>
    n === null
      ? "—"
      : new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 6 }).format(n);
  return (
    <footer className="usage-footer">
      <p>
        Сбор начат{" "}
        {report.collectionStartedAt
          ? date.format(dayDate(report.collectionStartedAt))
          : "—"}{" "}
        · Обновлено {dateTime.format(new Date(report.updatedAt))}
      </p>
      <details className="usage-about">
        <summary>
          <Info size={14} />
          Об этих оценках
          <ChevronDown size={13} />
        </summary>
        <p>
          Оценка рассчитана на этом Mac по локальным журналам Codex, Claude и
          Gemini. Она показывает, сколько стоила бы та же работа по обычным
          тарифам API. При подписке вы платите цену своего плана.
        </p>
        <p>
          Для Claude запись кэша на 5 минут стоит 1,25 цены входных токенов, на
          час — вдвое дороже базового ввода. Если срок в журнале не указан,
          используется тариф на 5 минут. Для GPT-6 применяется тариф кэша на 30
          минут. Для Gemini учитываются кэш, токены размышлений и тариф модели
          на длинные запросы. Для неизвестной версии Gemini ориентиром служит
          Gemini 2.5 Flash. Для других моделей без тарифа учитываются только
          токены. Расчёт исключает налоги и наценки за приоритет.
        </p>
        {report.pricing.length > 0 && (
          <>
            <h3>Тарифы в USD за миллион токенов</h3>
            <div className="usage-table-wrap">
              <table>
                <thead>
                  <tr>
                    {[
                      "Модель",
                      "Ввод",
                      "Чтение кэша",
                      "Запись кэша",
                      "Вывод",
                    ].map((label) => (
                      <th scope="col" key={label}>
                        {label}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {report.pricing.map((p) => (
                    <tr key={p.label}>
                      <th scope="row">{p.label}</th>
                      <td>{rate(p.input)}</td>
                      <td>{rate(p.cached)}</td>
                      <td>{rate(p.write)}</td>
                      <td>{rate(p.output)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </>
        )}
      </details>
    </footer>
  );
}

export function UsageView({
  initialAgent,
  onAgentChange,
  dockAgents,
  onQuotaSnapshot,
}: {
  initialAgent?: string;
  onAgentChange?: (id: string | undefined) => void;
  dockAgents?: AgentUsageSummary[];
  onQuotaSnapshot?: (snapshot: AgentUsageSummary[]) => void;
} = {}) {
  const [agent, setAgent] = useState(initialAgent);
  const plans = useUsagePlans();
  useEffect(() => setAgent(initialAgent), [initialAgent]);
  const availableAgents = [
    ...agents,
    ...(dockAgents ?? []).filter(
      (item) => !agents.some(({ id }) => id === item.id),
    ),
  ];
  const agentOptions = [
    { value: "all", label: "Все агенты", icon: <Layers size={15} /> },
    ...availableAgents.map((a) => ({
      value: a.id,
      label: a.name,
      icon: <BrandIcon id={a.brand} size={16} />,
    })),
  ];
  const [days, setDays] = useState<UsageDays>(7);
  const [metric, setMetric] = useState<Metric>("cost");
  const [revision, setRevision] = useState(0);
  const [result, setResult] = useState<{
    key: string;
    report: UsageReport;
  } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  const key = String(agent) + "/" + days;
  const report = result?.key === key ? result.report : null;
  const quotaCards = agents
    .filter((a) => !agent || agent === a.id)
    .flatMap((a) => {
      const fromDock = dockAgents?.find((item) => item.id === a.id);
      const fromReport = report?.monthlyAgents.find((item) => item.id === a.id);
      const dockWindows = activeQuotaWindows(fromDock, now);
      const windows = dockWindows.length
        ? dockWindows
        : activeQuotaWindows(fromReport, now);
      if (!windows.length) return [];
      return [
        {
          id: a.id,
          name: fromDock?.name || fromReport?.name || a.name,
          brand: a.brand,
          windows,
        },
      ];
    });
  const missingQuotaCards = agents
    .filter((a) => !agent || agent === a.id)
    .flatMap((a) => {
      const fromDock = dockAgents?.find((item) => item.id === a.id);
      const fromReport = report?.monthlyAgents.find((item) => item.id === a.id);
      const hasQuota =
        activeQuotaWindows(fromDock, now).length > 0 ||
        activeQuotaWindows(fromReport, now).length > 0;
      if (hasQuota) return [];
      if (fromDock?.pending || fromReport?.pending) return [];
      if (!agent && !fromDock && !fromReport) return [];
      if (!fromDock && !fromReport && loading) return [];
      return [
        {
          id: a.id,
          name: fromDock?.name || fromReport?.name || a.name,
          brand: a.brand,
        },
      ];
    });
  useEffect(() => {
    let current = true;
    setLoading(true);
    setFailure(null);
    fetchUsageReport(days, agent ?? null)
      .then(
        (report) => {
          if (current) {
            setResult({ key, report });
            onQuotaSnapshot?.(report.monthlyAgents);
          }
        },
        () => {
          if (current) setFailure("Не удалось прочитать локальную статистику.");
        },
      )
      .finally(() => {
        if (current) setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [agent, days, key, revision, onQuotaSnapshot]);
  return (
    <div className="page usage-page">
      <header className="usage-header">
        <h1>Использование</h1>
        <div className="usage-controls">
          <SelectDropdown
            label="Агент"
            value={agent ?? "all"}
            options={agentOptions}
            onChange={(value) => {
              const next = value === "all" ? undefined : value;
              setAgent(next);
              onAgentChange?.(next);
            }}
          />
          <div className="usage-switch" role="group" aria-label="Метрика">
            <button
              type="button"
              aria-pressed={metric === "cost"}
              onClick={() => setMetric("cost")}
            >
              Эквивалент API
            </button>
            <button
              type="button"
              aria-pressed={metric === "tokens"}
              onClick={() => setMetric("tokens")}
            >
              Токены
            </button>
          </div>
          <SelectDropdown
            label="Период"
            className="usage-period"
            value={String(days ?? "all")}
            options={periods.map((p) => ({
              value: String(p.days ?? "all"),
              label: p.label,
            }))}
            onChange={(v) =>
              setDays(
                periods.find((p) => String(p.days ?? "all") === v)?.days ??
                  null,
              )
            }
          />
          <button
            type="button"
            className="usage-refresh"
            onClick={() => setRevision((v) => v + 1)}
            disabled={loading}
            aria-label="Обновить статистику"
            title="Обновить статистику"
          >
            <RefreshCw size={16} />
          </button>
        </div>
      </header>
      {quotaCards.map((card) => (
        <section
          key={card.id}
          className="usage-quotas usage-panel"
          data-agent={card.id}
          aria-label={`Квота ${card.name}`}
        >
          <h2>
            <BrandIcon id={card.brand} size={18} /> Квота {card.name}
          </h2>
          {card.windows.map((quota, index) => {
            const remaining = Math.max(0, Math.min(100, quota.remainingPercent));
            const color =
              remaining > 40
                ? "#22c55e"
                : remaining >= 15
                  ? "#eb8728"
                  : "#ef4444";
            const countdown = getQuotaCountdown(quota, now);
            return (
              <div key={index}>
                <span>{quota.windowLabel}</span>
                <div
                  role="progressbar"
                  aria-label={`${card.name} · ${quota.windowLabel}`}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={Math.round(remaining)}
                  style={{
                    width: 84,
                    height: 5,
                    borderRadius: 99,
                    background: "#353539",
                    overflow: "hidden",
                    alignSelf: "center",
                  }}
                >
                  <div
                    style={{
                      width: `${remaining}%`,
                      height: "100%",
                      borderRadius: "inherit",
                      background: color,
                    }}
                  />
                </div>
                <strong>Осталось {percent(remaining)}</strong>
                {countdown && <small>{countdown}</small>}
              </div>
            );
          })}
        </section>
      ))}
      {missingQuotaCards.map((card) => (
        <section
          key={card.id}
          className="usage-quotas usage-quotas-missing usage-panel"
          data-agent={card.id}
          aria-label={`Квота ${card.name}`}
        >
          <div className="usage-quotas-missing-head">
            <h2>
              <BrandIcon id={card.brand} size={18} /> Квота {card.name}
            </h2>
            <button
              type="button"
              className="usage-quotas-refresh"
              onClick={() => setRevision((v) => v + 1)}
              disabled={loading}
            >
              <RefreshCw
                size={13}
                className={loading ? "ud-spin" : undefined}
              />
              Обновить
            </button>
          </div>
          <QuotaAuthHint agentId={card.id} />
        </section>
      ))}
      <Plans report={report} plans={plans} />
      {failure && (
        <div className="usage-message" role="alert">
          <b>{failure}</b>
          <button onClick={() => setRevision((v) => v + 1)}>Повторить</button>
        </div>
      )}
      {!report && loading && (
        <p className="usage-message" role="status">
          Загружаем статистику…
        </p>
      )}
      {report && (
        <>
          {report.sessionCount ||
          report.tokensTotalWithCache ||
          report.userMessages ||
          report.assistantMessages ? (
            <>
              <div className="usage-overview usage-panel">
                <UsageHero
                  report={report}
                  metric={metric}
                  days={days}
                  plans={plans}
                />
                <Chart
                  key={key}
                  daily={report.daily}
                  metric={metric}
                  rows={availableAgents.filter((a) => !agent || a.id === agent)}
                />
              </div>
              <Totals report={report} />
              <Breakdown report={report} />
            </>
          ) : (
            <div className="usage-empty usage-panel">
              <BarChart3 size={27} />
              <h2>Пока нет данных</h2>
              <p>
                За выбранный период на этом устройстве нет записей об
                использовании{" "}
                {agent
                  ? availableAgents.find((a) => a.id === agent)?.name || agent
                  : "агентов"}
                .
              </p>
            </div>
          )}
          <About report={report} />
        </>
      )}
    </div>
  );
}
