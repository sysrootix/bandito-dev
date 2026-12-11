//! Note attachments are scoped to an existing topic. Hold directory handles so a
//! renamed directory or a symlink in a restored vault cannot redirect the operation.
use super::{with_services, Result, Shared};
use bandito_core::VaultFileGuard;
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use serde::Serialize;
use std::{
    fs::File,
    io::{ErrorKind, Read, Write},
    path::Path,
};
use tauri::{ipc::Response, State};

const LIMIT: u64 = 50 * 1024 * 1024;
const TOO_LARGE: &str = "Максимальный размер вложения — 50 МБ.";
const UNAVAILABLE: &str = "Вложение недоступно в этой папке.";
const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "mp4", "mov", "webm", "pdf", "doc", "docx", "odt", "rtf",
    "txt", "md", "xlsx", "xls", "csv", "ppt", "pptx", "zip", "7z", "rar", "tar", "gz",
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Attachment {
    filename: String,
    display_name: String,
    relative_path: String,
    kind: &'static str,
    size_bytes: usize,
}

fn component(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn directory(root: &Path, topic: &str, create: bool) -> Result<Dir> {
    if !component(topic) {
        return Err(UNAVAILABLE.into());
    }
    let topic = Dir::open_ambient_dir(root, cap_std::ambient_authority())
        .and_then(|d| d.open_dir_nofollow("topics"))
        .and_then(|d| d.open_dir_nofollow(topic))
        .map_err(|_| UNAVAILABLE)?;
    if !topic
        .symlink_metadata("topic.yaml")
        .is_ok_and(|m| m.is_file())
    {
        return Err(UNAVAILABLE.into());
    }
    if create {
        match topic.create_dir("attachments") {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(UNAVAILABLE.into()),
            _ => {}
        }
    }
    topic
        .open_dir_nofollow("attachments")
        .map_err(|_| UNAVAILABLE.into())
}

fn bounded_read(file: File) -> Result<Vec<u8>> {
    let meta = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !meta.is_file() {
        return Err(UNAVAILABLE.into());
    }
    if meta.len() > LIMIT {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() as u64 > LIMIT {
        return Err(TOO_LARGE.into());
    }
    Ok(bytes)
}

fn extension(path: &Path) -> Result<String> {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if EXTENSIONS.contains(&ext.as_str()) {
        Ok(ext)
    } else {
        Err("Этот формат вложений не поддерживается.".into())
    }
}

fn save(root: &Path, topic: &str, source: &Path) -> Result<Attachment> {
    let ext = extension(source)?;
    let stem: String = source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let bytes =
        bounded_read(File::open(source).map_err(|_| "Не удалось прочитать выбранный файл.")?)?;
    let _guard = VaultFileGuard::acquire(root).map_err(|_| UNAVAILABLE)?;
    let dir = directory(root, topic, true)?;
    let filename = format!("{stem}-{:016x}.{ext}", rand::random::<u64>());
    let mut file = dir
        .open_with(&filename, OpenOptions::new().write(true).create_new(true))
        .map_err(|_| "Не удалось создать вложение.")?;
    if file
        .write_all(&bytes)
        .and_then(|()| file.sync_all())
        .is_err()
    {
        drop(file);
        let _ = dir.remove_file(&filename);
        return Err("Не удалось сохранить вложение.".into());
    }
    let kind = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" => "image",
        "mp4" | "mov" | "webm" => "video",
        _ => "file",
    };
    Ok(Attachment {
        display_name: source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        relative_path: format!("topics/{topic}/attachments/{filename}"),
        filename,
        kind,
        size_bytes: bytes.len(),
    })
}

fn read(root: &Path, topic: &str, filename: &str) -> Result<Vec<u8>> {
    if !component(filename) {
        return Err(UNAVAILABLE.into());
    }
    extension(Path::new(filename))?;
    let _guard = VaultFileGuard::acquire(root).map_err(|_| UNAVAILABLE)?;
    let dir = directory(root, topic, false)?;
    let mut opts = OpenOptions::new();
    opts.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NONBLOCK);
    }
    let file = dir
        .open_with(filename, &opts)
        .map_err(|_| UNAVAILABLE)?
        .into_std();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata().map_err(|_| UNAVAILABLE)?.nlink() != 1 {
            return Err(UNAVAILABLE.into());
        }
    }
    bounded_read(file)
}

#[tauri::command]
pub(super) async fn pick_and_save_attachment(
    state: State<'_, Shared>,
    topic_id: String,
) -> Result<Option<Attachment>> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Прикрепить файл, фото или видео")
        .add_filter("Вложения", EXTENSIONS)
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    with_services(state, move |s| {
        save(s.vault.root(), &topic_id, file.path()).map(Some)
    })
    .await
}

#[tauri::command]
pub(super) async fn read_attachment_preview(
    state: State<'_, Shared>,
    topic_id: String,
    filename: String,
) -> Result<Response> {
    with_services(state, move |s| {
        read(s.vault.root(), &topic_id, &filename).map(Response::new)
    })
    .await
}

#[tauri::command]
pub(super) async fn download_attachment(
    state: State<'_, Shared>,
    topic_id: String,
    filename: String,
) -> Result<()> {
    if !component(&filename) {
        return Err(UNAVAILABLE.into());
    }
    let Some(dest) = rfd::AsyncFileDialog::new()
        .set_title("Сохранить вложение")
        .set_file_name(&filename)
        .save_file()
        .await
    else {
        return Ok(());
    };
    with_services(state, move |s| {
        let bytes = read(s.vault.root(), &topic_id, &filename)?;
        let path = dest.path();
        let failed = "Не удалось сохранить копию файла.";
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(failed)?).map_err(|_| failed)?;
        tmp.write_all(&bytes)
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(|_| failed)?;
        tmp.persist(path).map_err(|_| failed)?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn copies_are_unique_confined_and_limited() {
        let root = tempfile::tempdir().unwrap();
        let vault = bandito_core::Vault::open(root.path()).unwrap();
        let topic = vault.create_topic("lab", "Test", "Test").unwrap();
        let files = tempfile::tempdir().unwrap();
        let src = files.path().join("фото (1).PNG");
        fs::write(&src, b"first").unwrap();
        let first = save(root.path(), &topic.id, &src).unwrap();
        fs::write(&src, b"second").unwrap();
        let second = save(root.path(), &topic.id, &src).unwrap();
        assert_ne!(first.filename, second.filename);
        assert_eq!(first.kind, "image");
        assert_eq!(read(root.path(), "lab", &first.filename).unwrap(), b"first");
        assert!(read(root.path(), "lab", "../file.png").is_err());
        assert!(read(root.path(), "../lab", &first.filename).is_err());
        assert!(save(root.path(), "absent", &src).is_err());
        File::create(&src).unwrap().set_len(LIMIT + 1).unwrap();
        assert_eq!(save(root.path(), "lab", &src).err().unwrap(), TOO_LARGE);
        #[cfg(unix)]
        {
            let dir = root.path().join("topics/lab/attachments");
            std::os::unix::fs::symlink(&src, dir.join("link.png")).unwrap();
            assert!(read(root.path(), "lab", "link.png").is_err());
            fs::rename(&dir, dir.with_extension("old")).unwrap();
            std::os::unix::fs::symlink(files.path(), &dir).unwrap();
            fs::write(&src, b"external").unwrap();
            assert!(save(root.path(), "lab", &src).is_err());
            assert!(read(root.path(), "lab", "фото (1).PNG").is_err());
        }
    }
}
