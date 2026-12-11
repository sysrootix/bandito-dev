use super::*;
use tempfile::tempdir;

fn bare_remote(parent: &Path) -> Result<PathBuf> {
    let path = parent.join("remote.git");
    value(output(
        git()
            .args(["init", "--bare", "-b", "unpublished"])
            .arg(&path),
    )?)?;
    Ok(path)
}

#[test]
fn init_ignores_keys_and_cache_and_preserves_user_patterns() -> Result<()> {
    let dir = tempdir()?;
    let engine = SyncEngine::new(dir.path());
    fs::write(dir.path().join(".gitignore"), "personal.txt")?;
    engine.init_repo()?;
    let ignores = fs::read_to_string(dir.path().join(".gitignore"))?;
    assert_eq!(ignores.lines().next(), Some("personal.txt"));
    engine.init_repo()?;
    assert_eq!(fs::read_to_string(dir.path().join(".gitignore"))?, ignores);
    for directory in [".bandito", ".kora"] {
        let state = dir.path().join(directory);
        fs::create_dir_all(state.join("secrets"))?;
        for name in [
            "index.db",
            "index.db-wal",
            "index.db-shm",
            "secret.key",
            "calendars.json",
            "cloud-session.json",
            "secrets/secrets.enc.json",
        ] {
            fs::write(state.join(name), "ignored")?;
        }
    }
    fs::write(dir.path().join("personal.txt"), "ignored")?;
    for path in [
        ".bandito/google-accounts.json",
        ".bandito/index.db-undo",
        ".bandito/index.db-tmp-123",
        ".bandito/index.db-lock",
    ] {
        assert_eq!(engine.read(&["check-ignore", "--", path])?, path);
    }
    let before = engine.status()?;
    assert!(before.is_git_repo);
    assert_eq!(before.branch, "main");
    assert_eq!(before.last_commit, None);
    assert_eq!(before.dirty_files, 1);
    assert!(!before.synced);
    let hash = engine.commit_all("Create vault")?.unwrap();
    assert!(hash.len() >= 4 && hash.len() < 40);
    assert_eq!(engine.commit_all("No changes")?, None);
    assert_eq!(engine.read(&["ls-files"])?, ".gitignore");
    assert_eq!(engine.status()?.last_commit, Some(hash));
    assert!(engine.status()?.synced);

    fs::create_dir(dir.path().join("docs"))?;
    fs::write(dir.path().join("docs/one.md"), "one")?;
    fs::write(dir.path().join("docs/two.md"), "two")?;
    assert_eq!(engine.status()?.dirty_files, 2);
    assert!(engine.sync_remote()?.synced);
    Ok(())
}

#[test]
fn sync_refuses_private_files_already_in_the_index() -> Result<()> {
    let dir = tempdir()?;
    let engine = SyncEngine::new(dir.path());
    engine.init_repo()?;
    for private in [
        ".bandito/google-accounts.json",
        ".bandito/secrets/secrets.enc.json",
    ] {
        let path = dir.path().join(private);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, "test fixture")?;
        engine.read(&["add", "--force", "--", private])?;
        assert!(engine.commit_all("Must refuse").is_err());
        assert!(engine.status()?.last_commit.is_none());
        engine.read(&["rm", "--cached", "--", private])?;
    }
    Ok(())
}

#[test]
fn nested_vault_never_stages_files_in_parent_repository() -> Result<()> {
    let dir = tempdir()?;
    let parent = SyncEngine::new(dir.path());
    parent.init_repo()?;
    let nested = SyncEngine::new(dir.path().join("nested"));
    fs::create_dir(nested.root())?;
    assert!(!nested.status()?.is_git_repo);
    assert!(nested.commit_all("Wrong repository").is_err());
    assert!(parent.read(&["ls-files"])?.is_empty());
    nested.init_repo()?;
    nested.commit_all("Nested vault")?;
    assert!(parent.read(&["ls-files"])?.is_empty());
    Ok(())
}

