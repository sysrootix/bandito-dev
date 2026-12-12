use super::{disconnect, save_note, LinkedRepoSyncResult, RepoTarget, Result};
use bandito_core::{model::Note, NoteEdit, Vault};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

const HELLO: &str = "00-inbox/hello.md";
const README: &str = "20-projects/own/app/README.md";

fn connect(vault: &Vault, target: &RepoTarget) -> Result<LinkedRepoSyncResult> {
    super::connect(vault, target, &|_| {})
}
fn sync(vault: &Vault, id: &str) -> Result<LinkedRepoSyncResult> {
    super::sync(vault, id, &|_| {})
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} in {}: {}",
        repo.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

fn write(root: &Path, relative: &str, body: impl AsRef<[u8]>) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn note(vault: &Vault, text: &str) -> Note {
    let hits = vault.search(text, None).unwrap();
    assert_eq!(
        hits.len(),
        1,
        "expected one indexed note for {text}: {hits:?}"
    );
    let hit = &hits[0];
    vault
        .get_topic(&hit.topic_id)
        .unwrap()
        .unwrap()
        .notes
        .into_iter()
        .find(|n| n.id == hit.note_id)
        .unwrap()
}

struct Fixture {
    root: TempDir,
    peer: PathBuf,
    vault: Vault,
    target: RepoTarget,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        git(
            root.path(),
            &["init", "--bare", "--initial-branch=main", "remote.git"],
        );
        git(root.path(), &["clone", "remote.git", "peer"]);
        let peer = root.path().join("peer");
        git(&peer, &["config", "user.name", "Test Writer"]);
        git(&peer, &["config", "user.email", "writer@example.invalid"]);
        write(&peer, HELLO, "InitialInboxMarker\n");
        write(&peer, README, "InitialProjectMarker\n");
        write(&peer, "context.md", "tracked baseline\n");
        git(&peer, &["add", "."]);
        git(&peer, &["commit", "-m", "Seed notebook"]);
        git(&peer, &["push", "-u", "origin", "main"]);
        let vault = Vault::open(root.path().join("vault")).unwrap();
        let target = RepoTarget {
            slug: "fixture/notebook".into(),
            url: root.path().join("remote.git").to_str().unwrap().into(),
            use_gh: false,
        };
        Self {
            root,
            peer,
            vault,
            target,
        }
    }

    fn remote(&self) -> PathBuf {
        self.root.path().join("remote.git")
    }

    fn connect(&self) -> (String, PathBuf) {
        let repo = connect(&self.vault, &self.target).unwrap().repo;
        (repo.id, PathBuf::from(repo.local_path))
    }

    fn save(&self, id: &str, topic_id: &str, edit: NoteEdit<'_>) -> Note {
        let (note, queued) = save_note(&self.vault, topic_id, edit).unwrap();
        assert_eq!(queued.as_deref(), Some(id));
        note
    }
}

#[test]
fn local_bare_repo_roundtrips_nested_notes_and_external_changes() {
    let fixture = Fixture::new();
    let vault = &fixture.vault;
    let (id, checkout) = fixture.connect();

    let hello = note(vault, "InitialInboxMarker");
    let readme = note(vault, "InitialProjectMarker");
    assert_ne!(hello.topic_id, readme.topic_id);
    let app = vault.get_topic(&readme.topic_id).unwrap().unwrap();
    assert_eq!(app.title, "app");
    let own = vault
        .get_topic(app.parent_id.as_deref().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(own.title, "own");

    let topics = vault.list_topics().unwrap().len();
    let original = git(&fixture.remote(), &["rev-parse", "HEAD"]);
    let repeated = connect(vault, &fixture.target).unwrap();
    assert_eq!(repeated.repo.id, id);
    assert_eq!(repeated.created_topics, 0);
    assert_eq!(repeated.imported_notes, 0);
    assert_eq!(repeated.updated_notes, 0);
    assert_eq!(vault.list_topics().unwrap().len(), topics);
    assert_eq!(note(vault, "InitialInboxMarker").id, hello.id);
    assert_eq!(note(vault, "InitialProjectMarker").id, readme.id);
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), original);

    fixture.save(
        &id,
        &hello.topic_id,
        NoteEdit::Update {
            id: &hello.id,
            body: "EditedInboxMarker",
        },
    );
    sync(vault, &id).unwrap();
    assert_eq!(
        git(&fixture.remote(), &["show", &format!("HEAD:{HELLO}")]),
        "EditedInboxMarker"
    );

    let added = fixture.save(
        &id,
        &readme.topic_id,
        NoteEdit::Create {
            title: "meeting",
            body: "DesktopMeetingMarker",
            source: "Test",
        },
    );
    sync(vault, &id).unwrap();
    git(&fixture.peer, &["pull", "--ff-only"]);
    let created_path = git(
        &fixture.peer,
        &["diff", "--name-only", "--diff-filter=A", &original, "HEAD"],
    );
    assert_eq!(
        Path::new(&created_path).parent(),
        Path::new(README).parent()
    );
    assert_eq!(Path::new(&created_path).extension().unwrap(), "md");
    assert_eq!(
        fs::read_to_string(fixture.peer.join(&created_path)).unwrap(),
        "# meeting\n\nDesktopMeetingMarker\n"
    );

    fixture.save(&id, &added.topic_id, NoteEdit::Delete { id: &added.id });
    sync(vault, &id).unwrap();
    git(&fixture.peer, &["pull", "--ff-only"]);
    assert!(!fixture.peer.join(&created_path).exists());

    write(&fixture.peer, README, "ExternallyUpdatedMarker\n");
    write(&fixture.peer, "00-inbox/new.md", "ExternallyAddedMarker\n");
    git(&fixture.peer, &["rm", HELLO]);
    git(&fixture.peer, &["add", "--", README, "00-inbox/new.md"]);
    git(&fixture.peer, &["commit", "-m", "Edit from another clone"]);
    git(&fixture.peer, &["push"]);
    let peer_head = git(&fixture.peer, &["rev-parse", "HEAD"]);
    let pulled = sync(vault, &id).unwrap();
    assert_eq!(pulled.imported_notes, 1);
    assert_eq!(pulled.updated_notes, 1);
    assert_eq!(pulled.removed_notes, 1);
    assert_eq!(note(vault, "ExternallyUpdatedMarker").id, readme.id);
    assert_eq!(
        note(vault, "ExternallyAddedMarker").topic_id,
        hello.topic_id
    );
    for obsolete in [
        "InitialInboxMarker",
        "EditedInboxMarker",
        "InitialProjectMarker",
        "DesktopMeetingMarker",
    ] {
        assert!(
            vault.search(obsolete, None).unwrap().is_empty(),
            "{obsolete}"
        );
    }
    sync(vault, &id).unwrap();
    assert_eq!(git(&checkout, &["status", "--porcelain"]), "");
    assert_eq!(git(&checkout, &["rev-parse", "HEAD"]), peer_head);
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), peer_head);
}

