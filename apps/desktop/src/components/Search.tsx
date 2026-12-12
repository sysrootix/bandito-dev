import { useState, useEffect, useMemo, useRef, type ReactNode } from "react";
import { Search as Glass, FileText, CalendarDays, Mail, CheckSquare, Command } from "lucide-react";
import { useNoteSearch } from "../lib/backend";
import { useI18n } from "../lib/i18n";
import { cacheStorageKey, readCalendarRange } from "../lib/calendarCache";
import { configureMailStorage, getCachedMailAccounts, getCachedMailPage, messageKey } from "../lib/mailCache";
import type { MailSummary } from "../lib/mail";
import type { Topic } from "../lib/model";
import { errorMessage, Modal, TopicIcon } from "./shared";
import { plainSnippet } from "./MarkdownView";
import "./quick-capture.css";

configureMailStorage(cacheStorageKey);

const commands = [
  ["note", "Новая заметка", "New note"],
  ["capture", "Быстрый захват", "Quick capture"],
  ["sync", "Синхронизировать", "Sync now"],
  ["theme", "Сменить тему", "Toggle theme"],
  ["settings", "Открыть настройки", "Open settings"],
  ["mail", "Почта", "Mail"],
  ["calendar", "Календарь", "Calendar"],
  ["passwords", "Пароли", "Passwords"],
] as const;
export type PaletteCommand = typeof commands[number][0];

// Include cached search pages, even when a message has aged out of the inbox.
// Resolve the key for the current vault only and never hydrate message bodies.
function cachedMail() {
  const rows = new Map<string, MailSummary>();
  const accounts = getCachedMailAccounts();
  if (!Array.isArray(accounts)) return [];
  const allowed = new Set(accounts.map((a) => a?.id));
  const add = (messages?: MailSummary[]) => {
    if (!Array.isArray(messages)) return;
    for (const m of messages) {
      if (m && typeof m.id === "string" && typeof m.accountId === "string" &&
        allowed.has(m.accountId) && typeof m.subject === "string" &&
        typeof m.from === "string" && typeof m.snippet === "string") {
        rows.set(messageKey(m), m);
      }
    }
  };
  try {
    const key = cacheStorageKey("bandito.mail.v1.pages");
    const pages = key && JSON.parse(localStorage.getItem(key) ?? "[]");
    if (Array.isArray(pages)) for (const entry of pages) add(entry?.[1]?.messages);
  } catch { /* A disabled or corrupt store can still have an in-memory inbox. */ }
  add(getCachedMailPage("", "")?.messages);
  return [...rows.values()].sort((a, b) => b.date - a.date);
}

function cachedEvents() {
  try {
    return (readCalendarRange("0001-01-01", "9999-12-31") ?? []).filter((e) =>
      [e.title, e.calendarName, e.date, e.startTime].every((s) => typeof s === "string"));
  } catch { return []; }
}

type Row = {
  title: string;
  detail?: string;
  icon: ReactNode;
  run: () => void;
};

