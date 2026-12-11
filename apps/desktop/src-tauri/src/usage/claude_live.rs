//! Read the signed-in Claude Code user's current limits. Only numeric quota snapshots are returned.
use super::parser::{QuotaSnapshot, QuotaWindow};
use chrono::{DateTime, Utc};
use reqwest::{blocking::Client, redirect::Policy, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

const ENDPOINT: &str = "https://api.anthropic.com/api/oauth/usage";
const BETA_HEADER: &str = "oauth-2025-04-20";
const TTL: Duration = Duration::from_secs(60);

#[derive(Deserialize, Default)]
struct OAuthBlock {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct CredentialsFile {
    #[serde(rename = "claudeAiOauth")]
    claude_ai_oauth: Option<OAuthBlock>,
    #[serde(rename = "accessToken")]
    access_token_camel: Option<String>,
    access_token: Option<String>,
}

struct Credentials {
    token: String,
}

impl Credentials {
    fn from_json(raw: &str) -> Option<Self> {
        let parsed: CredentialsFile = serde_json::from_str(raw).ok()?;
        let nested = parsed.claude_ai_oauth.unwrap_or_default();
        let token = [
            nested.access_token,
            parsed.access_token_camel,
            parsed.access_token,
        ]
        .into_iter()
        .flatten()
        .find(|s| !s.trim().is_empty())?;
        Some(Self { token })
    }

    fn read_file(home: &Path) -> Option<Self> {
        let file = File::open(home.join(".claude/.credentials.json")).ok()?;
        let mut raw = String::new();
        BufReader::new(file).take(64 * 1024).read_to_string(&mut raw).ok()?;
        Self::from_json(&raw)
    }

    #[cfg(target_os = "macos")]
    fn read_keychain() -> Option<Self> {
        let output = std::process::Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let raw = String::from_utf8(output.stdout).ok()?;
        Self::from_json(raw.trim())
    }

    fn read(home: &Path) -> Option<Self> {
        if let Some(creds) = Self::read_file(home) {
            return Some(creds);
        }
        #[cfg(target_os = "macos")]
        {
            if dirs::home_dir().is_some_and(|actual| actual == home) {
                return Self::read_keychain();
            }
        }
        None
    }

    fn cache_key(&self) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update((self.token.len() as u64).to_be_bytes());
        digest.update(&self.token);
        digest.finalize().into()
    }
}

struct Cached {
    key: [u8; 32],
    fetched: Instant,
    quota: QuotaSnapshot,
}

#[derive(Default)]
pub(super) struct LiveQuota(Mutex<Option<Cached>>);

impl LiveQuota {
    pub(super) fn get(&self, home: &Path) -> Option<QuotaSnapshot> {
        self.get_with(|| Credentials::read(home), fetch)
    }

    pub(super) fn invalidate(&self) {
        if let Ok(mut cache) = self.0.lock() {
            *cache = None;
        }
    }

    fn get_with(
        &self,
        read_creds: impl Fn() -> Option<Credentials>,
        fetch: impl FnOnce(&Credentials) -> Option<QuotaSnapshot>,
    ) -> Option<QuotaSnapshot> {
        let mut cache = self.0.lock().ok()?;
        let Some(auth) = read_creds() else {
            *cache = None;
            return None;
        };
        let key = auth.cache_key();
        if let Some(entry) = cache.as_ref() {
            if entry.key == key && entry.fetched.elapsed() < TTL {
                return Some(entry.quota.clone());
            }
        }

        let quota = fetch(&auth);
        if read_creds().is_none_or(|current| current.cache_key() != key) {
            *cache = None;
            return None;
        }
        // Only cache successful snapshots so retrying after CLI login works immediately.
        *cache = quota.as_ref().map(|snapshot| Cached {
            key,
            fetched: Instant::now(),
            quota: snapshot.clone(),
        });
        quota
    }
}

fn fetch(auth: &Credentials) -> Option<QuotaSnapshot> {
    let client = Client::builder()
        .timeout(Duration::from_secs(4))
        .redirect(Policy::none())
        .build()
        .ok()?;
    let response = client
        .get(ENDPOINT)
        .bearer_auth(&auth.token)
        .header("anthropic-beta", BETA_HEADER)
        .send()
        .ok()?;
    parse_response(response.status(), response, Utc::now().timestamp())
}

fn parse_response(status: StatusCode, body: impl Read, now: i64) -> Option<QuotaSnapshot> {
    if status != StatusCode::OK {
        return None;
    }
    let payload: ClaudeUsage = serde_json::from_reader(body).ok()?;
    payload.snapshot(now)
}

#[derive(Deserialize)]
struct ClaudeUsage {
    five_hour: Option<ClaudeWindow>,
    seven_day: Option<ClaudeWindow>,
}

#[derive(Deserialize)]
struct ClaudeWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

impl ClaudeWindow {
    fn into_quota(self, window_minutes: u64, now: i64) -> Option<QuotaWindow> {
        let utilization = self.utilization?;
        if !utilization.is_finite() || !(0.0..=200.0).contains(&utilization) {
            return None;
        }
        let used_percent = utilization.clamp(0.0, 100.0);
        let resets_at = match self.resets_at.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(raw) => {
                let ts = DateTime::parse_from_rfc3339(raw).ok()?.timestamp();
                if ts <= now {
                    return None;
                }
                Some(ts)
            }
        };
        Some(QuotaWindow {
            used_percent,
            window_minutes: Some(window_minutes),
            resets_at,
        })
    }
}

