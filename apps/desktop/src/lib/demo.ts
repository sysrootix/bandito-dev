import { githubSlug } from "./githubAddress";
import { dateKey } from "./calendarDate";
import type {
  AppleCalendarInfo,
  ApprovedHarvestItem,
  HarvestApplyResult,
  HarvestExtractResult,
  HarvestFilters,
  HarvestSourceInfo,
  CalendarEventItem,
  CalendarSource,
  FolderImportResult,
  TreeImportReport,
  MemoryAnswer,
  DiscoveredTool,
  DiscoveryReport,
  LinkedRepo,
  LinkedRepoSyncResult,
  GranolaImportReport,
  CloudSessionStatus,
  CloudSyncResult,
} from "./model";
import { DEFAULT_CLOUD_SERVER, DEFAULT_VAULT_DIR } from "../config/brand";
import {
  brainFolders,
  canReadTopic,
  reservedTopicIds,
  scopedTopicIds,
} from "./model";
import type { SecretMeta, SyncStatus, Topic, VaultSnapshot } from "./model";

function emptyTopic(
  id: string,
  title: string,
  icon: string,
  iconBg: string,
  summary: string,
  privateByDefault = false,
): Topic {
  return {
    id,
    title,
    group: "Главное",
    icon,
    icon_bg: iconBg,
    summary,
    private_by_default: privateByDefault,
    updated_at: new Date().toISOString(),
    subtitle: "",
    unread: 0,
    notes: [],
    tasks: [],
  };
}
export function demoCreateTopic(
  vault: VaultSnapshot,
  title: string,
  group: string,
  icon: string,
  privateByDefault: boolean,
  parentId?: string | null,
): Topic {
  const parent = vault.topics.find((topic) => topic.id === parentId);
  if (parentId != null && !parent)
    throw new Error("Родительская папка не найдена.");
  title = title.trim();
  if (!title) throw new Error("Введите название темы.");
  let slug =
    title
      .toLowerCase()
      .replace(/[^\p{L}\p{N}]+/gu, "-")
      .replace(/^-|-$/g, "") || "topic";
  const { read } = new TextEncoder().encodeInto(slug, new Uint8Array(179));
  slug = slug.slice(0, read).replace(/-$/, "");
  if (/^(?:con|prn|aux|nul|(?:com|lpt)[1-9¹²³])$/u.test(slug))
    slug = "topic-" + slug;
  const occupied = new Set([
    ...reservedTopicIds,
    ...vault.topics.map((topic) => topic.id),
  ]);
  let id = slug;
  for (let i = 2; occupied.has(id); i++) id = slug + "-" + i;
  const created: Topic = {
    id,
    parent_id: parent?.id,
    group,
    title,
    icon,
    icon_bg: "#453425",
    private_by_default: privateByDefault || !!parent?.private_by_default,
    updated_at: new Date().toISOString(),
    summary: "",
    subtitle: "",
    unread: 0,
    tasks: [],
    notes: [],
  };
  vault.topics.push(created);
  return created;
}
export function demoApplyBrainStructure(vault: VaultSnapshot): Topic[] {
  return brainFolders.map(([id, title, icon, summary]) => {
    const existing = vault.topics.find((topic) => topic.id === id);
    if (existing) return existing;
    const topic = emptyTopic(id, title, icon, "#453425", summary, id === "me");
    topic.group = "Второй мозг";
    vault.topics.push(topic);
    return topic;
  });
}

