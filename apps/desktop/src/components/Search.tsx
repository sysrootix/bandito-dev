import { useState, useEffect, useMemo, useRef } from "react";
import { Search as Glass, FileText, ArrowUpRight } from "lucide-react";
import { useNoteSearch } from "../lib/backend";
import { useI18n } from "../lib/i18n";
import type { SearchHit, Topic } from "../lib/model";
import { errorMessage, Modal, TopicIcon } from "./shared";
import { plainSnippet } from "./MarkdownView";

export function Search({
  topics,
  close,
  open,
}: {
  topics: Topic[];
  close: () => void;
  open: (id: string, note?: string) => void;
}) {
  const { tr } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(30);
  const [active, setActive] = useState(0);
  const selected = useRef<HTMLButtonElement>(null);
  const needle = query.trim().toLowerCase();
  const { hits, pending, error } = useNoteSearch(topics, query, limit + 1);
  const filtered = useMemo(() => topics.filter((t) =>
    t.title.toLowerCase().includes(needle),
  ), [topics, needle]);
  const displayedHits = useMemo(() => {
    if (needle) return hits.slice(0, limit);
    const notes: SearchHit[] = [];
    for (const t of topics) {
      for (const n of t.notes) {
        notes.push({
          topic_id: t.id,
          topic_title: t.title,
          note_id: n.id,
          title: n.title,
          snippet: n.body.slice(0, 160),
        });
        if (notes.length === limit) return notes;
      }
    }
    return notes;
  }, [topics, needle, hits, limit]);
  const hasMore = needle ? hits.length > limit :
    topics.reduce((total, t) => total + t.notes.length, 0) > limit;
  const count = filtered.length + displayedHits.length;
  const index = Math.min(active, count - 1);
  useEffect(() => {
    selected.current?.scrollIntoView?.({ block: "nearest" });
  }, [index]);
  const highlight = (i: number) => i === index ? {
    ref: selected,
    "aria-current": true,
    style: { background: "var(--active)", outline: "1px solid var(--accent)" },
  } : {};
  const pick = (id: string, note?: string) => {
    close();
    open(id, note);
  };
  return (
    <Modal
      title={tr("Быстрый поиск", "Quick search")}
      close={close}
      initialFocus={input}
    >
      <label className="search-input">
        <Glass size={18} />
        <input
          ref={input}
          aria-label={tr("Найти тему или запись", "Find a topic or note")}
          placeholder={tr("Найти тему или запись…", "Find a topic or note…")}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setLimit(30);
            setActive(0);
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || !count) return;
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setActive((index + (e.key === "ArrowDown" ? 1 : -1) + count) % count);
            } else if (e.key === "Enter") {
              e.preventDefault();
              const topic = filtered[index];
              const hit = displayedHits[index - filtered.length];
              if (topic) pick(topic.id);
              else if (hit) pick(hit.topic_id, hit.note_id);
            }
          }}
        />
      </label>
      <div className="search-results">
        {filtered.map((t, i) => (
          <button {...highlight(i)} key={t.id} className="result" onClick={() => pick(t.id)}>
            <TopicIcon topic={t} />
            <span>
              {t.title}
              <small>{tr("Тема", "Topic")}</small>
            </span>
            <ArrowUpRight size={15} />
          </button>
        ))}
        {displayedHits.map((h, i) => (
          <button
            {...highlight(filtered.length + i)}
            key={h.topic_id + "/" + h.note_id}
            className="result"
            onClick={() => pick(h.topic_id, h.note_id)}
          >
            <FileText size={19} />
            <span>
              {h.title}
              <small>
                {h.topic_title} · {plainSnippet(h.snippet, 110)}
              </small>
            </span>
            <ArrowUpRight size={15} />
          </button>
        ))}
        {hasMore && (
          <button
            type="button"
            className="subtle"
            style={{ width: "100%", justifyContent: "center", marginTop: 8 }}
            onClick={() => setLimit((n) => n + 30)}
          >
            {tr("Показать ещё", "Show more")}
          </button>
        )}
        {!!error && <p role="alert">{errorMessage(error)}</p>}
        {!error && !filtered.length && !displayedHits.length && (
          <p className="muted">
            {pending
              ? tr("Ищем…", "Searching…")
              : tr("Совпадений пока нет", "No matches yet")}
          </p>
        )}
      </div>
    </Modal>
  );
}