impl ClaudeUsage {
    fn snapshot(self, now: i64) -> Option<QuotaSnapshot> {
        let primary = self.five_hour.and_then(|w| w.into_quota(300, now));
        let secondary = self.seven_day.and_then(|w| w.into_quota(10080, now));
        (primary.is_some() || secondary.is_some()).then_some(QuotaSnapshot {
            primary,
            secondary,
            timestamp: now * 1000,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::{apply_live_agent, quota_windows, AgentUsageSummary};
    use serde_json::json;
    use std::fs;

    const NOW: i64 = 1_800_000_000;
    const USAGE: &str = r#"{
      "five_hour": {
        "utilization": 18.5,
        "resets_at": "2027-01-15T12:00:00+00:00"
      },
      "seven_day": {
        "utilization": 62.0,
        "resets_at": "2027-01-20T00:00:00Z"
      }
    }"#;

    fn snapshot() -> QuotaSnapshot {
        serde_json::from_str::<ClaudeUsage>(USAGE)
            .unwrap()
            .snapshot(NOW)
            .unwrap()
    }

    #[test]
    fn parses_five_hour_and_seven_day_windows_into_quota_status() {
        let live = snapshot();
        let (main, short) = quota_windows(&live, "claude", NOW);
        let (main, short) = (main.unwrap(), short.unwrap());
        assert_eq!(main.window_label, "Неделя");
        assert!((main.remaining_percent - 38.0).abs() < 1e-6);
        assert!(main.resets_at_iso.is_some());
        assert_eq!(short.window_label, "5 ч");
        assert!((short.remaining_percent - 81.5).abs() < 1e-6);
        assert!(short.resets_at_iso.is_some());
    }

    #[test]
    fn only_http_200_and_valid_windows_produce_snapshot() {
        assert!(parse_response(StatusCode::OK, USAGE.as_bytes(), NOW).is_some());
        for status in [204, 401, 403, 429, 500] {
            assert!(
                parse_response(StatusCode::from_u16(status).unwrap(), USAGE.as_bytes(), NOW)
                    .is_none()
            );
        }
        // Expired reset timestamp is ignored, while dormant window (utilization 0, no reset) works.
        let dormant = json!({
            "five_hour": { "utilization": 0.0, "resets_at": null },
            "seven_day": { "utilization": 50.0, "resets_at": "2020-01-01T00:00:00Z" }
        })
        .to_string();
        let parsed = parse_response(StatusCode::OK, dormant.as_bytes(), NOW).unwrap();
        let (main, additional) = quota_windows(&parsed, "claude", NOW);
        assert_eq!(main.as_ref().unwrap().window_label, "5 ч");
        assert_eq!(main.as_ref().unwrap().remaining_percent, 100.0);
        assert!(additional.is_none());

        // Over-100% utilization clamps to 0% remaining.
        let over = r#"{"five_hour":{"utilization":105.0,"resets_at":"2027-01-15T12:00:00Z"}}"#;
        let parsed = parse_response(StatusCode::OK, over.as_bytes(), NOW).unwrap();
        assert_eq!(parsed.primary.unwrap().used_percent, 100.0);
    }

    #[test]
    fn applies_live_claude_quota_and_caches_per_credentials() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude");
        fs::create_dir(&dir).unwrap();
        let path = dir.join(".credentials.json");
        let cache = LiveQuota::default();

        fs::write(
            &path,
            json!({"claudeAiOauth": {"accessToken": "fixture-token-a"}}).to_string(),
        )
        .unwrap();
        let mut calls = 0;
        let first = cache.get_with(
            || Credentials::read_file(home.path()),
            |_| {
                calls += 1;
                Some(snapshot())
            },
        );
        assert!(first.is_some());
        assert_eq!(calls, 1);

        // Second call hits cache.
        let cached = cache.get_with(
            || Credentials::read_file(home.path()),
            |_| unreachable!("should use cached value"),
        );
        assert!(cached.is_some());

        // Expiring TTL triggers refetch.
        cache.0.lock().unwrap().as_mut().unwrap().fetched -= TTL;
        let refreshed = cache.get_with(
            || Credentials::read_file(home.path()),
            |_| {
                calls += 1;
                None
            },
        );
        assert!(refreshed.is_none());
        assert_eq!(calls, 2);

        // Failed/None responses are not cached — next call retries immediately.
        let retried = cache.get_with(
            || Credentials::read_file(home.path()),
            |_| {
                calls += 1;
                Some(snapshot())
            },
        );
        assert!(retried.is_some());
        assert_eq!(calls, 3);

        // Explicit invalidation clears the cached snapshot immediately.
        cache.invalidate();
        let after_invalidate = cache.get_with(
            || Credentials::read_file(home.path()),
            |_| {
                calls += 1;
                Some(snapshot())
            },
        );
        assert!(after_invalidate.is_some());
        assert_eq!(calls, 4);

        // Rotating token invalidates cache immediately.
        fs::write(
            &path,
            json!({"claudeAiOauth": {"accessToken": "fixture-token-b"}}).to_string(),
        )
        .unwrap();
        let rotated = cache.get_with(
            || Credentials::read_file(home.path()),
            |_| {
                calls += 1;
                Some(snapshot())
            },
        );
        assert!(rotated.is_some());
        assert_eq!(calls, 5);

        // Applying to AgentUsageSummary populates both weekly & 5h windows.
        let mut rows = Vec::<AgentUsageSummary>::new();
        apply_live_agent(&mut rows, "claude", "Claude", rotated.as_ref(), NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "claude");
        assert_eq!(rows[0].quota.as_ref().unwrap().window_label, "Неделя");
        assert_eq!(
            rows[0].additional_quota.as_ref().unwrap().window_label,
            "5 ч"
        );
    }
}
