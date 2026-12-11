import test from "node:test";
import assert from "node:assert/strict";
import {
  approvedItems,
  harvestFilters,
  pickBestHarvestAgent,
  readAutoHarvestSettings,
  refinedItems,
  updateAutoHarvestSettings,
} from "../src/lib/autoHarvest.ts";

const assistants = ["codex", "claude", "gemini"].map((id) => ({
  id,
  available: true,
  connected: true,
}));
const quota = (remainingPercent, resetsAtIso = null) => ({
  remainingPercent,
  resetsAtIso,
});
const pick = (agents, mode = "auto", connected = assistants) =>
  pickBestHarvestAgent(mode, connected, { agents });

test("first launch defaults and opt-out survive a fresh settings read", () => {
  let stored = null;
  globalThis.window = new EventTarget();
  globalThis.localStorage = {
    getItem: () => stored,
    setItem: (_, value) => {
      stored = value;
    },
  };
  const defaults = readAutoHarvestSettings();
  assert.equal(defaults.enabled, true);
  assert.equal(defaults.agentMode, "auto");
  assert.equal(defaults.interval, "180");
  assert.equal(defaults.lastStatus, "idle");
  stored = "{";
  assert.deepEqual(readAutoHarvestSettings(), defaults);
  updateAutoHarvestSettings({
    enabled: false,
    interval: "60",
    agentMode: "gemini",
  });
  updateAutoHarvestSettings({ lastStatus: "running" });
  assert.deepEqual(readAutoHarvestSettings(), {
    ...defaults,
    enabled: false,
    interval: "60",
    agentMode: "gemini",
    lastStatus: "running",
  });
});

test("chooses the largest usable quota across both live windows", () => {
  assert.equal(
    pick([
      {
        id: "codex",
        quota: quota(97),
        additionalQuota: quota(4),
        sharePercent: 0,
      },
      { id: "gemini", quota: quota(68), sharePercent: 100 },
      { id: "claude", quota: quota(53), sharePercent: 0 },
    ]),
    "gemini",
  );
});

test("ignores expired quota and falls back to the lowest recent share", () => {
  assert.equal(
    pick([
      { id: "claude", quota: quota(0, "2000-01-01"), sharePercent: 12 },
      { id: "codex", sharePercent: 18 },
      { id: "gemini", quota: quota(50), sharePercent: 1 },
    ]),
    "claude",
  );
});

test("honors a connected pin and excludes disconnected or unavailable agents", () => {
  const reports = assistants.map(({ id }, i) => ({
    id,
    quota: quota(60 - i * 10),
  }));
  assert.equal(pick(reports, "gemini"), "gemini");
  const subset = assistants.map((a) => ({
    ...a,
    available: a.id !== "codex",
    connected: a.id !== "gemini",
  }));
  assert.equal(pick(reports, "gemini", subset), "claude");
  assert.equal(pick(reports, "codex", []), "local");
  assert.equal(
    pick(assistants.map(({ id }) => ({ id, quota: quota(0) }))),
    "local",
  );
});

test("bounds initial and subsequent native harvest date ranges and batch size", () => {
  const end = new Date(2026, 11, 12, 12).getTime();
  assert.deepEqual(harvestFilters(null, end), {
    dateFrom: "2026-12-05",
    dateTo: "2026-12-12",
    maxSessions: 24,
  });
  assert.equal(
    harvestFilters(new Date(2026, 11, 11, 18).toISOString(), end).dateFrom,
    "2026-12-11",
  );
});

test("preserves destination and source from local extraction through refinement", () => {
  const candidate = {
    selected: true,
    title: " Test ",
    body: " Note ",
    suggestedTopicId: null,
    suggestedTopicTitle: "Projects",
    sourceLabel: "Granola",
  };
  const items = approvedItems({
    candidates: [candidate, { ...candidate, selected: false }],
  });
  assert.deepEqual(items, [
    {
      title: "Test",
      body: "Note",
      topicId: null,
      newTopicTitle: "Projects",
      sourceLabel: "Granola",
    },
  ]);
  const refined = { index: 0, title: "Title", body: "Body", topicId: "other" };
  assert.deepEqual(refinedItems(JSON.stringify([refined]), items), [
    { ...items[0], title: "Title", body: "Body" },
  ]);
  assert.deepEqual(refinedItems("[]", items), []);
  for (const invalid of [
    "plain text",
    '[{"index":99}]',
    JSON.stringify([refined, refined]),
  ]) {
    assert.equal(refinedItems(invalid, items), null);
  }
});

