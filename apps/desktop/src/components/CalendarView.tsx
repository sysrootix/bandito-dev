import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { KeyboardEvent } from "react";
import {
  Apple,
  ArrowUpRight,
  CalendarDays,
  CalendarPlus,
  Check,
  CheckSquare2,
  ChevronLeft,
  ChevronRight,
  Clock3,
  MapPin,
  MessageCircle,
  Plus,
  RefreshCw,
  SquarePen,
  Trash2,
  X,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import { dateKey } from "../lib/calendarDate";
import { backend, isDesktop } from "../lib/backend";
import type { CalendarEventItem, Topic } from "../lib/model";
import { calendarError } from "./CalendarPicker";
import { IconButton } from "./shared";
import "./calendar.css";
import "./task-row.css";

const fullDate = new Intl.DateTimeFormat("ru-RU", {
  weekday: "long",
  day: "numeric",
  month: "long",
  year: "numeric",
});
const headingDate = new Intl.DateTimeFormat("ru-RU", {
  weekday: "long",
  day: "numeric",
  month: "long",
});
const monthName = new Intl.DateTimeFormat("ru-RU", { month: "long" });
const shortWeekday = new Intl.DateTimeFormat("ru-RU", { weekday: "short" });
const scheduledTask = /^Календарь · (\d{4}-\d{2}-\d{2})$/;

function localDay(key: string) {
  const [year, month, day] = key.split("-").map(Number);
  return new Date(year, month - 1, day, 12);
}
function addDays(day: Date, delta: number) {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + delta, 12);
}
function CalendarDot({ color }: { color?: string | null }) {
  return (
    <i
      className="cal-dot cal-dot-event"
      aria-hidden="true"
      style={{ backgroundColor: color || undefined }}
    />
  );
}
function eventTime(event: CalendarEventItem) {
  if (event.allDay) return "Весь день";
  return (
    [event.startTime, event.endTime].filter(Boolean).join("–") || "Без времени"
  );
}

interface CalendarProps {
  topics: Topic[];
  reload: () => Promise<void>;
  open: (topicId: string, noteId?: string) => void;
  ask: (question: string) => void;
  report: (message: string) => void;
  configure: () => void;
  revision: number;
}

