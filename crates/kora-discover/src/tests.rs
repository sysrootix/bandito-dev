use super::*;
use anyhow::Result;
use kora_core::Vault;
use serde_json::{json, Value};
use std::{
    fs,
    time::{Duration, SystemTime},
};
use tempfile::TempDir;

struct Fixture {
    dir: TempDir,
    env: DiscoveryEnv,
}

impl Fixture {
    fn new() -> Result<Self> {
        let dir = TempDir::new()?;
        let env = DiscoveryEnv::new(dir.path().to_owned());
        Ok(Self { dir, env })
    }
    fn file(&self, name: &str, text: &str) -> Result<PathBuf> {
        let path = self.dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, text)?;
        Ok(path)
    }
    fn connect(&self, id: &str) -> Result<String> {
        self.env.connect_tool(
            id,
            "/Applications/Kora CLI",
            &self.dir.path().join("My vault"),
            &["work".into(), "calls".into()],
        )
    }
}

fn json_round_trip(id: &str, filename: &str) -> Result<()> {
    let f = Fixture::new()?;
    let original = r#"{ "keep": [1, null, "yes"], "mcpServers": {"other": {"env":{"A":"B"}}, "bandito":{"old":true}}, "large": 123456789012345678901234567890 }"#;
    let path = f.file(filename, original)?;
    let backup = path.with_added_extension("bak");
    f.connect(id)?;
    let connected = fs::read_to_string(&path)?;
    let before: Value = serde_json::from_str(original)?;
    let actual: Value = serde_json::from_str(&connected)?;
    let mut expected = before.clone();
    expected["mcpServers"]["bandito"] = json!({"command":"/Applications/Kora CLI","args":["--vault", f.dir.path().join("My vault"), "mcp", "--topics", "work,calls"]});
    assert_eq!(actual, expected);
    assert_eq!(fs::read_to_string(&backup)?, original);
    f.connect(id)?;
    assert_eq!(fs::read_to_string(&backup)?, original);
    assert!(f
        .env
        .discover_all("bandito")
        .ai_tools
        .iter()
        .any(|t| t.id == id && t.connected));
    f.env.disconnect_tool(id)?;
    let disconnected: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
    expected["mcpServers"]
        .as_object_mut()
        .unwrap()
        .remove("bandito");
    assert_eq!(disconnected, expected);
    f.env.disconnect_tool(id)?;
    assert_eq!(fs::read_to_string(backup)?, connected);
    Ok(())
}

#[test]
fn claude_preserves_configuration_and_rotates_backup_only_on_change() -> Result<()> {
    json_round_trip("claude-code", ".claude.json")
}

#[test]
fn cursor_updates_only_its_server() -> Result<()> {
    json_round_trip("cursor", ".cursor/mcp.json")
}

#[test]
fn codex_preserves_comments_and_handles_inline_and_dotted_tables() -> Result<()> {
    for original in [
        "# user settings\nmodel = 'original' # comment\n\n[mcp_servers.other]\ncommand = 'custom'\n\n[profiles.work]\nmodel = 'p'\n",
        "# user settings\nmcp_servers = {other = {command = 'custom'}, bandito = {args = []}}\n",
        "# user settings\nmcp_servers.other.command = 'custom'\nmcp_servers.bandito.command = 'old'\n",
    ] {
        let f = Fixture::new()?;
        let path = f.file(".codex/config.toml", original)?;
        let backup = path.with_added_extension("bak");
        f.connect("codex")?;
        let updated = fs::read_to_string(&path)?;
        assert!(updated.starts_with("# user settings\n"));
        let doc: toml_edit::DocumentMut = updated.parse()?;
        assert_eq!(doc["mcp_servers"]["other"]["command"].as_str(), Some("custom"));
        let server = &doc["mcp_servers"]["bandito"];
        assert_eq!(server["command"].as_str(), Some("/Applications/Kora CLI"));
        assert_eq!(server["args"].as_array().unwrap().get(4).unwrap().as_str(), Some("work,calls"));
        assert!(f.env.discover_all("bandito").ai_tools.iter().any(|t| t.id == "codex" && t.connected));
        f.connect("codex")?;
        assert_eq!(fs::read_to_string(&path)?, updated);
        assert_eq!(fs::read_to_string(&backup)?, original);
        f.env.disconnect_tool("codex")?;
        let removed = fs::read_to_string(&path)?;
        if original.contains("[profiles.work]") { assert_eq!(removed, original); }
        let doc: toml_edit::DocumentMut = removed.parse()?;
        assert_eq!(doc["mcp_servers"]["other"]["command"].as_str(), Some("custom"));
        assert!(doc["mcp_servers"].get("bandito").is_none());
        f.env.disconnect_tool("codex")?;
        assert_eq!(fs::read_to_string(&backup)?, updated);
    }
    Ok(())
}

