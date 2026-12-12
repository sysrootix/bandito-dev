import { useCallback, useEffect, useRef, useState } from "react";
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
} from "lucide-react";
import { backend } from "../lib/backend";
import type {
  GoogleAccount,
  MailPage,
  MailSummary,
  MailThread,
  OutgoingMail,
} from "../lib/mail";
import {
  cacheMailAccounts,
  cacheMailBody,
  cacheMailPage,
  getCachedMailAccounts,
  getCachedMailBody,
  getCachedMailPage,
  markCachedMailRead,
  mergeMailMessages,
  messageKey,
  configureMailStorage,
} from "../lib/mailCache";
import {
  cacheScopePending,
  cacheScopeReady,
  cacheStorageKey,
} from "../lib/calendarCache";
import { APP_NAME } from "../config/brand";
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import { BrandIcon } from "./BrandIcons";
import { errorMessage, IconButton, Modal } from "./shared";
import { MailDraftForm } from "./MailDraftForm";
import { SelectDropdown } from "./SelectDropdown";
import "./mail.css";

configureMailStorage(cacheStorageKey);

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
const formatTimestamp = (date: number, locale: Locale) =>
  new Date(date).toLocaleString(formatLocaleTag(locale), {
    dateStyle: "medium",
    timeStyle: "short",
  });

function formatWhen(
  date: string,
  locale: Locale,
  tr: (ru: string, en: string) => string,
) {
  const time = Date.parse(date);
  if (!Number.isFinite(time)) return "";
  const minutes = Math.max(0, Math.floor((Date.now() - time) / 60000));
  if (minutes < 1) return tr("Сейчас", "Just now");
  if (minutes < 60) return tr(`${minutes} мин назад`, `${minutes} min ago`);
  if (minutes < 1440) {
    const hours = Math.floor(minutes / 60);
    return tr(`${hours} ч назад`, `${hours} hr ago`);
  }
  return new Date(time).toLocaleDateString(formatLocaleTag(locale), {
    day: "numeric",
    month: "short",
  });
}

function senderParts(from: string, unknownLabel: string) {
  const parts = from.match(/^(.*?)\s*<([^<>]+)>\s*$/);
  const email = parts?.[2] ?? (from.includes("@") ? from : "");
  const name =
    (parts?.[1] ?? from).trim().replace(/^"|"$/g, "") || email || unknownLabel;
  return { name, email, initial: Array.from(name)[0].toLocaleUpperCase() };
}

function InboxSkeleton({ label }: { label: string }) {
  return (
    <div className="mail-inbox-skeleton" role="status" aria-label={label}>
      {Array.from({ length: 5 }, (_, i) => (
        <div className="mail-skeleton-row" key={i} aria-hidden="true">
          <i className="mail-sheen mail-avatar" />
          <div className="mail-skeleton-lines">
            <i className="mail-sheen" />
            <i className="mail-sheen" />
            <i className="mail-sheen" />
          </div>
        </div>
      ))}
    </div>
  );
}

function ThreadSkeleton() {
  const { tr } = useI18n();
  return (
    <div
      className="mail-letter mail-thread-skeleton"
      role="status"
      aria-label={tr("Открываем переписку…", "Opening thread…")}
    >
      <header aria-hidden="true">
        <i className="mail-sheen mail-avatar" />
        <i className="mail-sheen" />
      </header>
      <div className="mail-skeleton-lines" aria-hidden="true">
        <i className="mail-sheen" />
        <i className="mail-sheen" />
        <i className="mail-sheen" />
        <i className="mail-sheen" />
      </div>
    </div>
  );
}

