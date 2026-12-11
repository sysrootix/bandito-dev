//! Read the signed-in Codex user's current limits. Only numeric quota snapshots are returned.
use super::parser::{QuotaSnapshot, QuotaWindow};
use chrono::Utc;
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

const ENDPOINT: &str = "https://chatgpt.com/backend-api/wham/usage";
const TTL: Duration = Duration::from_secs(90);

#[derive(Deserialize, Default)]
struct Tokens {
    access_token: Option<String>,
    account_id: Option<String>,
}

#[derive(Deserialize)]
struct AuthFile {
    tokens: Option<Tokens>,
    access_token: Option<String>,
}

struct Credentials {
    token: String,
    account_id: Option<String>,
}

impl Credentials {
    fn read(home: &Path) -> Option<Self> {
        let file = File::open(home.join(".codex/auth.json")).ok()?;
        let auth: AuthFile = serde_json::from_reader(BufReader::new(file)).ok()?;
        let nested = auth.tokens.unwrap_or_default();
        let token = [nested.access_token, auth.access_token]
            .into_iter()
            .flatten()
            .find(|s| !s.trim().is_empty())?;
        Some(Self {
            token,
            account_id: nested.account_id.filter(|s| !s.trim().is_empty()),
        })
    }

    fn cache_key(&self) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update((self.token.len() as u64).to_be_bytes());
        digest.update(&self.token);
        digest.update(self.account_id.as_deref().unwrap_or_default());
        digest.finalize().into()
    }
}

struct Cached {
    key: [u8; 32],
    fetched: Instant,
    quota: Option<QuotaSnapshot>,
}

#[derive(Default)]
pub(super) struct LiveQuota(Mutex<Option<Cached>>);

impl LiveQuota {
    pub(super) fn get(&self, home: &Path) -> Option<QuotaSnapshot> {
        self.get_with(home, fetch)
    }

    fn get_with(
        &self,
        home: &Path,
        fetch: impl FnOnce(&Credentials) -> Option<QuotaSnapshot>,
    ) -> Option<QuotaSnapshot> {
        // Serialize callers from the sidebar and the report so they share one request.
        let mut cache = self.0.lock().ok()?;
        let Some(auth) = Credentials::read(home) else {
            *cache = None;
            return None;
        };
        let key = auth.cache_key();
        if let Some(entry) = cache.as_ref() {
            if entry.key == key && entry.fetched.elapsed() < TTL {
                return entry.quota.clone();
            }
        }

        let quota = fetch(&auth);
        if Credentials::read(home).is_none_or(|current| current.cache_key() != key) {
            *cache = None;
            return None;
        }
        *cache = Some(Cached {
            key,
            fetched: Instant::now(),
            quota: quota.clone(),
        });
        quota
    }
}

fn fetch(auth: &Credentials) -> Option<QuotaSnapshot> {
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(Policy::none())
        .build()
        .ok()?;
    let mut request = client.get(ENDPOINT).bearer_auth(&auth.token);
    if let Some(account) = &auth.account_id {
        request = request.header("ChatGPT-Account-Id", account);
    }
    let response = request.send().ok()?;
    parse_response(response.status(), response, Utc::now().timestamp())
}

fn parse_response(status: StatusCode, body: impl Read, now: i64) -> Option<QuotaSnapshot> {
    if status != StatusCode::OK {
        return None;
    }
    let payload: WhamUsage = serde_json::from_reader(body).ok()?;
    payload.snapshot(now)
}

#[derive(Deserialize)]
struct WhamUsage {
    rate_limit: RateLimit,
}

#[derive(Deserialize)]
struct RateLimit {
    primary_window: Option<Window>,
    secondary_window: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    used_percent: f64,
    limit_window_seconds: u64,
    reset_at: Option<i64>,
    reset_after_seconds: Option<u64>,
}

