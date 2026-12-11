import { useCallback, useSyncExternalStore } from "react";
import { extraDictionaries, extraPhrases } from "./i18nExtra";

export type Locale = "ru" | "en" | "es" | "de" | "fr" | "zh" | "ja";

export const LOCALE_STORAGE_KEY = "bandito.locale";
export const SUPPORTED_LOCALES: readonly Locale[] = [
  "ru",
  "en",
  "es",
  "de",
  "fr",
  "zh",
  "ja",
];

const ru = {
  // Sidebar navigation
  "nav.memory": "Память",
  "nav.tasks": "Задачи",
  "nav.mail": "Почта",
  "nav.calendar": "Календарь",
  "nav.connections": "Связи",
  "nav.usage": "Использование",
  "nav.passwords": "Пароли",
  "nav.settings": "Настройки",
  "nav.guide": "Гид",

  // Settings
  "settings.title": "Настройки",
  "settings.tabs.profile": "Профиль",
  "settings.tabs.appearance": "Внешний вид и звуки",
  "settings.tabs.storage": "Хранилище и копии",
  "settings.tabs.models": "Модели ИИ",
  "settings.tabs.language": "Язык",
  "settings.language.title": "Язык интерфейса",
  "settings.language.description":
    "Переключение применяется сразу ко всему приложению без перезапуска.",
  "settings.language.label": "Язык",
  "settings.language.ru": "Русский",
  "settings.language.en": "English",
  "settings.language.es": "Español",
  "settings.language.de": "Deutsch",
  "settings.language.fr": "Français",
  "settings.language.zh": "中文",
  "settings.language.ja": "日本語",

  // Common actions
  "common.save": "Сохранить",
  "common.cancel": "Отмена",
  "common.connect": "Подключить",
  "common.disconnect": "Отключить",
  "common.sync": "Синхронизировать",
  "common.delete": "Удалить",
  "common.update": "Обновить",
  "common.whatsNew": "Что нового",
  "common.reportIssue": "Сообщить о проблеме",
  "common.retry": "Повторить",
  "common.send": "Отправить",
  "common.sendShortcut": "Отправить · Enter",
  "common.close": "Закрыть",
  "common.search": "Поиск",

  // Auth screen
  "auth.title": "Аккаунт {app}",
  "auth.introDesktop": "Войдите, чтобы синхронизировать заметки и задачи.",
  "auth.introWeb":
    "В браузере аккаунт работает в деморежиме до закрытия страницы.",
  "auth.tabsLabel": "Аккаунт",
  "auth.tabSignIn": "Вход",
  "auth.tabSignUp": "Регистрация",
  "auth.emailLabel": "Почта",
  "auth.emailPlaceholder": "name@example.com",
  "auth.passwordLabel": "Пароль",
  "auth.passwordGenerate": "Сгенерировать пароль",
  "auth.passwordPlaceholderNew": "От 8 символов",
  "auth.passwordPlaceholderCurrent": "Введите пароль",
  "auth.passwordShow": "Показать пароль",
  "auth.passwordHide": "Скрыть пароль",
  "auth.passwordGeneratedCopied": "Надёжный пароль создан и скопирован",
  "auth.passwordGeneratedManual":
    "Пароль создан. Скопируйте его из поля вручную.",
  "auth.nameLabel": "Имя",
  "auth.nameOptional": "по желанию",
  "auth.namePlaceholder": "Как к вам обращаться",
  "auth.submitSignIn": "Войти",
  "auth.submitSignUp": "Создать аккаунт",
  "auth.submitSignInPending": "Входим…",
  "auth.submitSignUpPending": "Создаём аккаунт…",
  "auth.serverToggle": "Изменить адрес сервера",
  "auth.serverLabel": "Адрес сервера",
  "auth.errorInvalidEmail": "Введите почту в формате name@example.com.",
  "auth.errorEmptyPassword": "Введите пароль.",
  "auth.errorShortPassword":
    "Для регистрации нужен пароль из 8 символов или длиннее.",
  "auth.errorLongPassword": "Пароль слишком длинный.",
  "auth.errorLongName": "Сократите имя профиля.",
  "auth.errorInvalidServer":
    "Укажите HTTPS-адрес сервера. Для локального сервера подойдёт HTTP.",
  "auth.showcaseHeadline": "Одна память на всех ваших устройствах",
  "auth.showcaseLocalGitHub": "Локальная память + GitHub",
  "auth.showcaseAgents": "Claude · Codex · Gemini",
  "auth.showcaseApps": "Почта · Календарь · Сейф",
  "auth.showcaseDevices": "MacBook · iPhone · Windows · Cloud",
  "auth.trustLabel": "Возможности",
  "auth.trustEncryption": "Локальное шифрование",
  "auth.trustSync": "Git & Cloud",
  "auth.trustAgents": "Codex · Claude · Gemini",
  "auth.devicesTitle": "Устройства аккаунта",
  "auth.devicesEmpty": "Список устройств пока недоступен.",
  "auth.deviceFallback": "Устройство",
  "auth.deviceCurrent": "текущее",
  "auth.syncLast": "Последняя синхронизация · {time}",
  "auth.syncReady": "Готово к синхронизации",
  "auth.accountProfileAria": "Профиль аккаунта · {title}",
  "auth.signedIn": "Вход выполнен",
  "auth.soundSoft": "Мягкий",
  "auth.soundMechanical": "Механика",
  "auth.soundGlass": "Стекло",
  "auth.soundOff": "Выкл",

  // Memory Hub & Overview
  "memory.tabsLabel": "Память",
  "memory.tabOverview": "Обзор",
  "memory.tabNotes": "Все заметки",
  "memory.tabChat": "Диалог",
  "memory.askMemory": "Спросить у памяти",
  "memory.heroPromptPrefix": "Что у вас",
  "memory.heroPromptAccent": "на уме?",
  "memory.statNoteOne": "заметка",
  "memory.statNoteFew": "заметки",
  "memory.statNoteMany": "заметок",
  "memory.statTaskOne": "задача",
  "memory.statTaskFew": "задачи",
  "memory.statTaskMany": "задач",
  "memory.statMeetingOne": "встреча",
  "memory.statMeetingFew": "встречи",
  "memory.statMeetingMany": "встреч",
  "memory.statMeetingsEmpty": "— встреч",
  "memory.statToday": "сегодня",
  "memory.recentTitle": "Недавняя память",
  "memory.allNotes": "Все заметки",
  "memory.emptySource": "Заметок из этого источника пока нет.",
  "memory.emptyVault": "Сохраните первую мысль в памяти.",
  "memory.writeThought": "Записать мысль",
  "memory.clearSamples": "Очистить примеры",
  "memory.samplesCleared": "Примеры очищены",
  "memory.todayFocus": "Сегодня в фокусе",
  "memory.openCalendar": "Открыть календарь",
  "memory.meetings": "Встречи",
  "memory.noMeetingsToday": "Предстоящих встреч сегодня нет.",
  "memory.loadingCalendar": "Загружаю календарь…",
  "memory.allDay": "Весь день",
  "memory.prepare": "Подготовиться",
  "memory.preparePrompt":
    "Помоги подготовиться к встрече «{title}» {date}. Найди связанные заметки и открытые задачи.",
  "memory.openTasks": "Открытые задачи",
  "memory.allTasksCount": "Все {count}",
  "memory.allTasksDone": "Все задачи выполнены.",
  "memory.completeTaskAria": "Выполнить задачу «{text}»",
  "memory.deleteTaskAria": "Удалить задачу «{text}»",
  "memory.harvestChats": "Собрать из чатов",
  "memory.connectGitHub": "Подключить GitHub",
  "memory.toolsAria": "Инструменты памяти",
  "memory.quickSearch": "Быстрый поиск",
  "memory.connections": "Подключения",
  "memory.guide": "Гид",
  "memory.composerAskAria": "Вопрос к памяти",
  "memory.composerSaveAria": "Новая мысль",
  "memory.composerPlaceholderSave": "Что хотите запомнить?",
  "memory.composerPlaceholderOverview":
    "Спросите у памяти, найдите заметку или запишите мысль…",
  "memory.composerPlaceholderChat": "Спросите у памяти…",
  "memory.modeGroupAria": "Действие",
  "memory.modeAsk": "Вопрос",
  "memory.modeSave": "Записать мысль",
  "memory.scopeAskLabel": "Область вопроса",
  "memory.scopeSaveLabel": "Тема для записи",
  "memory.scopeAllMemory": "Вся память",
  "memory.noTopics": "Нет тем",
  "memory.removeFile": "Убрать файл",
  "memory.attachFile": "Прикрепить текстовый файл",
  "memory.attachInvalid":
    "Выберите текстовый файл до 1 МБ (.txt, .md, .csv).",
  "memory.attachReadError": "Не удалось прочитать файл.",
  "memory.dictateStart": "Диктовать",
  "memory.dictateStop": "Остановить диктовку",
  "memory.voiceStarting": "Включаю микрофон…",
  "memory.voiceStopping": "Распознаю речь…",
  "memory.voiceListening": "Слушаю… нажмите ещё раз, чтобы остановить",
  "memory.voicePermissionError":
    "Разрешите {app} доступ к микрофону и распознаванию речи в «Системные настройки → Конфиденциальность и безопасность».",
  "memory.voiceNotRecognized":
    "Речь не распознана. Попробуйте продиктовать ещё раз.",
  "memory.voiceStartError": "Не удалось включить микрофон.",
  "memory.liveSearchAria": "Живой поиск",
  "memory.liveSearchTitle": "Найдено в памяти",
  "memory.liveSearchClose": "Закрыть результаты",
  "memory.liveSearchEmpty":
    "Совпадений нет. Нажмите Enter, чтобы задать вопрос.",
  "memory.composerHintSave": "Запись в память",
  "memory.thinkingCodex": "Codex ищет в памяти и думает…",
  "memory.thinkingClaude": "Claude думает…",
  "memory.thinkingGemini": "Gemini думает…",
  "memory.thinkingLocal": "Ищу в вашей памяти…",
  "memory.savedToTopic": "Запись сохранена в теме «{topic}».",
  "memory.savedStep": "Добавил заметку в выбранную тему.",
  "memory.answeredByAi": "Ответ подготовил {provider} по доступным темам.",
  "memory.answeredLocally": "Ответ получен с помощью локального поиска.",
  "memory.answerErrorStep": "Не удалось получить ответ.",
  "memory.manualSource": "Вручную",
} as const;

