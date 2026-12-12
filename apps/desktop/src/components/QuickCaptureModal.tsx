import { useRef, useState } from "react";
import { CheckSquare, CornerDownLeft, Lightbulb, MessageCircle } from "lucide-react";
import { backend } from "../lib/backend";
import { useI18n } from "../lib/i18n";
import type { Topic } from "../lib/model";
import { errorMessage, Modal } from "./shared";
import { SelectDropdown } from "./SelectDropdown";
import "./quick-capture.css";

export function QuickCaptureModal({ topics, initial, close, ask, saved }: {
  topics: Topic[];
  initial?: string;
  close: () => void;
  ask: (question: string) => void;
  saved: (message: string) => void;
}) {
  const { tr } = useI18n();
  const input = useRef<HTMLTextAreaElement>(null);
  const [topic, setTopic] = useState(initial ?? topics[0]?.id ?? "");
  const [mode, setMode] = useState<"thought" | "task" | "ask">("thought");
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const target = topics.find((t) => t.id === topic) ?? topics[0];
  const text = draft.trim();
  const tabs = [
    ["thought", Lightbulb, tr("Мысль", "Thought"), tr("Что запомнить?", "What’s on your mind?")],
    ["task", CheckSquare, tr("Задача", "Task"), tr("Что нужно сделать?", "What needs doing?")],
    ["ask", MessageCircle, tr("Спросить", "Ask"), tr("Вопрос к памяти…", "Ask your memory…")],
  ] as const;
  const hint = tabs.find(([id]) => id === mode)![3];
  const submit = async () => {
    if (!text || busy) return;
    if (mode === "ask") return ask(text);
    if (!target) return;
    setBusy(true);
    try {
      if (mode === "task") {
        await backend.addTask(target.id, text.replace(/\s*\n\s*/g, " "), tr("Вручную", "Manual"));
        saved(tr("Задача добавлена", "Task added"));
      } else {
        const title = Array.from(text.split("\n", 1)[0]).slice(0, 80).join("");
        await backend.createNote(target.id, title, text, tr("Вручную", "Manual"));
        saved(tr("Мысль сохранена", "Thought saved"));
      }
    } catch (cause) {
      setError(errorMessage(cause));
      setBusy(false);
    }
  };
  return (
    <Modal title={tr("Быстрый захват", "Quick capture")} initialFocus={input}
      close={() => { if (!busy) close(); }}>
      <div className="quick-capture">
        <div className="capture-modes" role="group" aria-label={tr("Действие", "Action")}>
          {tabs.map(([id, Icon, label]) => (
            <button key={id} disabled={busy} aria-pressed={mode === id} onClick={() => {
              setMode(id);
              setError("");
              input.current?.focus();
            }}><Icon size={16} />{label}</button>
          ))}
        </div>
        <textarea ref={input} value={draft} readOnly={busy} rows={4}
          aria-label={hint} placeholder={hint} onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              if (!e.repeat) void submit();
            }
          }} />
        {error && <div role="alert">{error}</div>}
        <div className="capture-footer">
          {mode !== "ask" &&
            (target ? (
              <SelectDropdown
                label={tr("Тема", "Topic")}
                disabled={busy}
                value={target.id}
                onChange={setTopic}
                options={topics.map((t) => ({ value: t.id, label: t.title }))}
              />
            ) : (
              <small>{tr("Сначала создайте тему", "Create a topic first")}</small>
            ))}
          <button className="capture-submit" disabled={busy || !text || (mode !== "ask" && !target)}
            onClick={() => void submit()}>
            {mode === "ask" ? tr("В диалог", "Open chat") : tr("Сохранить", "Save")}
            <CornerDownLeft size={15} />
          </button>
        </div>
      </div>
    </Modal>
  );
}