export function CalendarView({
  topics,
  reload,
  open,
  ask,
  report,
  configure,
  revision,
}: CalendarProps) {
  const [selected, setSelected] = useState(() => dateKey(new Date()));
  const [today, setToday] = useState(() => dateKey(new Date()));
  const [eventId, setEventId] = useState("");
  const detailPanel = useRef<HTMLElement>(null);
  const [taskTitle, setTaskTitle] = useState("");
  const [composing, setComposing] = useState(false);
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  const refreshEvents = useRef<(manual?: boolean) => void>(() => {});
  const [refreshing, setRefreshing] = useState(false);
  const [retry, setRetry] = useState(0);
  const [sourceState, setSourceState] = useState<{
    key: string;
    connected: boolean;
    error: string;
  } | null>(null);
  const [result, setResult] = useState<{
    key: string;
    items: CalendarEventItem[];
    error: string;
  } | null>(null);
  const weekStrip = useRef<HTMLDivElement>(null);
  const moveFocus = useRef(false);
  const day = localDay(selected);
  const monday = addDays(day, -((day.getDay() + 6) % 7));
  const days = Array.from({ length: 7 }, (_, index) => addDays(monday, index));
  const startDate = dateKey(monday);
  const endDate = dateKey(days[6]);
  const sourcesKey = revision + "/" + retry;
  const inbox = topics.find((topic) => topic.id === "today") ?? topics[0];
  const noteTopic = topics.find((topic) => topic.id === "calls") ?? inbox;

  useEffect(() => {
    let active = true;
    let debounceTimer: number | undefined;
    let unlisten: (() => void) | undefined;
    const refresh = () => {
      setToday(dateKey(new Date()));
      refreshEvents.current();
    };
    const poll = window.setInterval(refresh, 20_000);
    window.addEventListener("focus", refresh);
    if (isDesktop) {
      void listen("calendar-changed", () => {
        if (!active) return;
        window.clearTimeout(debounceTimer);
        debounceTimer = window.setTimeout(refresh, 250);
      })
        .then((stop) => {
          if (active) unlisten = stop;
          else stop();
        })
        .catch(() => {
          // Focus and polling still refresh when native notifications are unavailable.
        });
    }
    return () => {
      active = false;
      window.clearInterval(poll);
      window.clearTimeout(debounceTimer);
      window.removeEventListener("focus", refresh);
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let active = true;
    backend
      .listCalendarSources()
      .then((sources) => {
        if (active)
          setSourceState({
            key: sourcesKey,
            connected: sources.some((s) => s.enabled),
            error: "",
          });
      })
      .catch((cause) => {
        if (active)
          setSourceState({
            key: sourcesKey,
            connected: false,
            error: calendarError(cause),
          });
      });
    return () => {
      active = false;
    };
  }, [sourcesKey]);

  useEffect(() => {
    let active = true;
    let fetching = false;
    let requested = false;
    let manualStart: number | undefined;
    let spinnerTimer: number | undefined;
    setRefreshing(false);
    // Read one snapshot at a time and replay changes received while it was loading.
    async function refresh(manual = false) {
      if (manual) {
        window.clearTimeout(spinnerTimer);
        manualStart = performance.now();
        setRefreshing(true);
      }
      if (fetching) {
        requested = true;
        return;
      }
      fetching = true;
      do {
        requested = false;
        try {
          const items = await backend.getCalendarEvents({ startDate, endDate });
          if (active) setResult({ key: startDate, items, error: "" });
        } catch (cause) {
          if (active)
            setResult((previous) => ({
              key: startDate,
              items: previous?.key === startDate ? previous.items : [],
              error: calendarError(cause),
            }));
        }
      } while (active && requested);
      fetching = false;
      if (active && manualStart !== undefined) {
        const remaining = Math.max(0, 450 - (performance.now() - manualStart));
        spinnerTimer = window.setTimeout(() => setRefreshing(false), remaining);
        manualStart = undefined;
      }
    }
    refreshEvents.current = refresh;
    void refresh();
    return () => {
      active = false;
      window.clearTimeout(spinnerTimer);
      refreshEvents.current = () => {};
    };
  }, [startDate, endDate, sourcesKey]);

  useEffect(() => {
    if (moveFocus.current) {
      weekStrip.current
        ?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')
        ?.focus();
      moveFocus.current = false;
    }
  }, [selected]);

  const events = result?.key === startDate ? result.items : [];
  const loaded = result?.key === startDate;
  const error =
    (loaded && result.error) ||
    (sourceState?.key === sourcesKey && sourceState.error);
  const dayEvents = events
    .filter((event) => event.date === selected)
    .sort(
      (a, b) =>
        Number(b.allDay) - Number(a.allDay) ||
        (a.startTime || "").localeCompare(b.startTime || "") ||
        a.title.localeCompare(b.title, "ru"),
    );
  const detail =
    dayEvents.find((event) => event.id === eventId) ?? dayEvents[0];
  const tasks = topics.flatMap((topic) =>
    topic.tasks.map((task) => ({
      topic,
      task,
      scheduled: task.source.match(scheduledTask)?.[1],
    })),
  );
  const dayTasks = tasks.filter(
    ({ scheduled }) => (scheduled ?? today) === selected,
  );
  const dayColors = new Map<string, Set<string>>();
  for (const event of events) {
    const colors = dayColors.get(event.date) ?? new Set<string>();
    colors.add(event.calendarColor || "var(--accent)");
    dayColors.set(event.date, colors);
  }
  const hasTasks = new Set(tasks.map(({ scheduled }) => scheduled ?? today));
  const appleAvailable =
    sourceState?.key === sourcesKey &&
    !sourceState.error &&
    !sourceState.connected;

  function select(key: string) {
    if (key === selected) return;
    setSelected(key);
    setEventId("");
    setComposing(false);
    setTaskTitle("");
  }

  function navigate(event: KeyboardEvent<HTMLButtonElement>, target: Date) {
    const delta =
      event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
    if (!delta) return;
    event.preventDefault();
    moveFocus.current = true;
    select(dateKey(addDays(target, delta)));
  }

  async function save(action: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    try {
      await action();
    } catch (cause) {
      report(calendarError(cause));
    } finally {
      locked.current = false;
      setBusy(false);
    }
  }

  function connectApple() {
    void save(async () => {
      await backend.connectCalendarSource({
        kind: "apple",
        name: "Календарь Apple",
      });
      setRetry((n) => n + 1);
      await reload();
      report(
        isDesktop
          ? "Календарь Apple подключён"
          : "В предпросмотре показаны примеры событий",
      );
    });
  }

  function createNote(event: CalendarEventItem) {
    if (!noteTopic) return;
    void save(async () => {
      const body = [
        fullDate.format(localDay(event.date)) + " · " + eventTime(event),
        event.calendarName,
        event.location,
        event.notes,
      ]
        .filter(Boolean)
        .join("\n\n");
      const note = await backend.createNote(
        noteTopic.id,
        event.title +
          " · " +
          new Intl.DateTimeFormat("ru-RU").format(localDay(event.date)),
        body,
        event.calendarName || "Календарь",
      );
      await reload();
      open(noteTopic.id, note.id);
    });
  }

  return (
    <div className="page cal-page">
      <header className="cal-title">
        <h1>Календарь</h1>
        <div className="cal-header-actions">
          <IconButton
            label="Обновить календарь"
            disabled={refreshing}
            onClick={() => refreshEvents.current(true)}
          >
            <RefreshCw
              size={15}
              className={refreshing ? "cal-refreshing" : undefined}
            />
          </IconButton>
          <button
            type="button"
            className="cal-button cal-sources-button"
            onClick={configure}
          >
            <CalendarPlus size={15} />
            <span>Настроить календари</span>
          </button>
        </div>
      </header>
      <div className="cal-week-card">
        <div className="cal-week-toolbar">
          <h2>
            {monthName.format(day)} <span>{day.getFullYear()}</span>
          </h2>
          <div className="cal-week-controls">
            <button
              type="button"
              className="cal-today"
              onClick={() => select(dateKey(new Date()))}
            >
              Сегодня
            </button>
            <IconButton
              label="Предыдущая неделя"
              onClick={() => select(dateKey(addDays(day, -7)))}
            >
              <ChevronLeft size={16} />
            </IconButton>
            <IconButton
              label="Следующая неделя"
              onClick={() => select(dateKey(addDays(day, 7)))}
            >
              <ChevronRight size={16} />
            </IconButton>
          </div>
        </div>
        <div
          className="cal-week-strip"
          ref={weekStrip}
          role="group"
          aria-label="Дни недели"
        >
          {days.map((date) => {
            const key = dateKey(date);
            const marks = [
              dayColors.has(key) && "есть события",
              hasTasks.has(key) && "есть задачи",
            ].filter(Boolean);
            return (
              <button
                key={key}
                type="button"
                className="cal-day"
                aria-pressed={key === selected}
                aria-current={key === today ? "date" : undefined}
                aria-label={[fullDate.format(date), ...marks].join(", ")}
                onClick={() => select(key)}
                onKeyDown={(e) => navigate(e, date)}
              >
                <span>{shortWeekday.format(date)}</span>
                <strong>{date.getDate()}</strong>
                <span className="cal-dots" aria-hidden="true">
                  {Array.from(dayColors.get(key) ?? [])
                    .slice(0, 3)
                    .map((color) => (
                      <CalendarDot key={color} color={color} />
                    ))}
                  {hasTasks.has(key) && <i className="cal-dot cal-dot-task" />}
                </span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="cal-columns">
        <div className="cal-day-content">
          <section className="cal-day-section" aria-label="Расписание дня">
            <div className="cal-day-heading">
              <h2>Расписание и задачи на день</h2>
              {selected === today && (
                <span className="cal-today-tag">Сегодня</span>
              )}
            </div>
            {error && (
              <p className="cal-error" role="alert">
                {error}{" "}
                <button type="button" onClick={() => setRetry((n) => n + 1)}>
                  Повторить
                </button>
              </p>
            )}
            {!loaded && (
              <p className="cal-placeholder" role="status">
                Загружаем расписание…
              </p>
            )}
            {dayEvents.length > 0 && (
              <ul className="cal-agenda">
                {dayEvents.map((event) => (
                  <li key={event.id}>
                    <button
                      type="button"
                      className="cal-event"
                      aria-pressed={event.id === detail?.id}
                      onClick={() => {
                        setEventId(event.id);
                        detailPanel.current?.focus({ preventScroll: true });
                        detailPanel.current?.scrollIntoView({
                          block: "nearest",
                        });
                      }}
                    >
                      <span className="cal-event-time">{eventTime(event)}</span>
                      <span
                        className="cal-event-main"
                        style={{
                          borderLeftColor:
                            event.calendarColor || "var(--accent)",
                        }}
                      >
                        <strong>{event.title}</strong>
                        <span className="cal-badge">
                          <CalendarDot color={event.calendarColor} />
                          {event.calendarName || "Календарь"}
                        </span>
                        {event.location && (
                          <span className="cal-event-location">
                            <MapPin size={12} />
                            {event.location}
                          </span>
                        )}
                      </span>
                      <ChevronRight size={16} />
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {loaded && !result.error && dayEvents.length === 0 && (
              <div className="cal-empty">
                <span className="cal-empty-icon">
                  <CalendarDays size={21} strokeWidth={1.5} />
                </span>
                <div>
                  <h3>На этот день событий нет</h3>
                  {appleAvailable && (
                    <button
                      type="button"
                      className="cal-link"
                      disabled={busy}
                      onClick={connectApple}
                    >
                      <Apple size={13} />
                      Подключить Календарь Apple <ArrowUpRight size={13} />
                    </button>
                  )}
                </div>
              </div>
            )}
          </section>

          <section className="cal-tasks-section" aria-label="Задачи на день">
            <div className="cal-day-heading">
              <h2>
                <CheckSquare2 size={17} />
                Задачи из вашей памяти
              </h2>
              <span className="cal-task-count">{dayTasks.length}</span>
            </div>
            {dayTasks.length > 0 && (
              <ul className="cal-task-list">
                {dayTasks.map(({ topic, task, scheduled }) => (
                  <li key={topic.id + "/" + task.id} className="task-row">
                    <button
                      className="cal-task"
                      type="button"
                      role="checkbox"
                      aria-checked={task.done}
                      aria-label={task.text}
                      disabled={busy}
                      onClick={() => {
                        void save(async () => {
                          await backend.toggleTask(topic.id, task.id);
                          await reload();
                        });
                      }}
                    >
                      <span className="cal-check">
                        {task.done && <Check size={13} />}
                      </span>
                      <span className="cal-task-name">{task.text}</span>
                      <span className="cal-task-source">
                        {scheduled ? "Календарь" : "Без даты"} · {topic.title}
                      </span>
                    </button>
                    <IconButton
                      label="Удалить задачу"
                      disabled={busy}
                      onClick={() =>
                        void save(async () => {
                          await backend.deleteTask(topic.id, task.id);
                          await reload();
                        })
                      }
                    >
                      <Trash2 size={15} />
                    </IconButton>
                  </li>
                ))}
              </ul>
            )}
            {!composing ? (
              <button
                type="button"
                className="cal-add-task"
                disabled={!inbox || busy}
                onClick={() => setComposing(true)}
              >
                <Plus size={15} />
                Добавить задачу
              </button>
            ) : (
              <form
                className="cal-task-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (!taskTitle.trim() || !inbox) return;
                  void save(async () => {
                    await backend.addTask(
                      inbox.id,
                      taskTitle.trim(),
                      "Календарь · " + selected,
                    );
                    setTaskTitle("");
                    setComposing(false);
                    await reload();
                  });
                }}
              >
                <input
                  autoFocus
                  aria-label="Название задачи"
                  placeholder="Название задачи"
                  value={taskTitle}
                  required
                  disabled={busy}
                  onChange={(e) => setTaskTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") {
                      setComposing(false);
                      setTaskTitle("");
                    }
                  }}
                />
                <button
                  className="primary"
                  disabled={!taskTitle.trim() || busy}
                >
                  Добавить
                </button>
                <IconButton
                  label="Отменить добавление"
                  disabled={busy}
                  onClick={() => {
                    setComposing(false);
                    setTaskTitle("");
                  }}
                >
                  <X size={15} />
                </IconButton>
              </form>
            )}
          </section>
        </div>
        <aside
          className="cal-focus"
          ref={detailPanel}
          tabIndex={-1}
          aria-label={detail ? "Детали встречи" : "Выбранный день"}
        >
          {detail ? (
            <div className="cal-detail">
              <h2>{detail.title}</h2>
              <span className="cal-badge">
                <CalendarDot color={detail.calendarColor} />
                {detail.calendarName || "Календарь"}
              </span>
              <p>
                <CalendarDays size={16} />
                {headingDate.format(localDay(detail.date))}
              </p>
              <p>
                <Clock3 size={16} />
                {eventTime(detail)}
              </p>
              {detail.location && (
                <p>
                  <MapPin size={16} />
                  {detail.location}
                </p>
              )}
              {detail.notes && (
                <div className="cal-detail-notes">{detail.notes}</div>
              )}
              <div className="cal-detail-actions">
                <button
                  type="button"
                  className="primary"
                  disabled={!noteTopic || busy}
                  onClick={() => createNote(detail)}
                >
                  <SquarePen size={15} />
                  Создать конспект встречи
                </button>
                <button
                  type="button"
                  className="cal-button"
                  disabled={busy}
                  onClick={() => {
                    const prompt =
                      "Помоги подготовиться к встрече «" +
                      detail.title +
                      "» " +
                      fullDate.format(localDay(detail.date)) +
                      ", " +
                      eventTime(detail) +
                      ". Найди в моей памяти связанные заметки и открытые задачи.";
                    ask(prompt);
                  }}
                >
                  <MessageCircle size={15} />
                  Спросить {APP_NAME} о встрече
                </button>
              </div>
            </div>
          ) : (
            <div className="cal-day-focus">
              <span className="cal-focus-weekday">
                {new Intl.DateTimeFormat("ru-RU", { weekday: "long" }).format(
                  day,
                )}
              </span>
              <strong className="cal-focus-date">{day.getDate()}</strong>
              <span>
                {new Intl.DateTimeFormat("ru-RU", {
                  month: "long",
                  day: "numeric",
                })
                  .format(day)
                  .replace(/^\d+\s+/, "")}{" "}
                {day.getFullYear()}
              </span>
              <div className="cal-focus-totals">
                <span>
                  Событий
                  <strong>
                    {loaded && !result.error ? dayEvents.length : "—"}
                  </strong>
                </span>
                <span>
                  Задач<strong>{dayTasks.length}</strong>
                </span>
              </div>
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}
