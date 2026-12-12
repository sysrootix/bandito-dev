import { setTheme } from "./lib/theme";
import { activeQuotaWindows } from "./lib/usageData";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { QuickCaptureModal } from "./components/QuickCaptureModal";
import { useAutoHarvest } from "./lib/autoHarvest";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useEffectEvent,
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
import avatar from "./assets/bandito-avatar.png";
import "./styles/loading.css";
import { APP_NAME } from "./config/brand";
import { backend, isDesktop } from "./lib/backend";
import { useI18n } from "./lib/i18n";
import { formatShortcut, usePlatform } from "./lib/platform";
import { listenForInterfaceSounds, listenForTypingSounds, playSound } from "./lib/sound";
import { AccountButton, AuthScreen } from "./components/AuthScreen";
import { UpdateBanner } from "./components/UpdateBanner";
import { Guide, showWelcome } from "./components/Guide";
import { SetupJourneyCard } from "./components/SetupJourneyCard";
import { computeJourney, useJourneyFlags } from "./lib/onboardingJourney";
import { brainFolders } from "./lib/model";
import type {
  AiConnection,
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
import {
  home,
  initialNavigation,
  listenForHistorySwipe,
  navigate,
  sectionTitle,
  sections,
  type Section,
  type SettingsTab,
  type ConversationRef,
} from "./lib/navigation";
import { Memory, type MemoryTab } from "./components/Memory";
import "./components/memory.css";
import { CalendarPicker } from "./components/CalendarPicker";
import { GitHubRepoModal } from "./components/GitHubRepoModal";
import { useLinkedRepos } from "./lib/useLinkedRepos";
import { Search } from "./components/Search";
import { AssistantPicker } from "./components/AssistantPicker";
import { canReadTopic } from "./lib/model";
import { setCacheScope } from "./lib/calendarCache";
import { useVaultBackup } from "./lib/useVaultBackup";
import { UsageDock, useDockSnapshot } from "./components/UsageDock";
import { errorMessage, IconButton, Mark } from "./components/shared";

const tabIds: readonly SettingsTab[] = [
  "profile",
  "appearance",
  "storage",
  "models",
];

function rememberedSettingsTab(): SettingsTab {
  try {
    const value = localStorage.getItem("bandito.settings.tab");
    return tabIds.find((id) => id === value) ?? "appearance";
  } catch {
    return "appearance";
  }
}

const MailView = lazy(() =>
  import("./components/MailView").then((module) => ({ default: module.MailView })),
);
const CalendarView = lazy(() =>
  import("./components/CalendarView").then((module) => ({ default: module.CalendarView })),
);
const UsageView = lazy(() =>
  import("./components/UsageView").then((module) => ({ default: module.UsageView })),
);
const TasksView = lazy(() =>
  import("./components/TasksView").then((module) => ({ default: module.TasksView })),
);
const SettingsView = lazy(() =>
  import("./components/SettingsView").then((module) => ({ default: module.SettingsView })),
);
const Protection = lazy(() =>
  import("./components/Protection").then((module) => ({ default: module.Protection })),
);
const Connections = lazy(() =>
  import("./components/Connections").then((module) => ({ default: module.Connections })),
);
const TopicView = lazy(() =>
  import("./components/TopicView").then((module) => ({ default: module.TopicView })),
);
const ProfileSettings = lazy(() =>
  import("./components/ProfileSettings").then((module) => ({ default: module.ProfileSettings })),
);
const PasswordsView = lazy(() => import("./components/PasswordsView"));
export default function App() {
  const { tr } = useI18n();
  useEffect(listenForInterfaceSounds, []);
  useEffect(listenForTypingSounds, []);
  const platform = usePlatform();
  const [newAccount, setNewAccount] = useState(false);
  const [justLoggedIn, setJustLoggedIn] = useState(false);
  const finishLogin = useCallback(() => setJustLoggedIn(false), []);
  const [session, setSession] = useState<CloudSessionStatus | null>(null);
  const [statusError, setStatusError] = useState("");
  const sessionGeneration = useRef(0);
  const updateSession = useCallback((next: CloudSessionStatus) => {
    ++sessionGeneration.current;
    if (!next.signed_in) {
      setNewAccount(false);
      setJustLoggedIn(false);
      setCacheScope(null);
      if (isDesktop) void invoke("update_tray_quota_summary", { label: "AI quota —" }).catch(() => {});
    }
    setSession(next);
    setStatusError("");
  }, []);
  const refreshSession = useCallback(async (background = false) => {
    const request = ++sessionGeneration.current;
    try {
      const next = await backend.cloudStatus();
      if (request === sessionGeneration.current) updateSession(next);
    } catch (cause) {
      if (request === sessionGeneration.current) {
        if (background) throw cause;
        setSession(null);
        setStatusError(errorMessage(cause));
      }
    }
  }, [updateSession]);
  useEffect(() => {
    const check = () => void refreshSession();
    check();
    window.addEventListener("focus", check);
    return () => {
      ++sessionGeneration.current;
      window.removeEventListener("focus", check);
    };
  }, [refreshSession]);
  useEffect(() => {
    if (!session?.signed_in)
      document.title = tr("Аккаунт", "Account") + " · " + APP_NAME;
  }, [session?.signed_in, tr]);

  if (!session) {
    return (
      <main className="session-gate">
        {isDesktop && platform.isMac && <div className="mac-title" data-tauri-drag-region />}
        <span className={"boot-badge" + (statusError ? "" : " breathing")}>
          <img src={avatar} alt="" width="80" height="80" />
        </span>
        <h1 className="boot-title">{APP_NAME}</h1>
        <p
          className={statusError ? "boot-error" : "loading-pill"}
          role={statusError ? "alert" : "status"}
        >
          {statusError || tr("Проверяем аккаунт…", "Checking account…")}
        </p>
        {statusError && (
          <>
            <button className="pill" onClick={() => void refreshSession()}>
              {tr("Проверить ещё раз", "Try again")}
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
              {tr("Выйти на этом устройстве", "Sign out on this device")}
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
          setJustLoggedIn(!registered);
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
      justLoggedIn={justLoggedIn}
      onAutoSyncDone={finishLogin}
      updateSession={updateSession}
      refreshSession={refreshSession}
    />
  );
}

function Workspace({
  session,
  newAccount,
  justLoggedIn,
  onAutoSyncDone,
  updateSession,
  refreshSession,
}: {
  session: CloudSessionStatus;
  newAccount: boolean;
  justLoggedIn: boolean;
  onAutoSyncDone: () => void;
  updateSession: (next: CloudSessionStatus) => void;
  refreshSession: (background: boolean) => Promise<void>;
}) {
  const { tr, locale } = useI18n();
  const platform = usePlatform();
  const [lastSettingsTab, setLastSettingsTab] = useState(rememberedSettingsTab);
  const [initialUsageAgent, setInitialUsageAgent] = useState<string>();
  const dock = useDockSnapshot();
  useEffect(() => {
    if (!isDesktop) return;
    const update = () => {
      const quotas = dock.agents.flatMap((agent) => {
        const windows = activeQuotaWindows(agent);
        if (!windows.length) return [];
        const remaining = windows.map((q) => Math.round(Math.min(100, Math.max(0, q.remainingPercent))) + "%");
        return [agent.name + " " + remaining.join(" / ")];
      });
      const label = tr("Остаток квоты ИИ · ", "AI remaining · ") + (quotas.join(" · ") || "—");
      void invoke("update_tray_quota_summary", { label }).catch(() => {});
    };
    update();
    const timer = setInterval(update, 60_000);
    return () => clearInterval(timer);
  }, [dock.agents, tr]);
  const [createParent, setCreateParent] = useState<string | null>(null);
  const [guide, setGuide] = useState(() => newAccount || showWelcome());
  const [discovery, setDiscovery] = useState<DiscoveryReport | null>(null);
  const [discoveryFailed, setDiscoveryFailed] = useState(false);
  const [snapshot, setSnapshot] = useState<VaultSnapshot | null>(null),
    [loadError, setLoadError] = useState("");
  const [navigation, dispatch] = useReducer(navigate, initialNavigation);
  const { view, topicId, focusNote, memoryTab } = navigation.current;
  const settingsTab = navigation.current.settingsTab;
  useEffect(() => {
    if (settingsTab) setLastSettingsTab(settingsTab);
  }, [settingsTab]);
  const openSettings = useCallback(
    (tab: SettingsTab = lastSettingsTab) => {
      dispatch({
        type: "visit",
        at: { ...home, view: "settings", settingsTab: tab },
      });
      setDrawer(false);
    },
    [lastSettingsTab],
  );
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
  const [media] = useState(() => matchMedia("(width < 1020px)"));
  const [narrow, setNarrow] = useState(media.matches);
  useEffect(() => {
    const resize = () => {
      setNarrow(media.matches);
      setDrawer(false);
    };
    media.addEventListener("change", resize);
    return () => media.removeEventListener("change", resize);
  }, [media]);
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
  const [capture, setCapture] = useState(false);
  const openCapture = useCallback(() => {
    setDrawer(false);
    setSearch(false);
    setCapture(true);
  }, []);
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
  const [harvestRequest, setHarvestRequest] = useState(0);
  const journeyFlags = useJourneyFlags();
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
    void refreshDiscovery().catch((e) => {
      setDiscoveryFailed(true);
      report(errorMessage(e));
    });
  }, [refreshDiscovery, report]);
  const reload = useCallback(async () => {
    const revision = ++generation.current;
    const latest = await backend.snapshot();
    if (revision === generation.current) {
      setCacheScope(latest.vault_path);
      setSnapshot(latest);
      dispatch({ type: "refresh", topics: latest.topics });
      setLoadError("");
    }
  }, []);
  useVaultBackup(snapshot?.topics, reload);
  const linked = useLinkedRepos(reload);
  const [syncRefreshError, setSyncRefreshError] = useState(false);
  const [lastSyncedAt, setLastSyncedAt] = useState<Date | null>(null);
  const refreshRevision = useRef(0);
  const refreshLinked = linked.refresh;
  const refreshAfterSync = useCallback(async (synced: boolean) => {
    const revision = ++refreshRevision.current;
    if (synced) setLastSyncedAt(new Date());
    setCalendarRevision((n) => n + 1);
    const results = await Promise.allSettled([
      reload(),
      refreshLinked(),
      refreshSession(true),
    ]);
    if (revision !== refreshRevision.current) return false;
    const failed = results.some((result) => result.status === "rejected");
    setSyncRefreshError(failed);
    return !failed;
  }, [reload, refreshLinked, refreshSession]);

  useEffect(() => {
    const onCloudSynced = () => void refreshAfterSync(true);
    window.addEventListener("bandito-cloud-synced", onCloudSynced);
    return () => window.removeEventListener("bandito-cloud-synced", onCloudSynced);
  }, [refreshAfterSync]);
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
  const loginSync = useRef<Promise<boolean> | null>(null);
  useEffect(() => {
    if (!justLoggedIn) return;
    let cancelled = false;
    // Reuse the same sync if React replays the effect. Never refresh a signed-out account.
    loginSync.current ??= backend.cloudSyncNow().then(
      () => true,
      () => false,
    );
    void loginSync.current.then(async (synced) => {
      if (cancelled) return;
      await refreshAfterSync(synced);
      if (!cancelled) onAutoSyncDone();
    });
    return () => {
      cancelled = true;
    };
  }, [justLoggedIn, refreshAfterSync, onAutoSyncDone]);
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
  const workspace = useRef<HTMLDivElement>(null);
  const swipeIndicator = useRef<HTMLDivElement>(null);
  const slideFrom = useRef(0);
  useLayoutEffect(() => {
    const offset = slideFrom.current;
    slideFrom.current = 0;
    if (
      !offset ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    )
      return;
    const animations = Array.from(workspace.current?.children ?? [])
      .filter((child) => !child.matches("header, [hidden], dialog"))
      .map((child) =>
        child.animate(
          [
            { transform: `translateX(${offset}px)`, opacity: 0.7 },
            { transform: "translateX(0)", opacity: 1 },
          ],
          { duration: 160, easing: "cubic-bezier(.32,.72,0,1)" },
        ),
      );
    return () => animations.forEach((animation) => animation.cancel());
  }, [navigation.current]);
  const move = useCallback(
    (forward: boolean) => {
      if (forward ? !canForward : !canBack) return false;
      slideFrom.current = forward ? 14 : -14;
      dispatch({ type: forward ? "forward" : "back" });
      setDrawer(false);
      return true;
    },
    [canBack, canForward],
  );
  const swipeMove = useRef({ move, canBack, canForward });
  useLayoutEffect(() => {
    swipeMove.current = { move, canBack, canForward };
  }, [move, canBack, canForward]);
  useEffect(
    () =>
      listenForHistorySwipe(
        (forward) => {
          if (!swipeMove.current.move(forward)) return false;
          playSound("nav");
          return true;
        },
        (forward, progress) => {
          const indicator = swipeIndicator.current;
          if (!indicator) return;
          if (
            progress &&
            (forward ? swipeMove.current.canForward : swipeMove.current.canBack)
          ) {
            indicator.dataset.edge = forward ? "right" : "left";
            indicator.style.setProperty("--progress", String(progress));
          } else {
            indicator.style.setProperty("--progress", "0");
          }
        },
      ),
    [],
  );
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || guide) return;
      if (event.key === "Escape") setDrawer(false);
      if (event.altKey && event.code === "Space" && !event.shiftKey && !event.ctrlKey && !event.metaKey) {
        event.preventDefault();
        if (event.repeat || capture) return;
        if (isDesktop) void invoke("quick_capture").catch(openCapture);
        else openCapture();
        return;
      }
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
        openSettings();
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
          /^[1-8]$/.test(event.key) && sections[Number(event.key) - 1];
        if (!section) return;
        go(section.id);
      }
      event.preventDefault();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [
    guide,
    capture,
    openCapture,
    search,
    snapshot,
    current,
    view,
    move,
    go,
    openSettings,
    toggleSidebar,
  ]);
  const providers = (
    [
      ["codex", "Codex (ChatGPT)", "codex", "chatgpt"],
      ["claude", "Claude", "claude-code", "claude"],
      ["antigravity", "Antigravity (agy)", "antigravity", "antigravity"],
      ["gemini", "Gemini", "gemini", "gemini"],
      ["local", tr("Локальный поиск", "Local search"), "", "local"],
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
      connection: scopes,
      allowedTopics: topics
        .filter((t) => canReadTopic(scopes, t))
        .map((t) => t.id)
        .sort(),
    };
  });
  const harvestProviders = providers.map((p) => ({
    ...p,
    id: (p.id === "antigravity" ? "gemini" : p.id) as
      | "codex"
      | "claude"
      | "gemini"
      | "local",
  }));
  useAutoHarvest(!!snapshot, harvestProviders, reload);
  const provider =
    providers.find((p) => p.id === providerId && p.available) ??
    providers.find((p) => p.connected) ??
    providers.find((p) => p.id === "local")!;
  const assistantChanged = (id: ChatProvider, connected: boolean) => {
    if (connected) setProviderId(id);
    else if (provider.id === id) setProviderId("");
  };
  function updateAssistant(patch: Partial<AiConnection>) {
    return act(async () => {
      const { settings, topics } = await backend.snapshot();
      const entry = settings.ai_connections.find(
        (ai) => ai.id === provider.settingsId,
      );
      const updated: AiConnection = {
        name: provider.name,
        icon: "",
        color: "",
        description: "",
        enabled: false,
        allow_all_public: entry ? !!entry.allow_all_public : true,
        allowed_topics: [],
        ...entry,
        id: provider.settingsId,
        ...patch,
      };
      // Enabling chat must not promote a disabled connection's historical private grants.
      if (patch.enabled && entry && !entry.enabled && !entry.allow_all_public) {
        updated.allowed_topics = topics
          .filter((topic) => canReadTopic(entry, topic))
          .map((topic) => topic.id);
      }
      await backend.saveSettings({
        ...settings,
        ai_connections: entry
          ? settings.ai_connections.map((ai) =>
              ai.id === entry.id ? updated : ai,
            )
          : [...settings.ai_connections, updated],
      });
    });
  }
  async function askMemory(
    question: string,
    topicId?: string,
  ): Promise<MemoryAnswer> {
    if (provider.id !== "local" && !provider.connection?.enabled) {
      if (!(await updateAssistant({ enabled: true })))
        throw new Error(
          tr(
            "Не удалось включить помощника. Проверьте его доступ в разделе «Связи».",
            "Couldn't enable the assistant. Check its access in Connections.",
          ),
        );
    }
    return backend.askAiMemory({
      provider: provider.id,
      question,
      topicId,
      displayName: session.display_name,
    });
  }
  const title = sectionTitle(view, locale);
  useEffect(() => {
    document.title = title + " · " + APP_NAME;
  }, [title]);
  const navigateTour = useCallback(
    (section: "links" | "memory" | "protection", showTopics = false) => {
      const at =
        section === "protection"
          ? {
              ...home,
              view: "settings" as const,
              settingsTab: "storage" as const,
            }
          : { ...home, view: section };
      dispatch({ type: "visit", at });
      if (showTopics && !narrow) setSidebarCollapsed(false);
      setDrawer(showTopics && narrow);
    },
    [narrow],
  );
  const accountLock = useRef(false);
  const [accountBusy, setAccountBusy] = useState(false);
  async function changeAccount(work: () => Promise<void>) {
    if (accountLock.current)
      throw new Error(
        tr(
          "Дождитесь завершения операции с аккаунтом.",
          "Wait for the current account operation to finish.",
        ),
      );
    accountLock.current = true;
    setAccountBusy(true);
    try {
      await work();
    } finally {
      accountLock.current = false;
      setAccountBusy(false);
    }
  }
  function saveAvatar(dataUrl: string | null) {
    return act(async () => {
      const { settings } = await backend.snapshot();
      await backend.saveSettings({ ...settings, avatar_data_url: dataUrl });
    });
  }
  async function syncAccount(notify = false) {
    const result = await backend.cloudSyncNow().catch(async (cause) => {
      await refreshAfterSync(false);
      throw cause;
    });
    const refreshed = await refreshAfterSync(true);
    if (notify && refreshed) {
      const label = isDesktop
        ? tr("Память синхронизирована", "Memory synced")
        : tr(
            "Демо-копия обновлена в этом окне",
            "Demo copy updated in this window",
          );
      report(
        tr(
          `${label}. Версия ${result.version}.`,
          `${label}. Version ${result.version}.`,
        ),
      );
    }
  }
  const syncing = useRef(false);
  const syncNow = async () => {
    if (syncing.current || justLoggedIn) return;
    syncing.current = true;
    try {
      await syncAccount(true);
    } catch (cause) {
      report(errorMessage(cause));
    } finally {
      syncing.current = false;
    }
  };
  const traySync = useEffectEvent(() => void syncNow());
  useEffect(() => {
    if (!isDesktop) return;
    const listeners = [
      listen("bandito:quick-capture", openCapture, { target: "main" }),
      listen("bandito:tray-sync", () => traySync(), { target: "main" }),
    ];
    for (const listener of listeners) void listener.catch(() => {});
    return () => {
      for (const listener of listeners) void listener.then((off) => off()).catch(() => {});
    };
  }, [openCapture]);
  const vaultLoading = (
    <div className="page">
      <h2>{loadError || tr("Открываем память…", "Opening memory…")}</h2>
      {loadError && (
        <button
          onClick={() => reload().catch((e) => setLoadError(errorMessage(e)))}
        >
          {tr("Повторить", "Retry")}
        </button>
      )}
    </div>
  );
  return (
    <main
      className={
        "shell" +
        (isDesktop && platform.isMac ? " native" : "") +
        (sidebarCollapsed ? " sidebar-collapsed" : "") +
        (view === "passwords" ? " passwords-shell" : "")
      }
    >
      {isDesktop && platform.isMac && <div className="mac-title" data-tauri-drag-region />}
      <nav aria-label={tr("Разделы", "Sections")} className="rail">
        <button
          type="button"
          className="brand-mark"
          data-tooltip={tr("На главную", "Home")}
          aria-label={tr(`${APP_NAME} — на главную`, `${APP_NAME} — Home`)}
          onClick={() => go("memory")}
        >
          <Mark size={31} />
        </button>
        <div className="rail-links">
          {sections.map((s) => {
            const label = sectionTitle(s.id, locale);
            return (
              <button
                className={"rail-link" + (s.id === view ? " selected" : "")}
                data-tooltip={label}
                aria-label={label}
                aria-current={s.id === view ? "page" : undefined}
                key={s.id}
                onClick={() => go(s.id)}
              >
                <s.icon size={21} strokeWidth={1.65} />
              </button>
            );
          })}
        </div>
        <div className="rail-end">
          <UsageDock
            {...dock}
            antigravityConnected={providers.some(
              (p) => p.id === "antigravity" && p.connected,
            )}
            connected={Array.from(
              new Set(
                providers.flatMap((p) => {
                  if (!p.connected || p.id === "local") return [];
                  return [p.id === "antigravity" ? "gemini" : p.id];
                }),
              ),
            )}
            onOpen={(id) => go("usage", id)}
          />
          <button
            className="rail-link"
            aria-label={tr("Гид", "Guide")}
            data-tooltip={tr("Гид", "Guide")}
            onClick={() => setGuide(true)}
          >
            <Compass size={19} />
          </button>
          <button
            type="button"
            className={"rail-link" + (view === "settings" ? " selected" : "")}
            aria-current={view === "settings" ? "page" : undefined}
            aria-label={tr("Настройки", "Settings")}
            data-tooltip={tr("Настройки", "Settings")}
            onClick={() => openSettings()}
          >
            <Settings size={20} strokeWidth={1.65} />
          </button>
          <button
            type="button"
            className="rail-link"
            aria-label={tr("Быстрый поиск", "Quick search")}
            data-tooltip={tr("Быстрый поиск", "Quick search")}
            onClick={() => setSearch(true)}
          >
            <Command size={18} />
          </button>
        </div>
      </nav>
      {drawer && (
        <button
          aria-label={tr("Скрыть список тем", "Hide topics sidebar")}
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
          <small>{tr("личная память", "personal memory")}</small>
        </div>
        <div className="sidebar-main">
          <button className="search-trigger" onClick={() => setSearch(true)}>
            <Glass size={15} />
            <span>{tr("Быстрый поиск", "Quick search")}</span>
            <kbd>{platform.isMac ? "⌘ K" : "Ctrl+K"}</kbd>
          </button>
          <button
            className={"overview" + (view === "memory" ? " current" : "")}
            onClick={() => go("memory")}
          >
            <Layers3 size={17} />
            {tr("Вся память", "All Memory")}
            <ChevronRight size={14} />
          </button>
          <div className="sidebar-label">
            {tr("Мои темы", "My Topics")}
            <span>{topics.length}</span>
            <IconButton
              data-tour="add-topic"
              label={tr("Создать тему", "Create topic")}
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
              onPrivacyChanged={reload}
            />
          )}
        </div>
        <UpdateBanner />
        <AccountButton
          session={session}
          avatarUrl={snapshot?.settings.avatar_data_url ?? null}
          onOpen={() => openSettings("profile")}
        />
      </aside>
      <div ref={workspace} className="workspace">
        <header className="topbar" data-tauri-drag-region>
          <div className="crumb">
            <button
              type="button"
              className="icon-button"
              aria-controls="topics-sidebar"
              aria-expanded={narrow ? drawer : !sidebarCollapsed}
              aria-label={
                (narrow ? drawer : !sidebarCollapsed)
                  ? tr("Свернуть список тем", "Collapse topics sidebar")
                  : tr("Открыть список тем", "Open topics sidebar")
              }
              title={tr(
                `Показать или скрыть темы (${formatShortcut("\\", platform)})`,
                `Toggle topics sidebar (${formatShortcut("\\", platform)})`,
              )}
              onClick={toggleSidebar}
            >
              <PanelLeft size={16} />
            </button>
            <div className="history-buttons">
              <IconButton
                label={tr(
                  `Назад (${formatShortcut("[", platform)})`,
                  `Back (${formatShortcut("[", platform)})`,
                )}
                disabled={!canBack}
                onClick={() => move(false)}
              >
                <ChevronLeft size={17} />
              </IconButton>
              <IconButton
                label={tr(
                  `Вперёд (${formatShortcut("]", platform)})`,
                  `Forward (${formatShortcut("]", platform)})`,
                )}
                disabled={!canForward}
                onClick={() => move(true)}
              >
                <ChevronRight size={17} />
              </IconButton>
            </div>
            <button
              className="space-home"
              title={tr("Пространство — на главную", "Workspace — Home")}
              onClick={() => go("memory")}
            >
              {tr("Пространство", "Workspace")}
            </button>
            <span className="slash">/</span>
            <strong>{title}</strong>
          </div>
          {view === "memory" && (
            <AssistantPicker
              providers={providers}
              provider={provider}
              choose={setProviderId}
              save={updateAssistant}
              busy={busy || !snapshot}
            />
          )}
        </header>
        <Suspense
          fallback={
            <div className="page view-skeleton" role="status" aria-label={tr("Загрузка…", "Loading…")}>
              <span /><span /><span />
            </div>
          }
        >
          {view === "usage" && (
            <UsageView
              initialAgent={initialUsageAgent}
              onAgentChange={setInitialUsageAgent}
              dockAgents={dock.agents}
              onQuotaSnapshot={dock.receive}
            />
          )}
          {view === "passwords" && (
            <PasswordsView covered={search || capture || guide} />
          )}
          {view === "settings" && (
            <SettingsView
              key={document.documentElement.dataset.theme}
              tab={settingsTab ?? "appearance"}
              openTab={openSettings}
              collapsed={sidebarCollapsed}
              setCollapsed={setSidebarCollapsed}
              assistants={providers}
              activeAssistant={provider.name}
              openLinks={() => go("links")}
              discoveryStatus={
                discovery ? "ready" : discoveryFailed ? "error" : "loading"
              }
              profile={
                <ProfileSettings
                  session={session}
                  avatarUrl={snapshot?.settings.avatar_data_url}
                  onAvatarChange={saveAvatar}
                  busy={accountBusy}
                  changeAccount={changeAccount}
                  cloudSync={syncAccount}
                  logout={async () => updateSession(await backend.cloudLogout())}
                />
              }
              storage={
                snapshot ? (
                  <Protection
                    account={{
                      session,
                      busy: accountBusy,
                      sync: () => changeAccount(() => syncAccount(true)),
                    }}
                    refreshDiscovery={refreshDiscovery}
                    discovery={discovery}
                    reload={reload}
                    settings={snapshot.settings}
                    save={save}
                    busy={busy}
                    report={report}
                    vaultPath={snapshot.vault_path}
                    brainReady={brainFolders.every(([id]) =>
                      snapshot.topics.some((topic) => topic.id === id),
                    )}
                    applyBrain={() => act(backend.applyBrainStructure)}
                  />
                ) : (
                  vaultLoading
                )
              }
            />
          )}
          {!snapshot &&
            view !== "usage" &&
            view !== "passwords" &&
            view !== "settings" &&
            vaultLoading}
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
                  githubRepo={linked.repos[0]?.slug}
                  openGithub={() =>
                    openGithub(linked.repos.length ? "manage" : "connect")
                  }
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
                  openHarvestRequest={harvestRequest}
                  journeyCard={
                    !journeyFlags.dismissed ? (
                      <SetupJourneyCard
                        compact
                        summary={computeJourney({
                          discovery,
                          topics,
                          settings: snapshot?.settings ?? null,
                          session,
                          flags: journeyFlags,
                        })}
                        actions={{
                          onConnectAi: () => go("links"),
                          onHarvestMemory: () => {
                            go("memory");
                            setHarvestRequest((v) => v + 1);
                          },
                          onAskFirstQuestion: (question) => {
                            if (question) setPrep({ question });
                            changeTab("chat");
                            go("memory");
                          },
                          onConnectWorkspace: () => go("mail"),
                          onEnableBackup: () => openSettings("storage"),
                        }}
                      />
                    ) : undefined
                  }
                />
              </div>
              {view === "tasks" && (
                <TasksView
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
                      throw new Error(
                        tr(
                          "Создайте тему для сохранения писем.",
                          "Create a topic to save emails.",
                        ),
                      );
                    await backend.createNote(
                      target.id,
                      message.subject || tr("Письмо без темы", "Untitled email"),
                      body,
                      "Gmail",
                    );
                    report(
                      tr(
                        `Письмо сохранено в теме «${target.title}».`,
                        `Email saved to "${target.title}".`,
                      ),
                    );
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
            </>
          )}
        </Suspense>
      </div>
      <div
        ref={swipeIndicator}
        className="history-swipe-indicator"
        data-edge="left"
        aria-hidden="true"
      >
        <ChevronLeft size={19} />
      </div>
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
          journeySummary={computeJourney({
            discovery,
            topics,
            settings: snapshot?.settings ?? null,
            session,
            flags: journeyFlags,
          })}
          journeyActions={{
            onConnectAi: () => go("links"),
            onHarvestMemory: () => {
              go("memory");
              setHarvestRequest((v) => v + 1);
            },
            onAskFirstQuestion: (question) => {
              if (question) setPrep({ question });
              changeTab("chat");
              go("memory");
            },
            onConnectWorkspace: () => go("mail"),
            onEnableBackup: () => openSettings("storage"),
          }}
        />
      )}
      {capture && snapshot && (
        <QuickCaptureModal
          topics={topics}
          initial={current?.id}
          close={() => setCapture(false)}
          ask={(question) => {
            setCapture(false);
            setPrep({ question });
            changeTab("chat");
          }}
          saved={(message) => {
            setCapture(false);
            report(message);
            void reload().catch((cause) => report(errorMessage(cause)));
          }}
        />
      )}
      {search && (
        <Search
          command={(id) => {
            switch (id) {
              case "note":
                if (current) {
                  openTopic(current.id);
                  setNewNote(current.id);
                } else setCreateParent("");
                break;
              case "capture": openCapture(); break;
              case "sync": void syncNow(); break;
              case "theme":
                setTheme(document.documentElement.dataset.theme === "light" ? "dark" : "light");
                break;
              case "settings": openSettings(); break;
              default: go(id);
            }
          }}
          topics={topics}
          open={openTopic}
          close={() => setSearch(false)}
        />
      )}
      {syncRefreshError && !notice && (
        <div role="status" className="toast sync-refresh">
          <span>
            {lastSyncedAt && (
              <time dateTime={lastSyncedAt.toISOString()}>
                {tr("Синхронизация", "Last sync")} {lastSyncedAt.toLocaleTimeString(locale)}
              </time>
            )}
            {tr("Часть данных не обновилась", "Some data couldn't be refreshed")}
          </span>
          <button className="pill" onClick={() => void refreshAfterSync(false)}>
            {tr("Повторить", "Retry")}
          </button>
          <IconButton label={tr("Скрыть", "Dismiss")} onClick={() => setSyncRefreshError(false)}>
            <X size={15} />
          </IconButton>
        </div>
      )}
      {notice && (
        <div role="status" className="toast">
          {notice}
          <IconButton
            label={tr("Скрыть сообщение", "Dismiss message")}
            onClick={() => setNotice("")}
          >
            <X size={13} />
          </IconButton>
        </div>
      )}
    </main>
  );
}
