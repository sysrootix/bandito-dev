import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";

let storage;
let instance = 0;
beforeEach(() => {
  const data = new Map();
  storage = {
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => data.set(key, String(value)),
    removeItem: (key) => data.delete(key),
    key: (i) => [...data.keys()][i] ?? null,
    get length() {
      return data.size;
    },
  };
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: storage,
  });
});
const reload = (name) =>
  import(`../src/lib/${name}Cache.ts?instance=${++instance}`);
const message = (id, date, accountId = "personal") => ({
  id,
  date,
  accountId,
  threadId: id,
  messageIdHeader: id,
  accountColor: "#888",
  accountEmail: accountId + "@example.test",
  from: "sender@example.test",
  to: "me@example.test",
  subject: id,
  snippet: "preview",
  unread: true,
});
const page = (...messages) => ({ messages, errors: [], nextPageTokens: {} });
const body = (m) => ({
  accountId: m.accountId,
  id: m.threadId,
  messages: [{ ...m, replyTo: m.from, body: "Cached text", attachments: [] }],
});

test("refresh merges accounts, deduplicates rows and replaces flags and snippets", async () => {
  const cache = await reload("mail");
  const first = message("same-id", 10);
  const other = message("same-id", 8, "work");
  const changed = { ...first, snippet: "new preview", unread: false };
  const newer = message("new", 20);
  cache.cacheMailPage("all", "", page(first, other));
  cache.cacheMailPage("all", "", page(changed, newer, newer));
  assert.deepEqual(cache.getCachedMailPage("all", "").messages, [
    newer,
    changed,
    other,
  ]);
  cache.cacheMailPage("work", "invoice", page(other));
  const restored = await reload("mail");
  assert.deepEqual(restored.getCachedMailPage("work", "invoice").messages, [
    other,
  ]);
  assert.deepEqual(restored.getCachedMailPage("all", "").messages, [
    newer,
    changed,
    other,
  ]);
  assert.ok(
    !restored.getCachedMailPage("personal", "invoice")?.messages.length,
  );
});

test("persisted inbox is bounded and keeps newest rows", async () => {
  const cache = await reload("mail");
  cache.cacheMailPage(
    "personal",
    "",
    page(...Array.from({ length: 240 }, (_, i) => message(String(i), i))),
  );
  const { messages } = (await reload("mail")).getCachedMailPage("personal", "");
  assert.equal(messages.length, 200);
  assert.deepEqual([messages[0].date, messages.at(-1).date], [239, 40]);
});

test("opened threads survive reload and are isolated by account", async () => {
  const cache = await reload("mail");
  for (const account of ["work", "personal"])
    cache.cacheMailBody(account, "same", body(message("same", 1, account)));
  const restored = await reload("mail");
  for (const account of ["work", "personal"])
    assert.deepEqual(
      restored.getCachedMailBody(account, "same"),
      body(message("same", 1, account)),
    );
  assert.equal(restored.getCachedMailBody("other", "same"), null);
});

test("body storage is bounded and a full disk cache still permits memory reads", async () => {
  const cache = await reload("mail");
  for (let i = 0; i < 81; i++)
    cache.cacheMailBody("personal", String(i), body(message(String(i), i)));
  const restored = await reload("mail");
  assert.equal(restored.getCachedMailBody("personal", "0"), null);
  assert.ok(restored.getCachedMailBody("personal", "80"));
  storage.setItem = () => {
    throw new DOMException("Full", "QuotaExceededError");
  };
  const m = message("offline", 90);
  restored.cacheMailBody("personal", m.id, body(m));
  restored.cacheMailPage("personal", "", page(m));
  assert.deepEqual(restored.getCachedMailBody("personal", m.id), body(m));
  assert.deepEqual(restored.getCachedMailPage("personal", "").messages, [m]);
});

