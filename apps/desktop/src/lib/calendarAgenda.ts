import type { CalendarEventItem } from "./model";
import { addDays, dateKey, localDay } from "./calendarDate";

export interface DayEvent extends CalendarEventItem {
  original: CalendarEventItem;
  originalStart: number | null;
  visibleStart: number | null;
  visibleEnd: number | null;
}

function wallTime(day: Date, time: string) {
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(time)) return null;
  const [hours, minutes] = time.split(":").map(Number);
  return new Date(
    day.getFullYear(),
    day.getMonth(),
    day.getDate(),
    hours,
    minutes,
  ).getTime();
}

function timestamp(value?: string | null) {
  if (!value) return null;
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? ms : null;
}

function localClock(timestamp: number) {
  const date = new Date(timestamp);
  return (
    String(date.getHours()).padStart(2, "0") +
    ":" +
    String(date.getMinutes()).padStart(2, "0")
  );
}

function bounds(event: CalendarEventItem) {
  if (event.allDay) return { start: null, end: null };
  const day = localDay(event.date);
  const start = timestamp(event.startAt) ?? wallTime(day, event.startTime);
  const exactEnd = timestamp(event.endAt);
  let end = exactEnd ?? wallTime(day, event.endTime);
  // Earlier payloads contain only HH:mm. A clock after midnight belongs to the next civil day.
  if (exactEnd === null && end !== null && start !== null && end < start) {
    end = wallTime(addDays(day, 1), event.endTime);
  }
  return { start, end };
}

export function groupCalendarEvents(
  events: CalendarEventItem[],
  rangeStart: string,
  rangeEnd: string,
) {
  const byDate = new Map<string, DayEvent[]>();
  for (const event of events) {
    const { start, end } = bounds(event);
    const first = start === null ? event.date : dateKey(new Date(start));
    let last = first;
    if (event.allDay && event.endDate && event.endDate > first) {
      last = dateKey(addDays(localDay(event.endDate), -1));
    } else if (start !== null && end !== null && end > start) {
      last = dateKey(new Date(end - 1));
    }
    let key = first > rangeStart ? first : rangeStart;
    let day = localDay(key);
    while (key <= last && key <= rangeEnd) {
      const next = addDays(day, 1);
      const midnight = new Date(
        day.getFullYear(),
        day.getMonth(),
        day.getDate(),
      ).getTime();
      const nextMidnight = new Date(
        next.getFullYear(),
        next.getMonth(),
        next.getDate(),
      ).getTime();
      const visibleStart = start === null ? null : Math.max(start, midnight);
      const visibleEnd = end === null ? null : Math.min(end, nextMidnight);
      const entry: DayEvent = {
        ...event,
        date: key,
        original: event,
        originalStart: start,
        visibleStart,
        visibleEnd,
        startTime:
          visibleStart === null ? event.startTime : localClock(visibleStart),
        endTime:
          visibleEnd === null
            ? event.endTime
            : visibleEnd === nextMidnight
              ? "24:00"
              : localClock(visibleEnd),
      };
      const group = byDate.get(key);
      if (group) group.push(entry);
      else byDate.set(key, [entry]);
      day = next;
      key = dateKey(next);
    }
  }
  for (const group of byDate.values()) {
    group.sort(
      (a, b) =>
        Number(b.allDay) - Number(a.allDay) ||
        (a.visibleStart ?? 0) - (b.visibleStart ?? 0) ||
        a.title.localeCompare(b.title, "ru"),
    );
  }
  return byDate;
}

export function daySummary(events: DayEvent[], now: Date) {
  let occupiedUntil = -Infinity;
  let duration = 0;
  let next: { event: DayEvent; minutes: number } | undefined;
  let nextStart = Infinity;
  const time = now.getTime();
  for (const event of events) {
    const { originalStart, visibleStart, visibleEnd } = event;
    if (visibleStart === null) continue;
    if (
      originalStart !== null &&
      originalStart > time &&
      originalStart < nextStart
    ) {
      nextStart = originalStart;
      next = { event, minutes: Math.ceil((originalStart - time) / 60000) };
    }
    if (visibleEnd === null) continue;
    duration += Math.max(0, visibleEnd - Math.max(visibleStart, occupiedUntil));
    occupiedUntil = Math.max(occupiedUntil, visibleEnd);
  }
  return { duration: Math.round(duration / 60000), next };
}
