import { useEffect, useMemo, useRef, useState } from "react";
import type { GitHubReleaseResponse } from "./updater";
import type { GoogleAccount, MailAttachment, MailPage, MailThread, OutgoingMail } from "./mail";
import { listen } from "@tauri-apps/api/event";
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  makeDemo,
  demoHarvestSources,
  demoHarvestSelection,
  demoExtractMemories,
  demoApplyMemories,
  demoAsk,
  demoDictation,
  demoCalendarSources,
  demoAppleCalendars,
  demoOpenExternalUrl,
  demoCalendarEvents,
  demoConnectCalendar,
  demoDisconnectCalendar,
  demoImportAppleNotes,
  demoImportFolder,
  demoImportFolderTree,
  demoApplyBrainStructure,
  demoCreateTopic,
  demoDeleteTopic,
  demoClearSamples,
  demoSecrets,
  demoSync,
  demoDiscovery,
  demoLinkedRepos,
  demoConnectRepo,
  demoSyncRepo,
  demoDisconnectRepo,
  demoConnect,
  demoImport,
  demoCloudStatus,
  demoAuth,
  demoLogout,
  demoCloudSync,
} from "./demo";
import type {
  AppleCalendarInfo,
  AppleNotesImportReport,
  ApprovedHarvestItem,
  HarvestApplyResult,
  HarvestExtractResult,
  HarvestCount,
  HarvestFilters,
  HarvestProgress,
  HarvestSourceInfo,
  CalendarEventItem,
  GoogleCalendar,
  CalendarSource,
  FolderImportResult,
  TreeImportReport,
  MemoryAnswer,
  LinkedRepo,
  LinkedRepoSyncResult,
  RepoStage,
  DiscoveryReport,
  GranolaImportReport,
  CloudSessionStatus,
  CloudSyncResult,
  Note,
  Topic,
  SearchHit,
  SecretMeta,
  SyncStatus,
  TaskItem,
  VaultSettings,
  VaultSnapshot,
} from "./model";

export const isDesktop = "__TAURI_INTERNALS__" in window;
const demo = isDesktop ? null : makeDemo();
function topic(id: string) {
  const found = demo?.topics.find((item) => item.id === id);
  if (!found) throw new Error("Тема не найдена");
  return found;
}
function setDemoMemoryInstruction(toolId: string, enabled: boolean) {
  const tool = demoDiscovery.ai_tools.find((item) => item.id === toolId);
  if (tool && ["codex", "claude-code", "gemini"].includes(toolId))
    Object.assign(tool, { memory_instruction_enabled: enabled });
}
async function call<T>(
  command: string,
  args: Record<string, unknown>,
  preview: () => T | Promise<T>,
): Promise<T> {
  return isDesktop
    ? invoke<T>(command, args)
    : structuredClone(await preview());
}
function demoBackupStatus(): SyncStatus {
  const { github, vps } = demoSync;
  demoSync.remote_url = github?.remote_url ?? vps?.remote_url ?? null;
  demoSync.synced = !!demoSync.remote_url && github?.synced !== false && vps?.synced !== false;
  if (demo) {
    demo.settings.github_backup_remote = github?.remote_url;
    demo.settings.vps_backup_remote = vps?.remote_url;
  }
  return demoSync;
}
const now = () => new Date().toISOString();
function desktopGoogle(): never {
  throw new Error(
    "Для подключения Google откройте приложение Bandito на компьютере.",
  );
}
let connectingGoogle: Promise<GoogleAccount> | null = null;
const accountsChanged = () =>
  window.dispatchEvent(new Event("google-accounts-changed"));

// Reuse the app's loaded topics for links without retaining a signed-out vault.
let loadedTopics: WeakRef<Topic[]> | undefined;
let snapshotSequence = 0;
const topicListeners = new Set<(topics: Topic[]) => void>();
export function watchTopics(listener: (topics: Topic[]) => void) {
  const topics = loadedTopics?.deref();
  if (topics) listener(topics);
  topicListeners.add(listener);
  return () => {
    topicListeners.delete(listener);
  };
}
async function snapshot() {
  const sequence = ++snapshotSequence;
  const result = await call<VaultSnapshot>("get_snapshot", {}, () => demo!);
  if (sequence === snapshotSequence) {
    loadedTopics = new WeakRef(result.topics);
    for (const listener of topicListeners) listener(result.topics);
  }
  return result;
}