#[test]
fn two_devices_push_restore_pull_and_keep_both_edits() -> Result<()> {
    let dir = tempdir()?;
    let remote = bare_remote(dir.path())?;
    let url = remote.to_str().unwrap();
    let first = SyncEngine::new(dir.path().join("device A"));
    let first_vault = Vault::open(first.root())?;
    first.init_repo()?;
    first.set_remote("unused")?;
    first.set_remote(url)?;
    first.commit_all("Initial backup")?;
    assert!(!first.status()?.synced);
    let first_save = first.sync_remote()?;
    assert!(first_save.synced);
    assert_eq!(first_save.remote_url.as_deref(), Some(url));

    let second = SyncEngine::new(dir.path().join("device B"));
    fs::create_dir(second.root())?;
    SyncEngine::restore_from_remote(url, second.root())?;
    assert_eq!(second.status()?.last_commit, first_save.last_commit);
    assert_eq!(second.status()?.branch, "main");

    let second_vault = Vault::open(second.root())?;
    let added = first_vault.create_note("today", "Cross device", "albatross", "test")?;
    fs::write(first.root().join("from-a.md"), "from device A")?;
    first.sync_remote()?;
    fs::write(second.root().join("from-b.md"), "from device B")?;
    let merged = second.sync_remote()?;
    assert!(merged.synced);
    assert_eq!(second_vault.search("albatross", None)?[0].note_id, added.id);
    assert_eq!(
        fs::read_to_string(second.root().join("from-a.md"))?,
        "from device A"
    );
    assert_eq!(first.sync_remote()?.last_commit, merged.last_commit);
    assert_eq!(
        fs::read_to_string(first.root().join("from-b.md"))?,
        "from device B"
    );

    fs::write(first.root().join("from-a.md"), "device A conflicting edit")?;
    first.sync_remote()?;
    fs::write(second.root().join("from-a.md"), "device B conflicting edit")?;
    assert!(second.sync_remote().is_err());
    assert_eq!(
        fs::read_to_string(second.root().join("from-a.md"))?,
        "device B conflicting edit"
    );
    assert_eq!(second.status()?.dirty_files, 0);
    assert!(!second.status()?.synced);

    let replacement = bare_remote(&dir.path().join("replacement"))?;
    first.set_remote(replacement.to_str().unwrap())?;
    assert!(!first.status()?.synced);
    assert!(first.sync_remote()?.synced);
    Ok(())
}

#[test]
fn sync_regenerates_the_managed_index_after_independent_topic_changes() -> Result<()> {
    let dir = tempdir()?;
    let remote = bare_remote(dir.path())?;
    let url = remote.to_str().unwrap();
    let a = SyncEngine::new(dir.path().join("a"));
    let va = Vault::open(a.root())?;
    a.init_repo()?;
    a.set_remote(url)?;
    a.sync_remote()?;
    let b = SyncEngine::new(dir.path().join("b"));
    SyncEngine::restore_from_remote(url, b.root())?;
    let vb = Vault::open(b.root())?;

    va.create_topic_nested("First", "Group", "folder", false, Some("today"))?;
    vb.create_topic_nested("Second", "Group", "folder", false, Some("today"))?;
    a.sync_remote()?;
    assert!(b.sync_remote()?.synced);
    assert!(a.sync_remote()?.synced);
    let index = a.read(&["show", "HEAD:INDEX.md"])?;
    assert!(index.contains("topics/first/") && index.contains("topics/second/"));
    assert_eq!(index, b.read(&["show", "HEAD:INDEX.md"])?);
    assert!(b
        .read(&["show", "HEAD:AGENTS.md"])?
        .starts_with("<!-- bandito:managed -->"));
    Ok(())
}