const month = ["2026-12-01", "2026-12-31"];
const week = ["2026-12-07", "2026-12-13"];
const today = ["2026-12-12", "2026-12-12"];
const event = (id, patch = {}) => ({
  id,
  title: id,
  date: today[0],
  startTime: "10:00",
  endTime: "11:00",
  location: "Room A",
  calendarName: "Work",
  allDay: false,
  ...patch,
});

test("month, week and today use the same local event store after reload", async () => {
  const cache = await reload("calendar");
  const a = event("a"),
    b = event("b", { date: "2026-12-30" });
  assert.equal(cache.readCalendarRange(...today), null);
  assert.deepEqual(cache.writeCalendarRange(...month, [a, b]), []);
  const restored = await reload("calendar");
  assert.deepEqual(restored.readCalendarRange(...today), [a]);
  assert.deepEqual(restored.readCalendarRange(...week), [a]);
  const change = { ...a, location: "Room B" };
  // A broader cached range provides immediate rows, but the first exact fetch is silent.
  assert.deepEqual(restored.writeCalendarRange(...week, [change]), []);
  const events = restored.readCalendarRange(...month);
  assert.deepEqual(
    events.find((row) => row.id === "a"),
    change,
  );
  assert.deepEqual(
    events.find((row) => row.id === "b"),
    b,
  );
  restored.writeCalendarRange(...week, []);
  assert.deepEqual(restored.readCalendarRange(...month), [b]);
  assert.deepEqual(restored.readCalendarRange(...today), []);
});

test("calendar logs all four change types, ignores unchanged and persists read state", async () => {
  const cache = await reload("calendar");
  const initial = ["moved", "title", "location", "removed", "stable"].map(
    (id) => event(id),
  );
  const fresh = [
    event("moved", { endTime: "11:30" }),
    event("title", { title: "Planning" }),
    event("location", { location: "Room B" }),
    event("stable"),
    event("new"),
  ];
  assert.deepEqual(cache.writeCalendarRange(...week, initial), []);
  const changes = cache.writeCalendarRange(...week, fresh);
  assert.deepEqual(changes.map((c) => c.type).sort(), [
    "added",
    "moved",
    "removed",
    "updated",
    "updated",
  ]);
  const moved = changes.find((c) => c.type === "moved");
  assert.ok(moved.oldTime && moved.newTime && moved.oldTime !== moved.newTime);
  for (const change of changes) {
    assert.ok(change.timestamp);
    assert.ok(change.title);
    assert.equal(change.calendarName, "Work");
  }
  assert.deepEqual(cache.writeCalendarRange(...week, fresh), []);
  const restored = await reload("calendar");
  assert.equal(restored.getCalendarJournal().entries.length, 5);
  assert.equal(restored.getCalendarJournal().unread, 5);
  restored.markCalendarJournalRead();
  assert.equal((await reload("calendar")).getCalendarJournal().unread, 0);
  restored.clearCalendarJournal();
  assert.deepEqual((await reload("calendar")).getCalendarJournal(), {
    entries: [],
    unread: 0,
  });
  assert.equal(restored.readCalendarRange(...week).length, fresh.length);
});

test("initial empty snapshot counts as warm and log retains the newest 100 changes", async () => {
  const cache = await reload("calendar");
  cache.writeCalendarRange(...today, []);
  const items = Array.from({ length: 103 }, (_, i) => event(String(i)));
  cache.writeCalendarRange(...today, items);
  cache.writeCalendarRange(...today, [...items, event("latest")]);
  const journal = (await reload("calendar")).getCalendarJournal();
  assert.equal(journal.entries.length, 100);
  assert.equal(journal.entries[0].title, "latest");
  assert.equal(journal.unread, 100);
});

test("a partial provider failure retains last known events and avoids false removals", async () => {
  const cache = await reload("calendar");
  cache.writeCalendarRange(...today, [event("known")]);
  const partial = cache.writeCalendarRange(...today, [], false);
  assert.deepEqual(partial, []);
  assert.deepEqual(cache.readCalendarRange(...today), [event("known")]);
});

