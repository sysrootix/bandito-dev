use crate::{DiscoveryEnv, GithubDiscovery};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::{
    io::{Read, Seek},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(4);

/// Capture stdout in a temporary file so a full pipe or a grandchild holding a
/// pipe open cannot deadlock discovery. Authentication diagnostics stay private.
fn gh(path: &Path, args: &[&str], deadline: Instant) -> Result<String> {
    let mut output = tempfile::tempfile()?;
    let budget = deadline
        .checked_duration_since(Instant::now())
        .context("GitHub CLI timed out")?;
    let mut cmd = Command::new(path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_HOST", "github.com")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(output.try_clone()?)
        .spawn()
        .context("Cannot start GitHub CLI")?;
    match child.wait_timeout(budget) {
        Ok(Some(status)) => ensure!(status.success(), "GitHub CLI failed ({status})"),
        result => {
            let _ = child.kill();
            let _ = child.wait();
            result?;
            bail!("GitHub CLI timed out")
        }
    }
    output.rewind()?;
    ensure!(
        output.metadata()?.len() <= 1024 * 1024,
        "Unexpectedly large GitHub response"
    );
    let mut text = String::new();
    output.read_to_string(&mut text)?;
    Ok(text)
}

pub(crate) fn discover(env: &DiscoveryEnv) -> GithubDiscovery {
    let Some(path) = env.executable("gh") else {
        return GithubDiscovery::default();
    };
    let deadline = Instant::now() + DISCOVERY_TIMEOUT;
    let mut report = GithubDiscovery {
        gh_installed: true,
        ..Default::default()
    };
    report.authenticated = gh(
        &path,
        &["auth", "status", "--hostname", "github.com"],
        deadline,
    )
    .is_ok();
    if report.authenticated {
        #[derive(Deserialize)]
        struct Repo {
            #[serde(rename = "nameWithOwner")]
            name: String,
        }
        report.repos = gh(
            &path,
            &["repo", "list", "--limit", "15", "--json", "nameWithOwner"],
            deadline,
        )
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<Repo>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .take(15)
        .map(|r| r.name)
        .collect();
        report.username = gh(&path, &["api", "user", "--jq", ".login"], deadline)
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
    }
    report
}

pub fn github_create_private_repo(repo_name: &str) -> Result<String> {
    let path = DiscoveryEnv::system()
        .executable("gh")
        .context("GitHub CLI is not installed")?;
    create(&path, repo_name)
}

fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
}

fn create(path: &Path, name: &str) -> Result<String> {
    ensure!(
        name.split('/').count() <= 2 && name.split('/').all(valid_component),
        "Invalid GitHub repository name"
    );
    let text = gh(
        path,
        &["repo", "create", name, "--private"],
        Instant::now() + Duration::from_secs(30),
    )
    .context("Private repository creation did not return success. Check GitHub before retrying")?;
    for word in text.split_whitespace() {
        if let Some(slug) = word.strip_prefix("https://github.com/") {
            if let Some((owner, repo)) = slug.split_once('/') {
                if valid_component(owner) && valid_component(repo) {
                    return Ok(format!("https://github.com/{owner}/{repo}.git"));
                }
            }
        }
    }
    bail!("GitHub reported successful creation but did not return a repository URL")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};
    #[test]
    fn github_queries_and_creation_are_noninteractive() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("gh");
        fs::write(
            &path,
            r#"#!/bin/sh
[ "$GH_PROMPT_DISABLED" = 1 ] || exit 1
case "$*" in
  'auth status --hostname github.com') exit 0 ;;
  'api user --jq .login') echo alice ;;
  'repo list --limit 15 --json nameWithOwner') echo '[{"nameWithOwner":"alice/notes"}]' ;;
  'repo create alice/notes --private') echo 'https://github.com/alice/notes' ;;
  *) exit 1 ;;
esac
"#,
        )?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        let mut env = DiscoveryEnv::new(dir.path().into());
        env.search_path = Some(dir.path().into());
        let g = env.discover_all("bandito").github;
        assert!(g.authenticated && g.gh_installed);
        assert_eq!(g.username.as_deref(), Some("alice"));
        assert_eq!(g.repos, ["alice/notes"]);
        assert_eq!(
            create(&path, "alice/notes")?,
            "https://github.com/alice/notes.git"
        );
        assert!(create(&path, "--public").is_err());
        assert!(create(&path, "alice/missing").is_err());
        Ok(())
    }

    #[test]
    fn deadline_terminates_unresponsive_cli() -> Result<()> {
        let start = Instant::now();
        let result = gh(
            Path::new("/bin/sh"),
            &["-c", "exec sleep 20"],
            start + Duration::from_millis(100),
        );
        assert!(result.unwrap_err().to_string().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(3));
        Ok(())
    }
}
