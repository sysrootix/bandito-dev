//! File locks have stable names because config writes atomically replace inodes.
use anyhow::{ensure, Result};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

fn open_regular(path: &Path, lock: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(lock).create(lock);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(not(unix))]
    if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return Err(io::Error::other("unexpected symbolic link"));
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("expected regular file"));
    }
    Ok(file)
}

pub(crate) fn read(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    open_regular(path, false)?.read_to_string(&mut text)?;
    Ok(text)
}

pub(crate) fn lock(path: &Path) -> Result<File> {
    let file = open_regular(path, true)?;
    file.lock()?;
    Ok(file)
}

pub(crate) fn replace(
    path: &Path,
    bytes: &[u8],
    permissions: Option<std::fs::Permissions>,
) -> Result<()> {
    let parent = path.parent().expect("config path has a parent");
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    if let Some(permissions) = permissions {
        ensure!(!permissions.readonly(), "config is read-only");
        tmp.as_file().set_permissions(permissions)?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}
