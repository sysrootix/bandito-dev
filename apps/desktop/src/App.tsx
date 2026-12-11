import { useCallback, useEffect, useRef, useState } from "react";
import {
  Asterisk,
  BookOpen,
  ChevronDown,
  ChevronRight,
  Command,
  Compass,
  Cpu,
  HardDrive,
  Layers3,
  LockKeyhole,
  Menu,
  PanelLeft,
  Search as Glass,
  ShieldCheck,
  Workflow,
  X,
} from "lucide-react";
import { APP_NAME } from "./config/brand";
import { backend, isDesktop } from "./lib/backend";
import { Guide, showWelcome } from "./components/Guide";
import type {
  DiscoveryReport,
  VaultSettings,
  VaultSnapshot,
} from "./lib/model";
import { Memory } from "./components/Memory";
import { Connections } from "./components/Connections";
import { Protection } from "./components/Protection";
import { Search } from "./components/Search";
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
  const [guide, setGuide] = useState(showWelcome);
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
      if (guide) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSearch((value) => !value);
        setDrawer(false);
      }
      if (e.key === "Escape") setDrawer(false);
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [guide]);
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
        <button className="vault-foot" onClick={() => go("protection")}>
          <span className="disk">
            <HardDrive size={17} />
          </span>
          <span>
            <strong>{isDesktop ? "На этом Mac" : "Демо-пространство"}</strong>
            <small>
              {isDesktop ? "Локальное хранилище" : "Пример личной памяти"}
            </small>
          </span>
          <ChevronRight size={14} />
        </button>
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
            <label className="ai-select">
              {provider?.id === "claude" ? (
                <Asterisk size={16} />
              ) : (
                <Cpu size={15} />
              )}
              <select
                aria-label="Выбрать помощника"
                value={provider?.id || "self"}
                onChange={(e) => setProviderId(e.target.value)}
              >
                {!providerList.some((a) => a.enabled) && (
                  <option value="self">Локально</option>
                )}
                {providerList.map((a) => (
                  <option key={a.id} value={a.id} disabled={!a.enabled}>
                    {a.id === "local" ? "Локально" : a.name}
                    {a.enabled ? "" : " · выключено"}
                  </option>
                ))}
              </select>
              <ChevronDown size={12} />
            </label>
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
      {guide && <Guide close={() => setGuide(false)} navigate={go} />}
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
