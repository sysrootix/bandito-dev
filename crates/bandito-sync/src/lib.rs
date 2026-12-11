use anyhow::{bail, ensure, Context, Result};
use bandito_core::{model::SyncStatus, Vault, VaultFileGuard};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
};

// Protect both layouts when a working tree contains files from different versions.
const PRIVATE_PATHS: &[&str] = &[
    "*.key",
    ".bandito/index.db*",
    ".bandito/cloud-session.json",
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
];

fn git() -> Command {
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0")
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

/// Git-backed backup & multi-device sync engine for a Bandito vault.
pub struct SyncEngine {
    root: PathBuf,
}

impl SyncEngine {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    // Pin both paths so a vault beneath another working tree cannot stage its parent's files.
    fn run(&self, args: &[&str]) -> Result<Output> {
        output(
            git()
                .current_dir(&self.root)
                .args(["--git-dir=.git", "--work-tree=."])
                .args(args),
        )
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
        for &rule in PRIVATE_PATHS {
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
        self.ensure_ignores()
    }

    pub fn set_remote(&self, url: &str) -> Result<()> {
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

    fn commit_locked(&self, message: &str) -> Result<Option<String>> {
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

    fn check_private_history(&self, revisions: &str) -> Result<()> {
        let mut args = vec!["rev-list", "--full-history", "-1", revisions, "--"];
        args.extend_from_slice(PRIVATE_PATHS);
        ensure!(
            self.read(&args)?.is_empty(),
            "Git history contains private vault files. Check the backup before syncing."
        );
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

    pub fn sync_remote(&self) -> Result<SyncStatus> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        let branch = self
            .optional(&["symbolic-ref", "--quiet", "--short", "HEAD"])?
            .context("Switch to a local branch before syncing the vault")?;
        self.commit_locked("Save vault changes")?;
        if self
            .optional(&["config", "--get", "remote.origin.url"])?
            .is_some()
        {
            let reference = format!("refs/heads/{branch}");
            let remote_ref =
                self.run(&["ls-remote", "--exit-code", "--heads", "origin", &reference])?;
            if remote_ref.status.code() == Some(2) {
                self.check_private_history("HEAD")?;
            } else {
                value(remote_ref)?;
                // Check the fetched history before Git can check out a private file
                // over an ignored local credential. Rebase onto that exact revision.
                self.read(&["fetch", "origin", &reference])?;
                self.check_private_history("HEAD..FETCH_HEAD")?;
                self.check_private_history("FETCH_HEAD..HEAD")?;
                let original = self.read(&["rev-parse", "HEAD"])?;
                let rebase = self.rebase_vault(&guard);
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
        value(output(
            git().args(["clone", "--", remote_url]).arg(&checkout),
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
