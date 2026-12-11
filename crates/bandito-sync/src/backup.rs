use super::{export::Export, *};
use bandito_core::model::{github_backup_url, local::VaultSettings, BackupStatus};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupTarget {
    Github,
    Vps,
}

impl BackupTarget {
    pub const ALL: [Self; 2] = [Self::Github, Self::Vps];
    pub fn for_url(url: &str) -> Self {
        if github_backup_url(url) {
            Self::Github
        } else {
            Self::Vps
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Github => "backup-github",
            Self::Vps => "backup-vps",
        }
    }
    fn slot(self, s: &mut VaultSettings) -> &mut Option<String> {
        match self {
            Self::Github => &mut s.github_backup_remote,
            Self::Vps => &mut s.vps_backup_remote,
        }
    }
}

impl SyncEngine {
    fn mirror(&self) -> Result<Self> {
        let path = self.root.join(".bandito/backup-export");
        ensure!(
            !path.is_symlink() && !path.join(".git").is_symlink(),
            "Invalid export directory"
        );
        let mirror = Self::new(&path).with_github_cli(Some(self.gh.clone()));
        if !path.join(".git").is_dir() {
            fs::create_dir_all(&path)?;
            ensure!(
                fs::read_dir(&path)?.next().is_none(),
                "Export directory is occupied"
            );
            value(output(
                git().current_dir(&path).args(["init", "-b", "main", "."]),
            )?)?;
            mirror.read(&["config", "--local", "bandito.export", "1"])?;
        }
        ensure!(
            mirror
                .optional(&["config", "--local", "--get", "bandito.export"])?
                .as_deref()
                == Some("1"),
            "Directory is not a Bandito export"
        );
        mirror.configure_identity()?;
        Ok(mirror)
    }

    fn backup_remote(&self, target: BackupTarget) -> Result<Option<String>> {
        self.optional(&[
            "config",
            "--local",
            "--get",
            &format!("remote.{}.url", target.name()),
        ])
    }

    fn configure_backup(&self, target: BackupTarget, url: Option<&str>) -> Result<()> {
        let existing = self.backup_remote(target)?;
        if existing.as_deref() == url {
            return Ok(());
        }
        if existing.is_some() {
            self.read(&["remote", "remove", target.name()])?;
        }
        if let Some(url) = url {
            self.read(&["remote", "add", "--", target.name(), url])?;
        }
        Ok(())
    }

    fn migrate_backups(&self, mirror: &Self, guard: &VaultFileGuard) -> Result<()> {
        let mut settings = guard.backup_settings()?;
        if !settings.migrated_origin {
            self.ensure_ignores()?;
            if self.root.join(".git").exists() {
                if let Some(old) =
                    self.optional(&["config", "--local", "--get", "remote.origin.url"])?
                {
                    BackupTarget::for_url(&old)
                        .slot(&mut settings)
                        .get_or_insert(old);
                }
            }
            settings.migrated_origin = true;
            guard.update_backup_settings(|s| *s = settings.clone())?;
        }
        // Settings are authoritative. A retry repairs interrupted Git config changes.
        for target in BackupTarget::ALL {
            mirror.configure_backup(target, target.slot(&mut settings).as_deref())?;
        }
        Ok(())
    }

