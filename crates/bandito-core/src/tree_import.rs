//! Import a folder as topics while keeping the original Markdown files untouched.
use crate::{
    append_note, empty_topic, model::Topic, storage, topic_slug, transaction, Batch, Vault,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_DEPTH: usize = 6;
const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 512 * 1024;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TreeImportReport {
    pub folder_name: String,
    pub created_topics: usize,
    pub imported_notes: usize,
    pub skipped_duplicates: usize,
    /// Skipped directory trees count once, without inspecting their contents.
    pub skipped_files: usize,
}

const SECTIONS: &[(&str, &str)] = &[
    ("00-inbox", "00 · Входящие"),
    ("10-me", "10 · О себе"),
    ("20-projects", "20 · Проекты"),
    ("30-areas", "30 · Сферы"),
    ("40-knowledge", "40 · Знания"),
    ("50-log", "50 · Журнал"),
    ("60-archive", "60 · Архив"),
    ("80-memory", "80 · Память"),
    ("90-system", "90 · Система"),
];

pub fn brain_section_title(name: &str) -> Option<&'static str> {
    SECTIONS
        .iter()
        .find(|(raw, _)| *raw == name)
        .map(|(_, label)| *label)
}

pub fn private_folder_name(name: &str) -> bool {
    ["10-me", "private", "vault"]
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

fn excluded_dir(name: &str) -> bool {
    name.starts_with('.')
        || ["node_modules", "target", "dist", "bin", "assets"]
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

impl Vault {
    /// The selected directory itself becomes a topic under `root_parent_id`.
    /// Sibling order is deterministic, including which files fit in the budget.
    pub fn import_directory_tree(
        &self,
        source_dir: &Path,
        root_parent_id: Option<&str>,
    ) -> Result<TreeImportReport> {
        // A trailing slash from a native directory picker would otherwise follow a root symlink.
        let source_dir = source_dir.components().collect::<PathBuf>();
        ensure!(
            source_dir.symlink_metadata()?.file_type().is_dir(),
            "select a directory, not a file or symbolic link"
        );
        let source = source_dir.canonicalize()?;
        ensure!(
            !source.starts_with(self.root()) && !self.root().starts_with(&source),
            "source and vault directories overlap"
        );
        let name = source
            .file_name()
            .and_then(|value| value.to_str())
            .context("missing or invalid folder name")?;
        ensure!(!excluded_dir(name), "select a visible content directory");

        let _guard = transaction::lock(self.root())?;
        let private = match root_parent_id {
            Some(id) => storage::inherited_private(self.root(), id)?,
            None => false,
        };
        let mut importer = Import {
            vault_root: self.root(),
            existing: BTreeMap::new(),
            used_ids: storage::RESERVED_TOPIC_IDS
                .into_iter()
                .map(str::to_owned)
                .collect(),
            batch: Batch::default(),
            files_read: 0,
            report: TreeImportReport {
                folder_name: name.to_owned(),
                ..TreeImportReport::default()
            },
        };
        for topic in storage::list_metadata(self.root())? {
            importer.used_ids.insert(topic.id.clone());
            importer
                .existing
                .entry((topic.parent_id.clone(), topic.title.clone()))
                .or_default()
                .push(topic);
        }
        importer.directory(&source, name, root_parent_id, 0, private)?;
        importer.batch.apply(self.root())?;
        Ok(importer.report)
    }
}

struct Import<'a> {
    vault_root: &'a Path,
    existing: BTreeMap<(Option<String>, String), Vec<Topic>>,
    used_ids: BTreeSet<String>,
    batch: Batch,
    files_read: usize,
    report: TreeImportReport,
}

impl Import<'_> {
    fn directory(
        &mut self,
        path: &Path,
        name: &str,
        parent_id: Option<&str>,
        depth: usize,
        inherited_private: bool,
    ) -> Result<()> {
        let section = if depth == 1 {
            brain_section_title(name)
        } else {
            None
        };
        let private = inherited_private || private_folder_name(name);
        let (mut topic, mut changed) = self.match_topic(name, section, parent_id, private)?;
        let mut entries: Vec<_> = fs::read_dir(path)?.collect::<std::io::Result<_>>()?;
        entries.sort_unstable_by_key(|entry| entry.file_name());
        for entry in entries {
            let kind = entry.file_type()?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                self.report.skipped_files += 1;
                continue;
            };
            if kind.is_dir() && depth < MAX_DEPTH && !excluded_dir(name) {
                self.directory(
                    &path,
                    name,
                    Some(&topic.id),
                    depth + 1,
                    topic.private_by_default,
                )?;
            } else if kind.is_file()
                && !name.starts_with('.')
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("md"))
                && self.files_read < MAX_FILES
                && entry.metadata()?.len() <= MAX_BYTES
            {
                self.files_read += 1;
                changed |= self.markdown(&path, &mut topic)?;
            } else {
                self.report.skipped_files += 1;
            }
        }
        if changed {
            // Only metadata belongs in topic.yaml. The note documents are already staged.
            topic.notes.clear();
            self.batch.topic(&topic)?;
        }
        Ok(())
    }

    fn match_topic(
        &mut self,
        name: &str,
        section: Option<&str>,
        parent_id: Option<&str>,
        private: bool,
    ) -> Result<(Topic, bool)> {
        // A literal folder named "00 · Входящие" can sit beside "00-inbox".
        // Remember the distinction even if the sibling appears on a later import.
        let title = section.unwrap_or(name);
        let (own, other) = if section.is_some() {
            ("section-", Some("folder-"))
        } else if SECTIONS.iter().any(|(_, label)| *label == name) {
            ("folder-", Some("section-"))
        } else {
            ("", None)
        };
        let parent_id = parent_id.map(str::to_owned);
        if let Some(candidates) = self
            .existing
            .get_mut(&(parent_id.clone(), title.to_owned()))
        {
            let matched = candidates
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    (!private || t.private_by_default)
                        && other.is_none_or(|prefix| !t.id.starts_with(prefix))
                })
                .min_by_key(|(_, t)| (!t.id.starts_with(own), private != t.private_by_default))
                .map(|(index, _)| index);
            if let Some(index) = matched {
                let id = candidates.remove(index).id;
                let topic =
                    storage::get_topic(self.vault_root, &id)?.context("missing import topic")?;
                return Ok((topic, false));
            }
        }
        let base = format!("{own}{}", topic_slug(name));
        let mut id = base.clone();
        let mut suffix = 2;
        while self.used_ids.contains(&id)
            || self.vault_root.join("topics").join(&id).try_exists()?
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.used_ids.insert(id.clone());
        let mut topic = empty_topic(&id, "Мои темы", title, "folder", private);
        topic.parent_id = parent_id;
        self.report.created_topics += 1;
        Ok((topic, true))
    }

    fn markdown(&mut self, path: &Path, topic: &mut Topic) -> Result<bool> {
        let mut bytes = Vec::new();
        // Enforce the bound even if the file grew after its directory was listed.
        File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        let Some(body) = std::str::from_utf8(&bytes)
            .ok()
            .filter(|_| bytes.len() as u64 <= MAX_BYTES)
        else {
            self.report.skipped_files += 1;
            return Ok(false);
        };
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("invalid filename")?;
        if title.trim().is_empty() {
            self.report.skipped_files += 1;
            return Ok(false);
        }
        if topic
            .notes
            .iter()
            .any(|note| note.title == title && note.body == body)
        {
            self.report.skipped_duplicates += 1;
            return Ok(false);
        }
        let note = append_note(&mut self.batch, topic, title, body, "Импорт из папки")?;
        topic.notes.push(note);
        self.report.imported_notes += 1;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{tempdir, TempDir};

    fn setup() -> Result<(TempDir, Vault, PathBuf)> {
        let workspace = tempdir()?;
        let vault = Vault::open(workspace.path().join("memory"))?;
        let source = workspace.path().join("Моя папка");
        fs::create_dir(&source)?;
        Ok((workspace, vault, source))
    }

    fn write(source: &Path, file: &str, body: impl AsRef<[u8]>) -> Result<()> {
        let path = source.join(file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, body)?;
        Ok(())
    }

    fn topic<'a>(topics: &'a [Topic], parent: Option<&str>, name: &str) -> &'a Topic {
        topics
            .iter()
            .find(|t| t.parent_id.as_deref() == parent && t.title == name)
            .unwrap()
    }

    #[test]
    fn imports_tree_with_root_notes_empty_folders_and_nested_names_verbatim() -> Result<()> {
        let (_workspace, vault, source) = setup()?;
        let markdown = "---\r\nproject: example\r\n---\r\n# Пример\n";
        write(&source, "корень.MD", markdown)?;
        for dir in [
            "00-inbox",
            "10-me",
            "20-projects",
            "30-areas",
            "40-knowledge",
            "50-log",
            "60-archive",
            "80-memory",
            "90-system",
        ] {
            fs::create_dir(source.join(dir))?;
        }
        write(&source, "20-projects/00-inbox/заметка.md", "Один")?;
        write(&source, "30-areas/00-inbox/заметка.md", "Два")?;
        let report = vault.import_directory_tree(&source, Some("today"))?;
        assert_eq!(
            report,
            TreeImportReport {
                folder_name: "Моя папка".into(),
                created_topics: 12,
                imported_notes: 3,
                ..Default::default()
            }
        );
        let topics = vault.list_topics()?;
        let root = topic(&topics, Some("today"), "Моя папка");
        assert_eq!(
            (&*root.notes[0].title, &*root.notes[0].body),
            ("корень", markdown)
        );
        assert_eq!(fs::read_to_string(source.join("корень.MD"))?, markdown);
        assert_eq!(root.id, "моя-папка");
        for label in [
            "00 · Входящие",
            "10 · О себе",
            "20 · Проекты",
            "30 · Сферы",
            "40 · Знания",
            "50 · Журнал",
            "60 · Архив",
            "80 · Память",
            "90 · Система",
        ] {
            assert!(topic(&topics, Some(&root.id), label).notes.is_empty());
        }
        for (section, body) in [("20 · Проекты", "Один"), ("30 · Сферы", "Два")]
        {
            let branch = topic(&topics, Some(&root.id), section);
            let leaf = topic(&topics, Some(&branch.id), "00-inbox");
            assert!(branch.id.starts_with("section-"));
            assert_eq!(
                leaf.id,
                if body == "Один" {
                    "00-inbox"
                } else {
                    "00-inbox-2"
                }
            );
            assert_eq!(
                (&*leaf.notes[0].title, &*leaf.notes[0].body),
                ("заметка", body)
            );
        }
        let repeat = vault.import_directory_tree(&source, Some("today"))?;
        assert_eq!(
            (
                repeat.created_topics,
                repeat.imported_notes,
                repeat.skipped_duplicates
            ),
            (0, 0, 3)
        );
        assert_eq!(vault.list_topics()?, topics);
        Ok(())
    }

    #[test]
    fn reuses_matching_siblings_preserves_versions_and_keeps_other_parents_separate() -> Result<()>
    {
        let (_workspace, vault, source) = setup()?;
        let existing =
            vault.create_topic_nested("Моя папка", "Темы", "folder", false, Some("today"))?;
        vault.create_note(&existing.id, "первая", "Исходный текст", "Вручную")?;
        write(&source, "первая.md", "Исходный текст")?;
        let matched = vault.import_directory_tree(&source, Some("today"))?;
        assert_eq!((matched.created_topics, matched.skipped_duplicates), (0, 1));
        write(&source, "первая.md", "Поправки")?;
        assert_eq!(
            vault
                .import_directory_tree(&source, Some("today"))?
                .imported_notes,
            1
        );
        assert_eq!(
            vault
                .import_directory_tree(&source, Some("today"))?
                .skipped_duplicates,
            1
        );
        write(&source, "первая.md", "Исходный текст")?;
        assert_eq!(
            vault
                .import_directory_tree(&source, Some("today"))?
                .skipped_duplicates,
            1
        );
        assert_eq!(vault.get_topic(&existing.id)?.unwrap().notes.len(), 2);
        let elsewhere = vault.import_directory_tree(&source, None)?;
        assert_eq!((elsewhere.created_topics, elsewhere.imported_notes), (1, 1));
        Ok(())
    }

    #[test]
    fn distinguishes_a_literal_sibling_of_a_translated_directory_on_later_imports() -> Result<()> {
        let (_workspace, vault, source) = setup()?;
        write(&source, "00-inbox/заметка.md", "Translated")?;
        vault.import_directory_tree(&source, None)?;
        write(&source, "00 · Входящие/заметка.md", "Literal")?;
        let second = vault.import_directory_tree(&source, None)?;
        assert_eq!(
            (
                second.created_topics,
                second.imported_notes,
                second.skipped_duplicates
            ),
            (1, 1, 1)
        );
        let topics = vault.list_topics()?;
        let root = topic(&topics, None, "Моя папка");
        let siblings: Vec<_> = topics
            .iter()
            .filter(|t| t.parent_id.as_deref() == Some(&root.id))
            .collect();
        assert_eq!(siblings.len(), 2);
        assert!(siblings
            .iter()
            .all(|s| s.title == "00 · Входящие" && s.notes.len() == 1));
        assert_ne!(siblings[0].notes[0].body, siblings[1].notes[0].body);
        let third = vault.import_directory_tree(&source, None)?;
        assert_eq!(
            (
                third.created_topics,
                third.imported_notes,
                third.skipped_duplicates
            ),
            (0, 0, 2)
        );
        Ok(())
    }

    #[test]
    fn private_paths_never_reuse_a_public_topic_and_children_inherit_privacy() -> Result<()> {
        let (_workspace, vault, source) = setup()?;
        let root = vault.create_topic_custom("Моя папка", "Темы", "folder", false)?;
        let public =
            vault.create_topic_nested("10 · О себе", "Темы", "folder", false, Some(&root.id))?;
        let mut settings = vault.load_settings()?;
        settings.ai_connections[0]
            .allowed_topics
            .push(public.id.clone());
        vault.save_settings(&settings)?;
        for branch in ["10-me", "regular/private", "vault"] {
            write(
                &source,
                &format!("{branch}/sub/secret.md"),
                "Секретный текст",
            )?;
            write(&source, &format!("{branch}/direct.md"), "Секретный текст")?;
        }
        assert_eq!(
            vault.import_directory_tree(&source, None)?.imported_notes,
            6
        );
        assert!(vault.get_topic(&public.id)?.unwrap().notes.is_empty());
        assert!(vault
            .search(
                "Секретный",
                Some(&settings.ai_connections[0].allowed_topics)
            )?
            .is_empty());
        let topics = vault.list_topics()?;
        assert_eq!(
            topics
                .iter()
                .filter(|t| !t.notes.is_empty() && t.private_by_default)
                .count(),
            6
        );
        assert_eq!(
            vault
                .import_directory_tree(&source, None)?
                .skipped_duplicates,
            6
        );
        // Selecting the private folder itself or a private destination also closes the whole branch.
        vault.import_directory_tree(&source.join("10-me"), None)?;
        vault.import_directory_tree(&source.join("regular"), Some("home"))?;
        let topics = vault.list_topics()?;
        for top in [
            topic(&topics, None, "10-me"),
            topic(&topics, Some("home"), "regular"),
        ] {
            assert!(top.private_by_default);
            assert!(topics
                .iter()
                .filter(|t| t.parent_id.as_deref() == Some(&top.id))
                .all(|t| t.private_by_default));
        }
        Ok(())
    }

    #[test]
    fn skips_hidden_system_deep_oversized_and_non_markdown_entries() -> Result<()> {
        let (_workspace, vault, source) = setup()?;
        let excluded = [
            ".git",
            ".obsidian",
            ".claude",
            ".bandito",
            ".kora",
            ".other",
            "node_modules",
            "target",
            "dist",
            "bin",
            "assets",
        ];
        for dir in excluded {
            write(&source, &format!("{dir}/ignored.md"), "Скрыто")?;
        }
        write(&source, ".hidden.md", "Скрыто")?;
        write(&source, "x.txt", "Текст")?;
        write(&source, "bad.md", [0xff])?;
        write(&source, "large.md", vec![b'x'; MAX_BYTES as usize + 1])?;
        write(&source, "1/2/3/4/5/6/7/ignored.md", "Скрыто")?;
        write(
            &source,
            "1/2/3/4/5/6/keep.md",
            vec![b' '; MAX_BYTES as usize],
        )?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(source.join(".git"), source.join("linked"))?;
            std::os::unix::fs::symlink(source.join(".hidden.md"), source.join("linked.md"))?;
        }
        let result = vault.import_directory_tree(&source, None)?;
        assert_eq!((result.created_topics, result.imported_notes), (7, 1));
        assert_eq!(
            result.skipped_files,
            excluded.len() + 5 + if cfg!(unix) { 2 } else { 0 }
        );
        for bad_source in [
            vault.root(),
            vault.root().join("topics").as_path(),
            source.parent().unwrap(),
            &source.join(".git"),
        ] {
            assert!(vault.import_directory_tree(bad_source, None).is_err());
        }
        #[cfg(unix)]
        assert!(vault
            .import_directory_tree(&source.join("linked"), None)
            .is_err());
        assert!(vault
            .import_directory_tree(&source, Some("missing"))
            .is_err());
        Ok(())
    }

    #[test]
    fn reads_at_most_500_markdown_files_on_each_run() -> Result<()> {
        let (_workspace, vault, source) = setup()?;
        // Invalid UTF-8 counts toward the read budget without staging hundreds of writes.
        for n in 0..MAX_FILES - 1 {
            write(&source, &format!("{n:03}.md"), [0xff])?;
        }
        write(&source, "y.md", "Входит")?;
        write(&source, "z.md", "За пределом")?;
        let first = vault.import_directory_tree(&source, None)?;
        assert_eq!((first.imported_notes, first.skipped_files), (1, 500));
        let second = vault.import_directory_tree(&source, None)?;
        assert_eq!(
            (
                second.imported_notes,
                second.skipped_duplicates,
                second.skipped_files
            ),
            (0, 1, 500)
        );
        Ok(())
    }

    #[test]
    fn error_after_staging_leaves_the_vault_untouched() -> Result<()> {
        let (_workspace, vault, source) = setup()?;
        let root = vault.create_topic_custom("Моя папка", "Темы", "folder", false)?;
        let child = vault.create_topic_nested("z", "Темы", "folder", false, Some(&root.id))?;
        let note = vault.create_note(&child.id, "test", "Оригинал", "Тест")?;
        let before = vault.snapshot()?;
        let file = vault.root().join(storage::note_file(&child.id, &note.id)?);
        let saved = fs::read(&file)?;
        fs::write(&file, "broken frontmatter")?;
        write(&source, "a/added.md", "Успели прочитать")?;
        fs::create_dir(source.join("z"))?;
        assert!(vault.import_directory_tree(&source, None).is_err());
        fs::write(file, saved)?;
        assert_eq!(vault.snapshot()?, before);
        Ok(())
    }

    #[test]
    fn concurrent_imports_share_a_single_tree() -> Result<()> {
        let (_workspace, first, source) = setup()?;
        let second = Vault::open(first.root())?;
        write(&source, "branch/n.md", "Заметка")?;
        let (one, two) = std::thread::scope(|scope| -> Result<_> {
            let one = scope.spawn(|| first.import_directory_tree(&source, None));
            let two = second.import_directory_tree(&source, None)?;
            Ok((one.join().unwrap()?, two))
        })?;
        assert_eq!(one.created_topics + two.created_topics, 2);
        assert_eq!(one.imported_notes + two.imported_notes, 1);
        assert_eq!(one.skipped_duplicates + two.skipped_duplicates, 1);
        Ok(())
    }
}
