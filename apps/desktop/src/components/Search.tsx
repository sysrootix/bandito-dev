import { useState, useEffect, useRef } from "react";
import { Search as Glass, FileText, ArrowUpRight } from "lucide-react";
import { backend } from "../lib/backend";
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
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [limit, setLimit] = useState(30);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(async () => {
      if (!query.trim()) return;
      try {
        const found = await backend.search(query.trim());
        if (live) setHits(found);
      } catch (e) {
        if (live) setError(errorMessage(e));
      } finally {
        if (live) setPending(false);
      }
    }, 140);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [query]);
  const filtered = topics.filter((t) =>
    t.title.toLowerCase().includes(query.trim().toLowerCase()),
  );
  const allHits = query.trim()
    ? hits
    : topics.flatMap((t) =>
        t.notes.map((n) => ({
          topic_id: t.id,
          topic_title: t.title,
          note_id: n.id,
          title: n.title,
          snippet: n.body,
        })),
      );
  const displayedHits = allHits.slice(0, limit);
  const remainingHits = allHits.length - displayedHits.length;
  const pick = (id: string, note?: string) => {
    close();
    open(id, note);
  };
  const chooseFirst = () => {
    if (filtered[0]) pick(filtered[0].id);
    else if (displayedHits[0])
      pick(displayedHits[0].topic_id, displayedHits[0].note_id);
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
            setPending(!!e.target.value.trim());
            setHits([]);
            setError("");
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") chooseFirst();
          }}
        />
      </label>
      <div className="search-results">
        {filtered.map((t) => (
          <button key={t.id} className="result" onClick={() => pick(t.id)}>
            <TopicIcon topic={t} />
            <span>
              {t.title}
              <small>{tr("Тема", "Topic")}</small>
            </span>
            <ArrowUpRight size={15} />
          </button>
        ))}
        {displayedHits.map((h) => (
          <button
            key={h.topic_id + h.note_id}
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
        {remainingHits > 0 && (
          <button
            type="button"
            className="subtle"
            style={{ width: "100%", justifyContent: "center", marginTop: 8 }}
            onClick={() => setLimit((n) => n + 30)}
          >
            {tr(
              `Показать ещё (${remainingHits})`,
              `Show more (${remainingHits})`,
            )}
          </button>
        )}
        {error && <p role="alert">{error}</p>}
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