#[test]
fn concurrent_parent_deletion_keeps_the_local_branch_readable() -> Result<()> {
    let dir = tempdir()?;
    let remote = bare_remote(dir.path())?;
    let url = remote.to_str().unwrap();
    let a = SyncEngine::new(dir.path().join("a"));
    let va = Vault::open(a.root())?;
    va.create_topic("parent", "Group", "Parent")?;
    fs::write(a.root().join("INDEX.md"), "Custom navigation")?;
    a.init_repo()?;
    a.set_remote(url)?;
    a.sync_remote()?;
    let b = SyncEngine::new(dir.path().join("b"));
    SyncEngine::restore_from_remote(url, b.root())?;
    let vb = Vault::open(b.root())?;
    let child = vb.create_topic_nested("Child", "Group", "folder", false, Some("parent"))?;
    let original = b.commit_all("Add child")?.unwrap();

    va.delete_topic("parent")?;
    a.sync_remote()?;
    assert!(b.sync_remote().is_err());
    assert_eq!(b.status()?.last_commit, Some(original));
    let reopened = Vault::open(b.root())?;
    assert_eq!(
        reopened.get_topic(&child.id)?.unwrap().parent_id.as_deref(),
        Some("parent")
    );
    assert!(reopened.get_topic("parent")?.is_some());
    Ok(())
}

#[test]
fn sync_protects_local_credentials_on_pull_and_private_history_on_first_push() -> Result<()> {
    let dir = tempdir()?;
    let remote = bare_remote(dir.path())?;
    let first = SyncEngine::new(dir.path().join("first"));
    Vault::open(first.root())?;
    first.init_repo()?;
    first.set_remote(remote.to_str().unwrap())?;
    first.sync_remote()?;

    let second = SyncEngine::new(dir.path().join("second"));
    SyncEngine::restore_from_remote(remote.to_str().unwrap(), second.root())?;
    let private = ".bandito/cloud-session.json";
    fs::write(second.root().join(private), "local session")?;
    fs::write(first.root().join(private), "historical session")?;
    first.read(&["add", "--force", "--", private])?;
    first.read(&["commit", "-m", "Old client recorded private data"])?;
    first.read(&["push", "origin", "main"])?;
    let original_head = second.read(&["rev-parse", "HEAD"])?;
    assert!(second.sync_remote().is_err());
    assert_eq!(second.read(&["rev-parse", "HEAD"])?, original_head);
    assert_eq!(
        fs::read_to_string(second.root().join(private))?,
        "local session"
    );

    first.read(&["rm", "--cached", "--", private])?;
    first.commit_all("Stop tracking local session")?;
    let fresh = bare_remote(&dir.path().join("fresh"))?;
    first.set_remote(fresh.to_str().unwrap())?;
    assert!(first.sync_remote().is_err());
    assert_eq!(first.read(&["ls-remote", "--heads", "origin"])?, "");
    Ok(())
}

#[test]
fn invalid_remote_or_nonempty_destination_leaves_user_files_intact() -> Result<()> {
    let dir = tempdir()?;
    let source = SyncEngine::new(dir.path().join("not-a-vault"));
    source.init_repo()?;
    source.commit_all("Not a vault")?;
    let target = dir.path().join("restore");
    let url = source.root().to_str().unwrap();
    assert!(SyncEngine::restore_from_remote(url, &target).is_err());
    assert!(!target.exists());
    fs::create_dir_all(source.root().join("topics/broken"))?;
    fs::write(source.root().join("topics/broken/topic.yaml"), "invalid: [")?;
    source.commit_all("Malformed topic")?;
    assert!(SyncEngine::restore_from_remote(url, &target).is_err());
    assert!(!target.exists());
    fs::create_dir(&target)?;
    fs::write(target.join("existing.md"), "keep me")?;
    assert!(SyncEngine::restore_from_remote(url, &target).is_err());
    assert_eq!(fs::read_to_string(target.join("existing.md"))?, "keep me");
    Ok(())
}

