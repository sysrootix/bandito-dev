import { useEffect, useRef, useState } from "react";
import {
  ArrowUp,
  ArrowUpRight,
  CheckCheck,
  ChevronDown,
  Compass,
  Workflow,
  CornerDownLeft,
  FileText,
  History,
  Eraser,
  ListChecks,
  MessageCircle,
  Mic,
  NotebookPen,
  Paperclip,
  Plus,
  Sparkles,
  SquarePen,
  X,
} from "lucide-react";
import { backend } from "../lib/backend";
import { APP_NAME } from "../config/brand";
import type { AiConnection, Note, Topic } from "../lib/model";
import { errorMessage, IconButton, Mark, TopicIcon, when } from "./shared";
import { SelectDropdown } from "./SelectDropdown";
import relief from "../assets/memory-relief.png";

interface Source {
  id: string;
  title: string;
  note?: string;
}
interface Exchange {
  question: string;
  answer: string;
  sources: Source[];
  step: string;
}
interface SpeechSession {
  lang: string;
  start(): void;
  abort(): void;
  onresult: ((event: { results: { transcript: string }[][] }) => void) | null;
  onerror: (() => void) | null;
  onend: (() => void) | null;
}
type SpeechWindow = Window & {
  SpeechRecognition?: new () => SpeechSession;
  webkitSpeechRecognition?: new () => SpeechSession;
};
const taskPrompt = "Какие задачи открыты?";
const recentPrompt = "Что нового в записях?";
function answerFromMemory(
  question: string,
  topics: Topic[],
): Omit<Exchange, "question"> {
  const words = question.toLocaleLowerCase("ru").match(/[\p{L}\p{N}]+/gu) || [];
  const stems = words
    .filter(
      (w) =>
        w.length > 2 &&
        !["что", "какие", "есть", "мне", "про", "для", "моих", "меня"].includes(
          w,
        ),
    )
    .map((w) => w.slice(0, Math.max(3, w.length - 2)));
  const mentions = topics.filter((t) =>
    t.title
      .toLowerCase()
      .split(/\s+/)
      .some((w) => w.length > 3 && stems.some((s) => w.startsWith(s))),
  );
  const scope = mentions.length ? mentions : topics;
  if (words.some((w) => /^(задач|сделать|планир)/.test(w))) {
    const items = scope.flatMap((t) =>
      t.tasks
        .filter((task) => !task.done)
        .map((task) => ({ text: task.text, topic: t })),
    );
    const sources = [...new Set(items.map((i) => i.topic))].map((t) => ({
      id: t.id,
      title: t.title,
    }));
    return {
      answer: items.length
        ? items.map((i) => "• " + i.text).join("\n")
        : "В доступных темах нет открытых задач.",
      sources,
      step: "Проверил незавершённые задачи в доступных темах.",
    };
  }
  const recent = words.some((w) => /^(ново|последн|недавн|свеж)/.test(w));
  const notes = scope
    .flatMap((t) =>
      t.notes.map((n) => {
        const content = [t.title, n.title, n.body].join(" ").toLowerCase();
        return {
          topic: t,
          note: n,
          score: stems.filter((w) => content.includes(w)).length,
        };
      }),
    )
    .filter((item) => recent || item.score > 0)
    .sort(
      (a, b) =>
        (recent ? 0 : b.score - a.score) ||
        b.note.updated_at.localeCompare(a.note.updated_at),
    )
    .slice(0, 3);
  return {
    answer: notes.length
      ? notes.map(({ note }) => note.title + "\n" + note.body).join("\n\n")
      : "В доступных записях совпадений нет. Попробуйте название темы или слово из заметки.",
    sources: notes.map(({ topic, note }) => ({
      id: topic.id,
      note: note.id,
      title: note.title,
    })),
    step: recent
      ? "Собрал последние записи из доступных тем по дате."
      : "Нашёл совпадения в названиях и текстах доступных тем.",
  };
}
const dateLabel = () =>
  new Intl.DateTimeFormat("ru-RU", {
    weekday: "long",
    day: "numeric",
    month: "long",
  }).format(new Date());
