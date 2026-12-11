//! Read the signed-in Gemini CLI user's current limits. Only numeric quota snapshots are returned.
use super::parser::{QuotaSnapshot, QuotaWindow};
use chrono::{DateTime, Utc};
use reqwest::{blocking::Client, redirect::Policy, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const ENDPOINT: &str = "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota";
const TTL: Duration = Duration::from_secs(60);
const AGY_TTL: Duration = Duration::from_secs(300);
const AGY_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(Deserialize)]
struct OAuthCreds {
    access_token: Option<String>,
}

struct Credentials {
    token: String,
}

impl Credentials {
    fn read(home: &Path) -> Option<Self> {
        let file = File::open(home.join(".gemini/oauth_creds.json")).ok()?;
        let parsed: OAuthCreds = serde_json::from_reader(BufReader::new(file)).ok()?;
        let token = parsed.access_token.filter(|s| !s.trim().is_empty())?;
        Some(Self { token })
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
    ttl: Duration,
    quota: QuotaSnapshot,
}

#[derive(Default)]
pub(super) struct LiveQuota(Mutex<Option<Cached>>);

impl LiveQuota {
    pub(super) fn get(&self, home: &Path) -> Option<QuotaSnapshot> {
        if let Some(agy_path) = find_agy(home) {
            if let Some(snapshot) = self.get_agy_with(&agy_path, fetch_agy) {
                return Some(snapshot);
            }
        }
        self.get_with(home, fetch)
    }

    pub(super) fn invalidate(&self) {
        if let Ok(mut cache) = self.0.lock() {
            *cache = None;
        }
    }

    fn get_agy_with(
        &self,
        agy_path: &Path,
        fetch: impl FnOnce(&Path) -> Option<QuotaSnapshot>,
    ) -> Option<QuotaSnapshot> {
        let mut cache = self.0.lock().ok()?;
        let key = agy_cache_key(agy_path);
        if let Some(entry) = cache.as_ref() {
            if entry.key == key && entry.fetched.elapsed() < entry.ttl {
                return Some(entry.quota.clone());
            }
        }
        let quota = fetch(agy_path);
        if let Some(snapshot) = &quota {
            *cache = Some(Cached {
                key,
                fetched: Instant::now(),
                ttl: AGY_TTL,
                quota: snapshot.clone(),
            });
        } else if cache.as_ref().is_some_and(|e| e.key == key) {
            *cache = None;
        }
        quota
    }

    fn get_with(
        &self,
        home: &Path,
        fetch: impl FnOnce(&Credentials) -> Option<QuotaSnapshot>,
    ) -> Option<QuotaSnapshot> {
        let mut cache = self.0.lock().ok()?;
        let Some(auth) = Credentials::read(home) else {
            *cache = None;
            return None;
        };
        let key = auth.cache_key();
        if let Some(entry) = cache.as_ref() {
            if entry.key == key && entry.fetched.elapsed() < entry.ttl {
                return Some(entry.quota.clone());
            }
        }

        let quota = fetch(&auth);
        if Credentials::read(home).is_none_or(|current| current.cache_key() != key) {
            *cache = None;
            return None;
        }
        // Only cache successful snapshots so retrying after CLI login works immediately.
        *cache = quota.as_ref().map(|snapshot| Cached {
            key,
            fetched: Instant::now(),
            ttl: TTL,
            quota: snapshot.clone(),
        });
        quota
    }
}

fn agy_cache_key(agy_path: &Path) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"agy:");
    digest.update(agy_path.as_os_str().as_encoded_bytes());
    digest.finalize().into()
}

