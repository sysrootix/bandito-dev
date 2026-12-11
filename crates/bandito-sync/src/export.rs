use bandito_core::model::{Topic, VaultSnapshot};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

fn name(title: &str) -> String {
    let safe: String = title
        .chars()
        .filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c))
        .collect();
    let safe = safe.trim().trim_end_matches('.');
    let base: String = safe
        .chars()
        .scan(0, |bytes, ch| {
            *bytes += ch.len_utf8();
            (*bytes <= 210).then_some(ch)
        })
        .collect();
    if base.is_empty() {
        return "Без названия".into();
    }
    let stem = base.split('.').next().unwrap_or("").to_ascii_uppercase();
    if base.starts_with('.')
        || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
    {
        return format!("_{base}");
    }
    base
}

fn unique(used: &mut BTreeSet<String>, title: &str, ext: &str) -> String {
    let base = name(title);
    let mut candidate = format!("{base}{ext}");
    let mut count = 1;
    while !used.insert(candidate.to_lowercase()) {
        count += 1;
        candidate = format!("{base} ({count}){ext}");
    }
    candidate
}

// Structured credential stores are outside the projection. Also omit notes or
// tasks with recognizable pasted credentials, including in their titles.
fn sensitive(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "private key-----",
        "ghp_",
        "github_pat_",
        "gho_",
        "sk-proj-",
        "sk-ant-",
        "xoxb-",
        "xoxp-",
        "glpat-",
        "npm_",
        "authorization: bearer ",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| {
                word.len() == 20
                    && (word.starts_with("AKIA") || word.starts_with("ASIA"))
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            })
        || lower.lines().any(|line| {
            let Some((key, val)) = line.split_once(['=', ':']) else {
                return false;
            };
            let key = key.trim().trim_matches(['"', '\'']);
            [
                "password",
                "пароль",
                "secret",
                "token",
                "api_key",
                "apikey",
                "api key",
                "токен",
            ]
            .iter()
            .any(|suffix| key.ends_with(suffix))
                && !val.trim().is_empty()
        })
}

fn credential_label(label: &str) -> bool {
    matches!(
        label.trim().to_lowercase().as_str(),
        "passwords"
            | "credentials"
            | "tokens"
            | "secrets"
            | "api keys"
            | "пароли"
            | "учётные данные"
            | "учетные данные"
            | "токены"
            | "секреты"
            | "ключи api"
    )
}

#[derive(Default, Hash)]
pub(super) struct Export {
    pub files: BTreeMap<PathBuf, String>,
    pub folders: BTreeMap<PathBuf, usize>,
}

impl Export {
    pub fn new(snapshot: &VaultSnapshot, selected_ids: &[String]) -> Self {
        let mut children: BTreeMap<Option<&str>, Vec<&Topic>> = BTreeMap::new();
        for topic in &snapshot.topics {
            children
                .entry(topic.parent_id.as_deref())
                .or_default()
                .push(topic);
        }
        for siblings in children.values_mut() {
            siblings.sort_by_key(|t| &t.id);
        }
        let selected: BTreeSet<&str> = selected_ids.iter().map(String::as_str).collect();
        let mut export = Self::default();
        let by_id: BTreeMap<_, _> = snapshot.topics.iter().map(|t| (t.id.as_str(), t)).collect();
        let mut pending = vec![(None, PathBuf::new())];
        while let Some((id, parent)) = pending.pop() {
            let mut names = BTreeSet::new();
            if id.is_none() {
                names.insert("readme.md".to_owned());
            }
            // Allocate directory and note names in one filesystem namespace.
            if let Some(topic) = id.and_then(|id| by_id.get(id).copied()) {
                let mut notes = topic
                    .notes
                    .iter()
                    .filter(|n| {
                        (!topic.private_by_default
                            || selected.contains(format!("{}/{}", topic.id, n.id).as_str()))
                            && !credential_label(&n.title)
                            && !credential_label(&n.source)
                            && !sensitive(&n.title)
                            && !sensitive(&n.body)
                    })
                    .collect::<Vec<_>>();
                notes.sort_by_key(|n| &n.id);
                for note in &notes {
                    let file = unique(&mut names, &note.title, ".md");
                    export.files.insert(
                        parent.join(file),
                        format!(
                            "# {}\n\n{}\n",
                            note.title.lines().collect::<Vec<_>>().join(" "),
                            note.body
                        ),
                    );
                }
                if !topic.private_by_default || !notes.is_empty() {
                    export.folders.insert(parent.clone(), notes.len());
                }
                if !topic.private_by_default {
                    let tasks: Vec<_> = topic
                        .tasks
                        .iter()
                        .filter(|task| !sensitive(&task.text))
                        .map(|task| {
                            format!("- [{}] {}", if task.done { "x" } else { " " }, task.text)
                        })
                        .collect();
                    if !tasks.is_empty() {
                        let file = unique(&mut names, "Задачи", ".md");
                        export.files.insert(
                            parent.join(file),
                            format!("# Задачи\n\n{}\n", tasks.join("\n")),
                        );
                    }
                }
            }
            for child in children.get(&id).into_iter().flatten() {
                if !credential_label(&child.title) && !sensitive(&child.title) {
                    let dir = unique(&mut names, &child.title, "");
                    pending.push((Some(child.id.as_str()), parent.join(dir)));
                }
            }
        }
        for path in export.folders.keys().cloned().collect::<Vec<_>>() {
            for ancestor in path
                .ancestors()
                .skip(1)
                .filter(|p| !p.as_os_str().is_empty())
            {
                export.folders.entry(ancestor.to_owned()).or_default();
            }
        }
        export
    }

    pub fn revision(&self) -> String {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        format!("{:016x}", hash.finish())
    }

    pub fn readme(&self, timestamp: &str) -> String {
        let mut toc = format!("# Резервная копия заметок\n\nОбновлено: {timestamp}\n\n| Папка | Заметок |\n| --- | ---: |\n");
        for (path, count) in &self.folders {
            let path = path
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let url: String = path
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            let label = path.replace('[', "\\[").replace(']', "\\]");
            toc.push_str(&format!("| [{label}](./{url}/) | {count} |\n"));
        }
        toc
    }

    pub fn write(&self, root: &Path, timestamp: &str) -> anyhow::Result<()> {
        use std::{fs, io::Write};
        let populated: BTreeSet<&Path> = self
            .files
            .keys()
            .chain(self.folders.keys())
            .filter_map(|p| p.parent())
            .collect();
        for folder in self.folders.keys() {
            fs::create_dir_all(root.join(folder))?;
            // Git does not track empty directories.
            if !populated.contains(folder.as_path()) {
                fs::File::create_new(root.join(folder).join(".gitkeep"))?;
            }
        }
        for (path, body) in &self.files {
            fs::File::create_new(root.join(path))?.write_all(body.as_bytes())?;
        }
        fs::File::create_new(root.join("README.md"))?
            .write_all(self.readme(timestamp).as_bytes())?;
        Ok(())
    }
}
