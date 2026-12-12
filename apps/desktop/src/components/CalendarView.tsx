import {
  Fragment,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { listen } from "@tauri-apps/api/event";
import type { CSSProperties, KeyboardEvent } from "react";
import {
  ArrowUpRight,
  CalendarDays,
  CalendarRange,
  Check,
  History,
  ListChecks,
  ChevronLeft,
  ChevronRight,
  Clock3,
  MapPin,
  MessageCircle,
  Plus,
  RefreshCw,
  SquarePen,
  Trash2,
  Video,
  X,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import {
  addDays,
  addMonths,
  calendarDays,
  dateKey,
  localDay,
} from "../lib/calendarDate";
import { daySummary, groupCalendarEvents } from "../lib/calendarAgenda";
import {
  cacheScopeReady,
  calendarCacheVersion,
  clearCalendarJournal,
  getCalendarJournal,
  initCalendarRequest,
  markCalendarJournalRead,
  readCalendarRange,
  subscribeCalendarCache,
  writeCalendarRange,
  type CalendarChange,
} from "../lib/calendarCache";
import { backend, isDesktop } from "../lib/backend";
import { formatLocaleTag, useI18n } from "../lib/i18n";
import type { CalendarEventItem, Topic } from "../lib/model";
import { calendarError } from "./CalendarPicker";
import { IconButton, Modal } from "./shared";
import "./calendar.css";
import "./task-row.css";

const scheduledTask = /^(?:Календарь|Calendar) · (\d{4}-\d{2}-\d{2})$/;

function eventTime(
  event: CalendarEventItem,
  tr: (ru: string, en: string) => string,
) {
  if (event.allDay) return tr("Весь день", "All day");
  return (
    [event.startTime, event.endTime].filter(Boolean).join("–") ||
    tr("Без времени", "No time")
  );
}

function eventDates(event: CalendarEventItem, format: Intl.DateTimeFormat) {
  const first = localDay(event.date);
  let last = first;
  if (event.allDay && event.endDate) {
    last = addDays(localDay(event.endDate), -1);
  } else if (event.endAt && Number.isFinite(Date.parse(event.endAt))) {
    last = localDay(dateKey(new Date(event.endAt)));
  } else if (
    !event.allDay &&
    event.endTime &&
    event.endTime < event.startTime
  ) {
    last = addDays(first, 1);
  }
  return last > first ? format.formatRange(first, last) : format.format(first);
}

const ruWeekdays = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const enWeekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const palette = [
  "#eb9e59",
  "#83b8d4",
  "#b498d3",
  "#8bbba0",
  "#de99a7",
  "#c8ad76",
];

function colorFor(event: CalendarEventItem) {
  if (
    event.calendarColor &&
    /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(event.calendarColor)
  )
    return event.calendarColor;
  let hash = 0;
  for (const char of (event.sourceTitle || "") + "/" + event.calendarName) {
    hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  }
  return palette[hash % palette.length];
}

function eventStyle(event: CalendarEventItem) {
  return { "--event-color": colorFor(event) } as CSSProperties;
}

function CalendarBadge({ event }: { event: CalendarEventItem }) {
  const { tr } = useI18n();
  const source = event.sourceTitle?.trim();
  const calendar = event.calendarName.trim();
  const provider =
    event.provider &&
    { apple: "Apple", google: "Google", ical: "iCal" }[event.provider];
  const includesProvider =
    provider &&
    calendar
      .split(/[^\p{L}\p{N}]+/u)
      .some((word) => word.toLowerCase() === provider.toLowerCase());
  const label =
    [!includesProvider && provider, calendar].filter(Boolean).join(" · ") ||
    source ||
    tr("Календарь", "Calendar");
  return (
    <span
      className="cal-badge"
      title={source && source !== label ? label + " · " + source : label}
    >
      <i />
      {label}
    </span>
  );
}

const videoText =
  /(?:видеозвонок|телемост|онлайн|video|zoom|meet\.google|teams\.microsoft|webex|facetime)/i;
const videoHost =
  /(?:^|\.)(?:meet\.google\.com|zoom\.(?:us|com)|teams\.(?:microsoft\.com|live\.com)|webex\.com|meet\.jit\.si|telemost\.yandex\.(?:ru|com)|facetime\.apple\.com)$/i;

function meetingLink(event: CalendarEventItem) {
  for (const text of [event.conferenceUrl, event.location, event.notes]) {
    const links = text?.match(/https?:\/\/[^\s<>"']+/gi) ?? [];
    for (const match of links) {
      const raw = match.replace(/[),.;]+$/, "");
      if (
        !/^https?:\/\/[^/?#@\s\\]+(?:[/?#]|$)/i.test(raw) ||
        /[\\\x00-\x1f]/.test(raw)
      )
        continue;
      try {
        const url = new URL(raw);
        const known = videoHost.test(url.hostname);
        const isLocation = text === event.location;
        const isConference = text === event.conferenceUrl;
        if (!known && !isLocation && !isConference) continue;
        // The native browser opener accepts HTTPS only. Hosted meeting services support HTTPS.
        if (url.protocol === "http:" && known) url.protocol = "https:";
        if (url.protocol !== "https:" || url.username || url.password) continue;
        return {
          href: url.href,
          video: isConference || known || videoText.test(text ?? ""),
        };
      } catch {
        /* Keep looking if an invitation contains a malformed address. */
      }
    }
  }
  return null;
}

function LocationChip({ location }: { location: string }) {
  const { tr } = useI18n();
  const video = videoText.test(location);
  const Icon = video ? Video : MapPin;
  return (
    <span className="cal-location" title={location}>
      <Icon size={12} />
      <span>
        {video && /^https?:\/\//i.test(location)
          ? tr("Видеозвонок", "Video call")
          : location}
      </span>
    </span>
  );
}

function EventRow({
  event,
  active,
  choose,
}: {
  event: CalendarEventItem;
  active: boolean;
  choose: (event: CalendarEventItem) => void;
}) {
  const { tr } = useI18n();
  return (
    <button
      type="button"
      className="cal-event"
      style={eventStyle(event)}
      aria-description={event.sourceTitle || undefined}
      aria-pressed={active}
      onClick={() => choose(event)}
    >
      <span className="cal-event-time">
        <strong>
          {event.allDay
            ? tr("Весь день", "All day")
            : event.startTime || tr("Без времени", "No time")}
        </strong>
        {!event.allDay && event.endTime && <small>{event.endTime}</small>}
      </span>
      <span className="cal-event-main">
        <strong>{event.title}</strong>
        <span className="cal-event-tags">
          <CalendarBadge event={event} />
          {event.location && <LocationChip location={event.location} />}
          {event.conferenceUrl && !videoText.test(event.location ?? "") && (
            <LocationChip location={tr("Видеозвонок", "Video call")} />
          )}
        </span>
      </span>
      <ChevronRight className="cal-event-chevron" size={14} />
    </button>
  );
}

function formatDuration(
  minutes: number,
  tr: (ru: string, en: string) => string,
) {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (!hours) return rest + tr(" мин", " min");
  return hours + tr(" ч", "h") + (rest ? " " + rest + tr(" мин", "m") : "");
}

function countdown(minutes: number, tr: (ru: string, en: string) => string) {
  const days = Math.floor(minutes / 1440);
  return days
    ? days +
        tr(" д ", "d ") +
        Math.floor((minutes % 1440) / 60) +
        tr(" ч", "h")
    : formatDuration(minutes, tr);
}

function getChangeKinds(tr: (ru: string, en: string) => string) {
  return {
    added: {
      label: tr("Добавлено", "Added"),
      color: "#a7daba",
      background: "#26392d",
    },
    moved: {
      label: tr("Перенесено", "Rescheduled"),
      color: "#accfe9",
      background: "#253442",
    },
    updated: {
      label: tr("Изменено", "Updated"),
      color: "#d7c0e8",
      background: "#362c3e",
    },
    removed: {
      label: tr("Удалено", "Removed"),
      color: "#efb5ad",
      background: "#412d30",
    },
  };
}

function CalendarJournal({
  entries,
  close,
}: {
  entries: CalendarChange[];
  close: () => void;
}) {
  const { tr, locale } = useI18n();
  const changeKinds = getChangeKinds(tr);
  return (
    <Modal title={tr("Журнал изменений", "Changelog")} close={close}>
      {entries.length ? (
        <>
          <button
            type="button"
            className="cal-button"
            onClick={clearCalendarJournal}
          >
            <Trash2 size={14} /> {tr("Очистить журнал", "Clear changelog")}
          </button>
          <ol style={{ listStyle: "none", padding: 0 }}>
            {entries.map((entry) => {
              const kind = changeKinds[entry.type];
              const time =
                entry.type === "moved"
                  ? [entry.oldTime, entry.newTime].filter(Boolean).join(" → ")
                  : (entry.newTime ?? entry.oldTime);
              const stamped = new Date(entry.timestamp);
              return (
                <li
                  key={entry.id}
                  style={{
                    display: "grid",
                    gap: 6,
                    padding: "12px 0",
                    borderTop: "1px solid var(--line)",
                    overflowWrap: "anywhere",
                  }}
                >
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      gap: 8,
                    }}
                  >
                    <span
                      style={{
                        color: kind.color,
                        background: kind.background,
                        borderRadius: 12,
                        padding: "2px 8px",
                        fontSize: 11,
                      }}
                    >
                      {kind.label}
                    </span>
                    <small>
                      <time dateTime={stamped.toISOString()}>
                        {stamped.toLocaleString(formatLocaleTag(locale), {
                          dateStyle: "short",
                          timeStyle: "short",
                        })}
                      </time>
                    </small>
                  </div>
                  <strong>{entry.title}</strong>
                  {time && <span style={{ fontSize: 13 }}>{time}</span>}
                  <small>{entry.calendarName}</small>
                </li>
              );
            })}
          </ol>
        </>
      ) : (
        <p className="cal-placeholder">
          {tr("Изменений пока нет.", "No changes yet.")}
        </p>
      )}
    </Modal>
  );
}

function changeSummary(
  changes: CalendarChange[],
  tr: (ru: string, en: string) => string,
) {
  const changeKinds = getChangeKinds(tr);
  const counts = { added: 0, moved: 0, updated: 0, removed: 0 };
  for (const { type } of changes) counts[type]++;
  const parts = [];
  for (const type of Object.keys(counts) as CalendarChange["type"][]) {
    if (!counts[type]) continue;
    const count = type === "added" ? "+" + counts[type] : counts[type];
    parts.push(count + " " + changeKinds[type].label.toLowerCase());
  }
  return parts.join(", ");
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
  const { tr, locale } = useI18n();
  const localeTag = formatLocaleTag(locale);
  const { fullDate, headingDate, monthName, shortWeekday, clock, shortDate } =
    useMemo(
      () => ({
        fullDate: new Intl.DateTimeFormat(localeTag, {
          weekday: "long",
          day: "numeric",
          month: "long",
          year: "numeric",
        }),
        headingDate: new Intl.DateTimeFormat(localeTag, {
          weekday: "long",
          day: "numeric",
          month: "long",
        }),
        monthName: new Intl.DateTimeFormat(localeTag, { month: "long" }),
        shortWeekday: new Intl.DateTimeFormat(localeTag, { weekday: "short" }),
        clock: new Intl.DateTimeFormat(localeTag, {
          hour: "2-digit",
          minute: "2-digit",
        }),
        shortDate: new Intl.DateTimeFormat(localeTag, {
          day: "numeric",
          month: "long",
        }),
      }),
      [localeTag],
    );
  const weekdays = locale === "en" ? enWeekdays : ruWeekdays;
  const [selected, setSelected] = useState(() => dateKey(new Date()));
  const [mode, setMode] = useState<"week" | "month">("week");
  const [now, setNow] = useState(() => new Date());
  const today = dateKey(now);
  const [eventId, setEventId] = useState("");
  const taskInput = useRef<HTMLInputElement>(null);
  const agendaPanel = useRef<HTMLElement>(null);
  const detailPanel = useRef<HTMLElement>(null);
  const [taskTitle, setTaskTitle] = useState("");
  const [composing, setComposing] = useState(false);
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  const refreshEvents = useRef<() => void>(() => {});
  const [refreshing, setRefreshing] = useState(false);
  const version = useSyncExternalStore(
    subscribeCalendarCache,
    calendarCacheVersion,
  );
  const journal = getCalendarJournal();
  const [journalOpen, setJournalOpen] = useState(false);
  const [dismissed, setDismissed] = useState("");
  const latestChange = journal.entries[0]?.id;
  const openJournal = () => {
    markCalendarJournalRead();
    setJournalOpen(true);
  };
  useEffect(() => {
    if (journalOpen && journal.unread) markCalendarJournalRead();
  }, [journalOpen, journal.unread]);
  const [retry, setRetry] = useState(0);
  const [sourceState, setSourceState] = useState<{
    key: string;
    connected: boolean;
    error: string;
  } | null>(null);
  const [result, setResult] = useState<{
    key: string;
    error: string;
  } | null>(null);
  const dayGrid = useRef<HTMLDivElement>(null);
  const moveFocus = useRef(false);
  const day = localDay(selected);
  const days = calendarDays(day, mode);
  const startDate = dateKey(days[0]);
  const endDate = dateKey(days[days.length - 1]);
  const sourcesKey = revision + "/" + retry;
  const agendaKey = [startDate, endDate, sourcesKey].join("/");
  const inbox = topics.find((topic) => topic.id === "today") ?? topics[0];
  const noteTopic = topics.find((topic) => topic.id === "calls") ?? inbox;

  useEffect(() => {
    let timer: number;
    const tick = () => {
      const current = new Date();
      setNow(current);
      timer = window.setTimeout(tick, 60000 - (current.getTime() % 60000));
    };
    tick();
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    let active = true;
    let debounceTimer: number | undefined;
    let unlisten: (() => void) | undefined;
    const refresh = () => {
      setNow(new Date());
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
    Promise.all([backend.listCalendarSources(), backend.listGoogleAccounts()])
      .then(([sources, accounts]) => {
        if (active)
          setSourceState({
            key: sourcesKey,
            connected: sources.some((s) => s.enabled) || accounts.length > 0,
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
    // Coalesce focus, polling and provider notifications into one follow-up request.
    async function refresh() {
      if (fetching) {
        requested = true;
        return;
      }
      fetching = true;
      setRefreshing(true);
      do {
        requested = false;
        try {
          await cacheScopeReady;
          if (!active) return;
          const accept = initCalendarRequest(startDate, endDate);
          const agenda = await backend.getCalendarAgenda({
            startDate,
            endDate,
          });
          if (active && accept()) {
            writeCalendarRange(
              startDate,
              endDate,
              agenda.events,
              !agenda.warnings.length,
            );
            setResult({
              key: agendaKey,
              error: agenda.warnings.map(calendarError).join(" · "),
            });
          }
        } catch (cause) {
          if (active)
            setResult({ key: agendaKey, error: calendarError(cause) });
        }
      } while (active && requested);
      fetching = false;
      if (active) setRefreshing(false);
    }
    refreshEvents.current = refresh;
    void refresh();
    return () => {
      active = false;
      refreshEvents.current = () => {};
    };
  }, [startDate, endDate, agendaKey]);

  useEffect(() => {
    if (moveFocus.current) {
      dayGrid.current
        ?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')
        ?.focus();
      moveFocus.current = false;
    }
  }, [selected]);

  const items = useMemo(
    () => readCalendarRange(startDate, endDate),
    [version, startDate, endDate],
  );
  const loaded = items !== null || result?.key === agendaKey;
  const error = [
    result?.key === agendaKey && result.error,
    sourceState?.key === sourcesKey && sourceState.error,
  ]
    .filter(Boolean)
    .join(" · ");
  const byDate = useMemo(
    () => groupCalendarEvents(items ?? [], startDate, endDate),
    [items, startDate, endDate],
  );
  const dayEvents = byDate.get(selected) ?? [];
  const detail = dayEvents.find((event) => event.id === eventId);
  const link = detail && meetingLink(detail);
  const tasks = topics.flatMap((topic) =>
    topic.tasks.map((task) => ({
      topic,
      task,
      scheduled: task.source.match(scheduledTask)?.[1],
    })),
  );
  const taskCounts = new Map<string, number>();
  for (const { scheduled } of tasks) {
    const key = scheduled ?? today;
    taskCounts.set(key, (taskCounts.get(key) ?? 0) + 1);
  }
  const dayTasks = tasks.filter(
    ({ scheduled }) => (scheduled ?? today) === selected,
  );
  const showConnect =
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
    const deltas: Record<string, number> = {
      ArrowLeft: -1,
      ArrowRight: 1,
      ArrowUp: -7,
      ArrowDown: 7,
    };
    const delta = deltas[event.key];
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

  const [savedNotes, setSavedNotes] = useState(new Map<string, string>());
  const eventKey = (event: CalendarEventItem) =>
    JSON.stringify([
      event.provider,
      event.sourceTitle,
      event.calendarName,
      event.id,
      event.date,
      event.startTime,
    ]);
  const savedNote = detail && savedNotes.get(eventKey(detail.original));
  function createNote(event: CalendarEventItem) {
    if (!noteTopic) return;
    void save(async () => {
      const attendees = (event as CalendarEventItem & { attendees?: string[] })
        .attendees;
      const body = [
        "# " + event.title,
        "**" +
          eventDates(event, fullDate) +
          " · " +
          eventTime(event, tr) +
          "**",
        event.calendarName,
        attendees?.length &&
          tr("Участники", "Attendees") + " · " + attendees.join(", "),
        event.location,
        event.conferenceUrl,
        event.notes &&
          "## " + tr("Описание", "Description") + "\n\n" + event.notes,
      ]
        .filter(Boolean)
        .join("\n\n");
      const note = await backend.createNote(
        noteTopic.id,
        event.title +
          " · " +
          new Intl.DateTimeFormat(localeTag).format(localDay(event.date)),
        body,
        event.calendarName || tr("Календарь", "Calendar"),
      );
      setSavedNotes((prev) => new Map(prev).set(eventKey(event), note.id));
      await reload();
    });
  }

  function chooseEvent(event: CalendarEventItem) {
    setComposing(false);
    setEventId(event.id);
    requestAnimationFrame(() => {
      detailPanel.current?.focus({ preventScroll: true });
      detailPanel.current?.scrollIntoView({ block: "nearest" });
    });
  }

  function chooseDay(key: string) {
    select(key);
    if (mode !== "month") return;
    requestAnimationFrame(() => {
      const grid = dayGrid.current?.getBoundingClientRect();
      const panel = detailPanel.current?.getBoundingClientRect();
      if (grid && panel && panel.top >= grid.bottom) {
        agendaPanel.current?.scrollIntoView({ block: "start" });
      }
    });
  }

  function composeTask() {
    setEventId("");
    setComposing(true);
    requestAnimationFrame(() => {
      taskInput.current?.focus({ preventScroll: true });
      taskInput.current?.scrollIntoView({ block: "nearest" });
    });
  }
  function cancelTask() {
    setComposing(false);
    setTaskTitle("");
  }

  function movePeriod(direction: number) {
    select(
      dateKey(
        mode === "month"
          ? addMonths(day, direction)
          : addDays(day, direction * 7),
      ),
    );
  }

  const summary = daySummary(dayEvents, now);
  const nowTime = clock.format(now);
  const markerIndex =
    selected === today &&
    mode === "week" &&
    loaded &&
    !showConnect &&
    (!error || dayEvents.length > 0)
      ? dayEvents.filter(
          (event) => event.allDay || (event.visibleStart ?? 0) <= now.getTime(),
        ).length
      : -1;
  const timeZone = new Intl.DateTimeFormat(localeTag, {
    timeZoneName: "shortOffset",
  })
    .formatToParts(day)
    .find((part) => part.type === "timeZoneName")?.value;
  const dayTitle = headingDate.format(day);
  const showTasks = dayTasks.length > 0;
  const canAdd = Boolean(inbox) && !busy;
  const taskComposer = composing ? (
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
          setEventId("");
          await reload();
        });
      }}
    >
      <label>
        {tr("Название задачи", "Task title")}
        <input
          ref={taskInput}
          value={taskTitle}
          required
          disabled={busy}
          onKeyDown={(event) => {
            if (event.key === "Escape") cancelTask();
          }}
          onChange={(event) => setTaskTitle(event.target.value)}
        />
      </label>
      <div className="cal-form-actions">
        <button className="primary" disabled={busy || !taskTitle.trim()}>
          {tr("Добавить", "Add")}
        </button>
        <button
          className="cal-button"
          type="button"
          onClick={cancelTask}
          disabled={busy}
        >
          {tr("Отмена", "Cancel")}
        </button>
      </div>
    </form>
  ) : (
    <button
      type="button"
      className="cal-button cal-add-day"
      disabled={!canAdd}
      onClick={composeTask}
    >
      <Plus size={15} />{" "}
      {tr("Добавить задачу на этот день", "Add task for this day")}
    </button>
  );

  const agenda = (
    <section
      className="cal-agenda-section"
      ref={agendaPanel}
      aria-label={tr("Расписание дня", "Daily schedule")}
    >
      <div className="cal-section-heading">
        <h2>{mode === "week" ? dayTitle : tr("Повестка дня", "Agenda")}</h2>
        {timeZone && (
          <small title={tr("Часовой пояс расписания", "Schedule time zone")}>
            {timeZone}
          </small>
        )}
      </div>
      {!loaded && (
        <p className="loading-pill" role="status">
          {tr("Загружаем расписание…", "Loading schedule…")}
        </p>
      )}
      {loaded && (dayEvents.length > 0 || markerIndex >= 0) && (
        <ul className="cal-agenda">
          {Array.from({ length: dayEvents.length + 1 }, (_, index) => {
            const event = dayEvents[index];
            return (
              <Fragment key={event?.id ?? "end-of-day"}>
                {index === markerIndex && (
                  <li className="cal-now">
                    <span>{nowTime}</span>
                    <i /> {tr("Сейчас", "Now")}
                  </li>
                )}
                {event && (
                  <li>
                    <EventRow
                      event={event}
                      active={event.id === detail?.id}
                      choose={chooseEvent}
                    />
                  </li>
                )}
              </Fragment>
            );
          })}
        </ul>
      )}
      {loaded && !error && !dayEvents.length && (
        <div className="cal-empty">
          <CalendarDays size={24} strokeWidth={1.5} />
          <div>
            <h3>
              {showConnect
                ? tr("Календари не подключены", "No calendars connected")
                : tr("На этот день событий нет", "No events for this day")}
            </h3>
            {showConnect && (
              <button type="button" className="cal-link" onClick={configure}>
                {tr("Подключить календарь", "Connect calendar")}{" "}
                <ArrowUpRight size={13} />
              </button>
            )}
          </div>
        </div>
      )}
    </section>
  );

  const taskList = showTasks && (
    <section
      className="cal-tasks-section"
      aria-label={tr("Задачи на день", "Tasks for the day")}
    >
      <div className="cal-section-heading">
        <h2>
          <ListChecks size={16} /> {tr("Задачи на день", "Tasks for the day")}
        </h2>
        <small>{dayTasks.length}</small>
      </div>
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
              onClick={() =>
                void save(async () => {
                  await backend.toggleTask(topic.id, task.id);
                  await reload();
                })
              }
            >
              <span className="cal-check">
                {task.done && <Check size={12} />}
              </span>
              <span>
                <strong>{task.text}</strong>
                <small>
                  {scheduled
                    ? topic.title
                    : tr("Без даты · ", "No date · ") + topic.title}
                </small>
              </span>
            </button>
            <IconButton
              label={tr("Удалить задачу", "Delete task")}
              disabled={busy}
              onClick={() =>
                void save(async () => {
                  await backend.deleteTask(topic.id, task.id);
                  await reload();
                })
              }
            >
              <Trash2 size={14} />
            </IconButton>
          </li>
        ))}
      </ul>
    </section>
  );

  const dateButtons = (
    <div
      className={mode === "month" ? "cal-month-grid" : "cal-week-strip"}
      ref={dayGrid}
      role="group"
      aria-label={
        mode === "week"
          ? tr("Дни недели", "Days of the week")
          : tr("Дни месяца", "Days of the month")
      }
    >
      {mode === "month" &&
        weekdays.map((name) => (
          <span key={name} className="cal-weekday">
            {name}
          </span>
        ))}
      {days.map((d) => {
        const key = dateKey(d);
        const entries = byDate.get(key) ?? [];
        const colors = Array.from(new Set(entries.map(colorFor)));
        const taskCount = taskCounts.get(key) ?? 0;
        return (
          <button
            type="button"
            key={key}
            className="cal-day"
            data-outside={d.getMonth() !== day.getMonth() || undefined}
            aria-label={
              fullDate.format(d) +
              (loaded ? tr(", событий ", ", events: ") + entries.length : "") +
              (taskCount ? tr(", задач ", ", tasks: ") + taskCount : "")
            }
            aria-pressed={key === selected}
            aria-current={key === today ? "date" : undefined}
            tabIndex={key === selected ? 0 : -1}
            onKeyDown={(event) => navigate(event, d)}
            onClick={() => chooseDay(key)}
          >
            {mode === "week" && (
              <span className="cal-day-name">{shortWeekday.format(d)}</span>
            )}
            <strong className="cal-date-number">{d.getDate()}</strong>
            {taskCount > 0 && (
              <span
                className="cal-task-indicator"
                aria-hidden="true"
                title={tr("Задач на день: ", "Tasks for the day: ") + taskCount}
              >
                <ListChecks size={12} strokeWidth={2.1} />
              </span>
            )}
            {mode === "month" ? (
              <span className="cal-mini-events">
                {entries.slice(0, 3).map((item) => (
                  <span
                    className="cal-mini-event"
                    key={item.id}
                    style={eventStyle(item)}
                    title={eventTime(item, tr) + " · " + item.title}
                  >
                    <i />
                    <span>{item.title}</span>
                  </span>
                ))}
                {entries.length > 3 && (
                  <small>
                    +{entries.length - 3} {tr("ещё", "more")}
                  </small>
                )}
              </span>
            ) : (
              <span className="cal-day-meta">
                <span className="cal-dots">
                  {colors.slice(0, 4).map((color) => (
                    <i
                      className="cal-dot"
                      key={color}
                      style={{ backgroundColor: color }}
                    />
                  ))}
                </span>
                {loaded && <small>{entries.length}</small>}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );

  return (
    <div className="page cal-page">
      <header className="cal-title">
        <h1>
          {monthName.format(day)} <span>{day.getFullYear()}</span>
        </h1>
        <div className="cal-header-actions" style={{ flexWrap: "wrap" }}>
          <button
            type="button"
            className="cal-button"
            aria-haspopup="dialog"
            onClick={openJournal}
          >
            <History size={15} /> {tr("Журнал", "Changelog")}
            {journal.unread > 0 && (
              <span
                aria-label={tr(
                  `Новых изменений: ${journal.unread}`,
                  `New changes: ${journal.unread}`,
                )}
                style={{
                  borderRadius: 12,
                  padding: "1px 6px",
                  color: "#ffffff",
                  background: "#eb8728",
                }}
              >
                {journal.unread}
              </span>
            )}
          </button>
          <button type="button" className="cal-button" onClick={configure}>
            <CalendarRange size={15} /> {tr("Календари", "Calendars")}
          </button>
          <button
            type="button"
            className="primary"
            disabled={!canAdd}
            onClick={composeTask}
          >
            <Plus size={16} /> {tr("Добавить задачу", "Add task")}
          </button>
        </div>
      </header>
      <div className="cal-toolbar">
        <div
          className="cal-mode"
          role="group"
          aria-label={tr("Вид календаря", "Calendar view")}
        >
          <button
            type="button"
            aria-pressed={mode === "week"}
            onClick={() => setMode("week")}
          >
            {tr("Неделя", "Week")}
          </button>
          <button
            type="button"
            aria-pressed={mode === "month"}
            onClick={() => setMode("month")}
          >
            {tr("Месяц", "Month")}
          </button>
        </div>
        <div className="cal-period">
          <IconButton
            label={
              mode === "week"
                ? tr("Предыдущая неделя", "Previous week")
                : tr("Предыдущий месяц", "Previous month")
            }
            onClick={() => movePeriod(-1)}
          >
            <ChevronLeft size={16} />
          </IconButton>
          <button
            type="button"
            className="cal-button"
            onClick={() => select(dateKey(new Date()))}
          >
            {tr("Сегодня", "Today")}
          </button>
          <IconButton
            label={
              mode === "week"
                ? tr("Следующая неделя", "Next week")
                : tr("Следующий месяц", "Next month")
            }
            onClick={() => movePeriod(1)}
          >
            <ChevronRight size={16} />
          </IconButton>
          <IconButton
            label={tr("Обновить календарь", "Refresh calendar")}
            disabled={refreshing}
            onClick={() => refreshEvents.current()}
          >
            <RefreshCw
              size={15}
              className={refreshing ? "cal-refreshing" : undefined}
            />
          </IconButton>
        </div>
      </div>
      {journalOpen && (
        <CalendarJournal
          entries={journal.entries}
          close={() => setJournalOpen(false)}
        />
      )}
      {!journalOpen && journal.unread > 0 && latestChange !== dismissed && (
        <div
          style={{
            display: "flex",
            alignItems: "center",
            flexWrap: "wrap",
            gap: 10,
            marginBottom: 14,
            padding: "6px 10px",
            borderRadius: 10,
            border: "1px solid var(--cal-line)",
            background: "#1d1d21",
            fontSize: 13,
          }}
        >
          <span role="status">
            {tr("Обновлено: ", "Updated: ")}
            {changeSummary(journal.entries.slice(0, journal.unread), tr)}
          </span>
          <button type="button" className="cal-link" onClick={openJournal}>
            {tr("Открыть журнал", "Open changelog")} <ChevronRight size={13} />
          </button>
          <span style={{ marginLeft: "auto" }}>
            <IconButton
              label={tr(
                "Скрыть уведомление об изменениях",
                "Dismiss change notification",
              )}
              onClick={() => setDismissed(latestChange ?? "")}
            >
              <X size={14} />
            </IconButton>
          </span>
        </div>
      )}
      {error && (
        <p className="cal-error" role="alert">
          {error}{" "}
          <button type="button" onClick={() => setRetry((n) => n + 1)}>
            {tr("Повторить", "Retry")}
          </button>
        </p>
      )}
      {mode === "week" && dateButtons}
      <div className={"cal-columns cal-" + mode}>
        <div className="cal-day-content">
          {mode === "month" ? (
            dateButtons
          ) : (
            <>
              {agenda}
              {taskList}
            </>
          )}
        </div>
        <aside
          className="cal-focus"
          ref={detailPanel}
          tabIndex={-1}
          aria-label={
            detail
              ? tr("Детали встречи", "Event details")
              : tr("Выбранный день", "Selected day")
          }
        >
          {detail ? (
            <div className="cal-detail" style={eventStyle(detail)}>
              <div className="cal-detail-top">
                <CalendarBadge event={detail} />
                <IconButton
                  label={tr("Вернуться к сводке дня", "Back to day summary")}
                  onClick={() => setEventId("")}
                >
                  <X size={15} />
                </IconButton>
              </div>
              <h2>{detail.title}</h2>
              <p>
                <CalendarDays size={15} />{" "}
                {eventDates(detail.original, headingDate)}
              </p>
              <p>
                <Clock3 size={15} /> {eventTime(detail.original, tr)}{" "}
                {detail.allDay ? "" : timeZone}
              </p>
              {detail.location && <LocationChip location={detail.location} />}
              {link && (
                <button
                  type="button"
                  className="cal-link cal-open-meeting"
                  title={link.href}
                  onClick={() =>
                    void backend
                      .openExternalUrl(link.href)
                      .catch(() =>
                        report(
                          tr(
                            "Не удалось открыть ссылку.",
                            "Could not open the link.",
                          ),
                        ),
                      )
                  }
                >
                  {link.video ? <Video size={14} /> : <MapPin size={14} />}
                  {link.video
                    ? tr("Присоединиться к видеозвонку", "Join video call")
                    : tr("Открыть место", "Open location")}
                  <ArrowUpRight size={13} />
                </button>
              )}
              {detail.notes && (
                <div className="cal-detail-notes">{detail.notes}</div>
              )}
              <div className="cal-detail-actions">
                <button
                  type="button"
                  className="primary"
                  disabled={!noteTopic || busy}
                  style={{ color: "#ffffff" }}
                  onClick={() =>
                    savedNote && noteTopic
                      ? open(noteTopic.id, savedNote)
                      : createNote(detail.original)
                  }
                >
                  <SquarePen size={15} />{" "}
                  {savedNote
                    ? tr("Сохранено · Открыть", "Saved · Open")
                    : tr("В память", "Save to memory")}
                </button>
                <button
                  type="button"
                  className="cal-button"
                  disabled={busy}
                  onClick={() =>
                    ask(
                      tr(
                        "Помоги подготовиться к встрече «" +
                          detail.title +
                          "» " +
                          eventDates(detail.original, fullDate) +
                          ", " +
                          eventTime(detail.original, tr) +
                          ". Найди в моей памяти связанные заметки и открытые задачи.",
                        'Help me prepare for the meeting "' +
                          detail.title +
                          '" on ' +
                          eventDates(detail.original, fullDate) +
                          ", " +
                          eventTime(detail.original, tr) +
                          ". Find related notes and open tasks in my memory.",
                      ),
                    )
                  }
                >
                  <MessageCircle size={15} />{" "}
                  {tr(
                    `Спросить ${APP_NAME} о встрече`,
                    `Ask ${APP_NAME} about this meeting`,
                  )}
                </button>
              </div>
            </div>
          ) : (
            <>
              <div className="cal-summary">
                <div className="cal-summary-heading">
                  <span className="cal-summary-icon">
                    <CalendarDays size={18} strokeWidth={1.6} />
                  </span>
                  <div>
                    <small>
                      {selected === today
                        ? tr("Сегодня", "Today")
                        : shortWeekday.format(day)}
                    </small>
                    <h2>{shortDate.format(day)}</h2>
                  </div>
                </div>
                <dl className="cal-stats">
                  <div>
                    <dt>{tr("Событий", "Events")}</dt>
                    <dd>
                      {loaded && (!error || dayEvents.length)
                        ? dayEvents.length
                        : "—"}
                    </dd>
                  </div>
                  <div>
                    <dt>{tr("На встречах", "In meetings")}</dt>
                    <dd>
                      {loaded && (!error || dayEvents.length)
                        ? formatDuration(summary.duration, tr)
                        : "—"}
                    </dd>
                  </div>
                </dl>
                {summary.next && (
                  <div className="cal-next">
                    <small>
                      <Clock3 size={13} /> {tr("Через", "In")}{" "}
                      {countdown(summary.next.minutes, tr)}
                    </small>
                    <button
                      type="button"
                      onClick={() => {
                        if (summary.next) chooseEvent(summary.next.event);
                      }}
                    >
                      {summary.next.event.title} <ChevronRight size={13} />
                    </button>
                  </div>
                )}
                {taskComposer}
              </div>
              {mode === "month" && (
                <>
                  {agenda}
                  {taskList}
                </>
              )}
            </>
          )}
        </aside>
      </div>
    </div>
  );
}