test("scheduler waits for startup, shares one flight with the manual button and checkpoints after saving", async (t) => {
  const { Window } = await import("happy-dom");
  const { createServer } = await import("vite");
  const { fileURLToPath } = await import("node:url");
  const { act, createElement } = await import("react");
  const window = new Window();
  Object.assign(globalThis, {
    window,
    document: window.document,
    localStorage: window.localStorage,
    Event: window.Event,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
  const server = await createServer({
    root: fileURLToPath(new URL("../", import.meta.url)),
    optimizeDeps: { noDiscovery: true, include: [] },
    server: { middlewareMode: true, hmr: false, ws: false, watch: null },
  });
  t.after(() => server.close());
  t.after(() => window.happyDOM.abort());
  const lib = await server.ssrLoadModule("/src/lib/autoHarvest.ts");
  const { backend } = await server.ssrLoadModule("/src/lib/backend.ts");
  const root = (await import("react-dom/client")).createRoot(
    window.document.createElement("div"),
  );
  t.after(() => act(() => root.unmount()));
  const batch = {
    candidates: [
      {
        title: "Title",
        body: "Body",
        sourceLabel: "Granola",
        selected: true,
        suggestedTopicId: "today",
        suggestedTopicTitle: "Сегодня",
      },
    ],
  };
  let scanned = 0,
    saved = 0,
    reloaded = 0,
    receivedAgent;
  let finishScan;
  backend.extractDeviceMemories = async () => {
    scanned++;
    return new Promise((resolve) => {
      finishScan = resolve;
    });
  };
  backend.askAiMemory = async ({ provider }) => {
    receivedAgent = provider;
    return {
      usedAi: true,
      answer: '[{"index":0,"title":"Decision","body":"Details"}]',
    };
  };
  backend.applyHarvestedMemories = async (items) => {
    saved++;
    assert.equal(items[0].title, "Decision");
    return { addedNotes: 1 };
  };
  function Harness() {
    lib.useAutoHarvest(true, assistants, async () => {
      reloaded++;
    });
    return null;
  }
  lib.updateAutoHarvestSettings({ agentMode: "claude" });
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  await act(() => root.render(createElement(Harness)));
  t.mock.timers.tick(19_999);
  assert.equal(scanned, 0);
  t.mock.timers.tick(1);
  const until = async (condition) => {
    const deadline = performance.now() + 3000;
    while (performance.now() < deadline && !condition())
      await new Promise((resolve) => setImmediate(resolve));
    assert.ok(condition());
  };
  await until(() => scanned === 1);
  lib.requestHarvestNow();
  assert.equal(lib.readAutoHarvestSettings().lastStatus, "running");
  finishScan(batch);
  await until(() => reloaded === 1);
  assert.equal(receivedAgent, "claude");
  assert.equal(lib.readAutoHarvestSettings().lastAgentUsed, "claude");
  const checkpoint = lib.readAutoHarvestSettings().lastRunAt;
  assert.ok(checkpoint);
  t.mock.timers.tick(60_000);
  assert.equal(scanned, 1);
  lib.requestHarvestNow();
  await until(() => scanned === 2);
  finishScan(batch);
  await until(() => lib.readAutoHarvestSettings().lastStatus === "ok");
  assert.equal(saved, 1);
  assert.equal(reloaded, 1);
  const successful = lib.readAutoHarvestSettings().lastRunAt;
  backend.extractDeviceMemories = async () => {
    throw new Error("read failed");
  };
  lib.requestHarvestNow();
  await until(() => lib.readAutoHarvestSettings().lastStatus === "error");
  assert.equal(lib.readAutoHarvestSettings().lastError, "read failed");
  assert.equal(lib.readAutoHarvestSettings().lastRunAt, successful);
});
