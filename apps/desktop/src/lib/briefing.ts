import { cacheStorageKey } from "./calendarCache";
import { configureMailStorage, getCachedMailPage } from "./mailCache";
import type { CalendarEventItem } from "./model";

configureMailStorage(cacheStorageKey);

export function dailyStats(
  events: CalendarEventItem[] | null | undefined,
  now: string,
) {
  const messages = getCachedMailPage("all", "")?.messages;
  return {
    unread: messages?.filter((message) => message.unread).length,
    meetings: events?.length,
    next: events?.find((event) => !event.allDay && event.startTime > now),
  };
}
