import {
  createElement,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { marked, Renderer, type Tokens } from "marked";
import { CheckCheck, ChevronRight, Trash2 } from "lucide-react";
import { backend } from "../lib/backend";
import { useI18n } from "../lib/i18n";
import type { Note, Topic } from "../lib/model";
import {
  lexNote,
  toggleMarkdownTask,
  type TaskPosition,
} from "../lib/markdownTasks";
import type { Act } from "./TopicView";
import { IconButton, TopicIcon } from "./shared";
import "./task-row.css";

type TaskRow = {
  key: string;
  text: string;
  done: boolean;
  topic: Topic;
} & ({ id: string } | ({ note: Note } & TaskPosition));

function topicTasks(topic: Topic): TaskRow[] {
  const rows: TaskRow[] = topic.tasks.map((task) => ({
    ...task,
    topic,
    key: JSON.stringify([topic.id, task.id]),
  }));
  for (const note of topic.notes) {
    if (!/\[[ xX]\]/.test(note.body)) continue;
    const { tokens, positions } = lexNote(note.body);
    marked.walkTokens(tokens, (token) => {
      if (token.type !== "list_item" || !token.task) return;
      const position = positions.get(token as Tokens.ListItem);
      const text = token.text.split("\n", 1)[0].trim();
      if (!position || !text) return;
      rows.push({
        ...position,
        topic,
        note,
        text,
        done: Boolean(token.checked),
        key: JSON.stringify([
          topic.id,
          note.id,
          position.line,
          position.column,
          text,
        ]),
      });
    });
  }
  return rows;
}

const renderer = new Renderer();
renderer.html = () => "";
renderer.image = () => "";

// Read an inert fragment and construct only the supported elements. No input
// element, event attribute or unchecked URL is mounted in the webview.
function inlineNodes(parent: ParentNode): ReactNode[] {
  return Array.from(parent.childNodes, (node, index) => {
    if (node.nodeType === Node.TEXT_NODE) return node.textContent;
    if (!(node instanceof Element)) return null;
    const tag = node.localName;
    const children = inlineNodes(node);
    if (["strong", "em", "code", "del"].includes(tag))
      return createElement(tag, { key: index }, children);
    if (tag === "a") {
      const href = node.getAttribute("href") ?? "";
      if (!/^https?:\/\//i.test(href) || /[\s\\]/u.test(href)) return children;
      try {
        const url = new URL(href);
        return (
          <a
            key={index}
            href={url.href}
            target="_blank"
            rel="noopener noreferrer"
          >
            {children}
          </a>
        );
      } catch {
        return children;
      }
    }
    return children;
  });
}

function TaskText({ text }: { text: string }) {
  return useMemo(() => {
    const template = document.createElement("template");
    template.innerHTML = marked.parseInline(text, { async: false, renderer });
    return <span className="task-inline">{inlineNodes(template.content)}</span>;
  }, [text]);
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
  const { tr } = useI18n();
  const [notesOnly, setNotesOnly] = useState(false);
  const [showCompleted, setShowCompleted] = useState(false);
  const [lastCompleted, setLastCompleted] = useState("");
  const groups = useMemo(
    () => topics.map((topic) => ({ topic, rows: topicTasks(topic) })),
    [topics],
  );
  const all = groups.flatMap(({ rows }) => rows);
  const completed = all.filter(
    (row) => row.done && (!notesOnly || "note" in row),
  );
  const undo = all.find((row) => row.key === lastCompleted && row.done);

  async function toggle(row: TaskRow) {
    const saved = await act(() =>
      "id" in row
        ? backend.toggleTask(row.topic.id, row.id)
        : backend.updateNote(
            row.topic.id,
            row.note.id,
            toggleMarkdownTask(row.note.body, row.line, !row.done, row.column),
          ),
    );
    if (!saved) return;
    if (!row.done) setLastCompleted(row.key);
    else setLastCompleted((key) => (key === row.key ? "" : key));
  }

  useEffect(() => {
    if (!lastCompleted) return;
    const timer = window.setTimeout(() => setLastCompleted(""), 8000);
    return () => window.clearTimeout(timer);
  }, [lastCompleted]);

  useEffect(() => {
    if (!undo || busy) return;
    function onUndo(event: KeyboardEvent) {
      if (
        event.defaultPrevented ||
        event.repeat ||
        event.altKey ||
        event.shiftKey ||
        !(event.metaKey || event.ctrlKey) ||
        event.key.toLowerCase() !== "z"
      )
        return;
      if (
        event.target instanceof Element &&
        event.target.closest(
          "input:not([type=checkbox]), textarea, [contenteditable=true], [role=dialog]",
        )
      )
        return;
      event.preventDefault();
      void toggle(undo!);
    }
    window.addEventListener("keydown", onUndo);
    return () => window.removeEventListener("keydown", onUndo);
  }, [undo, busy, act]);

  const renderRow = (row: TaskRow) => (
    <div className="task-row" key={row.key}>
      <label className={"task task-label" + (row.done ? " done" : "")}>
        <input
          type="checkbox"
          checked={row.done}
          disabled={busy}
          onChange={() => void toggle(row)}
        />
        <TaskText text={row.text} />
      </label>
      {"note" in row ? (
        <button
          type="button"
          className="pill"
          onClick={() => open(row.topic.id, row.note.id)}
        >
          {row.note.title}
        </button>
      ) : row.done ? (
        <button
          type="button"
          className="pill"
          onClick={() => open(row.topic.id)}
        >
          {row.topic.title}
        </button>
      ) : (
        <IconButton
          label={tr(
            `Удалить задачу «${row.text}»`,
            `Delete task "${row.text}"`,
          )}
          disabled={busy}
          onClick={() =>
            void act(() => backend.deleteTask(row.topic.id, row.id))
          }
        >
          <Trash2 size={15} />
        </IconButton>
      )}
    </div>
  );
  const visible = groups
    .map(({ topic, rows }) => ({
      topic,
      rows: rows.filter((row) => !row.done && (!notesOnly || "note" in row)),
    }))
    .filter(({ rows }) => rows.length);
  return (
    <div className="page topic-page open-tasks">
      <h1>{tr("Открытые задачи", "Open Tasks")}</h1>
      <button
        className="pill"
        type="button"
        aria-pressed={notesOnly}
        onClick={() => setNotesOnly(!notesOnly)}
      >
        {tr("Только из заметок", "From notes only")}
      </button>
      {!visible.length && (
        <p className="empty">
          <CheckCheck size={18} />
          {notesOnly
            ? tr("В заметках нет открытых задач", "No open tasks in notes")
            : tr("Все задачи выполнены", "All tasks are done")}
        </p>
      )}
      {visible.map(({ topic, rows }) => (
        <section key={topic.id}>
          <button className="task-group-link" onClick={() => open(topic.id)}>
            <TopicIcon topic={topic} />
            {topic.title}
            <ChevronRight size={14} />
          </button>
          {rows.map(renderRow)}
        </section>
      ))}
      {!!completed.length && (
        <details
          className="completed-tasks"
          open={showCompleted}
          onToggle={(event) => setShowCompleted(event.currentTarget.open)}
        >
          <summary>
            {tr("Выполненные", "Completed")} <span>{completed.length}</span>
          </summary>
          {showCompleted && completed.map(renderRow)}
        </details>
      )}
      {undo && (
        <div className="task-undo">
          <span role="status">{tr("Задача выполнена", "Task completed")}</span>
          <button
            type="button"
            disabled={busy}
            onClick={() => void toggle(undo)}
          >
            {tr("Отменить", "Undo")}
          </button>
        </div>
      )}
    </div>
  );
}
