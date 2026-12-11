import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  ArrowLeft,
  Bookmark,
  Inbox,
  MailOpen,
  MessageCircle,
  Paperclip,
  PenLine,
  Plus,
  RefreshCw,
  Search,
  Send,
} from "lucide-react";
import { backend } from "../lib/backend";
import type {
  GoogleAccount,
  MailPage,
  MailSummary,
  MailThread,
  OutgoingMail,
} from "../lib/mail";
import { APP_NAME } from "../config/brand";
import { BrandIcon } from "./BrandIcons";
import { errorMessage, IconButton, Modal, when } from "./shared";
import "./mail.css";

type Actions = {
  save: (message: MailSummary, text: string) => Promise<void>;
  ask: (text: string) => void;
  report: (text: string) => void;
};
function AccountBadge({ email, color }: { email: string; color: string }) {
  return (
    <span className="mail-account" title={email}>
      <i style={{ backgroundColor: color }} />
      {email}
    </span>
  );
}
const messageKey = (m: MailSummary) => m.accountId + "/" + m.id;
const timestamp = (date: number) =>
  new Date(date).toLocaleString("ru", {
    dateStyle: "medium",
    timeStyle: "short",
  });

function Compose({
  accounts,
  from,
  close,
  sent,
}: {
  accounts: GoogleAccount[];
  from: string;
  close: () => void;
  sent: () => void;
}) {
  const [accountId, setAccountId] = useState(from || accounts[0].id);
  const [to, setTo] = useState("");
  const [subject, setSubject] = useState("");
  const [body, setBody] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const active = useRef(false);
  const recipient = useRef<HTMLInputElement>(null);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (active.current) return;
    active.current = true;
    setError("");
    setSending(true);
    try {
      await backend.sendMailMessage({
        accountId,
        to: to.trim(),
        subject,
        body,
      });
      sent();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      active.current = false;
      setSending(false);
    }
  };
  return (
    <Modal
      title="Новое письмо"
      close={() => {
        if (!active.current) close();
      }}
      initialFocus={recipient}
    >
      <form className="mail-compose" onSubmit={submit}>
        <label>
          От кого
          <select
            value={accountId}
            onChange={(e) => setAccountId(e.target.value)}
            disabled={sending}
          >
            {accounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.email}
              </option>
            ))}
          </select>
        </label>
        <label>
          Кому
          <input
            type="email"
            multiple
            required
            ref={recipient}
            value={to}
            onChange={(e) => setTo(e.target.value)}
            placeholder="name@example.com"
            disabled={sending}
          />
        </label>
        <label>
          Тема
          <input
            value={subject}
            onChange={(e) => setSubject(e.target.value)}
            disabled={sending}
          />
        </label>
        <label>
          Письмо
          <textarea
            required
            rows={8}
            value={body}
            onChange={(e) => setBody(e.target.value)}
            disabled={sending}
          />
        </label>
        {error && (
          <p className="mail-status" role="alert">
            {error}
          </p>
        )}
        <button className="mail-primary" disabled={sending || !body.trim()}>
          <Send size={15} />
          {sending ? "Отправляем…" : "Отправить"}
        </button>
      </form>
    </Modal>
  );
}

