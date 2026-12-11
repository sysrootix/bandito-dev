import { CheckCheck, ChevronRight, Trash2 } from "lucide-react";
import { backend } from "../lib/backend";
import type { Topic } from "../lib/model";
import type { Act } from "./TopicView";
import { IconButton, TopicIcon } from "./shared";
import "./task-row.css";

export function OpenTasks({
  topics,
  open,
  act,
  busy,
}: {
  topics: Topic[];
  open: (id: string) => void;
  act: Act;
  busy: boolean;
}) {
  const groups = topics
    .map((topic) => ({ topic, tasks: topic.tasks.filter((t) => !t.done) }))
    .filter((group) => group.tasks.length);
  return (
    <div className="page topic-page open-tasks">
      <h1>Открытые задачи</h1>
      {groups.length === 0 && (
        <p className="empty">
          <CheckCheck size={18} />
          Все задачи выполнены
        </p>
      )}
      {groups.map(({ topic, tasks }) => (
        <section key={topic.id}>
          <button className="task-group-link" onClick={() => open(topic.id)}>
            <TopicIcon topic={topic} />
            {topic.title}
            <ChevronRight size={14} />
          </button>
          {tasks.map((task) => (
            <div className="task-row" key={task.id}>
              <button
                className="task"
                role="checkbox"
                aria-checked={false}
                disabled={busy}
                onClick={() =>
                  void act(() => backend.toggleTask(topic.id, task.id))
                }
              >
                <i />
                {task.text}
              </button>
              <IconButton
                label={"Удалить задачу «" + task.text + "»"}
                disabled={busy}
                onClick={() =>
                  void act(() => backend.deleteTask(topic.id, task.id))
                }
              >
                <Trash2 size={15} />
              </IconButton>
            </div>
          ))}
        </section>
      ))}
    </div>
  );
}
