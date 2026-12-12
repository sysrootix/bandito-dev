use super::{normalize_email, storage, Auth, Result, INVALID_COPY};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, Payload},
    ChaCha20Poly1305, KeyInit,
};
use data_encoding::BASE32_NOPAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(super) const KEY: &str = ".bandito/cloud-sync.key";
const LOCKED: &str = "Введите ключ восстановления в разделе «Защита» или войдите в облако заново.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    bandito_e2ee: u8,
    kdf: String,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

pub(super) struct Key {
    salt: [u8; 16],
    bytes: [u8; 32],
}

impl Key {
    // Stable per-account salt allows offline login derivation before the first pull.
    fn salt(email: &str) -> [u8; 16] {
        let digest = Sha256::digest(format!("bandito/sync/v1/{}", normalize_email(email)));
        digest[..16].try_into().unwrap()
    }

    pub(super) fn prepare(mut auth: Auth) -> Result<(Auth, Self)> {
        let (email, password, legacy) = match &mut auth {
            Auth::Register(r) => {
                if r.password.chars().count() < 8 || r.password.len() > 1024 {
                    return Err("Проверьте длину пароля.".into());
                }
                (&r.email, &mut r.password, None)
            }
            Auth::Login(r) => (&r.email, &mut r.password, None),
            Auth::Legacy(r, phrase) => (&r.email, &mut r.password, Some(phrase)),
        };
        let salt = Self::salt(email);
        let mut bytes = [0; 32];
        let secret = if let Some(phrase) = legacy.as_ref() {
            if phrase.chars().count() < 12 || phrase.as_str() == password.as_str() {
                return Err(
                    "Для старого аккаунта нужна отдельная фраза синхронизации от 12 символов."
                        .into(),
                );
            }
            phrase.as_bytes()
        } else {
            password.as_bytes()
        };
        argon2::Argon2::default()
            .hash_password_into(secret, &salt, &mut bytes)
            .map_err(|_| LOCKED)?;
        if legacy.is_none() {
            // Only this independent, one-way verifier crosses the network.
            *password = B64.encode(
                Sha256::new()
                    .chain_update(b"bandito/login/v1")
                    .chain_update(bytes)
                    .finalize(),
            );
        }
        // A recovery code must not double as a login credential.
        let bytes = Sha256::new()
            .chain_update(b"bandito/encryption/v1")
            .chain_update(bytes)
            .finalize()
            .into();
        Ok((auth, Self { salt, bytes }))
    }

    pub(super) fn load(root: &Path, email: &str) -> Result<Self> {
        let path = storage::safe_path(root, Path::new(KEY)).map_err(|_| LOCKED)?;
        let bytes = fs::read(path)
            .map_err(|_| LOCKED)?
            .try_into()
            .map_err(|_| LOCKED)?;
        Ok(Self {
            salt: Self::salt(email),
            bytes,
        })
    }

    pub(super) fn save(&self, root: &Path) -> Result<()> {
        super::prepare_ignore(root)?;
        storage::replace(root, Path::new(KEY), &self.bytes).map_err(|_| LOCKED.into())
    }

    pub(super) fn recovery(&self) -> String {
        let s = BASE32_NOPAD.encode(&self.bytes);
        s.as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("-")
    }

    pub(super) fn recover(email: &str, code: &str) -> Result<Self> {
        let code = code.trim().replace(['-', ' '], "").to_ascii_uppercase();
        let bytes = BASE32_NOPAD
            .decode(code.as_bytes())
            .map_err(|_| LOCKED)?
            .try_into()
            .map_err(|_| LOCKED)?;
        Ok(Self {
            salt: Self::salt(email),
            bytes,
        })
    }

    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new((&self.bytes).into())
    }

    pub(super) fn encrypt(&self, plain: &str) -> Result<String> {
        let nonce = rand::random::<[u8; 12]>();
        let ciphertext = self
            .cipher()
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: plain.as_bytes(),
                    aad: &self.salt,
                },
            )
            .map_err(|_| LOCKED)?;
        let json = serde_json::to_string(&Envelope {
            bandito_e2ee: 1,
            kdf: "argon2id".into(),
            salt_b64: B64.encode(self.salt),
            nonce_b64: B64.encode(nonce),
            ciphertext_b64: B64.encode(ciphertext),
        })
        .map_err(|_| INVALID_COPY)?;
        if json.len() > bandito_cloud::MAX_PAYLOAD_BYTES {
            return Err("Размер памяти превышает лимит облачной копии.".into());
        }
        Ok(json)
    }

    pub(super) fn decrypt(&self, json: &str) -> Result<String> {
        let env: Envelope = serde_json::from_str(json).map_err(|_| INVALID_COPY)?;
        if env.bandito_e2ee != 1 || env.kdf != "argon2id" || env.salt_b64 != B64.encode(self.salt) {
            return Err(INVALID_COPY.into());
        }
        let nonce: [u8; 12] = B64
            .decode(env.nonce_b64)
            .map_err(|_| INVALID_COPY)?
            .try_into()
            .map_err(|_| INVALID_COPY)?;
        let data = B64.decode(env.ciphertext_b64).map_err(|_| INVALID_COPY)?;
        let plain = self
            .cipher()
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &data,
                    aad: &self.salt,
                },
            )
            .map_err(|_| LOCKED)?;
        String::from_utf8(plain).map_err(|_| INVALID_COPY.into())
    }
}
