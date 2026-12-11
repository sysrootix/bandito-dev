import { useMemo, useState } from "react";
import { marked, type Tokens } from "marked";
import { CheckCheck, ChevronRight, Trash2 } from "lucide-react";
import { backend } from "../lib/backend";
import type { Note, Topic } from "../lib/model";
import {
  lexNote,
  toggleMarkdownTask,
  type TaskPosition,
} from "../lib/markdownTasks";
import type { Act } from "./TopicView";
import { IconButton, TopicIcon } from "./shared";
import "./task-row.css";

function noteTasks(note: Note) {
  const tasks: (TaskPosition & { note: Note; text: string })[] = [];
  if (!note.body.includes("[ ]")) return tasks;
  const { tokens, positions } = lexNote(note.body);
  marked.walkTokens(tokens, (token) => {
    if (token.type !== "list_item" || !token.task || token.checked) return;
    const position = positions.get(token as Tokens.ListItem);
    if (position)
      tasks.push({
        ...position,
        note,
        text: token.text.split("\n", 1)[0] || "Пункт без названия",
      });
  });
  return tasks;
}

export function TasksView({
  topics,
  open,
  act,
  busy,
}: {
  topics: Topic[];
  open: (id: string, noteId?: string) => void;
  act: Act;
  busy: boolean;
}) {
  const [notesOnly, setNotesOnly] = useState(false);
  const [pending, setPending] = useState("");
  const groups = useMemo(
    () =>
      topics.map((topic) => ({
        topic,
        tasks: topic.tasks.filter((task) => !task.done),
        checklist: topic.notes.flatMap(noteTasks),
      })),
    [topics],
  );
  const visible = groups.filter(
    ({ tasks, checklist }) => (!notesOnly && tasks.length) || checklist.length,
  );
  return (
    <div className="page topic-page open-tasks">
      <h1>Открытые задачи</h1>
      <button
        className="pill"
        type="button"
        aria-pressed={notesOnly}
        onClick={() => setNotesOnly(!notesOnly)}
      >
        Только из заметок
      </button>
      {!visible.length && (
        <p className="empty">
          <CheckCheck size={18} />
          {notesOnly ? "В заметках нет открытых задач" : "Все задачи выполнены"}
        </p>
      )}
      {visible.map(({ topic, tasks, checklist }) => (
        <section key={topic.id}>
          <button className="task-group-link" onClick={() => open(topic.id)}>
            <TopicIcon topic={topic} />
            {topic.title}
            <ChevronRight size={14} />
          </button>
          {!notesOnly &&
            tasks.map((task) => (
              <div className="task-row" key={task.id}>
                <button
                  className="task"
                  role="checkbox"
                  aria-checked={false}
                  disabled={busy}
                  onClick={() =>
                    void act(() => backend.toggleTask(topic.id, task.id))
                  }
                >
                  <i />
                  {task.text}
                </button>
                <IconButton
                  label={"Удалить задачу «" + task.text + "»"}
                  disabled={busy}
                  onClick={() =>
                    void act(() => backend.deleteTask(topic.id, task.id))
                  }
                >
                  <Trash2 size={15} />
                </IconButton>
              </div>
            ))}
          {checklist.map(({ note, line, column, text }) => {
            const key = [topic.id, note.id, line, column].join(":");
            if (key === pending) return null;
            return (
              <div className="task-row" key={key}>
                <button
                  className="task"
                  role="checkbox"
                  aria-checked={false}
                  disabled={busy || !!pending}
                  onClick={async () => {
                    setPending(key);
                    try {
                      await act(() =>
                        backend.updateNote(
                          topic.id,
                          note.id,
                          toggleMarkdownTask(note.body, line, true, column),
                        ),
                      );
                    } finally {
                      setPending("");
                    }
                  }}
                >
                  <i />
                  {text}
                </button>
                <button
                  type="button"
                  className="pill"
                  onClick={() => open(topic.id, note.id)}
                >
                  {note.title}
                </button>
              </div>
            );
          })}
        </section>
      ))}
    </div>
  );
}