export type TranslationKey = keyof typeof ru;
export type TranslationParams = Record<string, string | number>;

const en: Record<TranslationKey, string> = {
  // Sidebar navigation
  "nav.memory": "Memory",
  "nav.tasks": "Tasks",
  "nav.mail": "Mail",
  "nav.calendar": "Calendar",
  "nav.connections": "Connections",
  "nav.usage": "Usage",
  "nav.passwords": "Passwords",
  "nav.settings": "Settings",
  "nav.guide": "Guide",

  // Settings
  "settings.title": "Settings",
  "settings.tabs.profile": "Profile",
  "settings.tabs.appearance": "Appearance & Sounds",
  "settings.tabs.storage": "Storage & Backups",
  "settings.tabs.models": "AI Models",
  "settings.tabs.language": "Language",
  "settings.language.title": "Interface Language",
  "settings.language.description":
    "Applies immediately across the entire app with no restart required.",
  "settings.language.label": "Language",
  "settings.language.ru": "Русский",
  "settings.language.en": "English",
  "settings.language.es": "Español",
  "settings.language.de": "Deutsch",
  "settings.language.fr": "Français",
  "settings.language.zh": "中文",
  "settings.language.ja": "日本語",

  // Common actions
  "common.save": "Save",
  "common.cancel": "Cancel",
  "common.connect": "Connect",
  "common.disconnect": "Disconnect",
  "common.sync": "Sync",
  "common.delete": "Delete",
  "common.update": "Update",
  "common.whatsNew": "What's New",
  "common.reportIssue": "Report an Issue",
  "common.retry": "Retry",
  "common.send": "Send",
  "common.sendShortcut": "Send · Enter",
  "common.close": "Close",
  "common.search": "Search",

  // Auth screen
  "auth.title": "{app} Account",
  "auth.introDesktop": "Sign in to sync your notes and tasks.",
  "auth.introWeb":
    "In the browser, your account runs in demo mode until you close the page.",
  "auth.tabsLabel": "Account",
  "auth.tabSignIn": "Sign in",
  "auth.tabSignUp": "Sign up",
  "auth.emailLabel": "Email",
  "auth.emailPlaceholder": "name@example.com",
  "auth.passwordLabel": "Password",
  "auth.passwordGenerate": "Generate password",
  "auth.passwordPlaceholderNew": "At least 8 characters",
  "auth.passwordPlaceholderCurrent": "Enter password",
  "auth.passwordShow": "Show password",
  "auth.passwordHide": "Hide password",
  "auth.passwordGeneratedCopied": "Strong password generated and copied",
  "auth.passwordGeneratedManual":
    "Password generated. Copy it from the field manually.",
  "auth.nameLabel": "Name",
  "auth.nameOptional": "optional",
  "auth.namePlaceholder": "How should we call you",
  "auth.submitSignIn": "Sign in",
  "auth.submitSignUp": "Create account",
  "auth.submitSignInPending": "Signing in…",
  "auth.submitSignUpPending": "Creating account…",
  "auth.serverToggle": "Change server address",
  "auth.serverLabel": "Server address",
  "auth.errorInvalidEmail": "Enter an email in the format name@example.com.",
  "auth.errorEmptyPassword": "Enter your password.",
  "auth.errorShortPassword":
    "Use a password of at least 8 characters to sign up.",
  "auth.errorLongPassword": "Password is too long.",
  "auth.errorLongName": "Please shorten your profile name.",
  "auth.errorInvalidServer":
    "Enter an HTTPS server address. HTTP is allowed for a local server.",
  "auth.showcaseHeadline": "One memory across all your devices",
  "auth.showcaseLocalGitHub": "Local memory + GitHub",
  "auth.showcaseAgents": "Claude · Codex · Gemini",
  "auth.showcaseApps": "Mail · Calendar · Vault",
  "auth.showcaseDevices": "MacBook · iPhone · Windows · Cloud",
  "auth.trustLabel": "Capabilities",
  "auth.trustEncryption": "Local encryption",
  "auth.trustSync": "Git & Cloud",
  "auth.trustAgents": "Codex · Claude · Gemini",
  "auth.devicesTitle": "Account devices",
  "auth.devicesEmpty": "Device list is not available yet.",
  "auth.deviceFallback": "Device",
  "auth.deviceCurrent": "current",
  "auth.syncLast": "Last synced · {time}",
  "auth.syncReady": "Ready to sync",
  "auth.accountProfileAria": "Account profile · {title}",
  "auth.signedIn": "Signed in",
  "auth.soundSoft": "Soft",
  "auth.soundMechanical": "Mechanical",
  "auth.soundGlass": "Glass",
  "auth.soundOff": "Off",

  // Memory Hub & Overview
  "memory.tabsLabel": "Memory",
  "memory.tabOverview": "Overview",
  "memory.tabNotes": "All Notes",
  "memory.tabChat": "Chat",
  "memory.askMemory": "Ask memory",
  "memory.heroPromptPrefix": "What's on",
  "memory.heroPromptAccent": "your mind?",
  "memory.statNoteOne": "note",
  "memory.statNoteFew": "notes",
  "memory.statNoteMany": "notes",
  "memory.statTaskOne": "task",
  "memory.statTaskFew": "tasks",
  "memory.statTaskMany": "tasks",
  "memory.statMeetingOne": "meeting",
  "memory.statMeetingFew": "meetings",
  "memory.statMeetingMany": "meetings",
  "memory.statMeetingsEmpty": "— meetings",
  "memory.statToday": "today",
  "memory.recentTitle": "Recent Memory",
  "memory.allNotes": "All Notes",
  "memory.emptySource": "No notes from this source yet.",
  "memory.emptyVault": "Save your first thought to memory.",
  "memory.writeThought": "Save thought",
  "memory.clearSamples": "Clear samples",
  "memory.samplesCleared": "Sample notes cleared",
  "memory.todayFocus": "Today's Focus",
  "memory.openCalendar": "Open calendar",
  "memory.meetings": "Meetings",
  "memory.noMeetingsToday": "No upcoming meetings today.",
  "memory.loadingCalendar": "Loading calendar…",
  "memory.allDay": "All day",
  "memory.prepare": "Prepare",
  "memory.preparePrompt":
    'Help me prepare for the meeting "{title}" on {date}. Find related notes and open tasks.',
  "memory.openTasks": "Open Tasks",
  "memory.allTasksCount": "All {count}",
  "memory.allTasksDone": "All tasks are done.",
  "memory.completeTaskAria": 'Complete task "{text}"',
  "memory.deleteTaskAria": 'Delete task "{text}"',
  "memory.harvestChats": "Harvest chats",
  "memory.connectGitHub": "Connect GitHub",
  "memory.toolsAria": "Memory tools",
  "memory.quickSearch": "Quick Search",
  "memory.connections": "Connections",
  "memory.guide": "Guide",
  "memory.composerAskAria": "Ask memory",
  "memory.composerSaveAria": "New thought",
  "memory.composerPlaceholderSave": "What do you want to remember?",
  "memory.composerPlaceholderOverview":
    "Ask memory, find a note, or jot down a thought…",
  "memory.composerPlaceholderChat": "Ask memory…",
  "memory.modeGroupAria": "Action",
  "memory.modeAsk": "Ask",
  "memory.modeSave": "Save thought",
  "memory.scopeAskLabel": "Question scope",
  "memory.scopeSaveLabel": "Topic to save into",
  "memory.scopeAllMemory": "All memory",
  "memory.noTopics": "No topics",
  "memory.removeFile": "Remove file",
  "memory.attachFile": "Attach text file",
  "memory.attachInvalid": "Choose a text file up to 1 MB (.txt, .md, .csv).",
  "memory.attachReadError": "Failed to read file.",
  "memory.dictateStart": "Dictate",
  "memory.dictateStop": "Stop dictation",
  "memory.voiceStarting": "Starting microphone…",
  "memory.voiceStopping": "Transcribing speech…",
  "memory.voiceListening": "Listening… click again to stop",
  "memory.voicePermissionError":
    "Allow {app} access to Microphone and Speech Recognition in System Settings → Privacy & Security.",
  "memory.voiceNotRecognized":
    "Speech was not recognized. Try dictating again.",
  "memory.voiceStartError": "Could not start microphone.",
  "memory.liveSearchAria": "Live search",
  "memory.liveSearchTitle": "Found in memory",
  "memory.liveSearchClose": "Close results",
  "memory.liveSearchEmpty": "No matches. Press Enter to ask a question.",
  "memory.composerHintSave": "Saving to memory",
  "memory.thinkingCodex": "Codex is searching memory and thinking…",
  "memory.thinkingClaude": "Claude is thinking…",
  "memory.thinkingGemini": "Gemini is thinking…",
  "memory.thinkingLocal": "Searching your memory…",
  "memory.savedToTopic": 'Note saved to "{topic}".',
  "memory.savedStep": "Added note to the selected topic.",
  "memory.answeredByAi": "Answered by {provider} across accessible topics.",
  "memory.answeredLocally": "Answered using local search.",
  "memory.answerErrorStep": "Failed to get an answer.",
  "memory.manualSource": "Manual",
};

