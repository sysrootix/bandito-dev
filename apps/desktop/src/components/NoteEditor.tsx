import { createRoot } from "react-dom/client";
import { watchTopics } from "../lib/backend";
import { backlinks, titleKey, outbound } from "../lib/backlinks";
import type { Note } from "../lib/model";
import { NoteHistoryModal } from "./NoteHistoryModal";
import { useRef, useState, useMemo, useEffect } from "react";
import {
  Bold,
  Code2,
  Heading2,
  Italic,
  Link2,
  List,
  ListChecks,
  Paperclip,
  Quote,
  X,
} from "lucide-react";
import { useI18n } from "../lib/i18n";
import { pickAttachment } from "../lib/noteAttachments";
import { formatShortcut, usePlatform } from "../lib/platform";
import { MarkdownView } from "./MarkdownView";
import { errorMessage, Modal } from "./shared";
import "./note-editor.css";

const tools = [
  {
    key: "h2",
    ru: "Заголовок H2",
    en: "Heading 2",
    Icon: Heading2,
    prefix: "## ",
    block: true,
  },
  {
    key: "bold",
    ru: "Полужирный",
    en: "Bold",
    shortcut: "B",
    Icon: Bold,
    prefix: "**",
  },
  {
    key: "italic",
    ru: "Курсив",
    en: "Italic",
    shortcut: "I",
    Icon: Italic,
    prefix: "*",
  },
  {
    key: "list",
    ru: "Список",
    en: "Bullet list",
    Icon: List,
    prefix: "- ",
    block: true,
  },
  {
    key: "check",
    ru: "Чекбокс",
    en: "Checkbox",
    Icon: ListChecks,
    prefix: "- [ ] ",
    block: true,
  },
  {
    key: "quote",
    ru: "Цитата",
    en: "Quote",
    Icon: Quote,
    prefix: "> ",
    block: true,
  },
  {
    key: "code",
    ru: "Код",
    en: "Code",
    shortcut: "E",
    Icon: Code2,
    prefix: "`",
  },
];