export function demoDeleteTopic(vault: VaultSnapshot, id: string) {
  if (id === "today")
    throw new Error("Основная тема нужна для быстрых записей.");
  const index = vault.topics.findIndex((topic) => topic.id === id);
  if (index < 0) throw new Error("Тема не найдена.");
  const [removed] = vault.topics.splice(index, 1);
  for (const child of vault.topics.filter((topic) => topic.parent_id === id)) {
    child.parent_id = removed.parent_id;
    child.private_by_default ||= removed.private_by_default;
    child.updated_at = new Date().toISOString();
  }
  for (const connection of vault.settings.ai_connections) {
    connection.allowed_topics = connection.allowed_topics.filter(
      (topicId) => topicId !== id,
    );
  }
}
export function demoClearSamples(vault: VaultSnapshot) {
  for (const topic of [...vault.topics]) {
    const notes = topic.notes.filter((note) => note.source !== "Пример");
    const tasks = topic.tasks.filter((task) => task.source !== "Пример");
    if (
      notes.length !== topic.notes.length ||
      tasks.length !== topic.tasks.length
    ) {
      topic.updated_at = new Date().toISOString();
      topic.unread = Math.min(topic.unread, notes.length);
      topic.notes = notes;
      topic.tasks = tasks;
    }
    if (
      topic.id === "tokyo" &&
      !notes.length &&
      !tasks.length &&
      !vault.topics.some((t) => t.parent_id === topic.id)
    )
      demoDeleteTopic(vault, topic.id);
  }
  return vault;
}
export function makeDemo(): VaultSnapshot {
  const topics = [
    emptyTopic(
      "today",
      "Вся моя память",
      "layers",
      "orange",
      "Главное пространство вашей памяти. Сюда попадают мысли, заметки и созвоны.",
    ),
    emptyTopic(
      "home",
      "Личное",
      "home",
      "lilac",
      "Личное пространство. По умолчанию скрыто от облачных нейросетей.",
      true,
    ),
  ];
  const settings = {
    ai_connections: ["Claude", "ChatGPT", "Gemini", "Локально", "Cursor"].map(
      (name, i) => ({
        id: ["claude", "chatgpt", "gemini", "local", "code"][i],
        name,
        icon: "",
        color: "",
        enabled: false,
        description: [
          "Помощник Anthropic",
          "Помощник OpenAI",
          "Помощник Google",
          "Поиск на вашем устройстве",
          "Темы памяти в редакторе кода",
        ][i],
        allow_all_public: i !== 3,
        allowed_topics: i === 3 ? topics.map((t) => t.id) : [],
      }),
    ),
    app_sources: ["Granola", "Telegram", "Apple Notes", "PDF", "Календарь"].map(
      (name, i) => ({
        id: ["granola", "telegram", "notes", "pdf", "calendar"][i],
        name,
        icon: "",
        color: "",
        enabled: i < 3,
        description: [
          "Итоги встреч",
          "Сохранённые сообщения",
          "Заметки с устройств Apple",
          "Текст из документов",
          "Встречи и события",
        ][i],
        status: "",
        plugin_id: ["granola", "telegram", "apple-notes", "pdf", "calendar"][i],
      }),
    ),
    devices: ["MacBook", "iPhone", "GitHub", "Сервер / Облако"].map(
      (name, i) => ({
        id: ["mac", "iphone", "github", "cloud"][i],
        name,
        subtitle: [
          "Основное устройство",
          "Мобильное устройство",
          "Удалённая копия",
          "Дополнительная копия",
        ][i],
        icon: "",
        enabled: i === 0,
        status: i === 0 ? "На устройстве" : "Не подключено",
        kind: ["local", "phone", "github", "server"][i],
      }),
    ),
    touch_id_secrets: false,
    avatar_data_url: null,
  };
  return structuredClone({
    vault_path: "~/" + DEFAULT_VAULT_DIR,
    topics,
    settings,
  });
}
export const demoSync: SyncStatus = {
  is_git_repo: true,
  remote_url: null,
  branch: "main",
  last_commit: null,
  dirty_files: 0,
  synced: false,
};
export const demoSecrets: SecretMeta[] = [];

function demoTool(
  id: string,
  name: string,
  kind: "ai" | "app",
  automatic: boolean,
): DiscoveredTool {
  return {
    id,
    name,
    kind,
    installed: true,
    connected: false,
    detected_path: null,
    detail: "Найден на Mac",
    can_auto_connect: automatic,
  };
}
export const demoDiscovery: DiscoveryReport = {
  ai_tools: [
    demoTool("claude-code", "Claude Code", "ai", true),
    demoTool("codex", "Codex CLI", "ai", true),
    demoTool("gemini", "Gemini", "ai", true),
    demoTool("cursor", "Cursor", "ai", true),
    demoTool("ollama", "Ollama", "ai", false),
  ],
  apps: [
    demoTool("granola", "Granola", "app", true),
    demoTool("apple-notes", "Apple Notes", "app", false),
  ],
  github: {
    gh_installed: true,
    authenticated: true,
    username: "demo",
    repos: ["demo/personal-memory"],
  },
  ssh_hosts: [
    {
      alias: "personal",
      hostname: "memory.example.org",
      user: "demo",
      port: null,
    },
  ],
};
export const demoLinkedRepos: LinkedRepo[] = [];
const demoRepoNotes = new Map<string, string>();

