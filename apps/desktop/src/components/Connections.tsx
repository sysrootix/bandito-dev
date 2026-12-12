import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowRight,
  FolderTree,
  LoaderCircle,
  Plus,
  RefreshCw,
  SlidersHorizontal,
} from "lucide-react";
import { BrandIcon, type BrandId } from "./BrandIcons";
import { backend } from "../lib/backend";
import { useI18n, type Locale } from "../lib/i18n";
import { usePlatform } from "../lib/platform";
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
import { SelectDropdown } from "./SelectDropdown";
import { MemoryHarvester } from "./MemoryHarvester";
import { SmartHint } from "./SmartHint";
import {
  githubSyncSchedules,
  setGithubSyncSchedule,
  useGithubSyncSchedule,
} from "../lib/githubAutoSync";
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
  descriptionRu: string;
  descriptionEn: string;
  assistant?: Assistant;
}

const providers: Provider[] = [
  {
    id: "codex",
    settingsId: "chatgpt",
    name: "Codex (ChatGPT)",
    descriptionRu: "Помощник OpenAI",
    descriptionEn: "OpenAI assistant",
    assistant: "codex",
  },
  {
    id: "claude-code",
    settingsId: "claude",
    name: "Claude Code",
    descriptionRu: "Консольный помощник Anthropic",
    descriptionEn: "Anthropic CLI assistant",
    assistant: "claude",
  },
  {
    id: "claude-desktop",
    settingsId: "claude-desktop",
    name: "Claude Desktop",
    descriptionRu: "Десктопное приложение Claude",
    descriptionEn: "Claude Desktop app",
  },
  {
    id: "gemini",
    settingsId: "gemini",
    name: "Gemini",
    descriptionRu: "Помощник Google",
    descriptionEn: "Google assistant",
    assistant: "gemini",
  },
  {
    id: "cursor",
    settingsId: "code",
    name: "Cursor",
    descriptionRu: "Темы памяти в редакторе кода",
    descriptionEn: "Memory topics in your code editor",
  },
  {
    id: "windsurf",
    settingsId: "windsurf",
    name: "Windsurf",
    descriptionRu: "Темы памяти в редакторе Windsurf",
    descriptionEn: "Memory topics in Windsurf editor",
  },
  {
    id: "antigravity",
    settingsId: "antigravity",
    assistant: "antigravity",
    name: "Antigravity (agy)",
    descriptionRu: "Агентная среда Google Antigravity",
    descriptionEn: "Google Antigravity agent workspace",
  },
  {
    id: "ollama",
    settingsId: "local",
    name: "Ollama",
    descriptionRu: "Локальные модели на компьютере",
    descriptionEn: "Local models on your computer",
  },
];

const brainFolderEn: Record<string, { title: string; example: string }> = {
  inbox: {
    title: "Inbox",
    example: "Jot down a gift idea or save a link to sort through later.",
  },
  me: {
    title: "About Me",
    example: "Note how you prefer to be addressed and when you like to take calls.",
  },
  projects: {
    title: "Projects",
    example: "Keep trip tickets and itineraries in one topic, and renovation estimates in another.",
  },
  areas: {
    title: "Areas",
    example: "Store ongoing routines here, like a workout plan or family budget.",
  },
  knowledge: {
    title: "Knowledge Base",
    example: "Save a favorite recipe or instructions for setting up your printer.",
  },
  archive: {
    title: "Archive",
    example: "Move past trip plans or notes from a finished renovation here.",
  },
};

function scheduleLabel(
  value: string,
  fallback: string,
  tr: (ru: string, en: string) => string,
) {
  switch (value) {
    case "300000":
      return tr("Каждые 5 мин", "Every 5 min");
    case "900000":
      return tr("Каждые 15 мин", "Every 15 min");
    case "3600000":
      return tr("Каждый час", "Every hour");
    case "0":
      return tr("Только вручную", "Manual only");
    default:
      return fallback;
  }
}