#[test]
fn staged_unstaged_and_untracked_work_survives_edit_sync_and_disconnect() {
    let fixture = Fixture::new();
    let (id, checkout) = fixture.connect();
    let vault = &fixture.vault;
    write(&checkout, "context.md", "index-only edit\n");
    git(&checkout, &["add", "--", "context.md"]);
    write(&checkout, "context.md", "worktree edit\n");
    write(&checkout, "draft.txt", "my private draft\n");
    let changes = git(&checkout, &["status", "--porcelain"]);
    assert!(changes.contains("MM context.md"));
    assert!(changes.contains("?? draft.txt"));
    let original = git(&fixture.remote(), &["rev-parse", "HEAD"]);
    let hello = note(vault, "InitialInboxMarker");
    fixture.save(
        &id,
        &hello.topic_id,
        NoteEdit::Update {
            id: &hello.id,
            body: "MyEditedMarker",
        },
    );
    assert!(sync(vault, &id).is_err());
    assert_eq!(
        git(&checkout, &["diff", "--name-only", &original, "HEAD"]),
        HELLO
    );
    assert!(disconnect(vault, &id, true).is_err());

    // An attempted note commit must never consume another writer's staged blob.
    assert_eq!(git(&checkout, &["show", ":context.md"]), "index-only edit");
    assert_eq!(
        fs::read_to_string(checkout.join("context.md")).unwrap(),
        "worktree edit\n"
    );
    assert_eq!(
        fs::read_to_string(checkout.join("draft.txt")).unwrap(),
        "my private draft\n"
    );
    assert_eq!(
        git(&checkout, &["diff", "--cached", "--name-only"]),
        "context.md"
    );
    assert!(git(&checkout, &["status", "--porcelain"]).contains("MM context.md"));
    assert_eq!(
        git(&checkout, &["show", "HEAD:context.md"]),
        "tracked baseline"
    );
    assert_eq!(
        git(
            &checkout,
            &["ls-tree", "--name-only", "HEAD", "--", "draft.txt"]
        ),
        ""
    );
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), original);
    assert_eq!(note(vault, "MyEditedMarker").id, hello.id);
}

#[test]
fn disconnect_preserves_unpushed_commit_even_with_clean_checkout() {
    let fixture = Fixture::new();
    let (id, checkout) = fixture.connect();
    git(&checkout, &["config", "user.name", "Offline Writer"]);
    git(
        &checkout,
        &["config", "user.email", "offline@example.invalid"],
    );
    write(&checkout, "offline.md", "Only committed locally\n");
    git(&checkout, &["add", "--", "offline.md"]);
    git(&checkout, &["commit", "-m", "Offline edit"]);
    let unpushed = git(&checkout, &["rev-parse", "HEAD"]);
    assert_eq!(git(&checkout, &["status", "--porcelain"]), "");
    assert_ne!(git(&fixture.remote(), &["rev-parse", "HEAD"]), unpushed);
    assert!(disconnect(&fixture.vault, &id, true).is_err());
    assert_eq!(git(&checkout, &["rev-parse", "HEAD"]), unpushed);
    assert_eq!(
        git(&checkout, &["show", "HEAD:offline.md"]),
        "Only committed locally"
    );

    git(&checkout, &["push", "origin", "HEAD:main"]);
    disconnect(&fixture.vault, &id, false).unwrap();
    assert!(!checkout.exists());
    assert_eq!(note(&fixture.vault, "InitialInboxMarker").title, "hello");
}

