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
import { useI18n } from "../lib/i18n";
import { pickAttachment } from "../lib/noteAttachments";
import { formatShortcut, usePlatform } from "../lib/platform";
import { MarkdownView } from "./MarkdownView";
import { errorMessage } from "./shared";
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
    <div className="note-editor">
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
        <div className="ne-preview">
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
      {error && (
        <small className="ne-error" role="alert">
          {error}
        </small>
      )}
    </div>
  );
}