const plurals = new Intl.PluralRules("ru");
function count(
  n: number,
  locale: Locale,
  one: string,
  few: string,
  many: string,
  enOne: string,
  enMany: string,
) {
  if (locale === "en") return `${n} ${n === 1 ? enOne : enMany}`;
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

function detection(
  tool: DiscoveredTool | undefined,
  tr: (ru: string, en: string) => string,
  isMac: boolean,
) {
  if (!tool) return tr("Нет данных", "No data");
  if (tool.connected) return tr("Подключено", "Connected");
  return tool.installed
    ? isMac
      ? tr("Найдено на Mac", "Found on Mac")
      : tr("Найдено на этом компьютере", "Found on this computer")
    : tr("Не найдено", "Not found");
}

type Run = (id: string, work: () => Promise<void>) => Promise<void>;

function ProviderCard({
  provider,
  tool,
  settings,
  save,
  disabled,
  pending,
  run,
  refreshDiscovery,
  report,
  onAssistantChange,
  onConnected,
}: Pick<SettingsProps, "settings" | "save"> & {
  provider: Provider;
  tool?: DiscoveredTool & { memory_instruction_enabled?: boolean };
  disabled: boolean;
  pending: boolean;
  run: Run;
  refreshDiscovery: () => Promise<void>;
  report: (message: string) => void;
  onAssistantChange: (provider: Assistant, connected: boolean) => void;
  onConnected: (name: string) => void;
}) {
  const { tr } = useI18n();
  const { isMac } = usePlatform();
  const [info, setInfo] = useState(false);
  const prefs = settings.ai_connections.find(
    (ai) => ai.id === provider.settingsId,
  );
  const unsupported = provider.id === "ollama";
  const connected = !!tool?.connected;
  const ready =
    provider.assistant && (connected || (tool?.installed && prefs?.enabled));
  const description =
    provider.id === "ollama" && !isMac
      ? tr("Локальные модели на этом компьютере", "Local models on this computer")
      : tr(provider.descriptionRu, provider.descriptionEn);
  const persist = (enabled: boolean) => {
    const next: AiConnection = {
      id: provider.settingsId,
      name: provider.name,
      description,
      icon: "",
      color: "",
      ...prefs,
      enabled,
      allow_all_public: true,
      allowed_topics: [],
    };
    return save({
      ...settings,
      ai_connections: prefs
        ? settings.ai_connections.map((ai) => (ai.id === prefs.id ? next : ai))
        : [...settings.ai_connections, next],
    });
  };

  const apply = (enable: boolean) =>
    run(provider.id, async () => {
      // Persist the matching chat scopes before editing the external client's access.
      if (!(await persist(enable))) return;
      try {
        if (enable) await backend.connectTool(provider.id);
        else await backend.disconnectTool(provider.id);
      } catch (error) {
        if (!(await save(settings))) {
          throw new Error(
            errorMessage(error) +
              tr(
                " Не удалось восстановить предыдущие настройки доступа.",
                " Could not restore previous access settings.",
              ),
          );
        }
        throw error;
      }
      if (provider.assistant) onAssistantChange(provider.assistant, enable);
      if (enable) onConnected(provider.name);
      report(
        enable
          ? tr("Доступ настроен.", "Access configured.")
          : tr("Помощник отключён.", "Assistant disconnected."),
      );
      await refreshDiscovery();
    });

  const possible = tool?.can_auto_connect || connected;
  return (
    <article className="links-card links-provider" data-brand={provider.id}>
      <div className="links-card-head">
        <Glyph id={provider.id} />
        <Status
          state={connected ? "connected" : tool?.installed ? "found" : ""}
        >
          {detection(tool, tr, isMac)}
          {ready ? tr(" · в чате", " · in chat") : ""}
        </Status>
      </div>
      <h3>{provider.name}</h3>
      <p className="links-description">{description}</p>
      <div className="links-actions">
        {possible ? (
          <button
            className={"links-action" + (connected ? " secondary" : "")}
            disabled={disabled}
            aria-label={
              (connected
                ? tr("Отключить ", "Disconnect ")
                : tr("Подключить ", "Connect ")) + provider.name
            }
            onClick={() => apply(!connected)}
          >
            {pending && <LoaderCircle size={13} className="links-spin" />}
            {connected
              ? tr("Отключить", "Disconnect")
              : tr("Подключить", "Connect")}
          </button>
        ) : (
          <button
            className="links-action secondary"
            onClick={() => setInfo(true)}
          >
            {tr("О подключении", "About connecting")}
          </button>
        )}
      </div>
      <div className="links-access">
        {unsupported ? (
          <p>
            {tr(
              "У Ollama пока нет доступа к темам памяти.",
              "Ollama doesn't have access to memory topics yet.",
            )}
          </p>
        ) : (
          <>
            <span>
              {tr("Доступ ко всем открытым темам", "Access to all open topics")}
            </span>
            <p>
              {tr(
                "Приватные папки с замочком скрыты автоматически",
                "Private locked folders are hidden automatically",
              )}
            </p>
          </>
        )}
      </div>
      {connected && provider.assistant && (
        <div className="links-instruction">
          <div>
            <span>
              {tr("Подсказка для новых чатов", "Hint for new chats")}
            </span>
            <p>
              {tr(
                "Автоматически напоминать агенту искать контекст в Bandito",
                "Automatically remind the agent to search Bandito for context",
              )}
            </p>
          </div>
          <Toggle
            label={
              tr("Подсказка для новых чатов · ", "Hint for new chats · ") +
              provider.name
            }
            checked={!!tool?.memory_instruction_enabled}
            disabled={disabled}
            onChange={() =>
              run(provider.id, async () => {
                await backend.setMemoryInstruction(
                  provider.id,
                  !tool?.memory_instruction_enabled,
                );
                await refreshDiscovery();
              })
            }
          />
        </div>
      )}
      {info && (
        <Modal title={provider.name} close={() => setInfo(false)}>
          <p>
            {unsupported
              ? tr(
                  "Автоматическое подключение Ollama к памяти пока недоступно.",
                  "Automatic Ollama connection to memory is not available yet.",
                )
              : !tool
                ? tr(
                    "Проверьте список приложений кнопкой обновления на экране связей.",
                    "Check the app list using the refresh button on the Connections screen.",
                  )
                : isMac
                  ? tr(
                      "Установите приложение на Mac, затем обновите список связей.",
                      "Install the app on your Mac, then refresh the Connections list.",
                    )
                  : tr(
                      "Установите приложение на компьютер, затем обновите список связей.",
                      "Install the app on this computer, then refresh the Connections list.",
                    )}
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
  const { tr, locale } = useI18n();
  const { isMac, supportsAppleNotes } = usePlatform();
  const schedule = useGithubSyncSchedule();
  const localizedSchedules = githubSyncSchedules.map((opt) => ({
    value: opt.value,
    label: scheduleLabel(opt.value, opt.label, tr),
  }));
  const currentScheduleLabel = scheduleLabel(schedule.value, schedule.label, tr);
  const actionError = linked.repos.some((repo) => repo.lastError === linked.error)
    ? ""
    : linked.error;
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
  const [justConnectedAgent, setJustConnectedAgent] = useState<string | null>(
    null,
  );
  const [harvestOpen, setHarvestOpen] = useState(false);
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
        locale === "en"
          ? "Imported"
          : plurals.select(importedNotes) === "one"
            ? "Импортирована"
            : "Импортировано";
      const details = [
        `${imported} ${count(importedNotes, locale, "заметка", "заметки", "заметок", "note", "notes")} ${tr("из", "from")} ${count(foldersCount, locale, "папки", "папок", "папок", "folder", "folders")}.`,
        skippedDuplicates
          ? tr(
              `Уже в памяти: ${skippedDuplicates}.`,
              `Already in memory: ${skippedDuplicates}.`,
            )
          : "",
        skippedLocked
          ? tr(
              `Под паролем: ${skippedLocked}.`,
              `Password-protected: ${skippedLocked}.`,
            )
          : "",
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
          locale,
          "встреча",
          "встречи",
          "встреч",
          "meeting",
          "meetings",
        );
        const loaded =
          locale === "en"
            ? "Loaded"
            : plurals.select(imported.imported_notes) === "one"
              ? "Загружена"
              : "Загружено";
        setGranolaResult(
          imported.imported_notes || imported.imported_tasks
            ? tr(
                `${loaded} ${meetings}. Добавлено задач: ${imported.imported_tasks}.`,
                `${loaded} ${meetings}. Tasks added: ${imported.imported_tasks}.`,
              )
            : tr(
                `Новых созвонов и задач нет. Проверено файлов: ${imported.scanned_files}.`,
                `No new meetings or tasks found. Files scanned: ${imported.scanned_files}.`,
              ),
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
      report(
        tr(
          "Папки появились в списке тем.",
          "Folders have been added to your topics.",
        ),
      );
    });
  const importFolder = () =>
    run("folder", async () => {
      try {
        const result = await backend.pickFolderAndImport({});
        report(
          result.cancelled
            ? tr("Выбор папки отменён.", "Folder selection cancelled.")
            : (locale === "en"
                ? "Imported "
                : plurals.select(result.importedNotes) === "one"
                  ? "Импортирована "
                  : "Импортировано ") +
                count(
                  result.importedNotes,
                  locale,
                  "заметка",
                  "заметки",
                  "заметок",
                  "note",
                  "notes",
                ) +
                ".",
        );
      } finally {
        await reload();
      }
    });

  return (
    <div className="page links-page">
      <header className="links-header">
        <h1>{tr("Связи", "Connections")}</h1>
        <p>
          {tr(
            "Подключите помощников и выберите, откуда пополнять память.",
            "Connect AI assistants and choose where to populate your memory from.",
          )}
        </p>
        <McpTest />
      </header>
      <section data-tour="discovered-tools" aria-labelledby="links-providers">
        <div className="links-heading">
          <h2 id="links-providers">{tr("Ваши нейросети", "AI Assistants")}</h2>
          <button
            className="links-refresh"
            disabled={disabled}
            aria-label={tr("Обновить список приложений", "Refresh app list")}
            title={tr("Обновить список приложений", "Refresh app list")}
            onClick={() => run("discovery", refreshDiscovery)}
          >
            <RefreshCw
              size={14}
              className={pending === "discovery" ? "links-spin" : ""}
            />
          </button>
        </div>
        {justConnectedAgent && (
          <SmartHint
            id="post-connect-harvest"
            title={tr(
              `Вы подключили ${justConnectedAgent}!`,
              `You connected ${justConnectedAgent}!`,
            )}
            description={
              isMac
                ? tr(
                    "Теперь давайте соберём вашу память из чатов и приложений на этом Mac.",
                    "Now let's gather your memory from chats and apps on this Mac.",
                  )
                : tr(
                    "Теперь давайте соберём вашу память из чатов и приложений на этом компьютере.",
                    "Now let's gather your memory from chats and apps on this computer.",
                  )
            }
            ctaLabel={
              isMac
                ? tr("Собрать память с Mac", "Harvest memory from Mac")
                : tr("Собрать память с компьютера", "Harvest memory from computer")
            }
            onCta={() => setHarvestOpen(true)}
            onDismiss={() => setJustConnectedAgent(null)}
          />
        )}
        <div className="links-grid">
          {providers.map((provider) => (
            <ProviderCard
              key={provider.id}
              provider={provider}
              tool={discovery?.ai_tools.find((tool) => tool.id === provider.id)}
              settings={settings}
              save={save}
              report={report}
              run={run}
              disabled={disabled}
              pending={pending === provider.id}
              refreshDiscovery={refreshDiscovery}
              onAssistantChange={onAssistantChange}
              onConnected={(name) => setJustConnectedAgent(name)}
            />
          ))}
        </div>
      </section>
      <section aria-labelledby="links-sources">
        <div className="links-heading">
          <h2 id="links-sources">
            {tr("Источники и приложения", "Sources & Apps")}
          </h2>
        </div>
        <div className="links-grid">
          <SourceCard
            brand="gmail"
            title={tr("Почта (Gmail)", "Mail (Gmail)")}
            description={tr(
              "Входящие из ваших ящиков и ответы с нужного адреса.",
              "Inbox messages from your accounts and replies from the right address.",
            )}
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
                  aria-label={tr("Отключить Google ", "Disconnect Google ") + a.email}
                  onClick={() =>
                    run("gmail", async () => {
                      await backend.disconnectGoogleAccount(a.id);
                      report(
                        tr(
                          "Аккаунт отключён от почты и календаря.",
                          "Account disconnected from Mail and Calendar.",
                        ),
                      );
                    })
                  }
                >
                  {tr("Отключить", "Disconnect")}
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
              {pending === "gmail"
                ? tr("Подключаем…", "Connecting…")
                : tr("Подключить Gmail", "Connect Gmail")}
            </button>
          </SourceCard>
          <article className="links-card github-card" data-brand="github">
            <div className="github-card-heading">
              <Glyph id="github" />
              <div>
                <h3>{tr("GitHub репозиторий", "GitHub Repository")}</h3>
                <p className="links-description">
                  {tr(
                    "Подключите Brain или Obsidian — двусторонняя синхронизация папок и заметок",
                    "Connect Brain or Obsidian — two-way sync for folders and notes",
                  )}
                </p>
              </div>
            </div>
            {linked.stage && <RaccoonProgress repoStage={linked.stage} />}
            {linked.repos.length > 0 && (
              <div className="repo-schedule">
                <label htmlFor="github-auto-sync">
                  {tr("Автосинхронизация", "Auto-sync")}
                </label>
                <SelectDropdown
                  id="github-auto-sync"
                  label={tr("Автосинхронизация", "Auto-sync")}
                  options={localizedSchedules}
                  value={schedule.value}
                  onChange={setGithubSyncSchedule}
                />
              </div>
            )}
            {linked.repos.map((repo) => (
              <div className="repo-card-row" key={repo.id}>
                <div>
                  <strong>{repo.slug}</strong>
                  <RepoStatus
                    schedule={
                      schedule.value === "0"
                        ? currentScheduleLabel
                        : tr("Авто · ", "Auto · ") +
                          currentScheduleLabel.toLowerCase()
                    }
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
                  {tr("Синхронизировать", "Sync")}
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
                  ? tr(
                      "Подключить ещё репозиторий",
                      "Connect another repository",
                    )
                  : tr("Подключить репозиторий", "Connect repository")}
              </button>
              {linked.repos.length > 0 && (
                <button
                  className="links-action secondary"
                  disabled={disabled}
                  onClick={() => openGithub("manage")}
                >
                  <SlidersHorizontal size={14} /> {tr("Управление", "Manage")}
                </button>
              )}
            </div>
            {actionError && (
              <p className="repo-error" role="alert">
                {actionError}
              </p>
            )}
            {linked.listError && (
              <p className="repo-error" role="alert">
                {linked.listError}{" "}
                <button
                  className="links-inline"
                  onClick={() => void linked.refresh().catch(() => {})}
                >
                  {tr("Повторить", "Retry")}
                </button>
              </p>
            )}
          </article>
          <SourceCard
            brand="granola"
            title="Granola"
            description={tr(
              "Решения и задачи со встреч в теме «Созвоны».",
              'Decisions and tasks from meetings in the "Calls" topic.',
            )}
            status={
              <Status state={granola?.installed ? "found" : ""}>
                {detection(granola, tr, isMac)}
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
              {pending === "granola"
                ? tr("Импортируем…", "Importing…")
                : tr("Загрузить созвоны", "Import meetings")}
            </button>
            <div className="links-feedback" role="status">
              {granolaError || granolaResult}
              {granolaResult &&
                topics.some((topic) => topic.id === "calls") && (
                  <button
                    className="links-inline"
                    onClick={() => openTopic("calls")}
                  >
                    {tr("Открыть «Созвоны»", 'Open "Calls"')}{" "}
                    <ArrowRight size={13} />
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
                  {tr("Папка с экспортом Markdown", "Markdown export folder")}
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
                  {tr("Импортировать из папки", "Import from folder")}
                </button>
              </form>
            )}
          </SourceCard>
          <SourceCard
            brand="apple-calendar"
            title={tr("Календарь", "Calendar")}
            description={tr(
              "Расписание встреч из ваших календарей.",
              "Meeting schedule from your calendars.",
            )}
            status={
              calendars !== null &&
              calendars > 0 && (
                <Status state="connected">
                  {count(
                    calendars,
                    locale,
                    "календарь",
                    "календаря",
                    "календарей",
                    "calendar",
                    "calendars",
                  )}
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
                ? tr("Подключить календарь", "Connect calendar")
                : tr("Настроить календари", "Configure calendars")}
            </button>
          </SourceCard>
          <SourceCard
            brand="folder"
            title={tr("Папка с файлами", "Files Folder")}
            description={tr(
              "Импортировать папку Brain / Obsidian с сохранением структуры",
              "Import a Brain / Obsidian folder preserving its structure",
            )}
          >
            <button
              className="links-action"
              disabled={disabled}
              onClick={importTree}
            >
              {pending === "brain-import"
                ? tr("Импортируем…", "Importing…")
                : tr("Выбрать папку", "Choose folder")}
            </button>
            <button
              className="links-inline"
              disabled={disabled}
              onClick={importFolder}
            >
              {pending === "folder"
                ? tr("Открываем папку…", "Opening folder…")
                : tr(
                    "Добавить .md и .txt в одну тему",
                    "Add .md and .txt to one topic",
                  )}
            </button>
            {treeResult && (
              <div className="links-feedback" role="status">
                <strong>{treeResult.folder_name}</strong>
                <dl className="import-counts">
                  <div>
                    <dt>{tr("Создано папок", "Folders created")}</dt>
                    <dd>{treeResult.created_topics}</dd>
                  </div>
                  <div>
                    <dt>{tr("Добавлено заметок", "Notes added")}</dt>
                    <dd>{treeResult.imported_notes}</dd>
                  </div>
                  <div>
                    <dt>{tr("Пропущено повторов", "Duplicates skipped")}</dt>
                    <dd>{treeResult.skipped_duplicates}</dd>
                  </div>
                  <div>
                    <dt>{tr("Пропущено файлов", "Files skipped")}</dt>
                    <dd>{treeResult.skipped_files}</dd>
                  </div>
                </dl>
              </div>
            )}
          </SourceCard>
          {showBrainPreset && (
            <SourceCard
              brand="local"
              title={tr("Структура Brain", "Brain Structure")}
              description={tr(
                "Шесть папок для ваших дел и записей.",
                "Six folders for your projects and notes.",
              )}
            >
              <details className="brain-folder-guide">
                <summary>{tr("Что в них хранить?", "What goes in each folder?")}</summary>
                <dl>
                  {brainFolders.map(([id, title, , example]) => {
                    const localized = locale === "en" ? brainFolderEn[id] : null;
                    return (
                      <div key={id}>
                        <dt>{localized?.title ?? title}</dt>
                        <dd>{localized?.example ?? example}</dd>
                      </div>
                    );
                  })}
                </dl>
              </details>
              <button
                className="links-action secondary"
                disabled={disabled}
                onClick={applyPreset}
              >
                <FolderTree size={14} />
                {pending === "brain-preset"
                  ? tr("Создаём папки…", "Creating folders…")
                  : tr("Создать папки", "Create folders")}
              </button>
            </SourceCard>
          )}
          {supportsAppleNotes && (
            <SourceCard
              brand="notes"
              title={tr("Заметки Apple", "Apple Notes")}
              description={tr(
                "Перенесите заметки с этого Mac вместе с папками. Заметки под паролем будут пропущены.",
                "Import notes and folders from this Mac. Password-protected notes will be skipped.",
              )}
              status={
                <Status state={notes?.installed ? "found" : ""}>
                  {detection(notes, tr, isMac)}
                </Status>
              }
            >
              <button
                className="links-action"
                disabled={disabled}
                onClick={importAppleNotes}
              >
                {pending === "apple-notes"
                  ? tr("Импортируем…", "Importing…")
                  : tr("Импортировать заметки", "Import notes")}
              </button>
              {notesResult && (
                <p className="links-feedback" role="status">
                  {notesResult}
                </p>
              )}
            </SourceCard>
          )}
        </div>
      </section>
      {harvestOpen && (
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

export function McpTest() {
  const { tr } = useI18n();
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<{ ok: boolean; text: string }>();
  async function test() {
    setBusy(true);
    setStatus(undefined);
    try {
      const r = await backend.pingMcpServer();
      setStatus({
        ok: r.ok,
        text: r.ok
          ? `OK · ${r.latency_ms} ${tr("мс", "ms")} · ${r.tools_count} ${tr("инстр.", "tools")}`
          : r.error || "MCP error",
      });
    } catch (e) {
      setStatus({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  }
  return (
    <div
      style={{
        display: "flex",
        alignItems: "center",
        gap: 10,
        flexWrap: "wrap",
      }}
    >
      <button type="button" className="pill" onClick={test} disabled={busy}>
        {busy ? "…" : tr("Проверить связь", "Test MCP")}
      </button>
      {status && (
        <small
          role="status"
          style={{
            color: status.ok ? "var(--green)" : "var(--text)",
            background: "var(--hover)",
            borderRadius: 12,
            padding: "4px 10px",
          }}
        >
          {status.text}
        </small>
      )}
    </div>
  );
}
