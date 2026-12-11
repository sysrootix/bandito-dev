import {
  BarChart3,
  BookOpen,
  CalendarDays,
  KeyRound,
  Layers3,
  ListChecks,
  Mail,
  Workflow,
} from "lucide-react";
import type { MemoryTab } from "../components/Memory";
import { tr, type Locale } from "./i18n";
import type { Topic } from "./model";

export const sections = [
  { id: "memory", title: "Память", titleEn: "Memory", icon: Layers3 },
  { id: "topics", title: "Темы", titleEn: "Topics", icon: BookOpen },
  { id: "mail", title: "Почта", titleEn: "Mail", icon: Mail },
  { id: "calendar", title: "Календарь", titleEn: "Calendar", icon: CalendarDays },
  { id: "links", title: "Связи", titleEn: "Connections", icon: Workflow },
  { id: "usage", title: "Использование", titleEn: "Usage", icon: BarChart3 },
  { id: "passwords", title: "Пароли", titleEn: "Passwords", icon: KeyRound },
  { id: "tasks", title: "Задачи", titleEn: "Tasks", icon: ListChecks },
] as const;
export type Section = (typeof sections)[number]["id"] | "settings";
export type SettingsTab = "profile" | "appearance" | "storage" | "models";

export function sectionTitle(id: Section, locale?: Locale): string {
  if (id === "settings") return tr("Настройки", "Settings", locale);
  const section = sections.find((item) => item.id === id);
  return section
    ? tr(section.title, section.titleEn, locale)
    : tr("Настройки", "Settings", locale);
}

export interface ConversationRef {
  scope: string;
  id: string;
}

interface Destination {
  settingsTab?: SettingsTab;
  conversation?: ConversationRef;
  view: Section;
  topicId: string;
  focusNote: string;
  memoryTab: MemoryTab;
}

export const home: Destination = {
  view: "memory",
  topicId: "",
  focusNote: "",
  memoryTab: "overview",
};
interface Navigation {
  current: Destination;
  backStack: Destination[];
  forwardStack: Destination[];
}
export const initialNavigation: Navigation = {
  current: home,
  backStack: [],
  forwardStack: [],
};
type Action =
  | { type: "identify-chat"; conversation: ConversationRef }
  | { type: "visit"; at: Destination; fromConversation?: ConversationRef }
  | { type: "back" | "forward" }
  | { type: "refresh"; topics: Topic[] };

function same(a: Destination, b: Destination) {
  return (
    a.view === b.view &&
    a.settingsTab === b.settingsTab &&
    a.topicId === b.topicId &&
    a.focusNote === b.focusNote &&
    a.memoryTab === b.memoryTab &&
    a.conversation?.scope === b.conversation?.scope &&
    a.conversation?.id === b.conversation?.id
  );
}

export function navigate(state: Navigation, action: Action): Navigation {
  const { current, backStack, forwardStack } = state;
  switch (action.type) {
    case "identify-chat":
      if (current.view !== "memory" || current.memoryTab !== "chat")
        return state;
      return {
        ...state,
        current: {
          ...current,
          topicId: "",
          focusNote: "",
          conversation: action.conversation,
        },
      };
    case "visit": {
      const previous =
        current.view === "memory" &&
        current.memoryTab === "chat" &&
        action.fromConversation
          ? { ...current, conversation: action.fromConversation }
          : current;
      return same(previous, action.at)
        ? state
        : {
            current: action.at,
            backStack: [...backStack, previous],
            forwardStack: [],
          };
    }
    case "back": {
      const at = backStack.at(-1);
      return at
        ? {
            current: at,
            backStack: backStack.slice(0, -1),
            forwardStack: [...forwardStack, current],
          }
        : state;
    }
    case "forward": {
      const at = forwardStack.at(-1);
      return at
        ? {
            current: at,
            forwardStack: forwardStack.slice(0, -1),
            backStack: [...backStack, current],
          }
        : state;
    }
    case "refresh": {
      // A sync or deletion can remove a note while another view is open.
      const topics = new Map(action.topics.map((t) => [t.id, t]));
      function exists(at: Destination) {
        if (!at.topicId) return true;
        const topic = topics.get(at.topicId);
        return (
          !!topic &&
          (!at.focusNote || topic.notes.some((n) => n.id === at.focusNote))
        );
      }
      let at = current;
      if (!exists(current)) {
        if (current.view === "topics" && !topics.has(current.topicId))
          at = home;
        else if (current.view === "topics")
          at = {
            ...current,
            focusNote: "",
          };
        else at = { ...current, topicId: "", focusNote: "" };
      }
      const compact = (stack: Destination[]) => {
        const valid: Destination[] = [];
        for (const entry of stack) {
          const previous = valid.at(-1);
          if (exists(entry) && !(previous && same(previous, entry)))
            valid.push(entry);
        }
        if (valid.length && same(valid[valid.length - 1], at)) valid.pop();
        return valid;
      };
      return {
        current: at,
        backStack: compact(backStack),
        forwardStack: compact(forwardStack),
      };
    }
  }
}

// Trackpad momentum can continue beyond the cooldown. Re-arm only after
// a quiet interval, so one continuous swipe makes at most one transition.
export function listenForHistorySwipe(
  move: (forward: boolean) => boolean,
  preview: (forward: boolean, progress: number) => void,
) {
  let hideTimer: ReturnType<typeof setTimeout>;
  function resetPreview() {
    clearTimeout(hideTimer);
    distance = 0;
    preview(false, 0);
  }
  let distance = 0,
    lastEvent = -Infinity,
    lastMove = -Infinity,
    consumed = false;
  const onWheel = (event: WheelEvent) => {
    const now = event.timeStamp;
    if (now - lastEvent > 180) {
      distance = 0;
      consumed = false;
    }
    lastEvent = now;
    const target = event.target;
    if (
      !(target instanceof Element) ||
      event.ctrlKey ||
      event.shiftKey ||
      document.querySelector("dialog[open]") ||
      target.closest("input,textarea,select,[contenteditable=true]") ||
      Math.abs(event.deltaX) <= Math.abs(event.deltaY) * 1.6
    ) {
      resetPreview();
      return;
    }
    for (let node: Element | null = target; node; node = node.parentElement) {
      if (
        node.scrollWidth > node.clientWidth &&
        /^(auto|scroll)$/.test(getComputedStyle(node).overflowX)
      ) {
        resetPreview();
        return;
      }
    }
    if (event.cancelable) event.preventDefault();
    if (consumed || now - lastMove < 500) return;
    const dx =
      event.deltaX *
      (event.deltaMode === 1
        ? 16
        : event.deltaMode === 2
          ? window.innerWidth
          : 1);
    if (distance * dx < 0) distance = 0;
    distance += dx;
    const progress = Math.min(Math.abs(distance) / 80, 1);
    preview(distance > 0, progress);
    clearTimeout(hideTimer);
    hideTimer = setTimeout(resetPreview, progress === 1 ? 90 : 180);
    if (progress < 1) return;
    consumed = true;
    if (move(distance > 0)) lastMove = now;
  };
  window.addEventListener("wheel", onWheel, { passive: false });
  return () => {
    clearTimeout(hideTimer);
    window.removeEventListener("wheel", onWheel);
  };
}
