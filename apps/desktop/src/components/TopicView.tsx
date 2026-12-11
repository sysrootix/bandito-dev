import { useEffect, useState } from "react";
import {
  Check,
  ChevronRight,
  Folder,
  Plus,
  TextQuote,
  SquarePen,
  FileText,
  Trash2,
} from "lucide-react";
import { backend } from "../lib/backend";
import { reservedTopicIds, type Note, type Topic } from "../lib/model";
import type { FolderHierarchy } from "./folderHierarchy";
import { IconButton, Modal, TopicIcon, when } from "./shared";
import "./task-row.css";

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
      {armed ? "Подтвердить" : "Удалить?"}
    </button>
  );
}
function NoteEditor({
  note,
  topicId,
  act,
  busy,
}: {
  note: Note;
  topicId: string;
  act: Act;
  busy: boolean;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <article id={"note-" + note.id} tabIndex={-1} className="note">
      <div className="section-line">
        <h3>{note.title}</h3>
        <div className="note-actions">
          <button
            className="icon-button"
            aria-label={"Редактировать " + note.title}
            onClick={() => setDraft(note.body)}
          >
            <SquarePen size={16} />
          </button>
          <DeleteButton
            label={"заметку «" + note.title + "»"}
            busy={busy}
            remove={() => act(() => backend.deleteNote(topicId, note.id))}
          />
        </div>
      </div>
      {draft === null ? (
        <p className="note-body selectable-text">{note.body}</p>
      ) : (
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (await act(() => backend.updateNote(topicId, note.id, draft)))
              setDraft(null);
          }}
        >
          <textarea
            autoFocus
            aria-label="Текст заметки"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
          <div className="actions">
            <button className="primary" disabled={busy}>
              Сохранить
            </button>
            <button type="button" onClick={() => setDraft(null)}>
              Отмена
            </button>
          </div>
        </form>
      )}
      <small>
        {note.source} · {when(note.updated_at)}
      </small>
    </article>
  );
}
export function TopicView({
  topic,
  hierarchy,
  open,
  focusNote,
  onDeleted,
  act,
  busy,
}: {
  topic?: Topic;
  hierarchy: FolderHierarchy;
  open: (id: string) => void;
  focusNote?: string;
  onDeleted: () => void;
  act: Act;
  busy: boolean;
}) {
  const [adding, setAdding] = useState(false);
  const [task, setTask] = useState("");
  const [modal, setModal] = useState(false);
  const [title, setTitle] = useState(""),
    [body, setBody] = useState("");
  useEffect(() => {
    if (focusNote) document.getElementById("note-" + focusNote)?.focus();
  }, [focusNote]);
  if (!topic)
    return (
      <div className="page">
        <h1>Темы</h1>
        <p className="muted">Здесь появятся темы из вашей памяти.</p>
      </div>
    );
  const latestNote = [...topic.notes].sort((a, b) =>
    b.updated_at.localeCompare(a.updated_at),
  )[0];
  const ancestors = hierarchy.ancestors(topic.id);
  const children = hierarchy.children.get(topic.id);
  const openTasks = topic.tasks.filter((t) => !t.done).length;
  return (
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
        {!reservedTopicIds.includes(topic.id) && (
          <DeleteButton
            label={"тему «" + topic.title + "»"}
            busy={busy}
            remove={async () => {
              if (await act(() => backend.deleteTopic(topic.id))) onDeleted();
            }}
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
            latestNote?.body ||
            "Добавьте первую заметку в эту тему."}
        </p>
        {latestNote && (
          <small className="summary-meta">
            Последняя запись — {latestNote.title}. Открытых задач: {openTasks}.
          </small>
        )}
      </div>
      <section>
        <div className="section-line">
          <h2>Задачи</h2>
          <span className="count">
            {topic.tasks.filter((t) => t.done).length} / {topic.tasks.length}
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
              onClick={() => void act(() => backend.deleteTask(topic.id, t.id))}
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
        {topic.notes.map((note) => (
          <NoteEditor
            key={note.id}
            note={note}
            topicId={topic.id}
            act={act}
            busy={busy}
          />
        ))}
        {!topic.notes.length && (
          <p className="muted">
            <FileText size={15} /> Здесь появится первая запись.
          </p>
        )}
      </section>
      {modal && (
        <Modal title="Новая заметка" close={() => setModal(false)}>
          <form
            className="fields"
            onSubmit={async (e) => {
              e.preventDefault();
              if (
                await act(() =>
                  backend.createNote(
                    topic.id,
                    title.trim(),
                    body.trim(),
                    "Вручную",
                  ),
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
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
            </label>
            <label>
              Текст
              <textarea
                value={body}
                onChange={(e) => setBody(e.target.value)}
              />
            </label>
            <button
              className="primary"
              disabled={!title.trim() || !body.trim() || busy}
            >
              Сохранить заметку
            </button>
          </form>
        </Modal>
      )}
    </div>
  );
}