impl Window {
    fn into_quota(self, now: i64) -> Option<QuotaWindow> {
        if self.limit_window_seconds == 0 || !(0.0..=100.0).contains(&self.used_percent) {
            return None;
        }
        // An unused window may have no running reset timer yet.
        let dormant = self.used_percent == 0.
            && self.reset_at.unwrap_or_default() == 0
            && self.reset_after_seconds.unwrap_or_default() == 0;
        let resets_at = if dormant {
            None
        } else {
            self.reset_at
                .or_else(|| now.checked_add(i64::try_from(self.reset_after_seconds?).ok()?))
        };
        if resets_at.is_some_and(|t| t <= now) {
            return None;
        }
        Some(QuotaWindow {
            used_percent: self.used_percent,
            window_minutes: Some(self.limit_window_seconds / 60),
            resets_at,
        })
    }
}

impl WhamUsage {
    fn snapshot(self, now: i64) -> Option<QuotaSnapshot> {
        let primary = self
            .rate_limit
            .primary_window
            .and_then(|w| w.into_quota(now));
        let secondary = self
            .rate_limit
            .secondary_window
            .and_then(|w| w.into_quota(now));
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
    use crate::usage::{apply_live_codex, quota_windows, AgentUsageSummary};
    use serde_json::json;
    use std::fs;

    const NOW: i64 = 1_800_000_000;
    const USAGE: &str = r#"{
      "plan_type":"plus",
      "rate_limit":{
        "allowed":true, "limit_reached":false,
        "primary_window":{"used_percent":12,"limit_window_seconds":18000,"reset_at":1800000600,"reset_after_seconds":500},
        "secondary_window":{"used_percent":78,"limit_window_seconds":604800,"reset_after_seconds":86400}
      },
      "code_review_rate_limit":{"primary_window":{"used_percent":0,"limit_window_seconds":604800}}
    }"#;

    #[test]
    #[ignore = "opt-in request to ChatGPT with the current Codex account"]
    fn current_account_quota_smoke() {
        let quota = LiveQuota::default()
            .get(&dirs::home_dir().unwrap())
            .expect("live quota unavailable");
        let (primary, secondary) = quota_windows(&quota, "codex", Utc::now().timestamp());
        for window in [primary, secondary].into_iter().flatten() {
            println!(
                "{} — осталось {}%",
                window.window_label, window.remaining_percent
            );
        }
    }

    fn snapshot() -> QuotaSnapshot {
        serde_json::from_str::<WhamUsage>(USAGE)
            .unwrap()
            .snapshot(NOW)
            .unwrap()
    }

    #[test]
    fn maps_both_windows_and_prefers_the_long_window_in_either_position() {
        let mut live = snapshot();
        for _ in 0..2 {
            let (main, short) = quota_windows(&live, "codex", NOW);
            let (main, short) = (main.unwrap(), short.unwrap());
            assert_eq!(
                (main.window_label.as_str(), main.remaining_percent),
                ("Неделя", 22.)
            );
            assert_eq!(main.resets_in_label, "1 д 0 ч");
            assert_eq!(
                (short.window_label.as_str(), short.remaining_percent),
                ("5 ч", 88.)
            );
            assert_eq!(short.resets_in_label, "10 мин");
            std::mem::swap(&mut live.primary, &mut live.secondary);
        }
    }

    #[test]
    fn weekly_window_precedes_daily_in_either_position() {
        let mut live = snapshot();
        live.primary.as_mut().unwrap().window_minutes = Some(1440);
        for _ in 0..2 {
            let (main, other) = quota_windows(&live, "codex", NOW);
            assert_eq!(main.unwrap().window_label, "Неделя");
            assert_eq!(other.unwrap().window_label, "Сутки");
            std::mem::swap(&mut live.primary, &mut live.secondary);
        }
    }

    #[test]
    fn only_http_200_supplies_a_live_snapshot() {
        assert!(parse_response(StatusCode::OK, USAGE.as_bytes(), NOW).is_some());
        for status in [201, 204, 206, 302, 401, 429, 500] {
            assert!(
                parse_response(StatusCode::from_u16(status).unwrap(), USAGE.as_bytes(), NOW)
                    .is_none()
            );
        }
    }

