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
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import { usePlatform } from "../lib/platform";
import { BrandIcon } from "./BrandIcons";
import { SelectDropdown } from "./SelectDropdown";
import {
  formatQuotaCountdown,
  formatQuotaWindowLabel,
  QuotaAuthHint,
} from "./UsageDock";
import "./usage.css";

type Metric = "cost" | "tokens";
type Group = "model" | "agent" | "day";
type Daily = UsageReport["daily"][number];

function createFormatters(locale: Locale) {
  const tag = formatLocaleTag(locale);
  const decimal = new Intl.NumberFormat(tag, { maximumFractionDigits: 1 });
  const integer = new Intl.NumberFormat(tag);
  const compact = new Intl.NumberFormat(tag, {
    notation: "compact",
    maximumFractionDigits: 2,
  });
  const axisValue = new Intl.NumberFormat(tag, {
    maximumSignificantDigits: 4,
  });
  const currency = new Intl.NumberFormat(tag, {
    style: "currency",
    currency: "USD",
    currencyDisplay: "narrowSymbol",
  });
  const rateNumber = new Intl.NumberFormat(tag, { maximumFractionDigits: 6 });
  const shortDate = new Intl.DateTimeFormat(tag, {
    day: "numeric",
    month: "short",
  });
  const date = new Intl.DateTimeFormat(tag, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
  });
  const dateTime = new Intl.DateTimeFormat(tag, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  const plural = new Intl.PluralRules(locale);
  const cost = (n: number) =>
    n > 0 && n < 0.005
      ? locale === "en"
        ? "< $0.01"
        : "< 0,01 $"
      : currency.format(n);
  const percent = (n: number) =>
    locale === "en" ? decimal.format(n) + "%" : decimal.format(n) + " %";
  const tokens = (n: number) =>
    n < 1000 ? integer.format(n) : compact.format(n);
  const sessionCount = (value: number) => {
    const form = plural.select(value);
    if (locale === "en") {
      return `${integer.format(value)} ${form === "one" ? "session" : "sessions"}`;
    }
    return (
      integer.format(value) +
      " " +
      (form === "one" ? "сессия" : form === "few" ? "сессии" : "сессий")
    );
  };
  return {
    decimal,
    integer,
    compact,
    axisValue,
    currency,
    rateNumber,
    shortDate,
    date,
    dateTime,
    cost,
    percent,
    tokens,
    sessionCount,
  };
}

const formattersByLocale: Record<
  Locale,
  ReturnType<typeof createFormatters>
> = {
  ru: createFormatters("ru"),
  en: createFormatters("en"),
  es: createFormatters("es"),
  de: createFormatters("de"),
  fr: createFormatters("fr"),
  zh: createFormatters("zh"),
  ja: createFormatters("ja"),
};

function dayDate(value: string) {
  return new Date(value.length === 10 ? value + "T12:00:00" : value);
}