export function demoConnectRepo(
  vault: VaultSnapshot,
  address: string,
): LinkedRepoSyncResult {
  const slug = githubSlug(address);
  if (!slug) throw new Error("Проверьте адрес репозитория GitHub.");
  if (
    demoLinkedRepos.some(
      (repo) => repo.slug.toLowerCase() === slug.toLowerCase(),
    )
  )
    throw new Error("Этот репозиторий уже подключён.");
  const root = demoCreateTopic(vault, slug, "Мои темы", "folder", false);
  const timestamp = new Date().toISOString();
  const note = {
    id: crypto.randomUUID(),
    topic_id: root.id,
    title: "README",
    body: "# " + slug + "\n\nЗаметка из демонстрационного репозитория.",
    source: "GitHub",
    created_at: timestamp,
    updated_at: timestamp,
  };
  root.notes.push(note);
  const repo: LinkedRepo = {
    id: crypto.randomUUID(),
    slug,
    remoteUrl: address.includes(":")
      ? address
      : "https://github.com/" + slug + ".git",
    localPath: "",
    rootTopicId: root.id,
    branch: "main",
    noteCount: 1,
    topicCount: 1,
    lastSyncedAt: timestamp,
    lastHead: null,
    status: "synced",
    lastError: null,
  };
  demoLinkedRepos.push(repo);
  demoRepoNotes.set(repo.id, note.id);
  return {
    repo,
    importedNotes: 1,
    updatedNotes: 0,
    removedNotes: 0,
    createdTopics: 1,
    pushedCommits: 0,
  };
}
export function demoSyncRepo(
  vault: VaultSnapshot,
  id: string,
): LinkedRepoSyncResult {
  const repo = demoLinkedRepos.find((item) => item.id === id);
  if (!repo) throw new Error("Репозиторий отключён.");
  repo.noteCount =
    vault.topics.find((topic) => topic.id === repo.rootTopicId)?.notes.length ??
    0;
  repo.lastSyncedAt = new Date().toISOString();
  return {
    repo,
    importedNotes: 0,
    updatedNotes: 0,
    removedNotes: 0,
    createdTopics: 0,
    pushedCommits: 0,
  };
}
export function demoDisconnectRepo(
  vault: VaultSnapshot,
  id: string,
  removeNotes: boolean,
) {
  const index = demoLinkedRepos.findIndex((repo) => repo.id === id);
  if (index < 0) throw new Error("Репозиторий уже отключён.");
  const [repo] = demoLinkedRepos.splice(index, 1);
  const root = vault.topics.find((topic) => topic.id === repo.rootTopicId);
  if (removeNotes && root) {
    root.notes = root.notes.filter((note) => note.id !== demoRepoNotes.get(id));
    if (
      !root.notes.length &&
      !root.tasks.length &&
      !vault.topics.some((topic) => topic.parent_id === root.id)
    )
      demoDeleteTopic(vault, root.id);
  }
  demoRepoNotes.delete(id);
}
export function demoConnect(toolId: string, connected: boolean) {
  const tool = demoDiscovery.ai_tools.find(
    (t) => t.id === toolId && t.can_auto_connect,
  );
  if (!tool)
    throw new Error("У этого приложения пока нет подключения в один клик.");
  tool.connected = connected;
  return connected ? "Подключено" : "Отключено";
}
export function demoImport(
  vault: VaultSnapshot,
  dir?: string,
): GranolaImportReport {
  let calls = vault.topics.find((t) => t.id === "calls");
  if (!calls) {
    calls = emptyTopic(
      "calls",
      "Созвоны (Granola)",
      "mic",
      "teal",
      "Решения и договорённости",
    );
    vault.topics.push(calls);
  }
  const imported = calls.notes.some((n) => n.id === "demo-meeting") ? 0 : 1;
  if (imported) {
    const time = new Date().toISOString();
    calls.notes.unshift({
      id: "demo-meeting",
      topic_id: calls.id,
      title: "Обсуждение нового сайта",
      body: "На встрече выбрали обложку и договорились показать первый экран в пятницу.",
      created_at: time,
      updated_at: time,
      source: "Granola",
    });
    calls.tasks.push({
      id: "demo-followup",
      text: "Показать первый экран в пятницу",
      done: false,
      source: "Granola",
    });
    calls.updated_at = time;
    calls.unread++;
  }
  return {
    scanned_files: 1,
    imported_notes: imported,
    imported_tasks: imported,
    source_dir: dir || "~/Documents/Granola",
  };
}
const demoAccounts = new Map<
  string,
  { verifier: string; status: CloudSessionStatus; snapshot?: string }
