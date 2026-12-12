import { useCallback, useEffect, useMemo, useRef } from "react";
import { backend, isDesktop } from "./backend";
import { CloudSyncQueue } from "./cloudSyncQueue";
import type { CloudSyncResult, Topic } from "./model";

const EDIT_DEBOUNCE_MS = 400;
const REMOTE_POLL_MS = 5_000;
const FALLBACK_SYNC_MS = 60_000;

export function useVaultBackup(
  topics: Topic[] | undefined,
  reload: () => Promise<void>,
) {
  // Content mutations update their topic timestamp. A refresh of unrelated settings
  // must not keep postponing a pending backup, even for a large imported vault.
  const revision = useMemo(
    () =>
      topics &&
      JSON.stringify(topics.map((topic) => [topic.id, topic.updated_at])),
    [topics],
  );
  const ready = revision !== undefined;
  const queue = useRef(new CloudSyncQueue());
  const lastSeenCloudVersionRef = useRef<number | null>(null);
  const aliveRef = useRef(true);

  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
    };
  }, []);

  const syncCloudNow = useCallback(async () => {
    if (!aliveRef.current || !navigator.onLine) return;
    const cloudResult = await backend.cloudSyncNow();
    lastSeenCloudVersionRef.current = cloudResult.version;
    if (aliveRef.current && cloudResult.action === "pulled") {
      window.dispatchEvent(
        new CustomEvent("bandito-cloud-synced", {
          detail: cloudResult,
        }),
      );
      await reload();
    }
  }, [reload]);

  const fullBackup = useCallback(async () => {
    if (!aliveRef.current || !navigator.onLine) return;
    // 1. Automatic Bandito Cloud sync (push local edits & pull remote updates)
    const cloud = await backend.cloudStatus().catch(() => null);
    if (aliveRef.current && cloud?.signed_in) {
      try {
        await syncCloudNow();
      } catch {
        // Conflicts or offline errors stay non-blocking and can be resolved in Settings.
      }
    }
    // 2. Optional Git backup (GitHub / VPS)
    const status = await backend.status();
    if (!aliveRef.current || !status.remote_url || status.synced) return;
    const result = await backend.sync();
    if (aliveRef.current) {
      window.dispatchEvent(
        new CustomEvent("vault-backup-synced", { detail: result }),
      );
      await reload(); // A remote edit may have arrived during the push.
    }
  }, [reload, syncCloudNow]);

  const backup = useCallback(
    () => queue.current.run("backup", fullBackup, syncCloudNow),
    [fullBackup, syncCloudNow],
  );

  // Push local edits to Bandito Cloud within <1s (400ms debounce).
  useEffect(() => {
    if (!isDesktop || revision === undefined) return;
    const timer = window.setTimeout(() => {
      void backup();
    }, EDIT_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [revision, backup]);

  // Poll the server only when the event stream or its UI listener is unavailable.
  useEffect(() => {
    if (!isDesktop || !ready) return;
    let active = true;
    let triggerTimer: number | undefined;

    function schedule() {
      window.clearTimeout(triggerTimer);
      triggerTimer = window.setTimeout(() => {
        void backup();
      }, EDIT_DEBOUNCE_MS);
    }

    function refresh() {
      if (active) void queue.current.run("remote", fullBackup, syncCloudNow);
    }

    let unsubscribe: (() => void) | undefined;
    void backend.onCloudVersionChanged(() => refresh()).then((stop) => {
      if (active) unsubscribe = stop;
      else stop();
    }).catch(() => {
      // Older desktop builds can still poll.
    });

    async function pollRemoteVersion() {
      if (!active || !navigator.onLine || document.visibilityState !== "visible") return;
      if (unsubscribe && await backend.cloudEventsConnected().catch(() => false)) return;
      if (!active) return;
      const cloud = await backend.cloudStatus().catch(() => null);
      if (cloud?.signed_in && cloud.sync_version !== lastSeenCloudVersionRef.current) {
        refresh();
      }
    }

    function onVisibilityChange() {
      if (document.visibilityState === "visible") {
        void pollRemoteVersion();
      }
    }

    function onExternalCloudSync(event: Event) {
      const detail = (event as CustomEvent<CloudSyncResult>).detail;
      if (detail && typeof detail.version === "number") {
        lastSeenCloudVersionRef.current = detail.version;
      }
    }

    const remotePoll = window.setInterval(() => {
      void pollRemoteVersion();
    }, REMOTE_POLL_MS);
    // The CLI, MCP clients and other editors can write while the window stays open.
    const fallbackSync = window.setInterval(() => {
      void backup();
    }, FALLBACK_SYNC_MS);

    window.addEventListener("online", schedule);
    window.addEventListener("focus", schedule);
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("bandito-cloud-synced", onExternalCloudSync);
    return () => {
      active = false;
      unsubscribe?.();
      window.clearTimeout(triggerTimer);
      window.clearInterval(remotePoll);
      window.clearInterval(fallbackSync);
      window.removeEventListener("online", schedule);
      window.removeEventListener("focus", schedule);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("bandito-cloud-synced", onExternalCloudSync);
    };
  }, [ready, backup, fullBackup, syncCloudNow]);
}
