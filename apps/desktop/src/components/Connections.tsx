import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import {
  ArrowRight,
  ChevronDown,
  FolderTree,
  LoaderCircle,
  Plus,
  RefreshCw,
  SlidersHorizontal,
} from "lucide-react";
import { BrandIcon, type BrandId } from "./BrandIcons";
import { backend } from "../lib/backend";
import type { GoogleAccount } from "../lib/mail";
import { brainFolders } from "../lib/model";
import type {
  AiConnection,
  ChatProvider,
  DiscoveryReport,
  DiscoveredTool,
  Topic,
  TreeImportReport,
  VaultSettings,
} from "../lib/model";
import { RaccoonProgress } from "./RaccoonProgress";
import { RepoStatus } from "./GitHubRepoModal";
import type { LinkedRepoController } from "../lib/useLinkedRepos";
import { errorMessage, Modal, Toggle } from "./shared";
import "./connections.css";

export type SettingsProps = {
  settings: VaultSettings;
  save: (s: VaultSettings) => Promise<boolean>;
  busy: boolean;
};

type Assistant = Exclude<ChatProvider, "local">;
interface Provider {
  id: BrandId;
  settingsId: string;
  name: string;
  description: string;
  assistant?: Assistant;
}

const providers: Provider[] = [
  {
    id: "codex",
    settingsId: "chatgpt",
    name: "Codex (ChatGPT)",
    description: "Помощник OpenAI",
    assistant: "codex",
  },
  {
    id: "claude-code",
    settingsId: "claude",
    name: "Claude",
    description: "Помощник Anthropic",
    assistant: "claude",
  },
  {
    id: "gemini",
    settingsId: "gemini",
    name: "Gemini",
    description: "Помощник Google",
    assistant: "gemini",
  },
  {
    id: "cursor",
    settingsId: "code",
    name: "Cursor",
    description: "Темы памяти в редакторе кода",
  },
  {
    id: "ollama",
    settingsId: "local",
    name: "Ollama",
    description: "Локальные модели на вашем Mac",
  },
];

const plurals = new Intl.PluralRules("ru");
function count(n: number, one: string, few: string, many: string) {
  const form = plurals.select(n);
  return n + " " + (form === "one" ? one : form === "few" ? few : many);
}

function Glyph({ id }: { id: BrandId }) {
  return (
    <span className="links-glyph">
      <BrandIcon id={id} size={26} />
    </span>
  );
}

function Status({
  children,
  state = "",
}: {
  children: ReactNode;
  state?: string;
}) {
  return <span className={"links-status " + state}>{children}</span>;
}

function detection(tool?: DiscoveredTool) {
  if (!tool) return "Нет данных";
  if (tool.connected) return "Подключено";
  return tool.installed ? "Найдено на Mac" : "Не найдено";
}

type Run = (id: string, work: () => Promise<void>) => Promise<void>;

