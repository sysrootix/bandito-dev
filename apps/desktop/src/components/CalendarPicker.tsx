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
import { backend, isDesktop } from "../lib/backend";
import type { CalendarSource, GoogleCalendar } from "../lib/model";
import { usePlatform } from "../lib/platform";
import { errorMessage, IconButton, Modal } from "./shared";
import "./calendar.css";

export function calendarError(error: unknown) {
  return errorMessage(error).replace(
    /(?:https?|webcal):\/\/[^\s<>"']+/gi,
    "[адрес календаря]",
  );
}

function groupId(value: string) {
  return /^[A-Za-z0-9._+-]+@group\.calendar\.google\.com$/.test(value.trim());
}

function calendarAddress(value: string) {
  const text = value.trim();
  if (groupId(text))
    return new URL(
      text + "/public/basic.ics",
      "https://calendar.google.com/calendar/ical/",
    ).href;
  try {
    const parsed = new URL(text);
    return parsed.hostname &&
      ["http:", "https:", "webcal:"].includes(parsed.protocol)
      ? parsed.href
      : null;
  } catch {
    return null;
  }
}

type Account = Awaited<ReturnType<typeof backend.listGoogleAccounts>>[number];

function GoogleAccountRow({
  account,
  busy,
  revision,
  disconnect,
}: {
  account: Account;
  busy: boolean;
  revision: number;
  disconnect: () => void;
}) {
  const [calendars, setCalendars] = useState<GoogleCalendar[] | null>(null);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let active = true;
    setCalendars(null);
    setError("");
    backend
      .listGoogleCalendars(account.id)
      .then((rows) => {
        if (active) setCalendars(rows);
      })
      .catch((cause) => {
        if (active) setError(calendarError(cause));
      });
    return () => {
      active = false;
    };
  }, [account.id, retry, revision]);
  return (
    <div className="cal-account">
      <div className="cal-source-row">
        <span>{account.email}</span>
        <IconButton
          label={"Отключить аккаунт " + account.email}
          disabled={busy}
          onClick={disconnect}
        >
          <Unplug size={15} />
        </IconButton>
      </div>
      {calendars ? (
        <details>
          <summary>Календари · {calendars.length}</summary>
          <ul>
            {calendars.map((calendar) => (
              <li key={calendar.id}>
                <i
                  className="cal-dot cal-dot-event"
                  style={{
                    backgroundColor: calendar.backgroundColor ?? undefined,
                  }}
                />
                <span>{calendar.name}</span>
                {(!calendar.selected || calendar.hidden) && (
                  <small>Скрыт</small>
                )}
                {calendar.selected &&
                  !calendar.hidden &&
                  calendar.accessRole === "freeBusyReader" && (
                    <small>Нет доступа к событиям</small>
                  )}
              </li>
            ))}
          </ul>
        </details>
      ) : error ? (
        <p className="cal-error" role="alert">
          {error}{" "}
          <button type="button" onClick={() => setRetry((n) => n + 1)}>
            Повторить
          </button>
        </p>
      ) : (
        <small role="status">Загрузка календарей…</small>
      )}
    </div>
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
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [revision, setRevision] = useState(0);
  const { supportsAppleCalendar } = usePlatform();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [readError, setReadError] = useState("");
  const [notice, setNotice] = useState("");
  const [feed, setFeed] = useState(false);
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  const addressInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setReadError("");
    const read = async () => {
      const [feeds, google] = await Promise.allSettled([
        backend.listCalendarSources(),
        backend.listGoogleAccounts(),
      ]);
      if (!active) return;
      if (feeds.status === "fulfilled") setSources(feeds.value);
      if (google.status === "fulfilled") setAccounts(google.value);
      const errors = [feeds, google].flatMap((result) =>
        result.status === "rejected" ? [calendarError(result.reason)] : [],
      );
      setReadError(errors.join(" · "));
      setLoading(false);
    };
    void read();
    return () => {
      active = false;
    };
  }, [revision]);

  useEffect(() => {
    if (feed) addressInput.current?.focus();
  }, [feed]);

  function selectFeed(show: boolean) {
    setNotice("");
    setFeed(show);
    setName("");
    setUrl("");
    setError("");
  }

  async function change(action: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
      onChanged();
    } catch (cause) {
      setError(calendarError(cause));
    } finally {
      locked.current = false;
      setBusy(false);
    }
  }

  const address = calendarAddress(url);
  function connect(kind: "apple" | "custom_ics") {
    if (kind === "custom_ics" && !address) return;
    void change(async () => {
      const sourceName =
        kind === "apple"
          ? "Календарь Apple"
          : name.trim() || "Календарь по ссылке";
      setSources(
        await backend.connectCalendarSource({
          kind,
          name: sourceName,
          url: kind === "apple" ? undefined : (address ?? undefined),
        }),
      );
      selectFeed(false);
      setNotice(sourceName + " подключён");
    });
  }

  async function pasteAddress() {
    const input = addressInput.current;
    try {
      const text = await navigator.clipboard.readText();
      if (!input?.isConnected || locked.current) return;
      if (text.trim()) {
        setUrl(text.trim());
        setError("");
      } else {
        setError("В буфере обмена нет ссылки.");
      }
    } catch {
      if (input?.isConnected) setError("Вставьте ссылку вручную.");
    }
    input?.focus();
  }

  const active = sources.filter((source) => source.enabled);
  const apple = active.some((source) => source.kind === "apple");

  return (
    <Modal
      title="Подключение календаря"
      close={() => {
        if (!locked.current) close();
      }}
    >
      <div className="cal-picker">
        {feed ? (
          <form
            className="cal-feed-form"
            onSubmit={(e) => {
              e.preventDefault();
              connect("custom_ics");
            }}
          >
            <button
              className="cal-back"
              type="button"
              onClick={() => selectFeed(false)}
              disabled={busy}
            >
              <ArrowLeft size={14} /> Все календари
            </button>
            <h3>Календарь по ссылке</h3>
            <label htmlFor="cal-feed-address">
              Ссылка iCal или ID группового календаря Google
            </label>
            <div className="cal-address-input">
              <input
                id="cal-feed-address"
                ref={addressInput}
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder="https://… или …@group.calendar.google.com"
                value={url}
                required
                disabled={busy}
                aria-invalid={!!url.trim() && !address}
                aria-describedby="cal-address-hint"
                onChange={(e) => {
                  setUrl(e.target.value);
                  setError("");
                }}
              />
              <button
                className="cal-paste"
                type="button"
                onClick={pasteAddress}
                disabled={busy}
              >
                <Clipboard size={13} /> Вставить
              </button>
            </div>
            <p id="cal-address-hint" role="status">
              {groupId(url)
                ? "По ID доступен публичный календарь. Для закрытого войдите через Google или вставьте секретную ссылку iCal."
                : url.trim() && !address
                  ? "Проверьте ссылку или ID группового календаря."
                  : "Ссылку для подписки можно скопировать в настройках календаря."}
            </p>
            <label>
              Название <span>(необязательно)</span>
              <input
                placeholder="Рабочий календарь"
                value={name}
                disabled={busy}
                maxLength={100}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <button className="primary" disabled={busy || !address}>
              {busy ? "Подключение…" : "Подключить календарь"}
            </button>
          </form>
        ) : (
          <>
            <section
              className="cal-google-account-box"
              aria-label="Google Календарь"
            >
              <h3>
                <BrandIcon id="google-calendar" size={23} />
                Google Календарь
              </h3>
              <p>Личные и командные календари из вашего аккаунта Google.</p>
              {accounts.map((account) => (
                <GoogleAccountRow
                  key={account.id}
                  account={account}
                  busy={busy}
                  revision={revision}
                  disconnect={() => {
                    void change(async () => {
                      await backend.disconnectGoogleAccount(account.id);
                      setRevision((n) => n + 1);
                    });
                  }}
                />
              ))}
              <button
                type="button"
                className="cal-google-signin"
                disabled={busy}
                onClick={() => {
                  void change(async () => {
                    await backend.connectGoogleAccount();
                    setRevision((n) => n + 1);
                    setNotice("Аккаунт Google подключён");
                  });
                }}
              >
                Войти через Google
              </button>
            </section>
            <div className="cal-provider-list">
              {supportsAppleCalendar && (
                <button
                  className="cal-provider"
                  type="button"
                  disabled={busy || loading || apple}
                  onClick={() => connect("apple")}
                >
                  <span className="cal-provider-icon apple">
                    <BrandIcon id="apple" size={21} />
                  </span>
                  <span className="cal-provider-text">
                    <strong>Календарь Apple</strong>
                    <small>{apple ? "Подключён" : "Календари на этом Mac"}</small>
                  </span>
                  {apple ? <Check size={16} /> : <ChevronRight size={16} />}
                </button>
              )}
              <button
                className="cal-provider"
                type="button"
                disabled={busy}
                onClick={() => selectFeed(true)}
              >
                <span className="cal-provider-icon custom_ics">
                  <Link2 size={19} />
                </span>
                <span className="cal-provider-text">
                  <strong>По ссылке iCal</strong>
                  <small>Google, Яндекс и другие календари</small>
                </span>
                <ChevronRight size={16} />
              </button>
            </div>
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
                      onClick={() => {
                        void change(async () => {
                          setSources(
                            await backend.disconnectCalendarSource({
                              id: source.id,
                            }),
                          );
                        });
                      }}
                    >
                      <Unplug size={15} />
                    </IconButton>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
        {notice && (
          <div className="cal-connected" role="status">
            <Check size={16} />
            <strong>{notice}</strong>
            <button type="button" disabled={busy} onClick={openCalendar}>
              Открыть Календарь →
            </button>
          </div>
        )}
        {!isDesktop && (
          <p className="cal-preview-note">
            В предпросмотре показаны примеры. Для подключения своего аккаунта
            откройте приложение.
          </p>
        )}
        {readError && (
          <p className="cal-error" role="alert">
            {readError}{" "}
            <button type="button" onClick={() => setRevision((n) => n + 1)}>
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
          <p role="status" className="cal-picker-status">
            Подождите, обновляем подключение…
          </p>
        )}
      </div>
    </Modal>
  );
}