export const dictionaries: Record<Locale, Record<TranslationKey, string>> = {
  ru,
  en,
  ...extraDictionaries,
};

const LOCALE_SET = new Set<string>(SUPPORTED_LOCALES);

function isLocale(value: unknown): value is Locale {
  return typeof value === "string" && LOCALE_SET.has(value);
}

const LOCALE_TAGS: Record<Locale, string> = {
  ru: "ru-RU",
  en: "en-US",
  es: "es-ES",
  de: "de-DE",
  fr: "fr-FR",
  zh: "zh-CN",
  ja: "ja-JP",
};

export function detectDefaultLocale(): Locale {
  try {
    const saved = globalThis.localStorage?.getItem(LOCALE_STORAGE_KEY);
    if (isLocale(saved)) return saved;
  } catch {
    // Storage may be unavailable in restricted contexts.
  }

  const lang =
    globalThis.navigator?.language ?? globalThis.navigator?.languages?.[0];
  if (typeof lang === "string") {
    const match = lang.trim().match(/^(ru|en|es|de|fr|zh|ja)\b/i);
    if (match) {
      return match[1].toLowerCase() as Locale;
    }
  }

  return "en";
}

let currentLocale: Locale | null = null;
const listeners = new Set<() => void>();

function syncDocumentLang(locale: Locale) {
  try {
    if (typeof document !== "undefined" && document.documentElement) {
      document.documentElement.lang = locale;
    }
  } catch {
    // Ignore in non-DOM environments.
  }
}

