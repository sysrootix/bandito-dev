import { useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Bold, Italic, Link, List, Paperclip, Send, X } from "lucide-react";
import { backend } from "../lib/backend";
import type { MailAttachment } from "../lib/mail";
import { errorMessage } from "./shared";

type Draft = { body: string; html: string; attachments: MailAttachment[] };

function webLink(value: string) {
  try {
    const url = new URL(value);
    if (url.protocol === "https:" || url.protocol === "http:") return url.href;
  } catch {
    // The address field reports an incomplete address inline.
  }
  return null;
}

function readBody(editor: HTMLElement) {
  const copy = editor.cloneNode(true) as HTMLElement;
  const links = new Set<string>();
  for (const el of copy.querySelectorAll("*")) {
    const tag = el.tagName.toLowerCase();
    const href = tag === "a" && webLink(el.getAttribute("href") ?? "");
    if (href) {
      if (el.textContent !== href) links.add(href);
    } else if (
      !["p", "div", "br", "b", "strong", "i", "em", "ul", "ol", "li"].includes(
        tag,
      )
    ) {
      el.replaceWith(...el.childNodes);
      continue;
    }
    for (const name of el.getAttributeNames()) el.removeAttribute(name);
    if (href) el.setAttribute("href", href);
  }
  const body = [editor.innerText.trim(), ...links].join("\n");
  return { body, html: copy.innerHTML };
}

export function MailDraftForm({
  label,
  inline = false,
  fields,
  send,
  busy,
}: {
  label: string;
  inline?: boolean;
  fields?: (disabled: boolean) => ReactNode;
  send: (draft: Draft) => Promise<void>;
  busy?: (sending: boolean) => void;
}) {
  const labelId = useId();
  const editor = useRef<HTMLDivElement>(null);
  const savedRange = useRef<Range | null>(null);
  const linkInput = useRef<HTMLInputElement>(null);
  const locked = useRef(false);
  const [url, setUrl] = useState<string | null>(null);
  const [attachments, setAttachments] = useState<MailAttachment[]>([]);
  const [hasText, setHasText] = useState(false);
  const [picking, setPicking] = useState(false);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");

  function update() {
    setHasText(!!editor.current?.innerText.trim());
  }
  function restoreSelection() {
    editor.current?.focus();
    const selection = window.getSelection();
    if (
      selection &&
      savedRange.current &&
      editor.current?.contains(savedRange.current.commonAncestorContainer)
    ) {
      selection.removeAllRanges();
      selection.addRange(savedRange.current);
    }
  }
  function format(command: string, value?: string) {
    restoreSelection();
    document.execCommand("styleWithCSS", false, "false");
    document.execCommand(command, false, value);
    update();
  }
  function insertLink() {
    const href = webLink(url?.trim() ?? "");
    if (!href) {
      setError("Введите полный адрес ссылки, начиная с https:// или http://.");
      linkInput.current?.focus();
      return;
    }
    restoreSelection();
    if (window.getSelection()?.isCollapsed) {
      const anchor = document.createElement("a");
      anchor.href = href;
      anchor.textContent = href;
      document.execCommand("insertHTML", false, anchor.outerHTML);
    } else {
      document.execCommand("createLink", false, href);
    }
    update();
    setUrl(null);
    setError("");
  }
  async function attach() {
    if (locked.current) return;
    locked.current = true;
    setPicking(true);
    setError("");
    try {
      const file = await backend.pickMailAttachment();
      if (file) {
        if (file.size > 15 * 1024 * 1024)
          throw new Error("Размер файла превышает 15 МБ.");
        setAttachments((files) => [...files, file]);
      }
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      locked.current = false;
      setPicking(false);
    }
  }
  const empty = !hasText && !attachments.length;
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (locked.current || !editor.current || empty || url !== null) return;
    locked.current = true;
    setSending(true);
    busy?.(true);
    setError("");
    try {
      await send({ ...readBody(editor.current), attachments });
      editor.current?.replaceChildren();
      savedRange.current = null;
      setHasText(false);
      setAttachments([]);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      busy?.(false);
      locked.current = false;
      setSending(false);
    }
  }

  return (
    <form className={inline ? "mail-reply" : "mail-compose"} onSubmit={submit}>
      {fields?.(sending)}
      <span className="mail-editor-label" id={labelId}>
        {label}
      </span>
      <div className="mail-editor-box">
        <div
          className="mail-format"
          role="group"
          aria-label="Форматирование письма"
        >
          {(
            [
              ["Полужирный", Bold, "bold"],
              ["Курсив", Italic, "italic"],
              ["Список", List, "insertUnorderedList"],
              ["Ссылка", Link, "link"],
            ] as const
          ).map(([name, Icon, command]) => (
            <button
              key={command}
              type="button"
              aria-label={name}
              title={name}
              disabled={sending || url !== null}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                if (command === "link") {
                  setUrl("");
                  setError("");
                } else format(command);
              }}
            >
              <Icon size={15} />
            </button>
          ))}
        </div>
        {url !== null && (
          <div className="mail-link-field">
            <input
              autoFocus
              ref={linkInput}
              aria-label="Адрес ссылки"
              placeholder="https://…"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  insertLink();
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  setUrl(null);
                  setError("");
                  restoreSelection();
                }
              }}
            />
            <button type="button" onClick={insertLink}>
              Вставить
            </button>
            <button
              type="button"
              aria-label="Отменить ссылку"
              onClick={() => {
                setUrl(null);
                setError("");
                restoreSelection();
              }}
            >
              <X size={14} />
            </button>
          </div>
        )}
        <div
          className="mail-editable"
          ref={editor}
          role="textbox"
          aria-multiline="true"
          aria-labelledby={labelId}
          contentEditable={!sending}
          suppressContentEditableWarning
          onInput={update}
          onSelect={() => {
            const selection = window.getSelection();
            if (
              selection?.rangeCount &&
              editor.current?.contains(
                selection.getRangeAt(0).commonAncestorContainer,
              )
            ) {
              savedRange.current = selection.getRangeAt(0).cloneRange();
            }
          }}
          onDrop={(e) => e.preventDefault()}
          onPaste={(e) => {
            e.preventDefault();
            document.execCommand(
              "insertText",
              false,
              e.clipboardData.getData("text/plain"),
            );
            update();
          }}
        />
      </div>
      {!!attachments.length && (
        <div className="mail-files" aria-label="Вложения">
          {attachments.map((file, i) => (
            <span key={i} className="mail-attachment">
              <Paperclip size={13} />
              <span>{file.filename}</span>
              <button
                type="button"
                aria-label={"Удалить " + file.filename}
                disabled={sending}
                onClick={() =>
                  setAttachments((files) =>
                    files.filter((_, index) => index !== i),
                  )
                }
              >
                <X size={13} />
              </button>
            </span>
          ))}
        </div>
      )}
      {error && (
        <p className="mail-status" role="alert">
          {error}
        </p>
      )}
      <div className="mail-draft-actions">
        <button
          type="button"
          className="mail-plain"
          onClick={attach}
          disabled={picking || sending}
          title="Прикрепить файл или фото до 15 МБ"
        >
          <Paperclip size={15} />
          {picking ? "Выбираем…" : "Прикрепить"}
        </button>
        <button
          type="submit"
          className="mail-primary"
          disabled={picking || sending || empty || url !== null}
        >
          <Send size={15} />
          {sending ? "Отправляем…" : "Отправить"}
        </button>
      </div>
    </form>
  );
}
