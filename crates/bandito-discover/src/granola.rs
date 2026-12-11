use crate::{files, DiscoveryEnv, GranolaImportReport};
use anyhow::{Context, Result};
use bandito_core::{model::PluginImportItem, Vault};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub const DEFAULT_MAX_FILES: usize = 10;
const TOPIC: &str = "calls";

impl DiscoveryEnv {
    /// Import the newest direct Markdown exports. A zero limit selects the
    /// default. Files with identical timestamps are ordered by path.
    pub fn import_granola_from_dir(
        &self,
        dir: &Path,
        vault: &Vault,
        max_files: usize,
    ) -> Result<GranolaImportReport> {
        let mut report = GranolaImportReport {
            scanned_files: 0,
            imported_notes: 0,
            imported_tasks: 0,
            source_dir: dir.display().to_string(),
        };
        let candidates = exports(
            dir,
            if max_files == 0 {
                DEFAULT_MAX_FILES
            } else {
                max_files
            },
        )?;
        // Individual Vault methods take their own locks. Serialize overlapping
        // imports across processes without holding the core lock across calls.
        let _lock = files::lock(&vault.root().join(".bandito/index.db-granola-lock"))?;
        let mut titles = HashSet::new();
        let mut existing = HashMap::new();
        if let Some(calls) = vault.get_topic(TOPIC)? {
            titles.extend(calls.notes.into_iter().map(|n| n.title));
            for task in calls.tasks {
                *existing.entry((task.source, task.text)).or_insert(0usize) += 1;
            }
        }
        for path in candidates {
            let contents =
                files::read(&path).with_context(|| format!("Cannot read {}", path.display()))?;
            report.scanned_files += 1;
            let fallback = path
                .file_stem()
                .context("Missing filename")?
                .to_string_lossy();
            let Some(note) = parse(&contents, &fallback) else {
                continue;
            };
            if !titles.insert(note.title.to_owned()) {
                continue;
            }
            // Older imports may have saved some tasks before writing the note.
            let mut tasks = Vec::new();
            let source = format!("Granola · {}", note.title);
            for text in note.tasks {
                let count = existing.get_mut(&(source.clone(), text.to_string()));
                if let Some(count) = count.filter(|n| **n > 0) {
                    *count -= 1;
                } else {
                    tasks.push(text.to_owned());
                }
            }
            let item = PluginImportItem {
                topic_id: TOPIC.into(),
                title: note.title.into(),
                body: note.preview,
                source_label: "Granola".into(),
                tasks,
            };
            vault.import_plugin_item("granola", &item, &source)?;
            report.imported_tasks += item.tasks.len();
            report.imported_notes += 1;
        }
        Ok(report)
    }
}

fn exports(dir: &Path, limit: usize) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("Cannot list {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            && entry.file_type()?.is_file()
        {
            paths.push((Reverse(entry.metadata()?.modified()?), path));
        }
    }
    paths.sort_unstable();
    Ok(paths
        .into_iter()
        .take(limit)
        .map(|(_, path)| path)
        .collect())
}

struct Meeting<'a> {
    title: &'a str,
    preview: String,
    tasks: Vec<&'a str>,
}

fn parse<'a>(contents: &'a str, fallback: &'a str) -> Option<Meeting<'a>> {
    let mut lines = contents.trim_start_matches('\u{feff}').lines();
    if lines.clone().next().is_some_and(|s| s.trim() == "---") {
        let mut probe = lines.clone();
        probe.next();
        if probe.any(|s| matches!(s.trim(), "---" | "...")) {
            lines = probe;
        }
    }
    let mut title = None;
    let mut tasks = Vec::new();
    let mut body = Vec::new();
    let mut fence = None;
    for line in lines {
        let trimmed = line.trim();
        let marker = trimmed
            .chars()
            .next()
            .filter(|c| matches!(c, '`' | '~'))
            .map(|c| (c, trimmed.chars().take_while(|&x| x == c).count()))
            .filter(|(_, n)| *n >= 3);
        if let Some((c, n)) = fence {
            if marker.is_some_and(|(m, count)| m == c && count >= n && count == trimmed.len()) {
                fence = None;
            }
        } else if marker.is_some() {
            fence = marker;
        } else if title.is_none()
            && trimmed
                .strip_prefix("# ")
                .is_some_and(|s| !s.trim().is_empty())
        {
            title = trimmed.strip_prefix("# ").map(str::trim);
            continue;
        } else if let Some(task) = trimmed
            .strip_prefix("- [ ]")
            .and_then(|s| s.strip_prefix(char::is_whitespace))
        {
            let task = task.trim();
            if !task.is_empty() {
                tasks.push(task);
            }
        }
        body.push(line.trim_end());
    }
    let preview = body.join("\n");
    if title.is_none() && preview.trim().is_empty() {
        return None;
    }
    Some(Meeting {
        title: title.unwrap_or(fallback),
        preview: preview.trim().chars().take(4000).collect(),
        tasks,
    })
}
