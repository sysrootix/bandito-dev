use super::*;
use anyhow::Result;
use bandito_core::Vault;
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
            "/Applications/Bandito CLI/bandito",
            &self.dir.path().join("My vault"),
            &["work".into(), "calls".into()],
        )
    }
}

#[test]
fn public_scope_is_dynamic_and_an_empty_manual_scope_stays_empty() -> Result<()> {
    let f = Fixture::new()?;
    let path = f.file(".gemini/settings.json", "{}")?;
    for (allowed, expected) in [
        (None, vec!["--vault", "/fixture", "mcp"]),
        (
            Some(&[][..]),
            vec!["--vault", "/fixture", "mcp", "--topics", ""],
        ),
    ] {
        f.env.connect_scoped_tool(
            "gemini",
            "bandito",
            std::path::Path::new("/fixture"),
            allowed,
        )?;
        let config: Value = serde_json::from_slice(&fs::read(&path)?)?;
        assert_eq!(config["mcpServers"]["bandito"]["args"], json!(expected));
    }
    Ok(())
}

fn json_round_trip(id: &str, filename: &str) -> Result<()> {
    let f = Fixture::new()?;
    let original = r#"{ "hooks":{"AfterAgent":[{"command":"notify"}]},"security":{"auth":{"selectedType":"oauth-personal"}},"keep": [1, null, "yes"], "mcpServers": {"other": {"env":{"A":"B"}}, "bandito":{"command":"bandito","args":["mcp","--topics",""],"env":{"EDITOR":"cat"}}}, "large": 123456789012345678901234567890 }"#;
    let path = f.file(filename, original)?;
    let backup = path.with_added_extension("bak");
    f.connect(id)?;
    let connected = fs::read_to_string(&path)?;
    let before: Value = serde_json::from_str(original)?;
    let actual: Value = serde_json::from_str(&connected)?;
    let mut expected = before.clone();
    expected["mcpServers"]["bandito"] = json!({"env":{"EDITOR":"cat"},"command":"/Applications/Bandito CLI/bandito","args":["--vault", f.dir.path().join("My vault"), "mcp", "--topics", "work,calls"]});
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
fn gemini_preserves_settings_and_rotates_backup_only_on_change() -> Result<()> {
    json_round_trip("gemini", ".gemini/settings.json")
}

#[cfg(unix)]
#[test]
fn gemini_detection_uses_the_cli_or_antigravity_without_running_them() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for name in [
        ".npm-global/bin/gemini",
        ".local/bin/agy",
        "bin/gemini",
        "bin/agy",
        ".gemini/antigravity-cli",
        ".gemini/settings.json",
    ] {
        let mut f = Fixture::new()?;
        let path = f.dir.path().join(name);
        if name.ends_with("antigravity-cli") {
            fs::create_dir_all(&path)?;
        } else {
            f.file(name, "{}")?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        }
        f.env.search_path = Some(f.dir.path().join("bin").into_os_string());
        let report = f.env.discover_all("bandito");
        let tool = report.ai_tools.iter().find(|t| t.id == "gemini").unwrap();
        assert!(tool.installed && tool.can_auto_connect && !tool.connected);
        assert_eq!(
            tool.detected_path.as_deref().map(Path::new),
            Some(path.as_path())
        );
        assert_eq!(
            f.env.gemini_executable().is_some(),
            name.ends_with("/gemini")
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn prefers_the_users_gemini_installation_over_a_stale_system_copy() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new()?;
    let global = f.file("bin/gemini", "")?;
    let user = f.file(".npm-global/bin/gemini", "")?;
    f.env.search_path = Some(global.parent().unwrap().as_os_str().to_owned());
    fs::set_permissions(&global, fs::Permissions::from_mode(0o700))?;
    assert_eq!(f.env.gemini_executable(), Some(global));
    fs::set_permissions(&user, fs::Permissions::from_mode(0o700))?;
    assert_eq!(f.env.gemini_executable(), Some(user));
    Ok(())
}

#[test]
fn cursor_updates_only_its_server() -> Result<()> {
    json_round_trip("cursor", ".cursor/mcp.json")
}

#[test]
fn windsurf_preserves_mcp_config_and_rotates_backup_only_on_change() -> Result<()> {
    json_round_trip("windsurf", ".codeium/windsurf/mcp_config.json")
}

#[test]
fn antigravity_preserves_mcp_config_and_rotates_backup_only_on_change() -> Result<()> {
    json_round_trip("antigravity", ".gemini/config/mcp_config.json")
}

#[cfg(unix)]
#[test]
fn cursor_windsurf_and_antigravity_detection_uses_dirs_or_executables() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for (id, evidence, expected, is_dir) in [
        ("cursor", ".cursor", ".cursor", true),
        ("cursor", "bin/cursor", "bin/cursor", false),
        ("cursor", ".cursor/mcp.json", ".cursor", false),
        ("windsurf", ".codeium/windsurf", ".codeium/windsurf", true),
        (
            "windsurf",
            ".codeium/windsurf/mcp_config.json",
            ".codeium/windsurf",
            false,
        ),
        (
            "antigravity",
            ".gemini/antigravity-cli",
            ".gemini/antigravity-cli",
            true,
        ),
        (
            "antigravity",
            ".gemini/antigravity",
            ".gemini/antigravity",
            true,
        ),
        ("antigravity", ".local/bin/agy", ".local/bin/agy", false),
        ("antigravity", "bin/agy", "bin/agy", false),
        (
            "antigravity",
            ".gemini/config/mcp_config.json",
            ".gemini/config/mcp_config.json",
            false,
        ),
    ] {
        let mut f = Fixture::new()?;
        let path = f.dir.path().join(evidence);
        if is_dir {
            fs::create_dir_all(&path)?;
        } else {
            f.file(evidence, "{}")?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        }
        f.env.search_path = Some(f.dir.path().join("bin").into_os_string());
        let report = f.env.discover_all("bandito");
        let tool = report.ai_tools.iter().find(|t| t.id == id).unwrap();
        assert!(tool.installed && tool.can_auto_connect && !tool.connected);
        assert_eq!(
            tool.detected_path.as_deref().map(Path::new),
            Some(f.dir.path().join(expected).as_path())
        );
    }
    Ok(())
}

#[test]
fn codex_preserves_comments_and_handles_inline_and_dotted_tables() -> Result<()> {
    for original in [
        "# user settings\nmodel = 'original' # comment\n\n[mcp_servers.other]\ncommand = 'custom'\n\n[profiles.work]\nmodel = 'p'\n",
        "# user settings\nmcp_servers = {other = {command = 'custom'}, bandito = {command = 'bandito', args = ['mcp', '--topics', 'work']}}\n",
        "# user settings\nmcp_servers.other.command = 'custom'\nmcp_servers.bandito.command = 'bandito'\nmcp_servers.bandito.args = ['mcp', '--topics', 'work']\n",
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
        assert_eq!(server["command"].as_str(), Some("/Applications/Bandito CLI/bandito"));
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

const CLIENTS: [(&str, &str); 6] = [
    ("gemini", ".gemini/settings.json"),
    ("claude-code", ".claude.json"),
    ("cursor", ".cursor/mcp.json"),
    ("windsurf", ".codeium/windsurf/mcp_config.json"),
    ("antigravity", ".gemini/config/mcp_config.json"),
    ("codex", ".codex/config.toml"),
];

fn client_config(id: &str, entries: &[(&str, &str, &[&str])]) -> String {
    if id == "codex" {
        let mut text = "# Keep my settings\n".to_owned();
        for (key, command, args) in entries {
            text.push_str(&format!("[mcp_servers.{key}]\ncommand = {command:?}\nargs = {args:?}\nenv = {{ EDITOR = 'vi' }}\n"));
        }
        text
    } else {
        let mut servers = json!({});
        for (key, command, args) in entries {
            servers[*key] = json!({"command": command, "args": args, "env": {"EDITOR": "vi"}});
        }
        json!({"mcpServers": servers, "theme": "light"}).to_string()
    }
}

fn has_server(id: &str, text: &str, key: &str, command: &str, args: &[&str]) -> Result<bool> {
    Ok(if id == "codex" {
        let doc: toml_edit::DocumentMut = text.parse()?;
        doc["mcp_servers"].get(key).is_some_and(|entry| {
            entry["command"].as_str() == Some(command)
                && entry["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str())
                    .eq(args.iter().copied().map(Some))
                && entry["env"]["EDITOR"].as_str() == Some("vi")
        })
    } else {
        let doc: Value = serde_json::from_str(text)?;
        doc["mcpServers"][key] == json!({"command":command, "args":args, "env":{"EDITOR":"vi"}})
    })
}

#[test]
fn migrates_old_keys_and_topic_scopes_preserving_vault_and_options() -> Result<()> {
    let binary = "/new install/bandito";
    for (id, file) in CLIENTS {
        for (key, command, args) in [
            ("kora", "/old install/kora", &["mcp", "--topics", ""][..]),
            (
                "bandito",
                "kora",
                &["--vault", "/My Vault", "mcp", "--topics", "work"],
            ),
            ("kora", "/custom/bandito", &["mcp", "--topics=work"]),
            ("kora", "kora", &["mcp"]),
        ] {
            let mut f = Fixture::new()?;
            f.env = f.env.with_memory_cli(Some(Path::new(binary)));
            let original = client_config(id, &[(key, command, args), ("other", "other", &["mcp"])]);
            let path = f.file(file, &original)?;
            assert!(!f
                .env
                .discover_all("bandito")
                .ai_tools
                .iter()
                .any(|t| t.connected));
            f.env.migrate_mcp_configs(binary)?;
            let updated = fs::read_to_string(&path)?;
            let expected_args = &args[..args
                .iter()
                .position(|arg| arg.starts_with("--topics"))
                .unwrap_or(args.len())];
            assert!(has_server(id, &updated, "bandito", binary, expected_args)?);
            assert!(has_server(id, &updated, "other", "other", &["mcp"])?);
            assert!(!updated.contains("kora"));
            assert!(f
                .env
                .discover_all("bandito")
                .ai_tools
                .iter()
                .any(|t| t.id == id && t.connected));
            f.env.migrate_mcp_configs(binary)?;
            assert_eq!(fs::read_to_string(&path)?, updated);
            assert_eq!(
                fs::read_to_string(path.with_added_extension("bak"))?,
                original
            );
            f.env.disconnect_tool(id)?;
            let removed = fs::read_to_string(&path)?;
            assert!(!removed.contains("bandito"));
            assert!(has_server(id, &removed, "other", "other", &["mcp"])?);
        }
    }
    Ok(())
}

#[test]
fn migration_preserves_conflicts_and_removes_equivalent_duplicates() -> Result<()> {
    let args = &["mcp", "--topics", "work"][..];
    for (id, file) in CLIENTS {
        for (old_command, old_args, new_command) in [
            (
                "kora",
                &["mcp", "--topics", "private"][..],
                "/custom/bandito",
            ),
            ("other", args, "/custom/bandito"),
            ("kora", args, "other"),
            ("kora", &["--vault", "mcp", "status"], "/custom/bandito"),
        ] {
            let f = Fixture::new()?;
            let original = client_config(
                id,
                &[
                    ("kora", old_command, old_args),
                    ("bandito", new_command, args),
                ],
            );
            let path = f.file(file, &original)?;
            f.env.migrate_mcp_configs("bandito")?;
            let updated = fs::read_to_string(&path)?;
            if old_command == "other" || old_args.first() == Some(&"--vault") {
                assert!(has_server(id, &updated, "kora", old_command, old_args)?);
                assert!(has_server(id, &updated, "bandito", "bandito", &["mcp"])?);
            } else {
                assert_eq!(updated, original);
                assert!(!path.with_added_extension("bak").exists());
            }
        }
        let f = Fixture::new()?;
        let original = client_config(
            id,
            &[("kora", "kora", args), ("bandito", "/custom/bandito", args)],
        );
        let path = f.file(file, &original)?;
        f.env.migrate_mcp_configs("bandito")?;
        let updated = fs::read_to_string(&path)?;
        assert!(has_server(id, &updated, "bandito", "bandito", &["mcp"])?);
        assert!(!updated.contains("kora"));
        f.env.migrate_mcp_configs("bandito")?;
        assert_eq!(
            fs::read_to_string(path.with_added_extension("bak"))?,
            original
        );
    }
    Ok(())
}

#[test]
fn explicit_edits_migrate_owned_entries_and_protect_unrelated_commands() -> Result<()> {
    let args = &["mcp", "--topics", "work"][..];
    for (id, file) in CLIENTS {
        let f = Fixture::new()?;
        let path = f.file(file, &client_config(id, &[("kora", "kora", args)]))?;
        f.connect(id)?;
        let updated = fs::read_to_string(&path)?;
        assert!(!updated.contains("kora"));
        assert!(updated.contains("work,calls"));
        assert!(updated.contains("EDITOR"));
        f.connect(id)?;
        assert_eq!(fs::read_to_string(&path)?, updated);

        let original = client_config(
            id,
            &[
                ("kora", "kora", args),
                ("bandito", "bandito", &["mcp", "--topics=private"]),
            ],
        );
        f.file(file, &original)?;
        assert!(f.connect(id).is_err());
        assert_eq!(fs::read_to_string(&path)?, original);
        f.env.disconnect_tool(id)?;
        let removed = fs::read_to_string(&path)?;
        assert!(!removed.contains("kora") && !removed.contains("bandito"));

        for hq_args in [&["mcp"][..], &["mcp", "--token-file", "/tmp/token"]] {
            let original = client_config(id, &[("bandito", "/other/bandito", hq_args)]);
            f.file(file, &original)?;
            assert!(f.connect(id).is_err());
            f.env.disconnect_tool(id)?;
            assert_eq!(fs::read_to_string(&path)?, original);
        }

        let original = client_config(id, &[("kora", "other", args), ("bandito", "other", args)]);
        f.file(file, &original)?;
        assert!(!f
            .env
            .discover_all("bandito")
            .ai_tools
            .iter()
            .any(|t| t.connected));
        assert!(f.connect(id).is_err());
        f.env.disconnect_tool(id)?;
        assert_eq!(fs::read_to_string(&path)?, original);

        let original = client_config(id, &[("kora", "kora", args), ("bandito", "other", args)]);
        f.file(file, &original)?;
        f.env.disconnect_tool(id)?;
        let updated = fs::read_to_string(&path)?;
        assert!(!updated.contains("kora"));
        assert!(has_server(id, &updated, "bandito", "other", args)?);
        f.env.disconnect_tool(id)?;
        assert_eq!(
            fs::read_to_string(path.with_added_extension("bak"))?,
            original
        );
    }
    Ok(())
}

#[test]
fn malformed_client_does_not_block_migration_of_others() -> Result<()> {
    let f = Fixture::new()?;
    let malformed = f.file(".claude.json", "{")?;
    let cursor = f.file(
        ".cursor/mcp.json",
        &client_config("cursor", &[("kora", "kora", &["mcp"])]),
    )?;
    assert!(f.env.migrate_mcp_configs("bandito").is_err());
    assert_eq!(fs::read_to_string(malformed)?, "{");
    assert!(has_server(
        "cursor",
        &fs::read_to_string(cursor)?,
        "bandito",
        "bandito",
        &["mcp"]
    )?);
    assert!(!f.dir.path().join(".codex").exists());
    Ok(())
}

#[test]
fn refuses_to_overwrite_malformed_or_incompatible_config() -> Result<()> {
    let f = Fixture::new()?;
    for (id, filename, data) in [
        ("claude-code", ".claude.json", "{"),
        ("gemini", ".gemini/settings.json", "{"),
        ("cursor", ".cursor/mcp.json", r#"{"mcpServers":null}"#),
        (
            "windsurf",
            ".codeium/windsurf/mcp_config.json",
            r#"{"mcpServers":null}"#,
        ),
        (
            "antigravity",
            ".gemini/config/mcp_config.json",
            r#"{"mcpServers":null}"#,
        ),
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
    for (id, file) in CLIENTS {
        f.env.disconnect_tool(id)?;
        let path = f.dir.path().join(file);
        assert!(!path.exists());
        f.env.connect_tool(id, "bandito", f.dir.path(), &[])?;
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
    for folder in [
        ".cursor",
        ".codeium/windsurf",
        ".ollama",
        ".gemini/antigravity-cli",
        "Documents/Granola",
    ] {
        fs::create_dir_all(f.dir.path().join(folder))?;
    }
    fs::create_dir_all(f.env.config_path("Claude").unwrap())?;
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

#[test]
fn desktop_connections_use_dynamic_public_scope_and_refresh_preserves_hint_preference() -> Result<()>
{
    let f = Fixture::new()?;
    let binary = "/app/bandito";
    let vault = Path::new("/vault");
    for (id, filename) in CLIENTS {
        let path = f.file(
            filename,
            &client_config(
                id,
                &[(
                    "bandito",
                    binary,
                    &["--vault", "/vault", "mcp", "--topics", "a,b"],
                )],
            ),
        )?;
        f.env.refresh_mcp_configs(None)?;
        assert!(has_server(
            id,
            &fs::read_to_string(&path)?,
            "bandito",
            binary,
            &["--vault", "/vault", "mcp"]
        )?);
        f.env.connect_agent(id, binary, vault)?;
        if !matches!(id, "cursor" | "windsurf" | "antigravity") {
            assert!(f.env.memory_instruction_enabled(id)?);
            f.env.set_memory_instruction(id, false)?;
            f.env.migrate_mcp_configs(binary)?;
            assert!(!f.env.memory_instruction_enabled(id)?);
            f.env.set_memory_instruction(id, true)?;
        }
        f.env.disconnect_agent(id)?;
        if !matches!(id, "cursor" | "windsurf" | "antigravity") {
            assert!(!f.env.memory_instruction_enabled(id)?);
        }
    }
    Ok(())
}

#[test]
fn claude_desktop_connect_and_disconnect_uses_config_dir() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let config_dir = dir.path().join("custom-config");
    fs::create_dir_all(config_dir.join("Claude"))?;
    let env = DiscoveryEnv::new(dir.path().to_owned()).with_config_dir(config_dir.clone());
    let report = env.discover_all("bandito");
    let desktop = report
        .ai_tools
        .iter()
        .find(|t| t.id == "claude-desktop")
        .expect("claude-desktop in discovery report");
    assert!(desktop.installed);
    assert!(!desktop.connected);
    assert!(desktop.can_auto_connect);

    let vault = dir.path().join("vault");
    env.connect_agent("claude-desktop", "/usr/local/bin/bandito", &vault)?;
    let cfg_path = config_dir.join("Claude/claude_desktop_config.json");
    assert!(cfg_path.is_file());
    let connected_report = env.discover_all("bandito");
    let desktop = connected_report
        .ai_tools
        .iter()
        .find(|t| t.id == "claude-desktop")
        .unwrap();
    assert!(desktop.connected);

    env.disconnect_agent("claude-desktop")?;
    let disconnected_report = env.discover_all("bandito");
    let desktop = disconnected_report
        .ai_tools
        .iter()
        .find(|t| t.id == "claude-desktop")
        .unwrap();
    assert!(!desktop.connected);
    Ok(())
}
