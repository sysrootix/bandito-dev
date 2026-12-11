import { useSyncExternalStore } from "react";

const storageKey = "bandito.githubAutoSyncInterval";
const changeEvent = "bandito-github-auto-sync-changed";

export const githubSyncSchedules = [
  { value: "300000", label: "Каждые 5 мин" },
  { value: "900000", label: "Каждые 15 мин" },
  { value: "3600000", label: "Каждый час" },
  { value: "0", label: "Только вручную" },
];

function readSchedule() {
  const saved = localStorage.getItem(storageKey);
  return (
    githubSyncSchedules.find(({ value }) => value === saved) ??
    githubSyncSchedules[0]
  );
}

export function setGithubSyncSchedule(value: string) {
  if (!githubSyncSchedules.some((schedule) => schedule.value === value)) return;
  localStorage.setItem(storageKey, value);
  window.dispatchEvent(new Event(changeEvent));
}

function subscribe(notify: () => void) {
  const onStorage = (event: StorageEvent) => {
    if (event.key === storageKey || event.key === null) notify();
  };
  window.addEventListener("storage", onStorage);
  window.addEventListener(changeEvent, notify);
  return () => {
    window.removeEventListener("storage", onStorage);
    window.removeEventListener(changeEvent, notify);
  };
}

export function useGithubSyncSchedule() {
  return useSyncExternalStore(subscribe, readSchedule);
}

export function startGithubSyncTimer(intervalMs: number, sync: () => void) {
  if (!intervalMs) return;
  const timer = window.setInterval(sync, intervalMs);
  return () => window.clearInterval(timer);
}
