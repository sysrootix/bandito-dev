import { BriefingCard } from "./BriefingCard";
import {
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import {
  ArrowRight,
  ArrowUpRight,
  CalendarDays,
  CheckSquare2,
  Circle,
  Compass,
  Eraser,
  FileText,
  MessagesSquare,
  NotebookPen,
  Plus,
  Search,
  Trash2,
  Workflow,
} from "lucide-react";
import relief from "../assets/memory-relief.png";
import { backend } from "../lib/backend";
import { dateKey } from "../lib/calendarDate";
import {
  cacheScopeReady,
  calendarCacheVersion,
  initCalendarRequest,
  readCalendarRange,
  subscribeCalendarCache,
  writeCalendarRange,
} from "../lib/calendarCache";
import { groupCalendarEvents } from "../lib/calendarAgenda";
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import { type Topic } from "../lib/model";
import { BrandIcon } from "./BrandIcons";
import { IconButton } from "./shared";
import { calendarError } from "./CalendarPicker";
import {
  matchesSource,
  NoteRow,
  SourceFilters,
  type MemoryEntry,
  type MemoryMutation,
  type SourceFilter,
} from "./MemoryNotes";

const dateFormatters: Record<Locale, Intl.DateTimeFormat> = {
  ru: new Intl.DateTimeFormat(formatLocaleTag("ru"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
  en: new Intl.DateTimeFormat(formatLocaleTag("en"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
  es: new Intl.DateTimeFormat(formatLocaleTag("es"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
  de: new Intl.DateTimeFormat(formatLocaleTag("de"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
  fr: new Intl.DateTimeFormat(formatLocaleTag("fr"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
  zh: new Intl.DateTimeFormat(formatLocaleTag("zh"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
  ja: new Intl.DateTimeFormat(formatLocaleTag("ja"), {
    weekday: "long",
    day: "numeric",
    month: "long",
  }),
};

const pluralRules: Record<Locale, Intl.PluralRules> = {
  ru: new Intl.PluralRules("ru"),
  en: new Intl.PluralRules("en"),
  es: new Intl.PluralRules("es"),
  de: new Intl.PluralRules("de"),
  fr: new Intl.PluralRules("fr"),
  zh: new Intl.PluralRules("zh"),
  ja: new Intl.PluralRules("ja"),
};

function count(
  locale: Locale,
  value: number,
  one: string,
  few: string,
  many: string,
) {
  const form = pluralRules[locale].select(value);
  return (
    <>
      <b>{value}</b> {form === "one" ? one : form === "few" ? few : many}
    </>
  );
}

export function MemoryOverview({
  topics,
  entries,
  active,
  revision,
  select,
  showNotes,
  showTasks,
  showCalendar,
  prepare,
  canPrepare,
  harvest,
  github,
  githubRepo,
  clearSamples,
  showConnections,
  showGuide,
  showSearch,
  write,
  busy,
  mutate,
  composer,
  journeyCard,
}: {
  topics: Topic[];
  entries: MemoryEntry[];
  active: boolean;
  revision: number;
  select: (topicId: string, noteId: string) => void;
  showNotes: () => void;
  showTasks: () => void;
  showCalendar: () => void;
  prepare: (question: string) => void;
  canPrepare: boolean;
  harvest: () => void;
  githubRepo?: string;
  github: () => void;
  clearSamples: () => void;
  showConnections: () => void;
  showGuide: () => void;
  showSearch: () => void;
  write: () => void;
  busy: boolean;
  mutate: MemoryMutation;
  composer: ReactNode;
  journeyCard?: ReactNode;
}) {
  const { locale, t } = useI18n();
  const fullDate = dateFormatters[locale];
  const [filter, setFilter] = useState<SourceFilter>("Все");
  const [day, setDay] = useState(() => new Date());
  const today = dateKey(day);
  const now = day.toTimeString().slice(0, 5);
  const version = useSyncExternalStore(
    subscribeCalendarCache,
    calendarCacheVersion,
  );
  const events = useMemo(() => {
    const cached = readCalendarRange(today, today);
    return (
      cached && (groupCalendarEvents(cached, today, today).get(today) ?? [])
    );
  }, [today, version]);
  const upcoming = events?.filter(
    (event) => event.allDay || !event.endTime || event.endTime > now,
  );
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const tasks = useMemo(
    () =>
      topics.flatMap((topic) =>
        topic.tasks
          .filter((task) => !task.done)
          .map((task) => ({ topic, task })),
      ),
    [topics],
  );
  const recent = entries
    .filter(({ note }) => matchesSource(note, filter))
    .slice(0, 5);
  useEffect(() => {
    if (!active) return;
    const refreshDate = () => setDay(new Date());
    refreshDate();
    const timer = window.setInterval(refreshDate, 60_000);
    window.addEventListener("focus", refreshDate);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", refreshDate);
    };
  }, [active]);
  useEffect(() => {
    if (!active) return;
    let live = true;
    const accept = initCalendarRequest(today, today);
    setError("");
    async function refresh() {
      try {
        await cacheScopeReady;
        if (!live) return;
        const { events: items, warnings } = await backend.getCalendarAgenda({
          startDate: today,
          endDate: today,
        });
        if (!live || !accept()) return;
        writeCalendarRange(today, today, items, warnings.length === 0);
        setError(warnings.map(calendarError).join(" · "));
      } catch (cause) {
        if (live) setError(calendarError(cause));
      }
    }
    void refresh();
    return () => {
      live = false;
    };
  }, [active, today, revision, retry]);
  return (
    <>
      {journeyCard}
      <header className="mh-hero">
        <img src={relief} alt="" />
        <div className="mh-hero-copy">
          <time dateTime={today}>{fullDate.format(day)}</time>
          <h1>
            {t("memory.heroPromptPrefix")}{" "}
            <em>{t("memory.heroPromptAccent")}</em>
          </h1>
          <div className="mh-stats">
            <button type="button" onClick={showNotes}>
              <FileText />
              {count(
                locale,
                entries.length,
                t("memory.statNoteOne"),
                t("memory.statNoteFew"),
                t("memory.statNoteMany"),
              )}
            </button>
            <button type="button" onClick={showTasks}>
              <CheckSquare2 />
              {count(
                locale,
                tasks.length,
                t("memory.statTaskOne"),
                t("memory.statTaskFew"),
                t("memory.statTaskMany"),
              )}
            </button>
            <button type="button" onClick={showCalendar}>
              <CalendarDays />
              {events
                ? count(
                    locale,
                    events.length,
                    t("memory.statMeetingOne"),
                    t("memory.statMeetingFew"),
                    t("memory.statMeetingMany"),
                  )
                : t("memory.statMeetingsEmpty")}{" "}
              {t("memory.statToday")}
            </button>
          </div>
        </div>
      </header>
      <BriefingCard
        events={events}
        now={now}
        entries={entries}
        tasks={tasks.length}
        prepare={prepare}
        canPrepare={canPrepare}
        select={select}
      />
      {composer}
      <div className="mh-bento">
        <section className="mh-panel mh-recent">
          <div className="mh-panel-head">
            <h2>{t("memory.recentTitle")}</h2>
            <button type="button" className="mh-link" onClick={showNotes}>
              {t("memory.allNotes")} <ArrowUpRight size={14} />
            </button>
          </div>
          <SourceFilters value={filter} change={setFilter} />
          <div className="memory-overview-list">
            {recent.map((entry) => (
              <NoteRow
                key={entry.topic.id + "/" + entry.note.id}
                entry={entry}
                choose={() => select(entry.topic.id, entry.note.id)}
              />
            ))}
          </div>
          {!recent.length && (
            <div className="mh-empty">
              <NotebookPen size={22} />
              <p>
                {entries.length
                  ? t("memory.emptySource")
                  : t("memory.emptyVault")}
              </p>
              <button type="button" className="mh-link" onClick={write}>
                <Plus size={14} />
                {t("memory.writeThought")}
              </button>
            </div>
          )}
          {entries.some(({ note }) => note.source === "Пример") && (
            <button
              type="button"
              className="mh-link mh-clear"
              disabled={busy}
              onClick={clearSamples}
            >
              <Eraser size={13} />
              {t("memory.clearSamples")}
            </button>
          )}
        </section>
        <div className="mh-right">
          <section className="mh-panel mh-focus">
            <div className="mh-panel-head">
              <h2>{t("memory.todayFocus")}</h2>
              <IconButton label={t("memory.openCalendar")} onClick={showCalendar}>
                <CalendarDays size={16} />
              </IconButton>
            </div>
            <h3>{t("memory.meetings")}</h3>
            {error && (
              <div className="mh-status" role="status">
                {error}{" "}
                <button
                  type="button"
                  className="mh-link"
                  onClick={() => setRetry((value) => value + 1)}
                >
                  {t("common.retry")}
                </button>
              </div>
            )}
            {!upcoming?.length
              ? !error && (
                  <p className={events ? "mh-status" : "loading-pill"} role="status">
                    {events
                      ? t("memory.noMeetingsToday")
                      : t("memory.loadingCalendar")}
                  </p>
                )
              : upcoming.slice(0, 3).map((event) => (
                  <div className="mh-event" key={event.id}>
                    <time>
                      {event.allDay ? t("memory.allDay") : event.startTime}
                    </time>
                    <strong>{event.title}</strong>
                    <button
                      type="button"
                      className="mh-link"
                      disabled={!canPrepare}
                      onClick={() =>
                        prepare(
                          t("memory.preparePrompt", {
                            title: event.title,
                            date: fullDate.format(day),
                          }),
                        )
                      }
                    >
                      {t("memory.prepare")} <ArrowRight size={12} />
                    </button>
                  </div>
                ))}
            <div className="mh-task-head">
              <h3>{t("memory.openTasks")}</h3>
              <button type="button" className="mh-link" onClick={showTasks}>
                {t("memory.allTasksCount", { count: tasks.length })}{" "}
                <ArrowUpRight size={12} />
              </button>
            </div>
            {!tasks.length && (
              <p className="mh-status">{t("memory.allTasksDone")}</p>
            )}
            {tasks.slice(0, 5).map(({ topic, task }) => (
              <div className="mh-task-row" key={topic.id + "/" + task.id}>
                <button
                  type="button"
                  role="checkbox"
                  aria-checked="false"
                  aria-label={t("memory.completeTaskAria", { text: task.text })}
                  disabled={busy}
                  onClick={() =>
                    void mutate(() => backend.toggleTask(topic.id, task.id))
                  }
                >
                  <Circle size={15} />
                  <span>
                    {task.text}
                    <small>{topic.title}</small>
                  </span>
                </button>
                <IconButton
                  label={t("memory.deleteTaskAria", { text: task.text })}
                  disabled={busy}
                  onClick={() =>
                    void mutate(() => backend.deleteTask(topic.id, task.id))
                  }
                >
                  <Trash2 size={13} />
                </IconButton>
              </div>
            ))}
          </section>
          <div className="mh-imports">
            <button type="button" disabled={busy} onClick={harvest}>
              <MessagesSquare size={18} />
              <span>{t("memory.harvestChats")}</span>
              <ArrowUpRight size={14} />
            </button>
            <button type="button" disabled={busy} onClick={github}>
              <BrandIcon id="github" size={18} />
              <span title={githubRepo}>
                {githubRepo
                  ? `GitHub · ${githubRepo} ✓`
                  : t("memory.connectGitHub")}
              </span>
              <ArrowUpRight size={14} />
            </button>
          </div>
        </div>
      </div>
      <nav className="mh-footer" aria-label={t("memory.toolsAria")}>
        <button type="button" className="mh-link" onClick={showSearch}>
          <Search size={14} />
          {t("memory.quickSearch")}
        </button>
        <button type="button" className="mh-link" onClick={showConnections}>
          <Workflow size={14} />
          {t("memory.connections")}
        </button>
        <button type="button" className="mh-link" onClick={showGuide}>
          <Compass size={14} />
          {t("memory.guide")}
        </button>
      </nav>
    </>
  );
}
