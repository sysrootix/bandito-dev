use crate::model::{Note, Topic};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub(crate) fn check_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', ':', '\0']),
        "invalid vault ID: {id:?}"
    );
    Ok(())
}

// Check each component, including existing parent directories. A restored vault
// may contain symlinks even though Bandito never creates them.
pub(crate) fn path(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut result = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            anyhow::bail!("invalid vault path: {}", relative.display());
        };
        result.push(name);
        match fs::symlink_metadata(&result) {
            Ok(meta) => ensure!(
                !meta.is_symlink(),
                "unexpected symlink: {}",
                result.display()
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(result)
}

pub(crate) fn topic_file(id: &str) -> Result<PathBuf> {
    check_id(id)?;
    Ok(Path::new("topics").join(id).join("topic.yaml"))
}

pub(crate) fn note_file(topic: &str, note: &str) -> Result<PathBuf> {
    check_id(topic)?;
    check_id(note)?;
    Ok(Path::new("topics")
        .join(topic)
        .join("notes")
        .join(format!("{note}.md")))
}

pub(crate) fn encode_topic(topic: &Topic) -> Result<String> {
    let mut metadata = serde_yaml::to_value(topic)?;
    metadata
        .as_mapping_mut()
        .context("expected topic metadata")?
        .remove("notes");
    Ok(serde_yaml::to_string(&metadata)?)
}

pub(crate) fn metadata(root: &Path, id: &str) -> Result<Option<Topic>> {
    let file = path(root, &topic_file(id)?)?;
    let data = match fs::read_to_string(&file) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| file.display().to_string()),
    };
    let mut topic: Topic =
        serde_yaml::from_str(&data).with_context(|| file.display().to_string())?;
    ensure!(topic.id == id, "topic ID does not match {}", file.display());
    topic.notes.clear();
    Ok(Some(topic))
}

#[derive(Serialize, Deserialize)]
struct Frontmatter {
    id: String,
    title: String,
    created_at: String,
    updated_at: String,
    source: String,
}

pub(crate) fn encode_note(note: &Note) -> Result<String> {
    let header = Frontmatter {
        id: note.id.clone(),
        title: note.title.clone(),
        created_at: note.created_at.clone(),
        updated_at: note.updated_at.clone(),
        source: note.source.clone(),
    };
    Ok(format!(
        "---\n{}---\n{}",
        serde_yaml::to_string(&header)?,
        note.body
    ))
}

pub(crate) fn read_note(root: &Path, topic: &str, id: &str) -> Result<Note> {
    let file = path(root, &note_file(topic, id)?)?;
    let data = fs::read_to_string(&file).with_context(|| file.display().to_string())?;
    let mut lines = data.split_inclusive('\n');
    ensure!(
        lines
            .next()
            .is_some_and(|s| s.trim_end_matches(['\r', '\n']) == "---"),
        "missing frontmatter: {}",
        file.display()
    );
    let mut yaml = String::new();
    for line in &mut lines {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let header: Frontmatter =
                serde_yaml::from_str(&yaml).with_context(|| file.display().to_string())?;
            ensure!(header.id == id, "note ID does not match {}", file.display());
            return Ok(Note {
                id: header.id,
                title: header.title,
                created_at: header.created_at,
                updated_at: header.updated_at,
                source: header.source,
                topic_id: topic.into(),
                body: lines.collect(),
            });
        }
        yaml.push_str(line);
    }
    anyhow::bail!("unfinished frontmatter: {}", file.display())
}

pub(crate) fn get_topic(root: &Path, id: &str) -> Result<Option<Topic>> {
    let Some(mut topic) = metadata(root, id)? else {
        return Ok(None);
    };
    let dir = path(root, &Path::new("topics").join(id).join("notes"))?;
    if dir.try_exists()? {
        for entry in fs::read_dir(dir)? {
            let file = entry?.path();
            if file.extension().is_some_and(|ext| ext == "md") {
                let note_id = file
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .context("invalid note filename")?;
                topic.notes.push(read_note(root, id, note_id)?);
            }
        }
        topic
            .notes
            .sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    }
    Ok(Some(topic))
}

// A hand-edited vault can contain attachments or other files outside the snapshot.
pub(crate) fn has_extra_files(root: &Path, id: &str) -> Result<bool> {
    let metadata = topic_file(id)?;
    let dir = path(root, metadata.parent().context("missing topic directory")?)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() == "topic.yaml" {
            continue;
        }
        if entry.file_name() != "notes" || !entry.file_type()?.is_dir() {
            return Ok(true);
        }
        for note in fs::read_dir(entry.path())? {
            let note = note?;
            if !note.file_type()?.is_file() || note.path().extension().is_none_or(|ext| ext != "md")
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

// Keep legacy starter IDs reserved and preserve their order when opening old vaults.
pub(crate) const RESERVED_TOPIC_IDS: [&str; 5] = ["today", "calls", "tokyo", "product", "home"];

pub(crate) fn list_topics(root: &Path) -> Result<Vec<Topic>> {
    let mut topics = Vec::new();
    let dir = path(root, Path::new("topics"))?;
    if !dir.try_exists()? {
        return Ok(topics);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(
            !kind.is_symlink(),
            "unexpected symlink: {}",
            entry.path().display()
        );
        if kind.is_dir() {
            let name = entry.file_name();
            let id = name.to_str().context("invalid topic directory name")?;
            topics.push(
                get_topic(root, id)?.with_context(|| format!("missing topic.yaml for {id}"))?,
            );
        }
    }
    topics.sort_by(|a, b| {
        let order = |t: &Topic| {
            RESERVED_TOPIC_IDS
                .iter()
                .position(|id| *id == t.id)
                .unwrap_or(RESERVED_TOPIC_IDS.len())
        };
        order(a).cmp(&order(b)).then(a.id.cmp(&b.id))
    });
    Ok(topics)
}
