import { invoke } from "@tauri-apps/api/core";
import type { CalendarEventItem } from "./model";

export type CalendarChangeType = "added" | "moved" | "updated" | "removed";
export interface CalendarChange {
  id: string;
  timestamp: number;
  type: CalendarChangeType;
  title: string;
  oldTime: string | null;
  newTime: string | null;
  calendarName: string;
}

interface Range {
  start: string;
  end: string;
}

interface Snapshot extends Range {
  // A partial response may contribute events but never establishes a diff baseline.
  baseline: CalendarEventItem[] | null;
}
interface Cache {
  ranges: Snapshot[];
  events: CalendarEventItem[];
  journal: { entries: CalendarChange[]; unread: number };
}

// A native process can open a different vault at launch while retaining the same
// WebView origin. Never read cached personal data until its namespace is known.
const native = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
let pending = native;
let scope: string | null = native ? null : "";

export const cacheScopeReady: Promise<void> = native
  ? invoke<{ vault_path: string }>("get_snapshot")
      .then(({ vault_path }) => {
        if (vault_path) scope = encodeURIComponent(vault_path);
      })
      .catch(() => {
        /* Network and UI can still use the in-memory cache. */
      })
      .finally(() => {
        pending = false;
        state = undefined;
        version++;
        for (const notify of listeners) notify();
      })
  : Promise.resolve();

export function cacheScopePending() {
  return pending;
}

export function setCacheScope(vaultPath: string | null) {
  if (!native) return;
  const next = vaultPath ? encodeURIComponent(vaultPath) : null;
  if (next === scope && !pending) return;
  scope = next;
  pending = false;
  state = undefined;
  version++;
  for (const notify of listeners) notify();
}

export function cacheStorageKey(key: string) {
  if (scope === null) return null;
  return scope ? key + ".vault." + scope : key;
}

const storageKey = "bandito.calendar.cache.v1";
const rangeLimit = 32;
const journalLimit = 100;
const listeners = new Set<() => void>();
let version = 0;
let state: Cache | undefined;

function cache(): Cache {
  if (!state) {
    try {
      const key = cacheStorageKey(storageKey);
      const stored = key && JSON.parse(localStorage.getItem(key) ?? "null");
      if (
        Array.isArray(stored?.ranges) &&
        Array.isArray(stored.events) &&
        Array.isArray(stored.journal?.entries) &&
        Number.isInteger(stored.journal.unread)
      )
        state = stored;
    } catch {
      // Storage may be disabled or contain an interrupted/obsolete entry.
    }
    state ??= { ranges: [], events: [], journal: { entries: [], unread: 0 } };
  }
  return state;
}

function intersects(first: Range, second: Range) {
  return first.start <= second.end && second.start <= first.end;
}

function instant(value?: string | null) {
  if (!value) return null;
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? ms : null;
}

const civilDate = new Intl.DateTimeFormat("sv-SE", {
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
});
function shiftDate(date: string, days: number) {
  // Advance the civil date independent of the local daylight-saving transition.
  const value = new Date(date + "T00:00:00Z");
  value.setUTCDate(value.getUTCDate() + days);
  return value.toISOString().slice(0, 10);
}

function eventRange(event: CalendarEventItem): Range {
  if (event.allDay) {
    const end =
      event.endDate && event.endDate > event.date
        ? shiftDate(event.endDate, -1)
        : event.date;
    return { start: event.date, end };
  }
  const start = instant(event.startAt);
  const end = instant(event.endAt);
  const first = start === null ? event.date : civilDate.format(start);
  if (end !== null) {
    return {
      start: first,
      end: civilDate.format(Math.max(start ?? end - 1, end - 1)),
    };
  }
  const overnight =
    event.endTime &&
    event.endTime !== "00:00" &&
    event.endTime < event.startTime;
  return { start: first, end: overnight ? shiftDate(first, 1) : first };
}

function eventKey(event: CalendarEventItem) {
  return JSON.stringify([event.provider, event.sourceTitle, event.id]);
}

