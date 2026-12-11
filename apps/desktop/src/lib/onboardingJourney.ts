import { useMemo, useSyncExternalStore } from "react";
import type {
  CloudSessionStatus,
  DiscoveryReport,
  Topic,
  VaultSettings,
} from "./model";

export const JOURNEY_STORAGE_KEY = "bandito.journey.v1";
export const JOURNEY_CHANGED_EVENT = "bandito:journey-changed";

export type JourneyStepId =
  | "connect-ai"
  | "harvest-memory"
  | "first-question"
  | "connect-workspace"
  | "enable-backup";

export interface JourneyFlags {
  dismissed: boolean;
  harvestedChats: boolean;
  askedFirstQuestion: boolean;
  connectedWorkspace: boolean;
  lastHarvestedCount: number;
}

export interface JourneyContext {
  discovery: DiscoveryReport | null;
  topics: Topic[];
  settings: VaultSettings | null;
  session: CloudSessionStatus | null;
  googleAccountCount?: number;
  enabledCalendarCount?: number;
  passwordCount?: number;
  flags: JourneyFlags;
}

export interface JourneyStep {
  id: JourneyStepId;
  order: number;
  done: boolean;
  detectedAgents?: string[];
}

export interface JourneySummary {
  steps: JourneyStep[];
  completedCount: number;
  totalCount: number;
  percent: number;
  allDone: boolean;
  activeStep: JourneyStep | null;
}

const DEFAULT_FLAGS: JourneyFlags = {
  dismissed: false,
  harvestedChats: false,
  askedFirstQuestion: false,
  connectedWorkspace: false,
  lastHarvestedCount: 0,
};

const SAMPLE_SOURCES = new Set(["пример", "example", "sample"]);

const AI_AGENT_IDS = new Set([
  "codex",
  "claude-code",
  "claude",
  "cursor",
  "windsurf",
  "antigravity",
  "gemini",
]);

let memoryFallback: string | null = null;

function readRawFlags(): string {
  try {
    if (typeof localStorage !== "undefined") {
      const value = localStorage.getItem(JOURNEY_STORAGE_KEY);
      if (value !== null) return value;
    }
  } catch {
    // Fall back to in-memory storage when WebView storage is unavailable.
  }
  return memoryFallback ?? "{}";
}

function decodeFlags(raw: string): JourneyFlags {
  let parsed: Record<string, unknown> | null = null;
  try {
    const value = JSON.parse(raw);
    if (value && typeof value === "object") {
      parsed = value as Record<string, unknown>;
    }
  } catch {
    // Corrupted storage falls back to defaults.
  }
  return {
    dismissed: parsed?.dismissed === true,
    harvestedChats: parsed?.harvestedChats === true,
    askedFirstQuestion: parsed?.askedFirstQuestion === true,
    connectedWorkspace: parsed?.connectedWorkspace === true,
    lastHarvestedCount:
      typeof parsed?.lastHarvestedCount === "number" &&
      Number.isFinite(parsed.lastHarvestedCount) &&
      parsed.lastHarvestedCount >= 0
        ? Math.floor(parsed.lastHarvestedCount)
        : 0,
  };
}

export function readJourneyFlags(): JourneyFlags {
  return decodeFlags(readRawFlags());
}

function emitJourneyChanged(): void {
  if (typeof window !== "undefined" && typeof Event !== "undefined") {
    window.dispatchEvent(new Event(JOURNEY_CHANGED_EVENT));
  }
}

export function updateJourneyFlags(patch: Partial<JourneyFlags>): JourneyFlags {
  const next: JourneyFlags = { ...readJourneyFlags(), ...patch };
  const serialized = JSON.stringify(next);
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(JOURNEY_STORAGE_KEY, serialized);
      memoryFallback = null;
    } else {
      memoryFallback = serialized;
    }
  } catch {
    memoryFallback = serialized;
  }
  emitJourneyChanged();
  return next;
}

export function markJourneyHarvested(addedCount = 0): JourneyFlags {
  return updateJourneyFlags({
    harvestedChats: true,
    lastHarvestedCount: Math.max(0, Math.floor(addedCount)),
  });
}

export function markJourneyFirstQuestion(): JourneyFlags {
  const current = readJourneyFlags();
  if (current.askedFirstQuestion) return current;
  return updateJourneyFlags({ askedFirstQuestion: true });
}

