import { useEffect, useMemo, useState } from "react";
import { backend, submitRevision, type Revision } from "../lib/backend";
import { useI18n } from "../lib/i18n";
import type { Note } from "../lib/model";
import { Modal, errorMessage } from "./shared";
import { SelectDropdown } from "./SelectDropdown";

// Longest common subsequence with bounded memory for large imported notes.
function diff(current: string, previous: string) {
  const left = current.split("\n"),
    right = previous.split("\n");
  const result: { mark: string; text: string }[] = [];
  let i = 0,
    j = 0;
  while (i < left.length && left[i] === right[j]) {
    result.push({ mark: " ", text: left[i++] });
    j++;
  }
  const tail: string[] = [];
  while (left.length > i && right.length > j && left.at(-1) === right.at(-1)) {
    tail.push(left.pop()!);
    right.pop();
  }
  const rows = left.length - i,
    cols = right.length - j;
  const start = i;
  const grid =
    rows && cols && rows * cols <= 500000
      ? new Uint32Array((rows + 1) * (cols + 1))
      : null;
  const at = (a: number, b: number) => (a - start) * (cols + 1) + b - start;
  if (grid)
    for (let a = left.length - 1; a >= i; a--)
      for (let b = right.length - 1; b >= j; b--)
        grid[at(a, b)] =
          left[a] === right[b]
            ? 1 + grid[at(a + 1, b + 1)]
            : Math.max(grid[at(a + 1, b)], grid[at(a, b + 1)]);
  while (i < left.length || j < right.length) {
    if (i < left.length && left[i] === right[j]) {
      result.push({ mark: " ", text: left[i++] });
      j++;
    } else if (
      j >= right.length ||
      (i < left.length && (!grid || grid[at(i + 1, j)] >= grid[at(i, j + 1)]))
    )
      result.push({ mark: "−", text: left[i++] });
    else result.push({ mark: "+", text: right[j++] });
  }
  return result.concat(tail.reverse().map((text) => ({ mark: " ", text })));
}

export function NoteHistoryModal({
  note,
  close,
  form,
}: {
  note: Note;
  close: () => void;
  form: HTMLFormElement | null;
}) {
  const { tr, locale } = useI18n();
  const [items, setItems] = useState<Revision[]>();
  const [index, setIndex] = useState(0);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    backend.getNoteHistory(note.id).then(
      (rows) => {
        if (live)
          setItems(rows.filter((row) => row.note.topic_id === note.topic_id));
      },
      (e) => {
        if (live) setError(errorMessage(e));
      },
    );
    return () => {
      live = false;
    };
  }, [note.id, note.topic_id]);
  const version = items?.[index];
  const lines = useMemo(
    () => (version ? diff(note.body, version.note.body) : []),
    [note.body, version],
  );
  function restore() {
    if (!version || !form) return;
    if (submitRevision(form, version)) close();
    else
      setError(
        tr(
          "Не удалось восстановить заметку. Повторите попытку.",
          "Could not restore this note. Please try again.",
        ),
      );
  }
  return (
    <Modal title={tr("История", "History") + " · " + note.title} close={close}>
      {error && <p role="alert">{error}</p>}
      {!items && !error && "…"}
      {items?.length === 0 && (
        <p>{tr("Пока нет прошлых версий.", "No previous versions yet.")}</p>
      )}
      {version && (
        <>
          <SelectDropdown
            label={tr("Версия", "Revision")}
            value={String(index)}
            onChange={(val) => setIndex(Number(val))}
            options={(items ?? []).map((item, i) => ({
              value: String(i),
              label: new Date(Number(item.revision_id)).toLocaleString(locale),
            }))}
          />
          <p className="muted">
            {tr(
              "− Сейчас   + После восстановления",
              "− Current   + After restore",
            )}
          </p>
          <pre
            style={{
              whiteSpace: "pre-wrap",
              overflowWrap: "anywhere",
              maxHeight: "45vh",
              overflow: "auto",
              background: "var(--canvas)",
              padding: 10,
              userSelect: "text",
            }}
          >
            {lines.map(({ mark, text }, i) => (
              <div
                key={i}
                style={{
                  background:
                    mark === "+"
                      ? "rgba(40,180,120,.16)"
                      : mark === "−"
                        ? "rgba(240,85,75,.16)"
                        : undefined,
                }}
              >
                {mark} {text}
              </div>
            ))}
          </pre>
          <button
            type="button"
            className="primary"
            disabled={!form || version.note.body === note.body}
            style={{ color: "#ffffff" }}
            onClick={restore}
          >
            {tr("Восстановить", "Restore")}
          </button>
        </>
      )}
    </Modal>
  );
}
