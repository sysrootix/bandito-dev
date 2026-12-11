import assert from "node:assert/strict";
import test from "node:test";
import { dictionaries, LOCALE_STORAGE_KEY } from "../src/lib/i18n.ts";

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

test("RU and EN dictionaries have 100% key parity, non-empty values, and matching placeholders", () => {
  const ruKeys = Object.keys(dictionaries.ru).sort();
  const enKeys = Object.keys(dictionaries.en).sort();

  assert.ok(ruKeys.length > 0, "RU dictionary must not be empty");
  assert.deepEqual(enKeys, ruKeys, "RU and EN dictionaries must have identical keys");

  for (const key of ruKeys) {
    const ruVal = dictionaries.ru[key];
    const enVal = dictionaries.en[key];
    assert.equal(typeof ruVal, "string", `RU value for ${key} must be string`);
    assert.equal(typeof enVal, "string", `EN value for ${key} must be string`);
    assert.ok(ruVal.trim().length > 0, `RU value for ${key} must not be empty`);
    assert.ok(enVal.trim().length > 0, `EN value for ${key} must not be empty`);
    assert.deepEqual(
      extractPlaceholders(enVal),
      extractPlaceholders(ruVal),
      `Placeholders for ${key} must match between RU and EN`,
    );
  }
});

test("detectDefaultLocale respects saved preference and falls back to navigator.language", async (t) => {
  const storage = memoryStorage();
  withGlobals(t, {
    localStorage: storage.api,
    navigator: { language: "en-US", languages: ["en-US"] },
  });

  const i18nEn = await import("../src/lib/i18n.ts?en-default");
  assert.equal(i18nEn.detectDefaultLocale(), "en");
  assert.equal(i18nEn.getLocale(), "en");
  assert.equal(i18nEn.t("nav.memory"), "Memory");

  // Saved Russian preference overrides English OS language
  storage.api.setItem(LOCALE_STORAGE_KEY, "ru");
  assert.equal(i18nEn.detectDefaultLocale(), "ru");

  // Invalid stored value falls back to navigator.language
  storage.api.setItem(LOCALE_STORAGE_KEY, "fr");
  assert.equal(i18nEn.detectDefaultLocale(), "en");

  // Non-English OS language defaults to Russian
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    writable: true,
    value: { language: "ru-RU", languages: ["ru-RU"] },
  });
  storage.api.removeItem(LOCALE_STORAGE_KEY);
  const i18nRu = await import("../src/lib/i18n.ts?ru-default");
  assert.equal(i18nRu.detectDefaultLocale(), "ru");
  assert.equal(i18nRu.getLocale(), "ru");
  assert.equal(i18nRu.t("nav.memory"), "Память");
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

  i18n.setLocale("ru");
  assert.equal(notifications, 2);
  assert.equal(i18n.t("auth.title", { app: "Bandito" }), "Аккаунт Bandito");
  assert.equal(i18n.t("memory.allTasksCount", { count: 7 }), "Все 7");

  unsubscribe();

  // Persisted value survives a fresh module reload
  i18n.setLocale("en");
  const reloaded = await import("../src/lib/i18n.ts?reloaded");
  assert.equal(reloaded.getLocale(), "en");
  assert.equal(reloaded.t("settings.tabs.models"), "AI Models");
});