function escapeLabel(label: string) {
  return label.replace(/([\\[\]\\*_~`])/g, "\\$1").replace(/[\r\n]/g, " ");
}

export function NoteEditor({
  topicId,
  value,
  onChange,
  autoFocus,
  disabled,
  onPickingChange,
}: {
  topicId: string;
  value: string;
  onChange: (body: string) => void;
  autoFocus?: boolean;
  disabled?: boolean;
  onPickingChange: (pending: boolean) => void;
}) {
  const { tr } = useI18n();
  const platform = usePlatform();
  const editor = useRef<HTMLDivElement>(null);
  const initial = useRef(value);
  const [notes, setNotes] = useState<Note[]>([]);
  const [current, setCurrent] = useState<Note>();
  const [history, setHistory] = useState(false);
  const [view, setView] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!autoFocus) return;
    const title = textarea.current
      ?.closest(".mh-reader,.topic-reader-inner")
      ?.querySelector(":scope > h2,.topic-reader-heading h1")?.textContent;
    return watchTopics((topics) => {
      const all = topics.flatMap((t) => t.notes);
      setNotes(all);
      const matches = all.filter(
        (n) =>
          n.topic_id === topicId &&
          n.body === initial.current &&
          (!title || n.title === title),
      );
      setCurrent((previous) =>
        previous
          ? all.find((n) => n.topic_id === topicId && n.id === previous.id)
          : matches.length === 1
            ? matches[0]
            : undefined,
      );
    });
  }, [topicId, autoFocus]);
  const textarea = useRef<HTMLTextAreaElement>(null);
  const [preview, setPreview] = useState(false);
  const [link, setLink] = useState<{
    text: string;
    url: string;
    start: number;
    end: number;
  } | null>(null);
  const [error, setError] = useState("");

  function replace(
    start: number,
    end: number,
    content: string,
    selectStart = content.length,
    selectEnd = selectStart,
  ) {
    const el = textarea.current;
    if (!el) return;
    onChange(el.value.slice(0, start) + content + el.value.slice(end));
    requestAnimationFrame(() => {
      el?.focus();
      el?.setSelectionRange(start + selectStart, start + selectEnd);
    });
  }
  function format(prefix: string, block?: boolean) {
    const el = textarea.current;
    if (!el) return;
    const { selectionStart: start, selectionEnd: end } = el;
    const selection = el.value.slice(start, end);
    if (block) {
      const from = el.value.slice(0, start).lastIndexOf("\n") + 1;
      const selected = el.value.slice(from, end);
      const formatted = prefix + selected.replace(/\n(?!$)/g, "\n" + prefix);
      replace(
        from,
        end,
        formatted,
        start - from + prefix.length,
        formatted.length,
      );
    } else {
      const inner = selection || tr("текст", "text");
      replace(
        start,
        end,
        prefix + inner + prefix,
        prefix.length,
        prefix.length + inner.length,
      );
    }
  }
  function toggleLink() {
    const el = textarea.current;
    if (!el) return;
    setError("");
    setLink(
      link
        ? null
        : {
            text: el.value.slice(el.selectionStart, el.selectionEnd),
            url: "",
            start: el.selectionStart,
            end: el.selectionEnd,
          },
    );
  }

  function insertLink() {
    if (!link) return;
    let url: URL;
    try {
      url = new URL(link.url.trim());
      if (!["https:", "http:"].includes(url.protocol)) throw new Error();
    } catch {
      setError(
        tr(
          "Введите адрес, который начинается с https:// или http://.",
          "Enter a URL starting with https:// or http://.",
        ),
      );
      return;
    }
    const dest = url.href.replace(/\(/g, "%28").replace(/\)/g, "%29");
    replace(
      link.start,
      link.end,
      "[" + escapeLabel(link.text.trim() || url.hostname) + "](" + dest + ")",
    );
    setLink(null);
    setError("");
  }
  async function attach() {
    const el = textarea.current;
    if (!el || disabled) return;
    const { selectionStart: start, selectionEnd: end } = el;
    onPickingChange(true);
    setError("");
    try {
      const file = await pickAttachment(topicId);
      if (file && textarea.current === el) {
        const embed = file.kind !== "file";
        const md =
          (embed ? "![" : "[") +
          escapeLabel(file.displayName) +
          "](attachment:" +
          encodeURIComponent(file.filename) +
          ")";
        replace(start, end, md);
      }
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      onPickingChange(false);
    }
  }
  return (
    <div ref={editor} className="note-editor">
      <div className="ne-bar">
        <div
          className="ne-tools"
          role="group"
          aria-label={tr("Форматирование", "Formatting")}
        >
          {tools.map(({ key, ru, en, Icon, prefix, block, shortcut }) => {
            const label = tr(ru, en);
            const title = shortcut
              ? `${label} (${formatShortcut(shortcut, platform)})`
              : label;
            return (
              <button
                key={key}
                type="button"
                title={title}
                aria-label={label}
                disabled={preview || disabled || !!link}
                onClick={() => format(prefix, block)}
              >
                <Icon size={16} />
              </button>
            );
          })}
          <button
            type="button"
            title={`${tr("Ссылка", "Link")} (${formatShortcut("K", platform)})`}
            aria-label={tr("Ссылка", "Link")}
            disabled={preview || disabled}
            aria-expanded={!!link}
            onClick={toggleLink}
          >
            <Link2 size={16} />
          </button>
          <button
            type="button"
            title={tr(
              "Прикрепить файл / фото / видео",
              "Attach file / photo / video",
            )}
            aria-label={tr(
              "Прикрепить файл / фото / видео",
              "Attach file / photo / video",
            )}
            disabled={preview || disabled || !!link}
            onClick={attach}
          >
            <Paperclip size={16} />
          </button>
        </div>
        <div
          className="ne-modes"
          role="group"
          aria-label={tr("Режим заметки", "Editor mode")}
        >
          {current && (
            <button
              type="button"
              disabled={disabled}
              onClick={() => setHistory(true)}
            >
              {tr("История", "History")}
            </button>
          )}
          {[
            { key: "edit", label: tr("Редактор", "Edit") },
            { key: "preview", label: tr("Просмотр", "Preview") },
          ].map(({ key, label }, i) => (
            <button
              type="button"
              key={key}
              aria-pressed={preview === Boolean(i)}
              disabled={disabled}
              onClick={() => {
                setPreview(Boolean(i));
                setLink(null);
                setError("");
              }}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      {link && (
        <div
          className="ne-link"
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              insertLink();
            }
            if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              setLink(null);
              setError("");
              textarea.current?.focus();
            }
          }}
        >
          <input
            autoFocus
            aria-label={tr("Адрес ссылки", "Link URL")}
            placeholder="https://…"
            value={link.url}
            onChange={(e) => setLink({ ...link, url: e.target.value })}
          />
          <input
            aria-label={tr("Текст ссылки", "Link text")}
            placeholder={tr("Текст ссылки", "Link text")}
            value={link.text}
            onChange={(e) => setLink({ ...link, text: e.target.value })}
          />
          <button
            type="button"
            className="pill"
            disabled={!link.url.trim()}
            onClick={insertLink}
          >
            {tr("Вставить", "Insert")}
          </button>
          <button
            type="button"
            aria-label={tr("Отменить ссылку", "Cancel link")}
            onClick={() => {
              setLink(null);
              setError("");
            }}
          >
            <X size={14} />
          </button>
        </div>
      )}
      {preview ? (
        <div ref={setView} className="ne-preview">
          {value.trim() ? (
            <MarkdownView topicId={topicId} markdown={value} />
          ) : (
            <span className="muted">
              {tr(
                "Здесь появится текст заметки.",
                "Note preview will appear here.",
              )}
            </span>
          )}
        </div>
      ) : (
        <textarea
          ref={textarea}
          aria-label={tr("Текст заметки", "Note text")}
          autoFocus={autoFocus}
          readOnly={disabled || !!link}
          onKeyDown={(e) => {
            if (
              disabled ||
              link ||
              e.nativeEvent.isComposing ||
              e.shiftKey ||
              e.altKey ||
              !(e.metaKey || e.ctrlKey)
            )
              return;
            const marker = { KeyB: "**", KeyI: "*", KeyE: "`" }[e.code];
            if (marker) {
              e.preventDefault();
              format(marker);
            } else if (e.code === "KeyK") {
              e.preventDefault();
              toggleLink();
            } else if (e.key === "Enter") {
              e.preventDefault();
              const form = e.currentTarget.form;
              const submit = form?.querySelector<HTMLButtonElement>(
                'button[type="submit"], button:not([type])',
              );
              if (submit && !submit.disabled) form?.requestSubmit(submit);
            }
          }}
          placeholder={tr("Текст заметки…", "Write a note…")}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      )}
      {current && (
        <NoteLinks notes={notes} note={current} body={value} view={view} />
      )}
      {current && history && (
        <NoteHistoryModal
          note={{ ...current, body: value }}
          close={() => setHistory(false)}
          form={editor.current?.closest("form") ?? null}
        />
      )}
      {error && (
        <small className="ne-error" role="alert">
          {error}
        </small>
      )}
    </div>
  );
}