#[test]
fn import_skips_ignored_directories_large_binary_files_and_links() {
    let fixture = Fixture::new();
    let peer = &fixture.peer;
    for file in [
        ".hidden/secret.md",
        "secrets/token.md",
        "credentials.sops.md",
        "node_modules/module/README.md",
        "20-projects/own/app/assets/image-note.md",
        "20-projects/own/app/image.png",
    ] {
        write(peer, file, "SkippedInputMarker");
    }
    let mut oversized = b"SkippedInputMarker ".to_vec();
    oversized.resize(1024 * 1024 + 1, b'x');
    write(peer, "too-large.md", oversized);
    write(peer, "invalid.md", b"SkippedInputMarker \xff");
    #[cfg(unix)]
    {
        let outside = fixture.root.path().join("outside");
        write(&outside, "personal.md", "SkippedInputMarker");
        std::os::unix::fs::symlink(outside.join("personal.md"), peer.join("file-link.md")).unwrap();
        std::os::unix::fs::symlink(outside, peer.join("folder-link")).unwrap();
    }
    git(peer, &["add", "--force", "."]);
    git(peer, &["commit", "-m", "Add import exclusions"]);
    git(peer, &["push"]);
    let baseline: usize = fixture
        .vault
        .list_topics()
        .unwrap()
        .iter()
        .map(|t| t.notes.len())
        .sum();
    let (id, checkout) = fixture.connect();
    assert!(!checkout.join("20-projects/own/app/image.png").exists());
    #[cfg(unix)]
    assert!(checkout
        .join("file-link.md")
        .symlink_metadata()
        .unwrap()
        .is_symlink());
    sync(&fixture.vault, &id).unwrap();
    assert!(fixture
        .vault
        .search("SkippedInputMarker", None)
        .unwrap()
        .is_empty());
    let after: usize = fixture
        .vault
        .list_topics()
        .unwrap()
        .iter()
        .map(|t| t.notes.len())
        .sum();
    assert_eq!(after, baseline + 3);

    disconnect(&fixture.vault, &id, true).unwrap();
    assert!(fixture
        .vault
        .search("InitialInboxMarker", None)
        .unwrap()
        .is_empty());
    assert!(fixture
        .vault
        .search("InitialProjectMarker", None)
        .unwrap()
        .is_empty());
    assert_eq!(
        git(&fixture.remote(), &["rev-parse", "HEAD"]),
        git(peer, &["rev-parse", "HEAD"])
    );
}

#[test]
fn offline_commit_is_pending_then_retried_without_duplicate_commits() {
    let fixture = Fixture::new();
    let vault = &fixture.vault;
    let (id, checkout) = fixture.connect();
    let original = git(&fixture.remote(), &["rev-parse", "HEAD"]);
    let offline = fixture.root.path().join("offline.git");
    fs::rename(fixture.remote(), &offline).unwrap();
    let hello = note(vault, "InitialInboxMarker");
    fixture.save(
        &id,
        &hello.topic_id,
        NoteEdit::Update {
            id: &hello.id,
            body: "RetryWriteMarker",
        },
    );
    assert_eq!(super::list(vault).unwrap()[0].status, "pending");
    assert!(sync(vault, &id).is_err());
    let pending_head = git(&checkout, &["rev-parse", "HEAD"]);
    assert_ne!(pending_head, original);
    let pending = super::lookup(vault, &id).unwrap();
    assert_eq!(pending.status, "pending");
    assert!(pending.last_error.is_some());
    assert_eq!(git(&offline, &["rev-parse", "HEAD"]), original);
    assert_eq!(note(vault, "RetryWriteMarker").id, hello.id);
    assert!(disconnect(vault, &id, true).is_err());

    fs::rename(offline, fixture.remote()).unwrap();
    // Reopening the vault simulates restarting the application between attempts.
    let reopened = Vault::open(vault.root()).unwrap();
    let retry = sync(&reopened, &id).unwrap();
    assert_eq!(retry.repo.status, "synced");
    assert!(retry.repo.last_error.is_none());
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), pending_head);
    assert_eq!(
        git(&fixture.remote(), &["show", &format!("HEAD:{HELLO}")]),
        "RetryWriteMarker"
    );
    assert_eq!(sync(&reopened, &id).unwrap().pushed_commits, 0);
    assert_eq!(git(&checkout, &["rev-parse", "HEAD"]), pending_head);
}

#[test]
fn remote_delete_conflicting_with_an_independent_vault_edit_preserves_the_note() {
    let fixture = Fixture::new();
    let vault = &fixture.vault;
    let (id, _) = fixture.connect();
    let hello = note(vault, "InitialInboxMarker");
    git(&fixture.peer, &["rm", HELLO]);
    write(&fixture.peer, "other.md", "SameIncomingCommitMarker");
    git(&fixture.peer, &["add", "--", "other.md"]);
    git(
        &fixture.peer,
        &["commit", "-m", "Remove inbox note and add another"],
    );
    git(&fixture.peer, &["push"]);
    let peer_head = git(&fixture.remote(), &["rev-parse", "HEAD"]);

    // Another vault client edited the note without going through Tauri's edit hook.
    vault
        .update_note(&hello.topic_id, &hello.id, "LocalConflictMarker")
        .unwrap();
    assert!(sync(vault, &id).is_err());
    let stored = note(vault, "LocalConflictMarker");
    assert_eq!(stored.id, hello.id);
    assert_eq!(stored.topic_id, hello.topic_id);
    assert!(vault
        .search("SameIncomingCommitMarker", None)
        .unwrap()
        .is_empty());
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), peer_head);
    assert_eq!(
        git(
            &fixture.remote(),
            &["ls-tree", "--name-only", "HEAD", "--", HELLO]
        ),
        ""
    );
}

