use super::*;
use tempfile::tempdir;

#[test]
fn encrypted_roundtrip_permissions_and_delete() -> Result<()> {
    let dir = tempdir()?;
    let vault = SecretVault::open(dir.path())?;
    let key = fs::read(dir.path().join("master.key"))?;
    assert_eq!(key.len(), 32);
    let db = dir.path().join(DATABASE);
    assert_eq!(vault.get("service")?, None);
    vault.set("service", "fictional credential", "testing")?;
    let first: Vec<Entry> = serde_json::from_slice(&fs::read(&db)?)?;
    vault.set("service", "fictional credential", "updated")?;
    let raw = fs::read_to_string(&db)?;
    assert!(!raw.contains("fictional credential"));
    let second: Vec<Entry> = serde_json::from_str(&raw)?;
    assert_eq!(second.len(), 1);
    assert_ne!(first[0].sealed.nonce_b64, second[0].sealed.nonce_b64);
    assert_eq!(STANDARD.decode(&second[0].sealed.nonce_b64)?.len(), 12);
    assert_ne!(
        first[0].sealed.ciphertext_b64,
        second[0].sealed.ciphertext_b64
    );
    #[cfg(unix)]
    for path in [&db, &dir.path().join("master.key")] {
        assert_eq!(fs::metadata(path)?.permissions().mode() & 0o777, 0o600);
    }
    let reopened = SecretVault::open(dir.path())?;
    assert_eq!(fs::read(dir.path().join("master.key"))?, key);
    assert_eq!(
        reopened.get("service")?.as_deref(),
        Some("fictional credential")
    );
    let meta = serde_json::to_value(reopened.list_meta()?)?;
    assert_eq!(meta[0].as_object().unwrap().len(), 3);
    assert_eq!(meta[0]["name"], "service");
    assert_eq!(meta[0]["note"], "updated");
    assert!(meta[0]["updated_at"].is_string());
    assert!(reopened.delete("service")?);
    assert!(!reopened.delete("service")?);
    assert_eq!(vault.get("service")?, None);
    Ok(())
}

#[test]
fn metadata_is_visible_but_tampering_fails_authentication() -> Result<()> {
    let dir = tempdir()?;
    let vault = SecretVault::open(dir.path())?;
    vault.set("one", "example value", "")?;
    let mut entries = vault.entries()?;
    entries[0].meta.name = "two".to_owned();
    vault.save(&entries)?;
    assert_eq!(vault.list_meta()?[0].name, "two");
    assert!(vault.get("two").is_err());
    entries[0].sealed.nonce_b64 = STANDARD.encode([0]);
    vault.save(&entries)?;
    assert!(vault.get("two").is_err());
    fs::remove_file(dir.path().join("master.key"))?;
    assert!(SecretVault::open(dir.path()).is_err());
    Ok(())
}

#[test]
fn concurrent_opens_and_writes_preserve_every_entry() -> Result<()> {
    let dir = tempdir()?;
    let barrier = std::sync::Barrier::new(6);
    std::thread::scope(|scope| -> Result<()> {
        let mut threads = Vec::new();
        for i in 0..6 {
            let (dir, barrier) = (dir.path(), &barrier);
            threads.push(scope.spawn(move || {
                barrier.wait();
                SecretVault::open(dir)?.set(&i.to_string(), &format!("sample-{i}"), "")
            }));
        }
        for thread in threads {
            thread.join().unwrap()?;
        }
        Ok(())
    })?;
    let vault = SecretVault::open(dir.path())?;
    assert_eq!(vault.list_meta()?.len(), 6);
    for i in 0..6 {
        assert_eq!(vault.get(&i.to_string())?, Some(format!("sample-{i}")));
    }
    Ok(())
}

