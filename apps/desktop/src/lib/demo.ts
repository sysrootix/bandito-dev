import type {
  DiscoveredTool,
  DiscoveryReport,
  GranolaImportReport,
  CloudSessionStatus,
  CloudSyncResult,
} from "./model";
import { DEFAULT_CLOUD_SERVER, DEFAULT_VAULT_DIR } from "../config/brand";
import type { SecretMeta, SyncStatus, Topic, VaultSnapshot } from "./model";

const now = Date.now();
const ago = (minutes: number) => new Date(now - minutes * 60000).toISOString();
type Entry = [title: string, body: string, source: string, minutes: number];
function topic(
  id: string,
  title: string,
  group: string,
  icon: string,
  icon_bg: string,
  summary: string,
  entries: Entry[],
  tasks: string[],
  unread = 0,
): Topic {
  return {
    id,
    title,
    group,
    icon,
    icon_bg,
    subtitle: entries[0][0],
    summary,
    unread,
    private_by_default: id === "home",
    updated_at: ago(entries[0][3]),
    notes: entries.map(([title, body, source, minutes], index) => ({
      id: id + "-n" + index,
      topic_id: id,
      title,
      body,
      source,
      created_at: ago(minutes),
      updated_at: ago(minutes),
    })),
    tasks: tasks.map((text, i) => ({
      id: id + "-t" + i,
      text,
      done: false,
      source: "Вручную",
    })),
  };
}
const topics = [
  topic(
    "studio",
    "Дизайн-студия",
    "Работа",
    "layers",
    "orange",
    "Команда собирает новый сайт студии. Для главной выбрали крупную типографику и три истории о проектах.",
    [
      [
        "Итоги созвона по сайту",
        "Выбрали три кейса для главной страницы. К пятнице подготовим тексты и обложки, а в понедельник покажем первый экран команде.",
        "Granola",
        24,
      ],
      [
        "Черновик структуры сайта",
        "Главная, избранные проекты, команда и контакты. На главной оставляем короткий рассказ о студии.",
        "Apple Notes",
        3200,
      ],
    ],
    [
      "Подготовить обложки для трёх кейсов",
      "Собрать обратную связь по главной",
    ],
    2,
  ),
  topic(
    "research",
    "Исследования",
    "Работа",
    "scan",
    "blue",
    "Изучаем, как люди возвращаются к своим заметкам. На следующей неделе запланированы ещё два интервью.",
    [
      [
        "Вопросы для интервью",
        "Как вы находите давнюю заметку? Когда в последний раз пригодилась запись со встречи?",
        "PDF",
        1600,
      ],
    ],
    ["Назначить два интервью"],
  ),
  topic(
    "calls",
    "Созвоны",
    "Работа",
    "🎙",
    "teal",
    "Итоги встреч и следующие шаги.",
    [
      [
        "Встреча команды",
        "Договорились собрать отзывы о сайте.",
        "Granola",
        180,
      ],
    ],
    [],
  ),
  topic(
    "ideas",
    "Идеи и находки",
    "Личное",
    "lightbulb",
    "amber",
    "Небольшие наблюдения и идеи, к которым хочется вернуться.",
    [
      [
        "Идея для личного архива",
        "Собирать по одному наблюдению в конце недели. Добавлять фотографию и пару строк о том, что запомнилось.",
        "Telegram",
        83,
      ],
    ],
    [],
    1,
  ),
  topic(
    "journeys",
    "Путешествия",
    "Личное",
    "compass",
    "teal",
    "Планируем выходные у моря. Уже есть маршрут на два дня и список вещей в дорогу.",
    [
      [
        "Маршрут на выходные",
        "В субботу — утренняя электричка и прогулка по набережной. В воскресенье — маяк и обратная дорога.",
        "Apple Notes",
        190,
      ],
    ],
    ["Проверить расписание электричек"],
  ),
  topic(
    "home",
    "Дом и личное",
    "Личное",
    "house",
    "lilac",
    "Домашние дела и записи для себя. Доступ к этой теме можно настроить отдельно.",
    [
      [
        "Список для мастерской",
        "Для рабочей полки нужны два кронштейна, масло для дерева и новая кисть.",
        "Вручную",
        3100,
      ],
    ],
    ["Заказать кронштейны"],
  ),
];
export function makeDemo(): VaultSnapshot {
  const settings = {
    ai_connections: ["Claude", "ChatGPT", "Gemini", "Локально"].map(
      (name, i) => ({
        id: ["claude", "chatgpt", "gemini", "local"][i],
        name,
        icon: "",
        color: "",
        enabled: true,
        description: [
          "Помощник Anthropic",
          "Помощник OpenAI",
          "Помощник Google",
          "Поиск на вашем устройстве",
        ][i],
        allowed_topics: topics
          .filter((t) => i === 3 || !t.private_by_default)
          .map((t) => t.id),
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
  const calls = vault.topics.find((t) => t.id === "calls")!;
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