export function markJourneyWorkspaceConnected(): JourneyFlags {
  const current = readJourneyFlags();
  if (current.connectedWorkspace) return current;
  return updateJourneyFlags({ connectedWorkspace: true });
}

export function dismissJourney(): JourneyFlags {
  return updateJourneyFlags({ dismissed: true });
}

export function restoreJourney(): JourneyFlags {
  return updateJourneyFlags({ dismissed: false });
}

export function resetJourneyFlags(): JourneyFlags {
  memoryFallback = null;
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.removeItem(JOURNEY_STORAGE_KEY);
    }
  } catch {
    // Ignore storage removal failure.
  }
  emitJourneyChanged();
  return { ...DEFAULT_FLAGS };
}

function subscribeJourney(notify: () => void): () => void {
  if (typeof window === "undefined") return () => {};
  const onStorage = (event: StorageEvent) => {
    if (!event.key || event.key === JOURNEY_STORAGE_KEY) notify();
  };
  window.addEventListener(JOURNEY_CHANGED_EVENT, notify);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(JOURNEY_CHANGED_EVENT, notify);
    window.removeEventListener("storage", onStorage);
  };
}

export function useJourneyFlags(): JourneyFlags {
  const raw = useSyncExternalStore(
    subscribeJourney,
    readRawFlags,
    () => "{}",
  );
  return useMemo(() => decodeFlags(raw), [raw]);
}

function isSampleNote(source: string | undefined | null): boolean {
  if (!source) return false;
  return SAMPLE_SOURCES.has(source.trim().toLowerCase());
}

export function countNonSampleNotes(topics: Topic[]): number {
  let total = 0;
  for (const topic of topics) {
    for (const note of topic.notes) {
      if (!isSampleNote(note.source)) total += 1;
    }
  }
  return total;
}

export function detectedAiAgents(discovery: DiscoveryReport | null): string[] {
  if (!discovery) return [];
  const names: string[] = [];
  for (const tool of discovery.ai_tools) {
    if (!AI_AGENT_IDS.has(tool.id)) continue;
    if (tool.installed || tool.connected) {
      names.push(tool.name);
    }
  }
  return names;
}

export function nextStep(steps: JourneyStep[]): JourneyStep | null {
  return steps.find((step) => !step.done) ?? null;
}

export function computeJourney(ctx: JourneyContext): JourneySummary {
  const aiTools = (ctx.discovery?.ai_tools ?? []).filter((tool) =>
    AI_AGENT_IDS.has(tool.id),
  );
  const aiConnectedByDiscovery = aiTools.some((tool) => tool.connected);
  const aiConnectedBySettings =
    (ctx.settings?.ai_connections.some(
      (conn) => conn.enabled && conn.id !== "local",
    ) ?? false) &&
    (ctx.discovery === null || aiTools.some((tool) => tool.installed));

  const aiDone = aiConnectedByDiscovery || aiConnectedBySettings;
  const harvestDone =
    ctx.flags.harvestedChats || countNonSampleNotes(ctx.topics) >= 5;
  const firstQuestionDone = ctx.flags.askedFirstQuestion;
  const workspaceDone =
    ctx.flags.connectedWorkspace ||
    (ctx.googleAccountCount ?? 0) > 0 ||
    (ctx.enabledCalendarCount ?? 0) > 0 ||
    (ctx.passwordCount ?? 0) > 0 ||
    (ctx.settings?.app_sources.some((source) => source.enabled) ?? false);
  const backupDone =
    Boolean(ctx.settings?.github_backup_remote?.trim()) ||
    Boolean(ctx.settings?.vps_backup_remote?.trim()) ||
    (ctx.session?.sync_version ?? 0) > 0;

  const steps: JourneyStep[] = [
    {
      id: "connect-ai",
      order: 1,
      done: aiDone,
      detectedAgents: detectedAiAgents(ctx.discovery),
    },
    {
      id: "harvest-memory",
      order: 2,
      done: harvestDone,
    },
    {
      id: "first-question",
      order: 3,
      done: firstQuestionDone,
    },
    {
      id: "connect-workspace",
      order: 4,
      done: workspaceDone,
    },
    {
      id: "enable-backup",
      order: 5,
      done: backupDone,
    },
  ];

  const completedCount = steps.filter((step) => step.done).length;
  const totalCount = steps.length;
  const percent = Math.round((completedCount / totalCount) * 100);

  return {
    steps,
    completedCount,
    totalCount,
    percent,
    allDone: completedCount === totalCount,
    activeStep: nextStep(steps),
  };
}