#[test]
fn saving_while_background_sync_owns_checkout_queues_the_edit() {
    use std::{sync::mpsc, thread, time::Duration};

    let fixture = Fixture::new();
    let vault = &fixture.vault;
    let (id, checkout) = fixture.connect();
    let hello = note(vault, "InitialInboxMarker");
    let before = git(&checkout, &["rev-parse", "HEAD"]);
    let lock = super::acquire_lock(vault, super::CHECKOUT_LOCK).unwrap();

    thread::scope(|scope| {
        let (sent, received) = mpsc::channel();
        scope.spawn(move || {
            sent.send(save_note(
                vault,
                &hello.topic_id,
                NoteEdit::Update {
                    id: &hello.id,
                    body: "QueuedEditMarker",
                },
            ))
            .unwrap();
        });
        // Release the checkout even if a regression makes saving block.
        let saved = received.recv_timeout(Duration::from_secs(5));
        drop(lock);
        assert_eq!(saved.unwrap().unwrap().1.as_deref(), Some(id.as_str()));
    });
    assert_eq!(super::load_map(vault, &id).unwrap().outbox.len(), 1);
    assert_eq!(note(vault, "QueuedEditMarker").title, "hello");
    assert_eq!(
        fs::read_to_string(checkout.join(HELLO)).unwrap(),
        "InitialInboxMarker\n"
    );
    assert_eq!(super::lookup(vault, &id).unwrap().status, "pending");
    assert_eq!(git(&checkout, &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), before);
    let reopened = Vault::open(vault.root()).unwrap();
    let result = sync(&reopened, &id).unwrap();
    assert_eq!(result.pushed_commits, 1);
    assert_eq!(result.repo.status, "synced");
    assert!(super::load_map(&reopened, &id).unwrap().outbox.is_empty());
    assert_eq!(
        git(&fixture.remote(), &["show", &format!("HEAD:{HELLO}")]),
        "QueuedEditMarker"
    );
}