export function Memory({
  topics,
  provider,
  open,
  reload,
  report,
  showSearch,
  showGuide,
  showConnections,
  clearSamples,
  vaultBusy,
}: {
  topics: Topic[];
  provider?: AiConnection;
  open: (id: string, note?: string) => void;
  reload: () => Promise<void>;
  report: (message: string) => void;
  showSearch: () => void;
  showGuide: () => void;
  showConnections: () => void;
  clearSamples: () => Promise<boolean>;
  vaultBusy: boolean;
}) {
  const [threads, setThreads] = useState<Record<string, Exchange[]>>({});
  const scopeKey = JSON.stringify([provider?.id, provider?.allowed_topics]);
  const messages = threads[scopeKey] ?? [];
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<"ask" | "save">("ask");
  const [selectedTarget, setTarget] = useState("");
  const target = topics.some((topic) => topic.id === selectedTarget)
    ? selectedTarget
    : topics[0]?.id || "";
  const [attachment, setAttachment] = useState<{
    name: string;
    text: string;
  } | null>(null);
  const [busy, setBusy] = useState(false),
    [listening, setListening] = useState(false);
  const end = useRef<HTMLDivElement>(null),
    input = useRef<HTMLTextAreaElement>(null),
    file = useRef<HTMLInputElement>(null);
  const speech = useRef<SpeechSession | null>(null),
    sending = useRef(false);
  useEffect(() => {
    if (messages.length) end.current?.scrollIntoView({ block: "nearest" });
  }, [messages]);
  useEffect(
    () => () => {
      if (speech.current) {
        speech.current.onend = null;
        speech.current.onerror = null;
        speech.current.abort();
      }
    },
    [],
  );
  const recent = topics
    .flatMap((topic) => topic.notes.map((note) => ({ topic, note })))
    .sort((a, b) => b.note.updated_at.localeCompare(a.note.updated_at))
    .slice(0, 3);
  const ask = async (query = draft) => {
    const question = query.trim();
    if (sending.current || (!question && !attachment)) return;
    sending.current = true;
    setBusy(true);
    try {
      let reply: Omit<Exchange, "question">;
      if (mode === "save" || attachment) {
        const title = question.split("\n")[0].slice(0, 80) || attachment!.name;
        const body = [question, attachment?.text].filter(Boolean).join("\n\n");
        const note = await backend.createNote(
          target,
          title,
          body,
          attachment?.name || "Вручную",
        );
        await reload();
        reply = {
          answer:
            "Запись сохранена в теме «" +
            (topics.find((t) => t.id === target)?.title || "") +
            "».",
          sources: [{ id: target, title: note.title, note: note.id }],
          step: "Добавил заметку в выбранную тему.",
        };
      } else {
        const allowed = provider
          ? topics.filter(
              (t) =>
                provider.enabled &&
                provider.allowed_topics.includes(t.id) &&
                (provider.id === "local" || !t.private_by_default),
            )
          : topics;
        reply = answerFromMemory(question, allowed);
      }
      const exchange = { question: question || attachment!.name, ...reply };
      setThreads((previous) => ({
        ...previous,
        [scopeKey]: [...(previous[scopeKey] ?? []), exchange],
      }));
      setDraft("");
      setAttachment(null);
      setMode("ask");
    } catch (e) {
      report(errorMessage(e));
    } finally {
      sending.current = false;
      setBusy(false);
    }
  };
  const dictate = () => {
    if (listening) {
      speech.current?.abort();
      return;
    }
    const api = window as SpeechWindow;
    const Speech = api.SpeechRecognition || api.webkitSpeechRecognition;
    input.current?.focus();
    if (!Speech) {
      report(
        "Используйте «Правка → Начать диктовку» на Mac или диктовку клавиатуры.",
      );
      return;
    }
    try {
      const session = new Speech();
      speech.current = session;
      session.lang = "ru-RU";
      session.onresult = (e) =>
        setDraft((old) =>
          [old, e.results[0]?.[0]?.transcript].filter(Boolean).join(" "),
        );
      session.onend = () => setListening(false);
      session.onerror = () => {
        setListening(false);
        report("Диктовка недоступна. Проверьте разрешение микрофона.");
      };
      session.start();
      setListening(true);
    } catch {
      setListening(false);
      report("Не удалось включить микрофон.");
    }
  };
  return (
    <div className="memory">
      <div className="memory-scroll">
        <div className="memory-content">
          {!messages.length ? (
            <>
              <div className="hero">
                <img src={relief} alt="" className="relief" />
                <div className="hero-text">
                  <div className="date">
                    <span />
                    {dateLabel()}
                  </div>
                  <h1>
                    Что у вас
                    <br />
                    <em>на уме?</em>
                  </h1>
                  <p>
                    Спросите о своих записях
                    <br />
                    или сохраните новую мысль.
                  </p>
                </div>
              </div>
              {!recent.length ? (
                <section
                  className="first-memory"
                  aria-labelledby="first-memory-title"
                >
                  <h2 id="first-memory-title">С чего хотите начать?</h2>
                  <div className="first-actions">
                    <button
                      onClick={() => {
                        setMode("save");
                        setTarget("today");
                        input.current?.focus();
                      }}
                    >
                      <SquarePen />
                      <span>Написать первую мысль</span>
                      <ArrowUpRight />
                    </button>
                    <button onClick={showConnections}>
                      <Workflow />
                      <span>Подключить нейросети и Granola</span>
                      <ArrowUpRight />
                    </button>
                    <button onClick={showGuide}>
                      <Compass />
                      <span>Пройти интерактивный гид</span>
                      <ArrowUpRight />
                    </button>
                  </div>
                </section>
              ) : (
                <>
                  <div className="starters">
                    <button
                      onClick={() => {
                        setMode("ask");
                        setAttachment(null);
                        setDraft(taskPrompt);
                        input.current?.focus();
                      }}
                    >
                      <ListChecks />
                      <span>Мои задачи</span>
                      <ArrowUpRight />
                    </button>
                    <button
                      onClick={() => {
                        setMode("ask");
                        setAttachment(null);
                        setDraft(recentPrompt);
                        input.current?.focus();
                      }}
                    >
                      <History />
                      <span>Что нового?</span>
                      <ArrowUpRight />
                    </button>
                    <button
                      onClick={() => {
                        setMode("save");
                        input.current?.focus();
                      }}
                    >
                      <SquarePen />
                      <span>Записать мысль</span>
                      <ArrowUpRight />
                    </button>
                  </div>
                  <section className="recent">
                    <div className="section-line">
                      <h2>Недавние записи</h2>
                      {topics.some((topic) =>
                        topic.notes.some((note) => note.source === "Пример"),
                      ) && (
                        <button
                          className="pill clear-samples"
                          disabled={vaultBusy || busy}
                          onClick={async () => {
                            if (await clearSamples()) report("Примеры очищены");
                          }}
                        >
                          <Eraser size={12} /> Очистить примеры
                        </button>
                      )}
                      <button className="subtle" onClick={showSearch}>
                        Все записи <ArrowUpRight size={13} />
                      </button>
                    </div>
                    {recent.map(
                      ({ topic, note }: { topic: Topic; note: Note }) => (
                        <button
                          className="recent-row"
                          key={topic.id + note.id}
                          onClick={() => open(topic.id, note.id)}
                        >
                          <TopicIcon topic={topic} />
                          <span className="row-copy">
                            <strong>{note.title}</strong>
                            <small>
                              {topic.title}
                              <b>·</b>
                              {note.source}
                            </small>
                          </span>
                          <time>{when(note.updated_at)}</time>
                          <ArrowUpRight size={14} />
                        </button>
                      ),
                    )}
                  </section>
                </>
              )}
            </>
          ) : (
            <div className="thread">
              <div className="section-line">
                <h2>Разговор с памятью</h2>
                <button
                  className="subtle"
                  onClick={() =>
                    setThreads((previous) => ({ ...previous, [scopeKey]: [] }))
                  }
                >
                  <Plus size={14} />
                  Новый разговор
                </button>
              </div>
              {messages.map((m, i) => (
                <article className="exchange" key={i}>
                  <div className="question">{m.question}</div>
                  <div className="answer-name">
                    <Mark size={18} />
                    {APP_NAME}
                  </div>
                  <p className="selectable-text">{m.answer}</p>
                  <div className="chips">
                    {m.sources.map((s) => (
                      <button
                        className="pill"
                        key={s.id + (s.note || "")}
                        onClick={() => open(s.id, s.note)}
                      >
                        <FileText size={12} />
                        {s.title}
                      </button>
                    ))}
                  </div>
                  <details>
                    <summary>
                      <CheckCheck size={14} />
                      Что сделал {APP_NAME}
                      <ChevronDown size={12} />
                    </summary>
                    <small>{m.step}</small>
                  </details>
                </article>
              ))}
              <div ref={end} />
            </div>
          )}
        </div>
      </div>
      <div className="composer-wrap">
        <div className="composer" data-tour="memory-composer">
          {mode === "save" && (
            <div className="destination">
              <NotebookPen size={14} />
              Сохранить в{" "}
              <SelectDropdown
                label="Тема для записи"
                value={target}
                onChange={setTarget}
                options={topics.map((topic) => ({
                  value: topic.id,
                  label: topic.title,
                  icon: <TopicIcon topic={topic} />,
                }))}
                disabled={!topics.length}
                placeholder="Нет тем"
              />
              <IconButton
                label="Вернуться к вопросу"
                onClick={() => {
                  setMode("ask");
                  setAttachment(null);
                }}
              >
                <X size={14} />
              </IconButton>
            </div>
          )}
          {attachment && (
            <div className="attachment">
              <Paperclip size={13} />
              {attachment.name}
              <IconButton
                label="Убрать файл"
                onClick={() => setAttachment(null)}
              >
                <X size={12} />
              </IconButton>
            </div>
          )}
          <textarea
            ref={input}
            rows={2}
            aria-label={mode === "ask" ? "Вопрос к памяти" : "Новая мысль"}
            placeholder={
              mode === "ask" ? "Спросите у памяти…" : "Что хотите запомнить?"
            }
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (
                e.key === "Enter" &&
                !e.shiftKey &&
                !e.nativeEvent.isComposing
              ) {
                e.preventDefault();
                if (mode === "ask" || target) void ask();
              }
            }}
          />
          <div className="composer-tools">
            <IconButton
              label="Прикрепить текстовый файл"
              onClick={() => file.current?.click()}
            >
              <Paperclip size={17} />
            </IconButton>
            <IconButton
              label={listening ? "Остановить диктовку" : "Диктовать"}
              active={listening}
              onClick={dictate}
            >
              <Mic size={17} />
            </IconButton>
            <input
              type="file"
              ref={file}
              hidden
              accept=".txt,.md,.csv,text/plain,text/markdown,text/csv"
              onChange={async (e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (!f) return;
                if (!/\.(txt|md|csv)$/i.test(f.name) || f.size > 1024 * 1024) {
                  report("Выберите текстовый файл до 1 МБ (.txt, .md, .csv).");
                  return;
                }
                try {
                  setAttachment({ name: f.name, text: await f.text() });
                  setMode("save");
                  input.current?.focus();
                } catch {
                  report("Не удалось прочитать файл.");
                }
              }}
            />
            <span className="divider" />
            <button
              className="mode-button"
              onClick={() => {
                setMode(mode === "ask" ? "save" : "ask");
                setAttachment(null);
                input.current?.focus();
              }}
            >
              {mode === "ask" ? (
                <MessageCircle size={14} />
              ) : (
                <NotebookPen size={14} />
              )}{" "}
              {mode === "ask" ? "Вопрос" : "Запись"}
              <ChevronDown size={12} />
            </button>
            <button
              className="send"
              aria-label="Отправить"
              disabled={
                busy ||
                (!draft.trim() && !attachment) ||
                (mode === "save" && !target)
              }
              onClick={() => ask()}
            >
              <ArrowUp size={18} />
            </button>
          </div>
        </div>
        <div className="composer-hint">
          <span>
            <Sparkles size={11} /> Локальный поиск по памяти
          </span>
          <span>
            <CornerDownLeft size={11} /> Отправить
          </span>
        </div>
      </div>
    </div>
  );
}
