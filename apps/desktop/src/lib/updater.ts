import { useEffect, useState } from "react";

type UpdaterOs = "macos" | "windows" | "linux";

function detectUpdaterOs(): UpdaterOs {
  if (typeof navigator === "undefined") return "macos";
  const ua = `${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`.toLowerCase();
  if (ua.includes("win")) return "windows";
  if (ua.includes("mac") || ua.includes("darwin")) return "macos";
  if (ua.includes("linux") || ua.includes("x11")) return "linux";
  return "macos";
}

function updaterOsLabel(os: UpdaterOs): string {
  if (os === "windows") return "Windows";
  if (os === "linux") return "Linux";
  return "macOS";
}

export const RELEASES_API_URL =
  "https://api.github.com/repos/sysrootix/bandito-dev/releases?per_page=5";
export const ISSUES_NEW_URL =
  "https://github.com/sysrootix/bandito-dev/issues/new";
export const POLL_INTERVAL_MS = 300_000;
export const STARTUP_DELAY_MS = 10_000;

const DISMISSED_KEY = "bandito.updater.dismissed";
const APP_LABEL = "Bandito";

export interface GitHubReleaseAsset {
  name: string;
  browser_download_url: string;
  size?: number;
}

export interface GitHubReleaseResponse {
  tag_name: string;
  name?: string | null;
  body?: string | null;
  html_url: string;
  published_at?: string | null;
  draft?: boolean;
  prerelease?: boolean;
  assets?: GitHubReleaseAsset[];
}

export interface UpdateRelease {
  version: string;
  tagName: string;
  title: string;
  body: string;
  htmlUrl: string;
  downloadUrl: string;
  assetName: string | null;
  publishedAt: string | null;
}

export type UpdateInstallStage = "downloading" | "installing" | "restarting";

export interface UpdateInstallProgress {
  stage: UpdateInstallStage;
  percent: number;
}

export type UpdateCheckStatus =
  | "idle"
  | "checking"
  | "available"
  | "up-to-date"
  | "error";

export interface UpdaterState {
  status: UpdateCheckStatus;
  release: UpdateRelease | null;
  error: string;
  checkedAt: number | null;
  dismissedVersion: string | null;
}

export interface ParsedSemver {
  major: number;
  minor: number;
  patch: number;
  prerelease: string[];
}

export function normalizeVersion(tag: string): string {
  return tag.trim().replace(/^v/i, "");
}

export function parseSemver(version: string): ParsedSemver | null {
  const cleaned = normalizeVersion(version);
  const match =
    /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(
      cleaned,
    );
  if (!match) return null;
  const major = Number(match[1]);
  const minor = Number(match[2]);
  const patch = Number(match[3]);
  if (
    !Number.isSafeInteger(major) ||
    !Number.isSafeInteger(minor) ||
    !Number.isSafeInteger(patch)
  ) {
    return null;
  }
  const prerelease = match[4] ? match[4].split(".").filter(Boolean) : [];
  return { major, minor, patch, prerelease };
}

export function compareSemver(a: string, b: string): number {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) return 0;

  if (pa.major !== pb.major) return pa.major > pb.major ? 1 : -1;
  if (pa.minor !== pb.minor) return pa.minor > pb.minor ? 1 : -1;
  if (pa.patch !== pb.patch) return pa.patch > pb.patch ? 1 : -1;

  const aPre = pa.prerelease;
  const bPre = pb.prerelease;
  if (aPre.length === 0 && bPre.length === 0) return 0;
  if (aPre.length === 0) return 1;
  if (bPre.length === 0) return -1;

  const maxLen = Math.max(aPre.length, bPre.length);
  for (let i = 0; i < maxLen; i += 1) {
    const ai = aPre[i];
    const bi = bPre[i];
    if (ai === undefined) return -1;
    if (bi === undefined) return 1;
    if (ai === bi) continue;
    const aNum = /^\d+$/.test(ai);
    const bNum = /^\d+$/.test(bi);
    if (aNum && bNum) {
      const diff = Number(ai) - Number(bi);
      if (diff !== 0) return diff > 0 ? 1 : -1;
    } else if (aNum !== bNum) {
      return aNum ? -1 : 1;
    } else {
      return ai > bi ? 1 : -1;
    }
  }
  return 0;
}

export function isNewerVersion(latest: string, current: string): boolean {
  if (!parseSemver(latest) || !parseSemver(current)) return false;
  return compareSemver(latest, current) > 0;
}

