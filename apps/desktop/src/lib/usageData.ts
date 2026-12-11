import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { BrandId } from "../components/BrandIcons";
import { isDesktop } from "./backend";

export const usageAgents = [
  { id: "codex", name: "Codex (ChatGPT)", brand: "codex" },
  { id: "claude", name: "Claude", brand: "claude-code" },
  { id: "gemini", name: "Gemini", brand: "gemini" },
] as const;
export type UsageAgent = (typeof usageAgents)[number]["id"];
export type UsageDays = 7 | 30 | null;
export type UsagePlans = Partial<Record<UsageAgent, number>>;

const dollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

export function usageDollars(value: number) {
  return value > 0 && value < 0.005 ? "< $0.01" : dollars.format(value);
}

export function hasUsageEstimate(value: number | undefined): value is number {
  // A zero aggregate can also mean the logs contained no priced model usage.
  return value !== undefined && Number.isFinite(value) && value > 0;
}

export interface QuotaSnapshot {
  remainingPercent: number;
  usedPercent: number;
  windowLabel: string;
  resetsInLabel: string | null;
  resetsAtIso: string | null;
}

export interface AgentUsageSummary {
  id: string;
  name: string;
  brand: BrandId;
  costUsd: number;
  sharePercent: number;
  tokensNoCacheRead: number;
  cacheHitRate: number;
  sessionCount: number;
  quota?: QuotaSnapshot | null;
  additionalQuota?: QuotaSnapshot | null;
  pending?: boolean;
}

export interface DailyUsage {
  date: string;
  label: string;
  costUsd: number;
  tokens: number;
  byAgent: Partial<Record<string, number>>;
  tokensByAgent: Partial<Record<string, number>>;
  cacheHitRate: number;
}

export interface ModelUsage {
  key: string;
  label: string;
  brand: BrandId;
  costUsd: number;
  sharePercent: number;
  tokensNoCacheRead: number;
  cacheHitRate: number;
}

export interface ModelPricing {
  label: string;
  input: number;
  cached: number | null;
  write: number | null;
  output: number;
}

export interface UsageReport {
  totalCostUsd: number;
  sessionCount: number;
  cacheHitRate: number;
  tokensNoCacheRead: number;
  tokensTotalWithCache: number;
  inputCachedTokens: number;
  inputUncachedTokens: number;
  cacheWriteTokens: number;
  outputTokens: number;
  userMessages: number;
  assistantMessages: number;
  agents: AgentUsageSummary[];
  daily: DailyUsage[];
  models: ModelUsage[];
  pricing: ModelPricing[];
  monthlyAgents: AgentUsageSummary[];
  collectionStartedAt: string | null;
  updatedAt: string;
}

export const USAGE_PLAN_OPTIONS: Record<
  UsageAgent,
  { label: string; price: number }[]
> = {
  codex: [
    { label: "ChatGPT Plus", price: 20 },
    { label: "ChatGPT Pro Lite", price: 100 },
    { label: "ChatGPT Pro", price: 200 },
    { label: "ChatGPT Pro 500", price: 500 },
    { label: "API", price: 0 },
  ],
  claude: [
    { label: "Claude Pro", price: 20 },
    { label: "Claude Max", price: 100 },
    { label: "Claude Max", price: 200 },
    { label: "API", price: 0 },
  ],
  gemini: [
    { label: "Google AI Pro", price: 20 },
    { label: "Google AI Ultra", price: 250 },
    { label: "API", price: 0 },
  ],
};

const planKey = "bandito.usage.plans.v1";
const planChanged = "bandito:usage-plans";
let sessionPlans: string | null = null;

function readStoredPlans(): string {
  if (sessionPlans !== null) return sessionPlans;
  try {
    return localStorage.getItem(planKey) ?? "{}";
  } catch {
    return "{}";
  }
}

function decodePlans(value: string): UsagePlans {
  try {
    const parsed = JSON.parse(value);
    const plans: UsagePlans = {};
    for (const { id } of usageAgents) {
      if (USAGE_PLAN_OPTIONS[id].some(({ price }) => price === parsed?.[id])) {
        plans[id] = parsed[id];
      }
    }
    return plans;
  } catch {
    return {};
  }
}

function subscribePlans(notify: () => void) {
  function onStorage(event: StorageEvent) {
    if (event.key === planKey || event.key === null) notify();
  }
  window.addEventListener("storage", onStorage);
  window.addEventListener(planChanged, notify);
  return () => {
    window.removeEventListener("storage", onStorage);
    window.removeEventListener(planChanged, notify);
  };
}

export function useUsagePlans(): UsagePlans {
  const stored = useSyncExternalStore(subscribePlans, readStoredPlans);
  return decodePlans(stored);
}

export function setUsagePlan(agent: UsageAgent, price: number | null) {
  const plans = decodePlans(readStoredPlans());
  if (price === null) delete plans[agent];
  else if (USAGE_PLAN_OPTIONS[agent].some((option) => option.price === price))
    plans[agent] = price;
  else return;
  const serialized = JSON.stringify(plans);
  try {
    localStorage.setItem(planKey, serialized);
    sessionPlans = null;
  } catch {
    sessionPlans = serialized;
  }
  window.dispatchEvent(new Event(planChanged));
}

export async function fetchUsageReport(
  days: UsageDays,
  agent: string | null,
): Promise<UsageReport> {
  if (isDesktop)
    return invoke<UsageReport>("get_usage_report", { days, agent });
  return {
    totalCostUsd: 0,
    sessionCount: 0,
    cacheHitRate: 0,
    tokensNoCacheRead: 0,
    tokensTotalWithCache: 0,
    inputCachedTokens: 0,
    inputUncachedTokens: 0,
    cacheWriteTokens: 0,
    outputTokens: 0,
    userMessages: 0,
    assistantMessages: 0,
    agents: [],
    monthlyAgents: [],
    daily: [],
    models: [],
    pricing: [],
    collectionStartedAt: null,
    updatedAt: new Date().toISOString(),
  };
}

export function fetchQuotaDock(): Promise<AgentUsageSummary[]> {
  return isDesktop
    ? invoke<AgentUsageSummary[]>("get_quota_dock")
    : Promise.resolve([]);
}

export async function listenQuotaDock(
  receive: (agents: AgentUsageSummary[]) => void,
) {
  if (!isDesktop) return () => {};
  return listen<AgentUsageSummary[]>("usage-updated", (event) =>
    receive(event.payload),
  );
}

export function activeQuotaWindows(agent?: AgentUsageSummary, now = Date.now()) {
  return [agent?.quota, agent?.additionalQuota].filter(
    (quota): quota is QuotaSnapshot =>
      !!quota && !(Date.parse(quota.resetsAtIso ?? "") <= now),
  );
}

export function getQuotaCountdown(quota: QuotaSnapshot, now = Date.now()) {
  const reset = Date.parse(quota.resetsAtIso ?? "");
  if (!Number.isFinite(reset)) return quota.resetsInLabel || "";
  const minutes = Math.ceil((reset - now) / 60_000);
  if (minutes <= 0) return "Окно завершилось";
  const hours = Math.floor(minutes / 60);
  if (hours >= 24)
    return `Сброс через ${Math.floor(hours / 24)} д ${hours % 24} ч`;
  if (hours > 0) return `Сброс через ${hours} ч ${minutes % 60} мин`;
  return `Сброс через ${minutes} мин`;
}
