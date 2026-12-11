//! RFC 6238 and the otpauth URI form used by password manager exports.
use anyhow::{bail, ensure, Context, Result};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha1::Sha1;
use sha2::{Sha256, Sha512};

pub(crate) struct Totp {
    secret: Vec<u8>,
    algorithm: Algorithm,
    period: u64,
    digits: u32,
}

enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpCodes {
    pub code: String,
    pub valid_until: u64,
    pub next_code: String,
    pub next_valid_until: u64,
    pub hide_at: u64,
}

impl Totp {
    pub(crate) fn parse(value: &str) -> Result<Self> {
        let mut seed = value.trim().to_owned();
        let mut period = 30;
        let mut digits = 6;
        let mut algorithm = Algorithm::Sha1;
        if seed.contains("://") {
            let uri = url::Url::parse(&seed)?;
            ensure!(
                uri.scheme() == "otpauth" && uri.host_str() == Some("totp"),
                "invalid TOTP URI"
            );
            seed.clear();
            for (key, value) in uri.query_pairs() {
                match key.as_ref() {
                    "secret" => seed = value.into_owned(),
                    "period" => period = value.parse::<u64>()?,
                    "digits" => digits = value.parse::<u32>()?,
                    "algorithm" => {
                        algorithm = match value.to_ascii_uppercase().as_str() {
                            "SHA1" => Algorithm::Sha1,
                            "SHA256" => Algorithm::Sha256,
                            "SHA512" => Algorithm::Sha512,
                            _ => bail!("unsupported TOTP algorithm"),
                        }
                    }
                    _ => (),
                }
            }
        }
        ensure!(
            (1..=86400).contains(&period) && (6..=8).contains(&digits),
            "invalid TOTP parameters"
        );
        let seed: String = seed.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let secret = BASE32_NOPAD
            .decode(seed.trim_end_matches('=').to_ascii_uppercase().as_bytes())
            .context("invalid TOTP seed")?;
        ensure!(!secret.is_empty(), "empty TOTP seed");
        Ok(Self {
            secret,
            algorithm,
            period,
            digits,
        })
    }

    fn code(&self, counter: u64) -> Result<String> {
        fn digest<M: Mac + hmac::digest::KeyInit>(key: &[u8], counter: u64) -> Result<Vec<u8>> {
            let mut mac =
                <M as Mac>::new_from_slice(key).map_err(|_| anyhow::anyhow!("invalid HMAC key"))?;
            mac.update(&counter.to_be_bytes());
            Ok(mac.finalize().into_bytes().to_vec())
        }
        let mac = match self.algorithm {
            Algorithm::Sha1 => digest::<Hmac<Sha1>>(&self.secret, counter)?,
            Algorithm::Sha256 => digest::<Hmac<Sha256>>(&self.secret, counter)?,
            Algorithm::Sha512 => digest::<Hmac<Sha512>>(&self.secret, counter)?,
        };
        let offset = (mac[mac.len() - 1] & 15) as usize;
        let value = u32::from_be_bytes(mac[offset..offset + 4].try_into()?) & 0x7fff_ffff;
        Ok(format!(
            "{:0width$}",
            value % 10u32.pow(self.digits),
            width = self.digits as usize
        ))
    }

    pub(crate) fn codes(&self, now: u64) -> Result<TotpCodes> {
        let counter = now / self.period;
        let valid_until = (counter + 1) * self.period;
        let next_valid_until = valid_until + self.period;
        Ok(TotpCodes {
            code: self.code(counter)?,
            valid_until,
            next_code: self.code(counter + 1)?,
            next_valid_until,
            hide_at: (now + 30).min(next_valid_until),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_at_59_seconds() -> Result<()> {
        for (alg, key, code) in [
            ("SHA1", "12345678901234567890", "94287082"),
            ("SHA256", "12345678901234567890123456789012", "46119246"),
            (
                "SHA512",
                "1234567890123456789012345678901234567890123456789012345678901234",
                "90693936",
            ),
        ] {
            let seed = BASE32_NOPAD.encode(key.as_bytes());
            let totp = Totp::parse(&format!(
                "otpauth://totp/fixture?secret={seed}&digits=8&algorithm={alg}"
            ))?;
            let pair = totp.codes(59)?;
            assert_eq!(pair.code, code);
            assert_eq!(
                (pair.valid_until, pair.next_valid_until, pair.hide_at),
                (60, 90, 89)
            );
            assert_eq!(pair.next_code, totp.codes(60)?.code);
        }
        Ok(())
    }
}
