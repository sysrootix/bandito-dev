// Keep at most one pending local backup and one remote refresh. A backup
// includes a cloud sync, so it also satisfies a pending remote refresh.
export class CloudSyncQueue {
  private running = false;
  private pending: "backup" | "remote" | null = null;

  async run(
    kind: "backup" | "remote",
    backup: () => Promise<void>,
    remote: () => Promise<void>,
  ) {
    if (this.pending !== "backup") this.pending = kind;
    if (this.running) return;
    this.running = true;
    try {
      while (this.pending) {
        const next = this.pending;
        this.pending = null;
        try {
          await (next === "backup" ? backup() : remote());
        } catch {
          // The next notification, edit or scheduled backup will retry.
        }
      }
    } finally {
      this.running = false;
    }
  }
}