// MIME processing returns visible text for both HTML and plain messages.
function MessageBody({
  body,
  report,
}: {
  body: string;
  report: Actions["report"];
}) {
  const blocks: { quote: boolean; lines: string[] }[] = [];
  for (const line of body.split("\n")) {
    const quote = /^\s*>/.test(line);
    const last = blocks.at(-1);
    if (!last || last.quote !== quote) blocks.push({ quote, lines: [] });
    blocks[blocks.length - 1].lines.push(
      quote ? line.replace(/^\s*> ?/, "") : line,
    );
  }
  return (
    <div className="mail-body">
      {blocks.map(({ quote, lines }, i) => {
        const Block = quote ? "blockquote" : "p";
        return (
          <Block key={i}>
            {lines
              .join("\n")
              .split(/(`[^`\n]+`|https:\/\/[^\s<>`"]+)/g)
              .map((part, j) => {
                if (j % 2 === 0) return part;
                if (part.startsWith("`"))
                  return <code key={j}>{part.slice(1, -1)}</code>;
                const url = part.replace(/[.,;:!?]+$/, "");
                return (
                  <span key={j}>
                    <a
                      href={url}
                      onClick={(event) => {
                        event.preventDefault();
                        void backend
                          .openExternalUrl(url)
                          .catch((e) => report(errorMessage(e)));
                      }}
                    >
                      {url}
                    </a>
                    {part.slice(url.length)}
                  </span>
                );
              })}
          </Block>
        );
      })}
    </div>
  );
}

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
  const { tr } = useI18n();
  const [accountId, setAccountId] = useState(from || accounts[0].id);
  const [to, setTo] = useState("");
  const [subject, setSubject] = useState("");
  const active = useRef(false);
  const recipient = useRef<HTMLInputElement>(null);
  return (
    <Modal
      title={tr("Новое письмо", "New message")}
      close={() => {
        if (!active.current) close();
      }}
      initialFocus={recipient}
    >
      <MailDraftForm
        label={tr("Письмо", "Message")}
        busy={(value) => {
          active.current = value;
        }}
        send={async (draft) => {
          await backend.sendMailMessage({
            accountId,
            to: to.trim(),
            subject,
            ...draft,
          });
          sent();
        }}
        fields={(sending) => (
          <>
            <label>
              {tr("От кого", "From")}
              <SelectDropdown
                label={tr("От кого", "From")}
                value={accountId}
                onChange={setAccountId}
                disabled={sending}
                options={accounts.map((account) => ({
                  value: account.id,
                  label: account.email,
                  icon: (
                    <i
                      className="mail-account-dot"
                      style={{ backgroundColor: account.color }}
                    />
                  ),
                }))}
              />
            </label>
            <label>
              {tr("Кому", "To")}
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
              {tr("Тема", "Subject")}
              <input
                value={subject}
                onChange={(e) => setSubject(e.target.value)}
                disabled={sending}
              />
            </label>
          </>
        )}
      />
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
  const { tr, locale } = useI18n();
  const [thread, setThread] = useState<MailThread | null>(() =>
    getCachedMailBody(selected.accountId, selected.id),
  );
  const [loadError, setLoadError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const savingLock = useRef(false);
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
          throw new Error(
            tr(
              "Не удалось открыть выбранное письмо.",
              "Could not open the selected email.",
            ),
          );
        cacheMailBody(accountId, id, result);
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
  }, [accountId, id, attempt, read, report, tr]);
  const original = thread?.messages.find((m) => m.id === id);
  const content =
    thread?.messages
      .map((m) =>
        [
          tr("От: ", "From: ") + m.from,
          tr("Кому: ", "To: ") + m.to,
          tr("На ящик: ", "Inbox: ") + m.accountEmail,
          formatTimestamp(m.date, locale),
          m.body,
        ].join("\n"),
      )
      .join("\n\n────────\n\n") ?? "";
  const saveThread = async () => {
    if (savingLock.current || saved) return;
    savingLock.current = true;
    setSaving(true);
    try {
      const markdown = thread?.messages
        .map((m) =>
          [
            "## " + formatTimestamp(m.date, locale),
            "**" + tr("От", "From") + "** · " + m.from,
            "**" + tr("Кому", "To") + "** · " + m.to,
            "**" + tr("Ящик", "Inbox") + "** · " + m.accountEmail,
            m.body.trim(),
          ].join("\n\n"),
        )
        .join("\n\n---\n\n");
      if (!markdown) return;
      await save(
        selected,
        "# " +
          (selected.subject || tr("Без темы", "No subject")) +
          "\n\n" +
          markdown,
      );
      setSaved(true);
    } catch (e) {
      report(errorMessage(e));
    } finally {
      savingLock.current = false;
      setSaving(false);
    }
  };
  const noSubject = tr("Без темы", "(No subject)");
  return (
    <article className="mail-reader">
      <button className="mail-back mail-plain" onClick={back}>
        <ArrowLeft size={14} />
        {tr("К письмам", "Back to Inbox")}
      </button>
      <button className="mail-plain" onClick={() => setAttempt((v) => v + 1)}>
        <RefreshCw size={13} />
        {tr("Обновить переписку", "Refresh thread")}
      </button>
      <h2>{selected.subject || noSubject}</h2>
      <div className="mail-destination">
        {tr("На ящик", "To inbox")}{" "}
        <AccountBadge
          email={selected.accountEmail}
          color={selected.accountColor}
        />
      </div>
      {loadError && (
        <div className="mail-status" role="alert">
          {loadError}{" "}
          <button onClick={() => setAttempt((v) => v + 1)}>
            {tr("Повторить", "Retry")}
          </button>
        </div>
      )}
      {!thread && !loadError && <ThreadSkeleton />}
      {thread && original && (
        <>
          {thread.messages.map((m) => {
            const sender = senderParts(m.from, tr("Без имени", "Unknown"));
            return (
              <section className="mail-letter selectable-text" key={m.id}>
                <header>
                  <span className="mail-avatar" aria-hidden="true">
                    {sender.initial}
                  </span>
                  <div className="mail-sender">
                    <strong>{sender.name}</strong>
                    {sender.email && sender.email !== sender.name && (
                      <span>{sender.email}</span>
                    )}
                  </div>
                  <time dateTime={new Date(m.date).toISOString()}>
                    {formatTimestamp(m.date, locale)}
                  </time>
                </header>
                <div className="mail-to">
                  {tr("Кому", "To")} {m.to}
                </div>
                <MessageBody body={m.body} report={report} />
                {m.attachments.map((a, i) => (
                  <span key={i} className="mail-attachment">
                    <Paperclip size={13} />
                    {a.filename} · {Math.max(1, Math.round(a.size / 1024))}{" "}
                    {tr("КБ", "KB")}
                  </span>
                ))}
              </section>
            );
          })}
          <div className="mail-tools">
            <button
              className="mail-plain"
              style={{ color: saved ? "var(--green)" : undefined }}
              disabled={saving || saved || !thread?.messages.length}
              onClick={saveThread}
            >
              <Bookmark size={14} />
              {saved
                ? tr("Сохранено", "Saved")
                : saving
                  ? "…"
                  : tr("В память", "Save to memory")}
            </button>
            <button
              className="mail-plain"
              onClick={() => {
                const subject = (selected.subject || noSubject).slice(0, 250);
                const truncated =
                  content.length > 15000
                    ? content.slice(0, 15000) +
                      tr("\n[Приведена часть переписки]", "\n[Thread truncated]")
                    : content;
                ask(
                  tr(
                    `Помоги разобрать переписку «${subject}».\n\n${truncated}`,
                    `Help me analyze the email thread "${subject}".\n\n${truncated}`,
                  ),
                );
              }}
            >
              <MessageCircle size={14} />
              {tr(`Спросить ${APP_NAME}`, `Ask ${APP_NAME}`)}
            </button>
          </div>
          {!original.replyTo || !original.messageIdHeader ? (
            <p className="mail-status">
              {tr(
                "У письма нет адреса для ответа или идентификатора переписки. Вы можете написать новое письмо.",
                "This email has no reply address or thread ID. You can compose a new message instead.",
              )}
            </p>
          ) : (
            <MailDraftForm
              inline
              label={tr("Ответ с ", "Reply from ") + selected.accountEmail}
              send={async (draft) => {
                const outgoing: OutgoingMail = {
                  accountId,
                  to: original.replyTo,
                  subject: original.subject,
                  threadId: thread.id,
                  inReplyTo: original.messageIdHeader,
                  ...draft,
                };
                await backend.sendMailMessage(outgoing);
                setSaved(false);
                setAttempt((v) => v + 1);
                report(
                  tr("Ответ отправлен с ", "Reply sent from ") +
                    selected.accountEmail,
                );
              }}
            />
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
  refreshing,
  revision,
  ...actions
}: Actions & {
  accounts: GoogleAccount[];
  filter: string;
  query: string;
  refreshing: (value: boolean) => void;
  revision: number;
}) {
  const { tr, locale } = useI18n();
  const [page, setPage] = useState<MailPage | null>(() =>
    getCachedMailPage(filter, query),
  );
  const [error, setError] = useState("");
  const [selected, setSelected] = useState<MailSummary | null>(null);
  const [loading, setLoading] = useState(false);
  const request = useRef(0);
  const attemptedTokens = useRef<Record<string, string> | undefined>(undefined);
  const load = async (tokens?: Record<string, string>) => {
    const sequence = ++request.current;
    attemptedTokens.current = tokens;
    setLoading(true);
    refreshing(true);
    setError("");
    try {
      const next = await backend.listMailMessages({
        accountId: filter || undefined,
        query: query || undefined,
        maxResults: 25,
        pageTokens: tokens,
      });
      if (request.current === sequence) {
        const cached = cacheMailPage(filter, query, next);
        setPage((previous) => ({
          ...cached,
          messages: mergeMailMessages(
            previous?.messages ?? [],
            cached.messages,
          ),
        }));
      }
    } catch (e) {
      if (request.current === sequence) setError(errorMessage(e));
    } finally {
      if (request.current === sequence) {
        setLoading(false);
        refreshing(false);
      }
    }
  };
  useEffect(() => {
    void load();
    return () => {
      request.current++;
    };
  }, [revision]); // Parent remounts for a different account or search.
  const read = useCallback((accountId: string, id: string) => {
    markCachedMailRead(accountId, id);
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
    );
  }, []);
  return (
    <div className={"mail-panes" + (selected ? " has-reader" : "")}>
      <div className="mail-list" aria-label={tr("Список писем", "Email list")}>
        {error && (
          <div className="mail-status" role="alert">
            {error}{" "}
            <button onClick={() => load(attemptedTokens.current)}>
              {tr("Повторить", "Retry")}
            </button>
          </div>
        )}
        {page?.errors.map((e) => (
          <div className="mail-status" role="alert" key={e.accountId}>
            {accounts.find((a) => a.id === e.accountId)?.email} · {e.message}
          </div>
        ))}
        {page?.messages.map((m) => {
          const sender = senderParts(m.from, tr("Без имени", "Unknown"));
          return (
            <button
              key={messageKey(m)}
              aria-pressed={
                !!selected && messageKey(m) === messageKey(selected)
              }
              className={"mail-row" + (m.unread ? " unread" : "")}
              onClick={() => setSelected(m)}
            >
              <span className="mail-avatar" aria-hidden="true">
                {sender.initial}
              </span>
              <span className="mail-row-meta">
                <b>{sender.name}</b>
                <time>
                  {formatWhen(new Date(m.date).toISOString(), locale, tr)}
                </time>
              </span>
              <strong>{m.subject || tr("Без темы", "(No subject)")}</strong>
              <span className="mail-snippet">{m.snippet}</span>
              <AccountBadge color={m.accountColor} email={m.accountEmail} />
            </button>
          );
        })}
        {!page && !error && (
          <InboxSkeleton label={tr("Загружаем письма…", "Loading emails…")} />
        )}
        {!loading &&
          !error &&
          page &&
          !page.errors.length &&
          !page.messages.length && (
            <p className="mail-status">
              {query
                ? tr(
                    "По этому запросу писем нет.",
                    "No emails match your search.",
                  )
                : tr("Во входящих пока нет писем.", "Your inbox is empty.")}
            </p>
          )}
        {page && Object.keys(page.nextPageTokens).length > 0 && (
          <button
            className="mail-more mail-plain"
            disabled={loading}
            onClick={() => load(page.nextPageTokens)}
          >
            {tr("Загрузить ещё", "Load more")}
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
          <p>{tr("Выберите письмо", "Select an email")}</p>
        </div>
      )}
    </div>
  );
}

export function MailView(actions: Actions) {
  const { tr } = useI18n();
  const [accounts, setAccounts] = useState<GoogleAccount[] | null>(
    getCachedMailAccounts,
  );
  const [problem, setProblem] = useState("");
  const [filter, setFilter] = useState("");
  const [query, setQuery] = useState("");
  const [terms, setTerms] = useState("");
  const [revision, setRevision] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const [compose, setCompose] = useState(false);
  const [connecting, setConnecting] = useState(false);
  useEffect(() => {
    let current = true;
    let latest = 0;
    const fetch = () => {
      const seq = ++latest;
      return backend
        .listMailAccounts()
        .then((a) => {
          if (current && seq === latest) {
            cacheMailAccounts(a);
            setAccounts(a);
            setProblem("");
          }
        })
        .catch((e) => {
          if (current && seq === latest) setProblem(errorMessage(e));
        });
    };
    const open = () => {
      if (!current) return;
      setAccounts(getCachedMailAccounts());
      void fetch();
    };
    if (cacheScopePending()) void cacheScopeReady.then(open);
    else open();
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
  if (problem && !accounts?.length)
    return (
      <div className="mail-status" role="alert">
        {problem}{" "}
        <button onClick={() => setRevision((v) => v + 1)}>
          {tr("Повторить", "Retry")}
        </button>
      </div>
    );
  if (!accounts)
    return <InboxSkeleton label={tr("Открываем почту…", "Opening mail…")} />;
  if (!accounts.length)
    return (
      <main className="mail-welcome">
        <div className="mail-welcome-card">
          <span className="mail-glyph">
            <BrandIcon id="gmail" size={39} />
          </span>
          <h1>{tr("Все письма в одном месте", "All your mail in one place")}</h1>
          <p>
            {tr(
              "Подключите один или несколько аккаунтов Gmail в один клик — все письма соберутся в общую ленту, а ответы уйдут с нужного ящика.",
              "Connect one or more Gmail accounts in one click — all messages appear in a unified inbox, and replies are sent from the right address.",
            )}
          </p>
          <button
            className="mail-primary"
            disabled={connecting}
            onClick={connect}
          >
            {connecting
              ? tr("Ожидаем вход в Google…", "Waiting for Google sign-in…")
              : tr(
                  "Подключить Gmail через Google",
                  "Connect Gmail with Google",
                )}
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
          {tr("Входящие", "Inbox")}
        </h1>
        {refreshing && (
          <small role="status" className="loading-pill">
            {tr("Обновление…", "Refreshing…")}
          </small>
        )}
        <label className="mail-search">
          <Search size={15} />
          <input
            aria-label={tr("Искать в почте", "Search mail")}
            placeholder={tr("Найти письмо", "Search mail")}
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <IconButton
          label={tr("Обновить почту", "Refresh mail")}
          onClick={() => setRevision((v) => v + 1)}
        >
          <RefreshCw size={16} />
        </IconButton>
        <button className="mail-primary" onClick={() => setCompose(true)}>
          <PenLine size={15} />
          {tr("Написать письмо", "Compose")}
        </button>
      </div>
      {problem && (
        <div className="mail-status" role="alert">
          {problem}
        </div>
      )}
      <div
        className="mail-filters"
        aria-label={tr("Фильтр по ящику", "Filter by inbox")}
      >
        <button aria-pressed={!selected} onClick={() => setFilter("")}>
          {tr("Все ящики", "All Inboxes")}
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
          {connecting
            ? tr("Ожидаем вход…", "Waiting for sign-in…")
            : tr("Добавить почту", "Add account")}
        </button>
      </div>
      <InboxPanes
        key={JSON.stringify([accounts.map((a) => a.id), selected, terms])}
        accounts={accounts}
        revision={revision}
        refreshing={setRefreshing}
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
            actions.report(tr("Письмо отправлено.", "Email sent."));
          }}
        />
      )}
    </main>
  );
}
