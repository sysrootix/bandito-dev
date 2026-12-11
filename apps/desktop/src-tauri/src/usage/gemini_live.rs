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
const AGY_TIMEOUT: Duration = Duration::from_secs(15);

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
    let mut candidates = vec![
        home.join(".local/bin/agy"),
        home.join(".gemini/antigravity-cli/bin/agy"),
    ];
    #[cfg(target_os = "macos")]
    {
        candidates.insert(0, PathBuf::from("/opt/homebrew/bin/agy"));
        candidates.insert(1, PathBuf::from("/usr/local/bin/agy"));
    }
    #[cfg(target_os = "linux")]
    {
        candidates.insert(0, PathBuf::from("/usr/local/bin/agy"));
    }
    #[cfg(target_os = "windows")]
    {
        candidates.extend([
            home.join(".local/bin/agy.exe"),
            home.join(".local/bin/agy.cmd"),
            home.join(".gemini/antigravity-cli/bin/agy.exe"),
            home.join(".gemini/antigravity-cli/bin/agy.cmd"),
        ]);
        if let Some(cfg) = dirs::config_dir() {
            candidates.push(cfg.join("npm/agy.cmd"));
            candidates.push(cfg.join("npm/agy.exe"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ProxyEnv {
    http_proxy: Option<String>,
    https_proxy: Option<String>,
    all_proxy: Option<String>,
}

#[cfg(any(target_os = "macos", test))]
fn format_proxy_url(scheme: &str, host: &str, port: u16) -> String {
    let host = host.trim();
    if host.contains(':') && !host.starts_with('[') {
        format!("{scheme}://[{host}]:{port}")
    } else {
        format!("{scheme}://{host}:{port}")
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_scutil_proxy(output: &str) -> ProxyEnv {
    let mut http_enable = false;
    let mut http_host: Option<&str> = None;
    let mut http_port: Option<u16> = None;

    let mut https_enable = false;
    let mut https_host: Option<&str> = None;
    let mut https_port: Option<u16> = None;

    let mut socks_enable = false;
    let mut socks_host: Option<&str> = None;
    let mut socks_port: Option<u16> = None;

    for line in output.lines() {
        let Some((raw_key, raw_val)) = line.split_once(':') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();
        match key {
            "HTTPEnable" => http_enable = val == "1",
            "HTTPProxy" if !val.is_empty() => http_host = Some(val),
            "HTTPPort" => http_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            "HTTPSEnable" => https_enable = val == "1",
            "HTTPSProxy" if !val.is_empty() => https_host = Some(val),
            "HTTPSPort" => https_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            "SOCKSEnable" => socks_enable = val == "1",
            "SOCKSProxy" if !val.is_empty() => socks_host = Some(val),
            "SOCKSPort" => socks_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            _ => {}
        }
    }

    ProxyEnv {
        http_proxy: match (http_enable, http_host, http_port) {
            (true, Some(host), Some(port)) => Some(format_proxy_url("http", host, port)),
            _ => None,
        },
        https_proxy: match (https_enable, https_host, https_port) {
            (true, Some(host), Some(port)) => Some(format_proxy_url("http", host, port)),
            _ => None,
        },
        all_proxy: match (socks_enable, socks_host, socks_port) {
            (true, Some(host), Some(port)) => Some(format_proxy_url("socks5", host, port)),
            _ => None,
        },
    }
}

#[cfg(target_os = "macos")]
fn has_env_var(upper: &str, lower: &str) -> bool {
    std::env::var_os(upper).is_some_and(|v| !v.is_empty())
        || std::env::var_os(lower).is_some_and(|v| !v.is_empty())
}

#[cfg(target_os = "macos")]
fn macos_system_proxy() -> &'static ProxyEnv {
    static CACHED: std::sync::OnceLock<ProxyEnv> = std::sync::OnceLock::new();
    CACHED.get_or_init(|| {
        let output = Command::new("scutil")
            .arg("--proxy")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok();
        match output {
            Some(out) if out.status.success() => {
                parse_scutil_proxy(&String::from_utf8_lossy(&out.stdout))
            }
            _ => ProxyEnv::default(),
        }
    })
}

fn fetch_agy(agy_path: &Path) -> Option<QuotaSnapshot> {
    let mut cmd = Command::new(agy_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.args(["-p", "/usage"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(target_os = "macos")]
    {
        let has_any_proxy = has_env_var("HTTPS_PROXY", "https_proxy")
            || has_env_var("HTTP_PROXY", "http_proxy")
            || has_env_var("ALL_PROXY", "all_proxy");
        if !has_any_proxy {
            let proxy = macos_system_proxy();
            if let Some(ref url) = proxy.https_proxy {
                cmd.env("HTTPS_PROXY", url);
            }
            if let Some(ref url) = proxy.http_proxy {
                cmd.env("HTTP_PROXY", url);
            }
            if let Some(ref url) = proxy.all_proxy {
                cmd.env("ALL_PROXY", url);
            }
        }
    }

    let mut child = cmd.spawn().ok()?;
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

    #[test]
    fn parses_macos_scutil_proxy_output() {
        let http_and_https = "\
<dictionary> {
  ExceptionsList : <array> {
    0 : localhost
    1 : 127.0.0.1
    2 : ::1
  }
  FTPPassive : 1
  HTTPEnable : 1
  HTTPPort : 27819
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 27819
  HTTPSProxy : 127.0.0.1
  ProxyAutoConfigEnable : 0
  SOCKSEnable : 0
}
";
        assert_eq!(
            parse_scutil_proxy(http_and_https),
            ProxyEnv {
                http_proxy: Some("http://127.0.0.1:27819".into()),
                https_proxy: Some("http://127.0.0.1:27819".into()),
                all_proxy: None,
            }
        );

        let socks_and_ipv6 = "\
<dictionary> {
  HTTPEnable : 0
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7890
  HTTPSProxy : ::1
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : 127.0.0.1
}
";
        assert_eq!(
            parse_scutil_proxy(socks_and_ipv6),
            ProxyEnv {
                http_proxy: None,
                https_proxy: Some("http://[::1]:7890".into()),
                all_proxy: Some("socks5://127.0.0.1:1080".into()),
            }
        );

        assert_eq!(parse_scutil_proxy("<dictionary> {\n}\n"), ProxyEnv::default());
    }
}