export type Revision = { revision_id: string; note: Note };
// Both editor forms call updateNote synchronously in their submit handlers.
// Reuse their busy guards, reload and close logic for a restore. Never leave
// a pending revision behind if validation or a busy parent rejects the submit.
let submittedRevision: Revision | undefined;
export function submitRevision(form: HTMLFormElement, revision: Revision) {
  submittedRevision = revision;
  try {
    form.requestSubmit();
    return !submittedRevision;
  } finally {
    submittedRevision = undefined;
  }
}

export const backend = {
  getNoteHistory: (noteId: string) =>
    call<Revision[]>("get_note_history", { noteId }, () => []),
  restoreNoteVersion: (topicId: string, noteId: string, revisionId: string) =>
    invoke<Note>("restore_note_version", { topicId, noteId, revisionId }),
  pingMcpServer: () =>
    call<{
      ok: boolean;
      latency_ms: number;
      tools_count: number;
      error: string | null;
    }>("ping_mcp_server", {}, () => ({
      ok: false,
      latency_ms: 0,
      tools_count: 0,
      error: "Desktop only",
    })),
  exportVaultObsidianZip: () => invoke<boolean>("export_vault_obsidian_zip"),
  connectGoogleAccount: () => {
    connectingGoogle ??= call<GoogleAccount>(
      "connect_google_account",
      {},
      desktopGoogle,
    )
      .then((account) => {
        accountsChanged();
        return account;
      })
      .finally(() => {
        connectingGoogle = null;
      });
    return connectingGoogle;
  },
  listGoogleAccounts: () =>
    call<GoogleAccount[]>("list_google_accounts", {}, () => []),
  disconnectGoogleAccount: async (accountId: string) => {
    await call<void>("disconnect_google_account", { accountId }, desktopGoogle);
    accountsChanged();
  },
  listMailAccounts: () =>
    call<(GoogleAccount & { provider: "gmail" })[]>(
      "list_mail_accounts",
      {},
      () => [],
    ),
  listMailMessages: (args: {
    accountId?: string;
    query?: string;
    maxResults: number;
    pageTokens?: Record<string, string>;
  }) =>
    call<MailPage>("list_mail_messages", args, () => ({
      messages: [],
      errors: [],
      nextPageTokens: {},
    })),
  getMailMessage: (accountId: string, messageId: string) =>
    call<MailThread>(
      "get_mail_message",
      { accountId, messageId },
      desktopGoogle,
    ),
  pickMailAttachment: () =>
    call<MailAttachment | null>("pick_mail_attachment", {}, desktopGoogle),
  sendMailMessage: (args: OutgoingMail) =>
    call<{ id: string; threadId: string }>(
      "send_mail_message",
      { ...args },
      desktopGoogle,
    ),
  markMailRead: (accountId: string, messageId: string) =>
    call<void>("mark_mail_read", { accountId, messageId }, desktopGoogle),
  scanDeviceMemories: () =>
    call<HarvestSourceInfo[]>(
      "scan_device_memories",
      {},
      () => demoHarvestSources,
    ),
  countMatchingSessions: (sourceIds: string[], filters: HarvestFilters) =>
    call<HarvestCount>(
      "count_matching_sessions",
      { sourceIds, ...filters },
      () => {
        const { selected, total } = demoHarvestSelection(sourceIds, filters);
        return { matching: selected.length, total };
      },
    ),
  async extractDeviceMemories(
    sourceIds: string[],
    useAi: boolean,
    filters: HarvestFilters,
    onProgress: (progress: HarvestProgress) => void,
  ) {
    if (!isDesktop) return demoExtractMemories(demo!, sourceIds, filters);
    const runId = crypto.randomUUID();
    const unlisten = await listen<HarvestProgress>(
      "harvest-progress",
      ({ payload }) => {
        if (payload.runId === runId) onProgress(payload);
      },
    );
    try {
      return await invoke<HarvestExtractResult>("extract_device_memories", {
        sourceIds,
        useAi,
        ...filters,
        runId,
      });
    } finally {
      unlisten();
    }
  },
  applyHarvestedMemories: (items: ApprovedHarvestItem[]) =>
    call<HarvestApplyResult>("apply_harvested_memories", { items }, () =>
      demoApplyMemories(demo!, items),
    ),
  askAiMemory: (args: {
    provider: string;
    question: string;
    displayName?: string | null;
    topicId?: string;
  }) => call<MemoryAnswer>("ask_ai_memory", args, () => demoAsk(demo!, args)),
  startDictation: () => call("start_dictation", {}, demoDictation.start),
  stopDictation: () => call("stop_dictation", {}, demoDictation.stop),
  listAppleCalendars: () =>
    call<AppleCalendarInfo[]>(
      "list_apple_calendars",
      {},
      () => demoAppleCalendars,
    ),
  openExternalUrl: (url: string) =>
    call<void>("open_external_url", { url }, () => demoOpenExternalUrl(url)),
  listCalendarSources: () =>
    call<CalendarSource[]>(
      "list_calendar_sources",
      {},
      () => demoCalendarSources,
    ),
  connectCalendarSource: (args: {
    kind: CalendarSource["kind"];
    name: string;
    url?: string;
  }) =>
    call<CalendarSource[]>("connect_calendar_source", args, () =>
      demoConnectCalendar(args),
    ),
  disconnectCalendarSource: (args: { id: string }) =>
    call<CalendarSource[]>("disconnect_calendar_source", args, () =>
      demoDisconnectCalendar(args.id),
    ),
  listGoogleCalendars: (accountId: string) =>
    call<GoogleCalendar[]>("list_google_calendars", { accountId }, () => []),
  getCalendarAgenda: (args: { startDate: string; endDate: string }) =>
    call<{ events: CalendarEventItem[]; warnings: string[] }>(
      "get_calendar_agenda",
      args,
      () => ({
        events: demoCalendarEvents(args),
        warnings: [],
      }),
    ),
  getCalendarEvents: (args: { startDate: string; endDate: string }) =>
    call<CalendarEventItem[]>("get_calendar_events", args, () =>
      demoCalendarEvents(args),
    ),
  importAppleNotes: () =>
    call<AppleNotesImportReport>("import_apple_notes_now", {}, () =>
      demoImportAppleNotes(demo!),
    ),
  pickFolderAndImport: (args: { targetTopicId?: string } = {}) =>
    call<FolderImportResult>("pick_folder_and_import", args, () =>
      demoImportFolder(topic(args.targetTopicId || "today")),
    ),
  pickBrainFolderAndImport: (args: { rootParentId?: string } = {}) =>
    call<TreeImportReport | null>("pick_brain_folder_and_import", args, () =>
      demoImportFolderTree(demo!, args.rootParentId),
    ),
  applyBrainStructure: () =>
    call<Topic[]>("apply_brain_structure", {}, () =>
      demoApplyBrainStructure(demo!),
    ),
  discover: () =>
    call<DiscoveryReport>("discover_environment", {}, () => demoDiscovery),
  connectTool: (toolId: string) =>
    call<string>("connect_discovered_tool", { toolId }, () => {
      const message = demoConnect(toolId, true);
      setDemoMemoryInstruction(toolId, true);
      return message;
    }),
  disconnectTool: (toolId: string) =>
    call<string>("disconnect_discovered_tool", { toolId }, () => {
      const message = demoConnect(toolId, false);
      setDemoMemoryInstruction(toolId, false);
      return message;
    }),
  setMemoryInstruction: (toolId: string, enabled: boolean) =>
    call<void>("set_memory_instruction", { toolId, enabled }, () => {
      setDemoMemoryInstruction(toolId, enabled);
    }),
  importGranola: (customDir?: string) =>
    call<GranolaImportReport>("import_granola_now", { customDir }, () =>
      demoImport(demo!, customDir),
    ),
  listLinkedRepos: () =>
    call<LinkedRepo[]>("list_linked_repos", {}, () => demoLinkedRepos),
  connectGithubRepo: (repo: string, onProgress?: (stage: RepoStage) => void) =>
    call<LinkedRepoSyncResult>(
      "connect_github_repo",
      { repo, progress: isDesktop ? new Channel<RepoStage>(onProgress) : null },
      () => demoConnectRepo(demo!, repo),
    ),
  syncLinkedRepo: (repoId: string, onProgress?: (stage: RepoStage) => void) =>
    call<LinkedRepoSyncResult>(
      "sync_linked_repo",
      { repoId, progress: isDesktop ? new Channel<RepoStage>(onProgress) : null },
      () => demoSyncRepo(demo!, repoId),
    ),
  disconnectLinkedRepo: (repoId: string, removeNotes: boolean) =>
    call<void>("disconnect_linked_repo", { repoId, removeNotes }, () =>
      demoDisconnectRepo(demo!, repoId, removeNotes),
    ),
  githubCreate: (repoName: string) =>
    call<{ remote_url: string; status: SyncStatus | null; sync_error: string | null }>("github_create_repo_and_attach", { repoName }, () => {
      if (
        !/^[a-z0-9_.][a-z0-9_.-]*$/i.test(repoName) ||
        ["..", "."].includes(repoName)
      )
        throw new Error("Проверьте название репозитория.");
      const slug = "demo/" + repoName;
      if (demoDiscovery.github.repos.includes(slug))
        throw new Error("Такой репозиторий уже существует.");
      demoDiscovery.github.repos.unshift(slug);
      const remote_url = "https://github.com/" + slug + ".git";
      demoSync.github = { remote_url, synced: true };
      return { remote_url, status: demoBackupStatus(), sync_error: null };
    }),
  cloudStatus: () =>
    call<CloudSessionStatus>("cloud_status", {}, demoCloudStatus),
  cloudRegister: (
    serverUrl: string,
    email: string,
    password: string,
    displayName: string | null,
  ) =>
    call<CloudSessionStatus>(
      "cloud_register",
      { serverUrl, email, password, displayName },
      () => demoAuth(serverUrl, email, password, true, displayName),
    ),
  cloudLogin: (serverUrl: string, email: string, password: string, legacyPhrase?: string) =>
    call<CloudSessionStatus>(
      "cloud_login",
      { serverUrl, email, password, legacyPhrase },
      () => demoAuth(serverUrl, email, password, false),
    ),
  cloudLogout: () => call<CloudSessionStatus>("cloud_logout", {}, demoLogout),
  cloudEventsConnected: () => invoke<boolean>("cloud_events_connected"),
  onCloudVersionChanged: (changed: (version: number) => void) =>
    listen<number>("bandito:cloud-version-changed", ({ payload }) => changed(payload)),
  cloudSyncNow: () =>
    call<CloudSyncResult>("cloud_sync_now", {}, () => demoCloudSync(demo!)),
  cloudSyncResolve: (direction: "push" | "pull") =>
    call<CloudSyncResult>("cloud_sync_resolve", { direction }, () =>
      demoCloudSync(demo!),
    ),
  snapshot,
  status: () => call<SyncStatus>("get_sync_status", {}, () => demoSync),
  createTopicCustom: (
    title: string,
    group: string,
    icon: string,
    privateByDefault: boolean,
    parentId?: string | null,
  ) =>
    call<Topic>(
      "create_topic_custom",
      { title, group, icon, privateByDefault, parentId },
      () =>
        demoCreateTopic(demo!, title, group, icon, privateByDefault, parentId),
    ),
  deleteNote: (topicId: string, noteId: string) =>
    call<void>("delete_note", { topicId, noteId }, () => {
      const item = topic(topicId);
      const index = item.notes.findIndex((note) => note.id === noteId);
      if (index < 0) throw new Error("Заметка не найдена.");
      item.notes.splice(index, 1);
      item.updated_at = now();
      item.unread = Math.min(item.unread, item.notes.length);
    }),
  deleteTopic: (topicId: string) =>
    call<void>("delete_topic", { topicId }, () =>
      demoDeleteTopic(demo!, topicId),
    ),
  clearSampleData: () =>
    call<VaultSnapshot>("clear_sample_data", {}, () => demoClearSamples(demo!)),
  createNote: (topicId: string, title: string, body: string, source: string) =>
    call<Note>("create_note", { topicId, title, body, source }, () => {
      const item = topic(topicId);
      const note = {
        id: crypto.randomUUID(),
        topic_id: topicId,
        title,
        body,
        source,
        created_at: now(),
        updated_at: now(),
      };
      item.notes.unshift(note);
      item.updated_at = note.updated_at;
      return note;
    }),
  updateNote: (topicId: string, noteId: string, body: string): Promise<Note> => {
    if (submittedRevision) {
      const { note, revision_id } = submittedRevision;
      if (note.topic_id !== topicId || note.id !== noteId)
        return Promise.reject(new Error("Revision belongs to a different note"));
      submittedRevision = undefined;
      return backend.restoreNoteVersion(topicId, noteId, revision_id);
    }
    return call<Note>("update_note", { topicId, noteId, body }, () => {
      const item = topic(topicId);
      const note = item.notes.find((n) => n.id === noteId);
      if (!note) throw new Error("Заметка не найдена");
      note.body = body;
      note.updated_at = item.updated_at = now();
      return note;
    });
  },
  addTask: (topicId: string, text: string, source: string) =>
    call<TaskItem>("add_task", { topicId, text, source }, () => {
      const task = { id: crypto.randomUUID(), text, source, done: false };
      topic(topicId).tasks.push(task);
      return task;
    }),
  toggleTask: (topicId: string, taskId: string) =>
    call<TaskItem>("toggle_task", { topicId, taskId }, () => {
      const task = topic(topicId).tasks.find((t) => t.id === taskId);
      if (!task) throw new Error("Задача не найдена");
      task.done = !task.done;
      return task;
    }),
  deleteTask: (topicId: string, taskId: string) =>
    call<void>("delete_task", { topicId, taskId }, () => {
      const item = topic(topicId);
      const index = item.tasks.findIndex((task) => task.id === taskId);
      if (index < 0) throw new Error("Задача не найдена");
      item.tasks.splice(index, 1);
      item.updated_at = now();
    }),
  markRead: (topicId: string) =>
    call<void>("mark_topic_read", { topicId }, () => {
      topic(topicId).unread = 0;
    }),
  searchNotesFts: (query: string, topicId?: string, limit = 30) =>
    invoke<NoteHit[]>("search_notes_fts", { query, topicId, limit }),
  search: (query: string) =>
    call<SearchHit[]>("search_memory", { query }, () =>
      demo!.topics.flatMap((t) =>
        t.notes
          .filter((n) =>
            [t.title, n.title, n.body]
              .join(" ")
              .toLowerCase()
              .includes(query.trim().toLowerCase()),
          )
          .map((n) => ({
            topic_id: t.id,
            topic_title: t.title,
            note_id: n.id,
            title: n.title,
            snippet: n.body.slice(0, 150),
          })),
      ),
    ),
  saveSettings: (settings: VaultSettings) =>
    call<void>("save_settings", { settings }, () => {
      demo!.settings = structuredClone(settings);
    }),
  sync: (remoteUrl?: string, privateGithub = false, target?: "github" | "vps") =>
    call<SyncStatus>("sync_now", { remoteUrl, privateGithub, target }, () => {
      if (
        !/^(https:\/\/[^\s@]+\/|ssh:\/\/[^\s]+\/|git@github\.com:)[^\s]+/.test(
          remoteUrl || demoSync.remote_url || "",
        )
      )
        throw new Error("Проверьте адрес хранилища");
      if (remoteUrl) {
        const kind = /^(?:https:\/\/github\.com\/|ssh:\/\/(?:git@)?github\.com\/|git@github\.com:)/i.test(remoteUrl) ? "github" : "vps";
        if (target && target !== kind) throw new Error("Адрес не соответствует выбранной копии.");
        demoSync[kind] = { remote_url: remoteUrl, synced: true };
      }
      if (target && !demoSync[target]) throw new Error("Копия отключена.");
      for (const kind of ["github", "vps"] as const) {
        const backup = demoSync[kind];
        if (backup && (!target || target === kind)) backup.synced = true;
      }
      demoSync.dirty_files = 0;
      return demoBackupStatus();
    }),
  disconnectBackup: (target: "github" | "vps") =>
    call<SyncStatus>("disconnect_backup", { target }, () => {
      delete demoSync[target];
      return demoBackupStatus();
    }),
  backupNoteSelection: (noteIds?: string[]) =>
    call<string[]>("backup_note_selection", { noteIds }, () => {
      if (noteIds) {
        demo!.settings.backup_note_ids = [...noteIds];
        if (demoSync.github) demoSync.github.synced = false;
        if (demoSync.vps) demoSync.vps.synced = false;
        demoBackupStatus();
      }
      return demo!.settings.backup_note_ids ?? [];
    }),
  listSecrets: () => call<SecretMeta[]>("list_secrets", {}, () => demoSecrets),
  setSecret: (name: string, value: string, note: string) =>
    call<void>("set_secret", { name, value, note }, () => {
      const meta = { name, note, updated_at: now() };
      const i = demoSecrets.findIndex((s) => s.name === name);
      if (i < 0) demoSecrets.push(meta);
      else demoSecrets[i] = meta;
    }),
  checkForUpdates: () =>
    call<GitHubReleaseResponse | null>("check_for_updates", {}, () => null),
  installAppUpdate: (downloadUrl: string) =>
    call<void>("install_app_update", { downloadUrl }, () => {
      throw new Error(
        "Автоматическое обновление доступно только в приложении Bandito.",
      );
    }),
  submitFeedback: (args: {
    kind: "bug" | "idea";
    title: string;
    body: string;
    appVersion: string;
  }) =>
    call<{ ok: boolean; id: string }>("submit_feedback", args, () => ({
      ok: true,
      id: crypto.randomUUID(),
    })),
};

