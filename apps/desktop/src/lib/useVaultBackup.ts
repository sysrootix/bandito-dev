import { useEffect, useMemo } from "react";
import { backend, isDesktop } from "./backend";
import type { Topic } from "./model";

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
  useEffect(() => {
    if (!isDesktop || revision === undefined) return;
    let active = true;
    let timer: number;
    let running = false;
    async function backup() {
      if (running || !navigator.onLine) return;
      running = true;
      try {
        // 1. Automatic Bandito Cloud sync (push local edits & pull remote updates)
        const cloud = await backend.cloudStatus().catch(() => null);
        if (active && cloud?.signed_in) {
          try {
            const cloudResult = await backend.cloudSyncNow();
            if (active && cloudResult.action === "pulled") {
              window.dispatchEvent(
                new CustomEvent("bandito-cloud-synced", {
                  detail: cloudResult,
                }),
              );
              await reload();
            }
          } catch {
            // Conflicts or offline errors stay non-blocking and can be resolved in Settings.
          }
        }
        // 2. Optional Git backup (GitHub / VPS)
        const status = await backend.status();
        if (!active || !status.remote_url || status.synced) return;
        const result = await backend.sync();
        if (active) {
          window.dispatchEvent(
            new CustomEvent("vault-backup-synced", { detail: result }),
          );
          await reload(); // A remote edit may have arrived during the push.
        }
      } catch {
        // Keep local changes. Retry on the next edit, reconnect or return to the app.
      } finally {
        running = false;
      }
    }
    function schedule() {
      window.clearTimeout(timer);
      timer = window.setTimeout(backup, 2000);
    }
    schedule();
    // The CLI, MCP clients and other editors can write while the window stays open.
    const externalEdits = window.setInterval(backup, 60_000);
    window.addEventListener("online", schedule);
    window.addEventListener("focus", schedule);
    return () => {
      active = false;
      window.clearTimeout(timer);
      window.clearInterval(externalEdits);
      window.removeEventListener("online", schedule);
      window.removeEventListener("focus", schedule);
    };
  }, [revision, reload]);
}
