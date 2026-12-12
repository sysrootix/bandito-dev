mod backup;
pub use backup::BackupTarget;
mod export;
mod ssh;
mod transport;
pub use ssh::valid_ssh_remote;
pub use transport::wait_for_command;

use anyhow::{bail, ensure, Context, Result};
use bandito_core::{model::SyncStatus, Vault, VaultFileGuard};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[derive(Debug, thiserror::Error)]
#[error("Git history contains private vault files. Check the backup before syncing.")]
pub struct PrivateHistory;

#[derive(Debug, thiserror::Error)]
#[error("The configured Git fetch or push URL does not match the selected backup.")]
pub struct DestinationMismatch;

pub fn github_slug(url: &str) -> Option<&str> {
    let slug = [
        "https://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    Some(slug.strip_suffix(".git").unwrap_or(slug))
}

// Protect both layouts when a working tree contains files from different versions.
const PRIVATE_PATHS: &[&str] = &[
    ".bandito/backup-export",
    ".bandito/personal-backups.json",
    "*.key",
    ".bandito/index.db*",
    ".bandito/cloud-session.json",
    ".bandito/tombstones.json",
    ".bandito/password-lock.json",
    ".bandito/calendars.json",
    ".bandito/google-accounts.json",
    ".bandito/secrets",
    ".bandito/linked",
    ".bandito/linked-maps",
    ".bandito/linked-repos.json",
    ".kora/index.db*",
    ".kora/cloud-session.json",
    ".kora/calendars.json",
    ".kora/secrets",
    ".kora/google-accounts.json",
    ".kora/linked",
    ".kora/linked-maps",
    ".kora/linked-repos.json",
];

fn git() -> Command {
    let mut cmd = Command::new("git");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if std::env::var_os("GIT_SSH_COMMAND").is_none() && std::env::var_os("GIT_SSH").is_none() {
        cmd.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=10");
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        // A noninteractive rebase keeps each original commit message.
        .env("GIT_EDITOR", "true")
        .env("GIT_ALLOW_PROTOCOL", "https:http:ssh:git:file");
    cmd
}

fn output(cmd: &mut Command) -> Result<Output> {
    cmd.output().context("Could not start Git")
}

fn value(out: Output) -> Result<String> {
    ensure!(
        out.status.success(),
        "Git failed ({}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

// Let Git ask the same GitHub CLI used by discovery for HTTPS credentials.
// Existing system helpers still run first. No token enters argv or local maps.
pub fn github_credentials(cmd: &mut Command, gh: Option<&Path>) {
    if let Some(path) = gh.and_then(Path::to_str) {
        #[cfg(target_os = "windows")]
        let normalized = path.replace('\\', "/");
        #[cfg(not(target_os = "windows"))]
        let normalized = path;
        let quoted = normalized.replace('\'', "'\\''");
        cmd.args([
            "-c",
            &format!(
                "credential.https://github.com.helper=!'{}' auth git-credential",
                quoted
            ),
        ]);
    }
}

/// Git-backed backup & multi-device sync engine for a Bandito vault.
pub struct SyncEngine {
    root: PathBuf,
    gh: PathBuf,
    network_timeout: std::time::Duration,
}

impl SyncEngine {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            gh: "gh".into(),
            network_timeout: transport::TIMEOUT,
        }
    }

    pub fn with_github_cli(mut self, path: Option<PathBuf>) -> Self {
        if let Some(path) = path {
            self.gh = path;
        }
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    // Pin both paths so a vault beneath another working tree cannot stage its parent's files.
    fn run(&self, args: &[&str]) -> Result<Output> {
        let mut cmd = git();
        let network = matches!(args.first(), Some(&"fetch" | &"push" | &"ls-remote"));
        if network {
            github_credentials(&mut cmd, Some(&self.gh));
        }
        cmd.current_dir(&self.root)
            .args(["--git-dir=.git", "--work-tree=."])
            .args(args);
        if network {
            Ok(transport::output(&mut cmd, self.network_timeout)?)
        } else {
            output(&mut cmd)
        }
    }

    fn read(&self, args: &[&str]) -> Result<String> {
        value(self.run(args)?)
    }

    fn optional(&self, args: &[&str]) -> Result<Option<String>> {
        let out = self.run(args)?;
        if out.status.code() == Some(1) {
            return Ok(None);
        }
        Ok(Some(value(out)?))
    }

    fn configure_identity(&self) -> Result<()> {
        for (field, fallback) in [
            ("user.name", "Bandito"),
            ("user.email", "bandito@localhost"),
        ] {
            if self
                .optional(&["config", "--get", field])?
                .is_none_or(|v| v.is_empty())
            {
                self.read(&["config", "--local", field, fallback])?;
            }
        }
        Ok(())
    }

    fn ensure_ignores(&self) -> Result<()> {
        let path = self.root.join(".gitignore");
        ensure!(
            !path.is_symlink(),
            "Vault .gitignore must be a regular file"
        );
        let previous = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        let mut additions = String::new();
        for &rule in PRIVATE_PATHS.iter().chain([&"/.kora"]) {
            if !previous.lines().any(|line| line == rule) {
                additions.push_str(rule);
                additions.push('\n');
            }
        }
        if !additions.is_empty() {
            if !previous.is_empty() && !previous.ends_with('\n') {
                additions.insert(0, '\n');
            }
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?
                .write_all(additions.as_bytes())?;
        }
        Ok(())
    }

    pub fn init_repo(&self) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let _guard = VaultFileGuard::acquire(&self.root)?;
        if !self.root.join(".git").try_exists()? {
            value(output(
                git()
                    .current_dir(&self.root)
                    .args(["init", "-b", "main", "."]),
            )?)?;
        }
        self.configure_identity()?;
        self.prepare_index()
    }

    pub fn set_remote(&self, url: &str) -> Result<()> {
        let _guard = VaultFileGuard::acquire(&self.root)?;
        self.set_remote_locked(url)
    }

    fn set_remote_locked(&self, url: &str) -> Result<()> {
        ensure!(!url.trim().is_empty(), "Remote URL is empty");
        let previous = self.optional(&["config", "--get", "remote.origin.url"])?;
        if previous.as_deref() == Some(url) {
            return Ok(());
        }
        let exists = self.read(&["remote"])?.lines().any(|name| name == "origin");
        if exists {
            // Tracking refs belong to the old destination until the next fetch.
            let refs = self.read(&[
                "for-each-ref",
                "--format=%(refname)",
                "refs/remotes/origin/",
            ])?;
            for reference in refs.lines() {
                self.read(&["update-ref", "--no-deref", "-d", reference])?;
            }
        }
        self.read(&[
            "remote",
            if exists { "set-url" } else { "add" },
            "--",
            "origin",
            url,
        ])?;
        Ok(())
    }

    /// Report local changes and whether HEAD matches the last known origin revision.
    /// This stays usable offline and never contacts the remote.
    pub fn status(&self) -> Result<SyncStatus> {
        if !self.root.join(".git").try_exists()? {
            return Ok(SyncStatus {
                github: None,
                vps: None,
                is_git_repo: false,
                remote_url: None,
                branch: "main".into(),
                last_commit: None,
                dirty_files: 0,
                synced: false,
            });
        }
        let branch = self
            .optional(&["symbolic-ref", "--quiet", "--short", "HEAD"])?
            .unwrap_or_else(|| "HEAD".into());
        let last_commit =
            self.optional(&["rev-parse", "--short", "--verify", "--quiet", "HEAD"])?;
        let remote_url = self.optional(&["config", "--get", "remote.origin.url"])?;
        // Porcelain quotes newlines in filenames and emits one line per changed path.
        let dirty_files = self
            .read(&["status", "--porcelain=v1", "--untracked-files=all"])?
            .lines()
            .count();
        let mut synced = dirty_files == 0 && last_commit.is_some();
        if synced && remote_url.is_some() {
            let reference = format!("refs/remotes/origin/{branch}");
            let remote_commit =
                self.optional(&["rev-parse", "--short", "--verify", "--quiet", &reference])?;
            synced = remote_commit == last_commit;
        }
        Ok(SyncStatus {
            github: None,
            vps: None,
            is_git_repo: true,
            remote_url,
            branch,
            last_commit,
            dirty_files,
            synced,
        })
    }

    fn git_dir(&self) -> Result<PathBuf> {
        Ok(self.root.join(self.read(&["rev-parse", "--git-dir"])?))
    }

    pub fn commit_all(&self, message: &str) -> Result<Option<String>> {
        let _guard = VaultFileGuard::acquire(&self.root)?;
        self.commit_locked(message)
    }

    fn prepare_index(&self) -> Result<()> {
        let git_dir = self.git_dir()?;
        for operation in [
            "rebase-merge",
            "rebase-apply",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
        ] {
            ensure!(
                !git_dir.join(operation).try_exists()?,
                "Finish the current Git operation before saving the vault"
            );
        }
        self.ensure_ignores()?;
        self.read(&["rm", "--cached", "-r", "--ignore-unmatch", "--", ".kora"])?;
        ensure!(
            self.read(&["ls-files", "--others", "--exclude-standard", "--", ".kora"])?
                .is_empty(),
            "Legacy vault files must remain ignored"
        );
        Ok(())
    }

    fn commit_locked(&self, message: &str) -> Result<Option<String>> {
        self.prepare_index()?;
        // Nested .gitignore exceptions and previously tracked files can override the
        // root rules. Check both before staging private material.
        let mut args = vec![
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ];
        args.extend_from_slice(PRIVATE_PATHS);
        ensure!(
            self.read(&args)?.is_empty(),
            "Private vault files must remain untracked and ignored before syncing"
        );
        self.read(&["add", "--all", "--", "."])?;
        match self
            .run(&["diff", "--cached", "--quiet", "--exit-code"])?
            .status
            .code()
        {
            Some(0) => return Ok(None),
            Some(1) => (),
            _ => bail!("Git could not compare the staged vault files"),
        }
        self.read(&["commit", "-m", message])?;
        Ok(Some(self.read(&["rev-parse", "--short", "HEAD"])?))
    }

    fn check_private_history(&self, revisions: &str, outgoing: bool) -> Result<()> {
        let mut args = vec![
            "log",
            "--format=%H",
            "--full-history",
            "--diff-merges=separate",
            "--no-renames",
        ];
        // A migration may delete private paths that were already backed up by an
        // older client. Incoming deletions still need scrutiny before rebase.
        if outgoing {
            args.push("--diff-filter=AMT");
        }
        args.extend(["-1", revisions, "--"]);
        args.extend_from_slice(PRIVATE_PATHS);
        if outgoing {
            args.push(":(exclude,top,literal).kora/secrets/.secrets.lock");
        }
        ensure!(self.read(&args)?.is_empty(), PrivateHistory);
        if outgoing {
            // Old versions committed an empty synchronization lock. Check every
            // version that the push would introduce, including intermediate commits.
            let changes = self.read(&[
                "log",
                "--format=",
                "--raw",
                "--no-abbrev",
                "--full-history",
                "--diff-merges=separate",
                "--no-renames",
                "--diff-filter=AMT",
                revisions,
                "--",
                ".kora/secrets/.secrets.lock",
            ])?;
            if !changes.is_empty() {
                // Git computes the correct empty blob ID for either object format.
                let empty_blob = self.read(&["hash-object", "--stdin"])?;
                for line in changes.lines().filter(|line| !line.is_empty()) {
                    let mut fields = line.split_ascii_whitespace();
                    let mode = fields.nth(1);
                    ensure!(
                        matches!(mode, Some("100644" | "100755"))
                            && fields.nth(1) == Some(empty_blob.as_str()),
                        PrivateHistory
                    );
                }
            }
        }
        Ok(())
    }

    // Two independent topic edits can touch adjacent lines of the derived map.
    // Resolve only that file, and only if both versions explicitly opt into
    // Bandito management. All other conflicts keep the normal abort behavior.
    fn rebase_vault(&self, guard: &VaultFileGuard) -> Result<()> {
        let mut rebase = self.run(&["rebase", "FETCH_HEAD"])?;
        while !rebase.status.success() {
            if self.read(&["diff", "--name-only", "--diff-filter=U"])? != "INDEX.md" {
                break;
            }
            let stages = self.read(&["ls-files", "--unmerged", "--", "INDEX.md"])?;
            if !stages.lines().all(|line| line.starts_with("100644 ")) {
                break;
            }
            let mut managed = true;
            for blob in [":2:INDEX.md", ":3:INDEX.md"] {
                let file = self.run(&["show", blob])?;
                managed &= file.status.success() && bandito_core::is_managed_document(&file.stdout);
            }
            if !managed {
                break;
            }
            self.read(&["checkout", "--ours", "--", "INDEX.md"])?;
            guard.rebuild_index()?;
            self.read(&["add", "--", "INDEX.md"])?;
            rebase = self.run(&["rebase", "--continue"])?;
        }
        value(rebase).map(|_| ())
    }

    /// Check each effective URL, including push-only overrides and Git rewrites.
    pub fn verify_destination(&self, chosen: &str) -> Result<()> {
        self.verify_named_destination("origin", chosen)
    }

    fn verify_named_destination(&self, remote: &str, chosen: &str) -> Result<()> {
        for args in [
            &["remote", "get-url", "--all", remote][..],
            &["remote", "get-url", "--push", "--all", remote][..],
        ] {
            let urls = self.read(args)?;
            ensure!(
                !urls.is_empty()
                    && urls.lines().all(|url| {
                        url == chosen
                            || github_slug(chosen)
                                .zip(github_slug(url))
                                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                    }),
                DestinationMismatch
            );
        }
        Ok(())
    }

    /// Keep selecting, validating and using the destination inside one vault lock.
    pub fn sync_verified_remote(&self, target: &str, configure: bool) -> Result<SyncStatus> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        if configure {
            self.set_remote_locked(target)?;
        }
        self.verify_destination(target)?;
        self.sync_locked(&guard)
    }

    pub fn sync_remote(&self) -> Result<SyncStatus> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        self.sync_locked(&guard)
    }

    fn sync_locked(&self, guard: &VaultFileGuard) -> Result<SyncStatus> {
        let branch = self
            .optional(&["symbolic-ref", "--quiet", "--short", "HEAD"])?
            .context("Switch to a local branch before syncing the vault")?;
        self.commit_locked("Save vault changes")?;
        if let Some(url) = self.optional(&["config", "--get", "remote.origin.url"])? {
            let reference = format!("refs/heads/{branch}");
            let ssh = if url.starts_with("ssh://") {
                Some(ssh::Destination::parse(&url).context("Invalid SSH repository address")?)
            } else {
                None
            };
            let probe = ["ls-remote", "--exit-code", "--heads", "origin", &reference];
            let mut remote_ref = self.run(&probe)?;
            if !remote_ref.status.success() && remote_ref.status.code() != Some(2) {
                if let Some(destination) = ssh {
                    destination.initialize(self.network_timeout)?;
                    remote_ref = self.run(&probe)?;
                }
            }
            if remote_ref.status.code() == Some(2) {
                self.check_private_history("HEAD", true)?;
            } else {
                value(remote_ref)?;
                // Check the fetched history before Git can check out a private file
                // over an ignored local credential. Rebase onto that exact revision.
                self.read(&["fetch", "origin", &reference])?;
                self.check_private_history("HEAD..FETCH_HEAD", false)?;
                self.check_private_history("FETCH_HEAD..HEAD", true)?;
                let original = self.read(&["rev-parse", "HEAD"])?;
                let rebase = self.rebase_vault(guard);
                if rebase.is_err() {
                    let git_dir = self.git_dir()?;
                    if git_dir.join("rebase-merge").try_exists()?
                        || git_dir.join("rebase-apply").try_exists()?
                    {
                        self.read(&["rebase", "--abort"])
                            .context("Could not abort the conflicting rebase")?;
                        if self.root.join("topics").is_dir() {
                            guard.rebuild_index()?;
                        }
                    }
                }
                rebase?;
                // A retry must also repair an index rebuild interrupted after a successful pull.
                if self.root.join("topics").is_dir() {
                    if let Err(error) = guard.rebuild_index() {
                        // A clean Git merge can still produce an invalid hierarchy:
                        // one device deletes a parent while another adds its child.
                        self.read(&["reset", "--keep", &original])
                            .context("Could not restore the saved local revision")?;
                        guard.rebuild_index()?;
                        return Err(error)
                            .context("The incoming vault hierarchy could not be indexed");
                    }
                    self.commit_locked("Refresh Bandito vault index")?;
                }
            }
            self.read(&["push", "--set-upstream", "origin", &reference])?;
        }
        self.status()
    }

    pub fn restore_from_remote(remote_url: &str, target_dir: impl AsRef<Path>) -> Result<()> {
        let target = target_dir.as_ref();
        ensure!(
            !target.is_symlink()
                && (!target.try_exists()?
                    || (target.is_dir() && fs::read_dir(target)?.next().is_none())),
            "Restore destination must be new or empty"
        );
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let checkout = staging.path().join("vault");
        let mut clone = git();
        github_credentials(&mut clone, Some(Path::new("gh")));
        value(transport::output(
            clone.args(["clone", "--", remote_url]).arg(&checkout),
            transport::TIMEOUT,
        )?)?;
        let engine = Self::new(&checkout);
        // A bare origin can default to an unborn or unrelated branch after main was pushed.
        if !checkout.join("topics").is_dir()
            && engine
                .optional(&[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "refs/remotes/origin/main",
                ])?
                .is_some()
        {
            engine.read(&["checkout", "-B", "main", "--track", "origin/main"])?;
        }
        ensure!(
            checkout.join("topics").is_dir(),
            "Remote is missing the vault topics directory"
        );
        Vault::open(&checkout).context("Invalid vault backup")?;
        engine.configure_identity()?;
        if target.is_dir() {
            fs::remove_dir(target)?;
        }
        fs::rename(checkout, target)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