#[test]
fn linked_root_and_private_folders_preserve_hierarchy_and_inherited_privacy() {
    let fixture = Fixture::new();
    let peer = &fixture.peer;
    write(peer, "10-me/facts.md", "PersonalSectionMarker");
    write(peer, "10-me/people/person.md", "PersonalNestedMarker");
    write(
        peer,
        "20-projects/Private/team/plan.md",
        "PrivateNestedMarker",
    );
    git(peer, &["add", "--", "10-me", "20-projects"]);
    git(peer, &["commit", "-m", "Add private notes"]);
    git(peer, &["push"]);

    let vault = &fixture.vault;
    let connected = connect(vault, &fixture.target).unwrap().repo;
    let root = vault.get_topic(&connected.root_topic_id).unwrap().unwrap();
    assert_eq!(root.title, fixture.target.slug);
    assert!(root.parent_id.is_none());
    assert!(root.notes.iter().any(|n| n.title == "context"));
    let personal = vault
        .get_topic(&note(vault, "PersonalSectionMarker").topic_id)
        .unwrap()
        .unwrap();
    assert_eq!(personal.title, "10 · О себе");
    assert_eq!(personal.parent_id.as_deref(), Some(root.id.as_str()));
    assert!(personal.private_by_default);
    let people = vault
        .get_topic(&note(vault, "PersonalNestedMarker").topic_id)
        .unwrap()
        .unwrap();
    assert_eq!(people.parent_id.as_deref(), Some(personal.id.as_str()));
    assert!(people.private_by_default);
    let team = vault
        .get_topic(&note(vault, "PrivateNestedMarker").topic_id)
        .unwrap()
        .unwrap();
    let private_folder = vault
        .get_topic(team.parent_id.as_deref().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(private_folder.title, "Private");
    assert!(team.private_by_default && private_folder.private_by_default);
    let ordinary = vault
        .get_topic(&note(vault, "InitialProjectMarker").topic_id)
        .unwrap()
        .unwrap();
    assert!(!ordinary.private_by_default);
}

#[test]
fn sync_preserves_privacy_after_unlocking_a_linked_personal_folder() {
    let f = Fixture::new();
    let path = "10-me/facts.md";
    write(&f.peer, path, "PersonalBeforeUnlock");
    git(&f.peer, &["add", path]);
    git(&f.peer, &["commit", "-m", "Add personal folder"]);
    git(&f.peer, &["push"]);

    let (id, _) = f.connect();
    let before = note(&f.vault, "PersonalBeforeUnlock");
    let topic = f.vault.get_topic(&before.topic_id).unwrap().unwrap();
    assert!(topic.private_by_default);
    f.vault.set_topic_privacy(&topic.id, false).unwrap();

    write(&f.peer, path, "PersonalAfterUnlock");
    git(&f.peer, &["commit", "-am", "Update personal note"]);
    git(&f.peer, &["push"]);
    let result = sync(&f.vault, &id).unwrap();
    assert_eq!(result.repo.status, "synced");
    assert!(result.repo.last_error.is_none());
    assert_eq!(note(&f.vault, "PersonalAfterUnlock").id, before.id);
    assert!(
        !f.vault
            .get_topic(&topic.id)
            .unwrap()
            .unwrap()
            .private_by_default
    );
}

#[test]
fn vault_backup_excludes_checkout_mapping_and_registry_and_rejects_forced_staging() {
    let fixture = Fixture::new();
    let vault = &fixture.vault;
    let root = vault.root();
    let backup = bandito_sync::SyncEngine::new(root);
    backup.init_repo().unwrap();
    git(root, &["config", "user.name", "Backup Writer"]);
    git(root, &["config", "user.email", "backup@example.invalid"]);
    git(root, &["config", "commit.gpgSign", "false"]);
    git(root, &["config", "core.hooksPath", "/dev/null"]);
    let (id, checkout) = fixture.connect();
    let map = super::map_rel(&id).unwrap();
    let checkout_dir = checkout.strip_prefix(root).unwrap();
    for rel in [checkout_dir, &map, Path::new(super::REGISTRY)] {
        assert!(root.join(rel).exists());
        git(root, &["check-ignore", "-q", "--", rel.to_str().unwrap()]);
    }
    assert!(backup.commit_all("Back up vault notes").unwrap().is_some());
    let head = git(root, &["rev-parse", "HEAD"]);
    assert!(git(
        root,
        &["ls-tree", "-r", "--name-only", "HEAD", "--", "topics"]
    )
    .contains("notes/"));
    assert_eq!(
        git(
            root,
            &[
                "ls-files",
                "--",
                ".bandito/linked",
                ".bandito/linked-maps",
                super::REGISTRY
            ]
        ),
        ""
    );

    git(root, &["add", "--force", "--", super::REGISTRY]);
    assert!(backup.commit_all("Try to save staged metadata").is_err());
    assert_eq!(git(root, &["rev-parse", "HEAD"]), head);
}

#[test]
fn sync_refuses_to_publish_manual_non_markdown_commits_even_after_file_removal() {
    let fixture = Fixture::new();
    let (id, checkout) = fixture.connect();
    let remote = fixture.remote();
    let before = git(&remote, &["rev-parse", "HEAD"]);
    git(&checkout, &["config", "user.name", "Offline Writer"]);
    git(
        &checkout,
        &["config", "user.email", "offline@example.invalid"],
    );
    write(&checkout, "draft.txt", "Private worktree data");
    git(&checkout, &["add", "--sparse", "--", "draft.txt"]);
    git(&checkout, &["commit", "-m", "Manual local commit"]);
    let private_commit = git(&checkout, &["rev-parse", "HEAD"]);
    assert!(sync(&fixture.vault, &id).is_err());
    assert_eq!(git(&remote, &["rev-parse", "HEAD"]), before);
    assert_eq!(
        git(&checkout, &["show", "HEAD:draft.txt"]),
        "Private worktree data"
    );

    git(&checkout, &["rm", "--sparse", "--", "draft.txt"]);
    git(
        &checkout,
        &["commit", "-m", "Remove local data from the tip"],
    );
    assert_eq!(
        git(&checkout, &["diff", "--name-only", &before, "HEAD"]),
        ""
    );
    assert!(sync(&fixture.vault, &id).is_err());
    assert_eq!(git(&remote, &["rev-parse", "HEAD"]), before);
    assert_eq!(
        git(&checkout, &["show", &format!("{private_commit}:draft.txt")]),
        "Private worktree data"
    );
}

#[test]
fn corrected_oversized_note_replaces_unsent_payload_and_reaches_remote_once() {
    let fixture = Fixture::new();
    let vault = &fixture.vault;
    let (id, _) = fixture.connect();
    let readme = note(vault, "InitialProjectMarker");
    let before = git(&fixture.remote(), &["rev-parse", "HEAD"]);
    let large = fixture.save(
        &id,
        &readme.topic_id,
        NoteEdit::Create {
            title: "outline",
            body: &"a".repeat(512 * 1024 + 1),
            source: "Test",
        },
    );
    assert!(sync(vault, &id).is_err());
    assert_eq!(git(&fixture.remote(), &["rev-parse", "HEAD"]), before);
    fixture.save(
        &id,
        &large.topic_id,
        NoteEdit::Update {
            id: &large.id,
            body: "CorrectedOutlineMarker",
        },
    );
    sync(vault, &id).unwrap();
    assert_eq!(note(vault, "CorrectedOutlineMarker").id, large.id);
    assert!(super::load_map(vault, &id).unwrap().outbox.is_empty());
    let remote = fixture.remote();
    assert_eq!(
        git(
            &remote,
            &["rev-list", "--count", &format!("{before}..HEAD")]
        ),
        "1"
    );
    assert_eq!(
        git(&remote, &["diff", "--name-only", &before, "HEAD"]),
        "20-projects/own/app/outline.md"
    );
    assert_eq!(
        git(&remote, &["show", "HEAD:20-projects/own/app/outline.md"]),
        "# outline\n\nCorrectedOutlineMarker"
    );
}

#[test]
fn first_note_initializes_an_empty_remote_without_an_empty_commit() {
    let root = tempfile::tempdir().unwrap();
    git(
        root.path(),
        &["init", "--bare", "--initial-branch=main", "blank.git"],
    );
    let bare = root.path().join("blank.git");
    let target = RepoTarget {
        slug: "fixture/blank".into(),
        url: bare.to_str().unwrap().into(),
        use_gh: false,
    };
    let vault = Vault::open(root.path().join("vault")).unwrap();
    let repo = connect(&vault, &target).unwrap().repo;
    assert!(repo.last_head.is_none());
    assert!(git(&bare, &["for-each-ref", "refs/heads"]).is_empty());
    save_note(
        &vault,
        &repo.root_topic_id,
        NoteEdit::Create {
            title: "First",
            body: "EmptyRemoteMarker",
            source: "Test",
        },
    )
    .unwrap();
    let result = sync(&vault, &repo.id).unwrap();
    assert_eq!(result.pushed_commits, 1);
    assert_eq!(
        git(&bare, &["show", "HEAD:first.md"]),
        "# First\n\nEmptyRemoteMarker"
    );
    assert_eq!(sync(&vault, &repo.id).unwrap().pushed_commits, 0);
}

#[test]
fn new_folder_in_a_linked_tree_publishes_its_first_note() {
    let f = Fixture::new();
    let (id, _) = f.connect();
    let parent = note(&f.vault, "InitialProjectMarker").topic_id;
    let child =
        super::create_folder(&f.vault, "drafts", "GitHub", "folder", false, Some(&parent)).unwrap();
    sync(&f.vault, &id).unwrap();
    assert!(f.vault.get_topic(&child.id).unwrap().is_some());
    f.save(
        &id,
        &child.id,
        NoteEdit::Create {
            title: "Outline",
            body: "FromNewFolder",
            source: "Test",
        },
    );
    sync(&f.vault, &id).unwrap();
    assert_eq!(
        git(
            &f.remote(),
            &["show", "HEAD:20-projects/own/app/drafts/outline.md"]
        ),
        "# Outline\n\nFromNewFolder"
    );
    assert_eq!(note(&f.vault, "FromNewFolder").topic_id, child.id);
}

#[test]
fn local_only_note_deletion_and_sparse_file_collisions_leave_remote_untouched() {
    let f = Fixture::new();
    write(&f.peer, "context.txt", "unrelated contents");
    git(&f.peer, &["add", "--", "context.txt"]);
    git(&f.peer, &["commit", "-m", "Track a non-Markdown file"]);
    git(&f.peer, &["push"]);
    let (id, _) = f.connect();
    let root = super::lookup(&f.vault, &id).unwrap().root_topic_id;
    // context.txt is tracked remotely but absent from the sparse worktree.
    assert!(super::create_folder(
        &f.vault,
        "context.txt",
        "GitHub",
        "folder",
        false,
        Some(&root)
    )
    .is_err());
    let old = git(&f.remote(), &["rev-parse", "HEAD"]);
    let local = f
        .vault
        .create_note(&root, "Local", "local only", "Other client")
        .unwrap();
    f.save(&id, &root, NoteEdit::Delete { id: &local.id });
    let result = sync(&f.vault, &id).unwrap();
    assert_eq!(result.repo.status, "synced");
    assert_eq!(git(&f.remote(), &["rev-parse", "HEAD"]), old);
}

#[test]
fn history_dates_survive_clone_and_correct_legacy_imports_without_losing_edits() {
    let f = Fixture::new();
    let file = "проекты/План работы.MD";
    let edited = "проекты/Черновик.md";
    let created = "2022-02-03T04:05:06+00:00";
    let updated = "2024-03-04T05:06:07+00:00";
    let commit = |date: &str| {
        git(&f.peer, &["add", "."]);
        let output = Command::new("git")
            .current_dir(&f.peer)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "-m",
                "Dated fixture",
            ])
            .output()
            .unwrap();
        assert!(output.status.success());
    };
    write(&f.peer, file, "FirstVersionMarker");
    write(&f.peer, edited, "LocalDraftMarker");
    commit(created);
    write(&f.peer, file, "FinalVersionMarker");
    commit(updated);
    git(&f.peer, &["push"]);

    let (id, checkout) = f.connect();
    let saved = note(&f.vault, "FinalVersionMarker");
    assert_eq!(saved.created_at, created);
    assert_eq!(saved.updated_at, updated);
    let draft = note(&f.vault, "LocalDraftMarker");
    assert_eq!(draft.created_at, created);
    assert_eq!(draft.updated_at, created);

    // Reproduce a previous release: shallow repository, map with no dates,
    // and notes stamped with their import time. One note is edited elsewhere.
    git(&checkout, &["fetch", "--depth=1", "origin"]);
    assert_eq!(
        git(&checkout, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
    let mut map = super::load_map(&f.vault, &id).unwrap();
    for entry in map.file_map.values_mut() {
        entry.dates = None;
    }
    super::save_map(&f.vault, &id, &map).unwrap();
    for n in [&saved, &draft] {
        let file = f
            .vault
            .root()
            .join("topics")
            .join(&n.topic_id)
            .join("notes")
            .join(format!("{}.md", n.id));
        let contents = fs::read_to_string(&file)
            .unwrap()
            .replace(created, "2025-01-01T00:00:00+00:00")
            .replace(updated, "2025-01-01T00:00:00+00:00");
        fs::write(file, contents).unwrap();
    }
    f.vault
        .update_note(&draft.topic_id, &draft.id, "IndependentEditMarker")
        .unwrap();
    let local_time = note(&f.vault, "IndependentEditMarker").updated_at;
    let result = sync(&f.vault, &id).unwrap();
    assert_eq!(result.updated_notes, 2);
    assert_eq!(
        git(&checkout, &["rev-parse", "--is-shallow-repository"]),
        "false"
    );
    let migrated = note(&f.vault, "FinalVersionMarker");
    assert_eq!(
        (
            migrated.id,
            migrated.created_at.as_str(),
            migrated.updated_at.as_str()
        ),
        (saved.id, created, updated)
    );
    let local = note(&f.vault, "IndependentEditMarker");
    assert_eq!(
        (local.id, local.created_at.as_str(), local.updated_at),
        (draft.id, created, local_time)
    );
    assert_eq!(sync(&f.vault, &id).unwrap().updated_notes, 0);
    assert_eq!(
        git(&f.remote(), &["show", &format!("HEAD:{edited}")]),
        "LocalDraftMarker"
    );
}

#[test]
fn new_note_is_pushed_after_importing_over_one_thousand_files() {
    let f = Fixture::new();
    for n in 0..1001 {
        write(&f.peer, &format!("archive/{n}.md"), "Archived fixture");
    }
    git(&f.peer, &["add", "archive"]);
    git(&f.peer, &["commit", "-m", "Seed large notebook"]);
    git(&f.peer, &["push"]);

    let (id, checkout) = f.connect();
    let repo = super::lookup(&f.vault, &id).unwrap();
    assert_eq!(repo.note_count, 1004);
    let remote = f.remote();
    let before = git(&remote, &["rev-parse", "HEAD"]);
    let note = f.save(
        &id,
        &repo.root_topic_id,
        NoteEdit::Create {
            title: "New entry",
            body: "AfterLimitMarker",
            source: "Test",
        },
    );
    let result = sync(&f.vault, &id).unwrap();
    assert_eq!(result.pushed_commits, 1);
    assert_eq!(result.repo.note_count, 1005);
    let map = super::load_map(&f.vault, &id).unwrap();
    assert!(map.outbox.is_empty());
    let (path, _) = map
        .file_map
        .iter()
        .find(|(_, e)| e.note_id == note.id)
        .unwrap();
    assert_eq!(
        git(&remote, &["show", &format!("HEAD:{path}")]),
        "# New entry\n\nAfterLimitMarker"
    );
    assert_eq!(git(&remote, &["rev-parse", "HEAD^"]), before);
    assert_eq!(
        git(&remote, &["rev-parse", "HEAD"]),
        git(&checkout, &["rev-parse", "HEAD"])
    );
    assert_eq!(sync(&f.vault, &id).unwrap().pushed_commits, 0);
}

#[test]
fn second_device_creates_topic_and_note_in_synced_github_folder_without_local_checkout() {
    let f = Fixture::new();
    let (id, _checkout) = f.connect();
    let repo = super::lookup(&f.vault, &id).unwrap();

    // Simulate Bandito Cloud sync from Device 1 -> Device 2 (no local git checkout).
    let snap1 = f.vault.snapshot().unwrap();
    let files1 = crate::cloud::storage::read_workspace_files(f.vault.root()).unwrap();
    let map_key = format!(".bandito/linked-maps/{id}.json");
    assert!(
        files1.contains_key(&map_key),
        "linked map file must be included in synced workspace files"
    );

    let dir2 = tempfile::tempdir().unwrap();
    let vault2 = Vault::open(dir2.path()).unwrap();
    let expected2 = vault2.snapshot().unwrap();
    crate::cloud::storage::apply_payload(vault2.root(), &expected2, snap1, files1).unwrap();
    assert!(
        !super::checkout::checkout_path(&vault2, &repo.slug)
            .unwrap()
            .exists(),
        "second device should not have a local git checkout"
    );

    // Creating a subfolder inside the synced GitHub-linked root topic must succeed cleanly!
    let child = super::create_folder(
        &vault2,
        "WindowsIdeas",
        "GitHub",
        "📁",
        false,
        Some(&repo.root_topic_id),
    )
    .unwrap();
    assert_eq!(
        child.parent_id.as_deref(),
        Some(repo.root_topic_id.as_str())
    );

    // Creating a note inside that new folder must also succeed and queue cleanly in outbox!
    let (created_note, queued_repo) = super::save_note(
        &vault2,
        &child.id,
        NoteEdit::Create {
            title: "Draft",
            body: "Created on Device 2 without checkout",
            source: "Test",
        },
    )
    .unwrap();
    assert_eq!(queued_repo.as_deref(), Some(id.as_str()));
    assert_eq!(created_note.topic_id, child.id);
    assert_eq!(
        vault2
            .search("Created on Device 2 without checkout", None)
            .unwrap()
            .len(),
        1
    );

    let repo2 = super::lookup(&vault2, &id).unwrap();
    assert_eq!(repo2.status, "pending");
    assert!(repo2.last_error.is_none());
    let map2 = super::load_map(&vault2, &id).unwrap();
    assert!(map2.draft_folders.contains("WindowsIdeas"));
    assert_eq!(map2.outbox.len(), 1);

    // Even if a map file is missing (legacy synced vault), creating a regular topic must not fail with META_ERROR.
    fs::remove_file(vault2.root().join(&map_key)).unwrap();
    super::edits::invalidate(&vault2).unwrap();
    let regular =
        super::create_folder(&vault2, "Standalone", "Мои темы", "📝", false, None).unwrap();
    assert_eq!(regular.title, "Standalone");
}

#[test]
fn deleting_repo_root_requires_disconnect_even_without_map() {
    let f = Fixture::new();
    let (id, _) = f.connect();
    let root = super::lookup(&f.vault, &id).unwrap().root_topic_id;
    let check = || {
        assert_eq!(
            super::edits::remove_folder(&f.vault, &root).unwrap_err(),
            "Чтобы удалить связанную папку, сначала отключите репозиторий в «Связях»."
        );
        assert!(f.vault.get_topic(&root).unwrap().is_some());
    };
    check();
    fs::remove_file(f.vault.root().join(super::map_rel(&id).unwrap())).unwrap();
    check();
}

#[test]
fn deleting_linked_subtree_only_publishes_mapped_deletions() {
    let f = Fixture::new();
    let vault = &f.vault;
    write(&f.peer, "20-projects/Тест.md", "DeleteThisMarker");
    write(&f.peer, "20-projects-other/keep.md", "KeepThisMarker");
    git(&f.peer, &["add", "."]);
    git(&f.peer, &["commit", "-m", "More folders"]);
    git(&f.peer, &["push"]);
    let (id, checkout) = f.connect();
    let initial = super::load_map(vault, &id).unwrap();
    let parent = &initial.folder_map["20-projects"];
    let child =
        super::create_folder(vault, "Черновики", "GitHub", "", false, Some(parent)).unwrap();
    super::save_note_deferred(
        vault,
        &child.id,
        NoteEdit::Create {
            title: "Draft",
            body: "DraftToDelete",
            source: "Test",
        },
    )
    .unwrap();
    let file = &initial.file_map[README];
    super::save_note_deferred(
        vault,
        &file.topic_id,
        NoteEdit::Update {
            id: &file.note_id,
            body: "EditedBeforeRemoval",
        },
    )
    .unwrap();

    assert_eq!(
        super::edits::remove_folder(vault, parent).unwrap(),
        Some(id.clone())
    );
    let map = super::load_map(vault, &id).unwrap();
    assert_eq!(map.outbox.len(), 1);
    assert!(map.draft_folders.is_empty());
    assert!(vault.get_topic(&child.id).unwrap().is_none());
    for path in ["20-projects", "20-projects/own", "20-projects/own/app"] {
        assert!(!map.folder_map.contains_key(path));
        assert!(vault
            .get_topic(&initial.folder_map[path])
            .unwrap()
            .is_none());
    }
    assert!(!map.file_map.contains_key(README));
    assert!(map.file_map.contains_key("20-projects-other/keep.md"));
    for text in ["DraftToDelete", "EditedBeforeRemoval", "DeleteThisMarker"] {
        assert!(vault.search(text, None).unwrap().is_empty());
    }
    let result = sync(vault, &id).unwrap();
    assert_eq!(result.pushed_commits, 1);
    assert_eq!(result.created_topics, 0);
    assert!(!checkout.join("20-projects").exists());
    assert_eq!(
        git(&f.remote(), &["ls-tree", "HEAD", "--", "20-projects"]),
        ""
    );
    assert_eq!(
        git(&f.remote(), &["show", "HEAD:20-projects-other/keep.md"]),
        "KeepThisMarker"
    );
    assert!(super::load_map(vault, &id).unwrap().outbox.is_empty());
}

#[test]
fn second_device_deletion_roundtrips_through_cloud_and_syncs_on_checkout_owner() {
    let f = Fixture::new();
    let (id, checkout) = f.connect();
    let dir = tempfile::tempdir().unwrap();
    let second = Vault::open(dir.path()).unwrap();
    let transfer = |from: &Vault, to: &Vault| {
        crate::cloud::storage::apply_payload(
            to.root(),
            &to.snapshot().unwrap(),
            from.snapshot().unwrap(),
            crate::cloud::storage::read_workspace_files(from.root()).unwrap(),
        )
        .unwrap();
    };
    transfer(&f.vault, &second);
    let map = super::load_map(&second, &id).unwrap();
    let parent = &map.folder_map["20-projects"];
    super::edits::remove_folder(&second, parent).unwrap();
    assert!(second.get_topic(parent).unwrap().is_none());
    assert!(second
        .search("InitialProjectMarker", None)
        .unwrap()
        .is_empty());
    let repo = super::lookup(&second, &id).unwrap();
    assert_eq!(repo.status, "pending");
    assert_eq!(repo.note_count, 2);
    assert_eq!(repo.topic_count, 2);
    assert!(!super::checkout_path(&second, &repo.slug).unwrap().exists());
    assert!(checkout.join(README).exists());
    let pending = super::load_map(&second, &id).unwrap();
    assert!(!pending.file_map.contains_key(README));
    assert_eq!(pending.outbox.len(), 1);
    transfer(&second, &f.vault);
    assert_eq!(sync(&f.vault, &id).unwrap().pushed_commits, 1);
    assert!(!checkout.join(README).exists());
    assert!(checkout.join(HELLO).exists());
    assert_eq!(sync(&f.vault, &id).unwrap().pushed_commits, 0);
    assert!(f.vault.get_topic(parent).unwrap().is_none());
}

#[test]
fn linked_folder_deletion_preserves_dirty_checkout_and_pending_intent() {
    let f = Fixture::new();
    let (id, checkout) = f.connect();
    let map = super::load_map(&f.vault, &id).unwrap();
    write(&checkout, HELLO, "independent work");
    super::edits::remove_folder(&f.vault, &map.folder_map["00-inbox"]).unwrap();
    assert!(sync(&f.vault, &id).is_err());
    assert_eq!(
        fs::read_to_string(checkout.join(HELLO)).unwrap(),
        "independent work"
    );
    assert_eq!(super::load_map(&f.vault, &id).unwrap().outbox.len(), 1);
    git(&checkout, &["restore", "--", HELLO]);
    assert_eq!(sync(&f.vault, &id).unwrap().pushed_commits, 1);
}

#[test]
fn deleting_folder_with_placeholder_survives_retries_and_keeps_other_files() {
    let f = Fixture::new();
    let rel = "draft[1]/remove.md";
    write(&f.peer, rel, "RemoveMarker");
    write(&f.peer, "draft1/remove.md", "KeepMarker");
    write(&f.peer, "draft[1]/empty/.gitkeep", "placeholder");
    git(&f.peer, &["add", "."]);
    git(&f.peer, &["commit", "-m", "Seed sparse directories"]);
    git(&f.peer, &["push"]);
    let (id, checkout) = f.connect();
    let map = super::load_map(&f.vault, &id).unwrap();
    let topic = &map.folder_map["draft[1]"];
    super::edits::remove_folder(&f.vault, topic).unwrap();
    // Simulate interruption between git rm and commit.
    git(&checkout, &["--literal-pathspecs", "rm", "--", rel]);
    assert_eq!(sync(&f.vault, &id).unwrap().pushed_commits, 1);
    assert_eq!(sync(&f.vault, &id).unwrap().pushed_commits, 0);
    assert!(f.vault.get_topic(topic).unwrap().is_none());
    let map = super::load_map(&f.vault, &id).unwrap();
    assert!(!map.folder_map.contains_key("draft[1]"));
    assert!(!map.folder_map.contains_key("draft[1]/empty"));
    assert_eq!(
        git(&f.remote(), &["show", "HEAD:draft[1]/empty/.gitkeep"]),
        "placeholder"
    );
    assert_eq!(
        git(&f.remote(), &["show", "HEAD:draft1/remove.md"]),
        "KeepMarker"
    );
    git(&f.peer, &["pull", "--ff-only"]);
    write(&f.peer, "draft[1]/later.md", "NewRemoteMarker");
    git(&f.peer, &["add", "."]);
    git(&f.peer, &["commit", "-m", "New remote note"]);
    git(&f.peer, &["push"]);
    sync(&f.vault, &id).unwrap();
    assert_eq!(note(&f.vault, "NewRemoteMarker").title, "later");
}
