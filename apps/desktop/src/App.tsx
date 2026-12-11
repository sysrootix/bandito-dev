import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";
import {
  ChevronLeft,
  ChevronRight,
  Command,
  Compass,
  KeyRound,
  Layers3,
  Menu,
  PanelLeft,
  Plus,
  Search as Glass,
  Settings,
  X,
} from "lucide-react";
import { APP_NAME } from "./config/brand";
import { backend, isDesktop } from "./lib/backend";
import { listenForInterfaceSounds, playSound } from "./lib/sound";
import { AccountButton, AuthScreen } from "./components/AuthScreen";
import { BrandIcon } from "./components/BrandIcons";
import { Guide, showWelcome } from "./components/Guide";
import type {
  ChatProvider,
  MemoryAnswer,
  CloudSessionStatus,
  DiscoveryReport,
  VaultSettings,
  VaultSnapshot,
} from "./lib/model";
import { FolderTree } from "./components/FolderTree";
import { folderHierarchy } from "./components/folderHierarchy";
import { CreateTopic } from "./components/CreateTopic";
import { OpenTasks } from "./components/OpenTasks";
import {
  home,
  initialNavigation,
  listenForHistorySwipe,
  navigate,
  sections,
  type Section,
  type ConversationRef,
} from "./lib/navigation";
import { MailView } from "./components/MailView";
import { Memory, type MemoryTab } from "./components/Memory";
import { CalendarView } from "./components/CalendarView";
import { CalendarPicker } from "./components/CalendarPicker";
import { GitHubRepoModal } from "./components/GitHubRepoModal";
import { useLinkedRepos } from "./lib/useLinkedRepos";
import { Connections } from "./components/Connections";
import { Protection } from "./components/Protection";
import { Search } from "./components/Search";
import { SelectDropdown } from "./components/SelectDropdown";
import { UsageDock, useDockSnapshot } from "./components/UsageDock";
import { UsageView } from "./components/UsageView";
import { SettingsModal } from "./components/SettingsModal";
import { TopicView } from "./components/TopicView";
import { errorMessage, IconButton, Mark } from "./components/shared";
const PasswordsView = lazy(() => import("./components/PasswordsView"));
export default function App() {
  useEffect(listenForInterfaceSounds, []);
  const [newAccount, setNewAccount] = useState(false);
  const [session, setSession] = useState<CloudSessionStatus | null>(null);
  const [statusError, setStatusError] = useState("");
  const sessionGeneration = useRef(0);
  const updateSession = useCallback((next: CloudSessionStatus) => {
    ++sessionGeneration.current;
    if (!next.signed_in) setNewAccount(false);
    setSession(next);
    setStatusError("");
  }, []);
  const refreshSession = useCallback(async () => {
    const request = ++sessionGeneration.current;
    try {
      const next = await backend.cloudStatus();
      if (request === sessionGeneration.current) updateSession(next);
    } catch (cause) {
      if (request === sessionGeneration.current) {
        setSession(null);
        setStatusError(errorMessage(cause));
      }
    }
  }, [updateSession]);
  useEffect(() => {
    void refreshSession();
    window.addEventListener("focus", refreshSession);
    return () => {
      ++sessionGeneration.current;
      window.removeEventListener("focus", refreshSession);
    };
  }, [refreshSession]);
  useEffect(() => {
    if (!session?.signed_in) document.title = "Аккаунт · " + APP_NAME;
  }, [session?.signed_in]);

  if (!session) {
    return (
      <main className="session-gate">
        {isDesktop && <div className="mac-title" data-tauri-drag-region />}
        <Mark size={48} />
        <p role={statusError ? "alert" : "status"}>
          {statusError || "Проверяем аккаунт…"}
        </p>
        {statusError && (
          <>
            <button className="pill" onClick={() => void refreshSession()}>
              Проверить ещё раз
            </button>
            <button
              className="text-button"
              onClick={() =>
                backend
                  .cloudLogout()
                  .then(updateSession)
                  .catch((e) => setStatusError(errorMessage(e)))
              }
            >
              Выйти на этом устройстве
            </button>
          </>
        )}
      </main>
    );
  }
  if (!session.signed_in) {
    return (
      <AuthScreen
        serverUrl={session.server_url}
        onAuthenticated={(result, registered) => {
          setNewAccount(registered);
          updateSession(result);
        }}
      />
    );
  }
  return (
    <Workspace
      key={JSON.stringify([session.server_url, session.email])}
      session={session}
      newAccount={newAccount}
      updateSession={updateSession}
      refreshSession={refreshSession}
    />
  );
}

