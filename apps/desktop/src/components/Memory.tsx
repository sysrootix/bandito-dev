import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import {
  ArrowUp,
  BookOpen,
  Folder,
  Layers3,
  MessageCircle,
  Mic,
  NotebookPen,
  Paperclip,
  Sparkles,
  X,
} from "lucide-react";
import { backend, isDesktop, useNoteSearch } from "../lib/backend";
import { APP_NAME } from "../config/brand";
import { useI18n } from "../lib/i18n";
import { usePlatform } from "../lib/platform";
import { markJourneyFirstQuestion } from "../lib/onboardingJourney";
import {
  scopedTopicIds,
  type ChatProvider,
  type MemoryAnswer,
  type Topic,
} from "../lib/model";
import { errorMessage, IconButton } from "./shared";
import { SelectDropdown } from "./SelectDropdown";
import { MemoryHarvester } from "./MemoryHarvester";
import { MemoryOverview } from "./MemoryOverview";
import { MemoryNotes, NoteRow, type MemoryMutation } from "./MemoryNotes";
import {
  MemoryChat,
  type Conversation,
  type Exchange,
  type Pending,
} from "./MemoryChat";
import "./memory-hub.css";

export type MemoryTab = "overview" | "notes" | "chat";
const tabs = [
  { id: "overview", labelKey: "memory.tabOverview", icon: Layers3 },
  { id: "notes", labelKey: "memory.tabNotes", icon: BookOpen },
  { id: "chat", labelKey: "memory.tabChat", icon: MessageCircle },
] as const;

