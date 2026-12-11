import { useState } from "react";
import { Plus } from "lucide-react";
import { backend } from "../lib/backend";
import type { Note } from "../lib/model";
import { appendMarkdownTask, toggleMarkdownTask } from "../lib/markdownTasks";
import { MarkdownView } from "./MarkdownView";
import type { Act } from "./TopicView";

export function EditableNoteBody({
  topicId,
  note,
  busy,
  act,
}: {
  topicId: string;
  note: Note;
  busy: boolean;
  act: Act;
}) {
  const [text, setText] = useState<string | null>(null);
  const save = (body: string) =>
    act(() => backend.updateNote(topicId, note.id, body));
  return (
    <>
      <MarkdownView
        markdown={note.body}
        topicId={topicId}
        onToggleCheckbox={
          busy
            ? undefined
            : (line, checked, column) =>
                void save(toggleMarkdownTask(note.body, line, checked, column))
        }
      />
      {text === null ? (
        <button
          type="button"
          className="text-button ne-add"
          disabled={busy}
          onClick={() => setText("")}
        >
          <Plus size={14} />
          Добавить пункт задачи
        </button>
      ) : (
        <form
          className="inline-form ne-add"
          onSubmit={async (e) => {
            e.preventDefault();
            if (
              text.trim() &&
              (await save(appendMarkdownTask(note.body, text)))
            )
              setText(null);
          }}
        >
          <input
            autoFocus
            aria-label="Пункт задачи"
            placeholder="Что нужно сделать?"
            value={text}
            disabled={busy}
            onKeyDown={(e) => {
              if (e.key === "Escape") setText(null);
            }}
            onChange={(e) => setText(e.target.value)}
          />
          <button className="pill" disabled={busy || !text.trim()}>
            Добавить
          </button>
          <button type="button" disabled={busy} onClick={() => setText(null)}>
            Отмена
          </button>
        </form>
      )}
    </>
  );
}
