import assert from "node:assert/strict";
import test from "node:test";
import {
  computeJourney,
  dismissJourney,
  markJourneyFirstQuestion,
  markJourneyHarvested,
  nextStep,
  readJourneyFlags,
  resetJourneyFlags,
  restoreJourney,
} from "../src/lib/onboardingJourney.ts";

function emptyContext(overrides = {}) {
  return {
    discovery: {
      ai_tools: [
        { id: "codex", name: "Codex", installed: true, connected: false },
        { id: "claude-code", name: "Claude", installed: true, connected: false },
      ],
      app_sources: [],
      gh_installed: false,
      gh_authenticated: false,
      github_repos: [],
      ssh_hosts: [],
    },
    topics: [],
    settings: {
      ai_connections: [],
      app_sources: [],
      devices: [],
      touch_id_secrets: false,
    },
    session: {
      signed_in: true,
      server_url: "https://api.bandito.dev",
      devices: [],
      sync_version: 0,
    },
    googleAccountCount: 0,
    enabledCalendarCount: 0,
    passwordCount: 0,
    flags: readJourneyFlags(),
    ...overrides,
  };
}

test("journey starts at connect-ai with detected Mac agents and advances cleanly", () => {
  resetJourneyFlags();
  const s0 = computeJourney(emptyContext());
  assert.equal(s0.completedCount, 0);
  assert.equal(s0.percent, 0);
  assert.equal(s0.activeStep?.id, "connect-ai");
  assert.deepEqual(s0.steps[0].detectedAgents, ["Codex", "Claude"]);

  // Step 1 done when Codex connected
  const s1 = computeJourney(
    emptyContext({
      discovery: {
        ...emptyContext().discovery,
        ai_tools: [
          { id: "codex", name: "Codex", installed: true, connected: true },
        ],
      },
    }),
  );
  assert.equal(s1.completedCount, 1);
  assert.equal(nextStep(s1.steps)?.id, "harvest-memory");

  // Step 2 done after harvesting
  markJourneyHarvested(12);
  assert.equal(readJourneyFlags().lastHarvestedCount, 12);
  const s2 = computeJourney(
    emptyContext({
      discovery: {
        ...emptyContext().discovery,
        ai_tools: [
          { id: "codex", name: "Codex", installed: true, connected: true },
        ],
      },
      flags: readJourneyFlags(),
    }),
  );
  assert.equal(s2.completedCount, 2);
  assert.equal(s2.activeStep?.id, "first-question");

  // Step 3 done after first chat question
  markJourneyFirstQuestion();
  const s3 = computeJourney(
    emptyContext({
      discovery: {
        ...emptyContext().discovery,
        ai_tools: [
          { id: "codex", name: "Codex", installed: true, connected: true },
        ],
      },
      flags: readJourneyFlags(),
    }),
  );
  assert.equal(s3.completedCount, 3);
  assert.equal(s3.activeStep?.id, "connect-workspace");

  // Steps 4 & 5 done when workspace + cloud sync exist
  const s5 = computeJourney(
    emptyContext({
      discovery: {
        ...emptyContext().discovery,
        ai_tools: [
          { id: "codex", name: "Codex", installed: true, connected: true },
        ],
      },
      googleAccountCount: 1,
      session: {
        signed_in: true,
        server_url: "https://api.bandito.dev",
        devices: [],
        sync_version: 3,
      },
      flags: readJourneyFlags(),
    }),
  );
  assert.equal(s5.allDone, true);
  assert.equal(s5.percent, 100);
  assert.equal(s5.activeStep, null);
});

test("journey dismiss and restore persist cleanly", () => {
  resetJourneyFlags();
  assert.equal(readJourneyFlags().dismissed, false);
  dismissJourney();
  assert.equal(readJourneyFlags().dismissed, true);
  restoreJourney();
  assert.equal(readJourneyFlags().dismissed, false);
});
