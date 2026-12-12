import { memo, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowUpRight,
  FileText,
  Grid2X2,
  List,
  Search,
  SquarePen,
  Trash2,
  X,
} from "lucide-react";
import { backend, useNoteSearch } from "../lib/backend";
import { formatLocaleTag, useI18n, type Locale } from "../lib/i18n";
import { type Note, type Topic } from "../lib/model";
import { EditableNoteBody } from "./EditableNoteBody";
import { NoteEditor } from "./NoteEditor";
import { MarkdownView, plainSnippet } from "./MarkdownView";
import { errorMessage, IconButton, TopicIcon } from "./shared";
import { SelectDropdown } from "./SelectDropdown";

export const VISIBLE_STEP = 60;
export type MemoryEntry = { topic: Topic; note: Note };
export type MemoryMutation = (
  action: () => Promise<unknown>,
) => Promise<boolean>;
const sources = ["Все", "Granola", "GitHub", "Чаты", "Вручную"] as const;
export type SourceFilter = (typeof sources)[number];

export function formatWhen(date: string, locale: Locale): string {
  const time = Date.parse(date);
  if (!Number.isFinite(time)) return "";
  const minutes = Math.max(0, Math.floor((Date.now() - time) / 60000));
  if (minutes < 1) return locale === "en" ? "Just now" : "Сейчас";
  if (minutes < 60)
    return locale === "en" ? `${minutes}m ago` : `${minutes} мин назад`;
  if (minutes < 1440) {
    const hours = Math.floor(minutes / 60);
    return locale === "en" ? `${hours}h ago` : `${hours} ч назад`;
  }
  return new Date(time).toLocaleDateString(formatLocaleTag(locale), {
    day: "numeric",
    month: "short",
  });
}

export function formatNoteSource(
  source: string,
  tr: (ru: string, en: string) => string,
): string {
  if (/^(вручную|manual)$/i.test(source.trim())) return tr("Вручную", "Manual");
  return source;
}

function sourceFilterLabel(
  source: SourceFilter,
  tr: (ru: string, en: string) => string,
): string {
  if (source === "Все") return tr("Все", "All");
  if (source === "Чаты") return tr("Чаты", "Chats");
  if (source === "Вручную") return tr("Вручную", "Manual");
  return source;
}

export function matchesSource(note: Note, source: SourceFilter) {
  if (source === "Все") return true;
  if (source === "Чаты")
    return /codex|claude|gemini|чат|chat/i.test(note.source);
  if (source === "Вручную")
    return /^(вручную|manual)$|\.(txt|md|csv)$/i.test(note.source);
  return note.source.toLowerCase().includes(source.toLowerCase());
}

export function SourceFilters({
  value,
  change,
}: {
  value: SourceFilter;
  change: (value: SourceFilter) => void;
}) {
  const { tr } = useI18n();
  return (
    <div
      className="mh-filters"
      role="group"
      aria-label={tr("Источник заметок", "Note source")}
    >
      {sources.map((source) => (
        <button
          type="button"
          key={source}
          aria-pressed={source === value}
          onClick={() => change(source)}
        >
          {sourceFilterLabel(source, tr)}
        </button>
      ))}
    </div>
  );
}

export function NoteRow({
  entry,
  selected,
  choose,
  snippet = true,
}: {
  entry: MemoryEntry;
  selected?: boolean;
  choose: () => void;
  snippet?: boolean;
}) {
  const { tr, locale } = useI18n();
  const { topic, note } = entry;
  const excerpt = useMemo(
    () => (snippet ? plainSnippet(note.body, 130) : ""),
    [note.body, snippet],
  );
  return (
    <button
      type="button"
      className="mh-note-row"
      onClick={choose}
      aria-current={selected ? "true" : undefined}
    >
      <TopicIcon topic={topic} />
      <span className="mh-row-text">
        <strong>{note.title}</strong>
        <small>
          {topic.title} · {formatNoteSource(note.source, tr)}
        </small>
        {excerpt && <span className="mh-snippet">{excerpt}</span>}
      </span>
      <time dateTime={note.updated_at}>
        {formatWhen(note.updated_at, locale)}
      </time>
    </button>
  );
}

const CatalogRow = memo(function CatalogRow({ entry, selected, select }: {
  entry: MemoryEntry;
  selected: boolean;
  select: (topicId: string, noteId: string) => void;
}) {
  return <NoteRow entry={entry} selected={selected} choose={() => select(entry.topic.id, entry.note.id)} />;
});