function notify() {
  for (const listener of listeners) listener();
}

export function getLocale(): Locale {
  if (currentLocale === null) {
    currentLocale = detectDefaultLocale();
    syncDocumentLang(currentLocale);
  }
  return currentLocale;
}

export function setLocale(next: Locale): Locale {
  if (!isLocale(next)) return getLocale();
  const changed = currentLocale !== next;
  currentLocale = next;
  try {
    globalThis.localStorage?.setItem(LOCALE_STORAGE_KEY, next);
  } catch {
    // Keep in-memory locale even when storage is unavailable.
  }
  syncDocumentLang(next);
  if (changed) notify();
  return next;
}

export function subscribeLocale(listener: () => void): () => void {
  listeners.add(listener);
  const onStorage = (event: StorageEvent) => {
    if (event.key !== LOCALE_STORAGE_KEY) return;
    const next = isLocale(event.newValue)
      ? event.newValue
      : detectDefaultLocale();
    if (next !== currentLocale) {
      currentLocale = next;
      syncDocumentLang(next);
      notify();
    }
  };
  const hasWindow = typeof globalThis.window?.addEventListener === "function";
  if (hasWindow) globalThis.window.addEventListener("storage", onStorage);
  return () => {
    listeners.delete(listener);
    if (hasWindow) globalThis.window.removeEventListener("storage", onStorage);
  };
}

