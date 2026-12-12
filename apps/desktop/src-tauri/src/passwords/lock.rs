use crate::{cloud::storage, Result, Services, Shared};
use argon2::{
    password_hash::{rand_core::OsRng, SaltString},
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::State;

const FILE: &str = ".bandito/password-lock.json";
const ERROR: &str = "Не удалось проверить блокировку паролей.";
const DENIED: &str = "Неверный PIN или пароль.";

fn path(root: &Path) -> Result<PathBuf> {
    storage::safe_path(root, Path::new(FILE)).map_err(|_| ERROR.into())
}

fn read(root: &Path) -> Result<Option<String>> {
    match fs::read(path(root)?) {
        Ok(bytes) => serde_json::from_slice::<String>(&bytes)
            .map(Some)
            .map_err(|_| ERROR.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ERROR.into()),
    }
}

pub(crate) fn check(s: &Services) -> Result<()> {
    if let Some(hash) = read(s.vault.root())? {
        if s.unlocked.as_ref() != Some(&hash) {
            return Err("PASSWORD_LOCKED".into());
        }
    }
    Ok(())
}

fn hash(pin: &str) -> Result<String> {
    if pin.chars().count() < 6 {
        return Err("Введите не менее 6 символов.".into());
    }
    Argon2::default()
        .hash_password(pin.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|h| h.to_string())
        .map_err(|_| ERROR.into())
}

fn verify(hash: &str, pin: &str) -> Result<()> {
    let parsed = PasswordHash::new(hash).map_err(|_| ERROR)?;
    Argon2::default()
        .verify_password(pin.as_bytes(), &parsed)
        .map_err(|_| DENIED.into())
}

#[tauri::command]
pub(crate) async fn password_lock_enabled(state: State<'_, Shared>) -> Result<bool> {
    crate::with_services(state, |s| Ok(read(s.vault.root())?.is_some())).await
}

// None unlocks this app session. An empty replacement disables the lock.
#[tauri::command]
pub(crate) async fn password_lock(
    state: State<'_, Shared>,
    pin: String,
    replacement: Option<String>,
) -> Result<()> {
    let services = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let root = services.lock().map_err(|_| ERROR)?.vault.root().to_owned();
        let old = read(&root)?;
        if let Some(encoded) = &old {
            verify(encoded, &pin)?;
        }
        let next = replacement
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(hash)
            .transpose()?;
        let mut s = services.lock().map_err(|_| ERROR)?;
        if s.vault.root() != root {
            return Err(ERROR.into());
        }
        let _guard = bandito_core::VaultFileGuard::acquire(&root).map_err(|_| ERROR)?;
        if read(&root)? != old {
            return Err(ERROR.into());
        }
        if replacement.is_some() {
            if let Some(encoded) = next {
                crate::cloud::prepare_ignore(&root)?;
                storage::replace(
                    &root,
                    Path::new(FILE),
                    &serde_json::to_vec(&encoded).map_err(|_| ERROR)?,
                )
                .map_err(|_| ERROR)?;
            } else if old.is_some() {
                fs::remove_file(path(&root)?).map_err(|_| ERROR)?;
            }
            s.unlocked = None;
        } else {
            s.unlocked = old;
        }
        Ok(())
    })
    .await
    .map_err(|_| ERROR)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_is_salted_and_fails_closed() {
        let encoded = hash("123456").unwrap();
        assert_ne!(encoded, hash("123456").unwrap());
        assert!(verify(&encoded, "123457").is_err());
        assert!(verify("", "123456").is_err());
        verify(&encoded, "123456").unwrap();
    }
}
