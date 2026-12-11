//! Import the one encrypted Brain key selected in the native file picker.
use super::{import::Parsed, Result, SavePasswordInput};
use std::{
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
    let output = Command::new(home.join(".local/bin/brain-secret"))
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
    Ok(Parsed {
        format: "Brain",
        failed: 0,
        inputs: vec![SavePasswordInput {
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
        }],
    })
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
