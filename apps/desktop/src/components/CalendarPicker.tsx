import { useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Check,
  ChevronRight,
  Clipboard,
  Link2,
  Unplug,
} from "lucide-react";
import { BrandIcon } from "./BrandIcons";
import { dateKey } from "../lib/calendarDate";
import { backend, isDesktop } from "../lib/backend";
import type { AppleCalendarInfo, CalendarSource } from "../lib/model";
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
    detail: "Через этот Mac или по ссылке iCal",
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

function calendarAddress(value: string) {
  try {
    const parsed = new URL(value.trim());
    return parsed.hostname &&
      ["http:", "https:", "webcal:"].includes(parsed.protocol)
      ? parsed
      : null;
  } catch {
    return null;
  }
}

function googleAccountName(calendar: AppleCalendarInfo) {
  const source = calendar.sourceTitle.trim();
  if (!source || /^(?:google|gmail)$/i.test(source)) {
    const email = calendar.title.match(
      /[^\s<>(),;@]+@[^\s<>(),;@]+\.[^\s<>(),;@]+/,
    );
    if (email) return email[0];
  }
  return source || calendar.title;
}

function isGoogleIcalUrl(url: URL | null) {
  return (
    !!url &&
    url.protocol === "https:" &&
    !url.username &&
    !url.password &&
    ["calendar.google.com", "www.google.com"].includes(url.host) &&
    /^\/calendar\/ical\/[^/]+\/(?:public|private-[^/]+)\/[^/]+\.ics$/i.test(
      url.pathname,
    )
  );
}