type NoteHit = SearchHit & { updated_at: string };

function localNotes(topics: Topic[], query: string, topicId: string | undefined, limit: number) {
  const hits: NoteHit[] = [];
  const needle = query.toLowerCase();
  for (const topic of topics) {
    if (topicId && topic.id !== topicId) continue;
    for (const note of topic.notes) {
      if (![topic.title, note.title, note.body, note.source].some((text) =>
        text.toLowerCase().includes(needle),
      )) continue;
      hits.push({
        topic_id: topic.id, topic_title: topic.title, note_id: note.id,
        title: note.title, snippet: note.body.slice(0, 160), updated_at: note.updated_at,
      });
      if (hits.length >= limit) return hits;
    }
  }
  return hits;
}

const noHits: NoteHit[] = [];

export function useNoteSearch(topics: Topic[], text: string, limit: number, topicId?: string) {
  const query = text.trim();
  const request = useMemo(
    () => ({ topics, query, topicId, limit }),
    [topics, query, topicId, limit],
  );
  const sequence = useRef(0);
  const [result, setResult] = useState<{
    request: typeof request;
    hits: NoteHit[];
    error?: unknown;
  }>();
  useEffect(() => {
    if (!isDesktop || !query || !limit) return;
    const id = ++sequence.current;
    const timer = setTimeout(() => {
      backend.searchNotesFts(query, topicId, limit).then(
        (hits) => {
          if (sequence.current === id) setResult({ request, hits });
        },
        (error) => {
          if (sequence.current === id) setResult({ request, hits: noHits, error });
        },
      );
    }, 120);
    return () => {
      sequence.current++;
      clearTimeout(timer);
    };
  }, [request, query, topicId, limit]);
  const fallback = useMemo(
    () => !isDesktop && query && limit ? localNotes(topics, query, topicId, limit) : noHits,
    [topics, query, topicId, limit],
  );
  const current = result?.request === request ? result : undefined;
  return {
    hits: current?.hits ?? fallback,
    pending: isDesktop && !!query && !!limit && !current,
    error: current?.error,
  };
}