function subscriptionPayback(
  amount: number | undefined,
  price: number,
  locale: Locale,
) {
  if (!hasUsageEstimate(amount))
    return locale === "en"
      ? "No API estimate yet to compare with your plan"
      : "Пока нет оценки для сравнения с подпиской";
  if (amount < price)
    return locale === "en"
      ? `${usageDollars(price - amount)} more to break even`
      : `До окупаемости подписки — ещё ${usageDollars(price - amount)}`;
  const ratio = Number((amount / price).toFixed(1));
  if (locale === "en") {
    return ratio === 1
      ? "Your subscription has already paid for itself"
      : `Your subscription has paid for itself ${ratio}× over`;
  }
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
  const { tr, locale } = useI18n();
  const fmt = formattersByLocale[locale];
  return (
    <details className="usage-plans usage-panel">
      <summary>
        <span>
          <CreditCard size={17} />
          {tr("Ваши планы", "Your plans")}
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
                label={tr("План " + a.name, a.name + " plan")}
                value={price === undefined ? "" : String(price)}
                placeholder={tr("Выберите план", "Choose a plan")}
                options={[
                  { value: "", label: tr("План не выбран", "No plan selected") },
                  ...USAGE_PLAN_OPTIONS[a.id].map((plan) => ({
                    value: String(plan.price),
                    label: plan.price
                      ? plan.label +
                        " · " +
                        (locale === "en"
                          ? `$${fmt.integer.format(plan.price)}/mo`
                          : `${fmt.integer.format(plan.price)} $/мес.`)
                      : tr("API по факту", "Pay-as-you-go API"),
                  })),
                ]}
                onChange={(value) =>
                  setUsagePlan(a.id, value === "" ? null : Number(value))
                }
              />
              <div className="usage-plan-estimate">
                <span>
                  {tr("Эквивалент API за 30 дней", "30-day API equivalent")}
                </span>
                <strong>
                  {hasUsageEstimate(amount) ? usageDollars(amount) : "—"}
                </strong>
                {report && price !== undefined && price > 0 && (
                  <>
                    {hasUsageEstimate(amount) && (
                      <progress
                        aria-label={tr(
                          "Стоимость работы по API относительно цены подписки " +
                            a.name,
                          `${a.name} API equivalent vs subscription price`,
                        )}
                        value={Math.min(amount, price)}
                        max={price}
                      />
                    )}
                    <small>{subscriptionPayback(amount, price, locale)}</small>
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
  const { tr, locale } = useI18n();
  const fmt = formattersByLocale[locale];
  const rows = report.agents.map((row) => {
    const known = agents.find((a) => a.id === row.id);
    const price = known && plans[known.id];
    const monthlyCost = report.monthlyAgents.find(
      (a) => a.id === row.id,
    )?.costUsd;
    const payback =
      price && price > 0
        ? subscriptionPayback(monthlyCost, price, locale)
        : undefined;
    const month =
      days === 30 || !hasUsageEstimate(monthlyCost)
        ? tr("За 30 дней", "Last 30 days")
        : tr(
            `За 30 дней · ${usageDollars(monthlyCost)} по API`,
            `Last 30 days · ${usageDollars(monthlyCost)} API value`,
          );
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
              ? tr(
                  "Окупаемость подписки · эквивалент API",
                  "Subscription value · API equivalent",
                )
              : tr("Эквивалент API", "API equivalent")
            : tr("Токены без чтения из кэша", "Tokens excl. cache reads")}
        </span>
        <strong
          title={
            metric === "tokens"
              ? fmt.integer.format(report.tokensNoCacheRead)
              : undefined
          }
        >
          {metric === "cost"
            ? hasEstimate
              ? usageDollars(report.totalCostUsd)
              : "—"
            : fmt.tokens(report.tokensNoCacheRead)}
          {metric === "cost" && (
            <small>
              {hasEstimate
                ? tr(" по тарифам API", " at API rates")
                : tr(" Пока нет оценки по API", " No API estimate yet")}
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
          {fmt.sessionCount(report.sessionCount)} ·{" "}
          {fmt.percent(report.cacheHitRate)}{" "}
          {tr("попаданий в кэш", "cache hit rate")}
        </span>
      </div>
      <div className="usage-agent-breakdown">
        {metric === "cost" &&
          !singlePlan &&
          rows.some((row) => row.payback) && (
            <div className="usage-caption">
              {tr(
                "Окупаемость подписки · эквивалент API",
                "Subscription value · API equivalent",
              )}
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
              <small>
                {fmt.tokens(a.tokensNoCacheRead)} {tr("токенов", "tokens")}
              </small>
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
  const { tr, locale } = useI18n();
  const fmt = formattersByLocale[locale];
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
          {metric === "cost"
            ? tr("Эквивалент API по дням", "Daily API equivalent")
            : tr("Токены по дням", "Daily tokens")}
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
              ? tr(
                  "Эквивалент API по дням, доллары США",
                  "Daily API equivalent, USD",
                )
              : tr("Токены по дням", "Daily tokens")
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
                    ? (() => {
                        const formatted =
                          maxY >= 1000
                            ? fmt.compact.format(tick)
                            : fmt.axisValue.format(tick);
                        return locale === "en"
                          ? `$${formatted}`
                          : `${formatted} $`;
                      })()
                    : fmt.compact.format(tick)}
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
                    {fmt.shortDate.format(dayDate(day.date))}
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
            <b>{fmt.date.format(dayDate(selected.date))}</b>
            <span>
              {selected.tokens > 0 && !hasUsageEstimate(selected.costUsd)
                ? tr("Пока нет оценки по API", "No API estimate yet")
                : fmt.cost(selected.costUsd)}
              {" · "}
              {fmt.integer.format(selected.tokens)} {tr("токенов", "tokens")}
            </span>
          </div>
        )}
      </div>
    </section>
  );
}

function Totals({ report }: { report: UsageReport }) {
  const { tr, locale } = useI18n();
  const fmt = formattersByLocale[locale];
  const items = [
    [
      tr("Токены без чтения из кэша", "Tokens excl. cache reads"),
      report.tokensNoCacheRead,
    ],
    [tr("Доля попаданий в кэш", "Cache hit rate"), fmt.percent(report.cacheHitRate)],
    [
      tr("Обработанные токены с кэшем", "Total tokens incl. cache"),
      report.tokensTotalWithCache,
    ],
    [tr("Входные из кэша", "Cached input"), report.inputCachedTokens],
    [tr("Входные без кэша", "Uncached input"), report.inputUncachedTokens],
    [tr("Создание кэша", "Cache write"), report.cacheWriteTokens],
    [tr("Выходные", "Output"), report.outputTokens],
    [tr("Сообщения пользователя", "User messages"), report.userMessages],
    [tr("Ответы помощника", "Assistant replies"), report.assistantMessages],
  ] as const;
  return (
    <section className="usage-section">
      <h2>{tr("Итого", "Totals")}</h2>
      <dl className="usage-totals usage-panel">
        {items.map(([label, number]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd
              title={
                typeof number === "number"
                  ? fmt.integer.format(number)
                  : undefined
              }
            >
              {typeof number === "number" ? fmt.tokens(number) : number}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function Breakdown({ report }: { report: UsageReport }) {
  const { tr, locale } = useI18n();
  const fmt = formattersByLocale[locale];
  const [group, setGroup] = useState<Group>("model");
  const options: [Group, string][] = [
    ["model", tr("Модель", "Model")],
    ["agent", tr("Агент", "Agent")],
    ["day", tr("День", "Day")],
  ];
  const rows =
    group === "model"
      ? report.models
      : group === "agent"
        ? report.agents.map((a) => ({ ...a, key: a.id, label: a.name }))
        : [...report.daily].reverse().map((d) => ({
            key: d.date,
            label: fmt.date.format(dayDate(d.date)),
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
        <h2>{tr("Разбивка", "Breakdown")}</h2>
        <div
          className="usage-switch"
          role="group"
          aria-label={tr("Группировка", "Group by")}
        >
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
              <th scope="col">{tr("Название", "Name")}</th>
              <th scope="col">{tr("По тарифам API", "API equivalent")}</th>
              <th scope="col">{tr("Доля, %", "Share, %")}</th>
              <th scope="col">{tr("Токены", "Tokens")}</th>
              <th scope="col">
                {tr("Доля попаданий в кэш", "Cache hit rate")}
              </th>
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
                    ? fmt.cost(row.costUsd)
                    : "—"}
                </td>
                <td>{fmt.percent(row.sharePercent)}</td>
                <td title={fmt.integer.format(row.tokensNoCacheRead)}>
                  {fmt.tokens(row.tokensNoCacheRead)}
                </td>
                <td>{fmt.percent(row.cacheHitRate)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function About({ report }: { report: UsageReport }) {
  const { tr, locale } = useI18n();
  const { isMac } = usePlatform();
  const fmt = formattersByLocale[locale];
  const rate = (n: number | null) =>
    n === null ? "—" : fmt.rateNumber.format(n);
  return (
    <footer className="usage-footer">
      <p>
        {tr("Сбор начат", "Tracking since")}{" "}
        {report.collectionStartedAt
          ? fmt.date.format(dayDate(report.collectionStartedAt))
          : "—"}{" "}
        · {tr("Обновлено", "Updated")}{" "}
        {fmt.dateTime.format(new Date(report.updatedAt))}
      </p>
      <details className="usage-about">
        <summary>
          <Info size={14} />
          {tr("Об этих оценках", "About these estimates")}
          <ChevronDown size={13} />
        </summary>
        <p>
          {isMac
            ? tr(
                "Оценка рассчитана на этом Mac по локальным журналам Codex, Claude и Gemini. Она показывает, сколько стоила бы та же работа по обычным тарифам API. При подписке вы платите цену своего плана.",
                "Estimated locally on this Mac from Codex, Claude, and Gemini logs. It shows what the same workload would cost at standard API rates. With a subscription, you only pay your plan price.",
              )
            : tr(
                "Оценка рассчитана на этом компьютере по локальным журналам Codex, Claude и Gemini. Она показывает, сколько стоила бы та же работа по обычным тарифам API. При подписке вы платите цену своего плана.",
                "Estimated locally on this computer from Codex, Claude, and Gemini logs. It shows what the same workload would cost at standard API rates. With a subscription, you only pay your plan price.",
              )}
        </p>
        <p>
          {tr(
            "Для Claude запись кэша на 5 минут стоит 1,25 цены входных токенов, на час — вдвое дороже базового ввода. Если срок в журнале не указан, используется тариф на 5 минут. Для GPT-6 применяется тариф кэша на 30 минут. Для Gemini учитываются кэш, токены размышлений и тариф модели на длинные запросы. Для неизвестной версии Gemini ориентиром служит Gemini 2.5 Flash. Для других моделей без тарифа учитываются только токены. Расчёт исключает налоги и наценки за приоритет.",
            "For Claude, 5-minute cache writes are billed at 1.25× input tokens and 1-hour cache writes at 2× base input; when no TTL is recorded, the 5-minute rate is used. GPT-6 uses the 30-minute cache rate. Gemini accounts for caching, thinking tokens, and long-context pricing, falling back to Gemini 2.5 Flash for unknown versions. Models without pricing data are counted by tokens only. Taxes and priority surcharges are excluded.",
          )}
        </p>
        {report.pricing.length > 0 && (
          <>
            <h3>
              {tr(
                "Тарифы в USD за миллион токенов",
                "Rates in USD per million tokens",
              )}
            </h3>
            <div className="usage-table-wrap">
              <table>
                <thead>
                  <tr>
                    {[
                      tr("Модель", "Model"),
                      tr("Ввод", "Input"),
                      tr("Чтение кэша", "Cache read"),
                      tr("Запись кэша", "Cache write"),
                      tr("Вывод", "Output"),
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
  const { tr, locale } = useI18n();
  const fmt = formattersByLocale[locale];
  const periods: { days: UsageDays; label: string }[] = [
    { days: 7, label: tr("7 дней", "7 days") },
    { days: 30, label: tr("30 дней", "30 days") },
    { days: null, label: tr("Всё время", "All time") },
  ];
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
    {
      value: "all",
      label: tr("Все агенты", "All agents"),
      icon: <Layers size={15} />,
    },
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
  const [failed, setFailed] = useState(false);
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
    setFailed(false);
    fetchUsageReport(days, agent ?? null)
      .then(
        (report) => {
          if (current) {
            setResult({ key, report });
            onQuotaSnapshot?.(report.monthlyAgents);
          }
        },
        () => {
          if (current) setFailed(true);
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
        <h1>{tr("Использование", "Usage")}</h1>
        <div className="usage-controls">
          <SelectDropdown
            label={tr("Агент", "Agent")}
            value={agent ?? "all"}
            options={agentOptions}
            onChange={(value) => {
              const next = value === "all" ? undefined : value;
              setAgent(next);
              onAgentChange?.(next);
            }}
          />
          <div
            className="usage-switch"
            role="group"
            aria-label={tr("Метрика", "Metric")}
          >
            <button
              type="button"
              aria-pressed={metric === "cost"}
              onClick={() => setMetric("cost")}
            >
              {tr("Эквивалент API", "API equivalent")}
            </button>
            <button
              type="button"
              aria-pressed={metric === "tokens"}
              onClick={() => setMetric("tokens")}
            >
              {tr("Токены", "Tokens")}
            </button>
          </div>
          <SelectDropdown
            label={tr("Период", "Period")}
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
            aria-label={tr("Обновить статистику", "Refresh stats")}
            title={tr("Обновить статистику", "Refresh stats")}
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
          aria-label={tr(`Квота ${card.name}`, `${card.name} quota`)}
        >
          <h2>
            <BrandIcon id={card.brand} size={18} />{" "}
            {tr(`Квота ${card.name}`, `${card.name} quota`)}
          </h2>
          {card.windows.map((quota, index) => {
            const remaining = Math.max(0, Math.min(100, quota.remainingPercent));
            const color =
              remaining > 40
                ? "#22c55e"
                : remaining >= 15
                  ? "#eb8728"
                  : "#ef4444";
            const windowLabel = formatQuotaWindowLabel(
              quota.windowLabel,
              locale,
            );
            const countdown = formatQuotaCountdown(quota, now, locale);
            const pct = fmt.percent(remaining);
            return (
              <div key={index}>
                <span>{windowLabel}</span>
                <div
                  role="progressbar"
                  aria-label={`${card.name} · ${windowLabel}`}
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
                <strong>
                  {tr(`Осталось ${pct}`, `${pct} remaining`)}
                </strong>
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
          aria-label={tr(`Квота ${card.name}`, `${card.name} quota`)}
        >
          <div className="usage-quotas-missing-head">
            <h2>
              <BrandIcon id={card.brand} size={18} />{" "}
              {tr(`Квота ${card.name}`, `${card.name} quota`)}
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
              {tr("Обновить", "Refresh")}
            </button>
          </div>
          <QuotaAuthHint agentId={card.id} />
        </section>
      ))}
      <Plans report={report} plans={plans} />
      {failed && (
        <div className="usage-message" role="alert">
          <b>
            {tr(
              "Не удалось прочитать локальную статистику.",
              "Could not read local usage statistics.",
            )}
          </b>
          <button onClick={() => setRevision((v) => v + 1)}>
            {tr("Повторить", "Retry")}
          </button>
        </div>
      )}
      {!report && loading && (
        <p className="usage-message" role="status">
          {tr("Загружаем статистику…", "Loading usage stats…")}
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
              <h2>{tr("Пока нет данных", "No data yet")}</h2>
              <p>
                {tr(
                  `За выбранный период на этом устройстве нет записей об использовании ${
                    agent
                      ? availableAgents.find((a) => a.id === agent)?.name ||
                        agent
                      : "агентов"
                  }.`,
                  `No local usage records for ${
                    agent
                      ? availableAgents.find((a) => a.id === agent)?.name ||
                        agent
                      : "any agents"
                  } in the selected period.`,
                )}
              </p>
            </div>
          )}
          <About report={report} />
        </>
      )}
    </div>
  );
}
