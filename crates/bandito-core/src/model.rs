use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub topic_id: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Topic {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub group: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub icon_bg: String,
    pub updated_at: String,
    pub unread: u32,
    pub summary: String,
    pub private_by_default: bool,
    pub tasks: Vec<TaskItem>,
    #[serde(default)]
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchHit {
    #[serde(default)]
    pub updated_at: String,
    pub topic_id: String,
    pub topic_title: String,
    pub note_id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Low,
    Medium,
    High,
}

impl ReasoningEffort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiConnection {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub enabled: bool,
    pub description: String,
    pub allowed_topics: Vec<String>,
    // Omit unset preferences to preserve existing cloud snapshot digests.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_all_public: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<ReasoningEffort>,
}

impl AiConnection {
    pub fn allows_topic(&self, topic: &Topic) -> bool {
        if self.allow_all_public {
            !topic.private_by_default
        } else {
            self.allowed_topics.contains(&topic.id)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSource {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub enabled: bool,
    pub status: String,
    pub description: String,
    pub plugin_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceNode {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub icon: String,
    pub enabled: bool,
    pub status: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupStatus {
    pub remote_url: String,
    pub synced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<BackupStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vps: Option<BackupStatus>,
    pub is_git_repo: bool,
    pub remote_url: Option<String>,
    pub branch: String,
    pub last_commit: Option<String>,
    pub dirty_files: usize,
    pub synced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultSettings {
    pub ai_connections: Vec<AiConnection>,
    pub app_sources: Vec<AppSource>,
    pub devices: Vec<DeviceNode>,
    pub touch_id_secrets: bool,
    // Preserve the wire digest of existing snapshots when no photo is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_data_url: Option<String>,
}

impl Default for VaultSettings {
    fn default() -> Self {
        crate::starter::settings()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultSnapshot<S = VaultSettings> {
    pub vault_path: String,
    pub topics: Vec<Topic>,
    pub settings: S,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginImportItem {
    pub topic_id: String,
    pub title: String,
    pub body: String,
    pub source_label: String,
    #[serde(default)]
    pub tasks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginOutput {
    pub plugin_id: String,
    pub items: Vec<PluginImportItem>,
}

pub fn github_backup_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("git@github.com:") {
        return true;
    }
    lower
        .split_once("://")
        .and_then(|(_, tail)| tail.split_once('/'))
        .map(|(authority, _)| {
            authority
                .rsplit('@')
                .next()
                .unwrap_or(authority)
                .split(':')
                .next()
                == Some("github.com")
        })
        .unwrap_or(false)
}

/// Device-local vault settings are deliberately separate from cloud snapshots.
/// Connecting a personal backup on one Mac cannot authorize uploads from another.
pub mod local {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
    pub struct VaultSettings {
        // Only the desktop snapshot embeds the general preferences. The local
        // settings file stores device-specific fields and never duplicates them.
        #[serde(flatten, skip_deserializing, skip_serializing_if = "Option::is_none")]
        pub preferences: Option<super::VaultSettings>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub migrated_origin: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub github_backup_remote: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub vps_backup_remote: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub backup_note_ids: Vec<String>,
    }
}