export function Search({ topics, close, open, command }: {
  topics: Topic[];
  close: () => void;
  open: (id: string, note?: string) => void;
  command: (id: PaletteCommand) => void;
}) {
  const { tr } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(30);
  const [active, setActive] = useState(0);
  const selected = useRef<HTMLButtonElement>(null);
  const onlyCommands = query.trimStart().startsWith(">");
  const needle = query.trim().replace(/^>\s*/, "").toLowerCase();
  const { hits, pending, error } = useNoteSearch(topics, onlyCommands ? "" : query, limit + 1);
  const scope = cacheStorageKey("palette");
  const [revision, refresh] = useState(0);
  useEffect(() => {
    const update = () => refresh((n) => n + 1);
    window.addEventListener("google-accounts-changed", update);
    return () => window.removeEventListener("google-accounts-changed", update);
  }, []);
  const mail = useMemo(cachedMail, [scope, revision]);
  const events = useMemo(cachedEvents, [scope, revision]);
  const groups = useMemo(() => {
    const result: { heading: string; badge: string; rows: Row[] }[] = [];
    const matches = (...fields: string[]) => fields.some((s) => s.toLowerCase().includes(needle));
    const actions: Row[] = commands.filter(([, ru, en]) => matches(ru, en))
      .map(([id, ru, en]) => ({
        title: tr(ru, en), icon: <Command size={17} />, run: () => command(id),
      }));
    const actionGroup = { heading: tr("Команды", "Commands"), badge: ">", rows: actions };
    if (onlyCommands) return [actionGroup];
    if (!needle) result.push(actionGroup);
    result.push({
      heading: tr("Темы", "Topics"), badge: tr("Тема", "Topic"),
      rows: topics.filter((t) => matches(t.title)).map((t) => ({
        title: t.title, icon: <TopicIcon topic={t} />, run: () => open(t.id),
      })),
    });
    const notes: Row[] = [];
    if (needle) {
      for (const h of hits) notes.push({
        title: h.title, detail: h.topic_title + " · " + plainSnippet(h.snippet, 110),
        icon: <FileText size={18} />, run: () => open(h.topic_id, h.note_id),
      });
    } else {
      recent: for (const t of topics) for (const n of t.notes) {
        notes.push({ title: n.title, detail: t.title + " · " + plainSnippet(n.body.slice(0, 160), 110),
          icon: <FileText size={18} />, run: () => open(t.id, n.id) });
        if (notes.length > limit) break recent;
      }
    }
    result.push({
      heading: tr("Заметки", "Notes"), badge: tr("Заметка", "Note"), rows: notes,
    }, {
      heading: tr("Открытые задачи", "Open tasks"), badge: tr("Задача", "Task"),
      rows: topics.flatMap((t) => t.tasks.filter((task) => !task.done && matches(task.text, t.title))
        .map((task) => ({ title: task.text, detail: t.title,
          icon: <CheckSquare size={18} />, run: () => open(t.id) }))),
    }, {
      heading: tr("Почта", "Mail"), badge: tr("Письмо", "Email"),
      rows: mail.filter((m) => matches(m.subject, m.from, m.snippet)).slice(0, limit + 1)
        .map((m) => ({ title: m.subject || tr("Без темы", "No subject"),
          detail: m.from + " · " + m.snippet, icon: <Mail size={18} />, run: () => command("mail") })),
    }, {
      heading: tr("Календарь", "Calendar"), badge: tr("Событие", "Event"),
      rows: events.filter((e) => matches(e.title, e.calendarName, e.date)).slice(0, limit + 1)
        .map((e) => ({ title: e.title, detail: [e.date, e.startTime, e.calendarName].filter(Boolean).join(" · "),
          icon: <CalendarDays size={18} />, run: () => command("calendar") })),
    });
    if (needle) result.push(actionGroup);
    return result;
  }, [topics, hits, mail, events, needle, onlyCommands, limit, tr, command, open]);

  const rows = groups.flatMap((group) => group.rows.slice(0, limit));
  const more = groups.some((group) => group.rows.length > limit);
  const count = rows.length + Number(more);
  const index = Math.min(active, count - 1);
  useEffect(() => {
    selected.current?.scrollIntoView?.({ block: "nearest" });
  }, [index, hits]);
  const pick = (i: number) => {
    if (i === rows.length && more) return setLimit((n) => n + 30);
    if (!rows[i]) return;
    close();
    rows[i].run();
  };
  let offset = 0;
  return (
    <Modal title={tr("Палитра команд", "Command palette")} close={close} initialFocus={input}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
        if (e.key === "Escape") {
          e.preventDefault();
          close();
        } else if (count && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
          e.preventDefault();
          input.current?.focus();
          setActive((index + (e.key === "ArrowDown" ? 1 : -1) + count) % count);
        } else if (e.key === "Enter" && e.target === input.current) {
          e.preventDefault();
          pick(index);
        }
      }}>
      <label className="search-input">
        <Glass size={18} />
        <input ref={input} aria-label={tr("Поиск", "Search")}
          placeholder={tr("Поиск в памяти, почте и календаре или > команда", "Search memory, mail and calendar or > command")}
          value={query} onChange={(e) => {
            setQuery(e.target.value);
            setLimit(30);
            setActive(0);
          }} />
      </label>
      <div className="search-results palette">
        {groups.map(({ heading, badge, rows: items }) => items.length > 0 && (
          <section key={heading}>
            <h3>{heading}</h3>
            {items.slice(0, limit).map((row) => {
              const i = offset++;
              return (
                <button key={i} ref={i === index ? selected : null} aria-current={i === index || undefined}
                  className="result" onClick={() => pick(i)}>
                  {row.icon}
                  <span>{row.title}{row.detail && <small>{row.detail}</small>}</span>
                  <kbd>{badge}</kbd>
                </button>
              );
            })}
          </section>
        ))}
        {more && <button className="result" ref={index === rows.length ? selected : null}
          aria-current={index === rows.length || undefined} onClick={() => pick(rows.length)}>
          {tr("Показать ещё", "Show more")}
        </button>}
        {!!error && <p role="alert">{errorMessage(error)}</p>}
        {pending && <p className="muted">{tr("Ищем…", "Searching…")}</p>}
        {!pending && !error && !count && <p className="muted">{tr("Совпадений пока нет", "No matches yet")}</p>}
      </div>
    </Modal>
  );
}