// Keep React's Markdown text nodes intact, including task checkboxes and links.
// Position the clickable areas over the rendered text after wrapping.
function WikiTargets({
  view,
  targets,
  open,
}: {
  view: HTMLElement;
  targets: Note[];
  open: (note: Note) => void;
}) {
  const [areas, setAreas] = useState<
    { note: Note; left: number; top: number; width: number; height: number }[]
  >([]);
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (
      !targets.length ||
      !host.current ||
      typeof ResizeObserver === "undefined"
    )
      return;
    const layer = host.current;
    const byTitle = new Map(targets.map((n) => [titleKey(n.title), n]));
    const measure = () => {
      const box = layer.getBoundingClientRect();
      const result: typeof areas = [];
      const walker = document.createTreeWalker(view, NodeFilter.SHOW_TEXT);
      let node: Node | null;
      while ((node = walker.nextNode())) {
        if (node.parentElement?.closest("a,code,pre,button")) continue;
        // Marked may split adjacent brackets into separate text nodes.
        if (node.previousSibling?.nodeType === Node.TEXT_NODE) continue;
        let text = node.textContent || "";
        const nodes = [node];
        while (nodes.at(-1)?.nextSibling?.nodeType === Node.TEXT_NODE) {
          const next = nodes.at(-1)!.nextSibling!;
          nodes.push(next);
          text += next.textContent;
        }
        function point(offset: number): [Node, number] {
          for (const part of nodes) {
            const size = part.textContent?.length ?? 0;
            if (offset <= size) return [part, offset];
            offset -= size;
          }
          return [nodes[0], 0];
        }
        for (const match of text.matchAll(/(?<![\\!])\[\[([^\[\]\n]+)\]\]/gu)) {
          const key = titleKey(match[1].split("|")[0]);
          const note = byTitle.get(key);
          if (!note) continue;
          const range = document.createRange();
          range.setStart(...point(match.index!));
          range.setEnd(...point(match.index! + match[0].length));
          const bounds = view.getBoundingClientRect();
          for (const rect of Array.from(range.getClientRects())) {
            const top = Math.max(rect.top, bounds.top),
              bottom = Math.min(rect.bottom, bounds.bottom);
            if (bottom > top)
              result.push({
                note,
                left: rect.left - box.left,
                top: top - box.top,
                width: rect.width,
                height: bottom - top,
              });
          }
        }
      }
      setAreas(result);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(view);
    view.addEventListener("scroll", measure);
    return () => {
      observer.disconnect();
      view.removeEventListener("scroll", measure);
    };
  }, [view, targets]);
  return (
    <div ref={host} style={{ position: "relative", height: 0 }}>
      {areas.map(({ note, ...rect }, index) => (
        <button
          key={index}
          type="button"
          title={note.title}
          aria-label={note.title}
          tabIndex={-1}
          style={{
            ...rect,
            position: "absolute",
            background: "rgba(235,135,40,.16)",
            borderRadius: 4,
            padding: 0,
            minHeight: 0,
            cursor: "pointer",
          }}
          onClick={() => open(note)}
        />
      ))}
    </div>
  );
}

