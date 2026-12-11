//! Derived Markdown entry points. Keep the vault portable and publish only the
//! topics visible by default, even when a child YAML omits inherited privacy.
use anyhow::{Context, Result};
use rusqlite::Connection;
use std::{
    fmt::Write as _,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const HEADER: &str = "<!-- bandito:managed -->";
const GUIDE: &str = "# Работа с памятью Bandito

Для Codex, Claude и Cursor: начните с INDEX.md, выберите нужную ветку по заголовку и счётчикам. Вложенность задаёт поле parent_id в `topics/<id>/topic.yaml`. Заметки хранятся в `topics/<id>/notes/`.

Подключитесь к MCP Bandito и вызовите `list_topics`, чтобы узнать доступные этому подключению темы. Для поиска используйте `search_memory`, для чтения заметок и задач — `read_topic`. Сохраняйте заметки через `add_note`, задачи через `add_task`, меняйте их состояние через `toggle_task`.

Приватные темы и их подпапки скрыты из INDEX.md. Используйте только темы, доступные текущему MCP-подключению; для ответа о заметке сначала найдите её через поиск. Записывайте изменения через MCP, чтобы Bandito согласованно обновил файлы и поисковый индекс.
";

struct Entry {
    id: String,
    parent: Option<String>,
    title: String,
    private: bool,
    updated: String,
    tasks: usize,
    notes: usize,
}

pub(crate) fn render_index(db: &Connection) -> Result<String> {
    let mut query = db.prepare(
        "SELECT id,parent_id,title,private,updated_at,open_tasks,note_count FROM topics ORDER BY id",
    )?;
    let entries = query
        .query_map([], |row| {
            Ok(Entry {
                id: row.get(0)?,
                parent: row.get(1)?,
                title: row.get(2)?,
                private: row.get(3)?,
                updated: row.get(4)?,
                tasks: row.get(5)?,
                notes: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut out = format!("{HEADER}\n# Карта памяти\n\n");
    for (position, depth, private) in
        crate::storage::tree_order(&entries, |e| (&e.id, e.parent.as_deref(), e.private))?
    {
        if private {
            continue;
        }
        let entry = &entries[position];
        writeln!(
            out,
            "{}- {} — заметок {}, открытых задач {}, обновлено {} · `topics/{}/`",
            "  ".repeat(depth),
            markdown_text(&entry.title),
            entry.notes,
            entry.tasks,
            markdown_text(&entry.updated),
            code_path(&entry.id)
        )?;
    }
    Ok(out)
}

// Represent a topic title as one line of literal Markdown text. The ID is
// inside a code span, so percent-encode characters that would terminate it.
fn markdown_text(value: &str) -> String {
    let mut out = String::new();
    for word in value.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for c in word.chars().filter(|c| !c.is_control()) {
            if matches!(
                c,
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '&' | '!'
            ) {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

fn code_path(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if c.is_control() || matches!(c, '`' | '%') {
            for b in c.encode_utf8(&mut [0; 4]).bytes() {
                write!(out, "%{b:02X}").expect("writing to String");
            }
        } else {
            out.push(c);
        }
    }
    out
}

// A root file belongs to Bandito only when its first line is the ownership
// marker. Leave user-authored, binary, directory and symlink entries alone.
pub(crate) fn managed_paths(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for name in ["INDEX.md", "AGENTS.md"] {
        if writable(root, Path::new(name))? {
            paths.push(name.into());
        }
    }
    Ok(paths)
}

pub(crate) fn is_derived(path: &Path) -> bool {
    path == Path::new("INDEX.md") || path == Path::new("AGENTS.md")
}

/// Whether a root document opts into automatic maintenance.
pub fn is_managed_document(bytes: &[u8]) -> bool {
    let Some(rest) = bytes.strip_prefix(HEADER.as_bytes()) else {
        return false;
    };
    rest.is_empty() || rest.starts_with(b"\n") || rest.starts_with(b"\r\n")
}

pub(crate) fn writable(root: &Path, path: &Path) -> Result<bool> {
    let path = root.join(path);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_file() => {
            let mut prefix = Vec::new();
            fs::File::open(path)?
                .take((HEADER.len() + 2) as u64)
                .read_to_end(&mut prefix)?;
            Ok(is_managed_document(&prefix))
        }
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn contents(index: &str, path: &Path) -> Result<String> {
    match path.to_str().context("invalid managed filename")? {
        "INDEX.md" => Ok(index.to_owned()),
        "AGENTS.md" => Ok(format!("{HEADER}\n{GUIDE}")),
        _ => anyhow::bail!("unexpected managed filename"),
    }
}
