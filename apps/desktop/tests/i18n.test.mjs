import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

registerHooks({
  resolve(specifier, context, nextResolve) {
    if (specifier === "./i18nExtra") {
      return nextResolve("./i18nExtra.ts", context);
    }
    return nextResolve(specifier, context);
  },
});

const {
  dictionaries,
  formatLocaleTag,
  LOCALE_STORAGE_KEY,
  SUPPORTED_LOCALES,
  tr,
} = await import("../src/lib/i18n.ts");

function extractPlaceholders(text) {
  return [...text.matchAll(/\{(\w+)\}/g)]
    .map((match) => match[1])
    .sort();
}

function withGlobals(t, overrides) {
  const previous = new Map();
  for (const [key, value] of Object.entries(overrides)) {
    previous.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
    Object.defineProperty(globalThis, key, {
      configurable: true,
      writable: true,
      value,
    });
  }
  t.after(() => {
    for (const [key, desc] of previous.entries()) {
      if (desc) Object.defineProperty(globalThis, key, desc);
      else delete globalThis[key];
    }
  });
}

function memoryStorage(initial = {}) {
  const store = new Map(Object.entries(initial));
  return {
    store,
    api: {
      getItem: (key) => (store.has(key) ? store.get(key) : null),
      setItem: (key, value) => store.set(key, String(value)),
      removeItem: (key) => store.delete(key),
    },
  };
}

test("all 7 language dictionaries have 100% key parity, non-empty values, and matching placeholders", () => {
  assert.deepEqual(
    [...SUPPORTED_LOCALES],
    ["ru", "en", "es", "de", "fr", "zh", "ja"],
  );

  const ruKeys = Object.keys(dictionaries.ru).sort();
  assert.ok(ruKeys.length > 0, "RU dictionary must not be empty");

  for (const locale of SUPPORTED_LOCALES) {
    const dict = dictionaries[locale];
    assert.ok(dict, `Dictionary for ${locale} must exist`);
    const keys = Object.keys(dict).sort();
    assert.deepEqual(
      keys,
      ruKeys,
      `${locale.toUpperCase()} dictionary must have identical keys to RU`,
    );

    for (const key of ruKeys) {
      const val = dict[key];
      assert.equal(
        typeof val,
        "string",
        `${locale.toUpperCase()} value for ${key} must be string`,
      );
      assert.ok(
        val.trim().length > 0,
        `${locale.toUpperCase()} value for ${key} must not be empty`,
      );
      assert.deepEqual(
        extractPlaceholders(val),
        extractPlaceholders(dictionaries.ru[key]),
        `Placeholders for ${key} must match between RU and ${locale.toUpperCase()}`,
      );
    }
  }
});

test("formatLocaleTag returns BCP-47 tags for all 7 locales", () => {
  assert.equal(formatLocaleTag("ru"), "ru-RU");
  assert.equal(formatLocaleTag("en"), "en-US");
  assert.equal(formatLocaleTag("es"), "es-ES");
  assert.equal(formatLocaleTag("de"), "de-DE");
  assert.equal(formatLocaleTag("fr"), "fr-FR");
  assert.equal(formatLocaleTag("zh"), "zh-CN");
  assert.equal(formatLocaleTag("ja"), "ja-JP");
});

test("detectDefaultLocale detects all 7 navigator.language prefixes, respects saved preference, and falls back to en", async (t) => {
  const storage = memoryStorage();
  withGlobals(t, {
    localStorage: storage.api,
    navigator: { language: "en-US", languages: ["en-US"] },
  });

  const cases = [
    ["ru-RU", "ru", "Память"],
    ["en-US", "en", "Memory"],
    ["es-ES", "es", "Memoria"],
    ["de-DE", "de", "Speicher"],
    ["fr-FR", "fr", "Mémoire"],
    ["zh-CN", "zh", "记忆"],
    ["ja-JP", "ja", "メモリ"],
    ["pt-BR", "en", "Memory"],
  ];

  for (const [navLang, expectedLocale, expectedNavMemory] of cases) {
    storage.api.removeItem(LOCALE_STORAGE_KEY);
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      writable: true,
      value: { language: navLang, languages: [navLang] },
    });
    const mod = await import(`../src/lib/i18n.ts?detect-${navLang}`);
    assert.equal(
      mod.detectDefaultLocale(),
      expectedLocale,
      `Expected ${navLang} -> ${expectedLocale}`,
    );
    assert.equal(mod.getLocale(), expectedLocale);
    assert.equal(mod.t("nav.memory"), expectedNavMemory);
  }

  // Saved preference overrides OS language
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    writable: true,
    value: { language: "en-US", languages: ["en-US"] },
  });
  storage.api.setItem(LOCALE_STORAGE_KEY, "ja");
  const modSaved = await import("../src/lib/i18n.ts?saved-ja");
  assert.equal(modSaved.detectDefaultLocale(), "ja");

  // Invalid stored value falls back to navigator.language
  storage.api.setItem(LOCALE_STORAGE_KEY, "xx");
  assert.equal(modSaved.detectDefaultLocale(), "en");
});

test("tr() resolves translations across all 7 languages and falls back to English for unknown phrases", () => {
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "ru"), "Автосбор памяти");
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "en"), "Auto-harvest memory");
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "es"), "Recopilación automática");
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "de"), "Automatisches Sammeln");
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "fr"), "Collecte automatique");
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "zh"), "自动收集记忆");
  assert.equal(tr("Автосбор памяти", "Auto-harvest memory", "ja"), "メモリの自動収集");

  // Unknown phrase falls back cleanly to English for non-Russian locales
  assert.equal(tr("Неизвестно", "Some dynamic runtime string", "ru"), "Неизвестно");
  assert.equal(tr("Неизвестно", "Some dynamic runtime string", "de"), "Some dynamic runtime string");
  assert.equal(tr("Неизвестно", "Some dynamic runtime string", "ja"), "Some dynamic runtime string");
});

test("setLocale persists to localStorage, notifies subscribers, and interpolates parameters", async (t) => {
  const storage = memoryStorage();
  withGlobals(t, {
    localStorage: storage.api,
    navigator: { language: "ru-RU", languages: ["ru-RU"] },
  });

  const i18n = await import("../src/lib/i18n.ts?switch");
  assert.equal(i18n.getLocale(), "ru");

  let notifications = 0;
  const unsubscribe = i18n.subscribeLocale(() => {
    notifications += 1;
  });

  i18n.setLocale("en");
  assert.equal(i18n.getLocale(), "en");
  assert.equal(storage.store.get(LOCALE_STORAGE_KEY), "en");
  assert.equal(notifications, 1);

  // Setting the same locale does not fire redundant notifications
  i18n.setLocale("en");
  assert.equal(notifications, 1);

  assert.equal(i18n.t("auth.title", { app: "Bandito" }), "Bandito Account");
  assert.equal(
    i18n.t("memory.allTasksCount", { count: 7 }),
    "All 7",
  );

  i18n.setLocale("es");
  assert.equal(notifications, 2);
  assert.equal(i18n.t("auth.title", { app: "Bandito" }), "Cuenta de Bandito");

  i18n.setLocale("ja");
  assert.equal(notifications, 3);
  assert.equal(i18n.t("auth.title", { app: "Bandito" }), "Bandito アカウント");

  unsubscribe();

  // Persisted value survives a fresh module reload
  i18n.setLocale("de");
  const reloaded = await import("../src/lib/i18n.ts?reloaded");
  assert.equal(reloaded.getLocale(), "de");
  assert.equal(reloaded.t("settings.tabs.models"), "KI-Modelle");
});
