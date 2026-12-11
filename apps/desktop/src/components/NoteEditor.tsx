import { useRef, useState } from "react";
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
import { pickAttachment } from "../lib/noteAttachments";
import { MarkdownView } from "./MarkdownView";
import { errorMessage } from "./shared";
import "./note-editor.css";

const tools = [
  { label: "Заголовок H2", Icon: Heading2, prefix: "## ", block: true },
  { label: "Полужирный", Icon: Bold, prefix: "**" },
  { label: "Курсив", Icon: Italic, prefix: "*" },
  { label: "Список", Icon: List, prefix: "- ", block: true },
  { label: "Чекбокс", Icon: ListChecks, prefix: "- [ ] ", block: true },
  { label: "Цитата", Icon: Quote, prefix: "> ", block: true },
  { label: "Код", Icon: Code2, prefix: "`" },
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
      const inner = selection || "текст";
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
      setError("Введите адрес, который начинается с https:// или http://.");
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
    <div className="note-editor">
      <div className="ne-bar">
        <div className="ne-tools" role="group" aria-label="Форматирование">
          {tools.map(({ label, Icon, prefix, block }) => (
            <button
              key={label}
              type="button"
              title={label}
              aria-label={label}
              disabled={preview || disabled || !!link}
              onClick={() => format(prefix, block)}
            >
              <Icon size={16} />
            </button>
          ))}
          <button
            type="button"
            title="Ссылка"
            aria-label="Ссылка"
            disabled={preview || disabled}
            aria-expanded={!!link}
            onClick={toggleLink}
          >
            <Link2 size={16} />
          </button>
          <button
            type="button"
            title="Прикрепить файл / фото / видео"
            aria-label="Прикрепить файл / фото / видео"
            disabled={preview || disabled || !!link}
            onClick={attach}
          >
            <Paperclip size={16} />
          </button>
        </div>
        <div className="ne-modes" role="group" aria-label="Режим заметки">
          {["Редактор", "Просмотр"].map((name, i) => (
            <button
              type="button"
              key={name}
              aria-pressed={preview === Boolean(i)}
              disabled={disabled}
              onClick={() => {
                setPreview(Boolean(i));
                setLink(null);
                setError("");
              }}
            >
              {name}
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
            aria-label="Адрес ссылки"
            placeholder="https://…"
            value={link.url}
            onChange={(e) => setLink({ ...link, url: e.target.value })}
          />
          <input
            aria-label="Текст ссылки"
            placeholder="Текст ссылки"
            value={link.text}
            onChange={(e) => setLink({ ...link, text: e.target.value })}
          />
          <button
            type="button"
            className="pill"
            disabled={!link.url.trim()}
            onClick={insertLink}
          >
            Вставить
          </button>
          <button
            type="button"
            aria-label="Отменить ссылку"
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
        <div className="ne-preview">
          {value.trim() ? (
            <MarkdownView topicId={topicId} markdown={value} />
          ) : (
            <span className="muted">Здесь появится текст заметки.</span>
          )}
        </div>
      ) : (
        <textarea
          ref={textarea}
          aria-label="Текст заметки"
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
          placeholder="Текст заметки…"
          value={value}
          onChange={(e) => onChange(e.target.value)}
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
