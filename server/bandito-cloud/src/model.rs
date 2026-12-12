use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Register {
    pub email: String,
    pub password: String,
    pub display_name: Option<String>,
    pub device_name: Option<String>,
    pub platform: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Login {
    pub email: String,
    pub password: String,
    pub device_name: Option<String>,
    pub platform: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub display_name: String,
}

#[derive(Serialize, Deserialize)]
pub struct Device {
    #[serde(default)]
    pub id: String,
    pub device_name: String,
    pub platform: String,
    pub created_at: String,
    pub last_seen_at: String,
    pub is_current: bool,
}

#[derive(Serialize, Deserialize)]
pub struct SignedIn {
    pub token: String,
    pub user: User,
    pub devices: Vec<Device>,
}

#[derive(Serialize, Deserialize)]
pub struct Me {
    pub user: User,
    pub devices: Vec<Device>,
    pub sync_version: u64,
    pub updated_at: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub version: u64,
    pub updated_at: Option<String>,
    pub updated_by_device: Option<String>,
    pub payload_json: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Push {
    pub base_version: u64,
    pub device_name: String,
    pub payload_json: String,
    #[serde(default)]
    pub force: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub version: u64,
    pub updated_at: String,
}

#[derive(Serialize, Deserialize)]
pub struct Conflict {
    pub error: String,
    pub server_version: u64,
    pub payload_json: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct GoogleConfig {
    pub enabled: bool,
    pub client_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoogleExchange {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
}

#[derive(Serialize, Deserialize)]
pub struct GoogleAccountTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: u64,
    pub scope: String,
    pub email: String,
    pub name: Option<String>,
    pub picture: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoogleRefresh {
    pub refresh_token: String,
}

#[derive(Serialize, Deserialize)]
pub struct GoogleAccessToken {
    pub access_token: String,
    pub expires_in: u64,
    #[serde(default)]
    pub scope: String,
}
