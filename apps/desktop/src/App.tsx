import { useCallback, useEffect, useRef, useState } from "react";
import {
  Asterisk,
  BookOpen,
  ChevronRight,
  Command,
  Compass,
  Cpu,
  Layers3,
  LockKeyhole,
  Menu,
  PanelLeft,
  Plus,
  Search as Glass,
  ShieldCheck,
  Workflow,
  X,
} from "lucide-react";
import { APP_NAME } from "./config/brand";
import { backend, isDesktop } from "./lib/backend";
import { AccountButton, AuthScreen } from "./components/AuthScreen";
import { Guide, showWelcome } from "./components/Guide";
import type {
  CloudSessionStatus,
  DiscoveryReport,
  VaultSettings,
  VaultSnapshot,
} from "./lib/model";
import { CreateTopic } from "./components/CreateTopic";
import { Memory } from "./components/Memory";
import { Connections } from "./components/Connections";
import { Protection } from "./components/Protection";
import { Search } from "./components/Search";
import { SelectDropdown } from "./components/SelectDropdown";
import { TopicView } from "./components/TopicView";
import { errorMessage, IconButton, Mark, TopicIcon } from "./components/shared";
const sections = [
  { id: "memory", title: "Память", icon: Layers3 },
  { id: "topics", title: "Темы", icon: BookOpen },
  { id: "links", title: "Связи", icon: Workflow },
  { id: "protection", title: "Защита", icon: ShieldCheck },
] as const;
type Section = (typeof sections)[number]["id"];
export default function App() {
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
  const [creatingTopic, setCreatingTopic] = useState(false);
  const [guide, setGuide] = useState(() => newAccount || showWelcome());
  const [discovery, setDiscovery] = useState<DiscoveryReport | null>(null);
  const [snapshot, setSnapshot] = useState<VaultSnapshot | null>(null),
    [loadError, setLoadError] = useState("");
  const [view, setView] = useState<Section>("memory"),
    [topicId, setTopicId] = useState(""),
    [focusNote, setFocusNote] = useState("");
  const [search, setSearch] = useState(false),
    [drawer, setDrawer] = useState(false),
    [providerId, setProviderId] = useState("");
  const [busy, setBusy] = useState(false),
    [notice, setNotice] = useState("");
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
    if (view === "links" || view === "protection")
      void refreshDiscovery().catch((e) => report(errorMessage(e)));
  }, [view, refreshDiscovery, report]);
  const reload = useCallback(async () => {
    const revision = ++generation.current;
    const latest = await backend.snapshot();
    if (revision === generation.current) {
      setSnapshot(latest);
      setLoadError("");
    }
  }, []);
  useEffect(() => {
    void reload().catch((e) => setLoadError(errorMessage(e)));
    return () => {
      if (toastTimer.current) clearTimeout(toastTimer.current);
    };
  }, [reload]);
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (guide || (document.querySelector("dialog[open]") && !search)) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSearch((value) => !value);
        setDrawer(false);
      }
      if (e.key === "Escape") setDrawer(false);
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [guide, search]);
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
  const current = topics.find((t) => t.id === topicId) || topics[0];
  const openTopic = (id: string, note = "") => {
    setTopicId(id);
    setFocusNote(note);
    setView("topics");
    setDrawer(false);
    void backend
      .markRead(id)
      .then(reload)
      .catch((e) => report(errorMessage(e)));
  };
  const go = (section: Section) => {
    if (section === "topics" && current) openTopic(current.id);
    else {
      setView(section);
      setDrawer(false);
    }
  };
  const providerList =
    snapshot?.settings.ai_connections.filter((a) =>
      ["claude", "chatgpt", "gemini", "local"].includes(a.id),
    ) || [];
  const provider =
    providerList.find((a) => a.enabled && a.id === providerId) ||
    providerList.find((a) => a.enabled);
  const active = sections.find((s) => s.id === view)!;
  useEffect(() => {
    document.title = active.title + " · " + APP_NAME;
  }, [active]);
  const navigateTour = useCallback(
    (section: "links" | "memory" | "protection", showTopics = false) => {
      setView(section);
      setDrawer(showTopics);
    },
    [],
  );
  function openAccount() {
    go("protection");
    requestAnimationFrame(() =>
      document.getElementById("cloud-account")?.focus(),
    );
  }
  return (
    <main className={"shell" + (isDesktop ? " native" : "")}>
      {isDesktop && <div className="mac-title" data-tauri-drag-region />}
      <nav aria-label="Разделы" className="rail">
        <div className="brand-mark" title={APP_NAME}>
          <Mark size={31} />
        </div>
        <div className="rail-links">
          {sections.map((s) => (
            <button
              className={"rail-link" + (s.id === view ? " selected" : "")}
              aria-current={s.id === view ? "page" : undefined}
              key={s.id}
              onClick={() => go(s.id)}
            >
              <s.icon size={21} strokeWidth={1.65} />
              <span>{s.title}</span>
            </button>
          ))}
        </div>
        <div className="rail-end">
          <button className="rail-link" onClick={() => setGuide(true)}>
            <Compass size={19} />
            <span>Гид</span>
          </button>
          <IconButton label="Быстрый поиск" onClick={() => setSearch(true)}>
            <Command size={18} />
          </IconButton>
        </div>
      </nav>
      {drawer && (
        <button
          aria-label="Скрыть список тем"
          className="scrim"
          onClick={() => setDrawer(false)}
        />
      )}
      <aside className={"sidebar" + (drawer ? " open" : "")}>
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
              onClick={() => setCreatingTopic(true)}
            >
              <Plus size={15} />
            </IconButton>
          </div>
          {[...new Set(topics.map((t) => t.group))].map((group) => (
            <div key={group} className="topic-group">
              <h3>{group}</h3>
              {topics
                .filter((t) => t.group === group)
                .map((t) => (
                  <button
                    key={t.id}
                    className={
                      "topic-link" +
                      (current?.id === t.id && view === "topics"
                        ? " current"
                        : "")
                    }
                    onClick={() => openTopic(t.id)}
                  >
                    <TopicIcon topic={t} />
                    <span>{t.title}</span>
                    {t.unread > 0 ? (
                      <i>{t.unread}</i>
                    ) : t.private_by_default ? (
                      <LockKeyhole size={12} />
                    ) : null}
                  </button>
                ))}
            </div>
          ))}
        </div>
        <AccountButton session={session} onClick={openAccount} />
      </aside>
      <div className="workspace">
        <header className="topbar" data-tauri-drag-region>
          <button
            className="mobile-topics icon-button"
            aria-label="Открыть список тем"
            onClick={() => setDrawer(true)}
          >
            <Menu size={18} />
          </button>
          <div className="crumb">
            <PanelLeft size={15} />
            <span>Пространство</span>
            <span className="slash">/</span>
            <strong>{active.title}</strong>
          </div>
          {view === "memory" && (
            <SelectDropdown
              label="Выбрать помощника"
              className="ai-select"
              value={provider?.id || "self"}
              onChange={setProviderId}
              options={[
                ...(!providerList.some((a) => a.enabled)
                  ? [
                      {
                        value: "self",
                        label: "Локально",
                        icon: <Cpu size={15} />,
                      },
                    ]
                  : []),
                ...providerList.map((a) => ({
                  value: a.id,
                  label:
                    (a.id === "local" ? "Локально" : a.name) +
                    (a.enabled ? "" : " · выключено"),
                  icon:
                    a.id === "claude" ? (
                      <Asterisk size={16} />
                    ) : (
                      <Cpu size={15} />
                    ),
                  disabled: !a.enabled,
                })),
              ]}
            />
          )}
        </header>
        {!snapshot ? (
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
        ) : (
          <>
            <div className="memory-slot" hidden={view !== "memory"}>
              <Memory
                topics={topics}
                showConnections={() => go("links")}
                showGuide={() => setGuide(true)}
                clearSamples={() => act(backend.clearSampleData)}
                vaultBusy={busy}
                provider={provider}
                open={openTopic}
                reload={reload}
                report={report}
                showSearch={() => setSearch(true)}
              />
            </div>
            {view === "topics" && (
              <TopicView
                key={current?.id}
                topic={current}
                onDeleted={() => go("memory")}
                focusNote={focusNote}
                act={act}
                busy={busy}
              />
            )}
            {view === "links" && (
              <Connections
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
      {creatingTopic && (
        <CreateTopic
          act={act}
          busy={busy}
          close={() => setCreatingTopic(false)}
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
