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
  ai_connections: AiConnection[];
  app_sources: AppSource[];
  devices: DeviceNode[];
  touch_id_secrets: boolean;
}
export interface VaultSnapshot {
  vault_path: string;
  topics: Topic[];
  settings: VaultSettings;
}
export interface SyncStatus {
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
