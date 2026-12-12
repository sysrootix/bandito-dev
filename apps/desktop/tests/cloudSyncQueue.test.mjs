import test from "node:test";
import assert from "node:assert/strict";
import { CloudSyncQueue } from "../src/lib/cloudSyncQueue.ts";

test("SSE refresh starts immediately and coalesces updates while busy", async () => {
  const queue = new CloudSyncQueue();
  const calls = [];
  const refresh = () => queue.run("remote", assert.fail, async () => {
    calls.push("sync");
  });
  const first = refresh();
  assert.deepEqual(calls, ["sync"]);
  refresh();
  refresh();
  await first;
  assert.deepEqual(calls, ["sync", "sync"]);
});

test("a pending local backup survives an SSE burst and a failed pull", async () => {
  const queue = new CloudSyncQueue();
  const calls = [];
  const run = kind => queue.run(kind, async () => calls.push("backup"), async () => {
    calls.push("remote");
    throw new Error("offline");
  });
  const first = run("remote");
  run("backup");
  run("remote");
  await first;
  assert.deepEqual(calls, ["remote", "backup"]);
});
