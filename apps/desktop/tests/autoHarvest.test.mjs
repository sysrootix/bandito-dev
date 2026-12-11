import test from "node:test";
import assert from "node:assert/strict";
import {
  approvedItems,
  harvestFilters,
  pickBestHarvestAgent,
  rankHarvestAgents,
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

test("ranks connected agents by quota with pinned agent first and excludes exhausted fallbacks", () => {
  const report = {
    agents: [
      { id: "codex", quota: quota(25) },
      { id: "claude", quota: quota(80), additionalQuota: quota(45) },
      { id: "gemini", quota: quota(70) },
    ],
  };
  assert.deepEqual(rankHarvestAgents("auto", assistants, report), [
    "gemini",
    "claude",
    "codex",
  ]);
  assert.deepEqual(rankHarvestAgents("codex", assistants, report), [
    "codex",
    "gemini",
    "claude",
  ]);
  assert.deepEqual(
    rankHarvestAgents("auto", assistants, {
      agents: [
        { id: "codex", quota: quota(0) },
        { id: "claude", quota: quota(55) },
        { id: "gemini", quota: quota(90) },
      ],
    }),
    ["gemini", "claude"],
  );
});

test("auto-harvest fails over from failing first agent to next connected agent and falls back to local if all fail", async (t) => {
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

  let counter = 0;
  const nextBatch = () => ({
    candidates: [
      {
        title: `Title ${++counter}`,
        body: `Body ${counter}`,
        sourceLabel: "Granola",
        selected: true,
        suggestedTopicId: "today",
        suggestedTopicTitle: "Сегодня",
      },
    ],
  });

  const attempted = [];
  let savedItems = [];
  backend.extractDeviceMemories = async () => nextBatch();
  backend.askAiMemory = async ({ provider }) => {
    attempted.push(provider);
    if (provider === "claude") {
      throw new Error("429 rate limit exceeded");
    }
    return {
      usedAi: true,
      answer: '[{"index":0,"title":"Failover Decision","body":"Handled by second agent"}]',
    };
  };
  backend.applyHarvestedMemories = async (items) => {
    savedItems = items;
    return { addedNotes: items.length };
  };

  function Harness() {
    lib.useAutoHarvest(true, assistants, async () => {});
    return null;
  }

  // Pinned to claude -> claude throws -> fails over to codex (next in order).
  lib.updateAutoHarvestSettings({ agentMode: "claude" });
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  await act(() => root.render(createElement(Harness)));
  t.mock.timers.tick(20_000);
  const until = async (condition) => {
    const deadline = performance.now() + 3000;
    while (performance.now() < deadline && !condition())
      await new Promise((resolve) => setImmediate(resolve));
    assert.ok(condition());
  };
  await until(() => lib.readAutoHarvestSettings().lastStatus === "ok");
  assert.deepEqual(attempted, ["claude", "codex"]);
  assert.equal(lib.readAutoHarvestSettings().lastAgentUsed, "codex");
  assert.equal(savedItems[0].title, "Failover Decision");

  // If every connected agent fails, falls back to local synthesis cleanly.
  attempted.length = 0;
  backend.askAiMemory = async ({ provider }) => {
    attempted.push(provider);
    throw new Error(`${provider} unavailable`);
  };
  lib.requestHarvestNow();
  await until(() => attempted.length === 3 && lib.readAutoHarvestSettings().lastStatus === "ok");
  assert.deepEqual(attempted, ["claude", "codex", "gemini"]);
  assert.equal(lib.readAutoHarvestSettings().lastAgentUsed, "local");
  assert.equal(savedItems[0].title, "Title 2");
});
