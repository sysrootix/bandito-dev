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

const fullDate = new Intl.DateTimeFormat("ru-RU", {
  weekday: "long",
  day: "numeric",
  month: "long",
});

const plurals = new Intl.PluralRules("ru");
function count(value: number, one: string, few: string, many: string) {
  const form = plurals.select(value);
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
}) {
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
      <header className="mh-hero">
        <img src={relief} alt="" />
        <div className="mh-hero-copy">
          <time dateTime={today}>{fullDate.format(day)}</time>
          <h1>
            Что у вас <em>на уме?</em>
          </h1>
          <div className="mh-stats">
            <button type="button" onClick={showNotes}>
              <FileText />
              {count(entries.length, "заметка", "заметки", "заметок")}
            </button>
            <button type="button" onClick={showTasks}>
              <CheckSquare2 />
              {count(tasks.length, "задача", "задачи", "задач")}
            </button>
            <button type="button" onClick={showCalendar}>
              <CalendarDays />
              {events
                ? count(events.length, "встреча", "встречи", "встреч")
                : "— встреч"}{" "}
              сегодня
            </button>
          </div>
        </div>
      </header>
      {composer}
      <div className="mh-bento">
        <section className="mh-panel mh-recent">
          <div className="mh-panel-head">
            <h2>Недавняя память</h2>
            <button type="button" className="mh-link" onClick={showNotes}>
              Все заметки <ArrowUpRight size={14} />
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
                  ? "Заметок из этого источника пока нет."
                  : "Сохраните первую мысль в памяти."}
              </p>
              <button type="button" className="mh-link" onClick={write}>
                <Plus size={14} />
                Записать мысль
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
              Очистить примеры
            </button>
          )}
        </section>
        <div className="mh-right">
          <section className="mh-panel mh-focus">
            <div className="mh-panel-head">
              <h2>Сегодня в фокусе</h2>
              <IconButton label="Открыть календарь" onClick={showCalendar}>
                <CalendarDays size={16} />
              </IconButton>
            </div>
            <h3>Встречи</h3>
            {error && (
              <div className="mh-status" role="status">
                {error}{" "}
                <button
                  type="button"
                  className="mh-link"
                  onClick={() => setRetry((value) => value + 1)}
                >
                  Повторить
                </button>
              </div>
            )}
            {!upcoming?.length
              ? !error && (
                  <p className={events ? "mh-status" : "loading-pill"} role="status">
                    {events
                      ? "Предстоящих встреч сегодня нет."
                      : "Загружаю календарь…"}
                  </p>
                )
              : upcoming.slice(0, 3).map((event) => (
                  <div className="mh-event" key={event.id}>
                    <time>{event.allDay ? "Весь день" : event.startTime}</time>
                    <strong>{event.title}</strong>
                    <button
                      type="button"
                      className="mh-link"
                      disabled={!canPrepare}
                      onClick={() =>
                        prepare(
                          "Помоги подготовиться к встрече «" +
                            event.title +
                            "» " +
                            fullDate.format(day) +
                            ". Найди связанные заметки и открытые задачи.",
                        )
                      }
                    >
                      Подготовиться <ArrowRight size={12} />
                    </button>
                  </div>
                ))}
            <div className="mh-task-head">
              <h3>Открытые задачи</h3>
              <button type="button" className="mh-link" onClick={showTasks}>
                Все {tasks.length} <ArrowUpRight size={12} />
              </button>
            </div>
            {!tasks.length && (
              <p className="mh-status">Все задачи выполнены.</p>
            )}
            {tasks.slice(0, 5).map(({ topic, task }) => (
              <div className="mh-task-row" key={topic.id + "/" + task.id}>
                <button
                  type="button"
                  role="checkbox"
                  aria-checked="false"
                  aria-label={"Выполнить задачу «" + task.text + "»"}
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
                  label={"Удалить задачу «" + task.text + "»"}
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
              <span>Собрать из чатов</span>
              <ArrowUpRight size={14} />
            </button>
            <button type="button" disabled={busy} onClick={github}>
              <BrandIcon id="github" size={18} />
              <span title={githubRepo}>
                {githubRepo ? `GitHub · ${githubRepo} ✓` : "Подключить GitHub"}
              </span>
              <ArrowUpRight size={14} />
            </button>
          </div>
        </div>
      </div>
      <nav className="mh-footer" aria-label="Инструменты памяти">
        <button type="button" className="mh-link" onClick={showSearch}>
          <Search size={14} />
          Быстрый поиск
        </button>
        <button type="button" className="mh-link" onClick={showConnections}>
          <Workflow size={14} />
          Подключения
        </button>
        <button type="button" className="mh-link" onClick={showGuide}>
          <Compass size={14} />
          Гид
        </button>
      </nav>
    </>
  );
}