>();
let currentAccount = "";
export function demoCloudStatus(): CloudSessionStatus {
  return (
    demoAccounts.get(currentAccount)?.status ?? {
      signed_in: false,
      server_url: DEFAULT_CLOUD_SERVER,
      email: null,
      display_name: null,
      devices: [],
      sync_version: 0,
      updated_at: null,
    }
  );
}
export async function demoAuth(
  serverUrl: string,
  email: string,
  password: string,
  register: boolean,
  displayName?: string | null,
) {
  const endpoint = new URL(serverUrl);
  if (
    !["https:", "http:"].includes(endpoint.protocol) ||
    (endpoint.protocol === "http:" &&
      !["127.0.0.1", "[::1]", "localhost"].includes(endpoint.hostname)) ||
    endpoint.username ||
    endpoint.password ||
    endpoint.pathname !== "/" ||
    endpoint.search ||
    endpoint.hash
  )
    throw new Error("Проверьте адрес сервера.");
  email = email.trim().toLowerCase();
  const key = endpoint.origin + "/" + email;
  const verifier = Array.from(
    new Uint8Array(
      await crypto.subtle.digest(
        "SHA-256",
        new TextEncoder().encode(key + "\u0000" + password),
      ),
    ),
  ).join(".");
  const previous = demoAccounts.get(key);
  if (register) {
    if (previous) throw new Error("Аккаунт с такой почтой уже есть.");
    if (!email.includes("@") || password.length < 8)
      throw new Error("Введите почту и пароль из 8 или более символов.");
    const time = new Date().toISOString();
    demoAccounts.set(key, {
      verifier,
      status: {
        signed_in: true,
        server_url: endpoint.origin,
        email,
        display_name: displayName?.trim() || email.split("@")[0],
        devices: [
          {
            device_name: "MacBook · демо",
            platform: "macOS",
            created_at: time,
            last_seen_at: time,
            is_current: true,
          },
        ],
        sync_version: 0,
        updated_at: null,
      },
    });
  } else if (!previous || previous.verifier !== verifier) {
    throw new Error(
      "Проверьте почту и пароль. Для первого входа в демо создайте аккаунт.",
    );
  }
  currentAccount = key;
  return demoCloudStatus();
}
export function demoLogout() {
  currentAccount = "";
  return demoCloudStatus();
}
export function demoCloudSync(vault: VaultSnapshot): CloudSyncResult {
  const account = demoAccounts.get(currentAccount);
  if (!account) throw new Error("Сначала войдите в аккаунт.");
  const snapshot = JSON.stringify(vault);
  const changed = snapshot !== account.snapshot;
  if (changed) {
    account.snapshot = snapshot;
    account.status.sync_version++;
    account.status.updated_at = new Date().toISOString();
  }
  return {
    version: account.status.sync_version,
    updated_at: account.status.updated_at,
    action: changed ? "pushed" : "up_to_date",
  };
}

function answerFromMemory(
  question: string,
  topics: Topic[],
): Pick<MemoryAnswer, "answer" | "sources"> {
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
  };
}

export async function demoAsk(
  vault: VaultSnapshot,
  {
    provider,
    question,
    topicId,
  }: { provider: string; question: string; topicId?: string },
): Promise<MemoryAnswer> {
  const connection = vault.settings.ai_connections.find(
    (ai) => ai.id === (provider === "codex" ? "chatgpt" : provider),
  );
  const allowed = vault.topics.filter((topic) =>
    canReadTopic(connection, topic),
  );
  const ids = scopedTopicIds(allowed, topicId);
  const topics = allowed.filter((topic) => ids.has(topic.id));
  return {
    ...answerFromMemory(question, topics),
    providerLabel: "Локальный поиск",
    usedAi: false,
  };
}

// The browser preview has no access to macOS accounts or private calendar feeds.
export const demoCalendarSources: CalendarSource[] = [];
export const demoAppleCalendars: AppleCalendarInfo[] = [];