function Reader({
  selected,
  back,
  read,
  save,
  ask,
  report,
}: Actions & {
  selected: MailSummary;
  back: () => void;
  read: (accountId: string, id: string) => void;
}) {
  const [thread, setThread] = useState<MailThread | null>(null);
  const [loadError, setLoadError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [reply, setReply] = useState("");
  const [sending, setSending] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const actionLock = useRef({ send: false, save: false });
  const { accountId, id } = selected;
  useEffect(() => {
    let current = true;
    setLoadError("");
    void backend
      .getMailMessage(accountId, id)
      .then(async (result) => {
        if (!current) return;
        if (
          result.accountId !== accountId ||
          !result.messages.some((m) => m.id === id && m.accountId === accountId)
        )
          throw new Error("Не удалось открыть выбранное письмо.");
        setThread(result);
        for (const message of result.messages.filter((m) => m.unread)) {
          if (!current) break;
          try {
            await backend.markMailRead(accountId, message.id);
            if (current) read(accountId, message.id);
          } catch (e) {
            if (current) report(errorMessage(e));
          }
        }
      })
      .catch((e) => {
        if (current) setLoadError(errorMessage(e));
      });
    return () => {
      current = false;
    };
    // Reader is keyed by account and message; marking a row read keeps it mounted.
  }, [accountId, id, attempt, read, report]);
  const original = thread?.messages.find((m) => m.id === id);
  const content =
    thread?.messages
      .map((m) =>
        [
          "От: " + m.from,
          "Кому: " + m.to,
          "На ящик: " + m.accountEmail,
          timestamp(m.date),
          m.body,
        ].join("\n"),
      )
      .join("\n\n────────\n\n") ?? "";
  const send = async (event: FormEvent) => {
    event.preventDefault();
    if (
      !original?.replyTo ||
      !original.messageIdHeader ||
      !thread ||
      actionLock.current.send ||
      !reply.trim()
    )
      return;
    actionLock.current.send = true;
    setSending(true);
    const outgoing: OutgoingMail = {
      accountId,
      to: original.replyTo,
      subject: original.subject,
      body: reply,
      threadId: thread.id,
      inReplyTo: original.messageIdHeader || undefined,
    };
    try {
      await backend.sendMailMessage(outgoing);
      setReply("");
      setSaved(false);
      setAttempt((v) => v + 1);
      report("Ответ отправлен с " + selected.accountEmail);
    } catch (e) {
      report(errorMessage(e));
    } finally {
      actionLock.current.send = false;
      setSending(false);
    }
  };
  const saveThread = async () => {
    if (actionLock.current.save || saved) return;
    actionLock.current.save = true;
    setSaving(true);
    try {
      await save(selected, content);
      setSaved(true);
    } catch (e) {
      report(errorMessage(e));
    } finally {
      actionLock.current.save = false;
      setSaving(false);
    }
  };
  return (
    <article className="mail-reader">
      <button className="mail-back mail-plain" onClick={back}>
        <ArrowLeft size={14} />К письмам
      </button>
      <h2>{selected.subject || "Без темы"}</h2>
      <div className="mail-destination">
        На ящик{" "}
        <AccountBadge
          email={selected.accountEmail}
          color={selected.accountColor}
        />
      </div>
      {loadError && (
        <div className="mail-status" role="alert">
          {loadError}{" "}
          <button onClick={() => setAttempt((v) => v + 1)}>Повторить</button>
        </div>
      )}
      {!thread && !loadError && <p role="status">Открываем переписку…</p>}
      {thread && original && (
        <>
          {thread.messages.map((m) => (
            <section className="mail-letter" key={m.id}>
              <header>
                <strong>От {m.from}</strong>
                <time dateTime={new Date(m.date).toISOString()}>
                  {timestamp(m.date)}
                </time>
              </header>
              <div className="mail-to">Кому {m.to}</div>
              <p className="mail-body">{m.body}</p>
              {m.attachments.map((a, i) => (
                <span key={i} className="mail-attachment">
                  <Paperclip size={13} />
                  {a.filename} · {Math.max(1, Math.round(a.size / 1024))} КБ
                </span>
              ))}
            </section>
          ))}
          <div className="mail-tools">
            <button
              className="mail-plain"
              disabled={saving || saved}
              onClick={saveThread}
            >
              <Bookmark size={14} />
              {saved ? "Сохранено" : "Сохранить в память"}
            </button>
            <button
              className="mail-plain"
              onClick={() =>
                ask(
                  "Помоги разобрать переписку «" +
                    (selected.subject || "Без темы").slice(0, 250) +
                    "».\n\n" +
                    (content.length > 15000
                      ? content.slice(0, 15000) +
                        "\n[Приведена часть переписки]"
                      : content),
                )
              }
            >
              <MessageCircle size={14} />
              Спросить {APP_NAME}
            </button>
          </div>
          {!original.replyTo || !original.messageIdHeader ? (
            <p className="mail-status">
              У письма нет адреса для ответа или идентификатора переписки. Вы
              можете написать новое письмо.
            </p>
          ) : (
            <form className="mail-reply" onSubmit={send}>
              <label>
                Ответ с {selected.accountEmail}
                <textarea
                  value={reply}
                  onChange={(e) => setReply(e.target.value)}
                  disabled={sending}
                  placeholder="Ваш ответ…"
                  required
                  rows={3}
                />
              </label>
              <button
                className="mail-primary"
                disabled={sending || !reply.trim()}
              >
                <Send size={14} />
                {sending ? "Отправляем…" : "Отправить"}
              </button>
            </form>
          )}
        </>
      )}
    </article>
  );
}

function InboxPanes({
  accounts,
  filter,
  query,
  ...actions
}: Actions & {
  accounts: GoogleAccount[];
  filter: string;
  query: string;
}) {
  const [page, setPage] = useState<MailPage | null>(null);
  const [error, setError] = useState("");
  const [selected, setSelected] = useState<MailSummary | null>(null);
  const [loading, setLoading] = useState(false);
  const running = useRef(false);
  const active = useRef(false);
  const load = async (tokens?: Record<string, string>) => {
    if (running.current) return;
    running.current = true;
    setLoading(true);
    setError("");
    try {
      const next = await backend.listMailMessages({
        accountId: filter || undefined,
        query: query || undefined,
        maxResults: 25,
        pageTokens: tokens,
      });
      if (active.current)
        setPage((previous) => {
          const rows = new Map(
            (tokens ? (previous?.messages ?? []) : []).map((m) => [
              messageKey(m),
              m,
            ]),
          );
          for (const m of next.messages) rows.set(messageKey(m), m);
          return {
            ...next,
            messages: [...rows.values()].sort(
              (a, b) =>
                b.date - a.date || messageKey(a).localeCompare(messageKey(b)),
            ),
          };
        });
    } catch (e) {
      if (active.current) setError(errorMessage(e));
    } finally {
      running.current = false;
      if (active.current) setLoading(false);
    }
  };
  useEffect(() => {
    active.current = true;
    void load();
    return () => {
      active.current = false;
    };
  }, []); // Parent remounts on query, filter or refresh.
  const read = useCallback(
    (accountId: string, id: string) =>
      setPage(
        (p) =>
          p && {
            ...p,
            messages: p.messages.map((m) =>
              m.accountId === accountId && m.id === id
                ? { ...m, unread: false }
                : m,
            ),
          },
      ),
    [],
  );
  return (
    <div className={"mail-panes" + (selected ? " has-reader" : "")}>
      <div className="mail-list" aria-label="Список писем">
        {error && (
          <div className="mail-status" role="alert">
            {error}{" "}
            <button onClick={() => load(page?.nextPageTokens)}>
              Повторить
            </button>
          </div>
        )}
        {page?.errors.map((e) => (
          <div className="mail-status" role="alert" key={e.accountId}>
            {accounts.find((a) => a.id === e.accountId)?.email} · {e.message}
          </div>
        ))}
        {page?.messages.map((m) => (
          <button
            key={messageKey(m)}
            aria-pressed={!!selected && messageKey(m) === messageKey(selected)}
            className={"mail-row" + (m.unread ? " unread" : "")}
            onClick={() => setSelected(m)}
          >
            <span className="mail-row-meta">
              <b>
                {m.from.replace(/\s*<[^>]*>\s*$/, "").replace(/^"|"$/g, "") ||
                  m.from}
              </b>
              <time>{when(new Date(m.date).toISOString())}</time>
            </span>
            <strong>{m.subject || "Без темы"}</strong>
            <span className="mail-snippet">{m.snippet}</span>
            <AccountBadge color={m.accountColor} email={m.accountEmail} />
          </button>
        ))}
        {loading && (
          <p className="mail-status" role="status">
            Загружаем письма…
          </p>
        )}
        {!loading &&
          !error &&
          page &&
          !page.errors.length &&
          !page.messages.length && (
            <p className="mail-status">
              {query
                ? "По этому запросу писем нет."
                : "Во входящих пока нет писем."}
            </p>
          )}
        {page && Object.keys(page.nextPageTokens).length > 0 && (
          <button
            className="mail-more mail-plain"
            disabled={loading}
            onClick={() => load(page.nextPageTokens)}
          >
            Загрузить ещё
          </button>
        )}
      </div>
      {selected ? (
        <Reader
          key={messageKey(selected)}
          selected={selected}
          back={() => setSelected(null)}
          read={read}
          {...actions}
        />
      ) : (
        <div className="mail-placeholder">
          <MailOpen size={32} strokeWidth={1.25} />
          <p>Выберите письмо</p>
        </div>
      )}
    </div>
  );
}

export function MailView(actions: Actions) {
  const [accounts, setAccounts] = useState<GoogleAccount[] | null>(null);
  const [problem, setProblem] = useState("");
  const [filter, setFilter] = useState("");
  const [query, setQuery] = useState("");
  const [terms, setTerms] = useState("");
  const [revision, setRevision] = useState(0);
  const [compose, setCompose] = useState(false);
  const [connecting, setConnecting] = useState(false);
  useEffect(() => {
    let current = true;
    const fetch = () =>
      backend
        .listMailAccounts()
        .then((a) => {
          if (current) {
            setAccounts(a);
            setProblem("");
          }
        })
        .catch((e) => {
          if (current) setProblem(errorMessage(e));
        });
    void fetch();
    window.addEventListener("google-accounts-changed", fetch);
    return () => {
      current = false;
      window.removeEventListener("google-accounts-changed", fetch);
    };
  }, [revision]);
  useEffect(() => {
    const timer = setTimeout(() => setTerms(query.trim()), 320);
    return () => clearTimeout(timer);
  }, [query]);
  const connect = async () => {
    setConnecting(true);
    try {
      await backend.connectGoogleAccount();
    } catch (e) {
      actions.report(errorMessage(e));
    } finally {
      setConnecting(false);
    }
  };
  if (problem)
    return (
      <div className="mail-status" role="alert">
        {problem}{" "}
        <button onClick={() => setRevision((v) => v + 1)}>Повторить</button>
      </div>
    );
  if (!accounts)
    return (
      <p className="mail-status" role="status">
        Открываем почту…
      </p>
    );
  if (!accounts.length)
    return (
      <main className="mail-welcome">
        <div className="mail-welcome-card">
          <span className="mail-glyph">
            <BrandIcon id="gmail" size={39} />
          </span>
          <h1>Все письма в одном месте</h1>
          <p>
            Подключите один или несколько аккаунтов Gmail в один клик — все
            письма соберутся в общую ленту, а ответы уйдут с нужного ящика.
          </p>
          <button
            className="mail-primary"
            disabled={connecting}
            onClick={connect}
          >
            {connecting
              ? "Ожидаем вход в Google…"
              : "Подключить Gmail через Google"}
          </button>
        </div>
      </main>
    );
  const selected = accounts.some((a) => a.id === filter) ? filter : "";
  return (
    <main className="mail-workspace">
      <div className="mail-toolbar">
        <h1>
          <Inbox size={23} />
          Входящие
        </h1>
        <label className="mail-search">
          <Search size={15} />
          <input
            aria-label="Искать в почте"
            placeholder="Найти письмо"
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <IconButton
          label="Обновить почту"
          onClick={() => setRevision((v) => v + 1)}
        >
          <RefreshCw size={16} />
        </IconButton>
        <button className="mail-primary" onClick={() => setCompose(true)}>
          <PenLine size={15} />
          Написать письмо
        </button>
      </div>
      <div className="mail-filters" aria-label="Фильтр по ящику">
        <button aria-pressed={!selected} onClick={() => setFilter("")}>
          Все почты
        </button>
        {accounts.map((a) => (
          <button
            key={a.id}
            aria-pressed={a.id === selected}
            onClick={() => setFilter(a.id)}
          >
            <AccountBadge email={a.email} color={a.color} />
          </button>
        ))}
        <button onClick={connect} disabled={connecting}>
          <Plus size={13} />
          {connecting ? "Ожидаем вход…" : "Добавить почту"}
        </button>
      </div>
      <InboxPanes
        key={JSON.stringify([
          accounts.map((a) => a.id),
          selected,
          terms,
          revision,
        ])}
        accounts={accounts}
        filter={selected}
        query={terms}
        {...actions}
      />
      {compose && (
        <Compose
          accounts={accounts}
          from={selected}
          close={() => setCompose(false)}
          sent={() => {
            setCompose(false);
            actions.report("Письмо отправлено.");
          }}
        />
      )}
    </main>
  );
}