const googleSettings = "https://calendar.google.com/calendar/u/0/r/settings";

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
  const [googleAccounts, setGoogleAccounts] = useState<string[]>([]);
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  const addressInput = useRef<HTMLInputElement>(null);
  const feedHeading = useRef<HTMLHeadingElement>(null);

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
    if (feed === "custom_ics") addressInput.current?.focus();
    if (feed !== "google_ics") return;
    feedHeading.current?.focus();
    let active = true;
    void backend
      .listAppleCalendars()
      .then((calendars) => {
        if (active)
          setGoogleAccounts(
            Array.from(
              new Set(
                calendars
                  .filter((calendar) => calendar.isGoogle)
                  .map(googleAccountName),
              ),
            ),
          );
      })
      .catch(() => {
        // A Mac without calendar access can still connect directly by URL.
      });
    return () => {
      active = false;
    };
  }, [feed]);

  function selectFeed(kind: FeedKind | null) {
    setConnectedName("");
    setFeed(kind);
    setGoogleAccounts([]);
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
      if (!parsedUrl || (kind === "google_ics" && !validGoogleUrl)) {
        setError(
          kind === "google_ics"
            ? addressHint
            : "Введите полную ссылку на календарь, в формате https://, http:// или webcal://.",
        );

        addressInput.current?.focus();
        return;
      }
      address = parsedUrl.href;
    }
    void change(async () => {
      const sourceName = (kind !== "apple" && name.trim()) || provider.name;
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

  async function pasteAddress() {
    const input = addressInput.current;
    try {
      const text = await navigator.clipboard.readText();
      if (
        input !== addressInput.current ||
        !input?.isConnected ||
        locked.current
      )
        return;
      if (text.trim()) {
        setUrl(text.trim());
        setError("");
      } else {
        setError(
          "В буфере обмена нет ссылки. Скопируйте адрес iCal и попробуйте ещё раз.",
        );
      }
    } catch {
      if (input !== addressInput.current || !input?.isConnected) return;
      setError("Вставьте ссылку вручную в поле «Ссылка на календарь».");
    }
    input?.focus();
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

  const parsedUrl = calendarAddress(url);
  const validGoogleUrl = isGoogleIcalUrl(parsedUrl);
  const looksLikeIcal =
    feed === "google_ics"
      ? validGoogleUrl
      : parsedUrl &&
        (/\.ics$/i.test(parsedUrl.pathname) ||
          parsedUrl.protocol === "webcal:");
  const addressHint = !url.trim()
    ? ""
    : looksLikeIcal
      ? "Похоже на ссылку iCal."
      : feed === "google_ics"
        ? "Скопируйте «Секретный адрес в формате iCal» из настроек календаря."
        : "Проверьте, что это ссылка для подписки на календарь.";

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
            <h3 ref={feedHeading} tabIndex={-1}>
              {feed === "google_ics"
                ? "Google Календарь"
                : "Календарь по ссылке"}
            </h3>
            {feed === "google_ics" ? (
              <>
                {googleAccounts.length > 0 && (
                  <section
                    className="cal-mac-google"
                    aria-label="Google Календарь на этом Mac"
                  >
                    <div className="cal-mac-heading">
                      <Apple size={17} aria-hidden="true" />
                      <h4>
                        Ваш Google Календарь уже синхронизирован на этом Mac
                      </h4>
                    </div>
                    <p>{googleAccounts.join(" · ")}</p>
                    {activeApple ? (
                      <>
                        <span className="cal-sync-badge">
                          ✓ Уже подключён через Календарь Apple
                        </span>
                        <button
                          type="button"
                          className="cal-link"
                          onClick={openCalendar}
                          disabled={busy}
                        >
                          Открыть Календарь →
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        className="primary"
                        disabled={busy || loading}
                        onClick={() => connect("apple")}
                      >
                        Подключить в 1 клик через Календарь Apple
                      </button>
                    )}
                  </section>
                )}
                <section
                  className="cal-google-guide"
                  aria-label="Подключение по ссылке Google"
                >
                  <h4>Подключить напрямую по ссылке Google</h4>
                  <button
                    type="button"
                    className="primary"
                    disabled={busy}
                    onClick={() => {
                      setError("");
                      void backend
                        .openExternalUrl(googleSettings)
                        .catch((cause) => setError(calendarError(cause)));
                    }}
                  >
                    Открыть настройки Google Календаря ↗
                  </button>
                  <ol role="list">
                    <li>В открывшемся окне слева выберите ваш календарь</li>
                    <li>
                      Пролистайте вниз до блока{" "}
                      <strong>«Интеграция календаря»</strong>
                    </li>
                    <li>
                      Скопируйте{" "}
                      <strong>«Секретный адрес в формате iCal»</strong> и
                      вставьте ниже
                    </li>
                  </ol>
                </section>
              </>
            ) : (
              <p>
                Скопируйте ссылку для подписки в настройках вашего календаря.
                Она может называться iCal, ICS или WebCal.
              </p>
            )}
            <div className="cal-address-field">
              <label htmlFor="cal-feed-address">Ссылка на календарь</label>
              <div className="cal-address-input">
                <input
                  id="cal-feed-address"
                  ref={addressInput}
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="https://…"
                  value={url}
                  required
                  disabled={busy}
                  aria-invalid={
                    url.trim() && feed === "google_ics"
                      ? !validGoogleUrl
                      : undefined
                  }
                  aria-describedby={
                    addressHint ? "cal-address-hint" : undefined
                  }
                  onChange={(event) => {
                    setUrl(event.target.value);
                    setError("");
                  }}
                />
                <button
                  type="button"
                  className="cal-paste"
                  disabled={busy}
                  onClick={pasteAddress}
                >
                  <Clipboard size={13} aria-hidden="true" /> Вставить
                </button>
              </div>
              <p
                id="cal-address-hint"
                role="status"
                className={"cal-address-hint" + (looksLikeIcal ? " valid" : "")}
              >
                {addressHint}
              </p>
            </div>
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
            <button
              className={
                feed === "google_ics" && !validGoogleUrl
                  ? "cal-button"
                  : "primary"
              }
              disabled={
                busy ||
                !url.trim() ||
                (feed === "google_ics" && !validGoogleUrl)
              }
            >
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