#[test]
fn refuses_to_overwrite_malformed_or_incompatible_config() -> Result<()> {
    let f = Fixture::new()?;
    for (id, filename, data) in [
        ("claude-code", ".claude.json", "{"),
        ("cursor", ".cursor/mcp.json", r#"{"mcpServers":null}"#),
        ("codex", ".codex/config.toml", "[user"),
        ("codex", ".codex/config.toml", "mcp_servers = 'wrong'"),
    ] {
        let path = f.file(filename, data)?;
        assert!(f.connect(id).is_err());
        assert!(f.env.disconnect_tool(id).is_err());
        assert_eq!(fs::read_to_string(&path)?, data);
        assert!(!path.with_added_extension("bak").exists());
    }
    Ok(())
}

#[test]
fn creates_missing_config_without_granting_all_topics() -> Result<()> {
    let f = Fixture::new()?;
    for (id, file) in [
        ("claude-code", ".claude.json"),
        ("cursor", ".cursor/mcp.json"),
        ("codex", ".codex/config.toml"),
    ] {
        f.env.disconnect_tool(id)?;
        let path = f.dir.path().join(file);
        assert!(!path.exists());
        f.env.connect_tool(id, "kora", f.dir.path(), &[])?;
        let text = fs::read_to_string(&path)?;
        assert!(text.contains("--topics"));
        assert!(!path.with_added_extension("bak").exists());
        assert!(f
            .env
            .discover_all("bandito")
            .ai_tools
            .iter()
            .any(|t| t.id == id && t.connected));
    }
    assert!(f.connect("unknown").is_err());
    Ok(())
}

#[test]
fn isolated_discovery_uses_local_evidence_and_requested_server_id() -> Result<()> {
    let f = Fixture::new()?;
    let blank = f.env.discover_all("demo");
    assert!(blank
        .ai_tools
        .iter()
        .chain(&blank.apps)
        .all(|t| !t.installed && !t.can_auto_connect));
    assert!(!blank.github.gh_installed);
    f.file(".claude.json", r#"{"mcpServers":{"demo":{}}}"#)?;
    f.file(".codex/config.toml", "[mcp_servers.demo]\n")?;
    for folder in [".cursor", ".ollama", "Documents/Granola"] {
        fs::create_dir_all(f.dir.path().join(folder))?;
    }
    let report = f.env.discover_all("demo");
    assert!(report.ai_tools.iter().all(|t| t.installed));
    assert_eq!(report.ai_tools.iter().filter(|t| t.connected).count(), 2);
    assert!(report.apps[0].can_auto_connect);
    assert_eq!(
        Path::new(report.apps[0].detected_path.as_ref().unwrap()),
        f.dir.path().join("Documents/Granola")
    );
    let serialized = serde_json::to_value(report)?;
    assert_eq!(serialized["ai_tools"][0]["kind"], "ai");
    assert_eq!(serialized["apps"][0]["kind"], "app");
    assert!(!f
        .env
        .discover_all("bandito")
        .ai_tools
        .iter()
        .any(|t| t.connected));
    Ok(())
}

#[test]
fn ssh_aliases_handle_multiple_hosts_comments_and_section_boundaries() -> Result<()> {
    let f = Fixture::new()?;
    f.file(
        ".ssh/config",
        r#"
Host box "other" *.example !excluded test? # group
    HostName = build.example # host
    user=builder
    Port 2222
    IdentityFile ~/.ssh/private
Host *
    User ignore
Host badport
    Port invalid
Match all
    HostName not-a-host
Host BOX
    User later
Include ~/.ssh/private
"#,
    )?;
    let hosts = f.env.discover_all("bandito").ssh_hosts;
    assert_eq!(
        hosts.iter().map(|h| h.alias.as_str()).collect::<Vec<_>>(),
        ["box", "other", "badport"]
    );
    for h in &hosts[..2] {
        assert_eq!(h.hostname.as_deref(), Some("build.example"));
        assert_eq!(h.user.as_deref(), Some("builder"));
        assert_eq!(h.port, Some(2222));
    }
    assert!(hosts[2].hostname.is_none() && hosts[2].port.is_none() && hosts[2].user.is_none());
    Ok(())
}

#[cfg(unix)]
#[test]
fn discovery_and_edits_ignore_symlinks_to_other_files() -> Result<()> {
    use std::os::unix::fs::symlink;
    let f = Fixture::new()?;
    let other = f.file(".ssh/other", "Host unrelated\n")?;
    symlink(&other, f.dir.path().join(".ssh/config"))?;
    symlink(&other, f.dir.path().join(".claude.json"))?;
    assert!(f.env.discover_all("bandito").ssh_hosts.is_empty());
    assert!(f.connect("claude-code").is_err());
    assert_eq!(fs::read_to_string(other)?, "Host unrelated\n");
    Ok(())
}

#[test]
fn empty_exports_do_not_create_a_meeting_topic() -> Result<()> {
    let f = Fixture::new()?;
    let vault = Vault::open(f.dir.path().join("vault"))?;
    let dir = f.dir.path().join("exports");
    fs::create_dir(&dir)?;
    let report = f.env.import_granola_from_dir(&dir, &vault, 10)?;
    assert_eq!(report.scanned_files, 0);
    assert!(vault.get_topic("calls")?.is_none());
    f.file("exports/blank.md", " \n\n")?;
    f.file("exports/metadata.md", "---\ndate: 2026-03-01\n---\n")?;
    let report = f.env.import_granola_from_dir(&dir, &vault, 10)?;
    assert_eq!(
        (
            report.scanned_files,
            report.imported_notes,
            report.imported_tasks
        ),
        (2, 0, 0)
    );
    assert!(vault.get_topic("calls")?.is_none());
    Ok(())
}

#[test]
fn granola_imports_newest_markdown_once_with_complete_tasks_and_unicode_preview() -> Result<()> {
    let f = Fixture::new()?;
    let vault = Vault::open(f.dir.path().join("vault"))?;
    let dir = f.dir.path().join("exports");
    let paths = [
        f.file("exports/old.md", "# Older\n")?,
        f.file("exports/conflict.md", "# Same meeting\n- [ ] stale")?,
        f.file(
            "exports/new.md",
            &format!(
                "---\nx: y\n---\n# Same meeting\r\n  \r\n{}\r\n- [ ] follow up\n- [x] done",
                "я".repeat(4100)
            ),
        )?,
        f.file("exports/No heading.md", " Plain text \r\n- [ ] more\n")?,
    ];
    for (i, p) in paths.iter().enumerate() {
        fs::File::open(p)?
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(10000 + i as u64))?;
    }
    f.file("exports/other.txt", "noise")?;
    f.file("exports/sub/nested.md", "# Nested")?;
    vault.create_note("home", "Same meeting", "", "test")?;
    let report = f.env.import_granola_from_dir(&dir, &vault, 3)?;
    assert_eq!(
        (
            report.scanned_files,
            report.imported_notes,
            report.imported_tasks
        ),
        (3, 2, 2)
    );
    let topic = vault.get_topic("calls")?.unwrap();
    assert_eq!(
        (
            topic.title.as_str(),
            topic.group.as_str(),
            topic.icon.as_str()
        ),
        ("Созвоны (Granola)", "Главное", "mic")
    );
    assert_eq!(
        topic
            .notes
            .iter()
            .find(|n| n.title == "Same meeting")
            .unwrap()
            .body,
        "я".repeat(4000)
    );
    assert!(topic
        .notes
        .iter()
        .any(|n| n.title == "No heading" && n.body == "Plain text\n- [ ] more"));
    let texts = topic
        .tasks
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(texts, ["more", "follow up"]);
    let second = f.env.import_granola_from_dir(&dir, &vault, 3)?;
    assert_eq!(
        (
            second.scanned_files,
            second.imported_notes,
            second.imported_tasks
        ),
        (3, 0, 0)
    );
    Ok(())
}

#[test]
fn granola_resumes_saved_tasks_and_serializes_simultaneous_imports() -> Result<()> {
    let f = Fixture::new()?;
    let vault = Vault::open(f.dir.path().join("vault"))?;
    let dir = f.dir.path().join("exports");
    f.file("exports/meeting.md", "# Weekly\n- [ ] sent\n- [ ] call\n")?;
    vault.create_topic("calls", "Встречи", "Мои встречи")?;
    vault.add_task("calls", "sent", "Granola · Weekly")?;
    let import = || f.env.import_granola_from_dir(&dir, &vault, 10);
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(import);
        let b = scope.spawn(import);
        (a.join().unwrap(), b.join().unwrap())
    });
    let (a, b) = (a?, b?);
    assert_eq!(a.imported_notes + b.imported_notes, 1);
    assert_eq!(a.imported_tasks + b.imported_tasks, 1);
    let calls = vault.get_topic("calls")?.unwrap();
    assert_eq!(calls.tasks.len(), 2);
    assert_eq!(calls.title, "Мои встречи");
    assert!(calls.tasks.iter().all(|t| t.source == "Granola · Weekly"));
    Ok(())
}

#[test]
fn zero_import_limit_defaults_to_ten_and_existing_titles_are_skipped() -> Result<()> {
    let f = Fixture::new()?;
    let vault = Vault::open(f.dir.path().join("vault"))?;
    vault.create_topic("calls", "Встречи", "Мои встречи")?;
    vault.create_note("calls", "Existing", "keep this", "manual")?;
    for i in 0..12 {
        f.file(&format!("exports/{i}.md"), "# Existing\n- [ ] ignored")?;
    }
    let report = f
        .env
        .import_granola_from_dir(&f.dir.path().join("exports"), &vault, 0)?;
    assert_eq!(
        (
            report.scanned_files,
            report.imported_notes,
            report.imported_tasks
        ),
        (10, 0, 0)
    );
    Ok(())
}