test("Apple occurrence IDs may change after rescheduling across days", async () => {
  const cache = await reload("calendar");
  const initial = event("3:cal:meeting:123:2026-12-12", { provider: "apple" });
  const moved = {
    ...initial,
    id: "3:cal:meeting:456:2026-12-13",
    date: "2026-12-13",
  };
  cache.writeCalendarRange(...week, [initial]);
  const changes = cache.writeCalendarRange(...week, [moved]);
  assert.deepEqual(
    changes.map((c) => c.type),
    ["moved"],
  );
});

test("two different events with the same title retain separate journal entries", async () => {
  const cache = await reload("calendar");
  cache.writeCalendarRange(...today, [event("one", { title: "Daily" })]);
  const changes = cache.writeCalendarRange(...today, [
    event("two", { title: "Daily", startTime: "09:00" }),
  ]);
  assert.deepEqual(changes.map((c) => c.type).sort(), ["added", "removed"]);
});

test("the same change in overlapping warm snapshots is logged once", async () => {
  const cache = await reload("calendar");
  const old = event("meeting"),
    updated = { ...old, title: "Planning" };
  cache.writeCalendarRange(...month, [old]);
  cache.writeCalendarRange(...today, [old]);
  cache.writeCalendarRange(...today, [updated]);
  cache.writeCalendarRange(...month, [updated]);
  assert.equal(cache.getCalendarJournal().entries.length, 1);
});

test("newer overlapping responses win, disjoint responses can commit independently", async () => {
  const cache = await reload("calendar");
  const older = cache.initCalendarRequest(...week);
  const disjoint = cache.initCalendarRequest("2027-01-01", "2027-01-31");
  const newer = cache.initCalendarRequest(...today);
  assert.equal(newer(), true);
  assert.equal(older(), false);
  assert.equal(disjoint(), true);
});

test("switching vaults isolates cached accounts, lists and opened bodies", async () => {
  const cache = await reload("mail");
  let vault = "first";
  cache.configureMailStorage((key) => vault + "/" + key);
  const m = message("private", 1);
  cache.cacheMailAccounts([{ id: m.accountId, email: m.accountEmail }]);
  cache.cacheMailPage("all", "", page(m));
  cache.cacheMailBody(m.accountId, m.id, body(m));
  vault = "second";
  assert.equal(cache.getCachedMailAccounts(), null);
  assert.equal(cache.getCachedMailPage("all", ""), null);
  assert.equal(cache.getCachedMailBody(m.accountId, m.id), null);
  vault = "first";
  assert.deepEqual(cache.getCachedMailBody(m.accountId, m.id), body(m));
  cache.cacheMailAccounts([]);
  assert.equal(cache.getCachedMailBody(m.accountId, m.id), null);
  assert.equal(cache.getCachedMailPage("all", ""), null);
});

test("native calendar waits for vault identity and never shows another vault's journal", async (t) => {
  let finish;
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: (command) => {
        assert.equal(command, "get_snapshot");
        return new Promise((resolve) => {
          finish = resolve;
        });
      },
    },
  };
  t.after(() => {
    delete globalThis.window;
  });
  const first = await reload("calendar");
  assert.equal(first.cacheScopePending(), true);
  finish({ vault_path: "/test/a" });
  await first.cacheScopeReady;
  first.writeCalendarRange(...today, []);
  first.writeCalendarRange(...today, [event("private")]);
  const second = await reload("calendar");
  assert.equal(second.readCalendarRange(...today), null);
  finish({ vault_path: "/test/b" });
  await second.cacheScopeReady;
  assert.deepEqual(second.getCalendarJournal(), { entries: [], unread: 0 });
  assert.equal(second.readCalendarRange(...today), null);
  const restored = await reload("calendar");
  finish({ vault_path: "/test/a" });
  await restored.cacheScopeReady;
  assert.equal(restored.getCalendarJournal().entries[0].title, "private");
  assert.deepEqual(restored.readCalendarRange(...today), [event("private")]);
});