    pub fn set_backup_target(&self, target: BackupTarget, url: Option<&str>) -> Result<()> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        let mirror = self.mirror()?;
        self.migrate_backups(&mirror, &guard)?;
        guard.update_backup_settings(|s| *target.slot(s) = url.map(str::to_owned))?;
        mirror.configure_backup(target, url)
    }

    pub fn backup_status(&self) -> Result<SyncStatus> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        let mirror = self.mirror()?;
        self.migrate_backups(&mirror, &guard)?;
        let settings = guard.backup_settings()?;
        let configured =
            settings.github_backup_remote.is_some() || settings.vps_backup_remote.is_some();
        let head = mirror.optional(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
        let current = if configured {
            let export = Export::new(&guard.backup_snapshot()?, &settings.backup_note_ids);
            mirror.is_export_current(&export.revision(), head.as_deref())?
        } else {
            false
        };
        let status = |target: BackupTarget| -> Result<Option<BackupStatus>> {
            let Some(remote_url) = mirror.backup_remote(target)? else {
                return Ok(None);
            };
            let pushed = mirror.optional(&[
                "config",
                "--local",
                "--get",
                &format!("remote.{}.lastBackup", target.name()),
            ])?;
            let pending = mirror.optional(&[
                "config",
                "--local",
                "--get",
                &format!("remote.{}.backupPending", target.name()),
            ])?;
            Ok(Some(BackupStatus {
                remote_url,
                synced: current
                    && head.is_some()
                    && pushed == head
                    && pending.as_deref() != Some("true"),
            }))
        };
        let github = status(BackupTarget::Github)?;
        let vps = status(BackupTarget::Vps)?;
        let remote_url = github
            .as_ref()
            .or(vps.as_ref())
            .map(|s| s.remote_url.clone());
        Ok(SyncStatus {
            is_git_repo: true,
            synced: remote_url.is_some() && github.iter().chain(vps.iter()).all(|s| s.synced),
            github,
            vps,
            remote_url,
            branch: "main".into(),
            last_commit: head,
            dirty_files: usize::from(configured && !current),
        })
    }

    pub fn push_backup(&self, target: BackupTarget, expected: &str) -> Result<()> {
        let guard = VaultFileGuard::acquire(&self.root)?;
        let mirror = self.mirror()?;
        self.migrate_backups(&mirror, &guard)?;
        let pending = format!("remote.{}.backupPending", target.name());
        mirror.read(&["config", "--local", &pending, "true"])?;
        mirror.verify_named_destination(target.name(), expected)?;
        mirror.publish_export(&Export::new(
            &guard.backup_snapshot()?,
            &guard.backup_settings()?.backup_note_ids,
        ))?;
        mirror.push_export(target, expected)?;
        mirror.read(&["config", "--local", &pending, "false"])?;
        Ok(())
    }

    fn is_export_current(&self, revision: &str, head: Option<&str>) -> Result<bool> {
        let Some(head) = head else { return Ok(false) };
        let recorded = self.optional(&["config", "--local", "--get", "bandito.snapshot"])?;
        Ok(recorded == Some(format!("{revision} {head}")))
    }

    fn publish_export(&self, export: &Export) -> Result<()> {
        let revision = export.revision();
        let head = self.optional(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
        if self.is_export_current(&revision, head.as_deref())?
            && self
                .read(&["status", "--porcelain", "--untracked-files=all"])?
                .is_empty()
        {
            return Ok(());
        }
        // Prepare the complete projection before replacing the generated working tree.
        let staging = tempfile::tempdir_in(self.root.join(".git"))?;
        export.write(staging.path(), &bandito_core::utc_timestamp())?;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_name() == ".git" {
                continue;
            }
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        for entry in fs::read_dir(staging.path())? {
            let entry = entry?;
            fs::rename(entry.path(), self.root.join(entry.file_name()))?;
        }
        self.read(&["add", "--force", "--all", "--", "."])?;
        // An additional destination receives only the currently selected notes.
        let tree = self.read(&["write-tree"])?;
        let commit = self.read(&["commit-tree", &tree, "-m", "Обновить копию заметок"])?;
        self.read(&["update-ref", "HEAD", &commit])?;
        self.read(&[
            "config",
            "--local",
            "bandito.snapshot",
            &format!("{revision} {commit}"),
        ])?;
        Ok(())
    }

    fn push_export(&self, target: BackupTarget, url: &str) -> Result<()> {
        let name = target.name();
        let probe = ["ls-remote", "--symref", name, "HEAD", "refs/heads/*"];
        let mut result = self.run(&probe)?;
        if !result.status.success() && url.starts_with("ssh://") {
            ssh::Destination::parse(url)
                .context("Invalid SSH address")?
                .initialize(self.network_timeout)?;
            result = self.run(&probe)?;
        }
        let refs = value(result)?;
        let branch = refs
            .lines()
            .find_map(|line| line.strip_prefix("ref: ")?.strip_suffix("\tHEAD"))
            .unwrap_or("refs/heads/main");
        ensure!(branch.starts_with("refs/heads/"), "Invalid backup branch");
        let previous = refs
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(_, r)| *r == branch)
            .map(|(id, _)| id);
        let mut args = vec!["push"];
        let lease;
        if let Some(id) = previous {
            self.read(&["fetch", "--no-tags", name, branch])?;
            ensure!(
                self.read(&["rev-parse", "FETCH_HEAD"])? == id,
                "Remote changed while preparing upload"
            );
            if !self
                .run(&["merge-base", "--is-ancestor", id, "HEAD"])?
                .status
                .success()
            {
                // Only a recognizable canonical Bandito vault can transition to
                // an unrelated export history. Never overwrite another project.
                let legacy = self
                    .run(&["cat-file", "-e", "FETCH_HEAD:.bandito/settings.json"])?
                    .status
                    .success()
                    || self
                        .run(&["cat-file", "-e", "FETCH_HEAD:.kora/settings.json"])?
                        .status
                        .success();
                let last = self.optional(&[
                    "config",
                    "--local",
                    "--get",
                    &format!("remote.{name}.lastBackup"),
                ])?;
                ensure!(
                    last.as_deref() == Some(id)
                        || legacy
                            && self
                                .run(&["cat-file", "-e", "FETCH_HEAD:topics"])?
                                .status
                                .success(),
                    "Destination has independent changes"
                );
                lease = format!("--force-with-lease={branch}:{id}");
                args.push(&lease);
            }
        }
        let spec = format!("HEAD:{branch}");
        args.extend([name, &spec]);
        self.read(&args)?;
        let commit = self.read(&["rev-parse", "HEAD"])?;
        self.read(&[
            "config",
            "--local",
            &format!("remote.{name}.lastBackup"),
            &commit,
        ])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn bare(path: &Path) -> Result<&str> {
        value(output(
            git().args(["init", "--bare", "-b", "main"]).arg(path),
        )?)?;
        path.to_str().context("invalid fixture path")
    }

    #[test]
    fn readable_mirror_and_two_independent_destinations() -> Result<()> {
        let workspace = tempdir()?;
        let vault = Vault::open(workspace.path().join("vault"))?;
        let engine = SyncEngine::new(vault.root());
        let github_path = workspace.path().join("github.git");
        let vps_path = workspace.path().join("vps.git");
        let github = bare(&github_path)?;
        let vps = bare(&vps_path)?;
        let apple = vault.create_topic(
            &format!("apple-{}", "a".repeat(64)),
            "Импорт",
            "Заметки Apple",
        )?;
        let notes = vault.create_topic_nested("Notes", "Импорт", "", false, Some(&apple.id))?;
        let title = "Совещание 02.04.2026 Медуза";
        for body in ["Первое", "Второе"] {
            vault.create_note(&notes.id, title, body, "Apple")?;
        }
        vault.create_note(&notes.id, "План: май/июнь?", "Согласовать даты", "Apple")?;
        vault.add_task(&notes.id, "Проверить сроки", "Apple")?;
        vault.create_note(&notes.id, "Токены", "API_KEY=fixture-only", "Apple")?;
        let private = vault.create_note("home", "Выбранное", "Личная запись", "ручной ввод")?;
        vault.create_note("home", "Скрытое", "Личная запись", "ручной ввод")?;
        fs::write(
            vault.root().join(".bandito/cloud-session.json"),
            "session fixture",
        )?;
        VaultFileGuard::acquire(vault.root())?
            .update_backup_settings(|s| s.backup_note_ids.push(format!("home/{}", private.id)))?;

        engine.set_backup_target(BackupTarget::Github, Some(github))?;
        engine.push_backup(BackupTarget::Github, github)?;
        let mirror = engine.mirror()?;
        let show =
            |repo: &str, args: &[&str]| value(output(git().args(["--git-dir", repo]).args(args))?);
        let files = show(
            github,
            &[
                "-c",
                "core.quotePath=false",
                "ls-tree",
                "--name-only",
                "-r",
                "main",
            ],
        )?;
        let base = format!("Заметки Apple/Notes/{title}");
        for file in [
            "README.md",
            &format!("{base}.md"),
            &format!("{base} (2).md"),
            "Личное/Выбранное.md",
            "Заметки Apple/Notes/План майиюнь.md",
            "Заметки Apple/Notes/Задачи.md",
        ] {
            assert!(files.lines().any(|p| p == file), "{files}");
        }
        for hidden in [
            "topics/",
            ".bandito/",
            "Скрытое",
            "Токены",
            &apple.id,
            &notes.id,
        ] {
            assert!(!files.contains(hidden), "{files}");
        }
        assert!(show(github, &["show", "main:README.md"])?.contains("Заметки Apple/Notes"));
        assert!(show(github, &["grep", "-e", "Проверить сроки", "main"])?.contains("- [ ]"));
        let first = show(github, &["rev-parse", "main"])?;
        VaultFileGuard::acquire(vault.root())?
            .update_backup_settings(|s| s.backup_note_ids.clear())?;
        vault.create_note(&notes.id, "После подключения", "Полный текст", "Apple")?;
        engine.set_backup_target(BackupTarget::Vps, Some(vps))?;
        engine.push_backup(BackupTarget::Vps, vps)?;
        let pending = engine.backup_status()?;
        assert!(!pending.github.unwrap().synced && pending.vps.unwrap().synced);
        assert_eq!(show(github, &["rev-parse", "main"])?, first);
        assert_eq!(show(vps, &["rev-list", "--count", "main"])?, "1");
        assert_eq!(mirror.read(&["remote"])?, "backup-github\nbackup-vps");
        engine.push_backup(BackupTarget::Github, github)?;
        assert!(engine.backup_status()?.synced);
        let saved = vault.desktop_snapshot()?.settings;
        assert_eq!(saved.github_backup_remote.as_deref(), Some(github));
        assert_eq!(saved.vps_backup_remote.as_deref(), Some(vps));
        assert_eq!(
            show(github, &["rev-parse", "main"])?,
            show(vps, &["rev-parse", "main"])?
        );
        engine.set_backup_target(BackupTarget::Github, None)?;
        let status = engine.backup_status()?;
        assert!(status.github.is_none() && status.vps.unwrap().synced);
        assert_eq!(mirror.read(&["remote"])?, "backup-vps");
        Ok(())
    }

    #[test]
    fn failed_push_can_retry_without_losing_the_other_backup() -> Result<()> {
        let workspace = tempdir()?;
        let vault = Vault::open(workspace.path().join("vault"))?;
        let engine = SyncEngine::new(vault.root());
        let github_path = workspace.path().join("github.git");
        let github = bare(&github_path)?;
        let missing = workspace.path().join("offline.git");
        let vps = missing.to_str().unwrap();
        engine.set_backup_target(BackupTarget::Github, Some(github))?;
        engine.push_backup(BackupTarget::Github, github)?;
        engine.set_backup_target(BackupTarget::Vps, Some(vps))?;
        assert!(engine.push_backup(BackupTarget::Vps, vps).is_err());
        let status = engine.backup_status()?;
        assert!(status.github.unwrap().synced);
        assert!(!status.vps.unwrap().synced);
        bare(&missing)?;
        engine.push_backup(BackupTarget::Vps, vps)?;
        assert!(engine.backup_status()?.synced);
        Ok(())
    }

    #[test]
    fn migrates_legacy_layout_without_copying_its_history() -> Result<()> {
        let workspace = tempdir()?;
        let vault = Vault::open(workspace.path().join("vault"))?;
        let engine = SyncEngine::new(vault.root());
        let path = workspace.path().join("legacy.git");
        let url = bare(&path)?;
        engine.init_repo()?;
        engine.set_remote(url)?;
        engine.sync_remote()?;
        assert_eq!(engine.backup_status()?.vps.unwrap().remote_url, url);
        engine.push_backup(BackupTarget::Vps, url)?;
        let tree = value(output(git().args([
            "--git-dir",
            url,
            "ls-tree",
            "--name-only",
            "main",
        ]))?)?;
        assert!(tree.contains("README.md") && !tree.contains("topics"));
        engine.set_backup_target(BackupTarget::Vps, None)?;
        assert!(SyncEngine::new(vault.root()).backup_status()?.vps.is_none());
        assert_eq!(
            engine.read(&["check-ignore", "--", ".bandito/backup-export/README.md"])?,
            ".bandito/backup-export/README.md"
        );
        Ok(())
    }
}
