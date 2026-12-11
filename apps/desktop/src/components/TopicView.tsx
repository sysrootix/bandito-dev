import { useEffect, useState } from "react";
import { Check, Plus, TextQuote, SquarePen, FileText } from "lucide-react";
import { backend } from "../lib/backend";
import type { Note, Topic } from "../lib/model";
import { Modal, TopicIcon, when } from "./shared";

export type Act = (job: () => Promise<unknown>) => Promise<boolean>;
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
        <button
          className="icon-button"
          aria-label={"Редактировать " + note.title}
          onClick={() => setDraft(note.body)}
        >
          <SquarePen size={16} />
        </button>
      </div>
      {draft === null ? (
        <button className="note-body" onClick={() => setDraft(note.body)}>
          {note.body || "Добавить текст"}
        </button>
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
  focusNote,
  act,
  busy,
}: {
  topic?: Topic;
  focusNote?: string;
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
  const openTasks = topic.tasks.filter((t) => !t.done).length;
  return (
    <div className="page topic-page">
      <div className="page-title">
        <TopicIcon topic={topic} />
        <div>
          <small>{topic.group}</small>
          <h1>{topic.title}</h1>
        </div>
      </div>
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
          <button
            key={t.id}
            className={"task" + (t.done ? " done" : "")}
            role="checkbox"
            aria-checked={t.done}
            disabled={busy}
            onClick={() => act(() => backend.toggleTask(topic.id, t.id))}
          >
            <i>{t.done && <Check size={13} />}</i>
            {t.text}
          </button>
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