function Workspace({
  session,
  newAccount,
  updateSession,
  refreshSession,
}: {
  session: CloudSessionStatus;
  newAccount: boolean;
  updateSession: (next: CloudSessionStatus) => void;
  refreshSession: () => Promise<void>;
}) {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [initialUsageAgent, setInitialUsageAgent] = useState<string>();
  const dock = useDockSnapshot();
  const [createParent, setCreateParent] = useState<string | null>(null);
  const [guide, setGuide] = useState(() => newAccount || showWelcome());
  const [discovery, setDiscovery] = useState<DiscoveryReport | null>(null);
  const [snapshot, setSnapshot] = useState<VaultSnapshot | null>(null),
    [loadError, setLoadError] = useState("");
  const [navigation, dispatch] = useReducer(navigate, initialNavigation);
  const { view, topicId, focusNote, memoryTab } = navigation.current;
  const lastTopic = useRef("");
  const [newNote, setNewNote] = useState<string | null>(null);
  const [newConversation, setNewConversation] = useState(0);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() => {
    try {
      return localStorage.getItem("bandito.sidebar.collapsed") === "1";
    } catch {
      return false;
    }
  });
  const [narrow, setNarrow] = useState(
    () => matchMedia("(max-width: 760px)").matches,
  );
  useEffect(() => {
    const media = matchMedia("(max-width: 760px)");
    const resize = () => {
      setNarrow(media.matches);
      setDrawer(false);
    };
    media.addEventListener("change", resize);
    return () => media.removeEventListener("change", resize);
  }, []);
  useEffect(() => {
    try {
      localStorage.setItem(
        "bandito.sidebar.collapsed",
        sidebarCollapsed ? "1" : "0",
      );
    } catch {
      /* The preference still applies to this window. */
    }
  }, [sidebarCollapsed]);
  const [search, setSearch] = useState(false),
    [drawer, setDrawer] = useState(false),
    [providerId, setProviderId] = useState("");
  const [busy, setBusy] = useState(false),
    [notice, setNotice] = useState("");
  const [githubModal, setGithubModal] = useState<"connect" | "manage" | null>(
    null,
  );
  const [calendarPicker, setCalendarPicker] = useState(false);
  const [calendarRevision, setCalendarRevision] = useState(0);
  const [prep, setPrep] = useState<{ question: string } | null>(null);
  const saving = useRef(false),
    generation = useRef(0),
    toastTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const report = useCallback((msg: string) => {
    setNotice(msg);
    if (toastTimer.current) clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setNotice(""), 6500);
  }, []);
  const discoveryGeneration = useRef(0);
  const refreshDiscovery = useCallback(async () => {
    const generation = ++discoveryGeneration.current;
    const result = await backend.discover();
    if (discoveryGeneration.current === generation) setDiscovery(result);
  }, []);
  useEffect(() => {
    void refreshDiscovery().catch((e) => report(errorMessage(e)));
  }, [refreshDiscovery, report]);
  const reload = useCallback(async () => {
    const revision = ++generation.current;
    const latest = await backend.snapshot();
    if (revision === generation.current) {
      setSnapshot(latest);
      dispatch({ type: "refresh", topics: latest.topics });
      setLoadError("");
    }
  }, []);
  const linked = useLinkedRepos(reload);
  const openGithub = (mode: "connect" | "manage") => {
    linked.clearError();
    setGithubModal(mode);
  };
  useEffect(() => {
    void reload().catch((e) => setLoadError(errorMessage(e)));
    return () => {
      if (toastTimer.current) clearTimeout(toastTimer.current);
    };
  }, [reload]);
  const act = async (job: () => Promise<unknown>) => {
    if (saving.current) return false;
    saving.current = true;
    setBusy(true);
    try {
      await job();
      await reload();
      return true;
    } catch (e) {
      report(errorMessage(e));
      return false;
    } finally {
      saving.current = false;
      setBusy(false);
    }
  };
  const save = (settings: VaultSettings) =>
    act(() => backend.saveSettings(settings));
  const topics = snapshot?.topics || [];
  const hierarchy = useMemo(
    () => folderHierarchy(snapshot?.topics ?? []),
    [snapshot?.topics],
  );
  const current =
    topics.find((t) => t.id === (topicId || lastTopic.current)) || topics[0];
  const openTopic = useCallback((id: string, note = "") => {
    dispatch({
      type: "visit",
      at: { ...home, view: "topics", topicId: id, focusNote: note },
    });
    setDrawer(false);
  }, []);
  useEffect(() => {
    if (view !== "topics" || !topicId) return;
    lastTopic.current = topicId;
    void backend
      .markRead(topicId)
      .then(reload)
      .catch((e) => report(errorMessage(e)));
  }, [view, topicId, reload, report]);
  const go = useCallback(
    (section: Section, agentId?: string) => {
      if (section === "usage") setInitialUsageAgent(agentId);
      if (section === "topics" && current) openTopic(current.id);
      else {
        dispatch({ type: "visit", at: { ...home, view: section } });
        setDrawer(false);
      }
    },
    [current, openTopic],
  );
  const changeTab = useCallback((tab: MemoryTab) => {
    dispatch({ type: "visit", at: { ...home, memoryTab: tab } });
  }, []);
  const identifyConversation = useCallback((scope: string, id: string) => {
    dispatch({ type: "identify-chat", conversation: { scope, id } });
  }, []);
  const changeConversation = (
    scope: string,
    id: string,
    previousId: string,
  ) => {
    dispatch({
      type: "visit",
      at: { ...home, memoryTab: "chat", conversation: { scope, id } },
      fromConversation: { scope, id: previousId },
    });
    setDrawer(false);
  };
  const selectNote = (
    id: string,
    note: string,
    conversation?: ConversationRef,
  ) => {
    dispatch({
      type: "visit",
      at: {
        ...home,
        memoryTab: memoryTab === "chat" ? "chat" : "notes",
        conversation,
        topicId: id,
        focusNote: note,
      },
      fromConversation: conversation,
    });
  };
  const toggleSidebar = useCallback(() => {
    if (narrow) setDrawer((value) => !value);
    else setSidebarCollapsed((value) => !value);
  }, [narrow]);
  const canBack = navigation.backStack.length > 0;
  const canForward = navigation.forwardStack.length > 0;
  const move = useCallback(
    (forward: boolean) => {
      if (forward ? !canForward : !canBack) return false;
      dispatch({ type: forward ? "forward" : "back" });
      setDrawer(false);
      return true;
    },
    [canBack, canForward],
  );
  const swipeMove = useRef(move);
  useLayoutEffect(() => {
    swipeMove.current = move;
  }, [move]);
  useEffect(
    () =>
      listenForHistorySwipe((forward) => {
        if (!swipeMove.current(forward)) return false;
        playSound("nav");
        return true;
      }),
    [],
  );
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || guide) return;
      if (event.key === "Escape") setDrawer(false);
      if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey)
        return;
      const matches = (key: string, code: string) =>
        event.key.toLowerCase() === key || event.code === code;
      const modal = document.querySelector("dialog[open]");
      if (modal && !search) return;
      if (matches("k", "KeyK")) {
        setSearch((value) => !value);
        setDrawer(false);
      } else if (matches(",", "Comma")) {
        setSearch(false);
        setDrawer(false);
        setSettingsOpen(true);
      } else if (modal) return;
      else if (matches("[", "BracketLeft")) move(false);
      else if (matches("]", "BracketRight")) move(true);
      else if (matches("\\", "Backslash")) toggleSidebar();
      else if (matches("n", "KeyN")) {
        if (!snapshot) return;
        if (view === "topics" && current) setNewNote(current.id);
        else setNewConversation((value) => value + 1);
      } else {
        const section =
          /^[1-7]$/.test(event.key) && sections[Number(event.key) - 1];
        if (!section) return;
        go(section.id);
      }
      event.preventDefault();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [guide, search, snapshot, current, view, move, go, toggleSidebar]);
  const providers = (
    [
      ["codex", "Codex (ChatGPT)", "codex", "chatgpt"],
      ["claude", "Claude", "claude-code", "claude"],
      ["gemini", "Gemini", "gemini", "gemini"],
      ["local", "Локальный поиск", "", "local"],
    ] as const
  ).map(([id, name, toolId, settingsId]) => {
    const tool = discovery?.ai_tools.find((item) => item.id === toolId);
    const scopes = snapshot?.settings.ai_connections.find(
      (item) => item.id === settingsId,
    );
    return {
      id,
      name,
      settingsId,
      available: id === "local" || !!(tool?.installed || tool?.connected),
      connected: !!tool?.connected || !!(tool?.installed && scopes?.enabled),
      allowedTopics: topics
        .filter((t) =>
          scopes
            ? scopes.allowed_topics.includes(t.id) &&
              (scopes.enabled || !t.private_by_default)
            : !t.private_by_default && (id === "local" || t.id === "today"),
        )
        .map((t) => t.id)
        .sort(),
    };
  });
  const provider =
    providers.find((p) => p.id === providerId && p.available) ??
    providers.find((p) => p.connected) ??
    providers.find((p) => p.id === "local")!;
  const assistantChanged = (id: ChatProvider, connected: boolean) => {
    if (connected) setProviderId(id);
    else if (provider.id === id) setProviderId("");
  };
  async function askMemory(
    question: string,
    topicId?: string,
  ): Promise<MemoryAnswer> {
    // Older installations granted terminal access independently of the chat setting.
    // Activate chat on the user's first question, retaining the existing topic grant.
    const chat = snapshot?.settings.ai_connections.find(
      (ai) => ai.id === provider.settingsId,
    );
    if (provider.id !== "local" && !chat?.enabled) {
      const saved = await act(async () => {
        const { settings, topics } = await backend.snapshot();
        const entry = settings.ai_connections.find(
          (ai) => ai.id === provider.settingsId,
        );
        if (entry?.enabled) return;
        const allowed = topics
          .filter(
            (t) =>
              !t.private_by_default &&
              (entry ? entry.allowed_topics.includes(t.id) : t.id === "today"),
          )
          .map((t) => t.id);
        const updated = {
          name: provider.name,
          icon: "",
          color: "",
          description: "",
          ...entry,
          id: provider.settingsId,
          enabled: true,
          allowed_topics: allowed,
        };
        await backend.saveSettings({
          ...settings,
          ai_connections: entry
            ? settings.ai_connections.map((ai) =>
                ai.id === entry.id ? updated : ai,
              )
            : [...settings.ai_connections, updated],
        });
      });
      if (!saved)
        throw new Error(
          "Не удалось включить помощника. Проверьте его доступ в разделе «Связи».",
        );
    }
    return backend.askAiMemory({ provider: provider.id, question, topicId });
  }
  const active = sections.find((s) => s.id === view)!;
  useEffect(() => {
    document.title = active.title + " · " + APP_NAME;
  }, [active]);
  const navigateTour = useCallback(
    (section: "links" | "memory" | "protection", showTopics = false) => {
      dispatch({ type: "visit", at: { ...home, view: section } });
      if (showTopics && !narrow) setSidebarCollapsed(false);
      setDrawer(showTopics && narrow);
    },
    [narrow],
  );
  function saveAvatar(dataUrl: string | null) {
    return act(async () => {
      const { settings } = await backend.snapshot();
      await backend.saveSettings({ ...settings, avatar_data_url: dataUrl });
    });
  }
  async function syncAvatar() {
    if (!navigator.onLine) return;
    await backend.cloudSyncNow();
    await Promise.all([refreshSession(), reload()]);
  }
  function openAccount() {
    go("protection");
    requestAnimationFrame(() =>
      document.getElementById("cloud-account")?.focus(),
    );
  }
  return (
    <main
      className={
        "shell" +
        (isDesktop ? " native" : "") +
        (sidebarCollapsed ? " sidebar-collapsed" : "") +
        (view === "passwords" ? " passwords-shell" : "")
      }
    >
      {isDesktop && <div className="mac-title" data-tauri-drag-region />}
      <nav aria-label="Разделы" className="rail">
        <button
          type="button"
          className="brand-mark"
          data-tooltip="На главную"
          aria-label={APP_NAME + " — на главную"}
          onClick={() => go("memory")}
        >
          <Mark size={31} />
        </button>
        <div className="rail-links">
          {sections.map((s) => (
            <button
              className={"rail-link" + (s.id === view ? " selected" : "")}
              data-tooltip={s.title}
              aria-label={s.title}
              aria-current={s.id === view ? "page" : undefined}
              key={s.id}
              onClick={() => go(s.id)}
            >
              <s.icon size={21} strokeWidth={1.65} />
            </button>
          ))}
        </div>
        <div className="rail-end">
          <UsageDock
            {...dock}
            connected={providers.flatMap((p) =>
              p.connected && p.id !== "local" ? [p.id] : [],
            )}
            onOpen={(id) => go("usage", id)}
          />
          <button
            className="rail-link"
            aria-label="Гид"
            data-tooltip="Гид"
            onClick={() => setGuide(true)}
          >
            <Compass size={19} />
          </button>
          <button
            type="button"
            className="rail-link"
            aria-label="Настройки"
            data-tooltip="Настройки"
            aria-haspopup="dialog"
            onClick={() => setSettingsOpen(true)}
          >
            <Settings size={20} strokeWidth={1.65} />
          </button>
          <button
            type="button"
            className="rail-link"
            aria-label="Быстрый поиск"
            data-tooltip="Быстрый поиск"
            onClick={() => setSearch(true)}
          >
            <Command size={18} />
          </button>
        </div>
      </nav>
      {drawer && (
        <button
          aria-label="Скрыть список тем"
          className="scrim"
          onClick={() => setDrawer(false)}
        />
      )}
      <aside
        id="topics-sidebar"
        inert={narrow ? !drawer : sidebarCollapsed}
        className={"sidebar" + (drawer ? " open" : "")}
      >
        <div className="brand-name" data-tauri-drag-region>
          {APP_NAME}
          <span> / </span>
          <small>личная память</small>
        </div>
        <div className="sidebar-main">
          <button className="search-trigger" onClick={() => setSearch(true)}>
            <Glass size={15} />
            <span>Быстрый поиск</span>
            <kbd>⌘ K</kbd>
          </button>
          <button
            className={"overview" + (view === "memory" ? " current" : "")}
            onClick={() => go("memory")}
          >
            <Layers3 size={17} />
            Вся память
            <ChevronRight size={14} />
          </button>
          <div className="sidebar-label">
            Мои темы<span>{topics.length}</span>
            <IconButton
              data-tour="add-topic"
              label="Создать тему"
              disabled={!snapshot || busy}
              onClick={() => setCreateParent("")}
            >
              <Plus size={15} />
            </IconButton>
          </div>
          {snapshot && (
            <FolderTree
              key={snapshot.vault_path}
              storageKey={"bandito.folder-tree." + snapshot.vault_path}
              hierarchy={hierarchy}
              selectedId={view === "topics" ? current?.id : undefined}
              busy={busy}
              open={openTopic}
              create={setCreateParent}
              createNote={(id) => {
                openTopic(id);
                setNewNote(id);
              }}
              onDeleteTopic={(id) => void act(() => backend.deleteTopic(id))}
            />
          )}
        </div>
        <AccountButton
          session={session}
          avatarUrl={snapshot?.settings.avatar_data_url ?? null}
          onAvatarChange={saveAvatar}
          cloudSync={syncAvatar}
          openProtection={openAccount}
          logout={async () => updateSession(await backend.cloudLogout())}
        />
      </aside>
      <div className="workspace">
        <header className="topbar" data-tauri-drag-region>
          <div className="crumb">
            <button
              type="button"
              className="icon-button"
              aria-controls="topics-sidebar"
              aria-expanded={narrow ? drawer : !sidebarCollapsed}
              aria-label={
                (narrow ? drawer : !sidebarCollapsed)
                  ? "Свернуть список тем"
                  : "Открыть список тем"
              }
              title={"Показать или скрыть темы (⌘\\)"}
              onClick={toggleSidebar}
            >
              <PanelLeft size={16} />
            </button>
            <div className="history-buttons">
              <IconButton
                label="Назад (⌘[)"
                disabled={!canBack}
                onClick={() => move(false)}
              >
                <ChevronLeft size={17} />
              </IconButton>
              <IconButton
                label="Вперёд (⌘])"
                disabled={!canForward}
                onClick={() => move(true)}
              >
                <ChevronRight size={17} />
              </IconButton>
            </div>
            <button
              className="space-home"
              title="Пространство — на главную"
              onClick={() => go("memory")}
            >
              Пространство
            </button>
            <span className="slash">/</span>
            <strong>{active.title}</strong>
          </div>
          {view === "memory" && (
            <SelectDropdown
              label="Выбрать помощника"
              className="ai-select"
              value={provider.id}
              onChange={setProviderId}
              options={providers.map((p) => ({
                value: p.id,
                label: p.name,
                icon: <BrandIcon id={p.id} size={16} />,
                disabled: !p.available,
              }))}
            />
          )}
        </header>
        {view === "usage" && (
          <UsageView
            initialAgent={initialUsageAgent}
            onAgentChange={setInitialUsageAgent}
            dockAgents={dock.agents}
            onQuotaSnapshot={dock.receive}
          />
        )}
        {view === "passwords" && (
          <Suspense fallback={<div className="page" role="status">Открываем пароли…</div>}>
            <PasswordsView covered={settingsOpen || search || guide} />
          </Suspense>
        )}
        {!snapshot && view !== "usage" && view !== "passwords" && (
          <div className="page">
            <h2>{loadError || "Открываем память…"}</h2>
            {loadError && (
              <button
                onClick={() =>
                  reload().catch((e) => setLoadError(errorMessage(e)))
                }
              >
                Повторить
              </button>
            )}
          </div>
        )}
        {snapshot && (
          <>
            <div className="memory-slot" hidden={view !== "memory"}>
              <Memory
                tab={memoryTab}
                onTabChange={changeTab}
                focusNote={view === "memory" ? focusNote : ""}
                selectedTopicId={view === "memory" ? topicId : ""}
                conversation={navigation.current.conversation}
                onActiveConversation={identifyConversation}
                onConversationChange={changeConversation}
                onSelectNote={selectNote}
                showCalendar={() => go("calendar")}
                showTasks={() => go("tasks")}
                newRequest={newConversation}
                calendarRevision={calendarRevision}
                topics={topics}
                showConnections={() => go("links")}
                connectGithub={() => openGithub("connect")}
                showGuide={() => setGuide(true)}
                clearSamples={() => act(backend.clearSampleData)}
                vaultBusy={busy}
                provider={provider}
                askMemory={askMemory}
                active={view === "memory"}
                prep={prep}
                open={openTopic}
                reload={reload}
                report={report}
                showSearch={() => setSearch(true)}
              />
            </div>
            {view === "tasks" && (
              <OpenTasks
                topics={topics}
                open={openTopic}
                act={act}
                busy={busy}
              />
            )}
            {view === "topics" && (
              <TopicView
                modal={!!current && newNote === current.id}
                setModal={(show) =>
                  setNewNote(show && current ? current.id : null)
                }
                key={current?.id}
                topic={current}
                hierarchy={hierarchy}
                open={openTopic}
                focusNote={focusNote}
                act={act}
                busy={busy}
              />
            )}
            {view === "mail" && (
              <MailView
                save={async (message, body) => {
                  const target =
                    topics.find((t) => t.id === "inbox") ??
                    topics.find((t) => t.id === "today") ??
                    topics[0];
                  if (!target)
                    throw new Error("Создайте тему для сохранения писем.");
                  await backend.createNote(
                    target.id,
                    message.subject || "Письмо без темы",
                    body,
                    "Gmail",
                  );
                  report("Письмо сохранено в теме «" + target.title + "».");
                  void reload().catch((e) => report(errorMessage(e)));
                }}
                ask={(question) => {
                  setPrep({ question });
                  go("memory");
                }}
                report={report}
              />
            )}
            {view === "calendar" && (
              <CalendarView
                topics={topics}
                reload={reload}
                open={openTopic}
                configure={() => setCalendarPicker(true)}
                revision={calendarRevision}
                report={report}
                ask={(question) => {
                  setPrep({ question });
                  changeTab("chat");
                }}
              />
            )}
            {view === "links" && (
              <Connections
                linked={linked}
                openGithub={openGithub}
                calendarRevision={calendarRevision}
                onAssistantChange={assistantChanged}
                configureCalendar={() => setCalendarPicker(true)}
                openTopic={openTopic}
                discovery={discovery}
                refreshDiscovery={refreshDiscovery}
                reload={reload}
                report={report}
                settings={snapshot.settings}
                topics={topics}
                save={save}
                busy={busy}
              />
            )}
            {view === "protection" && (
              <Protection
                account={{
                  session,
                  updateSession,
                  refreshSession,
                }}
                refreshDiscovery={refreshDiscovery}
                discovery={discovery}
                reload={reload}
                settings={snapshot.settings}
                save={save}
                busy={busy}
                report={report}
              />
            )}
          </>
        )}
      </div>
      {settingsOpen && (
        <SettingsModal
          session={session}
          snapshot={snapshot}
          busy={busy}
          close={() => setSettingsOpen(false)}
          saveAvatar={saveAvatar}
          syncAvatar={syncAvatar}
          applyBrain={() => act(backend.applyBrainStructure)}
          openProtection={() => {
            setSettingsOpen(false);
            go("protection");
          }}
        />
      )}
      {githubModal && (
        <GitHubRepoModal
          github={discovery?.github ?? null}
          linked={linked}
          initialMode={githubModal}
          close={() => setGithubModal(null)}
        />
      )}
      {calendarPicker && (
        <CalendarPicker
          close={() => setCalendarPicker(false)}
          onChanged={() => setCalendarRevision((value) => value + 1)}
          openCalendar={() => {
            setCalendarPicker(false);
            go("calendar");
          }}
        />
      )}
      {createParent !== null && (
        <CreateTopic
          topics={topics}
          hierarchy={hierarchy}
          initialParent={createParent}
          act={act}
          busy={busy}
          close={() => setCreateParent(null)}
          open={openTopic}
        />
      )}
      {guide && !loadError && (
        <Guide
          ready={!!snapshot}
          close={() => setGuide(false)}
          navigate={navigateTour}
        />
      )}
      {search && (
        <Search
          topics={topics}
          open={openTopic}
          close={() => setSearch(false)}
        />
      )}
      {notice && (
        <div role="status" className="toast">
          {notice}
          <IconButton label="Скрыть сообщение" onClick={() => setNotice("")}>
            <X size={13} />
          </IconButton>
        </div>
      )}
    </main>
  );
}
