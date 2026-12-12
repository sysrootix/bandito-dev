export interface TaskItem {
  id: string;
  text: string;
  done: boolean;
  source: string;
}
export interface Note {
  id: string;
  topic_id: string;
  title: string;
  body: string;
  created_at: string;
  updated_at: string;
  source: string;
}
export interface Topic {
  parent_id?: string | null;
  id: string;
  group: string;
  title: string;
  subtitle: string;
  icon: string;
  icon_bg: string;
  updated_at: string;
  unread: number;
  summary: string;
  private_by_default: boolean;
  tasks: TaskItem[];
  notes: Note[];
}
export const brainFolders = [
  [
    "inbox",
    "Входящие",
    "inbox",
    "Запишите идею подарка или сохраните ссылку, чтобы разобрать позже.",
  ],
  [
    "me",
    "О себе",
    "home",
    "Запишите, как к вам обращаться и в какое время вам удобно созваниваться.",
  ],
  [
    "projects",
    "Проекты",
    "rocket",
    "Соберите в одной теме билеты и план поездки, а в другой — смету на ремонт.",
  ],
  [
    "areas",
    "Сферы",
    "layers",
    "Храните здесь то, чем занимаетесь регулярно, например план тренировок или семейный бюджет.",
  ],
  [
    "knowledge",
    "База знаний",
    "book",
    "Сохраните рецепт любимого пирога или инструкцию по настройке принтера.",
  ],
  [
    "archive",
    "Архив",
    "folder",
    "Перенесите сюда план прошлой поездки или записи о законченном ремонте.",
  ],
] as const;

export interface TreeImportReport {
  folder_name: string;
  created_topics: number;
  imported_notes: number;
  skipped_duplicates: number;
  skipped_files: number;
}
export interface SearchHit {
  topic_id: string;
  topic_title: string;
  note_id: string;
  title: string;
  snippet: string;
}
export interface AiConnection {
  id: string;
  name: string;
  icon: string;
  color: string;
  enabled: boolean;
  description: string;
  allowed_topics: string[];
  allow_all_public?: boolean;
  model?: string | null;
  reasoning_effort?: "low" | "medium" | "high" | null;
}
export function canReadTopic(
  connection: AiConnection | undefined,
  topic: Topic,
) {
  if (!connection || connection.allow_all_public)
    return !topic.private_by_default;
  return (
    connection.allowed_topics.includes(topic.id) &&
    (connection.enabled || !topic.private_by_default)
  );
}

// A folder filter can only descend through topics the assistant can already read.
export function scopedTopicIds(allowed: Topic[], root?: string): Set<string> {
  if (!root) return new Set(allowed.map((topic) => topic.id));
  const ids = new Set<string>();
  if (!allowed.some((topic) => topic.id === root)) return ids;
  const children = new Map<string, string[]>();
  for (const topic of allowed) {
    if (!topic.parent_id) continue;
    const siblings = children.get(topic.parent_id);
    if (siblings) siblings.push(topic.id);
    else children.set(topic.parent_id, [topic.id]);
  }
  const stack = [root];
  while (stack.length) {
    const id = stack.pop()!;
    if (ids.has(id)) continue;
    ids.add(id);
    for (const child of children.get(id) ?? []) stack.push(child);
  }
  return ids;
}

export interface AppSource {
  id: string;
  name: string;
  icon: string;
  color: string;
  enabled: boolean;
  description: string;
  status: string;
  plugin_id: string | null;
}
export interface DeviceNode {
  id: string;
  name: string;
  subtitle: string;
  icon: string;
  enabled: boolean;
  status: string;
  kind: string;
}
export interface VaultSettings {
  github_backup_remote?: string | null;
  vps_backup_remote?: string | null;
  backup_note_ids?: string[];
  ai_connections: AiConnection[];
  app_sources: AppSource[];
  devices: DeviceNode[];
  touch_id_secrets: boolean;
  avatar_data_url?: string | null;
}
export interface VaultSnapshot {
  vault_path: string;
  topics: Topic[];
  settings: VaultSettings;
}
export type RepoStage = "cloning" | "pulling" | "importing" | "pushing";
export interface LinkedRepo {
  id: string;
  slug: string;
  remoteUrl: string;
  localPath: string;
  rootTopicId: string;
  branch: string;
  noteCount: number;
  topicCount: number;
  lastSyncedAt: string | null;
  lastHead: string | null;
  status: "pending" | "syncing" | "synced" | "error";
  lastError: string | null;
}
export interface LinkedRepoSyncResult {
  repo: LinkedRepo;
  importedNotes: number;
  updatedNotes: number;
  removedNotes: number;
  createdTopics: number;
  pushedCommits: number;
}
export type BackupTarget = "github" | "vps";
export interface BackupStatus {
  remote_url: string;
  synced: boolean;
}
export interface SyncStatus {
  github?: BackupStatus | null;
  vps?: BackupStatus | null;
  is_git_repo: boolean;
  remote_url: string | null;
  branch: string;
  last_commit: string | null;
  dirty_files: number;
  synced: boolean;
}
export interface SecretMeta {
  name: string;
  note: string;
  updated_at: string;
}

