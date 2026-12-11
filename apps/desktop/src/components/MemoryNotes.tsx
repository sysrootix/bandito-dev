import { useMemo, useState } from "react";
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
import { backend } from "../lib/backend";
import { type Note, type Topic } from "../lib/model";
import { EditableNoteBody } from "./EditableNoteBody";
import { NoteEditor } from "./NoteEditor";
import { MarkdownView, plainSnippet } from "./MarkdownView";
import { IconButton, TopicIcon, when } from "./shared";
import { SelectDropdown } from "./SelectDropdown";

export const VISIBLE_STEP = 40;
export type MemoryEntry = { topic: Topic; note: Note };
export type MemoryMutation = (
  action: () => Promise<unknown>,
) => Promise<boolean>;
const sources = ["Все", "Granola", "GitHub", "Чаты", "Вручную"] as const;
export type SourceFilter = (typeof sources)[number];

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
  return (
    <div className="mh-filters" role="group" aria-label="Источник заметок">
      {sources.map((source) => (
        <button
          type="button"
          key={source}
          aria-pressed={source === value}
          onClick={() => change(source)}
        >
          {source}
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
          {topic.title} · {note.source}
        </small>
        {excerpt && <span className="mh-snippet">{excerpt}</span>}
      </span>
      <time dateTime={note.updated_at}>{when(note.updated_at)}</time>
    </button>
  );
}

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
  const [draft, setDraft] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const taskText = topic.tasks
    .filter((task) => !task.done)
    .map((task) => "- " + task.text)
    .join("\n");
  const topicBody = [
    topic.summary || topic.subtitle,
    taskText && "### Открытые задачи\n\n" + taskText,
  ]
    .filter(Boolean)
    .join("\n\n");
  return (
    <aside
      className="mh-reader"
      aria-label={readOnly ? "Источник ответа" : "Просмотр заметки"}
    >
      <div className="mh-reader-tools">
        <button
          type="button"
          className="mh-link"
          title={topic.title}
          onClick={() => open(topic.id)}
        >
          <TopicIcon topic={topic} />
          <span>Открыть тему</span>
          <ArrowUpRight size={13} />
        </button>
        <IconButton label="Закрыть просмотр" onClick={close}>
          <X size={16} />
        </IconButton>
      </div>
      <h2>{note?.title ?? topic.title}</h2>
      {note && (
        <p className="mh-byline">
          {topic.title} · {note.source} · {when(note.updated_at)}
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
                note?.body ?? (topicBody || "В этой теме пока нет записей.")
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
                Редактировать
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
                {confirm ? "Подтвердить удаление" : "Удалить"}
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
                Сохранить
              </button>
              <button
                type="button"
                disabled={busy || picking}
                onClick={() => setDraft(null)}
              >
                Отмена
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
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<SourceFilter>("Все");
  const [topicFilter, setTopic] = useState("");
  const [sort, setSort] = useState("recent");
  const [limit, setLimit] = useState(VISIBLE_STEP);
  const [cards, setCards] = useState(false);
  const visible = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase("ru");
    const list = entries.filter(
      ({ topic, note }) =>
        (!topicFilter || topicFilter === topic.id) &&
        matchesSource(note, filter) &&
        (!needle ||
          [note.title, note.body, topic.title, note.source].some((text) =>
            text.toLocaleLowerCase("ru").includes(needle),
          )),
    );
    if (sort === "name")
      list.sort((a, b) => a.note.title.localeCompare(b.note.title, "ru"));
    return list;
  }, [entries, query, filter, topicFilter, sort]);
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
        <h1>Все заметки</h1>
        <span className="mh-count">{entries.length}</span>
      </div>
      <div className="mh-catalog-tools">
        <label className="mh-search">
          <Search size={16} />
          <input
            type="search"
            aria-label="Поиск заметок"
            placeholder="Поиск по названию и тексту…"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              clear();
            }}
          />
        </label>
        <SelectDropdown
          label="Фильтр по теме"
          value={topicFilter}
          onChange={(value) => {
            setTopic(value);
            clear();
          }}
          options={[
            { value: "", label: "Все темы" },
            ...topics.map((topic) => ({ value: topic.id, label: topic.title })),
          ]}
        />
        <SelectDropdown
          label="Сортировка заметок"
          value={sort}
          onChange={(value) => {
            setSort(value);
            setLimit(VISIBLE_STEP);
          }}
          options={[
            { value: "recent", label: "Сначала свежие" },
            { value: "name", label: "По названию" },
          ]}
        />
        <div className="mh-views" role="group" aria-label="Вид заметок">
          <IconButton
            label="Список"
            active={!cards}
            onClick={() => setCards(false)}
          >
            <List size={16} />
          </IconButton>
          <IconButton
            label="Карточки"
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
          aria-label="Заметки"
        >
          {visible.slice(0, limit).map((entry) => (
            <NoteRow
              key={entry.topic.id + "/" + entry.note.id}
              entry={entry}
              selected={entry === selected}
              choose={() => select(entry.topic.id, entry.note.id)}
            />
          ))}
          {visible.length > limit && (
            <button
              type="button"
              className="mh-action mh-more"
              onClick={() => setLimit((value) => value + VISIBLE_STEP)}
            >
              Показать ещё ({visible.length - limit})
            </button>
          )}
          {!visible.length && (
            <div className="mh-empty">
              <FileText size={23} />
              <p>
                {entries.length
                  ? "По этим условиям ничего не найдено."
                  : "Здесь появятся ваши заметки."}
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