export function pickDownloadAsset(
  assets?: GitHubReleaseAsset[],
  os: UpdaterOs = detectUpdaterOs(),
): GitHubReleaseAsset | null {
  if (!Array.isArray(assets) || assets.length === 0) return null;
  const valid = assets.filter(
    (asset) =>
      asset &&
      typeof asset.name === "string" &&
      typeof asset.browser_download_url === "string" &&
      /^https:\/\//i.test(asset.browser_download_url),
  );
  if (valid.length === 0) return null;

  if (os === "windows") {
    const exes = valid.filter((asset) => /\.exe$/i.test(asset.name));
    if (exes.length > 0) {
      return (
        exes.find((asset) => /(setup|x64|amd64)/i.test(asset.name)) ?? exes[0]
      );
    }
    const msis = valid.filter((asset) => /\.msi$/i.test(asset.name));
    if (msis.length > 0) return msis[0];
    return valid.find((asset) => /win.*\.zip$/i.test(asset.name)) ?? valid[0];
  }

  if (os === "linux") {
    const appImages = valid.filter((asset) => /\.appimage$/i.test(asset.name));
    if (appImages.length > 0) {
      return (
        appImages.find((asset) => /(amd64|x86_64|x64)/i.test(asset.name)) ??
        appImages[0]
      );
    }
    const debs = valid.filter((asset) => /\.deb$/i.test(asset.name));
    if (debs.length > 0) return debs[0];
    const rpms = valid.filter((asset) => /\.rpm$/i.test(asset.name));
    if (rpms.length > 0) return rpms[0];
    return (
      valid.find((asset) => /linux.*\.(tar\.gz|tar\.xz)$/i.test(asset.name)) ??
      valid[0]
    );
  }

  const dmgs = valid.filter((asset) => /\.dmg$/i.test(asset.name));
  if (dmgs.length > 0) {
    return (
      dmgs.find((asset) => /(aarch64|arm64|universal)/i.test(asset.name)) ??
      dmgs[0]
    );
  }
  return (
    valid.find((asset) => /\.(app\.tar\.gz|zip)$/i.test(asset.name)) ?? valid[0]
  );
}