export function demoOpenExternalUrl(url: string) {
  if (!/^https:\/\/[^/?#@\s\\]+(?:[/?#]|$)/.test(url) || /[\s\\]/.test(url)) {
    throw new Error("Введите полную ссылку HTTPS.");
  }
  const target = new URL(url);
  window.open(target.href, "_blank", "noopener,noreferrer");
}

const relativeDate = (offset: number) => {
  const day = new Date();
  day.setDate(day.getDate() + offset);
  return dateKey(day);
};
function eventsFor(source: CalendarSource): CalendarEventItem[] {
  const template = [
    {
      offset: 0,
      startTime: "10:00",
      endTime: "10:30",
      title: "Планы на неделю",
      location: "Переговорная",
      notes: "Сверить приоритеты и выбрать задачи на ближайшие дни.",
    },
    {
      offset: 0,
      startTime: "15:00",
      endTime: "16:00",
      title: "Обсуждение макетов",
      location: "Видеозвонок",
      notes: "Посмотреть новые экраны и записать обратную связь.",
    },
    {
      offset: 1,
      startTime: "",
      endTime: "",
      title: "День для личных проектов",
      location: "",
      notes: "",
    },
    {
      offset: 3,
      startTime: "11:00",
      endTime: "11:45",
      title: "Встреча команды",
      location: "Видеозвонок",
      notes: "",
    },
  ];
  return template.map(({ offset, ...event }, i) => ({
    ...event,
    id: source.id + "-" + i,
    calendarName: source.name,
    provider:
      source.kind === "apple"
        ? "apple"
        : source.kind === "google_ics"
          ? "google"
          : "ical",
    date: relativeDate(offset),
    allDay: !event.startTime,
  }));
}
export function demoConnectCalendar(
  args: Pick<CalendarSource, "kind" | "name" | "url">,
) {
  if (args.kind !== "apple" && !/^(https?|webcal):\/\//i.test(args.url || "")) {
    throw new Error("Введите ссылку на календарь.");
  }
  if (
    !demoCalendarSources.some((s) => s.kind === args.kind && s.url === args.url)
  ) {
    const source = {
      ...args,
      id: crypto.randomUUID(),
      enabled: true,
      eventCount: 0,
    };
    source.eventCount = eventsFor(source).length;
    demoCalendarSources.push(source);
  }
  return demoCalendarSources;
}
export function demoDisconnectCalendar(id: string) {
  const i = demoCalendarSources.findIndex((source) => source.id === id);
  if (i !== -1) demoCalendarSources.splice(i, 1);
  return demoCalendarSources;
}
export function demoCalendarEvents({
  startDate,
  endDate,
}: {
  startDate: string;
  endDate: string;
}) {
  return demoCalendarSources
    .filter((source) => source.enabled)
    .flatMap(eventsFor)
    .filter((event) => event.date >= startDate && event.date <= endDate);
}

export function demoImportAppleNotes(vault: VaultSnapshot) {
  let parent: Topic | undefined;
  for (const title of ["Заметки Apple", "iCloud", "Поездки"]) {
    const parentId: string | undefined = parent?.id;
    parent =
      vault.topics.find(
        (t) =>
          t.title === title &&
          t.group === "Заметки Apple" &&
          t.parent_id === parentId,
      ) ??
      demoCreateTopic(vault, title, "Заметки Apple", "folder", false, parentId);
  }
  const folder = parent!;
  const id = "demo-apple-trip";
  const duplicate = folder.notes.some((n) => n.id === id);
  if (!duplicate) {
    const now = new Date().toISOString();
    folder.notes.push({
      id,
      topic_id: folder.id,
      title: "Взять в дорогу",
      body: "- Билеты\n- Наушники",
      source: "Заметки Apple",
      created_at: now,
      updated_at: now,
    });
    folder.unread++;
    folder.updated_at = now;
  }
  return {
    importedNotes: duplicate ? 0 : 1,
    foldersCount: 1,
    skippedDuplicates: duplicate ? 1 : 0,
    skippedLocked: 0,
  };
}

export function demoImportFolder(target: Topic): Promise<FolderImportResult> {
  return new Promise((resolve, reject) => {
    const picker = document.createElement("input");
    picker.type = "file";
    picker.setAttribute("webkitdirectory", "");
    picker.multiple = true;
    picker.oncancel = () => resolve({ cancelled: true, importedNotes: 0 });
    picker.onchange = async () => {
      try {
        const files = Array.from(picker.files || []);
        const notes: Topic["notes"] = [];
        const titles = new Set(target.notes.map((note) => note.title));
        for (const file of files.sort((a, b) => a.name.localeCompare(b.name))) {
          if (
            file.webkitRelativePath.split("/").length > 2 ||
            !/\.(md|txt)$/i.test(file.name)
          )
            continue;
          const title = file.name.replace(/\.[^.]+$/, "");
          if (titles.has(title)) continue;
          titles.add(title);
          const time = new Date().toISOString();
          notes.push({
            id: crypto.randomUUID(),
            topic_id: target.id,
            title,
            body: await file.text(),
            created_at: time,
            updated_at: time,
            source: "Импорт из папки",
          });
          if (notes.length === 30) break;
        }
        target.notes = [...notes, ...target.notes];
        if (notes.length) target.updated_at = notes[0].updated_at;
        resolve({
          cancelled: !files.length,
          folderPath: files[0]?.webkitRelativePath.split("/")[0],
          importedNotes: notes.length,
        });
      } catch {
        reject(new Error("Не удалось прочитать выбранные файлы."));
      }
    };
    picker.click();
  });
}

const numberedBrainFolders = new Map([
  ["00-inbox", "00 · Входящие"],
  ["10-me", "10 · О себе"],
  ["20-projects", "20 · Проекты"],
  ["30-areas", "30 · Сферы"],
  ["40-knowledge", "40 · Знания"],
  ["50-log", "50 · Журнал"],
  ["60-archive", "60 · Архив"],
  ["80-memory", "80 · Память"],
  ["90-system", "90 · Система"],
]);
const ignoredDirectories = new Set([
  "node_modules",
  "target",
  "dist",
  "bin",
  "assets",
]);
const privateDirectories = new Set(["10-me", "private", "vault"]);

export async function demoImportFolderTree(
  vault: VaultSnapshot,
  rootParentId?: string,
): Promise<TreeImportReport | null> {
  const files = await new Promise<File[]>((resolve) => {
    const picker = document.createElement("input");
    picker.type = "file";
    picker.setAttribute("webkitdirectory", "");
    picker.multiple = true;
    picker.oncancel = () => resolve([]);
    picker.onchange = () => resolve(Array.from(picker.files || []));
    picker.click();
  });
  if (!files.length) return null;
  files.sort((a, b) =>
    a.webkitRelativePath.localeCompare(b.webkitRelativePath, "en"),
  );
  const folderName = files[0].webkitRelativePath.split("/")[0];
  const report: TreeImportReport = {
    folder_name: folderName,
    created_topics: 0,
    imported_notes: 0,
    skipped_duplicates: 0,
    skipped_files: 0,
  };
  const parent = vault.topics.find((topic) => topic.id === rootParentId);
  if (rootParentId != null && !parent)
    throw new Error("Родительская папка не найдена.");
  const translatedNames = new Set(numberedBrainFolders.values());
  const folder = (name: string, section?: string, parent?: Topic) => {
    const title = section ?? name;
    const prefix = section
      ? "section-"
      : translatedNames.has(name)
        ? "folder-"
        : "";
    const otherPrefix = section
      ? "folder-"
      : translatedNames.has(name)
        ? "section-"
        : null;
    const isPrivate =
      !!parent?.private_by_default ||
      privateDirectories.has(name.toLowerCase());
    const candidates = vault.topics.filter(
      (topic) =>
        (topic.parent_id ?? undefined) === parent?.id &&
        topic.title === title &&
        (!isPrivate || topic.private_by_default) &&
        (!otherPrefix || !topic.id.startsWith(otherPrefix)),
    );
    const existing =
      candidates.find(
        (t) => t.id.startsWith(prefix) && t.private_by_default === isPrivate,
      ) ?? candidates[0];
    if (existing) return existing;
    const created = demoCreateTopic(
      vault,
      prefix + name,
      "Мои темы",
      "folder",
      isPrivate,
      parent?.id,
    );
    created.title = title;
    report.created_topics++;
    return created;
  };
  if (
    folderName.startsWith(".") ||
    ignoredDirectories.has(folderName.toLowerCase())
  )
    throw new Error("Выберите папку с заметками.");
  const root = folder(folderName, undefined, parent);
  let examined = 0;
  for (const file of files) {
    const directories = file.webkitRelativePath.split("/").slice(1, -1);
    let target = root;
    let depth = 0;
    for (const name of directories) {
      if (
        depth === 6 ||
        name.startsWith(".") ||
        ignoredDirectories.has(name.toLowerCase())
      )
        break;
      const alias = depth === 0 ? numberedBrainFolders.get(name) : undefined;
      target = folder(name, alias, target);
      depth++;
    }
    if (
      depth !== directories.length ||
      file.name.startsWith(".") ||
      !/\.md$/i.test(file.name) ||
      file.size > 512 * 1024 ||
      examined >= 500
    ) {
      report.skipped_files++;
      continue;
    }
    examined++;
    let body: string;
    try {
      body = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
        await file.arrayBuffer(),
      );
    } catch {
      report.skipped_files++;
      continue;
    }
    const title = file.name.slice(0, -3);
    if (!title.trim()) {
      report.skipped_files++;
      continue;
    }
    if (
      target.notes.some((note) => note.title === title && note.body === body)
    ) {
      report.skipped_duplicates++;
      continue;
    }
    const time = new Date().toISOString();
    target.notes.unshift({
      id: crypto.randomUUID(),
      topic_id: target.id,
      title,
      body,
      created_at: time,
      updated_at: time,
      source: "Импорт из папки",
    });
    target.unread++;
    target.updated_at = time;
    report.imported_notes++;
  }
  return report;
}