export function MemoryReader({
  topic,
  note,
  open,
  close,
  mutate,
  busy,
  readOnly,
}: {
  topic: Topic;
  note?: Note;
  open: (id: string, note?: string) => void;
  close: () => void;
  mutate: MemoryMutation;
  busy: boolean;
  readOnly?: boolean;
}) {
  const { tr, locale } = useI18n();
  const [draft, setDraft] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const taskText = topic.tasks
    .filter((task) => !task.done)
    .map((task) => "- " + task.text)
    .join("\n");
  const topicBody = [
    topic.summary || topic.subtitle,
    taskText && tr("### Открытые задачи\n\n", "### Open tasks\n\n") + taskText,
  ]
    .filter(Boolean)
    .join("\n\n");
  return (
    <aside
      className="mh-reader"
      aria-label={
        readOnly
          ? tr("Источник ответа", "Answer source")
          : tr("Просмотр заметки", "Note reader")
      }
    >
      <div className="mh-reader-tools">
        <button
          type="button"
          className="mh-link"
          title={topic.title}
          onClick={() => open(topic.id)}
        >
          <TopicIcon topic={topic} />
          <span>{tr("Открыть тему", "Open topic")}</span>
          <ArrowUpRight size={13} />
        </button>
        <IconButton
          label={tr("Закрыть просмотр", "Close reader")}
          onClick={close}
        >
          <X size={16} />
        </IconButton>
      </div>
      <h2>{note?.title ?? topic.title}</h2>
      {note && (
        <p className="mh-byline">
          {topic.title} · {formatNoteSource(note.source, tr)} ·{" "}
          {formatWhen(note.updated_at, locale)}
        </p>
      )}
      {draft === null ? (
        <>
          {note && !readOnly ? (
            <EditableNoteBody
              topicId={topic.id}
              note={note}
              act={mutate}
              busy={busy}
            />
          ) : (
            <MarkdownView
              topicId={topic.id}
              markdown={
                note?.body ??
                (topicBody ||
                  tr(
                    "В этой теме пока нет записей.",
                    "No notes in this topic yet.",
                  ))
              }
            />
          )}
          {note && !readOnly && (
            <div className="mh-reader-actions">
              <button
                type="button"
                className="mh-link"
                disabled={busy}
                onClick={() => {
                  setConfirm(false);
                  setDraft(note.body);
                }}
              >
                <SquarePen size={14} />
                {tr("Редактировать", "Edit")}
              </button>
              <button
                type="button"
                className="mh-link"
                disabled={busy}
                onBlur={() => setConfirm(false)}
                onKeyDown={(event) => {
                  if (event.key === "Escape") setConfirm(false);
                }}
                onClick={async () => {
                  if (!confirm) return setConfirm(true);
                  await mutate(() => backend.deleteNote(topic.id, note.id));
                }}
              >
                <Trash2 size={14} />
                {confirm
                  ? tr("Подтвердить удаление", "Confirm delete")
                  : tr("Удалить", "Delete")}
              </button>
            </div>
          )}
        </>
      ) : (
        note && (
          <form
            className="mh-edit"
            onSubmit={async (event) => {
              event.preventDefault();
              if (picking || busy) return;
              if (
                await mutate(() => backend.updateNote(topic.id, note.id, draft))
              )
                setDraft(null);
            }}
          >
            <NoteEditor
              topicId={topic.id}
              value={draft}
              onChange={setDraft}
              autoFocus
              disabled={busy || picking}
              onPickingChange={setPicking}
            />
            <div className="actions">
              <button className="primary" disabled={busy || picking}>
                {tr("Сохранить", "Save")}
              </button>
              <button
                type="button"
                disabled={busy || picking}
                onClick={() => setDraft(null)}
              >
                {tr("Отмена", "Cancel")}
              </button>
            </div>
          </form>
        )
      )}
    </aside>
  );
}

