import { DEFAULT_VAULT_DIR } from "../config/brand";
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
