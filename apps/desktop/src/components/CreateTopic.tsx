import { useState } from "react";
import { LockKeyhole } from "lucide-react";
import { backend } from "../lib/backend";
import { Modal, Toggle, TopicIcon } from "./shared";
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
  act,
  busy,
  close,
  open,
}: {
  act: Act;
  busy: boolean;
  close: () => void;
  open: (id: string) => void;
}) {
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
              "Мои темы",
              icon,
              privateTopic,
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
        <div className="private-topic">
          <LockKeyhole size={15} /> Приватная тема
          <Toggle
            label="Приватная тема"
            checked={privateTopic}
            onChange={() => setPrivateTopic(!privateTopic)}
          />
        </div>
        <button className="primary" disabled={busy || !title.trim()}>
          Создать тему
        </button>
      </form>
    </Modal>
  );
}
