import { memo, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  LockKeyhole,
  Check,
  ChevronRight,
  Folder,
  Plus,
  TextQuote,
  SquarePen,
  FileText,
  Trash2,
} from "lucide-react";
import { setTopicPrivacy } from "../lib/api";
import { backend } from "../lib/backend";
import { reservedTopicIds, type Note, type Topic } from "../lib/model";
import type { FolderHierarchy } from "./folderHierarchy";
import { IconButton, Modal, TopicIcon, when } from "./shared";
import { EditableNoteBody } from "./EditableNoteBody";
import { NoteEditor } from "./NoteEditor";
import { plainSnippet } from "./MarkdownView";
import { VISIBLE_STEP } from "./MemoryNotes";
import "./task-row.css";
import "./topic.css";

export type Act = (job: () => Promise<unknown>) => Promise<boolean>;
function DeleteButton({
  label,
  busy,
  remove,
}: {
  label: string;
  busy: boolean;
  remove: () => Promise<unknown>;
}) {
  const [armed, setArmed] = useState(false);
  return (
    <button
      type="button"
      disabled={busy}
      className={"delete-control" + (armed ? " armed" : "")}
      aria-label={armed ? "Подтвердить удаление: " + label : "Удалить " + label}
      title={armed ? "Подтвердить удаление" : "Удалить?"}
      onBlur={() => setArmed(false)}
      onKeyDown={(event) => {
        if (event.key === "Escape") setArmed(false);
      }}
      onClick={() => {
        if (armed) {
          setArmed(false);
          void remove();
        } else {
          setArmed(true);
        }
      }}
    >
      <Trash2 size={14} />
      {armed ? "Подтвердить" : "Удалить"}
    </button>
  );
}
function NoteMeta({ note }: { note: Note }) {
  return (
    <span className="topic-note-meta">
      {note.source && (
        <>
          <span className="topic-note-source">{note.source}</span>
          <span aria-hidden="true">·</span>
        </>
      )}
      <time dateTime={note.updated_at} title={note.updated_at}>
        {when(note.updated_at)}
      </time>
    </span>
  );
}

const NotePreview = memo(function NotePreview({ body }: { body: string }) {
  return <span className="topic-note-preview">{plainSnippet(body)}</span>;
});

