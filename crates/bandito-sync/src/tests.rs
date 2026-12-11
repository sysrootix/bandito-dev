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
        ".kora/cloud-session.json",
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
