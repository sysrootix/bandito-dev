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
  MessagesSquare,
  Mic,
  NotebookPen,
  Paperclip,
  Plus,
  Sparkles,
  SquarePen,
  X,
} from "lucide-react";
import { backend, isDesktop } from "../lib/backend";
import { APP_NAME } from "../config/brand";
import type { ChatProvider, MemoryAnswer, Note, Topic } from "../lib/model";
import { errorMessage, IconButton, Mark, TopicIcon, when } from "./shared";
import { BrandIcon } from "./BrandIcons";
import { SelectDropdown } from "./SelectDropdown";
import { MemoryHarvester } from "./MemoryHarvester";
import relief from "../assets/memory-relief.png";

interface Exchange {
  question: string;
  answer: string;
  sources: MemoryAnswer["sources"];
  author: string;
  step: string;
}
const taskPrompt = "Какие задачи открыты?";
const recentPrompt = "Что нового в записях?";
const dateLabel = () =>
  new Intl.DateTimeFormat("ru-RU", {
    weekday: "long",
    day: "numeric",
    month: "long",
  }).format(new Date());
export function Memory({
  topics,
  provider,
  active,
  askMemory,
  prep,
  open,
  reload,
  report,
  showSearch,
  showGuide,
  showConnections,
  connectGithub,
  clearSamples,
  vaultBusy,
}: {
  topics: Topic[];
  provider: { id: ChatProvider; name: string; allowedTopics: string[] };
  active: boolean;
  askMemory: (question: string) => Promise<MemoryAnswer>;
  prep: { question: string } | null;
  open: (id: string, note?: string) => void;
  reload: () => Promise<void>;
  report: (message: string) => void;
  showSearch: () => void;
  showGuide: () => void;
  showConnections: () => void;
  connectGithub: () => void;
  clearSamples: () => Promise<boolean>;
  vaultBusy: boolean;
}) {
  const [threads, setThreads] = useState<Record<string, Exchange[]>>({});
  const [harvestOpen, setHarvestOpen] = useState(false);
  const freshVault =
    topics.reduce((count, topic) => count + topic.notes.length, 0) < 5;
  const harvestShortcut = (
    <button disabled={vaultBusy} onClick={() => setHarvestOpen(true)}>
      <MessagesSquare />
      <span>Собрать из чатов</span>
      <ArrowUpRight />
    </button>
  );
  const scopeKey = JSON.stringify([provider.id, provider.allowedTopics]);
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
    [pending, setPending] = useState<{
      scope: string;
      question: string;
      label: string;
    } | null>(null);
  const [voice, setVoice] = useState<
    "idle" | "starting" | "listening" | "stopping"
  >("idle");
  const voiceState = useRef(voice);
  const changeVoice = (next: typeof voice) => {
    voiceState.current = next;
    setVoice(next);
  };
  const visible = useRef(active);
  const voiceGeneration = useRef(0);
  const mounted = useRef(true);
  const end = useRef<HTMLDivElement>(null),
    input = useRef<HTMLTextAreaElement>(null),
    file = useRef<HTMLInputElement>(null);
  const sending = useRef(false);
  const thinking = pending?.scope === scopeKey ? pending : null;
  useEffect(() => {
    end.current?.scrollIntoView({ block: "nearest" });
  }, [messages.length, thinking]);
  useEffect(() => {
    if (!prep) return;
    setDraft(prep.question);
    setMode("ask");
    setAttachment(null);
    input.current?.focus();
  }, [prep]);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  useEffect(() => {
    visible.current = active;
    return () => {
      visible.current = false;
      ++voiceGeneration.current;
      // Leaving Memory also turns off the microphone and retains captured text.
      if (voiceState.current === "listening") void finishDictation();
    };
  }, [active]);
  const recent = topics
    .flatMap((topic) => topic.notes.map((note) => ({ topic, note })))
    .sort((a, b) => b.note.updated_at.localeCompare(a.note.updated_at))
    .slice(0, 3);
  const ask = async (query = draft) => {
    const question = query.trim();
    if (
      sending.current ||
      voiceState.current !== "idle" ||
      (!question && !attachment)
    )
      return;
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
          author: APP_NAME,
          step: "Добавил заметку в выбранную тему.",
        };
      } else {
        const label = {
          codex: "Codex ищет в памяти и думает…",
          claude: "Claude думает…",
          gemini: "Gemini думает…",
          local: "Ищу в вашей памяти…",
        }[provider.id];
        setPending({ scope: scopeKey, question, label });
        const result = await askMemory(question);
        reply = {
          answer: result.answer,
          sources: result.sources,
          author: result.providerLabel,
          step: result.usedAi
            ? `Ответ подготовил ${result.providerLabel} по доступным темам.`
            : "Ответ получен с помощью локального поиска.",
        };
      }
      const exchange = { question: question || attachment!.name, ...reply };
      setThreads((previous) => ({
        ...previous,
        [scopeKey]: [...(previous[scopeKey] ?? []), exchange],
      }));
      setDraft((current) => (current === query ? "" : current));
      setAttachment((current) => (current === attachment ? null : current));
      if (mode === "save") setMode("ask");
    } catch (e) {
      report(errorMessage(e));
    } finally {
      setPending(null);
      sending.current = false;
      setBusy(false);
    }
  };
  function voiceError(cause: unknown) {
    const message = errorMessage(cause);
    if (
      isDesktop &&
      /permission|authoriz|denied|разрешени|доступ|запрещ/i.test(message)
    ) {
      return `Разрешите ${APP_NAME} доступ к микрофону и распознаванию речи в «Системные настройки → Конфиденциальность и безопасность».`;
    }
    return message;
  }
  async function finishDictation() {
    changeVoice("stopping");
    try {
      const result = await backend.stopDictation();
      if (!mounted.current) return;
      const text = result.text.trim();
      if (text)
        setDraft((old) => [old.trimEnd(), text].filter(Boolean).join(" "));
      if (result.error) report(voiceError(result.error));
      else if (!text && visible.current)
        report("Речь не распознана. Попробуйте продиктовать ещё раз.");
    } catch (error) {
      if (mounted.current) report(voiceError(error));
    } finally {
      if (mounted.current) changeVoice("idle");
    }
  }
  async function dictate() {
    if (voiceState.current === "listening") return finishDictation();
    if (voiceState.current !== "idle" || sending.current) return;
    const generation = voiceGeneration.current;
    changeVoice("starting");
    try {
      const result = await backend.startDictation();
      if (result.started) {
        if (!visible.current || generation !== voiceGeneration.current) {
          await finishDictation();
          return;
        }
        changeVoice("listening");
        input.current?.focus();
        return;
      }
      if (mounted.current)
        report(voiceError(result.message || "Не удалось включить микрофон."));
    } catch (error) {
      if (mounted.current) report(voiceError(error));
    }
    if (mounted.current) changeVoice("idle");
  }
  return (
    <div className="memory">
      <div className="memory-scroll">
        <div className="memory-content">
          {!messages.length && !thinking ? (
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
              {freshVault && (
                <section className="harvest-intro">
                  <div className="harvest-intro-icon">
                    <MessagesSquare size={22} />
                  </div>
                  <div className="harvest-intro-copy">
                    <h2>Наполнить память из ваших чатов</h2>
                    <p>
                      {APP_NAME} аккуратно просмотрит чаты Codex, Claude и Gemini на
                      этом Mac, выделит проекты, факты и задачи — а вы сами
                      выберете, что сохранить.
                    </p>
                    <div className="harvest-actions">
                      <button
                        className="primary harvest-intro-action"
                        disabled={vaultBusy}
                        onClick={() => setHarvestOpen(true)}
                      >
                        <Sparkles size={15} /> Собрать память с Mac
                      </button>
                      <button
                        className="links-action secondary"
                        disabled={vaultBusy}
                        onClick={connectGithub}
                      >
                        <BrandIcon id="github" size={15} /> Подключить GitHub
                        (Brain)
                      </button>
                    </div>
                  </div>
                </section>
              )}
              <div className="starters harvest-starters">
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
                {harvestShortcut}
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
              )}
            </>
          ) : (
            <div className="thread">
              <div className="section-line">
                <h2>Разговор с памятью</h2>
                <button
                  className="subtle"
                  disabled={vaultBusy}
                  onClick={() => setHarvestOpen(true)}
                >
                  <MessagesSquare size={14} /> Собрать из чатов
                </button>
                <button
                  className="subtle"
                  disabled={busy}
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
                    {m.author}
                  </div>
                  <p className="selectable-text">{m.answer}</p>
                  <div className="chips">
                    {m.sources.map((s) => (
                      <button
                        className="pill"
                        key={s.id + (s.note || "")}
                        onClick={() => open(s.id, s.note ?? undefined)}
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
              {thinking && (
                <article className="exchange">
                  <div className="question">{thinking.question}</div>
                  <div className="memory-thinking" role="status">
                    <span />
                    {thinking.label}
                  </div>
                </article>
              )}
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
          {voice !== "idle" && (
            <button
              type="button"
              className="voice-listening"
              disabled={voice !== "listening"}
              onClick={() => void dictate()}
            >
              <Mic size={14} />
              <span role="status">
                {voice === "starting"
                  ? "Включаю микрофон…"
                  : voice === "stopping"
                    ? "Распознаю речь…"
                    : "Слушаю… нажмите ещё раз, чтобы остановить"}
              </span>
            </button>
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
              label={
                voice === "listening" ? "Остановить диктовку" : "Диктовать"
              }
              active={voice === "listening"}
              disabled={busy || voice === "starting" || voice === "stopping"}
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
                voice !== "idle" ||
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
            <Sparkles size={11} />{" "}
            {mode === "save" ? "Запись в память" : provider.name}
          </span>
          <span>
            <CornerDownLeft size={11} /> Отправить
          </span>
        </div>
      </div>
      {harvestOpen && active && (
        <MemoryHarvester
          topics={topics}
          reload={reload}
          report={report}
          close={() => setHarvestOpen(false)}
        />
      )}
    </div>
  );
}