export function parseRelease(
  payload: unknown,
  currentVersion: string,
): UpdateRelease | null {
  let candidate: unknown = payload;
  if (Array.isArray(payload)) {
    candidate = payload.find(
      (item) =>
        item &&
        typeof item === "object" &&
        !(item as Partial<GitHubReleaseResponse>).draft,
    );
  }
  if (!candidate || typeof candidate !== "object") return null;
  const data = candidate as Partial<GitHubReleaseResponse>;
  if (data.draft) return null;
  if (typeof data.tag_name !== "string" || typeof data.html_url !== "string") {
    return null;
  }
  if (!/^https:\/\//i.test(data.html_url)) return null;

  const version = normalizeVersion(data.tag_name);
  if (!isNewerVersion(version, currentVersion)) return null;

  const asset = pickDownloadAsset(data.assets);
  const title =
    typeof data.name === "string" && data.name.trim()
      ? data.name.trim()
      : `${APP_LABEL} v${version}`;

  return {
    version,
    tagName: data.tag_name.trim(),
    title,
    body: typeof data.body === "string" ? data.body.trim() : "",
    htmlUrl: data.html_url,
    downloadUrl: asset?.browser_download_url ?? data.html_url,
    assetName: asset?.name ?? null,
    publishedAt:
      typeof data.published_at === "string" ? data.published_at : null,
  };
}

export function buildFeedbackIssueUrl(
  version: string,
  platformInfo?: string,
): string {
  const fallbackOs = updaterOsLabel(detectUpdaterOs());
  const osInfo =
    platformInfo ??
    (typeof navigator !== "undefined"
      ? `${navigator.platform || fallbackOs} · ${navigator.userAgent}`
      : fallbackOs);
  const body = [
    "### Что случилось или что улучшить?",
    "",
    "",
    "---",
    `- Приложение: ${APP_LABEL} v${version}`,
    `- Система: ${osInfo}`,
  ].join("\n");
  const params = new URLSearchParams({
    labels: "beta-feedback",
    body,
  });
  return `${ISSUES_NEW_URL}?${params.toString()}`;
}

function readDismissedVersion(): string | null {
  try {
    return localStorage.getItem(DISMISSED_KEY);
  } catch {
    return null;
  }
}

let state: UpdaterState = {
  status: "idle",
  release: null,
  error: "",
  checkedAt: null,
  dismissedVersion: readDismissedVersion(),
};

const listeners = new Set<() => void>();
let configuredVersion = "0.0.0";
let inflight: Promise<UpdateRelease | null> | null = null;
let pollSubscribers = 0;
let startupTimer: ReturnType<typeof setTimeout> | null = null;
let pollInterval: ReturnType<typeof setInterval> | null = null;

function setState(patch: Partial<UpdaterState>) {
  state = { ...state, ...patch };
  listeners.forEach((listener) => listener());
}

export function getUpdaterState(): UpdaterState {
  return state;
}

export function dismissUpdate(version: string) {
  try {
    localStorage.setItem(DISMISSED_KEY, version);
  } catch {
    // Dismissal still applies for the current session.
  }
  setState({ dismissedVersion: version });
}

function friendlyUpdateError(cause: unknown): string {
  const raw =
    typeof cause === "string"
      ? cause
      : cause instanceof Error
        ? cause.message
        : "";
  const trimmed = raw.trim();
  if (
    !trimmed ||
    /load failed|failed to fetch|networkerror|abort/i.test(trimmed)
  ) {
    return "Не удалось проверить обновления. Проверьте подключение к сети.";
  }
  return trimmed;
}

function isTauriDesktop(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function checkForUpdates(options?: {
  force?: boolean;
  currentVersion?: string;
  fetchImpl?: typeof fetch;
  desktopCheckImpl?: () => Promise<GitHubReleaseResponse | null>;
}): Promise<UpdateRelease | null> {
  if (inflight) return inflight;
  const force = options?.force ?? false;
  const currentVersion = options?.currentVersion ?? configuredVersion;
  const fetchFn = options?.fetchImpl ?? fetch;

  setState({
    status: "checking",
    error: "",
    ...(force ? { dismissedVersion: null } : {}),
  });

  if (force) {
    try {
      localStorage.removeItem(DISMISSED_KEY);
    } catch {
      // Ignore storage errors.
    }
  }

  inflight = (async () => {
    try {
      let payload: unknown;
      if (options?.desktopCheckImpl) {
        payload = await options.desktopCheckImpl();
      } else if (!options?.fetchImpl && isTauriDesktop()) {
        const { backend } = await import("./backend");
        payload = await backend.checkForUpdates();
      } else {
        const response = await fetchFn(RELEASES_API_URL, {
          headers: {
            Accept: "application/vnd.github+json",
          },
        });
        if (!response.ok) {
          throw new Error(`Не удалось проверить обновления (код ${response.status}).`);
        }
        payload = (await response.json()) as unknown;
      }
      const release = parseRelease(payload, currentVersion);
      setState({
        status: release ? "available" : "up-to-date",
        release,
        error: "",
        checkedAt: Date.now(),
      });
      return release;
    } catch (cause) {
      const message = friendlyUpdateError(cause);
      setState({
        status: state.release ? "available" : "error",
        error: message,
        checkedAt: Date.now(),
      });
      return state.release;
    } finally {
      inflight = null;
    }
  })();

  return inflight;
}

export function startUpdatePolling(currentVersion: string): () => void {
  configuredVersion = currentVersion;
  pollSubscribers += 1;
  if (pollSubscribers === 1) {
    startupTimer = setTimeout(() => {
      startupTimer = null;
      void checkForUpdates({ currentVersion: configuredVersion });
    }, STARTUP_DELAY_MS);
    pollInterval = setInterval(() => {
      void checkForUpdates({ currentVersion: configuredVersion });
    }, POLL_INTERVAL_MS);
  }

  return () => {
    pollSubscribers = Math.max(0, pollSubscribers - 1);
    if (pollSubscribers === 0) {
      if (startupTimer) {
        clearTimeout(startupTimer);
        startupTimer = null;
      }
      if (pollInterval) {
        clearInterval(pollInterval);
        pollInterval = null;
      }
    }
  };
}

export function openChangelogModal() {
  window.dispatchEvent(new CustomEvent("bandito-open-changelog"));
}

export function useUpdater(currentVersion?: string) {
  const [snapshot, setSnapshot] = useState<UpdaterState>(state);

  useEffect(() => {
    if (currentVersion) configuredVersion = currentVersion;
    const sync = () => setSnapshot(state);
    listeners.add(sync);
    sync();
    return () => {
      listeners.delete(sync);
    };
  }, [currentVersion]);

  const dismissed =
    !!snapshot.release && snapshot.dismissedVersion === snapshot.release.version;

  return {
    ...snapshot,
    dismissed,
    checkNow: () =>
      checkForUpdates({
        force: true,
        currentVersion: currentVersion ?? configuredVersion,
      }),
    dismiss: () => {
      if (snapshot.release) dismissUpdate(snapshot.release.version);
    },
  };
}