export interface DiscoveredTool {
  id: string;
  name: string;
  kind: "ai" | "app";
  installed: boolean;
  connected: boolean;
  detected_path: string | null;
  detail: string;
  can_auto_connect: boolean;
}
export interface GithubDiscovery {
  gh_installed: boolean;
  authenticated: boolean;
  username: string | null;
  repos: string[];
}
export interface SshHostEntry {
  alias: string;
  hostname: string | null;
  user: string | null;
  port: number | null;
}
export interface DiscoveryReport {
  ai_tools: DiscoveredTool[];
  apps: DiscoveredTool[];
  github: GithubDiscovery;
  ssh_hosts: SshHostEntry[];
}
export interface GranolaImportReport {
  scanned_files: number;
  imported_notes: number;
  imported_tasks: number;
  source_dir: string;
}
export interface CloudDevice {
  device_name: string;
  platform: string;
  created_at: string;
  last_seen_at: string;
  is_current: boolean;
}
export interface CloudSessionStatus {
  signed_in: boolean;
  server_url: string;
  email: string | null;
  display_name: string | null;
  devices: CloudDevice[];
  sync_version: number;
  updated_at: string | null;
}
export interface CloudSyncResult {
  action: "pushed" | "pulled" | "up_to_date";
  version: number;
  updated_at: string | null;
}

export const reservedTopicIds = ["today", "calls", "product", "tokyo", "home"];

export type ChatProvider = "codex" | "claude" | "gemini" | "antigravity" | "local";

export interface MemoryAnswer {
  answer: string;
  providerLabel: string;
  sources: { id: string; title: string; note?: string }[];
  usedAi: boolean;
}

export interface GoogleCalendar {
  accessRole?: string;
  id: string;
  name: string;
  backgroundColor?: string | null;
  selected: boolean;
  hidden: boolean;
  primary: boolean;
}

export interface CalendarSource {
  id: string;
  kind: "apple" | "google_ics" | "custom_ics";
  name: string;
  enabled: boolean;
  url?: string;
  eventCount: number;
}

export interface AppleCalendarInfo {
  id: string;
  title: string;
  sourceTitle: string;
  sourceType: string;
  color?: string | null;
  isGoogle: boolean;
}

export interface CalendarEventItem {
  id: string;
  title: string;
  date: string;
  startTime: string;
  endTime: string;
  /** Original instants of a timed occurrence, including its time zone offset. */
  startAt?: string | null;
  endAt?: string | null;
  /** Exclusive civil end date for whole-day events that arrive as a single row. */
  endDate?: string | null;
  calendarName: string;
  provider?: "apple" | "google" | "ical" | null;
  calendarColor?: string | null;
  sourceTitle?: string | null;
  conferenceUrl?: string | null;
  location?: string;
  notes?: string;
  allDay: boolean;
}

export interface AppleNotesImportReport {
  foldersCount: number;
  importedNotes: number;
  skippedDuplicates: number;
  skippedLocked: number;
}

export interface FolderImportResult {
  cancelled: boolean;
  folderPath?: string;
  importedNotes: number;
}

export interface HarvestSourceInfo {
  id: string;
  name: string;
  sessionCount: number;
  available: boolean;
  hint: string;
}

export interface HarvestFilters {
  maxSessions: number | null;
  dateFrom: string | null;
  dateTo: string | null;
}

export interface HarvestCount {
  matching: number;
  total: number;
}

export interface HarvestProgress {
  runId: string;
  stage: "reading" | "redacting" | "synthesizing" | "done";
  processed: number;
  total: number;
  label: string;
}

export interface HarvestCandidate {
  id: string;
  title: string;
  body: string;
  suggestedTopicTitle: string;
  suggestedTopicId: string | null;
  sourceLabel: string;
  selected: boolean;
}

export interface HarvestExtractResult {
  candidates: HarvestCandidate[];
  usedAi: boolean;
  providerLabel: string;
  scannedSessions: number;
  warning: string | null;
}

export interface ApprovedHarvestItem {
  title: string;
  body: string;
  topicId: string | null;
  newTopicTitle: string | null;
  sourceLabel: string;
}

export interface HarvestApplyResult {
  addedNotes: number;
  createdTopics: number;
  skippedDuplicates: number;
}