#[test]
fn untracks_legacy_metadata_without_deleting_files_or_sending_private_history() -> Result<()> {
    let dir = tempdir()?;
    let engine = SyncEngine::new(dir.path().join("vault"));
    engine.init_repo()?;
    let path = engine.root().join(".kora/cloud-session.json");
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, "local only")?;
    engine.read(&["add", "--force", "--", ".kora"])?;
    let remote = bare_remote(dir.path())?;
    engine.set_remote(remote.to_str().unwrap())?;
    // Desktop preflight calls init_repo even on a repository from an older client.
    engine.init_repo()?;
    assert!(engine.read(&["ls-files", "--", ".kora"])?.is_empty());
    assert!(engine.sync_remote()?.synced);
    assert!(engine
        .read(&["ls-tree", "-r", "HEAD", "--", ".kora"])?
        .is_empty());
    assert_eq!(fs::read_to_string(&path)?, "local only");

    engine.read(&["add", "--force", "--", ".kora"])?;
    engine.read(&["commit", "-m", "Old client recorded session"])?;
    let backup_head = engine.read(&["rev-parse", "refs/remotes/origin/main"])?;
    assert!(engine.sync_remote().is_err());
    assert_eq!(
        engine.read(&["ls-remote", "--heads", "origin", "main"])?,
        format!("{backup_head}\trefs/heads/main")
    );
    // If an older client had already pushed that commit, a deletion-only
    // cleanup can reach that same remote without transferring a new secret.
    engine.read(&["push", "origin", "HEAD^:refs/heads/main"])?;
    assert!(engine.sync_remote()?.synced);
    assert!(engine
        .read(&["ls-tree", "-r", "origin/main", "--", ".kora"])?
        .is_empty());
    assert_eq!(fs::read_to_string(path)?, "local only");
    Ok(())
}

#[test]
fn simultaneous_backups_publish_the_same_revision() -> Result<()> {
    let dir = tempdir()?;
    let engine = SyncEngine::new(dir.path().join("vault"));
    engine.init_repo()?;
    let remote = bare_remote(dir.path())?;
    engine.set_remote(remote.to_str().unwrap())?;
    fs::write(engine.root().join("note.md"), "one revision")?;
    std::thread::scope(|scope| -> Result<()> {
        let a = scope.spawn(|| engine.sync_remote());
        let b = scope.spawn(|| engine.sync_remote());
        let a = a.join().unwrap()?;
        let b = b.join().unwrap()?;
        assert!(a.synced && b.synced);
        assert_eq!(a.last_commit, b.last_commit);
        Ok(())
    })?;
    assert_eq!(engine.read(&["rev-list", "--count", "HEAD"])?, "1");
    Ok(())
}