export function useLocale(): Locale {
  return useSyncExternalStore(subscribeLocale, getLocale, getLocale);
}

export function formatLocaleTag(locale: Locale): string {
  return LOCALE_TAGS[locale] ?? "en-US";
}

function interpolate(template: string, params?: TranslationParams): string {
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (match, key) =>
    Object.prototype.hasOwnProperty.call(params, key)
      ? String(params[key])
      : match,
  );
}

export function t(
  key: TranslationKey,
  params?: TranslationParams,
  localeOverride?: Locale,
): string {
  const active = localeOverride ?? getLocale();
  const template =
    dictionaries[active][key] ??
    dictionaries.en[key] ??
    dictionaries.ru[key] ??
    key;
  return interpolate(template, params);
}

export function tr(ru: string, en: string, localeOverride?: Locale): string {
  const active = localeOverride ?? getLocale();
  if (active === "ru") return ru;
  if (active === "en") return en;
  return extraPhrases[active][en] ?? en;
}

export function useI18n() {
  const locale = useLocale();
  const translate = useCallback(
    (key: TranslationKey, params?: TranslationParams) =>
      t(key, params, locale),
    [locale],
  );
  const pick = useCallback(
    (ru: string, en: string) => tr(ru, en, locale),
    [locale],
  );
  return {
    locale,
    isEn: locale === "en",
    setLocale,
    t: translate,
    tr: pick,
  };
}
