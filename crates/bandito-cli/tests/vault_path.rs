use std::process::Command;

#[test]
fn vault_flag_and_environment_select_the_expected_vault() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("legacy");
    let primary = dir.path().join("primary");
    let explicit = dir.path().join("explicit");
    for (env, flag, expected) in [
        (None, None, &legacy),
        (Some(&primary), None, &primary),
        (Some(&primary), Some(&explicit), &explicit),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_bandito"));
        command
            .env_remove("BANDITO_VAULT")
            .env("KORA_VAULT", &legacy);
        if let Some(path) = env {
            command.env("BANDITO_VAULT", path);
        }
        if let Some(path) = flag {
            command.arg("--vault").arg(path);
        }
        let output = command.arg("status").output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let real = expected.canonicalize().unwrap();
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .any(|line| line == format!("Vault: {}", real.display())));
        assert!(real.join(".bandito/settings.json").is_file());
    }
}