function ProviderCard({
  provider,
  tool,
  topics,
  settings,
  save,
  disabled,
  pending,
  run,
  refreshDiscovery,
  report,
  onAssistantChange,
}: Pick<SettingsProps, "settings" | "save"> & {
  provider: Provider;
  tool?: DiscoveredTool;
  topics: Topic[];
  disabled: boolean;
  pending: boolean;
  run: Run;
  refreshDiscovery: () => Promise<void>;
  report: (message: string) => void;
  onAssistantChange: (provider: Assistant, connected: boolean) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const [info, setInfo] = useState(false);
  const region = useId();
  const [draft, setDraft] = useState<string[] | null>(null);
  const prefs = settings.ai_connections.find(
    (ai) => ai.id === provider.settingsId,
  );
  const [manualDraft, setManualDraft] = useState<boolean | null>(null);
  const unsupported = provider.id === "ollama";
  const eligible = topics.filter((topic) => !topic.private_by_default);
  const savedManual = unsupported || (!!prefs && !prefs.allow_all_public);
  const manual = manualDraft ?? savedManual;
  const saved = eligible
    .filter((topic) => !savedManual || prefs?.allowed_topics.includes(topic.id))
    .map((topic) => topic.id);
  const selected = unsupported ? [] : (draft ?? saved);
  const chosenScope = manual ? selected : null;
  const savedScope = savedManual ? saved : null;
  const scopeLabel = manual
    ? count(selected.length, "тема", "темы", "тем")
    : "все открытые темы";
  const connected = !!tool?.connected;
  const ready =
    provider.assistant && (connected || (tool?.installed && prefs?.enabled));
  const persist = (enabled: boolean, allowed: string[] | null) => {
    const next: AiConnection = {
      id: provider.settingsId,
      name: provider.name,
      description: provider.description,
      icon: "",
      color: "",
      ...prefs,
      enabled,
      allow_all_public: allowed === null,
      allowed_topics: allowed ?? [],
    };
    return save({
      ...settings,
      ai_connections: prefs
        ? settings.ai_connections.map((ai) => (ai.id === prefs.id ? next : ai))
        : [...settings.ai_connections, next],
    });
  };

  const apply = (enable: boolean, allowed: string[] | null) =>
    run(provider.id, async () => {
      // Persist the matching chat scopes before editing the external client's access.
      if (!(await persist(enable, allowed))) return;
      try {
        if (enable) await backend.connectTool(provider.id, allowed);
        else await backend.disconnectTool(provider.id);
      } catch (error) {
        if (!(await save(settings))) {
          throw new Error(
            errorMessage(error) +
              " Не удалось восстановить предыдущие настройки доступа.",
          );
        }
        throw error;
      }
      setDraft(null);
      setManualDraft(null);
      setExpanded(false);
      if (provider.assistant) onAssistantChange(provider.assistant, enable);
      report(enable ? "Доступ настроен." : "Помощник отключён.");
      await refreshDiscovery();
    });

  const editScope = () => {
    if (connected) return apply(true, chosenScope);
    return run(provider.id, async () => {
      if (await persist(prefs?.enabled ?? false, chosenScope)) {
        setExpanded(false);
        setDraft(null);
        setManualDraft(null);
      }
    });
  };
  const dirty =
    manual !== savedManual ||
    (manual &&
      draft !== null &&
      (selected.length !== saved.length ||
        selected.some((id) => !saved.includes(id))));
  const possible = tool?.can_auto_connect || connected;
  return (
    <article className="links-card links-provider" data-brand={provider.id}>
      <div className="links-card-head">
        <Glyph id={provider.id} />
        <Status
          state={connected ? "connected" : tool?.installed ? "found" : ""}
        >
          {detection(tool)}
          {ready ? " · в чате" : ""}
        </Status>
      </div>
      <h3>{provider.name}</h3>
      <p className="links-description">{provider.description}</p>
      <div className="links-actions">
        {possible ? (
          <button
            className={"links-action" + (connected ? " secondary" : "")}
            disabled={disabled || (!connected && manual && !selected.length)}
            aria-label={
              (connected ? "Отключить " : "Подключить ") + provider.name
            }
            onClick={() =>
              apply(!connected, connected ? savedScope : chosenScope)
            }
          >
            {pending && <LoaderCircle size={13} className="links-spin" />}
            {connected ? "Отключить" : "Подключить"}
          </button>
        ) : (
          <button
            className="links-action secondary"
            onClick={() => setInfo(true)}
          >
            О подключении
          </button>
        )}
        <button
          className="links-scope-pill"
          aria-expanded={expanded}
          aria-controls={region}
          aria-label={provider.name + ". Доступ: " + scopeLabel}
          onClick={() => {
            setExpanded(!expanded);
            setDraft(null);
            setManualDraft(null);
          }}
          disabled={disabled}
        >
          Доступ: {scopeLabel}
          <ChevronDown size={12} />
        </button>
      </div>
      {expanded && unsupported && (
        <div className="links-scopes" id={region}>
          <p>У Ollama пока нет доступа к темам памяти.</p>
        </div>
      )}
      {expanded && !unsupported && (
        <div className="links-scopes" id={region}>
          <div className="links-scope-row">
            <span>Выбрать темы вручную</span>
            <Toggle
              label={"Выбрать темы вручную · " + provider.name}
              checked={manual}
              disabled={disabled}
              onChange={() => setManualDraft(!manual)}
            />
          </div>
          {!manual && (
            <p>Помощнику доступны все открытые темы, включая новые.</p>
          )}
          {manual &&
            eligible.map((topic) => (
              <div className="links-scope-row" key={topic.id}>
                <span>{topic.title}</span>
                <Toggle
                  label={provider.name + " · " + topic.title}
                  disabled={disabled}
                  checked={selected.includes(topic.id)}
                  onChange={() =>
                    setDraft(
                      selected.includes(topic.id)
                        ? selected.filter((id) => id !== topic.id)
                        : [...selected, topic.id],
                    )
                  }
                />
              </div>
            ))}
          {!eligible.length && (
            <small>Добавьте тему с доступом для нейросетей.</small>
          )}
          {manual && !!eligible.length && !selected.length && (
            <small>Для подключения нужна хотя бы одна тема.</small>
          )}
          {(dirty || (connected && provider.assistant && !prefs?.enabled)) && (
            <button
              className="links-action secondary"
              disabled={disabled || (connected && manual && !selected.length)}
              onClick={editScope}
            >
              Сохранить доступ
            </button>
          )}
        </div>
      )}
      {info && (
        <Modal title={provider.name} close={() => setInfo(false)}>
          <p>
            {unsupported
              ? "Автоматическое подключение Ollama к памяти пока недоступно."
              : !tool
                ? "Проверьте список приложений кнопкой обновления на экране связей."
                : "Установите приложение на Mac, затем обновите список связей."}
          </p>
        </Modal>
      )}
    </article>
  );
}

function SourceCard({
  brand,
  title,
  description,
  status,
  children,
}: {
  brand: BrandId;
  title: string;
  description: string;
  status?: ReactNode;
  children: ReactNode;
}) {
  return (
    <article className="links-card links-source" data-brand={brand}>
      <div className="links-card-head">
        <Glyph id={brand} />
        {status}
      </div>
      <h3>{title}</h3>
      <p className="links-description">{description}</p>
      <div className="links-source-body">{children}</div>
    </article>
  );
}

export function Connections({
  linked,
  openGithub,
  topics,
  settings,
  save,
  busy,
  discovery,
  refreshDiscovery,
  reload,
  report,
  configureCalendar,
  calendarRevision,
  openTopic,
  onAssistantChange,
}: SettingsProps & {
  linked: LinkedRepoController;
  openGithub: (mode: "connect" | "manage") => void;
  topics: Topic[];
  discovery: DiscoveryReport | null;
  refreshDiscovery: () => Promise<void>;
  reload: () => Promise<void>;
  report: (message: string) => void;
  configureCalendar: () => void;
  calendarRevision: number;
  openTopic: (id: string) => void;
  onAssistantChange: (provider: Assistant, connected: boolean) => void;
}) {
  const locked = useRef(false);
  const [pending, setPending] = useState("");
  const [treeResult, setTreeResult] = useState<TreeImportReport | null>(null);
  const showBrainPreset = brainFolders.some(
    ([id]) => !topics.some((topic) => topic.id === id),
  );
  const [granolaResult, setGranolaResult] = useState("");
  const [granolaError, setGranolaError] = useState("");
  const [customPath, setCustomPath] = useState<string | null>(null);
  const [notesResult, setNotesResult] = useState("");
  const [calendars, setCalendars] = useState<number | null>(null);
  const [googleAccounts, setGoogleAccounts] = useState<GoogleAccount[]>([]);
  const granola = discovery?.apps.find((app) => app.id === "granola");
  const notes = discovery?.apps.find((app) => app.id === "apple-notes");
  const disabled = busy || !!pending;
  useEffect(() => {
    let active = true;
    const refreshGoogle = () =>
      backend
        .listGoogleAccounts()
        .then((accounts) => {
          if (active) setGoogleAccounts(accounts);
        })
        .catch((e) => {
          if (active) report(errorMessage(e));
        });
    void refreshGoogle();
    window.addEventListener("google-accounts-changed", refreshGoogle);
    backend
      .listCalendarSources()
      .then((sources) => {
        if (active)
          setCalendars(sources.filter((source) => source.enabled).length);
      })
      .catch(() => {
        if (active) setCalendars(null);
      });
    return () => {
      active = false;
      window.removeEventListener("google-accounts-changed", refreshGoogle);
    };
  }, [calendarRevision, report]);

  const run: Run = async (id, work) => {
    if (busy || locked.current) return;
    locked.current = true;
    setPending(id);
    try {
      await work();
    } catch (error) {
      report(errorMessage(error));
    } finally {
      setPending("");
      locked.current = false;
    }
  };
  const importAppleNotes = () =>
    run("apple-notes", async () => {
      setNotesResult("");
      const { importedNotes, foldersCount, skippedLocked, skippedDuplicates } =
        await backend.importAppleNotes();
      const imported =
        plurals.select(importedNotes) === "one"
          ? "Импортирована"
          : "Импортировано";
      const details = [
        `${imported} ${count(importedNotes, "заметка", "заметки", "заметок")} из ${count(foldersCount, "папки", "папок", "папок")}.`,
        skippedDuplicates ? `Уже в памяти: ${skippedDuplicates}.` : "",
        skippedLocked ? `Под паролем: ${skippedLocked}.` : "",
      ];
      setNotesResult(details.filter(Boolean).join(" "));
      await reload();
    });
  const importMeetings = (path?: string) =>
    run("granola", async () => {
      setGranolaError("");
      setGranolaResult("");
      try {
        const imported = await backend.importGranola(path);
        const meetings = count(
          imported.imported_notes,
          "встреча",
          "встречи",
          "встреч",
        );
        const loaded =
          plurals.select(imported.imported_notes) === "one"
            ? "Загружена"
            : "Загружено";
        setGranolaResult(
          imported.imported_notes || imported.imported_tasks
            ? `${loaded} ${meetings}. Добавлено задач: ${imported.imported_tasks}.`
            : `Новых созвонов и задач нет. Проверено файлов: ${imported.scanned_files}.`,
        );
        setCustomPath(null);
      } catch (error) {
        setGranolaError(errorMessage(error));
        setCustomPath(path ?? "");
      } finally {
        await reload();
      }
    });
  const importTree = () =>
    run("brain-import", async () => {
      try {
        const result = await backend.pickBrainFolderAndImport();
        if (result) setTreeResult(result);
      } finally {
        await reload();
      }
    });
  const applyPreset = () =>
    run("brain-preset", async () => {
      await backend.applyBrainStructure();
      await reload();
      report("Папки появились в списке тем.");
    });
  const importFolder = () =>
    run("folder", async () => {
      try {
        const result = await backend.pickFolderAndImport({});
        report(
          result.cancelled
            ? "Выбор папки отменён."
            : (plurals.select(result.importedNotes) === "one"
                ? "Импортирована "
                : "Импортировано ") +
                count(result.importedNotes, "заметка", "заметки", "заметок") +
                ".",
        );
      } finally {
        await reload();
      }
    });

  return (
    <div className="page links-page">
      <header className="links-header">
        <h1>Связи</h1>
        <p>Выберите, кому доступны ваши темы и откуда пополнять память.</p>
      </header>
      <section data-tour="discovered-tools" aria-labelledby="links-providers">
        <div className="links-heading">
          <h2 id="links-providers">Ваши нейросети</h2>
          <button
            className="links-refresh"
            disabled={disabled}
            aria-label="Обновить список приложений"
            title="Обновить список приложений"
            onClick={() => run("discovery", refreshDiscovery)}
          >
            <RefreshCw
              size={14}
              className={pending === "discovery" ? "links-spin" : ""}
            />
          </button>
        </div>
        <div className="links-grid">
          {providers.map((provider) => (
            <ProviderCard
              key={provider.id}
              provider={provider}
              tool={discovery?.ai_tools.find((tool) => tool.id === provider.id)}
              topics={topics}
              settings={settings}
              save={save}
              report={report}
              run={run}
              disabled={disabled}
              pending={pending === provider.id}
              refreshDiscovery={refreshDiscovery}
              onAssistantChange={onAssistantChange}
            />
          ))}
        </div>
      </section>
      <section aria-labelledby="links-sources">
        <div className="links-heading">
          <h2 id="links-sources">Источники и приложения</h2>
        </div>
        <div className="links-grid">
          <SourceCard
            brand="gmail"
            title="Почта (Gmail)"
            description="Входящие из ваших ящиков и ответы с нужного адреса."
          >
            {googleAccounts.map((a) => (
              <div key={a.id} className="gmail-linked">
                <span className="mail-account">
                  <i style={{ backgroundColor: a.color }} />
                  {a.email}
                </span>
                <button
                  className="links-inline"
                  disabled={disabled}
                  aria-label={"Отключить Google " + a.email}
                  onClick={() =>
                    run("gmail", async () => {
                      await backend.disconnectGoogleAccount(a.id);
                      report("Аккаунт отключён от почты и календаря.");
                    })
                  }
                >
                  Отключить
                </button>
              </div>
            ))}
            <button
              className="mail-primary"
              disabled={disabled}
              onClick={() =>
                run("gmail", async () => {
                  await backend.connectGoogleAccount();
                })
              }
            >
              {pending === "gmail" ? "Подключаем…" : "Подключить Gmail"}
            </button>
          </SourceCard>
          <article className="links-card github-card" data-brand="github">
            <div className="github-card-heading">
              <Glyph id="github" />
              <div>
                <h3>GitHub репозиторий</h3>
                <p className="links-description">
                  Подключите Brain или Obsidian — двусторонняя синхронизация
                  папок и заметок
                </p>
              </div>
            </div>
            {linked.stage && <RaccoonProgress repoStage={linked.stage} />}
            {linked.repos.map((repo) => (
              <div className="repo-card-row" key={repo.id}>
                <div>
                  <strong>{repo.slug}</strong>
                  <RepoStatus
                    repo={repo}
                    syncing={linked.pending === repo.id}
                  />
                  {repo.lastError && (
                    <p className="repo-error">{repo.lastError}</p>
                  )}
                </div>
                <button
                  className="links-action secondary"
                  disabled={disabled || !!linked.pending}
                  onClick={() => void linked.sync(repo.id)}
                >
                  <RefreshCw
                    size={14}
                    className={linked.pending === repo.id ? "links-spin" : ""}
                  />{" "}
                  Синхронизировать
                </button>
              </div>
            ))}
            <div className="repo-actions">
              <button
                className="primary"
                disabled={disabled}
                onClick={() => openGithub("connect")}
              >
                {linked.repos.length > 0 && <Plus size={15} />}
                {linked.repos.length
                  ? "Подключить ещё репозиторий"
                  : "Подключить репозиторий"}
              </button>
              {linked.repos.length > 0 && (
                <button
                  className="links-action secondary"
                  disabled={disabled}
                  onClick={() => openGithub("manage")}
                >
                  <SlidersHorizontal size={14} /> Управление
                </button>
              )}
            </div>
            {linked.error && (
              <p className="repo-error" role="alert">
                {linked.error}
              </p>
            )}
            {linked.listError && (
              <p className="repo-error" role="alert">
                {linked.listError}{" "}
                <button
                  className="links-inline"
                  onClick={() => void linked.refresh().catch(() => {})}
                >
                  Повторить
                </button>
              </p>
            )}
          </article>
          <SourceCard
            brand="granola"
            title="Granola"
            description="Решения и задачи со встреч в теме «Созвоны»."
            status={
              <Status state={granola?.installed ? "found" : ""}>
                {detection(granola)}
              </Status>
            }
          >
            <button
              className="links-action"
              disabled={disabled}
              onClick={() => importMeetings()}
            >
              {pending === "granola" && (
                <LoaderCircle size={14} className="links-spin" />
              )}
              {pending === "granola" ? "Импортируем…" : "Загрузить созвоны"}
            </button>
            <div className="links-feedback" role="status">
              {granolaError || granolaResult}
              {granolaResult &&
                topics.some((topic) => topic.id === "calls") && (
                  <button
                    className="links-inline"
                    onClick={() => openTopic("calls")}
                  >
                    Открыть «Созвоны» <ArrowRight size={13} />
                  </button>
                )}
            </div>
            {customPath !== null && (
              <form
                className="links-folder-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (customPath.trim()) void importMeetings(customPath.trim());
                }}
              >
                <label>
                  Папка с экспортом Markdown
                  <input
                    value={customPath}
                    onChange={(event) => setCustomPath(event.target.value)}
                    placeholder="~/Documents/Granola"
                  />
                </label>
                <button
                  className="links-action secondary"
                  disabled={disabled || !customPath.trim()}
                >
                  Импортировать из папки
                </button>
              </form>
            )}
          </SourceCard>
          <SourceCard
            brand="apple-calendar"
            title="Календарь"
            description="Расписание встреч из ваших календарей."
            status={
              calendars !== null &&
              calendars > 0 && (
                <Status state="connected">
                  {count(calendars, "календарь", "календаря", "календарей")}
                </Status>
              )
            }
          >
            <button
              className="links-action"
              onClick={configureCalendar}
              disabled={disabled}
            >
              <SlidersHorizontal size={14} />
              {calendars === 0 && !googleAccounts.length
                ? "Подключить календарь"
                : "Настроить календари"}
            </button>
          </SourceCard>
          <SourceCard
            brand="folder"
            title="Папка с файлами"
            description="Импортировать папку Brain / Obsidian с сохранением структуры"
          >
            <button
              className="links-action"
              disabled={disabled}
              onClick={importTree}
            >
              {pending === "brain-import" ? "Импортируем…" : "Выбрать папку"}
            </button>
            <button
              className="links-inline"
              disabled={disabled}
              onClick={importFolder}
            >
              {pending === "folder"
                ? "Открываем папку…"
                : "Добавить .md и .txt в одну тему"}
            </button>
            {treeResult && (
              <div className="links-feedback" role="status">
                <strong>{treeResult.folder_name}</strong>
                <dl className="import-counts">
                  <div>
                    <dt>Создано папок</dt>
                    <dd>{treeResult.created_topics}</dd>
                  </div>
                  <div>
                    <dt>Добавлено заметок</dt>
                    <dd>{treeResult.imported_notes}</dd>
                  </div>
                  <div>
                    <dt>Пропущено повторов</dt>
                    <dd>{treeResult.skipped_duplicates}</dd>
                  </div>
                  <div>
                    <dt>Пропущено файлов</dt>
                    <dd>{treeResult.skipped_files}</dd>
                  </div>
                </dl>
              </div>
            )}
          </SourceCard>
          {showBrainPreset && (
            <SourceCard
              brand="local"
              title="Структура Brain"
              description="Шесть папок для ваших дел и записей."
            >
              <details className="brain-folder-guide">
                <summary>Что в них хранить?</summary>
                <dl>
                  {brainFolders.map(([id, title, , example]) => (
                    <div key={id}>
                      <dt>{title}</dt>
                      <dd>{example}</dd>
                    </div>
                  ))}
                </dl>
              </details>
              <button
                className="links-action secondary"
                disabled={disabled}
                onClick={applyPreset}
              >
                <FolderTree size={14} />
                {pending === "brain-preset"
                  ? "Создаём папки…"
                  : "Создать папки"}
              </button>
            </SourceCard>
          )}
          <SourceCard
            brand="notes"
            title="Заметки Apple"
            description="Перенесите заметки с этого Mac вместе с папками. Заметки под паролем будут пропущены."
            status={
              <Status state={notes?.installed ? "found" : ""}>
                {detection(notes)}
              </Status>
            }
          >
            <button
              className="links-action"
              disabled={disabled}
              onClick={importAppleNotes}
            >
              {pending === "apple-notes"
                ? "Импортируем…"
                : "Импортировать заметки"}
            </button>
            {notesResult && (
              <p className="links-feedback" role="status">
                {notesResult}
              </p>
            )}
          </SourceCard>
        </div>
      </section>
    </div>
  );
}