function NoteReader({
  note,
  topic,
  act,
  busy,
  back,
}: {
  note: Note;
  topic: Topic;
  act: Act;
  busy: boolean;
  back: () => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  return (
    <div className="page topic-reader">
      <article
        className="topic-reader-inner"
        aria-labelledby="note-reader-title"
      >
        <div className="topic-reader-bar">
          <button type="button" className="topic-reader-back" onClick={back}>
            <ArrowLeft size={15} />
            <span>Назад к теме «{topic.title}»</span>
          </button>
          {draft === null && (
            <div className="note-actions">
              <button
                type="button"
                className="topic-reader-edit"
                onClick={() => setDraft(note.body)}
                disabled={busy}
              >
                <SquarePen size={14} />
                Редактировать
              </button>
              <DeleteButton
                label={"заметку «" + note.title + "»"}
                busy={busy}
                remove={() => act(() => backend.deleteNote(topic.id, note.id))}
              />
            </div>
          )}
        </div>
        <header className="topic-reader-heading">
          <h1
            id="note-reader-title"
            className="selectable-text"
            tabIndex={-1}
            ref={heading}
          >
            {note.title}
          </h1>
          <NoteMeta note={note} />
        </header>
        {draft === null ? (
          <EditableNoteBody
            note={note}
            topicId={topic.id}
            act={act}
            busy={busy}
          />
        ) : (
          <form
            className="topic-note-editor"
            onSubmit={async (e) => {
              e.preventDefault();
              if (picking || busy) return;
              if (await act(() => backend.updateNote(topic.id, note.id, draft)))
                setDraft(null);
            }}
          >
            <NoteEditor
              autoFocus
              topicId={topic.id}
              value={draft}
              onChange={setDraft}
              disabled={busy || picking}
              onPickingChange={setPicking}
            />
            <div className="actions">
              <button className="primary" disabled={busy || picking}>
                Сохранить
              </button>
              <button
                type="button"
                className="subtle"
                disabled={busy || picking}
                onClick={() => setDraft(null)}
              >
                Отмена
              </button>
            </div>
          </form>
        )}
      </article>
    </div>
  );
}

export function TopicView({
  topic,
  hierarchy,
  open,
  focusNote,
  modal,
  setModal,
  act,
  busy,
}: {
  topic?: Topic;
  hierarchy: FolderHierarchy;
  open: (id: string, noteId?: string) => void;
  focusNote?: string;
  modal: boolean;
  setModal: (open: boolean) => void;
  act: Act;
  busy: boolean;
}) {
  const [limit, setLimit] = useState(VISIBLE_STEP);
  const notes = topic?.notes;
  const visibleNotes = useMemo(() => notes?.slice(0, limit), [notes, limit]);
  const latestNote = useMemo(
    () =>
      notes?.reduce<Note | undefined>(
        (latest, note) =>
          !latest || note.updated_at > latest.updated_at ? note : latest,
        undefined,
      ),
    [notes],
  );
  const [adding, setAdding] = useState(false);
  const [task, setTask] = useState("");
  const [picking, setPicking] = useState(false);
  const [title, setTitle] = useState(""),
    [body, setBody] = useState("");
  const titleInput = useRef<HTMLInputElement>(null);
  const lastFocusedNote = useRef(focusNote);
  useEffect(() => {
    if (!focusNote && lastFocusedNote.current) {
      document.getElementById("note-" + lastFocusedNote.current)?.focus();
    }
    lastFocusedNote.current = focusNote;
  }, [focusNote]);
  if (!topic)
    return (
      <div className="page">
        <h1>Темы</h1>
        <p className="muted">Здесь появятся темы из вашей памяти.</p>
      </div>
    );
  const focused =
    focusNote && topic.notes.find((note) => note.id === focusNote);

  const ancestors = hierarchy.ancestors(topic.id);
  const children = hierarchy.children.get(topic.id);
  const openTasks = topic.tasks.filter((t) => !t.done).length;
  return (
    <>
      {focused ? (
        <NoteReader
          key={focused.id}
          note={focused}
          topic={topic}
          act={act}
          busy={busy}
          back={() => open(topic.id)}
        />
      ) : (
        <div className="page topic-page">
          {ancestors.length > 0 && (
            <nav aria-label="Путь к теме">
              <ol className="folder-crumbs">
                {ancestors.map((part) => (
                  <li key={part.id}>
                    <button type="button" onClick={() => open(part.id)}>
                      {part.title}
                    </button>
                    <ChevronRight size={12} aria-hidden="true" />
                  </li>
                ))}
                <li aria-current="page">{topic.title}</li>
              </ol>
            </nav>
          )}
          <div className="page-title">
            <TopicIcon topic={topic} />
            <div>
              <small>{ancestors[0]?.group ?? topic.group}</small>
              <h1>{topic.title}</h1>
            </div>
            <button
              className="pill"
              type="button"
              disabled={
                busy || ancestors.some((parent) => parent.private_by_default)
              }
              onClick={() =>
                void act(() =>
                  setTopicPrivacy(topic.id, !topic.private_by_default),
                )
              }
            >
              <LockKeyhole size={14} />
              {ancestors.some((parent) => parent.private_by_default)
                ? "Приватная · Закрыта родительская папка"
                : topic.private_by_default
                  ? "Приватная · Открыть для AI"
                  : "Сделать приватной"}
            </button>
            {!reservedTopicIds.includes(topic.id) && (
              <DeleteButton
                label={"тему «" + topic.title + "»"}
                busy={busy}
                remove={() => act(() => backend.deleteTopic(topic.id))}
              />
            )}
          </div>
          {children && (
            <nav aria-label="Вложенные папки" className="subfolders">
              {children.map((child) => (
                <button
                  key={child.id}
                  type="button"
                  className="pill"
                  title={child.title}
                  onClick={() => open(child.id)}
                >
                  <Folder size={14} />
                  <span>{child.title}</span>
                  <ChevronRight size={12} />
                </button>
              ))}
            </nav>
          )}
          <div className="summary">
            <div className="section-line">
              <TextQuote size={18} />
              <h3>Коротко о теме</h3>
            </div>
            <p>
              {topic.summary ||
                plainSnippet(latestNote?.body || "", 280) ||
                "Добавьте первую заметку в эту тему."}
            </p>
            {latestNote && (
              <small className="summary-meta">
                Последняя запись — {latestNote.title}. Открытых задач:{" "}
                {openTasks}.
              </small>
            )}
          </div>
          <section>
            <div className="section-line">
              <h2>Задачи</h2>
              <span className="count">
                {topic.tasks.filter((t) => t.done).length} /{" "}
                {topic.tasks.length}
              </span>
            </div>
            {topic.tasks.map((t) => (
              <div key={t.id} className="task-row">
                <button
                  className={"task" + (t.done ? " done" : "")}
                  role="checkbox"
                  aria-checked={t.done}
                  disabled={busy}
                  onClick={() => act(() => backend.toggleTask(topic.id, t.id))}
                >
                  <i>{t.done && <Check size={13} />}</i>
                  {t.text}
                </button>
                <IconButton
                  label="Удалить задачу"
                  disabled={busy}
                  onClick={() =>
                    void act(() => backend.deleteTask(topic.id, t.id))
                  }
                >
                  <Trash2 size={15} />
                </IconButton>
              </div>
            ))}
            {adding ? (
              <form
                className="inline-form"
                onSubmit={async (e) => {
                  e.preventDefault();
                  if (
                    task.trim() &&
                    (await act(() =>
                      backend.addTask(topic.id, task.trim(), "Вручную"),
                    ))
                  ) {
                    setTask("");
                    setAdding(false);
                  }
                }}
              >
                <input
                  autoFocus
                  aria-label="Новая задача"
                  placeholder="Что нужно сделать?"
                  value={task}
                  onChange={(e) => setTask(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") setAdding(false);
                  }}
                />
                <button className="primary" disabled={busy || !task.trim()}>
                  Добавить
                </button>
              </form>
            ) : (
              <button className="text-button" onClick={() => setAdding(true)}>
                <Plus size={15} />
                Добавить задачу
              </button>
            )}
          </section>
          <section>
            <div className="section-line">
              <h2>Заметки</h2>
              <button className="pill" onClick={() => setModal(true)}>
                <Plus size={14} />
                Заметка
              </button>
            </div>
            <div className="topic-note-list">
              {visibleNotes?.map((note) => (
                <button
                  key={note.id}
                  id={"note-" + note.id}
                  className="topic-note-card"
                  type="button"
                  onClick={() => open(topic.id, note.id)}
                >
                  <strong>{note.title}</strong>
                  <NotePreview body={note.body} />
                  <NoteMeta note={note} />
                  <ChevronRight
                    size={17}
                    className="topic-note-chevron"
                    aria-hidden="true"
                  />
                </button>
              ))}
            </div>
            {topic.notes.length > limit && (
              <button
                type="button"
                className="mh-action mh-more"
                onClick={() => setLimit((value) => value + VISIBLE_STEP)}
              >
                Показать ещё ({topic.notes.length - limit})
              </button>
            )}
            {!topic.notes.length && (
              <p className="muted">
                <FileText size={15} /> Здесь появится первая запись.
              </p>
            )}
          </section>
        </div>
      )}
      {modal && (
        <Modal
          title="Новая заметка"
          close={() => {
            if (!busy && !picking) setModal(false);
          }}
          initialFocus={titleInput}
        >
          <form
            className="fields"
            onSubmit={async (e) => {
              e.preventDefault();
              if (picking || busy) return;
              if (
                await act(() =>
                  backend.createNote(topic.id, title.trim(), body, "Вручную"),
                )
              ) {
                setTitle("");
                setBody("");
                setModal(false);
              }
            }}
          >
            <label>
              Название
              <input
                autoFocus
                ref={titleInput}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
            </label>
            <NoteEditor
              topicId={topic.id}
              value={body}
              onChange={setBody}
              disabled={busy || picking}
              onPickingChange={setPicking}
            />
            <button
              className="primary"
              disabled={!title.trim() || !body.trim() || busy || picking}
            >
              Сохранить заметку
            </button>
          </form>
        </Modal>
      )}
    </>
  );
}