fn find_agy(home: &Path) -> Option<PathBuf> {
    if let Ok(path) = which::which("agy") {
        return Some(path);
    }
    [
        PathBuf::from("/opt/homebrew/bin/agy"),
        PathBuf::from("/usr/local/bin/agy"),
        home.join(".local/bin/agy"),
        home.join(".gemini/antigravity-cli/bin/agy"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn fetch_agy(agy_path: &Path) -> Option<QuotaSnapshot> {
    let mut child = Command::new(agy_path)
        .args(["-p", "/usage"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let status = match child.wait_timeout(AGY_TIMEOUT).ok()? {
        Some(status) => status,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    if !status.success() {
        return None;
    }
    let mut out = String::new();
    child.stdout?.take(64 * 1024).read_to_string(&mut out).ok()?;
    parse_agy_usage(&out, Utc::now().timestamp())
}

fn parse_agy_usage(stdout: &str, now: i64) -> Option<QuotaSnapshot> {
    let mut weekly: Option<QuotaWindow> = None;
    let mut five_hour: Option<QuotaWindow> = None;
    for line in stdout.lines() {
        let mut fields = line.split('\t');
        if fields.next().map(str::trim) != Some("Gemini Models") {
            continue;
        }
        let window_minutes = match fields.next().map(str::trim) {
            Some("Weekly Limit Remaining") => 10080,
            Some("Five Hour Limit Remaining") => 300,
            _ => continue,
        };
        let Some(pct_raw) = fields.next().map(str::trim) else {
            continue;
        };
        let Some(remaining) = pct_raw
            .strip_suffix('%')
            .unwrap_or(pct_raw)
            .trim()
            .parse::<f64>()
            .ok()
        else {
            continue;
        };
        if !remaining.is_finite() || !(0.0..=100.0).contains(&remaining) {
            continue;
        }
        let resets_at = match fields.next().map(str::trim) {
            None | Some("") => None,
            Some(raw) => {
                let Some(ts) = DateTime::parse_from_rfc3339(raw).ok().map(|dt| dt.timestamp())
                else {
                    continue;
                };
                if ts <= now {
                    continue;
                }
                Some(ts)
            }
        };
        let window = QuotaWindow {
            used_percent: (100.0 - remaining).clamp(0.0, 100.0),
            window_minutes: Some(window_minutes),
            resets_at,
        };
        if window_minutes == 10080 {
            weekly = Some(window);
        } else {
            five_hour = Some(window);
        }
    }
    (weekly.is_some() || five_hour.is_some()).then_some(QuotaSnapshot {
        primary: weekly,
        secondary: five_hour,
        timestamp: now * 1000,
    })
}

fn fetch(auth: &Credentials) -> Option<QuotaSnapshot> {
    let client = Client::builder()
        .timeout(Duration::from_secs(4))
        .redirect(Policy::none())
        .build()
        .ok()?;
    let response = client
        .post(ENDPOINT)
        .bearer_auth(&auth.token)
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .ok()?;
    parse_response(response.status(), response, Utc::now().timestamp())
}

fn parse_response(status: StatusCode, body: impl Read, now: i64) -> Option<QuotaSnapshot> {
    if status != StatusCode::OK {
        return None;
    }
    let payload: GeminiQuotaResponse = serde_json::from_reader(body).ok()?;
    payload.snapshot(now)
}

#[derive(Deserialize)]
struct GeminiQuotaResponse {
    #[serde(default)]
    buckets: Vec<QuotaBucket>,
}

#[derive(Deserialize)]
struct QuotaBucket {
    #[serde(rename = "remainingFraction")]
    remaining_fraction: Option<f64>,
    #[serde(rename = "resetTime")]
    reset_time: Option<String>,
    #[serde(rename = "modelId")]
    model_id: Option<String>,
}

struct ParsedBucket {
    model_id: String,
    window: QuotaWindow,
}

impl QuotaBucket {
    fn into_parsed(self, now: i64) -> Option<ParsedBucket> {
        let fraction = self.remaining_fraction?;
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return None;
        }
        let resets_at = match self.reset_time.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(raw) => {
                let ts = DateTime::parse_from_rfc3339(raw).ok()?.timestamp();
                if ts <= now {
                    return None;
                }
                Some(ts)
            }
        };
        let window_minutes = match resets_at {
            Some(ts) if ts - now > 86_400 => Some(10080),
            _ => Some(1440),
        };
        let used_percent = ((1.0 - fraction) * 100.0).clamp(0.0, 100.0);
        Some(ParsedBucket {
            model_id: self.model_id.unwrap_or_default().to_ascii_lowercase(),
            window: QuotaWindow {
                used_percent,
                resets_at,
                window_minutes,
            },
        })
    }
}

impl GeminiQuotaResponse {
    fn snapshot(self, now: i64) -> Option<QuotaSnapshot> {
        let parsed: Vec<ParsedBucket> = self
            .buckets
            .into_iter()
            .filter_map(|b| b.into_parsed(now))
            .collect();
        if parsed.is_empty() {
            return None;
        }
        // Prefer the most constrained Pro bucket as primary; fall back to the most constrained overall.
        let primary = parsed
            .iter()
            .filter(|b| b.model_id.contains("pro"))
            .max_by(|a, b| a.window.used_percent.total_cmp(&b.window.used_percent))
            .or_else(|| {
                parsed
                    .iter()
                    .max_by(|a, b| a.window.used_percent.total_cmp(&b.window.used_percent))
            })
            .map(|b| b.window.clone());

        // Only attach a secondary window if another bucket has a distinct window duration.
        let primary_minutes = primary.as_ref().and_then(|w| w.window_minutes);
        let secondary = parsed
            .iter()
            .filter(|b| b.window.window_minutes != primary_minutes)
            .max_by(|a, b| a.window.used_percent.total_cmp(&b.window.used_percent))
            .map(|b| b.window.clone());

        Some(QuotaSnapshot {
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
    const QUOTA: &str = r#"{
      "buckets": [
        {
          "remainingFraction": 0.92,
          "resetTime": "2027-01-15T20:00:00Z",
          "modelId": "gemini-2.5-flash",
          "tokenType": "REQUESTS"
        },
        {
          "remainingFraction": 0.64,
          "resetTime": "2027-01-15T20:00:00Z",
          "modelId": "gemini-2.5-pro",
          "tokenType": "REQUESTS"
        }
      ]
    }"#;

    fn snapshot() -> QuotaSnapshot {
        serde_json::from_str::<GeminiQuotaResponse>(QUOTA)
            .unwrap()
            .snapshot(NOW)
            .unwrap()
    }

    #[test]
    fn picks_pro_bucket_as_primary_and_computes_remaining_percent() {
        let live = snapshot();
        let (main, additional) = quota_windows(&live, "gemini", NOW);
        let main = main.unwrap();
        assert_eq!(main.window_label, "Сутки");
        assert!((main.remaining_percent - 64.0).abs() < 1e-6);
        assert!(main.resets_at_iso.is_some());
        assert!(additional.is_none());
    }

    #[test]
    fn only_http_200_and_valid_buckets_produce_snapshot() {
        assert!(parse_response(StatusCode::OK, QUOTA.as_bytes(), NOW).is_some());
        for status in [204, 401, 403, 429, 500] {
            assert!(
                parse_response(StatusCode::from_u16(status).unwrap(), QUOTA.as_bytes(), NOW)
                    .is_none()
            );
        }
        assert!(parse_response(StatusCode::OK, b"{}".as_slice(), NOW).is_none());
        assert!(parse_response(StatusCode::OK, br#"{"buckets":[]}"#.as_slice(), NOW).is_none());
        // Expired bucket is filtered out; valid fallback bucket still works.
        let mixed = json!({
            "buckets": [
                { "remainingFraction": 0.2, "resetTime": "2020-01-01T00:00:00Z", "modelId": "gemini-2.5-pro" },
                { "remainingFraction": 0.75, "resetTime": "2027-01-15T12:00:00Z", "modelId": "gemini-2.5-flash" }
            ]
        })
        .to_string();
        let parsed = parse_response(StatusCode::OK, mixed.as_bytes(), NOW).unwrap();
        let (main, _) = quota_windows(&parsed, "gemini", NOW);
        assert!((main.unwrap().remaining_percent - 75.0).abs() < 1e-6);
    }

    #[test]
    fn caches_per_credentials_and_applies_to_agent_summary() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".gemini");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("oauth_creds.json");
        let cache = LiveQuota::default();

        fs::write(&path, json!({"access_token": "fixture-a"}).to_string()).unwrap();
        let mut calls = 0;
        let first = cache.get_with(home.path(), |_| {
            calls += 1;
            Some(snapshot())
        });
        assert!(first.is_some());
        assert_eq!(calls, 1);

        // Cache hit.
        assert!(cache
            .get_with(home.path(), |_| unreachable!("should use cached value"))
            .is_some());

        // TTL expiry triggers refetch.
        cache.0.lock().unwrap().as_mut().unwrap().fetched -= TTL;
        assert!(cache
            .get_with(home.path(), |_| {
                calls += 1;
                None
            })
            .is_none());
        assert_eq!(calls, 2);

        // Failed/None responses are not cached — next call retries immediately.
        assert!(cache
            .get_with(home.path(), |_| {
                calls += 1;
                Some(snapshot())
            })
            .is_some());
        assert_eq!(calls, 3);

        // Explicit invalidation clears the cached snapshot immediately.
        cache.invalidate();
        assert!(cache
            .get_with(home.path(), |_| {
                calls += 1;
                Some(snapshot())
            })
            .is_some());
        assert_eq!(calls, 4);

        // Token rotation invalidates cache.
        fs::write(&path, json!({"access_token": "fixture-b"}).to_string()).unwrap();
        let rotated = cache.get_with(home.path(), |_| {
            calls += 1;
            Some(snapshot())
        });
        assert!(rotated.is_some());
        assert_eq!(calls, 5);

        // Logout clears cache.
        fs::remove_file(&path).unwrap();
        assert!(cache
            .get_with(home.path(), |_| unreachable!())
            .is_none());

        let mut rows = Vec::<AgentUsageSummary>::new();
        apply_live_agent(&mut rows, "gemini", "Gemini", rotated.as_ref(), NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "gemini");
        assert!((rows[0].quota.as_ref().unwrap().remaining_percent - 64.0).abs() < 1e-6);
    }

    #[test]
    fn parses_agy_usage_tsv_into_weekly_and_five_hour_windows() {
        let tsv = "\
Gemini Models\tWeekly Limit Remaining\t35%\t2026-12-17T11:27:39Z
Gemini Models\tFive Hour Limit Remaining\t68%\t2026-12-11T21:51:15Z
Claude and GPT models\tWeekly Limit Remaining\t94%\t2026-12-17T11:53:26Z
Claude and GPT models\tFive Hour Limit Remaining\t100%\t
";
        let now = DateTime::parse_from_rfc3339("2026-12-11T17:00:00Z")
            .unwrap()
            .timestamp();
        let live = parse_agy_usage(tsv, now).expect("should parse agy TSV");

        let weekly = live.primary.as_ref().expect("weekly window");
        assert_eq!(weekly.window_minutes, Some(10080));
        assert!((weekly.used_percent - 65.0).abs() < 1e-6);
        assert_eq!(
            weekly.resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-12-17T11:27:39Z")
                    .unwrap()
                    .timestamp()
            )
        );

        let five_hour = live.secondary.as_ref().expect("five hour window");
        assert_eq!(five_hour.window_minutes, Some(300));
        assert!((five_hour.used_percent - 32.0).abs() < 1e-6);
        assert_eq!(
            five_hour.resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-12-11T21:51:15Z")
                    .unwrap()
                    .timestamp()
            )
        );

        let (main, additional) = quota_windows(&live, "gemini", now);
        let (main, additional) = (main.unwrap(), additional.unwrap());
        assert_eq!(main.window_label, "Неделя");
        assert!((main.remaining_percent - 35.0).abs() < 1e-6);
        assert!(main.resets_at_iso.is_some());
        assert_eq!(additional.window_label, "5 ч");
        assert!((additional.remaining_percent - 68.0).abs() < 1e-6);
        assert!(additional.resets_at_iso.is_some());

        // Caches agy result for AGY_TTL (300s) and clears on invalidate.
        let cache = LiveQuota::default();
        let agy_path = Path::new("/opt/homebrew/bin/agy");
        let mut calls = 0;
        let first = cache.get_agy_with(agy_path, |_| {
            calls += 1;
            Some(live.clone())
        });
        assert!(first.is_some());
        assert_eq!(calls, 1);
        assert!(cache
            .get_agy_with(agy_path, |_| unreachable!("should hit 300s agy cache"))
            .is_some());
        cache.invalidate();
        assert!(cache
            .get_agy_with(agy_path, |_| {
                calls += 1;
                Some(live.clone())
            })
            .is_some());
        assert_eq!(calls, 2);
    }
}