function indexed(items: CalendarEventItem[]) {
  return new Map(items.map((item) => [eventKey(item), item]));
}

function emit() {
  const data = cache();
  // If a big feed exhausts localStorage, keep all data in memory and persist
  // as many recent ranges as fit. Always try to retain the user's journal.
  let saved = data;
  const key = cacheStorageKey(storageKey);
  while (key) {
    try {
      localStorage.setItem(key, JSON.stringify(saved));
      break;
    } catch {
      if (!saved.ranges.length) break;
      const ranges = saved.ranges.slice(Math.ceil(saved.ranges.length / 2));
      saved = { ...saved, ranges, events: withinRanges(saved.events, ranges) };
    }
  }
  version++;
  for (const notify of listeners) notify();
}

function withinRanges(items: CalendarEventItem[], ranges: Range[]) {
  return items.filter((item) => {
    const span = eventRange(item);
    return ranges.some((range) => intersects(span, range));
  });
}

export function subscribeCalendarCache(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function calendarCacheVersion() {
  return version;
}

export function readCalendarRange(start: string, end: string) {
  const data = cache();
  const range = { start, end };
  if (!data.ranges.some((entry) => intersects(entry, range))) return null;
  return withinRanges(data.events, [range]);
}

// Components may request overlapping ranges concurrently. Keep only completed
// request stamps, so abandoned requests never block a subsequent read.
let requestSequence = 0;
const completed = new Map<string, Range & { sequence: number }>();
export function initCalendarRequest(start: string, end: string) {
  const sequence = ++requestSequence;
  const range = { start, end };
  return () => {
    for (const entry of completed.values()) {
      if (entry.sequence > sequence && intersects(entry, range)) return false;
    }
    const key = start + "/" + end;
    completed.delete(key);
    completed.set(key, { ...range, sequence });
    if (completed.size > rangeLimit)
      completed.delete(completed.keys().next().value!);
    return true;
  };
}

function sameTime(a: CalendarEventItem, b: CalendarEventItem) {
  return (
    a.allDay === b.allDay &&
    a.date === b.date &&
    a.startTime === b.startTime &&
    a.endTime === b.endTime &&
    instant(a.startAt) === instant(b.startAt) &&
    instant(a.endAt) === instant(b.endAt) &&
    (a.endDate ?? "") === (b.endDate ?? "")
  );
}

function displayTime(event: CalendarEventItem) {
  const formatDay = (date: string) => date.split("-").reverse().join(".");
  const span = eventRange(event);
  if (event.allDay) {
    return (
      (span.start === span.end
        ? formatDay(span.start)
        : formatDay(span.start) + " – " + formatDay(span.end)) + " · весь день"
    );
  }
  const end = instant(event.endAt);
  const endDay = end === null ? span.end : civilDate.format(end);
  const finish =
    endDay === span.start
      ? event.endTime
      : formatDay(endDay) + " " + event.endTime;
  return (
    formatDay(span.start) +
    " " +
    event.startTime +
    (finish ? " – " + finish : "")
  );
}

interface Delta {
  before?: CalendarEventItem;
  after?: CalendarEventItem;
  type: CalendarChangeType;
}

// Some native providers include the occurrence start in their row ID. For
// EventKit retain the stable series ID. Hashed Google/iCal IDs expose no UID.
function occurrenceGroup(event: CalendarEventItem) {
  const appleSeries =
    event.provider === "apple" &&
    /^(.*):-?\d+:\d{4}-\d{2}-\d{2}$/.exec(event.id);
  if (appleSeries) return JSON.stringify(["apple", appleSeries[1]]);
  return null;
}

function unmatchedGroups(items: Map<string, CalendarEventItem>) {
  const groups = new Map<string, CalendarEventItem[]>();
  for (const item of items.values()) {
    const group = occurrenceGroup(item);
    if (group !== null) {
      const members = groups.get(group) ?? [];
      members.push(item);
      groups.set(group, members);
    }
  }
  return groups;
}

function diff(previous: CalendarEventItem[], fresh: CalendarEventItem[]) {
  const oldItems = indexed(previous);
  const newItems = indexed(fresh);
  const changes: Delta[] = [];
  for (const [key, after] of newItems) {
    const before = oldItems.get(key);
    if (!before) continue;
    if (!sameTime(before, after))
      changes.push({ type: "moved", before, after });
    else if (
      before.title !== after.title ||
      (before.location ?? "") !== (after.location ?? "")
    )
      changes.push({ type: "updated", before, after });
    oldItems.delete(key);
    newItems.delete(key);
  }
  const missing = unmatchedGroups(oldItems);
  for (const [key, added] of unmatchedGroups(newItems)) {
    const removed = missing.get(key);
    if (
      added.length !== 1 ||
      removed?.length !== 1 ||
      sameTime(removed[0], added[0])
    )
      continue;
    changes.push({ type: "moved", before: removed[0], after: added[0] });
    oldItems.delete(eventKey(removed[0]));
    newItems.delete(eventKey(added[0]));
  }
  for (const after of newItems.values()) changes.push({ type: "added", after });
  for (const before of oldItems.values())
    changes.push({ type: "removed", before });
  return changes;
}

export function writeCalendarRange(
  start: string,
  end: string,
  items: CalendarEventItem[],
  complete = true,
): CalendarChange[] {
  if (pending) {
    void cacheScopeReady.then(() =>
      writeCalendarRange(start, end, items, complete),
    );
    return [];
  }
  const data = cache();
  const range = { start, end };
  const previous = data.ranges.find(
    (entry) => entry.start === start && entry.end === end,
  );
  const fresh = [...indexed(items).values()];
  const changes =
    complete && previous?.baseline ? diff(previous.baseline, fresh) : [];
  const events = indexed(data.events);
  if (complete) {
    for (const [key, item] of events) {
      if (intersects(eventRange(item), range)) events.delete(key);
    }
  }
  for (const event of fresh) events.set(eventKey(event), event);

  // Advance overlapping baselines for changes already recorded. A cold read
  // never consumes another range's baseline, and the next poll won't log twice.
  const ranges = data.ranges.filter((entry) => entry !== previous);
  for (const entry of ranges) {
    if (!changes.length || !entry.baseline || !intersects(range, entry))
      continue;
    const baseline = indexed(entry.baseline);
    for (const { before, after } of changes) {
      if (before) baseline.delete(eventKey(before));
      if (after && intersects(eventRange(after), entry))
        baseline.set(eventKey(after), after);
    }
    entry.baseline = [...baseline.values()];
  }
  ranges.push({
    ...range,
    baseline: complete ? fresh : (previous?.baseline ?? null),
  });
  data.ranges = ranges.slice(-rangeLimit);
  data.events = withinRanges([...events.values()], data.ranges);
  const timestamp = Date.now();
  const additions = changes.map(
    ({ type, before, after }, index): CalendarChange => {
      const event = after ?? before!;
      return {
        id: timestamp + "/" + version + "/" + index + "/" + eventKey(event),
        timestamp,
        type,
        title: event.title,
        calendarName: event.calendarName,
        oldTime: before ? displayTime(before) : null,
        newTime: after ? displayTime(after) : null,
      };
    },
  );
  if (additions.length) {
    data.journal = {
      entries: [...additions, ...data.journal.entries].slice(0, journalLimit),
      unread: Math.min(journalLimit, data.journal.unread + additions.length),
    };
  }
  emit();
  return additions;
}

export function getCalendarJournal() {
  return cache().journal;
}

export function markCalendarJournalRead() {
  if (pending) {
    void cacheScopeReady.then(markCalendarJournalRead);
    return;
  }
  const data = cache();
  if (!data.journal.unread) return;
  data.journal = { ...data.journal, unread: 0 };
  emit();
}

export function clearCalendarJournal() {
  if (pending) {
    void cacheScopeReady.then(clearCalendarJournal);
    return;
  }
  cache().journal = { entries: [], unread: 0 };
  emit();
}
