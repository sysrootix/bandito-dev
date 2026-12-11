import { useEffect, useRef, useState } from "react";
import { ChevronRight, LockKeyhole, Plus } from "lucide-react";
import type { Topic } from "../lib/model";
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
}: Props) {
  const [expanded, setExpanded] = useState(() => storedFolders(storageKey));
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
