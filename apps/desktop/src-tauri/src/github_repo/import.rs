//! Pull committed Markdown into the linked topic tree. A missing directory
//! entry alone never authorizes deleting a note from the vault.
use super::{
    digest, git, history, FileEntry, LinkedRepo, LinkedRepoSyncResult, RepoMap, Result, MAX_FILES,
};
use crate::cloud::storage::safe_path;
use anyhow::Context;
use bandito_core::{brain_section_title, model::Note, private_folder_name, LinkedImport, Vault};
use history::FileDates;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Component, Path},
    time::SystemTime,
};

const MAX_BYTES: u64 = 512 * 1024;
const MAX_DEPTH: usize = 7;

fn safe_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.contains(char::REPLACEMENT_CHARACTER)
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && !name.to_ascii_lowercase().split('.').any(|s| s == "sops")
}

pub(super) fn allowed_dir(rel: &Path) -> bool {
    if rel.as_os_str().is_empty() {
        return true;
    }
    rel.components().count() <= MAX_DEPTH
        && rel.components().all(|component| {
            let Component::Normal(name) = component else {
                return false;
            };
            let Some(name) = name.to_str() else {
                return false;
            };
            safe_name(name)
                && !["bin", "assets", "node_modules", "target", "dist", "secrets"]
                    .iter()
                    .any(|skip| name.eq_ignore_ascii_case(skip))
        })
}

pub(super) fn allowed_file(rel: &Path) -> bool {
    rel.parent().is_some_and(allowed_dir)
        && rel
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| !s.trim().is_empty())
        && rel
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(safe_name)
        && rel
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn without_frontmatter(text: &str) -> (&str, &str) {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if first.trim_end_matches(['\r', '\n']) == "---" {
        let mut end = first.len();
        for line in lines {
            end += line.len();
            if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
                return text.split_at(end);
            }
        }
    }
    ("", text)
}

fn split_heading(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start_matches(['\r', '\n']);
    let (first, body) = text.split_once('\n').unwrap_or((text, ""));
    let title = first.strip_prefix("# ")?.trim();
    if title.is_empty() {
        return None;
    }
    let body = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
        .unwrap_or(body);
    Some((title, body))
}

pub(super) fn note_digest(note: &Note) -> String {
    // Explicit field lengths also distinguish bodies and titles containing NUL.
    let mut bytes = (note.title.len() as u64).to_be_bytes().to_vec();
    bytes.extend_from_slice(note.title.as_bytes());
    bytes.extend_from_slice(note.body.as_bytes());
    digest(&bytes)
}

pub(super) fn render_note(note: &Note, previous: Option<&str>) -> String {
    let (frontmatter, old_body) = without_frontmatter(previous.unwrap_or_default());
    let newline = if previous.is_some_and(|p| p.contains("\r\n")) {
        "\r\n"
    } else {
        "\n"
    };
    let mut text = frontmatter.to_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(newline);
    }
    if previous.is_none() || split_heading(old_body).is_some() {
        text.push_str("# ");
        text.push_str(&note.title);
        text.push_str(newline);
        text.push_str(newline);
    }
    text.push_str(&note.body);
    if !text.ends_with('\n') && previous.is_none_or(|old| old.ends_with('\n')) {
        text.push_str(newline);
    }
    text
}

// Open each directory relative to its already opened parent. A concurrently
// replaced symlink cannot redirect this read outside the checkout.
#[cfg(unix)]
fn open_regular(root: &Path, rel: &Path) -> Option<File> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{
                ffi::OsStrExt,
                fs::{MetadataExt, OpenOptionsExt},
            },
        },
    };
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(root)
        .ok()?;
    let mut components = rel.components().peekable();
    while let Some(Component::Normal(name)) = components.next() {
        let name = CString::new(name.as_bytes()).ok()?;
        let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK;
        if components.peek().is_some() {
            flags |= libc::O_DIRECTORY;
        }
        // SAFETY: both arguments stay valid until openat returns. Ownership of
        // each successful descriptor is transferred exactly once to File.
        let fd = unsafe { libc::openat(file.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return None;
        }
        file = unsafe { File::from_raw_fd(fd) };
    }
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.nlink() == 1 && meta.len() <= MAX_BYTES).then_some(file)
}