#[test]
fn redaction_handles_repeats_unicode_overlaps_and_short_values() -> Result<()> {
    let dir = tempdir()?;
    let vault = SecretVault::open(dir.path())?;
    for (name, value) in [
        ("a", "demo-long"),
        ("b", "ключ"),
        ("c", "tiny"),
        ("d", "ny12"),
        ("e", "да"),
    ] {
        vault.set(name, value, "")?;
    }
    assert_eq!(
        vault.redact_text("demo-long ключ tiny12 ключ да")?,
        (
            "[REDACTED:a] [REDACTED:b] [REDACTED:c][REDACTED:d] [REDACTED:b] да".into(),
            5
        )
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn child_receives_secret_and_both_output_streams_are_redacted() -> Result<()> {
    let dir = tempdir()?;
    let vault = SecretVault::open(dir.path())?;
    vault.set("demo", "fixture token", "")?;
    vault.set("pin", "42", "")?;
    let key = "BANDITO_CHILD_ENV_TEST";
    let before = std::env::var_os(key);
    let refs = BTreeMap::from([
        (key.to_owned(), "demo".into()),
        ("PIN".into(), "pin".into()),
    ]);
    let script = r#"[ "$BANDITO_CHILD_ENV_TEST" = 'fixture token' ] || exit 8
printf '%s' "$BANDITO_CHILD_ENV_TEST"
printf '%s+%s' "$PIN" "$BANDITO_CHILD_ENV_TEST" >&2
exit 7"#;
    let result = vault.run_with_secrets(&refs, "/bin/sh", &["-c".into(), script.into()])?;
    assert_eq!(result.status_code, 7);
    assert_eq!(result.stdout, "[REDACTED:demo]");
    assert_eq!(result.stderr, "[REDACTED:pin]+[REDACTED:demo]");
    assert_eq!(result.redacted_count, 3);
    assert_eq!(std::env::var_os(key), before);
    assert!(vault
        .run_with_secrets(
            &BTreeMap::from([("X".into(), "missing".into())]),
            "/bin/true",
            &[]
        )
        .is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn child_output_fails_closed_if_a_marker_contains_a_secret() -> Result<()> {
    let dir = tempdir()?;
    let vault = SecretVault::open(dir.path())?;
    vault.set("marker-name", "marker", "")?;
    let refs = BTreeMap::from([("TOKEN".into(), "marker-name".into())]);
    let result = vault.run_with_secrets(
        &refs,
        "/bin/sh",
        &["-c".into(), r#"printf '%s' "$TOKEN""#.into()],
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "command output could not be safely redacted"
    );
    Ok(())
}

#[test]
fn credential_grants_are_authenticated_and_stale_edits_cannot_restore_access() -> Result<()> {
    use serde_json::{json, Value};
    let dir = tempdir()?;
    let store = SecretVault::open(dir.path())?;
    let mut input =
        json!({"title":"Fixture","category":"api","password":"fake-fixture","allowAgents":true});
    let original = store.save_password(serde_json::from_value(input.clone())?)?;
    assert!(store.get(&format!("cred:{}", original.id))?.is_none());
    assert!(store.list_meta()?.is_empty());
    store.set_password_agent_access(&original.id, false)?;
    input["id"] = json!(original.id);
    assert!(store
        .save_password(serde_json::from_value(input.clone())?)
        .is_err());
    input["expectedUpdatedAt"] = json!(original.updated_at);
    assert!(store
        .save_password(serde_json::from_value(input.clone())?)
        .is_err());
    let fresh = store.list_passwords()?.pop().unwrap();
    input["expectedUpdatedAt"] = json!(fresh.updated_at);
    input["allowAgents"] = json!(false);
    input["password"] = json!("updated-fixture");
    store.save_password(serde_json::from_value(input)?)?;
    assert_eq!(
        store.reveal_password(&original.id)?.password,
        "updated-fixture"
    );

    let path = dir.path().join(credentials::DATABASE);
    let mut db: Value = serde_json::from_reader(File::open(&path)?)?;
    db[0]["index"]["allowAgents"] = json!(true);
    fs::write(path, serde_json::to_vec(&db)?)?;
    assert!(store.list_allowed_passwords().is_err());
    assert!(store.allowed_password(&original.id).is_err());
    Ok(())
}
