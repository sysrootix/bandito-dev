import { useCallback, useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { errorMessage } from "../components/shared";
import { backend, isDesktop } from "./backend";
import { startGithubSyncTimer, useGithubSyncSchedule } from "./githubAutoSync";
import type { LinkedRepo, LinkedRepoSyncResult, RepoStage } from "./model";

function changed(result: LinkedRepoSyncResult, previous?: LinkedRepo) {
  return !!(
    result.importedNotes ||
    result.updatedNotes ||
    result.removedNotes ||
    result.createdTopics ||
    (previous && previous.topicCount !== result.repo.topicCount)
  );
}

export function useLinkedRepos(reload: () => Promise<void>) {
  const [repos, setRepos] = useState<LinkedRepo[]>([]);
  const [pending, setPending] = useState("");
  const [stage, setStage] = useState<RepoStage | null>(null);
  const [error, setError] = useState("");
  const [listError, setListError] = useState("");
  const inFlight = useRef(false);
  const lastFocusSync = useRef(0);
  const generation = useRef(0);
  const alive = useRef(false);
  const schedule = useGithubSyncSchedule();
  const intervalMs = Number(schedule.value) || 0;

  const refresh = useCallback(async () => {
    const request = ++generation.current;
    try {
      const entries = await backend.listLinkedRepos();
      if (alive.current && request === generation.current) {
        setRepos(entries);
        setListError("");
      }
      return entries;
    } catch (cause) {
      if (alive.current && request === generation.current)
        setListError(errorMessage(cause));
      throw cause;
    }
  }, []);

  const run = useCallback(
    async (key: string, job: () => Promise<boolean>, quiet = false) => {
      if (inFlight.current || !alive.current) return false;
      inFlight.current = true;
      setPending(key);
      setStage(
        key === "connect"
          ? "cloning"
          : key === "focus" || key.startsWith("disconnect:")
            ? null
            : "pulling",
      );
      if (!quiet) setError("");
      try {
        const needsReload = await job();
        if (alive.current && needsReload) await reload();
        return true;
      } catch (cause) {
        if (alive.current && !quiet) {
          setError(errorMessage(cause));
          // The vault may have received new notes before the remote rejected a push.
          await reload().catch(() => {});
        }
        return false;
      } finally {
        if (alive.current) {
          await refresh().catch(() => {});
          setPending("");
          setStage(null);
        }
        inFlight.current = false;
      }
    },
    [refresh, reload],
  );

  useEffect(() => {
    alive.current = true;
    let active = true;
    let stop: UnlistenFn | undefined;
    void refresh().catch(() => {});
    const syncAllQuiet = () => {
      if (inFlight.current || !active) return;
      void run(
        "focus",
        async () => {
          let needsReload = false;
          for (const repo of await refresh()) {
            if (!active) break;
            try {
              const result = await backend.syncLinkedRepo(repo.id, setStage);
              needsReload = changed(result, repo) || needsReload;
            } catch {
              // Pull can update the vault before push reports an error.
              needsReload = true;
            }
          }
          return needsReload;
        },
        true,
      );
    };
    const onFocus = () => {
      if (!intervalMs || inFlight.current || Date.now() - lastFocusSync.current < 45_000)
        return;
      lastFocusSync.current = Date.now();
      syncAllQuiet();
    };
    const stopTimer = startGithubSyncTimer(intervalMs, () => {
      lastFocusSync.current = Date.now();
      syncAllQuiet();
    });
    window.addEventListener("focus", onFocus);
    if (isDesktop) {
      void listen("linked-repo-changed", () => {
        if (!active) return;
        void refresh().catch(() => {});
        void reload().catch((cause) => {
          if (active) setError(errorMessage(cause));
        });
      })
        .then((unlisten) => {
          if (active) stop = unlisten;
          else unlisten();
        })
        .catch((cause) => {
          if (active) setError(errorMessage(cause));
        });
    }
    return () => {
      active = false;
      alive.current = false;
      ++generation.current;
      stop?.();
      stopTimer?.();
      window.removeEventListener("focus", onFocus);
    };
  }, [intervalMs, refresh, reload, run]);

  return {
    repos,
    pending,
    stage,
    error,
    listError,
    refresh,
    clearError: () => setError(""),
    connect: (address: string) =>
      run("connect", async () => {
        await backend.connectGithubRepo(address, setStage);
        return true;
      }),
    sync: (id: string) =>
      run(id, async () =>
        changed(
          await backend.syncLinkedRepo(id, setStage),
          repos.find((repo) => repo.id === id),
        ),
      ),
    disconnect: (id: string, removeNotes: boolean) =>
      run("disconnect:" + id, async () => {
        await backend.disconnectLinkedRepo(id, removeNotes);
        return removeNotes;
      }),
  };
}
export type LinkedRepoController = ReturnType<typeof useLinkedRepos>;