#[cfg(windows)]
fn open_regular(root: &Path, rel: &Path) -> Option<File> {
    use std::{
        ffi::c_void,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    #[repr(C)]
    #[derive(Default)]
    struct FileStandardInfo {
        allocation_size: i64,
        end_of_file: i64,
        number_of_links: u32,
        delete_pending: u8,
        directory: u8,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut c_void,
            class: i32,
            buffer: *mut c_void,
            size: u32,
        ) -> i32;
        fn GetFinalPathNameByHandleW(
            handle: *mut c_void,
            buffer: *mut u16,
            size: u32,
            flags: u32,
        ) -> u32;
    }
    let path = safe_path(root, rel).ok()?;
    let file = File::options()
        .read(true)
        .custom_flags(0x00200000)
        .open(&path)
        .ok()?;
    let meta = file.metadata().ok()?;
    let mut info = FileStandardInfo::default();
    let mut final_path = vec![0u16; 32768];
    // Both calls query the actual handle, even if its path was replaced.
    let valid = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            1,
            (&mut info as *mut FileStandardInfo).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            final_path.as_mut_ptr(),
            final_path.len() as u32,
            0,
        )
    } as usize;
    if valid == 0 || len == 0 || len >= final_path.len() {
        return None;
    }
    let actual = std::path::PathBuf::from(String::from_utf16(&final_path[..len]).ok()?);
    (meta.is_file()
        && info.number_of_links == 1
        && meta.len() <= MAX_BYTES
        && actual == root.canonicalize().ok()?.join(rel))
    .then_some(file)
}

fn read_markdown(dir: &Path, relative: &Path) -> anyhow::Result<Option<(String, SystemTime)>> {
    if safe_path(dir, relative).is_err() {
        return Ok(None);
    }
    let Some(file) = open_regular(dir, relative) else {
        return Ok(None);
    };
    let modified = file.metadata()?.modified()?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES
        || bytes
            .iter()
            .any(|&b| b < 32 && !matches!(b, b'\t' | b'\n' | b'\r'))
    {
        return Ok(None);
    }
    Ok(String::from_utf8(bytes).ok().map(|text| (text, modified)))
}

fn folder(
    edit: &mut LinkedImport<'_>,
    map: &mut RepoMap,
    repo: &LinkedRepo,
    created: &mut usize,
    rel: &Path,
) -> anyhow::Result<String> {
    let key = rel.to_str().context("invalid folder")?;
    let root = key.is_empty();
    let parent = if root {
        None
    } else {
        Some(folder(
            edit,
            map,
            repo,
            created,
            rel.parent().context("missing parent")?,
        )?)
    };
    let name = if root {
        repo.slug.as_str()
    } else {
        rel.file_name()
            .and_then(|s| s.to_str())
            .context("invalid folder")?
    };
    let title = if !root && rel.components().count() == 1 {
        brain_section_title(name).unwrap_or(name)
    } else {
        name
    };
    let existing = map.folder_map.get(key);
    let id = match existing {
        Some(id) => id.clone(),
        None => edit.vacant_folder_id(&format!(
            "gh-{}",
            digest(format!("{}\0folder\0{key}", repo.id).as_bytes())
        ))?,
    };
    if edit.ensure_folder(
        &id,
        title,
        parent.as_deref(),
        existing.is_none() && private_folder_name(name),
        existing.is_none(),
    )? {
        *created += 1;
    }
    // A new Markdown note can bring a previously removed directory back.
    map.removed_folders.remove(key);
    map.folder_map.insert(key.into(), id.clone());
    Ok(id)
}

fn conflict(path: &str) -> anyhow::Error {
    anyhow::anyhow!("«{path}» изменён и в памяти, и в GitHub. Сохраните нужную версию в GitHub и повторите синхронизацию.")
}

#[derive(Clone, Copy, PartialEq)]
enum TreeEntry {
    Folder,
    MarkdownCandidate,
    Other,
}

fn missing_in_checkout(dir: &Path, rel: &Path) -> bool {
    safe_path(dir, rel).is_ok_and(|path| {
        fs::symlink_metadata(path).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
    })
}

