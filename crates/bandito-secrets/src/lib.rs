use anyhow::{anyhow, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chacha20poly1305::{
    aead::{Aead, Payload},
    ChaCha20Poly1305, KeyInit, Nonce,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecretMeta {
    pub name: String,
    pub note: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RedactedCommandOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub redacted_count: usize,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    #[serde(flatten)]
    meta: SecretMeta,
    #[serde(flatten)]
    sealed: Sealed,
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    nonce_b64: String,
    ciphertext_b64: String,
}

mod credentials;
mod totp;
pub use credentials::{PasswordBulkAction, PasswordDetails, PasswordSummary, SavePasswordInput};
pub use totp::TotpCodes;

const DATABASE: &str = "secrets.enc.json";

/// Local store. Names, notes and timestamps are public metadata.
pub struct SecretVault {
    dir: PathBuf,
    cipher: ChaCha20Poly1305,
}

// Lock a stable inode: replacing the database itself must not release the writer lock.
fn writer_lock(dir: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let lock = options.open(dir.join(".secrets.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn persist(dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn master_key(dir: &Path) -> Result<[u8; 32]> {
    let path = dir.join("master.key");
    match fs::symlink_metadata(&path) {
        Ok(meta) => ensure!(meta.is_file(), "master.key must be a regular file"),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            ensure!(
                !dir.join(DATABASE).try_exists()?
                    && !dir.join(credentials::DATABASE).try_exists()?,
                "missing key for existing secrets"
            );
            let mut key = [0; 32];
            OsRng.try_fill_bytes(&mut key)?;
            persist(dir, &path, &key)?;
        }
        Err(e) => return Err(e.into()),
    }
    let mut file = File::open(path)?;
    #[cfg(unix)]
    if file.metadata()?.permissions().mode() & 0o7777 != 0o600 {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    ensure!(file.metadata()?.len() == 32, "invalid master.key size");
    let mut key = [0; 32];
    file.read_exact(&mut key)?;
    Ok(key)
}

impl SecretVault {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(&dir)?;
        let dir = fs::canonicalize(dir)?;
        for name in [".secrets.lock", DATABASE, credentials::DATABASE] {
            match fs::symlink_metadata(dir.join(name)) {
                Ok(m) => ensure!(m.is_file(), "unexpected secret storage file"),
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        let _lock = writer_lock(&dir)?;
        let key = Sha256::new()
            .chain_update(b"bandito/secrets/chacha20poly1305/v1")
            .chain_update(master_key(&dir)?)
            .finalize();
        Ok(Self {
            dir,
            cipher: ChaCha20Poly1305::new(&key),
        })
    }

    /// Both desktop and MCP must use the store belonging to the selected memory vault.
    pub fn for_vault(root: &Path) -> Result<Self> {
        let metadata = root.join(".bandito");
        ensure!(
            fs::symlink_metadata(&metadata)?.is_dir(),
            "invalid vault metadata"
        );
        let path = metadata.join("secrets");
        match fs::symlink_metadata(&path) {
            Ok(m) => ensure!(m.is_dir(), "invalid secrets directory"),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        Self::open(path)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        match File::open(self.dir.join(DATABASE)) {
            Ok(file) => Ok(serde_json::from_reader(file).context("invalid secrets database")?),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(err.into()),
        }
    }

    fn save(&self, entries: &[Entry]) -> Result<()> {
        persist(
            &self.dir,
            &self.dir.join(DATABASE),
            &serde_json::to_vec(entries)?,
        )
    }

    pub fn set(&self, name: &str, value: &str, note: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "empty secret name");
        let _lock = writer_lock(&self.dir)?;
        let mut entries = self.entries()?;
        let meta = SecretMeta {
            name: name.to_owned(),
            note: note.to_owned(),
            updated_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)?
                .as_millis()
                .to_string(),
        };
        let entry = self.encrypt(meta, value.as_bytes())?;
        entries.retain(|e| e.meta.name != name);
        entries.push(entry);
        self.save(&entries)
    }

    fn encrypt(&self, meta: SecretMeta, bytes: &[u8]) -> Result<Entry> {
        let sealed = self.seal(bytes, &serde_json::to_vec(&meta)?)?;
        Ok(Entry { meta, sealed })
    }

    fn seal(&self, bytes: &[u8], aad: &[u8]) -> Result<Sealed> {
        let mut nonce = [0; 12];
        OsRng.try_fill_bytes(&mut nonce)?;
        let ciphertext = self
            .cipher
            .encrypt((&nonce).into(), Payload { msg: bytes, aad })
            .map_err(|_| anyhow!("secret encryption failed"))?;
        Ok(Sealed {
            nonce_b64: STANDARD.encode(nonce),
            ciphertext_b64: STANDARD.encode(ciphertext),
        })
    }

    fn decrypt(&self, entry: &Entry) -> Result<String> {
        let bytes = self.unseal(&entry.sealed, &serde_json::to_vec(&entry.meta)?)?;
        Ok(String::from_utf8(bytes)?)
    }

    fn unseal(&self, sealed: &Sealed, aad: &[u8]) -> Result<Vec<u8>> {
        let nonce: [u8; 12] = STANDARD
            .decode(&sealed.nonce_b64)?
            .try_into()
            .map_err(|_| anyhow!("invalid nonce length"))?;
        self.cipher
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &STANDARD.decode(&sealed.ciphertext_b64)?,
                    aad,
                },
            )
            .map_err(|_| anyhow!("secret authentication failed"))
    }

    pub fn get(&self, name: &str) -> Result<Option<String>> {
        self.entries()?
            .iter()
            .find(|e| e.meta.name == name)
            .map(|e| self.decrypt(e))
            .transpose()
    }

    pub fn delete(&self, name: &str) -> Result<bool> {
        let _lock = writer_lock(&self.dir)?;
        let mut entries = self.entries()?;
        let Some(index) = entries.iter().position(|e| e.meta.name == name) else {
            return Ok(false);
        };
        entries.remove(index);
        self.save(&entries)?;
        Ok(true)
    }

    pub fn list_meta(&self) -> Result<Vec<SecretMeta>> {
        Ok(self.entries()?.into_iter().map(|e| e.meta).collect())
    }

    fn values(&self) -> Result<BTreeMap<String, String>> {
        self.entries()?
            .into_iter()
            .map(|entry| {
                let value = self.decrypt(&entry)?;
                Ok((entry.meta.name, value))
            })
            .collect()
    }

    pub fn redact_text(&self, text: &str) -> Result<(String, usize)> {
        Ok(redact(text, &self.values()?, 4))
    }

    pub fn run_with_secrets(
        &self,
        env_refs: &BTreeMap<String, String>,
        program: &str,
        args: &[String],
    ) -> Result<RedactedCommandOutput> {
        // Keep the same snapshot through execution, even if a secret is rotated meanwhile.
        let values = self.values()?;
        let mut command = Command::new(program);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command.args(args);
        for (var, name) in env_refs {
            let value = values
                .get(name)
                .with_context(|| format!("unknown secret: {name}"))?;
            ensure!(
                !var.is_empty() && !var.contains(['=', '\0']) && !value.contains('\0'),
                "invalid child environment"
            );
            command.env(var, value);
        }
        let output = command.output()?;
        // Child output also masks short values. A short token can still be echoed by a command.
        let (stdout, out_count) = redact(&String::from_utf8_lossy(&output.stdout), &values, 1);
        let (stderr, err_count) = redact(&String::from_utf8_lossy(&output.stderr), &values, 1);
        // A public name can itself contain a credential, or a value can match the marker.
        // In that case returning even the redacted text would disclose it.
        ensure!(
            !values
                .values()
                .any(|v| !v.is_empty() && (stdout.contains(v) || stderr.contains(v))),
            "command output could not be safely redacted"
        );
        Ok(RedactedCommandOutput {
            status_code: output.status.code().unwrap_or(-1),
            stdout,
            stderr,
            redacted_count: out_count + err_count,
        })
    }
}

fn redact(text: &str, values: &BTreeMap<String, String>, min_chars: usize) -> (String, usize) {
    let mut patterns: Vec<_> = values
        .iter()
        .filter(|(_, v)| v.chars().take(min_chars).count() == min_chars)
        .collect();
    patterns.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    let mut result = String::new();
    let mut covered = 0;
    let mut count = 0;
    // Match against the original input only. Mask the union of overlapping spans.
    for (start, ch) in text.char_indices() {
        if let Some((name, value)) = patterns
            .iter()
            .find(|(_, v)| text[start..].starts_with(v.as_str()))
        {
            let end = start + value.len();
            if end > covered {
                result.push_str("[REDACTED:");
                result.push_str(name);
                result.push(']');
                covered = end;
                count += 1;
            }
        } else if start >= covered {
            result.push(ch);
        }
    }
    (result, count)
}

#[cfg(test)]
mod tests;
