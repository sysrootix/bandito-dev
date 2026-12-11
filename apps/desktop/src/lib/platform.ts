import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { isDesktop } from "./backend";

export type PlatformOs = "macos" | "windows" | "linux";

export interface PlatformInfo {
  os: PlatformOs;
  isMac: boolean;
  isWindows: boolean;
  isLinux: boolean;
  modKey: "⌘" | "Ctrl";
  supportsBiometrics: boolean;
  supportsAppleCalendar: boolean;
  supportsAppleNotes: boolean;
  supportsDictation: boolean;
}

interface RawPlatformInfo {
  os?: string;
  supportsBiometrics?: boolean;
  supports_biometrics?: boolean;
  supportsAppleCalendar?: boolean;
  supports_apple_calendar?: boolean;
  supportsAppleNotes?: boolean;
  supports_apple_notes?: boolean;
  supportsDictation?: boolean;
  supports_dictation?: boolean;
}

function normalizeOs(raw: string | undefined | null): PlatformOs | null {
  if (!raw) return null;
  const value = raw.toLowerCase();
  if (value.includes("win")) return "windows";
  if (value.includes("mac") || value.includes("darwin")) return "macos";
  if (value.includes("linux") || value.includes("x11") || value.includes("wayland")) {
    return "linux";
  }
  return null;
}

function detectOsFromNavigator(): PlatformOs {
  if (typeof navigator === "undefined") return "macos";
  const nav = navigator as Navigator & {
    userAgentData?: { platform?: string };
  };
  const candidates = [
    nav.userAgentData?.platform,
    nav.platform,
    nav.userAgent,
  ];
  for (const candidate of candidates) {
    const parsed = normalizeOs(candidate);
    if (parsed) return parsed;
  }
  return "macos";
}

function buildPlatformInfo(
  os: PlatformOs,
  raw?: RawPlatformInfo,
): PlatformInfo {
  const isMac = os === "macos";
  const isWindows = os === "windows";
  const isLinux = os === "linux";
  return {
    os,
    isMac,
    isWindows,
    isLinux,
    modKey: isMac ? "⌘" : "Ctrl",
    supportsBiometrics:
      raw?.supportsBiometrics ?? raw?.supports_biometrics ?? isMac,
    supportsAppleCalendar:
      raw?.supportsAppleCalendar ?? raw?.supports_apple_calendar ?? isMac,
    supportsAppleNotes:
      raw?.supportsAppleNotes ?? raw?.supports_apple_notes ?? isMac,
    supportsDictation:
      raw?.supportsDictation ?? raw?.supports_dictation ?? isMac,
  };
}

function platformChanged(a: PlatformInfo, b: PlatformInfo): boolean {
  return (
    a.os !== b.os ||
    a.modKey !== b.modKey ||
    a.supportsBiometrics !== b.supportsBiometrics ||
    a.supportsAppleCalendar !== b.supportsAppleCalendar ||
    a.supportsAppleNotes !== b.supportsAppleNotes ||
    a.supportsDictation !== b.supportsDictation
  );
}

let cachedPlatform: PlatformInfo = buildPlatformInfo(detectOsFromNavigator());
let loadPromise: Promise<PlatformInfo> | null = null;
const listeners = new Set<() => void>();

export function getPlatform(): PlatformInfo {
  return cachedPlatform;
}

export function loadPlatformInfo(): Promise<PlatformInfo> {
  if (!isDesktop) return Promise.resolve(cachedPlatform);
  if (!loadPromise) {
    loadPromise = invoke<RawPlatformInfo>("get_platform_info")
      .then((raw) => {
        if (!raw || typeof raw !== "object") return cachedPlatform;
        const resolvedOs = normalizeOs(raw.os) ?? cachedPlatform.os;
        const next = buildPlatformInfo(resolvedOs, raw);
        if (platformChanged(cachedPlatform, next)) {
          cachedPlatform = next;
          listeners.forEach((listener) => listener());
        }
        return cachedPlatform;
      })
      .catch(() => cachedPlatform);
  }
  return loadPromise;
}

export function usePlatform(): PlatformInfo {
  const [platform, setPlatform] = useState<PlatformInfo>(getPlatform);

  useEffect(() => {
    const sync = () => setPlatform(getPlatform());
    listeners.add(sync);
    sync();
    void loadPlatformInfo();
    return () => {
      listeners.delete(sync);
    };
  }, []);

  return platform;
}

export function formatShortcut(
  key: string,
  platform: Pick<PlatformInfo, "isMac" | "modKey"> = getPlatform(),
): string {
  return platform.isMac ? `${platform.modKey}${key}` : `${platform.modKey}+${key}`;
}

export function platformOsLabel(os: PlatformOs = getPlatform().os): string {
  if (os === "windows") return "Windows";
  if (os === "linux") return "Linux";
  return "macOS";
}