pub(super) fn pull_repo_into_vault(
    vault: &Vault,
    dir: &Path,
    map: &mut RepoMap,
    result: &mut LinkedRepoSyncResult,
) -> Result<()> {
    import_with_limit(vault, dir, map, result, MAX_FILES)
}

fn import_with_limit(
    vault: &Vault,
    dir: &Path,
    map: &mut RepoMap,
    result: &mut LinkedRepoSyncResult,
    limit: usize,
) -> Result<()> {
    let mut entries = BTreeMap::new();
    let mut dirty = HashSet::new();
    // A new GitHub repository can have an unborn branch. Never infer
    // deletions when a previously linked repository loses its HEAD.
    let has_head = git(dir, &["rev-parse", "--verify", "HEAD"]).is_ok();
    if has_head {
        let listing = git(dir, &["ls-tree", "-r", "-t", "-z", "--full-tree", "HEAD"])?;
        for record in listing.split_terminator('\0') {
            let (header, path) = record.split_once('\t').ok_or("Некорректный ответ Git.")?;
            entries.insert(
                path.to_owned(),
                if header.starts_with("040000 tree ") {
                    TreeEntry::Folder
                } else if header.starts_with("100644 blob ") || header.starts_with("100755 blob ") {
                    TreeEntry::MarkdownCandidate
                } else {
                    TreeEntry::Other
                },
            );
        }
        let changed = git(
            dir,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--name-only",
                "-z",
                "HEAD",
                "--",
            ],
        )?;
        dirty.extend(changed.split_terminator('\0').map(str::to_owned));
    } else if !map.file_map.is_empty() || git(dir, &["rev-list", "--all", "--count"])?.trim() != "0"
    {
        return Err("В связанном репозитории отсутствует текущий коммит.".into());
    }
    let file_dates = if has_head {
        history::file_dates(dir, |path| {
            entries.get(path) == Some(&TreeEntry::MarkdownCandidate)
                && allowed_file(Path::new(path))
        })
        .unwrap_or_default()
    } else {
        Default::default()
    };
    let repo_id = result.repo.id.clone();
    let mut next = map.clone();
    let mut root_topic_id = String::new();
    let (mut imported, mut updated, mut removed, mut created) = (0, 0, 0, 0);

    vault
        .edit_linked_repo(&repo_id, |edit| {
            root_topic_id = folder(edit, &mut next, &result.repo, &mut created, Path::new(""))?;
            next.removed_folders
                .retain(|path| entries.get(path) == Some(&TreeEntry::Folder));
            // Git can track directories whose only children are attachments or
            // placeholders. Keep those folders even in a sparse checkout.
            let folders = entries.iter().filter(|(raw, kind)| {
                **kind == TreeEntry::Folder
                    && !map.removed_folders.contains(*raw)
                    && allowed_dir(Path::new(raw))
                    && safe_path(dir, Path::new(raw)).is_ok()
            });
            for (raw, _) in folders.take(limit) {
                folder(edit, &mut next, &result.repo, &mut created, Path::new(raw))?;
            }
            // Compare against the full commit tree, independent of limits,
            // unsupported blob types, dirty entries or failed checkout reads.
            for (raw, entry) in &map.file_map {
                let rel = Path::new(raw);
                if !has_head
                    || entries.contains_key(raw)
                    || dirty.contains(raw)
                    || !allowed_file(rel)
                {
                    continue;
                }
                if !missing_in_checkout(dir, rel) {
                    continue;
                }
                if let Some(note) = edit.note(&entry.topic_id, &entry.note_id)? {
                    if note_digest(&note) != entry.note_sha256 {
                        return Err(conflict(raw));
                    }
                    edit.remove_note(&entry.topic_id, &entry.note_id)?;
                    removed += 1;
                }
                next.file_map.remove(raw);
            }
            let mut count = 0;
            // Reserve the budget for previously mapped files first. Adding
            // earlier names must never displace an existing association.
            let files = entries
                .iter()
                .filter(|(raw, _)| map.file_map.contains_key(*raw))
                .chain(
                    entries
                        .iter()
                        .filter(|(raw, _)| !map.file_map.contains_key(*raw)),
                );
            for (raw, kind) in files {
                let path = Path::new(raw);
                if *kind != TreeEntry::MarkdownCandidate
                    || dirty.contains(raw)
                    || !allowed_file(path)
                {
                    continue;
                }
                if count == limit
                    || (next.file_map.len() >= limit && !next.file_map.contains_key(raw))
                {
                    break;
                }
                count += 1;
                let Some((text, modified)) = read_markdown(dir, path)? else {
                    continue;
                };
                let content_sha256 = digest(text.as_bytes());
                let existing = next.file_map.get(raw).cloned();
                let unchanged = existing
                    .as_ref()
                    .is_some_and(|e| e.content_sha256 == content_sha256);
                let dates = file_dates.get(raw).cloned().unwrap_or_else(|| {
                    let mut fallback = FileDates::from_mtime(modified);
                    if let Some(previous) = existing.as_ref().and_then(|entry| entry.dates.as_ref())
                    {
                        if unchanged {
                            return previous.clone();
                        }
                        fallback.created.clone_from(&previous.created);
                    }
                    fallback
                });
                if unchanged && existing.as_ref().and_then(|e| e.dates.as_ref()) == Some(&dates) {
                    continue;
                }
                let parent = path.parent().context("missing parent")?;
                let topic_id = folder(edit, &mut next, &result.repo, &mut created, parent)?;
                let note_id = existing
                    .as_ref()
                    .map(|e| e.note_id.clone())
                    .unwrap_or_else(|| {
                        format!(
                            "gh-{}",
                            digest(format!("{topic_id}\0note\0{raw}").as_bytes())
                        )
                    });
                let current = edit.note(&topic_id, &note_id)?;
                if unchanged {
                    // Migrate an old import or a history-only timestamp change.
                    // Preserve an independent local edit and its modification time.
                    if let (Some(entry), Some(mut note)) = (next.file_map.get_mut(raw), current) {
                        let clean = note_digest(&note) == entry.note_sha256;
                        if note.created_at != dates.created
                            || (clean && note.updated_at != dates.updated)
                        {
                            note.created_at.clone_from(&dates.created);
                            if clean {
                                note.updated_at.clone_from(&dates.updated);
                            }
                            edit.put_note(&note, false)?;
                            updated += 1;
                        }
                        entry.dates = Some(dates);
                    }
                    continue;
                }
                let (_, body) = without_frontmatter(&text);
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("invalid filename")?;
                let (title, body) = split_heading(body).unwrap_or((stem, body));
                match (&existing, &current) {
                    (Some(e), Some(n))
                        if e.topic_id == topic_id && note_digest(n) == e.note_sha256 => {}
                    (Some(e), Some(n))
                        if e.topic_id == topic_id
                            && n.title == title
                            && (n.body == body || render_note(n, Some(&text)) == text) =>
                    {
                        let mut note = n.clone();
                        if note.created_at != dates.created || note.updated_at != dates.updated {
                            note.created_at.clone_from(&dates.created);
                            note.updated_at.clone_from(&dates.updated);
                            edit.put_note(&note, false)?;
                            updated += 1;
                        }
                        next.file_map.insert(
                            raw.clone(),
                            FileEntry {
                                topic_id,
                                note_id,
                                content_sha256,
                                note_sha256: note_digest(n),
                                dates: Some(dates),
                            },
                        );
                        continue;
                    }
                    (None, None) => (),
                    _ => return Err(conflict(raw)),
                }
                let note = Note {
                    id: note_id.clone(),
                    topic_id: topic_id.clone(),
                    title: title.into(),
                    body: body.into(),
                    source: current
                        .as_ref()
                        .map(|n| n.source.clone())
                        .unwrap_or_else(|| format!("GitHub · {}", result.repo.slug)),
                    created_at: dates.created.clone(),
                    updated_at: dates.updated.clone(),
                };
                edit.put_note(&note, current.is_none())?;
                if current.is_none() {
                    imported += 1;
                } else {
                    updated += 1;
                }
                next.file_map.insert(
                    raw.clone(),
                    FileEntry {
                        topic_id,
                        note_id,
                        content_sha256,
                        note_sha256: note_digest(&note),
                        dates: Some(dates),
                    },
                );
            }
            if has_head {
                next.draft_folders
                    .retain(|path| !entries.contains_key(path));
                let mut missing: Vec<_> = map
                    .folder_map
                    .iter()
                    .filter(|(raw, _)| {
                        let path = Path::new(raw);
                        !raw.is_empty()
                            && !next.draft_folders.contains(*raw)
                            && !entries.contains_key(*raw)
                            && allowed_dir(path)
                            && missing_in_checkout(dir, path)
                    })
                    .collect();
                missing
                    .sort_by_key(|(raw, _)| std::cmp::Reverse(Path::new(raw).components().count()));
                let ids: Vec<_> = missing.iter().map(|(_, id)| (*id).clone()).collect();
                let removed = edit.prune_empty_folders(&ids)?;
                next.folder_map.retain(|_, id| !removed.contains(id));
            }
            Ok(serde_json::to_string(&next)?)
        })
        .map_err(|e| e.to_string())?;
    *map = next;
    result.repo.root_topic_id = root_topic_id;
    result.imported_notes += imported;
    result.updated_notes += updated;
    result.removed_notes += removed;
    result.created_topics += created;
    Ok(())
}