    #[test]
    fn partial_dormant_window_supersedes_both_local_windows() {
        for reset_at in [None, Some(0)] {
            let mut window =
                json!({"used_percent":0,"limit_window_seconds":18000,"reset_after_seconds":0});
            if let Some(at) = reset_at {
                window["reset_at"] = json!(at);
            }
            let body = json!({"rate_limit":{"primary_window":window}}).to_string();
            let live = parse_response(StatusCode::OK, body.as_bytes(), NOW).unwrap();
            let mut rows = Vec::new();
            apply_live_codex(&mut rows, Some(&snapshot()), NOW);
            assert!(rows[0].additional_quota.is_some());
            apply_live_codex(&mut rows, Some(&live), NOW);
            let quota = rows[0].quota.as_ref().unwrap();
            assert_eq!(
                (quota.window_label.as_str(), quota.remaining_percent),
                ("5 ч", 100.)
            );
            assert!(quota.resets_at_iso.is_none());
            assert!(quota.resets_in_label.is_empty());
            assert!(rows[0].additional_quota.is_none());
        }
    }

    #[test]
    fn single_window_and_unusable_responses_keep_the_local_fallback() {
        let single = r#"{"rate_limit":{"primary_window":null,"secondary_window":{"used_percent":100,"limit_window_seconds":18000,"reset_after_seconds":7}}}"#;
        let usable = serde_json::from_str::<WhamUsage>(single)
            .unwrap()
            .snapshot(NOW);
        let mut rows = Vec::<AgentUsageSummary>::new();
        apply_live_codex(&mut rows, usable.as_ref(), NOW);
        assert_eq!(rows[0].quota.as_ref().unwrap().remaining_percent, 0.);
        assert!(rows[0].additional_quota.is_none());
        for body in [
            "{}",
            r#"{"rate_limit":{"primary_window":null,"secondary_window":null}}"#,
            r#"{"rate_limit":{"primary_window":{"used_percent":20,"limit_window_seconds":86400,"reset_at":42}}}"#,
        ] {
            let unavailable = serde_json::from_str::<WhamUsage>(body)
                .ok()
                .and_then(|v| v.snapshot(NOW));
            assert!(unavailable.is_none());
            apply_live_codex(&mut rows, unavailable.as_ref(), NOW);
            assert_eq!(rows[0].quota.as_ref().unwrap().window_label, "5 ч");
        }
        apply_live_codex(&mut rows, Some(&snapshot()), NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].quota.as_ref().unwrap().window_label, "Неделя");
    }

    #[test]
    fn cache_expires_and_does_not_cross_accounts_or_logouts() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".codex");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("auth.json");
        let cache = LiveQuota::default();
        let nested =
            |account| json!({"tokens":{"access_token":"fixture","account_id":account}}).to_string();
        fs::write(&path, nested("first")).unwrap();
        let get = |credentials: &Credentials| {
            assert_eq!(credentials.account_id.as_deref(), Some("first"));
            Some(snapshot())
        };
        assert!(cache.get_with(home.path(), get).is_some());
        assert!(cache.get_with(home.path(), |_| unreachable!()).is_some());
        cache.0.lock().unwrap().as_mut().unwrap().fetched -= TTL;
        assert!(cache.get_with(home.path(), |_| None).is_none());
        assert!(cache.get_with(home.path(), |_| unreachable!()).is_none());

        fs::write(&path, nested("second")).unwrap();
        assert!(cache
            .get_with(home.path(), |auth| {
                assert_eq!(auth.account_id.as_deref(), Some("second"));
                Some(snapshot())
            })
            .is_some());
        fs::remove_file(&path).unwrap();
        assert!(cache.get_with(home.path(), |_| unreachable!()).is_none());
        fs::write(&path, r#"{"access_token":"fixture"}"#).unwrap();
        assert!(cache
            .get_with(home.path(), |auth| {
                assert!(auth.account_id.is_none());
                Some(snapshot())
            })
            .is_some());
        fs::write(&path, r#"{"access_token":"replacement"}"#).unwrap();
        assert!(cache.get_with(home.path(), |_| None).is_none());
    }
}