interface SpeechRecognitionSession {
  lang: string;
  continuous: boolean;
  onresult:
    | ((e: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void)
    | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}
type SpeechConstructor = new () => SpeechRecognitionSession;
let speech: {
  session: SpeechRecognitionSession;
  finished: Promise<{ text: string; error?: string }>;
} | null = null;
export const demoDictation = {
  start() {
    const browser = window as Window & {
      SpeechRecognition?: SpeechConstructor;
      webkitSpeechRecognition?: SpeechConstructor;
    };
    const Speech = browser.SpeechRecognition || browser.webkitSpeechRecognition;
    if (!Speech)
      return {
        started: false,
        message:
          "Для диктовки откройте приложение на Mac или воспользуйтесь микрофоном клавиатуры.",
      };
    const session = new Speech();
    session.lang = "ru-RU";
    session.continuous = true;
    let text = "";
    const finished = new Promise<{ text: string; error?: string }>(
      (resolve) => {
        session.onresult = (e) => {
          text = Array.from(e.results, (result) => result[0].transcript).join(
            " ",
          );
        };
        session.onerror = (e) =>
          resolve({
            text,
            error:
              e.error === "not-allowed"
                ? "Разрешите доступ к микрофону в настройках браузера."
                : "Браузеру не удалось распознать речь. Попробуйте ещё раз.",
          });
        session.onend = () => resolve({ text });
      },
    );
    session.start();
    speech = { session, finished };
    return { started: true, message: "" };
  },
  async stop(): Promise<{ text: string; error?: string }> {
    const current = speech;
    speech = null;
    if (!current) return { text: "" };
    current.session.stop();
    // Some engines never emit an end event after the device disconnects.
    let timeout: number | undefined;
    const limit = new Promise<{ text: string; error: string }>((resolve) => {
      timeout = window.setTimeout(() => {
        current.session.abort();
        resolve({
          text: "",
          error: "Микрофон не ответил. Попробуйте ещё раз.",
        });
      }, 5000);
    });
    try {
      return await Promise.race([current.finished, limit]);
    } finally {
      clearTimeout(timeout);
    }
  },
};

export const demoHarvestSources: HarvestSourceInfo[] = [
  {
    id: "codex",
    name: "Codex",
    sessionCount: 32,
    available: true,
    hint: "Найдено 32 чата",
  },
  {
    id: "claude",
    name: "Claude Code",
    sessionCount: 12,
    available: true,
    hint: "Найдено 12 чатов",
  },
  {
    id: "gemini",
    name: "Gemini",
    sessionCount: 4,
    available: true,
    hint: "Найдено 4 чата",
  },
  {
    id: "granola",
    name: "Granola",
    sessionCount: 3,
    available: true,
    hint: "Найдено 3 заметки",
  },
];

// The preview has one fictional session per source every two days.
export function demoHarvestSelection(ids: string[], filters: HarvestFilters) {
  const files = demoHarvestSources
    .filter((source) => ids.includes(source.id))
    .flatMap((source) =>
      Array.from({ length: source.sessionCount }, (_, index) => {
        const day = new Date();
        day.setDate(day.getDate() - index * 2);
        return { source: source.id, date: dateKey(day), index };
      }),
    );
  const selected = files
    .filter(
      ({ date }) =>
        (!filters.dateFrom || date >= filters.dateFrom) &&
        (!filters.dateTo || date <= filters.dateTo),
    )
    .sort((a, b) => b.date.localeCompare(a.date))
    .slice(0, filters.maxSessions ?? files.length);
  return { selected, total: files.length };
}

export function demoExtractMemories(
  vault: VaultSnapshot,
  ids: string[],
  filters: HarvestFilters,
): HarvestExtractResult {
  const samples = [
    [
      "codex",
      "Сайт мастерской",
      "Для сайта мастерской готовлю каталог работ. У каждой работы будут фото, размеры и история создания.",
      "Мои проекты",
      "Codex",
    ],
    [
      "codex",
      "Как показывать макеты",
      "Мне удобнее сравнивать два варианта на одном примере. После выбора хочу увидеть работающий экран.",
      "Предпочтения",
      "Codex",
    ],
    [
      "claude",
      "Мой рабочий ритм",
      "Утром выделяю час на работу над личным проектом. Обсуждения с командой планирую после обеда.",
      "О себе",
      "Claude Code",
    ],
    [
      "claude",
      "Подготовить фотографии",
      "Для каталога нужно выбрать шесть фотографий изделий и подписать материал каждой работы.",
      "Текущие задачи",
      "Claude Code",
    ],
    [
      "gemini",
      "Подписи к работам",
      "К каждой фотографии для выставки добавлю название, год и короткую историю работы.",
      "Мои проекты",
      "Gemini",
    ],
    [
      "gemini",
      "Сверстать каталог",
      "До печати каталога проверю порядок работ и размеры фотографий.",
      "Текущие задачи",
      "Gemini",
    ],
    [
      "granola",
      "Согласовать дату выставки",
      "На встрече договорились уточнить свободные даты у площадки. После ответа можно готовить приглашения.",
      "Текущие задачи",
      "Granola",
    ],
    [
      "granola",
      "Формат итогов встреч",
      "В конце встречи фиксируем решение, ответственного и срок. Итоги храним одной короткой записью.",
      "Вся моя память",
      "Granola",
    ],
  ];
  const { selected } = demoHarvestSelection(ids, filters);
  return {
    candidates: samples
      .filter(([source], i) =>
        selected.some((s) => s.source === source && s.index % 2 === i % 2),
      )
      .map(([, title, body, suggestedTopicTitle, sourceLabel]) => ({
        id: "demo-" + title,
        title,
        body,
        suggestedTopicTitle,
        sourceLabel,
        selected: true,
        suggestedTopicId:
          vault.topics.find(
            (t) => t.title.toLowerCase() === suggestedTopicTitle.toLowerCase(),
          )?.id ?? null,
      })),
    usedAi: false,
    providerLabel: "Демо",
    scannedSessions: selected.length,
    warning: "В веб-версии показан пример разбора вымышленных чатов.",
  };
}

export function demoApplyMemories(
  vault: VaultSnapshot,
  items: ApprovedHarvestItem[],
): HarvestApplyResult {
  const result = { addedNotes: 0, createdTopics: 0, skippedDuplicates: 0 };
  // Stage the demo batch so invalid or stale selections leave the preview intact.
  const next = structuredClone(vault);
  for (const item of items) {
    const title = item.title.trim();
    const body = item.body.trim();
    if (!title || [...title].length > 90 || !body)
      throw new Error("Проверьте заголовок и текст каждой карточки.");
    let topic: Topic | undefined;
    if (item.topicId) {
      topic = next.topics.find((t) => t.id === item.topicId);
      if (!topic) throw new Error("Выбранная тема недоступна.");
    } else {
      const name = item.newTopicTitle?.trim();
      if (!name) throw new Error("Выберите тему для каждой карточки.");
      topic = next.topics.find(
        (t) => t.title.trim().toLowerCase() === name.toLowerCase(),
      );
      if (!topic) {
        topic = demoCreateTopic(next, name, "Мои темы", "layers", false);
        result.createdTopics++;
      }
    }
    if (topic.notes.some((note) => note.title === title)) {
      result.skippedDuplicates++;
      continue;
    }
    const time = new Date().toISOString();
    topic.notes.unshift({
      id: crypto.randomUUID(),
      topic_id: topic.id,
      title,
      body,
      source: item.sourceLabel,
      created_at: time,
      updated_at: time,
    });
    topic.updated_at = time;
    topic.unread++;
    result.addedNotes++;
  }
  vault.topics = next.topics;
  return result;
}