export function MemoryNotes({
  entries,
  topics,
  selectedTopicId,
  focusNote,
  select,
  ...reader
}: {
  entries: MemoryEntry[];
  topics: Topic[];
  selectedTopicId: string;
  focusNote: string;
  select: (topicId: string, noteId: string) => void;
  open: (id: string, note?: string) => void;
  mutate: MemoryMutation;
  busy: boolean;
}) {
  const { tr, locale } = useI18n();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<SourceFilter>("Все");
  const [topicFilter, setTopic] = useState("");
  const [sort, setSort] = useState("recent");
  const [limit, setLimit] = useState(VISIBLE_STEP);
  const [cards, setCards] = useState(false);
  const more = useRef<HTMLButtonElement>(null);
  const { hits, pending, error } = useNoteSearch(topics, query, entries.length, topicFilter || undefined);
  const searching = !!query.trim();
  const visible = useMemo(() => {
    if (searching && !hits.length) return [];
    const matched = searching ? new Set(hits.map((h) => h.topic_id + "/" + h.note_id)) : null;
    const list = entries.filter(
      ({ topic, note }) =>
        (!topicFilter || topicFilter === topic.id) &&
        matchesSource(note, filter) &&
        (!matched || matched.has(topic.id + "/" + note.id)),
    );
    if (sort === "name")
      list.sort((a, b) => a.note.title.localeCompare(b.note.title, locale));
    return list;
  }, [entries, hits, searching, filter, topicFilter, sort, locale]);
  useEffect(() => {
    const button = more.current;
    if (!button || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      setLimit(limit + VISIBLE_STEP);
    }, { rootMargin: "400px" });
    observer.observe(button);
    return () => observer.disconnect();
  }, [limit, visible]);
  const selected = entries.find(
    ({ topic, note }) => topic.id === selectedTopicId && note.id === focusNote,
  );
  const clear = () => {
    setLimit(VISIBLE_STEP);
    if (selectedTopicId || focusNote) select("", "");
  };
  return (
    <div className="mh-notes">
      <div className="mh-page-head">
        <h1>{tr("Все заметки", "All Notes")}</h1>
        <span className="mh-count">{entries.length}</span>
      </div>
      <div className="mh-catalog-tools">
        <label className="mh-search">
          <Search size={16} />
          <input
            type="search"
            aria-label={tr("Поиск заметок", "Search notes")}
            placeholder={tr(
              "Поиск по названию и тексту…",
              "Search by title and content…",
            )}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              clear();
            }}
          />
        </label>
        <SelectDropdown
          label={tr("Фильтр по теме", "Filter by topic")}
          value={topicFilter}
          onChange={(value) => {
            setTopic(value);
            clear();
          }}
          options={[
            { value: "", label: tr("Все темы", "All topics") },
            ...topics.map((topic) => ({ value: topic.id, label: topic.title })),
          ]}
        />
        <SelectDropdown
          label={tr("Сортировка заметок", "Sort notes")}
          value={sort}
          onChange={(value) => {
            setSort(value);
            setLimit(VISIBLE_STEP);
          }}
          options={[
            { value: "recent", label: tr("Сначала свежие", "Newest first") },
            { value: "name", label: tr("По названию", "By title") },
          ]}
        />
        <div
          className="mh-views"
          role="group"
          aria-label={tr("Вид заметок", "Notes view")}
        >
          <IconButton
            label={tr("Список", "List")}
            active={!cards}
            onClick={() => setCards(false)}
          >
            <List size={16} />
          </IconButton>
          <IconButton
            label={tr("Карточки", "Cards")}
            active={cards}
            onClick={() => setCards(true)}
          >
            <Grid2X2 size={15} />
          </IconButton>
        </div>
      </div>
      <SourceFilters
        value={filter}
        change={(source) => {
          setFilter(source);
          clear();
        }}
      />
      <div className={"mh-library" + (selected ? " has-reader" : "")}>
        <div
          className={"mh-catalog-list " + (cards ? "as-cards" : "as-rows")}
          aria-label={tr("Заметки", "Notes")}
        >
          {visible.slice(0, limit).map((entry) => (
            <CatalogRow
              key={entry.topic.id + "/" + entry.note.id}
              entry={entry}
              selected={entry === selected}
              select={select}
            />
          ))}
          {visible.length > limit && (
            <button
              type="button"
              ref={more}
              className="mh-action mh-more"
              onClick={() => setLimit((value) => value + VISIBLE_STEP)}
            >
              {tr(
                `Показать ещё (${visible.length - limit})`,
                `Load more (${visible.length - limit})`,
              )}
            </button>
          )}
          {pending && <p role="status">{tr("Ищем…", "Searching…")}</p>}
          {!!error && <p role="alert">{errorMessage(error)}</p>}
          {!pending && !error && !visible.length && (
            <div className="mh-empty">
              <FileText size={23} />
              <p>
                {entries.length
                  ? tr(
                      "По этим условиям ничего не найдено.",
                      "No notes match these filters.",
                    )
                  : tr(
                      "Здесь появятся ваши заметки.",
                      "Your notes will appear here.",
                    )}
              </p>
            </div>
          )}
        </div>
        {selected && (
          <MemoryReader
            key={selected.topic.id + "/" + selected.note.id}
            {...selected}
            {...reader}
            close={clear}
          />
        )}
      </div>
    </div>
  );
}
