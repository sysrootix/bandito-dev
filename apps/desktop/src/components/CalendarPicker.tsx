import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Check, ChevronRight, Link2, Unplug } from "lucide-react";
import { BrandIcon } from "./BrandIcons";
import { dateKey } from "../lib/calendarDate";
import { backend, isDesktop } from "../lib/backend";
import type { CalendarSource } from "../lib/model";
import { errorMessage, IconButton, Modal } from "./shared";
import "./calendar.css";

const providers = [
  {
    kind: "apple",
    name: "Календарь Apple",
    detail: "Календари на этом Mac",
    brand: "apple",
  },
  {
    kind: "google_ics",
    name: "Google Календарь",
    detail: "По закрытой ссылке iCal",
    brand: "google-calendar",
  },
  {
    kind: "custom_ics",
    name: "Яндекс / Другой календарь",
    detail: "По ссылке на файл .ics",
    brand: null,
  },
] as const;

type SourceKind = (typeof providers)[number]["kind"];
type FeedKind = Exclude<SourceKind, "apple">;

// Calendar addresses can include access tokens. Keep them out of visible errors.
export function calendarError(error: unknown) {
  return errorMessage(error).replace(
    /(?:https?|webcal):\/\/[^\s<>"']+/gi,
    "[адрес календаря]",
  );
}

export function CalendarPicker({
  close,
  onChanged,
  openCalendar,
}: {
  close: () => void;
  onChanged: () => void;
  openCalendar: () => void;
}) {
  const [sources, setSources] = useState<CalendarSource[]>([]);
  const [loading, setLoading] = useState(true);
  const [retry, setRetry] = useState(0);
  const [eventCount, setEventCount] = useState<number | null>(null);
  const [connectedName, setConnectedName] = useState("");
  const [readError, setReadError] = useState("");
  const [error, setError] = useState("");
  const [feed, setFeed] = useState<FeedKind | null>(null);
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  const addressInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setReadError("");
    backend
      .listCalendarSources()
      .then((items) => {
        if (!cancelled) setSources(items);
      })
      .catch((cause) => {
        if (!cancelled) setReadError(calendarError(cause));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [retry]);

  useEffect(() => {
    if (feed) addressInput.current?.focus();
  }, [feed]);

  function selectFeed(kind: FeedKind | null) {
    setConnectedName("");
    setFeed(kind);
    setName("");
    setUrl("");
    setError("");
  }

  async function change(action: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (cause) {
      setError(calendarError(cause));
    } finally {
      locked.current = false;
      setBusy(false);
    }
  }

  function connect(kind: SourceKind) {
    const provider = providers.find((item) => item.kind === kind)!;
    let address: string | undefined;
    if (kind !== "apple") {
      try {
        const parsed = new URL(url.trim());
        if (
          !["http:", "https:", "webcal:"].includes(parsed.protocol) ||
          !parsed.hostname
        )
          throw new Error();
        address = parsed.href;
      } catch {
        setError(
          "Введите полную ссылку на календарь, в формате https://, http:// или webcal://.",
        );
        addressInput.current?.focus();
        return;
      }
    }
    void change(async () => {
      const sourceName = name.trim() || provider.name;
      const next = await backend.connectCalendarSource({
        kind,
        name: sourceName,
        url: address,
      });
      setSources(next);
      selectFeed(null);
      setConnectedName(sourceName);
      setEventCount(null);
      onChanged();
      const now = new Date();
      const end = new Date(
        now.getFullYear(),
        now.getMonth(),
        now.getDate() + 6,
      );
      const events = await backend.getCalendarEvents({
        startDate: dateKey(now),
        endDate: dateKey(end),
      });
      setEventCount(events.length);
    });
  }

  function disconnect(source: CalendarSource) {
    void change(async () => {
      const next = await backend.disconnectCalendarSource({ id: source.id });
      setSources(next);
      setConnectedName("");
      onChanged();
    });
  }

  const active = sources.filter((source) => source.enabled);
  const activeApple = active.some((source) => source.kind === "apple");

  return (
    <Modal
      title="Подключение календаря"
      close={() => {
        if (!locked.current) close();
      }}
    >
      <div className="cal-picker">
        {connectedName && (
          <div className="cal-connected" role="status">
            <Check size={16} />
            <strong>{connectedName} подключён</strong>
            {eventCount !== null && (
              <small>
                Событий на ближайшие 7 дней во всех календарях — {eventCount}
              </small>
            )}
            <button type="button" disabled={busy} onClick={openCalendar}>
              Открыть Календарь →
            </button>
          </div>
        )}
        {feed ? (
          <form
            className="cal-feed-form"
            onSubmit={(event) => {
              event.preventDefault();
              connect(feed);
            }}
          >
            <button
              className="cal-back"
              type="button"
              onClick={() => selectFeed(null)}
              disabled={busy}
            >
              <ArrowLeft size={14} /> Все календари
            </button>
            <h3>
              {feed === "google_ics"
                ? "Google Календарь"
                : "Календарь по ссылке"}
            </h3>
            <p>
              {feed === "google_ics"
                ? "В настройках Google Календаря выберите свой календарь. В разделе «Интеграция календаря» скопируйте секретный адрес в формате iCal."
                : "Скопируйте ссылку для подписки в настройках вашего календаря. Она может называться iCal, ICS или WebCal."}
            </p>
            <label>
              Ссылка на календарь
              <input
                ref={addressInput}
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder="https://…"
                value={url}
                required
                disabled={busy}
                onChange={(event) => setUrl(event.target.value)}
              />
            </label>
            <label>
              Название <span>(необязательно)</span>
              <input
                placeholder={
                  feed === "google_ics"
                    ? "Google Календарь"
                    : "Рабочий календарь"
                }
                value={name}
                disabled={busy}
                maxLength={100}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <button className="primary" disabled={busy || !url.trim()}>
              {busy ? "Подключение…" : "Подключить календарь"}
            </button>
          </form>
        ) : (
          <>
            <div className="cal-provider-list">
              {providers.map(({ kind, name: title, detail, brand }) => {
                const connected = kind === "apple" && activeApple;
                return (
                  <button
                    className="cal-provider"
                    key={kind}
                    type="button"
                    disabled={busy || loading || connected}
                    onClick={() =>
                      kind === "apple" ? connect(kind) : selectFeed(kind)
                    }
                  >
                    <span className={"cal-provider-icon " + kind}>
                      {brand ? (
                        <BrandIcon id={brand} size={21} />
                      ) : (
                        <Link2 size={19} />
                      )}
                    </span>
                    <span className="cal-provider-text">
                      <strong>{title}</strong>
                      <small>{connected ? "Подключён" : detail}</small>
                    </span>
                    {connected ? (
                      <Check size={16} />
                    ) : (
                      <ChevronRight size={16} />
                    )}
                  </button>
                );
              })}
            </div>
            {loading && (
              <p role="status" className="cal-picker-status">
                Загрузка источников…
              </p>
            )}
            {active.length > 0 && (
              <div className="cal-source-list">
                <h3>Подключены</h3>
                {active.map((source) => (
                  <div className="cal-source-row" key={source.id}>
                    <i className="cal-dot cal-dot-event" />
                    <span>{source.name}</span>
                    <IconButton
                      label={"Отключить " + source.name}
                      disabled={busy || loading}
                      onClick={() => disconnect(source)}
                    >
                      <Unplug size={15} />
                    </IconButton>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
        {!isDesktop && (
          <p className="cal-preview-note">
            В предпросмотре показываем примеры событий. Приватная ссылка никуда
            не отправляется.
          </p>
        )}
        {readError && (
          <p className="cal-error" role="alert">
            {readError}{" "}
            <button type="button" onClick={() => setRetry((n) => n + 1)}>
              Повторить
            </button>
          </p>
        )}
        {error && (
          <p className="cal-error" role="alert">
            {error}
          </p>
        )}
        {busy && !feed && (
          <p className="cal-picker-status" role="status">
            Обновляем календари…
          </p>
        )}
      </div>
    </Modal>
  );
}