pub(super) fn detach(
    vault: &Vault,
    id: &str,
    registry: String,
    map: &RepoMap,
    remove_notes: bool,
) -> Result<()> {
    let ids = if remove_notes {
        map.folder_map.values().cloned().collect()
    } else {
        Default::default()
    };
    let mapped: BTreeMap<_, _> = map
        .file_map
        .values()
        .map(|entry| {
            (
                (entry.topic_id.as_str(), entry.note_id.as_str()),
                entry.note_sha256.as_str(),
            )
        })
        .collect();
    vault
        .detach_linked_repo(id, registry, &ids, |note| {
            mapped
                .get(&(note.topic_id.as_str(), note.id.as_str()))
                .is_some_and(|baseline| *baseline == note_digest(note))
        })
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial_result() -> LinkedRepoSyncResult {
        LinkedRepoSyncResult {
            repo: LinkedRepo {
                id: digest(b"owner/repo"),
                slug: "owner/repo".into(),
                remote_url: String::new(),
                local_path: String::new(),
                root_topic_id: String::new(),
                branch: "main".into(),
                note_count: 0,
                topic_count: 0,
                last_synced_at: None,
                last_head: None,
                status: "syncing".into(),
                last_error: None,
            },
            imported_notes: 0,
            updated_notes: 0,
            removed_notes: 0,
            created_topics: 0,
            pushed_commits: 0,
        }
    }

    #[test]
    fn imports_folders_frontmatter_and_stable_heading_changes() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("repo");
        let vault = Vault::open(temp.path().join("vault")).unwrap();
        fs::create_dir_all(dir.join("10-me/empty")).unwrap();
        fs::write(dir.join("10-me/empty/.gitkeep"), "").unwrap();
        let rel = "10-me/report.md";
        let file = dir.join(rel);
        fs::write(
            &file,
            "---\r\ncategory: qa\r\n---\r\n# Первая версия\r\n\r\nПервая строка\r\n",
        )
        .unwrap();
        git(&dir, &["init", "--initial-branch=main"]).unwrap();
        git(&dir, &["add", "."]).unwrap();
        git(&dir, &["commit", "-m", "initial"]).unwrap();
        let mut map = RepoMap::default();
        let mut result = initial_result();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        let empty_id = map.folder_map["10-me/empty"].clone();
        let empty = vault.get_topic(&empty_id).unwrap().unwrap();
        assert!(empty.private_by_default);
        assert_eq!(empty.group, "GitHub");
        let id = map.file_map[rel].note_id.clone();
        fs::write(
            &file,
            "---\r\ncategory: qa\r\n---\r\n# Другая версия\r\n\r\nСвежий текст\r\n",
        )
        .unwrap();
        git(&dir, &["rm", "10-me/empty/.gitkeep"]).unwrap();
        git(&dir, &["add", "."]).unwrap();
        git(&dir, &["commit", "-m", "change"]).unwrap();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        assert!(vault.get_topic(&empty_id).unwrap().is_none());
        let hit = vault.search("Свежий", None).unwrap().remove(0);
        assert_eq!(hit.note_id, id);
        let mut n = vault
            .get_topic(&hit.topic_id)
            .unwrap()
            .unwrap()
            .notes
            .remove(0);
        assert_eq!(n.title, "Другая версия");
        assert_eq!(n.body, "Свежий текст\r\n");
        n.body = "Правка".into();
        assert_eq!(
            render_note(&n, Some(&fs::read_to_string(&file).unwrap())),
            "---\r\ncategory: qa\r\n---\r\n# Другая версия\r\n\r\nПравка\r\n"
        );
        assert_eq!(render_note(&n, Some("plain text\n")), "Правка\n");
        assert_eq!(render_note(&n, Some("plain text")), "Правка");
        // A dirty checkout, a committed binary replacement, and a hard link
        // all keep the old map. Only a genuine committed delete frees it.
        fs::write(&file, "dirty").unwrap();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        assert_eq!(map.file_map[rel].note_id, id);
        fs::write(&file, [0, 1, 2]).unwrap();
        git(&dir, &["commit", "-am", "binary replacement"]).unwrap();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        assert_eq!(map.file_map[rel].note_id, id);
        fs::write(&file, "external payload").unwrap();
        fs::hard_link(&file, temp.path().join("external")).unwrap();
        git(&dir, &["commit", "-am", "hardlink"]).unwrap();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        assert!(vault.search("payload", None).unwrap().is_empty());
        git(&dir, &["rm", rel]).unwrap();
        git(&dir, &["commit", "-m", "remove"]).unwrap();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        assert!(map.file_map.is_empty());
        assert_eq!(result.removed_notes, 1);
        assert_eq!(map.folder_map.len(), 1);
    }

    #[test]
    fn file_limit_retains_existing_links_and_reuses_slots_after_deletion() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("repo");
        let vault = Vault::open(temp.path().join("vault")).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("z.md"), "Original").unwrap();
        git(&dir, &["init", "--initial-branch=main"]).unwrap();
        git(&dir, &["add", "."]).unwrap();
        git(&dir, &["commit", "-m", "initial"]).unwrap();
        let mut result = initial_result();
        let mut map = RepoMap::default();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        let original_id = map.file_map["z.md"].note_id.clone();
        const TEST_LIMIT: usize = 1_055;
        for number in 0..TEST_LIMIT {
            fs::write(dir.join(format!("{number:04}.md")), "Another note").unwrap();
        }
        fs::write(dir.join("z.md"), "ChangedOriginalMarker").unwrap();
        git(&dir, &["add", "."]).unwrap();
        git(&dir, &["commit", "-m", "add notes"]).unwrap();
        import_with_limit(&vault, &dir, &mut map, &mut result, TEST_LIMIT).unwrap();
        assert_eq!(map.file_map.len(), TEST_LIMIT);
        assert_eq!(
            vault.search("ChangedOriginalMarker", None).unwrap()[0].note_id,
            original_id
        );
        assert!(!map.file_map.contains_key("1054.md"));
        git(&dir, &["rm", "0000.md"]).unwrap();
        git(&dir, &["commit", "-m", "free a slot"]).unwrap();
        import_with_limit(&vault, &dir, &mut map, &mut result, TEST_LIMIT).unwrap();
        assert_eq!(map.file_map.len(), TEST_LIMIT);
        assert!(map.file_map.contains_key("1054.md"));
        assert_eq!(map.file_map["z.md"].note_id, original_id);
        fs::write(dir.join("extra.md"), "BeyondOldBudget").unwrap();
        git(&dir, &["add", "."]).unwrap();
        git(&dir, &["commit", "-m", "exceed test budget"]).unwrap();
        pull_repo_into_vault(&vault, &dir, &mut map, &mut result).unwrap();
        assert_eq!(map.file_map.len(), TEST_LIMIT + 1);
        assert!(map.file_map.contains_key("extra.md"));
    }
}