interface MemoryProps {
  topics: Topic[];
  provider: { id: ChatProvider; name: string; allowedTopics: string[] };
  active: boolean;
  askMemory: (question: string, topicId?: string) => Promise<MemoryAnswer>;
  prep: { question: string } | null;
  open: (id: string, note?: string) => void;
  reload: () => Promise<void>;
  report: (message: string) => void;
  showSearch: () => void;
  showGuide: () => void;
  showConnections: () => void;
  githubRepo?: string;
  openGithub: () => void;
  clearSamples: () => Promise<boolean>;
  vaultBusy: boolean;
  tab: MemoryTab;
  onTabChange: (tab: MemoryTab) => void;
  focusNote: string;
  selectedTopicId: string;
  conversation?: { scope: string; id: string };
  onActiveConversation: (scope: string, id: string) => void;
  onConversationChange: (scope: string, id: string, previousId: string) => void;
  onSelectNote: (
    topicId: string,
    noteId: string,
    conversation?: { scope: string; id: string },
  ) => void;
  showTasks: () => void;
  showCalendar: () => void;
  newRequest: number;
  calendarRevision: number;
  journeyCard?: React.ReactNode;
  openHarvestRequest?: number;
}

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
  githubRepo,
  openGithub,
  clearSamples,
  vaultBusy,
  tab,
  onTabChange,
  focusNote,
  selectedTopicId,
  onSelectNote,
  conversation,
  onConversationChange,
  onActiveConversation,
  showTasks,
  showCalendar,
  newRequest,
  calendarRevision,
  journeyCard,
  openHarvestRequest,
}: MemoryProps) {
  const { locale, t } = useI18n();
  const entries = useMemo(
    () =>
      topics
        .flatMap((topic) => topic.notes.map((note) => ({ topic, note })))
        .sort((a, b) => b.note.updated_at.localeCompare(a.note.updated_at)),
    [topics],
  );
  const [threads, setThreads] = useState<Record<string, Conversation[]>>({});
  const [currentIds, setCurrentIds] = useState<Record<string, string>>({});
  const [harvestOpen, setHarvestOpen] = useState(false);
  useEffect(() => {
    if (openHarvestRequest) setHarvestOpen(true);
  }, [openHarvestRequest]);
  const scopeKey = JSON.stringify([provider.id, provider.allowedTopics]);
  const currentId =
    conversation?.scope === scopeKey
      ? conversation.id
      : (currentIds[scopeKey] ?? "first");
  useEffect(() => {
    if (active && tab === "chat" && conversation?.scope !== scopeKey)
      onActiveConversation(scopeKey, currentId);
    if (conversation?.scope === scopeKey)
      setCurrentIds((ids) =>
        ids[scopeKey] === currentId ? ids : { ...ids, [scopeKey]: currentId },
      );
  }, [active, tab, conversation, scopeKey, currentId, onActiveConversation]);
  const conversations = threads[scopeKey] ?? [];
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<"ask" | "save">("ask");
  const [selectedTarget, setTarget] = useState("");
  const target = topics.some((topic) => topic.id === selectedTarget)
    ? selectedTarget
    : (topics[0]?.id ?? "");
  const [scope, setScope] = useState("");
  const allowedTopics = useMemo(() => {
    const ids = new Set(provider.allowedTopics);
    return topics.filter((topic) => ids.has(topic.id));
  }, [topics, provider.allowedTopics]);
  const askScope = allowedTopics.some((topic) => topic.id === scope)
    ? scope
    : "";
  const visibleTopicIds = useMemo(
    () => scopedTopicIds(allowedTopics, askScope),
    [allowedTopics, askScope],
  );
  const [attachment, setAttachment] = useState<{
    name: string;
    text: string;
  } | null>(null);
  const [busy, setBusy] = useState(false),
    [pending, setPending] = useState<Pending | null>(null);
  const [working, setWorking] = useState(false);
  const { supportsDictation } = usePlatform();
  const [voice, setVoice] = useState<
    "idle" | "starting" | "listening" | "stopping"
  >("idle");
  const voiceState = useRef(voice);
  const changeVoice = (next: typeof voice) => {
    voiceState.current = next;
    setVoice(next);
  };
  const visible = useRef(active);
  const dictationDraft = useRef(0);
  const previousContext = useRef({ scopeKey, currentId });
  const voiceGeneration = useRef(0);
  const mounted = useRef(true);
  const input = useRef<HTMLTextAreaElement>(null),
    file = useRef<HTMLInputElement>(null);
  const sending = useRef(false),
    mutating = useRef(false);
  const seenRequest = useRef(newRequest);
  const draftGeneration = useRef(0);
  const [dismissed, setDismissed] = useState(false);
  const thinking =
    pending?.scope === scopeKey && pending.id === currentId ? pending : null;
  const locked = vaultBusy || working || busy;
  const mutate: MemoryMutation = async (action) => {
    if (mutating.current || sending.current || vaultBusy) return false;
    mutating.current = true;
    setWorking(true);
    try {
      await action();
      await reload();
      return true;
    } catch (cause) {
      report(errorMessage(cause));
      return false;
    } finally {
      mutating.current = false;
      setWorking(false);
    }
  };

  function invalidateDraft() {
    ++draftGeneration.current;
    ++voiceGeneration.current;
    if (voiceState.current === "listening") void finishDictation();
  }
  useLayoutEffect(() => {
    const previous = previousContext.current;
    if (previous.scopeKey === scopeKey && previous.currentId === currentId)
      return;
    previousContext.current = { scopeKey, currentId };
    invalidateDraft();
    setDraft("");
    setMode("ask");
    setAttachment(null);
    if (previous.scopeKey !== scopeKey) setScope("");
  }, [scopeKey, currentId]);
  function changeConversation(id: string) {
    invalidateDraft();
    setCurrentIds((ids) => ({ ...ids, [scopeKey]: id }));
    setDraft("");
    setAttachment(null);
    setMode("ask");
    onConversationChange(scopeKey, id, currentId);
    requestAnimationFrame(() => input.current?.focus());
  }
  function toggleReaction(
    index: number,
    reaction: NonNullable<Exchange["reaction"]>,
  ) {
    setThreads((previous) => {
      const list = previous[scopeKey].map((thread) => {
        if (thread.id !== currentId) return thread;
        const messages = [...thread.messages];
        const message = messages[index];
        messages[index] = {
          ...message,
          reaction: message.reaction === reaction ? undefined : reaction,
        };
        return { ...thread, messages };
      });
      return { ...previous, [scopeKey]: list };
    });
  }
  function startConversation() {
    const hasMessages = conversations.some(
      (thread) => thread.id === currentId && thread.messages.length,
    );
    changeConversation(
      hasMessages || thinking || sending.current
        ? crypto.randomUUID()
        : currentId,
    );
  }
  useEffect(() => {
    if (seenRequest.current === newRequest) return;
    seenRequest.current = newRequest;
    startConversation();
  }, [newRequest]);
  function prepare(question: string) {
    invalidateDraft();
    setDraft(question);
    setMode("ask");
    setAttachment(null);
    setDismissed(true);
    if (tab !== "chat") onTabChange("chat");
    requestAnimationFrame(() => input.current?.focus());
  }
  useEffect(() => {
    if (prep) prepare(prep.question);
  }, [prep]);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  useEffect(() => {
    visible.current = active && tab !== "notes";
    return () => {
      visible.current = false;
      ++voiceGeneration.current;
      if (voiceState.current === "listening") void finishDictation();
    };
  }, [active, tab]);
  const ask = async (meetingQuestion?: string) => {
    const question = (meetingQuestion ?? draft).trim();
    const saving = meetingQuestion === undefined && mode === "save";
    if (
      sending.current ||
      mutating.current ||
      vaultBusy ||
      voiceState.current !== "idle" ||
      (!question && !attachment) ||
      (saving && !target)
    )
      return;
    sending.current = true;
    setBusy(true);
    const generation = draftGeneration.current;
    const label = {
      codex: t("memory.thinkingCodex"),
      claude: t("memory.thinkingClaude"),
      gemini: t("memory.thinkingGemini"),
      antigravity: t("memory.thinkingGemini"),
      local: t("memory.thinkingLocal"),
    }[provider.id];
    const createdAt = new Date().toISOString();
    if (!saving) {
      setPending({
        scope: scopeKey,
        id: currentId,
        createdAt,
        question,
        label,
      });
      if (tab !== "chat") onTabChange("chat");
    }
    try {
      let exchange: Exchange;
      if (saving) {
        const title = question.split("\n")[0].slice(0, 80) || attachment!.name;
        const body = [question, attachment?.text].filter(Boolean).join("\n\n");
        const note = await backend.createNote(
          target,
          title,
          body,
          attachment?.name || t("memory.manualSource"),
        );
        const answer = t("memory.savedToTopic", {
          topic: topics.find((item) => item.id === target)?.title || "",
        });
        // Saving succeeded even if refreshing the local snapshot fails.
        await reload().catch((cause) => report(errorMessage(cause)));
        exchange = {
          createdAt,
          answeredAt: new Date().toISOString(),
          question: question || attachment!.name,
          answer,
          sources: [{ id: target, title: note.title, note: note.id }],
          author: APP_NAME,
          step: t("memory.savedStep"),
        };
        if (tab === "overview") report(answer);
      } else {
        markJourneyFirstQuestion();
        const request = askMemory(question, askScope || undefined);
        // A synchronous failure leaves the draft intact. Once accepted, the
        // question belongs to the conversation, including any later error.
        if (meetingQuestion === undefined) setDraft("");
        try {
          const result = await request;
          exchange = {
            createdAt,
            answeredAt: new Date().toISOString(),
            question,
            answer: result.answer,
            sources: result.sources,
            author: result.providerLabel,
            step: result.usedAi
              ? t("memory.answeredByAi", { provider: result.providerLabel })
              : t("memory.answeredLocally"),
          };
        } catch (cause) {
          exchange = {
            createdAt,
            answeredAt: new Date().toISOString(),
            question,
            answer: errorMessage(cause),
            sources: [],
            author: APP_NAME,
            step: t("memory.answerErrorStep"),
          };
        }
      }
      setThreads((previous) => {
        const list = previous[scopeKey] ?? [];
        const thread = list.find((thread) => thread.id === currentId);
        const updated = {
          id: currentId,
          messages: [...(thread?.messages ?? []), exchange],
        };
        return {
          ...previous,
          [scopeKey]: thread
            ? list.map((item) => (item.id === currentId ? updated : item))
            : [...list, updated],
        };
      });
      if (
        meetingQuestion === undefined &&
        generation === draftGeneration.current
      ) {
        if (saving) setDraft((value) => (value === draft ? "" : value));
        setAttachment((value) => (value === attachment ? null : value));
        if (saving) setMode("ask");
      }
    } catch (cause) {
      report(errorMessage(cause));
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
      return t("memory.voicePermissionError", { app: APP_NAME });
    }
    return message;
  }
  async function finishDictation() {
    changeVoice("stopping");
    try {
      const result = await backend.stopDictation();
      if (
        !mounted.current ||
        dictationDraft.current !== draftGeneration.current
      )
        return;
      const text = result.text.trim();
      if (text)
        setDraft((old) => [old.trimEnd(), text].filter(Boolean).join(" "));
      if (result.error) report(voiceError(result.error));
      else if (!text && visible.current)
        report(t("memory.voiceNotRecognized"));
    } catch (error) {
      if (mounted.current && dictationDraft.current === draftGeneration.current)
        report(voiceError(error));
    } finally {
      if (mounted.current) changeVoice("idle");
    }
  }
  async function dictate() {
    if (!supportsDictation) return;
    if (voiceState.current === "listening") return finishDictation();
    if (voiceState.current !== "idle" || sending.current) return;
    const generation = voiceGeneration.current;
    dictationDraft.current = draftGeneration.current;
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
        report(voiceError(result.message || t("memory.voiceStartError")));
    } catch (error) {
      if (mounted.current && dictationDraft.current === draftGeneration.current)
        report(voiceError(error));
    }
    if (mounted.current) changeVoice("idle");
  }
  const needle = draft.trim().toLocaleLowerCase(locale);
  const liveQuery = tab === "overview" && mode === "ask" && !dismissed && needle.length >= 2
    ? needle : "";
  const { hits, pending: searching, error: searchError } = useNoteSearch(
    topics, liveQuery, visibleTopicIds.size ? entries.length : 0,
    visibleTopicIds.size === 1 ? [...visibleTopicIds][0] : undefined,
  );
  const liveResults = useMemo(() => {
    if (!hits.length) return [];
    const matched = new Set(hits.map((h) => h.topic_id + "/" + h.note_id));
    const results = [];
    for (const entry of entries) {
      if (visibleTopicIds.has(entry.topic.id) && matched.has(entry.topic.id + "/" + entry.note.id))
        results.push(entry);
      if (results.length === 5) break;
    }
    return results;
  }, [entries, hits, visibleTopicIds]);
  function write() {
    setMode("save");
    setDismissed(true);
    setAttachment(null);
    input.current?.focus();
  }
  function navigateTabs(
    event: KeyboardEvent<HTMLButtonElement>,
    index: number,
  ) {
    const next =
      event.key === "ArrowLeft"
        ? (index + 2) % 3
        : event.key === "ArrowRight"
          ? (index + 1) % 3
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? 2
              : -1;
    if (next < 0) return;
    event.preventDefault();
    onTabChange(tabs[next].id);
    document.getElementById("mh-tab-" + tabs[next].id)?.focus();
  }
  const composer = (
    <div className="mh-composer-wrap">
      <div className="composer mh-composer" data-tour="memory-composer">
        {attachment && (
          <div className="attachment">
            <Paperclip size={13} />
            {attachment.name}
            <IconButton
              label={t("memory.removeFile")}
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
                ? t("memory.voiceStarting")
                : voice === "stopping"
                  ? t("memory.voiceStopping")
                  : t("memory.voiceListening")}
            </span>
          </button>
        )}
        <textarea
          ref={input}
          rows={2}
          aria-label={
            mode === "ask"
              ? t("memory.composerAskAria")
              : t("memory.composerSaveAria")
          }
          placeholder={
            mode === "save"
              ? t("memory.composerPlaceholderSave")
              : tab === "overview"
                ? t("memory.composerPlaceholderOverview")
                : t("memory.composerPlaceholderChat")
          }
          value={draft}
          onChange={(event) => {
            setDraft(event.target.value);
            setDismissed(false);
          }}
          onKeyDown={(event) => {
            if (event.key === "Escape") setDismissed(true);
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              void ask();
            }
          }}
        />
        <div className="composer-tools">
          <div
            className="mh-modes"
            role="group"
            aria-label={t("memory.modeGroupAria")}
          >
            <button
              type="button"
              aria-pressed={mode === "ask"}
              onClick={() => {
                setMode("ask");
                setAttachment(null);
                input.current?.focus();
              }}
            >
              <MessageCircle size={13} />
              {t("memory.modeAsk")}
            </button>
            <button
              type="button"
              aria-pressed={mode === "save"}
              onClick={() => {
                setMode("save");
                input.current?.focus();
              }}
            >
              <NotebookPen size={13} />
              {t("memory.modeSave")}
            </button>
          </div>
          <SelectDropdown
            label={
              mode === "ask"
                ? t("memory.scopeAskLabel")
                : t("memory.scopeSaveLabel")
            }
            value={mode === "ask" ? askScope : target}
            className="mh-scope"
            onChange={mode === "ask" ? setScope : setTarget}
            options={
              mode === "ask"
                ? [
                    {
                      value: "",
                      label: t("memory.scopeAllMemory"),
                      icon: <Layers3 size={13} />,
                    },
                    ...allowedTopics.map((topic) => ({
                      value: topic.id,
                      label: topic.title,
                      icon: <Folder size={13} />,
                    })),
                  ]
                : topics.map((topic) => ({
                    value: topic.id,
                    label: topic.title,
                    icon: <Folder size={13} />,
                  }))
            }
            disabled={mode === "save" && !topics.length}
            placeholder={t("memory.noTopics")}
          />
          <span className="mh-tool-spacer" />
          <IconButton
            label={t("memory.attachFile")}
            disabled={locked}
            onClick={() => file.current?.click()}
          >
            <Paperclip size={16} />
          </IconButton>
          {supportsDictation && (
            <IconButton
              label={
                voice === "listening"
                  ? t("memory.dictateStop")
                  : t("memory.dictateStart")
              }
              active={voice === "listening"}
              disabled={locked || voice === "starting" || voice === "stopping"}
              onClick={dictate}
            >
              <Mic size={16} />
            </IconButton>
          )}
          <input
            type="file"
            ref={file}
            hidden
            accept=".txt,.md,.csv,text/plain,text/markdown,text/csv"
            onChange={async (event) => {
              const item = event.target.files?.[0];
              event.target.value = "";
              if (!item) return;
              if (
                !/\.(txt|md|csv)$/i.test(item.name) ||
                item.size > 1024 * 1024
              ) {
                report(t("memory.attachInvalid"));
                return;
              }
              const generation = draftGeneration.current;
              try {
                const text = await item.text();
                if (generation !== draftGeneration.current || !mounted.current)
                  return;
                setAttachment({ name: item.name, text });
                setMode("save");
                input.current?.focus();
              } catch {
                report(t("memory.attachReadError"));
              }
            }}
          />
          <button
            type="button"
            className="send"
            aria-label={t("common.send")}
            title={t("common.sendShortcut")}
            disabled={
              locked ||
              voice !== "idle" ||
              (!draft.trim() && !attachment) ||
              (mode === "save" && !target)
            }
            onClick={() => void ask()}
          >
            <ArrowUp size={18} />
          </button>
        </div>
      </div>
      {tab === "overview" &&
        mode === "ask" &&
        !dismissed &&
        needle.length >= 2 && (
          <section
            className="mh-live"
            aria-label={t("memory.liveSearchAria")}
          >
            <div className="mh-panel-head">
              <h3>{t("memory.liveSearchTitle")}</h3>
              <IconButton
                label={t("memory.liveSearchClose")}
                onClick={() => setDismissed(true)}
              >
                <X size={13} />
              </IconButton>
            </div>
            {liveResults.map((entry) => (
              <NoteRow
                key={entry.topic.id + "/" + entry.note.id}
                entry={entry}
                choose={() => {
                  setDismissed(true);
                  onSelectNote(entry.topic.id, entry.note.id);
                }}
              />
            ))}
            {!searching && !liveResults.length && (
              <p className="mh-status">{searchError ? errorMessage(searchError) : t("memory.liveSearchEmpty")}</p>
            )}
          </section>
        )}
      {tab === "chat" && (
        <small className="mh-composer-hint">
          <Sparkles size={11} />
          {mode === "ask" ? provider.name : t("memory.composerHintSave")}
        </small>
      )}
    </div>
  );
  return (
    <div className="memory mh-hub">
      <nav
        role="tablist"
        aria-label={t("memory.tabsLabel")}
        className="mh-tabs"
      >
        {tabs.map(({ id, labelKey, icon: Icon }, index) => (
          <button
            key={id}
            type="button"
            id={"mh-tab-" + id}
            role="tab"
            aria-selected={tab === id}
            aria-controls={"mh-panel-" + id}
            tabIndex={tab === id ? 0 : -1}
            onKeyDown={(event) => navigateTabs(event, index)}
            onClick={() => {
              if (tab !== id) onTabChange(id);
            }}
          >
            <Icon size={15} />
            {t(labelKey)}
          </button>
        ))}
      </nav>
      <div
        role="tabpanel"
        id={"mh-panel-" + tab}
        aria-labelledby={"mh-tab-" + tab}
        className={"mh-body mh-body-" + tab}
      >
        {tab === "overview" && (
          <MemoryOverview
            topics={topics}
            entries={entries}
            active={active}
            revision={calendarRevision}
            canPrepare={!locked && voice === "idle"}
            select={onSelectNote}
            showNotes={() => onTabChange("notes")}
            showTasks={showTasks}
            showCalendar={showCalendar}
            prepare={(question) => void ask(question)}
            harvest={() => setHarvestOpen(true)}
            github={openGithub}
            githubRepo={githubRepo}
            clearSamples={async () => {
              if (await clearSamples()) report(t("memory.samplesCleared"));
            }}
            showConnections={showConnections}
            showGuide={showGuide}
            showSearch={showSearch}
            write={write}
            busy={locked}
            mutate={mutate}
            composer={composer}
            journeyCard={journeyCard}
          />
        )}
        {tab === "notes" && (
          <MemoryNotes
            topics={topics}
            entries={entries}
            selectedTopicId={selectedTopicId}
            focusNote={focusNote}
            select={onSelectNote}
            open={open}
            mutate={mutate}
            busy={locked}
          />
        )}
        {tab === "chat" && (
          <MemoryChat
            topics={topics}
            conversations={conversations}
            currentId={currentId}
            pending={thinking}
            report={report}
            saveTarget={topics.find(
              (topic) => topic.id === (askScope || "today"),
            )}
            reactTo={toggleReaction}
            changeConversation={changeConversation}
            start={startConversation}
            select={(topicId, noteId) =>
              onSelectNote(topicId, noteId, { scope: scopeKey, id: currentId })
            }
            selectedTopicId={selectedTopicId}
            focusNote={focusNote}
            open={open}
            prompt={prepare}
            mutate={mutate}
            busy={locked}
            composer={composer}
          />
        )}
      </div>
      {harvestOpen && active && (
        <MemoryHarvester
          topics={topics}
          reload={reload}
          report={report}
          close={() => setHarvestOpen(false)}
          onOpenChat={() => onTabChange("chat")}
        />
      )}
    </div>
  );
}