#[cfg(unix)]
#[test]
fn github_helper_uses_discovered_executable_without_reading_credentials() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;
    let dir = tempdir()?;
    let gh = dir.path().join("gh's test path");
    fs::write(
        &gh,
        r#"#!/bin/sh
[ "$*" = "auth git-credential get" ] || exit 1
printf 'username=fixture\npassword=fixture\n'
"#,
    )?;
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o700))?;
    let mut cmd = git();
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .current_dir(dir.path());
    github_credentials(&mut cmd, Some(&gh));
    let mut child = cmd
        .args(["credential", "fill"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"protocol=https\nhost=github.com\n\n")?;
    let out = child.wait_with_output()?;
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout)?.contains("username=fixture"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn ssh_backup_creates_missing_origin_and_pushes_through_git() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const FIXTURE: &str = "BANDITO_TEST_SSH_FIXTURE";
    if let Some(root) = std::env::var_os(FIXTURE) {
        let root = PathBuf::from(root);
        let mut local = SyncEngine::new(root.join("vault"));
        local.init_repo()?;
        local.set_remote("ssh://fixture/~/backups/memory.git")?;
        fs::write(local.root().join("note.md"), "first")?;
        assert!(local.sync_remote()?.synced);
        fs::write(local.root().join("note.md"), "second")?;
        assert!(local.sync_remote()?.synced);
        let remote = root.join("backups/memory.git");
        let out = value(output(
            git()
                .arg("--git-dir")
                .arg(remote)
                .args(["show", "main:note.md"]),
        )?)?;
        assert_eq!(out, "second");

        // Simulate a transport that connected and spawned a stuck grandchild.
        // The entire group must stop, and another sync must regain the vault lock.
        fs::write(root.join("hang"), "")?;
        local.network_timeout = std::time::Duration::from_millis(300);
        let error = local.sync_remote().unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::TimedOut
        );
        assert!(root.join("started").exists());
        fs::remove_file(root.join("hang"))?;
        local.network_timeout = transport::TIMEOUT;
        assert!(local.sync_remote()?.synced);
        std::thread::sleep(std::time::Duration::from_millis(450));
        assert!(!root.join("orphan").exists());
        return Ok(());
    }

    // Scope PATH/HOME and the SSH transport to a child so parallel tests cannot
    // inherit the fixture, and an owner's real SSH config is never consulted.
    let dir = tempdir()?;
    let ssh = dir.path().join("ssh");
    fs::write(
        &ssh,
        r#"#!/bin/sh
if [ -f "$HOME/hang" ]; then
    touch "$HOME/started"
    (sleep 0.6; touch "$HOME/orphan") &
    wait
    exit 1
fi
for arg do last=$arg; done
exec sh -c "$last"
"#,
    )?;
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700))?;
    let mut search = vec![dir.path().to_owned()];
    search.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let out = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "tests::ssh_backup_creates_missing_origin_and_pushes_through_git",
            "--nocapture",
        ])
        .env(FIXTURE, dir.path())
        .env("HOME", dir.path())
        .env("PATH", std::env::join_paths(search)?)
        .env("GIT_SSH_COMMAND", &ssh)
        .env("GIT_SSH_VARIANT", "ssh")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()?;
    ensure!(
        out.status.success(),
        "SSH fixture failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.path().join("started").exists());
    Ok(())
}

#[test]
fn migrated_legacy_lock_and_settings_back_up_to_new_or_existing_origin() -> Result<()> {
    let dir = tempdir()?;
    for (scenario, was_pushed, lock_bytes, should_sync) in [
        ("new", false, "", true),
        ("existing", true, "", true),
        ("private-in-history", false, "private bytes", false),
    ] {
        let root = dir.path().join(scenario);
        let engine = SyncEngine::new(root.join("vault"));
        engine.init_repo()?;
        let remote = bare_remote(&root)?;
        engine.set_remote(remote.to_str().unwrap())?;
        let legacy = engine.root().join(".kora");
        fs::create_dir_all(legacy.join("secrets"))?;
        fs::write(legacy.join("settings.json"), "{}")?;
        let lock = legacy.join("secrets/.secrets.lock");
        fs::write(&lock, lock_bytes)?;
        engine.read(&["add", "--force", "--", ".kora"])?;
        engine.read(&["commit", "-m", "Legacy vault settings and lock"])?;
        if was_pushed {
            engine.read(&["push", "origin", "main"])?;
        }
        if !lock_bytes.is_empty() {
            fs::write(lock, "")?;
            engine.read(&["add", "-u", "--", ".kora"])?;
            engine.read(&["commit", "-m", "Clear legacy lock"])?;
        }
        // Reproduce a completed .kora -> .bandito migration with both D entries.
        fs::remove_dir_all(legacy)?;
        assert!(engine
            .read(&["status", "--porcelain"])?
            .contains("D .kora/secrets/.secrets.lock"));
        engine.init_repo()?;
        let result = engine.sync_remote();
        if should_sync {
            assert!(result?.synced);
            assert!(engine
                .read(&["ls-tree", "-r", "origin/main", "--", ".kora"])?
                .is_empty());
        } else {
            assert!(result.is_err());
            assert!(engine.read(&["ls-remote", "--heads", "origin"])?.is_empty());
        }
    }
    Ok(())
}
