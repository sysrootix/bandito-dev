//! Use the existing transaction lock to coordinate legacy metadata migration.
//! Prepare the local Git exclusions before making the new path visible.
use crate::{storage, transaction::sync_dir};
use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

fn directory(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(meta.is_dir(), "expected a directory: {}", path.display());
            Ok(true)
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn regular_file(dir: &Path, relative: &str) -> Result<PathBuf> {
    let path = storage::path(dir, Path::new(relative))?;
    match fs::symlink_metadata(&path) {
        Ok(meta) => ensure!(
            meta.is_file(),
            "expected a regular file: {}",
            path.display()
        ),
        Err(err) if err.kind() == ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    Ok(path)
}

// A directory rename preserves unrelated entries without dereferencing links.
// Validate only names the application opens as its own state.
fn validate_legacy(dir: &Path) -> Result<()> {
    for name in ["secrets", "index.db-trash"] {
        directory(&dir.join(name))?;
    }
    for name in [
        "settings.json",
        "cloud-session.json",
        "calendars.json",
        "secret.key",
        "secrets/master.key",
        "secrets/secrets.enc.json",
        "secrets/.secrets.lock",
        "index.db",
        "index.db-journal",
        "index.db-wal",
        "index.db-shm",
        "index.db-undo",
        "index.db-cloud-lock",
        "index.db-granola-lock",
        "index.db-folder-import-lock",
    ] {
        regular_file(dir, name)?;
    }
    Ok(())
}

fn protect_local_files(dir: &Path) -> Result<()> {
    let path = regular_file(dir, ".gitignore")?;
    let original = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => Vec::new(),
        Err(err) => return Err(err.into()),
    };
    // Keep custom rules byte-for-byte, including comments and non-UTF8 patterns.
    // Last-match wins in Git, so install the protective block after custom rules.
    const RULES: &[u8] = b"/.gitignore\n/index.db*\n/cloud-session.json\n/cloud-sync.key\n/tombstones.json\n/password-lock.json\n/owner-email.txt\n/calendars.json\n/google-accounts.json\n/linked-repos.json\n/linked/\n/linked-maps/\n/secrets/\n/secret.key\n*.key\n";
    if original.ends_with(RULES) {
        return Ok(());
    }
    let mut file = tempfile::Builder::new()
        .prefix("index.db-tmp-")
        .tempfile_in(dir)?;
    file.write_all(&original)?;
    if !original.is_empty() && !original.ends_with(b"\n") {
        file.write_all(b"\n")?;
    }
    file.write_all(RULES)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    sync_dir(dir)
}

/// Open the metadata directory, moving pre-rename vaults in place. An existing
/// .bandito always wins, even if a Git checkout has also restored .kora.
pub fn prepare_metadata(root: &Path) -> Result<()> {
    let current = root.join(".bandito");
    let legacy = root.join(".kora");
    loop {
        if directory(&current)? {
            return protect_local_files(&current);
        }
        if !directory(&legacy)? {
            fs::create_dir_all(root)?;
            match fs::create_dir(&current) {
                Ok(()) => {
                    sync_dir(root)?;
                    return protect_local_files(&current);
                }
                Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err.into()),
            }
        }

        let lock_path = regular_file(&legacy, "index.db-lock")?;
        let lock = match File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
        {
            Ok(lock) => lock,
            // Another opener moved the old directory between the two lookups.
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        lock.lock()?;
        if !directory(&legacy)? {
            continue;
        }
        if directory(&current)? {
            return protect_local_files(&current);
        }
        validate_legacy(&legacy)?;
        protect_local_files(&legacy)?;
        #[cfg(windows)]
        {
            // Windows refuses to move a directory with any open child handle.
            drop(lock);
            move_windows(root, &current)?;
        }
        #[cfg(not(windows))]
        fs::rename(&legacy, &current).context("could not rename .kora to .bandito")?;
        return sync_dir(root);
    }
}

#[cfg(windows)]
fn move_windows(root: &Path, current: &Path) -> Result<()> {
    use std::{
        io,
        os::windows::ffi::OsStrExt,
        time::{Duration, Instant},
    };

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(existing: *const u16, destination: *const u16) -> i32;
    }

    // canonicalize supplies an absolute, verbatim path, including for long names.
    let root = root.canonicalize()?;
    let wide = |name: &str| {
        root.join(name)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<u16>>()
    };
    let old = wide(".kora");
    let new = wide(".bandito");
    let started = Instant::now();
    loop {
        // Both UTF-16 buffers are NUL-terminated and live through the call.
        // MoveFileW fails if the target already exists.
        if unsafe { MoveFileW(old.as_ptr(), new.as_ptr()) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if directory(current)? {
            return protect_local_files(current);
        }
        // Another opener may still hold the legacy transaction lock while checking
        // the old state. Give it time to close without reacquiring a child handle.
        if !matches!(error.raw_os_error(), Some(5 | 32))
            || started.elapsed() >= Duration::from_secs(2)
        {
            return Err(error).context("could not rename .kora to .bandito");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
