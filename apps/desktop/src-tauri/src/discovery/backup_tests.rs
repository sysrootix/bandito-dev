use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn created_repository_is_attached_and_retried_without_selecting_it_again() {
    const FIXTURE: &str = "BANDITO_DESKTOP_TEST_CREATE_BACKUP";
    const URL: &str = "https://github.com/fixture/memory.git";
    if let Some(dir) = std::env::var_os(FIXTURE) {
        let dir = PathBuf::from(dir);
        let services = crate::Services {
            unlocked: None,
            default_root: dir.join("vault"),
            vault: bandito_core::Vault::open(dir.join("vault")).unwrap(),
            sync: bandito_sync::SyncEngine::new(dir.join("vault"))
                .with_github_cli(executable("gh")),
        };
        let result = create_backup(&services, "memory").unwrap();
        assert_eq!(result.remote_url, URL);
        assert!(result.status.unwrap().synced);
        assert!(result.sync_error.is_none());
        assert_eq!(
            bandito_core::VaultFileGuard::acquire(services.vault.root())
                .unwrap()
                .backup_settings()
                .unwrap()
                .github_backup_remote
                .as_deref(),
            Some(URL)
        );

        fs::write(dir.join("block-push"), "").unwrap();
        services
            .vault
            .create_note("today", "Second Note", "second", "test")
            .unwrap();
        // Exercise a creation for which the initial upload failed.
        let partial = create_backup(&services, "retry").unwrap();
        assert!(partial.status.is_none() && partial.sync_error.is_some());
        assert_eq!(partial.remote_url, "https://github.com/fixture/retry.git");
        fs::remove_file(dir.join("block-push")).unwrap();
        // A retry uses the stored remote without calling gh repo create again.
        assert!(sync_vault(&services, None).unwrap().synced);
        assert_eq!(
            fs::read_to_string(dir.join("creations")).unwrap(),
            "memory\nretry\n"
        );
        let head = Command::new(std::env::var_os("BANDITO_TEST_REAL_GIT").unwrap())
            .arg("--git-dir")
            .arg(dir.join("retry.git"))
            .args(["show", "main:README.md"])
            .output()
            .unwrap();
        assert!(head.status.success());
        assert!(String::from_utf8_lossy(&head.stdout).contains("Вся моя память"));
        return;
    }

    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let git = which::which("git").unwrap();
    for name in ["memory.git", "retry.git"] {
        assert!(Command::new(&git)
            .args(["init", "--bare", "-b", "main"])
            .arg(root.join(name))
            .output()
            .unwrap()
            .status
            .success());
    }
    for (name, script) in [
        (
            "gh",
            r#"#!/bin/sh
[ "$1 $2 $4" = 'repo create --private' ] || exit 1
printf '%s\n' "$3" >> "$BANDITO_DESKTOP_TEST_CREATE_BACKUP/creations"
printf 'https://github.com/fixture/%s\n' "$3"
"#,
        ),
        (
            "git",
            r#"#!/bin/sh
case " $* " in
  *" push "*) [ ! -f "$BANDITO_DESKTOP_TEST_CREATE_BACKUP/block-push" ] || exit 1 ;;
esac
case " $* " in
  *" ls-remote "*|*" push "*|*" fetch "*)
    case "$*" in *"auth git-credential"*) ;; *) exit 1 ;; esac
    export GIT_ALLOW_PROTOCOL=file
    exec "$BANDITO_TEST_REAL_GIT" -c "url.$BANDITO_DESKTOP_TEST_CREATE_BACKUP/.insteadOf=https://github.com/fixture/" "$@" ;;
esac
exec "$BANDITO_TEST_REAL_GIT" "$@"
"#,
        ),
    ] {
        let path = root.join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let search = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(root.to_path_buf()).chain(std::env::split_paths(&search));
    let run = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "discovery::backup_tests::created_repository_is_attached_and_retried_without_selecting_it_again", "--nocapture"])
            .env(FIXTURE, root).env("BANDITO_TEST_REAL_GIT", git)
            .env("HOME", root).env("PATH", std::env::join_paths(paths).unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    assert!(
        run.status.success(),
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(root.join("creations").exists());
}
