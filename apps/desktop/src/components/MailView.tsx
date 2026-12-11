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
import { BrandIcon } from "./BrandIcons";
import { errorMessage, IconButton, Modal, when } from "./shared";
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
const timestamp = (date: number) =>
  new Date(date).toLocaleString("ru", {
    dateStyle: "medium",
    timeStyle: "short",
  });

function senderParts(from: string) {
  const parts = from.match(/^(.*?)\s*<([^<>]+)>\s*$/);
  const email = parts?.[2] ?? (from.includes("@") ? from : "");
  const name =
    (parts?.[1] ?? from).trim().replace(/^"|"$/g, "") || email || "Без имени";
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
  return (
    <div
      className="mail-letter mail-thread-skeleton"
      role="status"
      aria-label="Открываем переписку…"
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
  const [accountId, setAccountId] = useState(from || accounts[0].id);
  const [to, setTo] = useState("");
  const [subject, setSubject] = useState("");
  const active = useRef(false);
  const recipient = useRef<HTMLInputElement>(null);
  return (
    <Modal
      title="Новое письмо"
      close={() => {
        if (!active.current) close();
      }}
      initialFocus={recipient}
    >
      <MailDraftForm
        label="Письмо"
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
              От кого
              <SelectDropdown
                label="От кого"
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
          throw new Error("Не удалось открыть выбранное письмо.");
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
  const saveThread = async () => {
    if (savingLock.current || saved) return;
    savingLock.current = true;
    setSaving(true);
    try {
      await save(selected, content);
      setSaved(true);
    } catch (e) {
      report(errorMessage(e));
    } finally {
      savingLock.current = false;
      setSaving(false);
    }
  };
  return (
    <article className="mail-reader">
      <button className="mail-back mail-plain" onClick={back}>
        <ArrowLeft size={14} />К письмам
      </button>
      <button className="mail-plain" onClick={() => setAttempt((v) => v + 1)}>
        <RefreshCw size={13} />
        Обновить переписку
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
      {!thread && !loadError && <ThreadSkeleton />}
      {thread && original && (
        <>
          {thread.messages.map((m) => {
            const sender = senderParts(m.from);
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
                    {timestamp(m.date)}
                  </time>
                </header>
                <div className="mail-to">Кому {m.to}</div>
                <MessageBody body={m.body} report={report} />
                {m.attachments.map((a, i) => (
                  <span key={i} className="mail-attachment">
                    <Paperclip size={13} />
                    {a.filename} · {Math.max(1, Math.round(a.size / 1024))} КБ
                  </span>
                ))}
              </section>
            );
          })}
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
            <MailDraftForm
              inline
              label={"Ответ с " + selected.accountEmail}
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
                report("Ответ отправлен с " + selected.accountEmail);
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
      <div className="mail-list" aria-label="Список писем">
        {error && (
          <div className="mail-status" role="alert">
            {error}{" "}
            <button onClick={() => load(attemptedTokens.current)}>
              Повторить
            </button>
          </div>
        )}
        {page?.errors.map((e) => (
          <div className="mail-status" role="alert" key={e.accountId}>
            {accounts.find((a) => a.id === e.accountId)?.email} · {e.message}
          </div>
        ))}
        {page?.messages.map((m) => {
          const sender = senderParts(m.from);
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
                <time>{when(new Date(m.date).toISOString())}</time>
              </span>
              <strong>{m.subject || "Без темы"}</strong>
              <span className="mail-snippet">{m.snippet}</span>
              <AccountBadge color={m.accountColor} email={m.accountEmail} />
            </button>
          );
        })}
        {!page && !error && <InboxSkeleton label="Загружаем письма…" />}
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
        <button onClick={() => setRevision((v) => v + 1)}>Повторить</button>
      </div>
    );
  if (!accounts) return <InboxSkeleton label="Открываем почту…" />;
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
        {refreshing && (
          <small role="status" className="loading-pill">
            Обновление…
          </small>
        )}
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
      {problem && (
        <div className="mail-status" role="alert">
          {problem}
        </div>
      )}
      <div className="mail-filters" aria-label="Фильтр по ящику">
        <button aria-pressed={!selected} onClick={() => setFilter("")}>
          Все ящики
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
            actions.report("Письмо отправлено.");
          }}
        />
      )}
    </main>
  );
}
