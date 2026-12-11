import { useEffect, useMemo, useState } from "react";
import { backend } from "../lib/backend";
import { dateKey } from "../lib/calendarDate";
import type { HarvestCount, HarvestFilters } from "../lib/model";
import { errorMessage } from "./shared";

const periods = [
  "Всё время",
  "7 дней",
  "30 дней",
  "С даты",
  "Диапазон",
] as const;
type Period = (typeof periods)[number];
type Limit = number | "all" | "custom";

export function useHarvestFilters(sourceIds: string[], active: boolean) {
  const [limit, setLimit] = useState<Limit>(20);
  const [custom, setCustom] = useState("");
  const [period, setPeriod] = useState<Period>("Всё время");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [attempt, setAttempt] = useState(0);

  const maxSessions =
    limit === "custom" ? Number(custom) : limit === "all" ? null : limit;
  const needsFrom = period === "С даты" || period === "Диапазон";
  const needsTo = period === "Диапазон";
  const days = period === "7 дней" ? 7 : period === "30 дней" ? 30 : 0;
  const today = new Date();
  const start = new Date(today);
  start.setDate(start.getDate() - days + 1);
  const dateFrom = days ? dateKey(start) : needsFrom ? from : null;
  const dateTo = days ? dateKey(today) : needsTo ? to : null;
  let invalid = "";
  if (
    maxSessions !== null &&
    (!Number.isSafeInteger(maxSessions) || maxSessions < 1)
  )
    invalid = "Введите целое число чатов от 1.";
  else if ((needsFrom && !from) || (needsTo && !to))
    invalid = needsTo
      ? "Укажите начало и конец периода."
      : "Укажите начальную дату.";
  else if (dateFrom && dateTo && dateFrom > dateTo)
    invalid = "Конец периода должен быть в день начала или позже.";

  const filters: HarvestFilters = useMemo(
    () => ({ maxSessions, dateFrom, dateTo }),
    [maxSessions, dateFrom, dateTo],
  );
  const query = useMemo(
    () => ({ sourceIds, filters, attempt }),
    [sourceIds, filters, attempt],
  );
  const [preview, setPreview] = useState<{
    query: typeof query;
    count?: HarvestCount;
    error?: string;
  } | null>(null);
  useEffect(() => {
    if (!active || invalid || !query.sourceIds.length) return;
    let current = true;
    const timer = window.setTimeout(() => {
      backend.countMatchingSessions(query.sourceIds, query.filters).then(
        (count) => {
          if (current) setPreview({ query, count });
        },
        (cause) => {
          if (current) setPreview({ query, error: errorMessage(cause) });
        },
      );
    }, 100);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [query, invalid, active]);
  const current = query === preview?.query ? preview : null;
  const count = !sourceIds.length ? { matching: 0, total: 0 } : current?.count;
  return {
    filters,
    limit,
    setLimit,
    custom,
    setCustom,
    period,
    setPeriod,
    from,
    setFrom,
    to,
    setTo,
    needsFrom,
    needsTo,
    count,
    invalid,
    error: current?.error,
    retry: () => setAttempt((n) => n + 1),
  };
}

function chatNoun(count: number) {
  const last = count % 10;
  if (count % 100 >= 11 && count % 100 <= 14) return "чатов";
  return last === 1 ? "чат" : last >= 2 && last <= 4 ? "чата" : "чатов";
}

export function HarvestFilterControls({
  state,
}: {
  state: ReturnType<typeof useHarvestFilters>;
}) {
  const { count, invalid, error } = state;
  return (
    <section className="harvest-filters" aria-label="Глубина и период">
      <h3>Глубина и период</h3>
      <fieldset>
        <legend>Сколько чатов</legend>
        <div className="harvest-pills">
          {([20, 100, 500, "all"] as const).map((limit) => (
            <button
              key={limit}
              type="button"
              aria-pressed={state.limit === limit}
              onClick={() => state.setLimit(limit)}
            >
              {limit === "all" ? "Все" : limit}
            </button>
          ))}
          <input
            className="harvest-custom"
            aria-label="Своё количество чатов"
            type="number"
            min={1}
            step={1}
            inputMode="numeric"
            placeholder="Своё"
            value={state.limit === "custom" ? state.custom : ""}
            onChange={(e) => {
              state.setLimit("custom");
              state.setCustom(e.target.value);
            }}
          />
        </div>
      </fieldset>
      <fieldset>
        <legend>Период</legend>
        <div className="harvest-pills">
          {periods.map((period) => (
            <button
              key={period}
              type="button"
              aria-pressed={state.period === period}
              onClick={() => state.setPeriod(period)}
            >
              {period}
            </button>
          ))}
        </div>
        {state.needsFrom && (
          <div className="harvest-dates">
            <label>
              От
              <input
                type="date"
                value={state.from}
                max={state.needsTo ? state.to : undefined}
                onChange={(e) => state.setFrom(e.target.value)}
              />
            </label>
            {state.needsTo && (
              <label>
                До
                <input
                  type="date"
                  value={state.to}
                  min={state.from}
                  onChange={(e) => state.setTo(e.target.value)}
                />
              </label>
            )}
          </div>
        )}
      </fieldset>
      <p className="harvest-matches" role="status" aria-atomic="true">
        {invalid ||
          error ||
          (count ? (
            <>
              Подойдёт{" "}
              <strong>
                {count.matching} {chatNoun(count.matching)}
              </strong>{" "}
              из {count.total}
            </>
          ) : (
            "Считаем подходящие чаты…"
          ))}
        {error && !invalid && (
          <button type="button" onClick={state.retry}>
            Повторить
          </button>
        )}
      </p>
    </section>
  );
}
