import { useEffect, useRef, useState } from "react";
import {
  Check,
  ChevronRight,
  LockKeyhole,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { reservedTopicIds, type Topic } from "../lib/model";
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
  onDeleteTopic: (id: string) => void;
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
  onDeleteTopic,
}: Props) {
  const [expanded, setExpanded] = useState(() => storedFolders(storageKey));
  const [confirmId, setConfirmId] = useState<string | null>(null);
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
    const label = (isOpen ? "Свернуть " : "Раскрыть ") + topic.title;
    const addLabel = "Создать тему внутри «" + topic.title + "»";
    const confirming = confirmId === topic.id;
    const deleteLabel = `Удалить тему «${topic.title}»`;
    return (
      <li key={topic.id}>
        <div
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
            <span>{topic.title}</span>
            {topic.unread > 0 ? (
              <i>{topic.unread}</i>
            ) : (
              topic.private_by_default && (
                <LockKeyhole size={12} aria-label="Приватная тема" />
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
                    Удалить?
                  </span>
                  <button
                    type="button"
                    className="folder-action folder-confirm"
                    aria-label={`Подтвердить удаление темы «${topic.title}»`}
                    title="Подтвердить удаление"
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
                aria-label={confirming ? "Отменить удаление" : deleteLabel}
                title={confirming ? "Отменить удаление" : deleteLabel}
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
    <nav className="folder-tree" aria-label="Папки и темы">
      {Array.from(hierarchy.groups, ([group, roots]) => (
        <div className="topic-group" key={group}>
          <h3>{group}</h3>
          <ul aria-label={group}>{roots.map(branch)}</ul>
        </div>
      ))}
    </nav>
  );
}
