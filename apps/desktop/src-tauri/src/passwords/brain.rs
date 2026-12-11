//! Read local key files selected for vault import.
use super::{import::Parsed, Result, SavePasswordInput};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn is_key_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|file| file.to_str())
        .is_some_and(|file| file.ends_with(".sops.json"))
}

pub(super) fn read_selected(home: &Path, path: &Path) -> Result<Parsed> {
    let brain = home.join("brain");
    let invalid = "Выберите файл ключа из ~/brain/secrets/kv.";
    let root = brain
        .join("secrets/kv")
        .canonicalize()
        .map_err(|_| invalid)?;
    let file = path.canonicalize().map_err(|_| invalid)?;
    let name = file
        .strip_prefix(&root)
        .ok()
        .and_then(Path::to_str)
        .and_then(|p| p.strip_suffix(".sops.json"))
        .filter(|p| {
            !p.is_empty()
                && !p.contains("..")
                && p.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_./".contains(&c))
        })
        .ok_or(invalid)?;
    // Use only the installed tool, independently of the picked file's directory.
    let mut cmd = Command::new(home.join(".local/bin/brain-secret"));
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd
        .args(["get", name])
        .env("BRAIN_DIR", brain)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "Не удалось запустить ~/.local/bin/brain-secret.")?;
    if !output.status.success() {
        return Err("Не удалось открыть выбранный ключ Brain.".into());
    }
    let value =
        String::from_utf8(output.stdout).map_err(|_| "Для импорта нужен текстовый ключ.")?;
    if value.is_empty() {
        return Err("Выбранный ключ пуст.".into());
    }
    let mut parsed = empty("Brain");
    add_key(&mut parsed, name, value);
    Ok(parsed)
}

fn empty(format: &'static str) -> Parsed {
    Parsed {
        format,
        inputs: Vec::new(),
        failed: 0,
    }
}

fn add_key(parsed: &mut Parsed, name: &str, value: String) {
    let input = SavePasswordInput {
        id: None,
        expected_updated_at: None,
        title: name.to_owned(),
        category: "api".into(),
        password: value,
        service_url: String::new(),
        username: String::new(),
        notes: String::new(),
        allow_agents: false,
        totp_secret: None,
    };
    if input.valid() {
        parsed.inputs.push(input);
    } else {
        parsed.failed += 1;
    }
}

#[derive(Clone, Copy)]
pub(super) enum KeyFormat {
    Brain,
    Env,
    Json,
    Yaml,
    Text,
}

pub(super) const MAX_KEY_BYTES: u64 = 1024 * 1024;

impl KeyFormat {
    pub(super) fn detect(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "package.json"
                | "package-lock.json"
                | "pnpm-lock.yaml"
                | "tsconfig.json"
                | "composer.json"
        ) {
            return None;
        }
        if is_key_file(path) {
            return Some(Self::Brain);
        }
        if name == ".env" || name.starts_with(".env.") || name.ends_with(".env") {
            return Some(Self::Env);
        }
        match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("json") => Some(Self::Json),
            Some("yaml" | "yml") => Some(Self::Yaml),
            Some("txt" | "key" | "token" | "secret") => Some(Self::Text),
            None if !name.starts_with('.') => Some(Self::Text),
            _ => None,
        }
    }

    pub(super) fn read(self, path: &Path) -> Result<Parsed> {
        let mut parsed = empty("Brain / .env");
        let mut options = std::fs::File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        let file = options
            .open(path)
            .map_err(|_| "Не удалось открыть файл ключей.")?;
        let meta = file
            .metadata()
            .map_err(|_| "Не удалось проверить файл ключей.")?;
        if !meta.is_file() || meta.len() > MAX_KEY_BYTES {
            return Ok(parsed);
        }
        let mut bytes = Vec::new();
        file.take(MAX_KEY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Не удалось прочитать файл ключей.")?;
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(parsed);
        };
        if bytes.len() as u64 > MAX_KEY_BYTES
            || text.chars().any(|c| c.is_control() && !c.is_whitespace())
        {
            return Ok(parsed);
        }
        let text = text.trim_start_matches('\u{feff}');
        match self {
            Self::Brain => {
                let home = dirs::home_dir().ok_or("Не удалось определить домашнюю папку.")?;
                return read_selected(&home, path);
            }
            Self::Env => return super::import::parse(text, "env"),
            Self::Text => {
                let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let filename = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let key_named = filename
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| matches!(word, "key" | "secret" | "token" | "password" | "apikey"));
                let value = text.trim_end_matches(['\r', '\n']);
                let private_key = value.lines().next().is_some_and(|line| {
                    line.starts_with("-----BEGIN ") && line.ends_with("PRIVATE KEY-----")
                });
                // An unlabelled text file can contain a single opaque token.
                let token = value.len() >= 16
                    && !value.contains(char::is_whitespace)
                    && value.bytes().any(|b| b.is_ascii_alphabetic())
                    && value.bytes().any(|b| b.is_ascii_digit());
                if private_key
                    || ((key_named || token)
                        && !value.is_empty()
                        && !value.contains(['\n', '\r'])
                        && !value.trim_end_matches('=').contains('='))
                {
                    add_key(&mut parsed, name, value.to_owned());
                } else {
                    let entries = super::import::parse(text, "env")?;
                    if !entries.inputs.is_empty() || key_named {
                        return Ok(entries);
                    }
                }
            }
            Self::Json | Self::Yaml => {
                let data: serde_json::Value = match self {
                    Self::Json => serde_json::from_str(text).map_err(|_| "Некорректный JSON.")?,
                    _ => serde_yaml::from_str(text).map_err(|_| "Некорректный YAML.")?,
                };
                if let Some(map) = data.as_object() {
                    for (name, value) in map {
                        match value {
                            serde_json::Value::String(value) => {
                                add_key(&mut parsed, name, value.clone())
                            }
                            serde_json::Value::Number(value) => {
                                add_key(&mut parsed, name, value.to_string())
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Ok(parsed)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};
    #[test]
    fn imports_only_a_selected_key_via_installed_tool() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let key = home.join("brain/secrets/kv/demo/token.sops.json");
        fs::create_dir_all(key.parent().unwrap()).unwrap();
        fs::write(&key, b"encrypted fixture").unwrap();
        let tool = home.join(".local/bin/brain-secret");
        fs::create_dir_all(tool.parent().unwrap()).unwrap();
        fs::write(
            &tool,
            "#!/bin/sh\n[ \"$1\" = get ] && [ \"$2\" = demo/token ] && printf 'test fixture'\n",
        )
        .unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
        let parsed = read_selected(home, &key).unwrap();
        assert_eq!(parsed.inputs[0].password, "test fixture");
        assert_eq!(parsed.inputs[0].title, "demo/token");
        assert!(!parsed.inputs[0].allow_agents);
        let external = home.join("other.sops.json");
        fs::write(&external, b"external fixture").unwrap();
        assert!(read_selected(home, &external).is_err());
    }
}