function NoteLinks({
  notes,
  note,
  body,
  view,
}: {
  notes: Note[];
  note: Note;
  body: string;
  view?: HTMLElement | null;
}) {
  const { tr } = useI18n();
  const [selected, setSelected] = useState<Note>();
  const active = selected && notes.find((n) => n.id === selected.id);
  const [reader, setReader] = useState<HTMLDivElement | null>(null);
  const incoming = useMemo(() => backlinks(notes, note), [notes, note]);
  const outgoing = useMemo(
    () => outbound(notes, note.id, body),
    [notes, note.id, body],
  );
  return (
    <>
      {view && outgoing.length > 0 && (
        <WikiTargets view={view} targets={outgoing} open={setSelected} />
      )}
      {[outgoing, incoming].map(
        (items, i) =>
          items.length > 0 && (
            <div
              key={i}
              style={{
                display: "flex",
                gap: 6,
                flexWrap: "wrap",
                alignItems: "center",
                padding: 8,
                borderTop: "1px solid var(--line)",
              }}
            >
              <small className="muted">
                {i
                  ? tr("Связанные заметки", "Backlinks")
                  : tr("Ссылки", "Links")}
              </small>
              {items.map((n) => (
                <button
                  className="pill"
                  type="button"
                  key={n.id}
                  style={{
                    background: "var(--hover)",
                    overflowWrap: "anywhere",
                  }}
                  onClick={() => setSelected(n)}
                >
                  {i ? n.title : "[[" + n.title + "]]"}
                </button>
              ))}
            </div>
          ),
      )}
      {active && (
        <Modal title={active.title} close={() => setSelected(undefined)}>
          <div style={{ overflow: "auto", maxHeight: "60vh" }}>
            <div ref={setReader}>
              <MarkdownView topicId={active.topic_id} markdown={active.body} />
            </div>
            <NoteLinks
              notes={notes}
              note={active}
              body={active.body}
              view={reader}
            />
          </div>
        </Modal>
      )}
    </>
  );
}

// The two read-only surfaces render MarkdownView directly, without NoteEditor.
// Mount a sibling only for active note readers, never in chat or search results.
function watchReaders() {
  const roots = new Map<HTMLElement, () => void>();
  const selector =
    ".mh-library .mh-reader > .markdown-view, .topic-reader-inner > .markdown-view";
  function refresh() {
    for (const [view, dispose] of roots) {
      if (!view.isConnected) {
        dispose();
        roots.delete(view);
      }
    }
    for (const view of document.querySelectorAll<HTMLElement>(selector)) {
      if (roots.has(view)) continue;
      const parent = view.parentElement!;
      const title = parent.querySelector(
        ":scope > h2, .topic-reader-heading h1",
      )?.textContent;
      const topic = parent.querySelector<HTMLButtonElement>(
        ".mh-reader-tools button",
      )?.title;
      if (
        !title ||
        (parent.matches(".mh-reader") && !parent.querySelector(".mh-byline"))
      )
        continue;
      const host = document.createElement("div");
      view.after(host);
      const root = createRoot(host);
      const stop = watchTopics((topics) => {
        if (!view.isConnected) return;
        const notes = topics.flatMap((t) => t.notes);
        const matches = topics
          .filter((t) => !topic || t.title === topic)
          .flatMap((t) => t.notes)
          .filter((n) => n.title === title);
        root.render(
          matches.length === 1 ? (
            <NoteLinks
              key={matches[0].id}
              view={view}
              notes={notes}
              note={matches[0]}
              body={matches[0].body}
            />
          ) : null,
        );
      });
      roots.set(view, () => {
        stop();
        root.unmount();
        host.remove();
      });
    }
  }
  const observer = new MutationObserver((records) => {
    if (
      [...roots.keys()].some((view) => !view.isConnected) ||
      records.some((record) =>
        Array.from(record.addedNodes).some(
          (n) =>
            n instanceof Element &&
            (n.matches(selector) || n.querySelector(".markdown-view")),
        ),
      )
    )
      refresh();
  });
  observer.observe(document.body, { childList: true, subtree: true });
  refresh();
  import.meta.hot?.dispose(() => {
    observer.disconnect();
    for (const dispose of roots.values()) dispose();
  });
}
if (
  typeof document !== "undefined" &&
  document.body &&
  typeof MutationObserver !== "undefined"
)
  watchReaders();
