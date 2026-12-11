import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  FilePlus,
  FolderPlus,
  Check,
  ChevronRight,
  LockKeyhole,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { reservedTopicIds, type Topic } from "../lib/model";
import { setTopicPrivacy } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { errorMessage } from "./shared";
import type { FolderHierarchy } from "./folderHierarchy";
import { TopicIcon } from "./shared";
import "./folder-tree.css";

interface Props {
  hierarchy: FolderHierarchy;
  selectedId?: string;
  storageKey: string;
  busy: boolean;
  open: (id: string) => void;
  create: (parentId: string) => void;
  createNote: (topicId: string) => void;
  onDeleteTopic: (id: string) => void;
  onPrivacyChanged?: () => void | Promise<void>;
}

function storedFolders(key: string): Set<string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    if (Array.isArray(value)) {
      return new Set(value.filter((id) => typeof id === "string"));
    }
  } catch {
    // Browsers may disable local storage.
  }
  return new Set();
}

export function FolderTree({
  hierarchy,
  selectedId,
  storageKey,
  busy,
  open,
  create,
  createNote,
  onDeleteTopic,
  onPrivacyChanged,
}: Props) {
  const { tr } = useI18n();
  const [expanded, setExpanded] = useState(() => storedFolders(storageKey));
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [menu, setMenu] = useState<{
    topic: Topic;
    x: number;
    y: number;
    trigger: HTMLElement;
  } | null>(null);
  const [confirmMenu, setConfirmMenu] = useState(false);
  const [privacyError, setPrivacyError] = useState("");
  const [changingPrivacy, setChangingPrivacy] = useState(false);
  const popup = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = popup.current;
    if (!menu || !el) return;
    const r = el.getBoundingClientRect();
    el.style.left =
      Math.max(4, Math.min(menu.x, window.innerWidth - r.width - 4)) + "px";
    el.style.top =
      Math.max(4, Math.min(menu.y, window.innerHeight - r.height - 4)) + "px";
    el.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus({
      preventScroll: true,
    });
  }, [menu, confirmMenu]);
  useLayoutEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    const outside = (e: PointerEvent) => {
      if (!popup.current?.contains(e.target as Node)) close();
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close();
        menu.trigger.focus({ preventScroll: true });
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", escape);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", escape);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  }, [menu]);
  function choose(action: (id: string) => void) {
    if (!menu) return;
    setMenu(null);
    menu.trigger.focus({ preventScroll: true });
    action(menu.topic.id);
  }
  const confirmLabel = useRef<HTMLSpanElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (confirmId) confirmLabel.current?.focus();
  }, [confirmId]);
  const lastSelection = useRef<string | undefined>(undefined);
  useEffect(() => {
    // Reading a topic refreshes the vault. Reveal its ancestors only on navigation.
    if (selectedId === lastSelection.current) return;
    lastSelection.current = selectedId;
    if (!selectedId) return;
    const path = hierarchy.ancestors(selectedId).map((topic) => topic.id);
    setExpanded((current) =>
      path.every((id) => current.has(id))
        ? current
        : new Set([...current, ...path]),
    );
  }, [selectedId, hierarchy]);
  useEffect(() => {
    try {
      localStorage.setItem(storageKey, JSON.stringify([...expanded]));
    } catch {
      // The tree still works for this session.
    }
  }, [expanded, storageKey]);

  function toggle(id: string) {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function branch(topic: Topic) {
    const children = hierarchy.children.get(topic.id);
    const isOpen = expanded.has(topic.id);
    const label =
      (isOpen ? tr("Свернуть ", "Collapse ") : tr("Раскрыть ", "Expand ")) +
      topic.title;
    const addLabel = tr(
      `Создать тему внутри «${topic.title}»`,
      `Create topic inside "${topic.title}"`,
    );
    const confirming = confirmId === topic.id;
    const deleteLabel = tr(
      `Удалить тему «${topic.title}»`,
      `Delete topic "${topic.title}"`,
    );
    return (
      <li key={topic.id}>
        <div
          onContextMenu={(e) => {
            e.preventDefault();
            const trigger =
              e.currentTarget.querySelector<HTMLElement>(".topic-link")!;
            const rect = trigger.getBoundingClientRect();
            setConfirmId(null);
            setConfirmMenu(false);
            setMenu({
              topic,
              x: e.clientX || rect.left,
              y: e.clientY || rect.bottom,
              trigger,
            });
          }}
          className={"folder-row" + (selectedId === topic.id ? " current" : "")}
        >
          {children ? (
            <button
              type="button"
              className="folder-toggle"
              aria-label={label}
              title={label}
              aria-expanded={isOpen}
              onClick={() => toggle(topic.id)}
            >
              <ChevronRight size={13} aria-hidden="true" />
            </button>
          ) : (
            <span className="folder-spacer" />
          )}
          <button
            type="button"
            className="topic-link"
            onClick={() => open(topic.id)}
            aria-current={selectedId === topic.id ? "page" : undefined}
            title={topic.title}
          >
            <TopicIcon topic={topic} />
            <span className="folder-title">{topic.title}</span>
            {topic.unread > 0 ? (
              <i>{topic.unread}</i>
            ) : (
              topic.private_by_default && (
                <LockKeyhole
                  size={12}
                  aria-label={tr("Приватная тема", "Private topic")}
                />
              )
            )}
          </button>
          <button
            type="button"
            className="folder-add"
            aria-label={addLabel}
            title={addLabel}
            disabled={busy}
            onClick={() => create(topic.id)}
          >
            <Plus size={14} aria-hidden="true" />
          </button>
          {!reservedTopicIds.includes(topic.id) && (
            <div
              className="folder-delete-actions"
              onMouseDown={(event) => {
                // WebKit blurs the prompt before a button click unless focus is set explicitly.
                const button = (event.target as Element).closest("button");
                if (confirming && event.button === 0 && button) {
                  event.preventDefault();
                  button.focus();
                }
              }}
              onBlur={(event) => {
                if (
                  confirming &&
                  !event.currentTarget.contains(event.relatedTarget)
                )
                  setConfirmId(null);
              }}
              onKeyDown={(event) => {
                if (confirming && event.key === "Escape") {
                  event.stopPropagation();
                  cancelButton.current?.focus();
                  setConfirmId(null);
                }
              }}
            >
              {confirming && (
                <>
                  <span
                    ref={confirmLabel}
                    tabIndex={-1}
                    aria-label={deleteLabel + "?"}
                  >
                    {tr("Удалить?", "Delete?")}
                  </span>
                  <button
                    type="button"
                    className="folder-action folder-confirm"
                    aria-label={tr(
                      `Подтвердить удаление темы «${topic.title}»`,
                      `Confirm deleting topic "${topic.title}"`,
                    )}
                    title={tr("Подтвердить удаление", "Confirm deletion")}
                    disabled={busy}
                    onClick={() => {
                      setConfirmId(null);
                      onDeleteTopic(topic.id);
                    }}
                  >
                    <Check size={14} aria-hidden="true" />
                  </button>
                </>
              )}
              <button
                ref={confirming ? cancelButton : undefined}
                type="button"
                className={
                  "folder-action" + (confirming ? "" : " folder-reveal")
                }
                aria-label={
                  confirming
                    ? tr("Отменить удаление", "Cancel deletion")
                    : deleteLabel
                }
                title={
                  confirming
                    ? tr("Отменить удаление", "Cancel deletion")
                    : deleteLabel
                }
                disabled={busy}
                onClick={() => setConfirmId(confirming ? null : topic.id)}
              >
                {confirming ? (
                  <X size={14} aria-hidden="true" />
                ) : (
                  <Trash2 size={14} aria-hidden="true" />
                )}
              </button>
            </div>
          )}
        </div>
        {children && isOpen && (
          <ul className="folder-children">{children.map(branch)}</ul>
        )}
      </li>
    );
  }

  return (
    <nav className="folder-tree" aria-label={tr("Папки и темы", "Folders and topics")}>
      {Array.from(hierarchy.groups, ([group, roots]) => (
        <div className="topic-group" key={group}>
          <h3>{group}</h3>
          <ul aria-label={group}>{roots.map(branch)}</ul>
        </div>
      ))}
      {privacyError && <p role="alert">{privacyError}</p>}
      {menu &&
        createPortal(
          <div
            ref={popup}
            className="folder-menu"
            role="menu"
            aria-label={tr(
              `Действия с папкой «${menu.topic.title}»`,
              `Actions for folder "${menu.topic.title}"`,
            )}
            onMouseDown={(e) => {
              // WebKit otherwise blurs the menu before dispatching the button click.
              if (e.button === 0) e.preventDefault();
            }}
            onBlur={(e) => {
              if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget))
                setMenu(null);
            }}
            onKeyDown={(e) => {
              const buttons = Array.from(
                e.currentTarget.querySelectorAll<HTMLButtonElement>(
                  "button:not(:disabled)",
                ),
              );
              const index = buttons.indexOf(
                document.activeElement as HTMLButtonElement,
              );
              const next = {
                ArrowDown: index + 1,
                ArrowUp: index - 1,
                Home: 0,
                End: buttons.length - 1,
              }[e.key];
              if (next !== undefined && buttons.length) {
                e.preventDefault();
                buttons[(next + buttons.length) % buttons.length].focus();
              }
            }}
          >
            {confirmMenu ? (
              <>
                <span className="folder-menu-question">
                  {tr(
                    `Удалить папку «${menu.topic.title}» и её заметки?`,
                    `Delete folder "${menu.topic.title}" and its notes?`,
                  )}
                </span>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => setConfirmMenu(false)}
                >
                  <X size={15} />
                  {tr("Отмена", "Cancel")}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  className="danger"
                  disabled={busy}
                  onClick={() => choose(onDeleteTopic)}
                >
                  <Trash2 size={15} />
                  {tr("Подтвердить удаление", "Confirm deletion")}
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy}
                  onClick={() => choose(createNote)}
                >
                  <FilePlus size={15} />
                  {tr("Новая заметка", "New Note")}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy}
                  onClick={() => choose(create)}
                >
                  <FolderPlus size={15} />
                  {tr("Новая подпапка", "New Subfolder")}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  disabled={
                    busy ||
                    changingPrivacy ||
                    hierarchy
                      .ancestors(menu.topic.id)
                      .some((parent) => parent.private_by_default)
                  }
                  onClick={() =>
                    choose(async (id) => {
                      setPrivacyError("");
                      setChangingPrivacy(true);
                      try {
                        await setTopicPrivacy(
                          id,
                          !menu.topic.private_by_default,
                        );
                        await onPrivacyChanged?.();
                        open(id);
                      } catch (cause) {
                        setPrivacyError(errorMessage(cause));
                      } finally {
                        setChangingPrivacy(false);
                      }
                    })
                  }
                >
                  <LockKeyhole size={15} />
                  {menu.topic.private_by_default
                    ? tr("Открыть для AI", "Allow AI")
                    : tr("Сделать приватной", "Make Private")}
                </button>
                {!reservedTopicIds.includes(menu.topic.id) && (
                  <>
                    <hr />
                    <button
                      type="button"
                      role="menuitem"
                      className="danger"
                      disabled={busy}
                      onClick={() => setConfirmMenu(true)}
                    >
                      <Trash2 size={15} />
                      {tr("Удалить папку", "Delete Folder")}
                    </button>
                  </>
                )}
              </>
            )}
          </div>,
          document.body,
        )}
    </nav>
  );
}
