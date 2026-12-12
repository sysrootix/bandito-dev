import { Sparkles } from "lucide-react";
import { dailyStats } from "../lib/briefing";
import { useI18n } from "../lib/i18n";
import type { CalendarEventItem } from "../lib/model";
import type { MemoryEntry } from "./MemoryNotes";

export function BriefingCard({
  events,
  now,
  entries,
  tasks,
  prepare,
  canPrepare,
  select,
}: {
  events?: CalendarEventItem[] | null;
  now: string;
  entries: MemoryEntry[];
  tasks: number;
  prepare: (question: string) => void;
  canPrepare: boolean;
  select: (topic: string, id: string) => void;
}) {
  const { tr } = useI18n();
  const evening = now >= "17:00";
  const { unread, meetings, next } = dailyStats(events, now);
  const stats = [
    tr("События", "Events") + " · " + (meetings ?? "—"),
    tr("Непрочитано в кеше", "Cached unread") + " · " + (unread ?? "—"),
    tr("Открытые задачи", "Open tasks") + " · " + tasks,
  ].join("   /   ");
  const meeting = next && next.startTime + " · " + next.title;
  function brief() {
    const prompt = evening
      ? tr(
          "Подведи краткий итог дня и предложи, что перенести на завтра.",
          "Recap today briefly and suggest what to carry over to tomorrow.",
        )
      : tr(
          "Составь краткий план дня и назови три приоритета.",
          "Brief me on today and suggest three priorities.",
        );
    // Only counts and times go into the prompt. The assistant retrieves notes in its own scope.
    prepare(
      [
        prompt,
        stats,
        next && tr("Следующая встреча в ", "Next meeting at ") + next.startTime,
        tr(
          "Учти последние доступные заметки и задачи. Не выдумывай факты.",
          "Use recent accessible notes and tasks. Do not invent details.",
        ),
      ]
        .filter(Boolean)
        .join("\n"),
    );
  }
  return (
    <section
      className="mh-panel"
      style={{
        display: "flex",
        alignItems: "center",
        flexWrap: "wrap",
        gap: 12,
        padding: "14px 18px",
        marginBlock: 12,
      }}
    >
      <div style={{ flex: "1 1 280px", minWidth: 0 }}>
        <strong>{tr("Сегодня", "Today")}</strong>{" "}
        <small className="muted">{stats}</small>
        {meeting && <div style={{ overflowWrap: "anywhere" }}>{meeting}</div>}
        <div style={{ display: "flex", gap: 12, marginTop: 4 }}>
          {entries.slice(0, 2).map(({ note, topic }) => (
            <button
              type="button"
              key={note.id}
              className="mh-link"
              style={{
                display: "block",
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
              onClick={() => select(topic.id, note.id)}
            >
              {note.title}
            </button>
          ))}
        </div>
      </div>
      <button
        type="button"
        className="primary"
        style={{ color: "#ffffff" }}
        disabled={!canPrepare}
        onClick={brief}
      >
        <Sparkles size={15} />
        {tr("AI-выжимка дня", "AI Daily Brief")}
      </button>
    </section>
  );
}
