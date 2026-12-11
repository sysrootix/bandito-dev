import { useMemo, useState } from "react";
import { Folder, LockKeyhole } from "lucide-react";
import { backend } from "../lib/backend";
import { Modal, Toggle, TopicIcon } from "./shared";
import type { Topic } from "../lib/model";
import type { FolderHierarchy } from "./folderHierarchy";
import { SelectDropdown } from "./SelectDropdown";
import type { Act } from "./TopicView";

const icons = [
  ["layers", "Слои"],
  ["lightbulb", "Идея"],
  ["compass", "Компас"],
  ["🎙", "Микрофон"],
  ["🚀", "Ракета"],
  ["house", "Дом"],
];

export function CreateTopic({
  topics,
  hierarchy,
  initialParent,
  act,
  busy,
  close,
  open,
}: {
  topics: Topic[];
  hierarchy: FolderHierarchy;
  initialParent: string;
  act: Act;
  busy: boolean;
  close: () => void;
  open: (id: string) => void;
}) {
  const [parentId, setParentId] = useState(initialParent);
  const parent = topics.find((topic) => topic.id === parentId);
  const privateParent =
    !!parent &&
    [parent, ...hierarchy.ancestors(parent.id)].some(
      (topic) => topic.private_by_default,
    );
  const parentOptions = useMemo(
    () => [
      {
        value: "",
        label: "На верхнем уровне",
        icon: <Folder size={16} />,
      },
      ...topics.map((topic) => ({
        value: topic.id,
        label: [...hierarchy.ancestors(topic.id), topic]
          .map((part) => part.title)
          .join(" / "),
        icon: <Folder size={16} />,
      })),
    ],
    [topics, hierarchy],
  );
  const [title, setTitle] = useState("");
  const [icon, setIcon] = useState(icons[0][0]);
  const [privateTopic, setPrivateTopic] = useState(false);
  return (
    <Modal
      title="Новая тема"
      close={() => {
        if (!busy) close();
      }}
    >
      <form
        className="fields"
        onSubmit={async (event) => {
          event.preventDefault();
          if (!title.trim()) return;
          let id = "";
          const ok = await act(async () => {
            const topic = await backend.createTopicCustom(
              title.trim(),
              parent?.group ?? "Мои темы",
              icon,
              privateTopic || privateParent,
              parent?.id ?? null,
            );
            id = topic.id;
          });
          if (ok) {
            close();
            open(id);
          }
        }}
      >
        <label>
          Название
          <input
            value={title}
            placeholder="Например, мастерская"
            required
            onChange={(event) => setTitle(event.target.value)}
          />
        </label>
        <label htmlFor="create-topic-parent">
          Внутри папки
          <SelectDropdown
            className="folder-parent-select"
            id="create-topic-parent"
            label="Внутри папки"
            value={parentId}
            onChange={setParentId}
            disabled={busy}
            options={parentOptions}
          />
        </label>
        <fieldset className="icon-picker">
          <legend>Значок</legend>
          {icons.map(([key, label]) => (
            <button
              key={key}
              type="button"
              aria-label={label}
              title={label}
              aria-pressed={icon === key}
              onClick={() => setIcon(key)}
            >
              <TopicIcon
                topic={{ icon: key, icon_bg: "", private_by_default: false }}
              />
            </button>
          ))}
        </fieldset>
        <div
          className="private-topic"
          role="group"
          aria-label="Приватность темы"
          aria-describedby="private-topic-help"
        >
          <LockKeyhole size={15} />{" "}
          {privateParent ? "В приватной папке" : "Приватная тема"}
          <Toggle
            label="Приватная тема"
            disabled={privateParent || busy}
            checked={privateTopic || privateParent}
            onChange={() => setPrivateTopic(!privateTopic)}
          />
        </div>
        <div className="private-topic-help" id="private-topic-help">
          <strong>Скрыта от нейросетей по умолчанию</strong>
          <p>
            Codex, Claude и Gemini не увидят заметки из этой папки, пока вы сами
            не откроете доступ. Подходит для личного дневника, финансов и
            чувствительных записей.
          </p>
        </div>
        <button className="primary" disabled={busy || !title.trim()}>
          Создать тему
        </button>
      </form>
    </Modal>
  );
}
