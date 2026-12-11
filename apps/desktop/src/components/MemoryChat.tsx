import { useEffect, useRef, type ReactNode } from "react";
import {
  ArrowUpRight,
  CheckCheck,
  ChevronDown,
  FileText,
  History,
  ListChecks,
  Plus,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import type { MemoryAnswer, Topic } from "../lib/model";
import { MarkdownView, plainSnippet } from "./MarkdownView";
import { MemoryReader, type MemoryMutation } from "./MemoryNotes";
import { SelectDropdown } from "./SelectDropdown";
import { Mark } from "./shared";

export interface Exchange {
  question: string;
  answer: string;
  sources: MemoryAnswer["sources"];
  author: string;
  step: string;
}
export interface Conversation {
  id: string;
  messages: Exchange[];
}
export interface Pending {
  scope: string;
  id: string;
  question: string;
  label: string;
}

export function MemoryChat({
  topics,
  conversations,
  currentId,
  pending,
  changeConversation,
  start,
  select,
  selectedTopicId,
  focusNote,
  open,
  prompt,
  mutate,
  busy,
  composer,
}: {
  topics: Topic[];
  conversations: Conversation[];
  currentId: string;
  pending: Pending | null;
  changeConversation: (id: string) => void;
  start: () => void;
  select: (topicId: string, noteId: string) => void;
  selectedTopicId: string;
  focusNote: string;
  open: (topicId: string, note?: string) => void;
  prompt: (question: string) => void;
  mutate: MemoryMutation;
  busy: boolean;
  composer: ReactNode;
}) {
  const messages = conversations.find(
    (thread) => thread.id === currentId,
  )?.messages;
  const previewAvailable = messages?.some((message) =>
    message.sources.some(
      (source) =>
        source.id === selectedTopicId && (source.note ?? "") === focusNote,
    ),
  );
  const topic = previewAvailable
    ? topics.find((topic) => topic.id === selectedTopicId)
    : undefined;
  const note = topic?.notes.find((note) => note.id === focusNote);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (messages?.length || pending)
      end.current?.scrollIntoView({ block: "nearest" });
  }, [messages?.length, pending, currentId]);
  const options = conversations
    .filter((thread) => thread.messages.length || thread.id === currentId)
    .map((thread) => ({
      value: thread.id,
      label: plainSnippet(thread.messages[0]?.question ?? "Новый разговор", 54),
    }));
  if (!options.some((option) => option.value === currentId))
    options.push({ value: currentId, label: "Новый разговор" });
  return (
    <div className="mh-chat">
      <div className="mh-page-head">
        <h1>Диалог с памятью</h1>
        <div className="mh-chat-actions">
          {options.length > 1 && (
            <SelectDropdown
              label="История диалогов"
              value={currentId}
              onChange={changeConversation}
              options={options}
            />
          )}
          <button type="button" className="mh-action" onClick={start}>
            <Plus size={14} />
            Новый разговор
          </button>
        </div>
      </div>
      <div className={"mh-chat-layout" + (topic ? " has-reader" : "")}>
        <div className="mh-chat-main">
          <div className="mh-chat-scroll">
            {!messages?.length && !pending && (
              <div className="mh-chat-empty">
                <Mark size={44} />
                <h2>О чём спросить память?</h2>
                <div>
                  <button
                    className="mh-action"
                    onClick={() => prompt("Какие задачи открыты?")}
                  >
                    <ListChecks size={15} />
                    Мои задачи
                  </button>
                  <button
                    className="mh-action"
                    onClick={() => prompt("Что нового в записях?")}
                  >
                    <History size={15} />
                    Что нового?
                  </button>
                </div>
              </div>
            )}
            {messages?.map((message, index) => (
              <article className="exchange" key={index}>
                <div className="question">{message.question}</div>
                <div className="answer-name">
                  <Mark size={19} />
                  {message.author}
                </div>
                <MarkdownView markdown={message.answer} />
                {!!message.sources.length && (
                  <div className="mh-sources" aria-label="Источники ответа">
                    {message.sources.map((source) => {
                      const topic = topics.find(
                        (item) => item.id === source.id,
                      );
                      const note = topic?.notes.find(
                        (item) => item.id === source.note,
                      );
                      const text = source.note
                        ? note?.body
                        : topic?.tasks
                            .filter((task) => !task.done)
                            .map((task) => task.text)
                            .join(" · ") || topic?.summary;
                      const missing = !topic || (!!source.note && !note);
                      return (
                        <button
                          type="button"
                          key={source.id + "/" + (source.note ?? "")}
                          disabled={missing}
                          className="mh-source"
                          aria-pressed={
                            selectedTopicId === source.id &&
                            focusNote === (source.note ?? "")
                          }
                          onClick={() => select(source.id, source.note ?? "")}
                        >
                          <small>
                            <FileText size={12} />
                            {topic?.title ?? "Источник удалён"}
                            <ArrowUpRight size={12} />
                          </small>
                          <strong>{note?.title ?? source.title}</strong>
                          {text && <span>{plainSnippet(text, 110)}</span>}
                        </button>
                      );
                    })}
                  </div>
                )}
                <details>
                  <summary>
                    <CheckCheck size={14} />
                    Что сделал {APP_NAME}
                    <ChevronDown size={12} />
                  </summary>
                  <small>{message.step}</small>
                </details>
              </article>
            ))}
            {pending && (
              <article className="exchange">
                <div className="question">{pending.question}</div>
                <div className="memory-thinking" role="status">
                  <span />
                  {pending.label}
                </div>
              </article>
            )}
            <div ref={end} />
          </div>
          {composer}
        </div>
        {topic && (!focusNote || note) && (
          <MemoryReader
            key={topic.id + "/" + focusNote}
            topic={topic}
            note={note}
            open={open}
            close={() => select("", "")}
            readOnly
            busy={busy}
            mutate={mutate}
          />
        )}
      </div>
    </div>
  );
}
