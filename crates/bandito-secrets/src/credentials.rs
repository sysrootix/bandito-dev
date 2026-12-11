//! Credentials have a separate database so generic secret commands (including the
//! shell environment injector) cannot access them. The searchable index and the
//! private fields are two independently authenticated parts of one atomic record.
//! Changing an agent grant never needs to open the private fields.
use super::{persist, totp::Totp, writer_lock, Sealed, SecretVault, TotpCodes};
use anyhow::{ensure, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufReader, ErrorKind},
};
use uuid::Uuid;

pub(super) const DATABASE: &str = "credentials.enc.json";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PasswordSummary {
    pub id: String,
    pub title: String,
    pub service_url: String,
    pub username: String,
    pub category: String,
    pub allow_agents: bool,
    pub updated_at: String,
    #[serde(default)]
    pub has_totp: Option<bool>,
}

#[derive(Serialize, Deserialize)]
pub struct PasswordDetails {
    pub password: String,
    pub notes: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePasswordInput {
    pub id: Option<String>,
    pub expected_updated_at: Option<String>,
    pub title: String,
    #[serde(default)]
    pub service_url: String,
    #[serde(default)]
    pub username: String,
    pub category: String,
    #[serde(default)]
    pub allow_agents: bool,
    pub password: String,
    #[serde(default)]
    pub notes: String,
    pub totp_secret: Option<String>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PasswordBulkAction {
    AllowAgents,
    DenyAgents,
    Delete,
}

#[derive(Serialize, Deserialize)]
struct Record {
    key: String,
    index: PasswordSummary,
    payload: Sealed,
}

/// Listing uses serde's ignored-field reader to skip ciphertext without copying it.
#[derive(Deserialize)]
struct IndexRow {
    index: PasswordSummary,
}

#[derive(Serialize, Deserialize)]
struct EncryptedFields {
    #[serde(flatten)]
    summary: PasswordSummary,
    // Bind each ciphertext to the credential ID and field name.
    password: Sealed,
    notes: Sealed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    totp_secret: Option<Sealed>,
}

fn duplicate_key(category: &str, url: &str, title: &str, username: &str) -> (bool, String, String) {
    // Environment variable names are case sensitive and distinct from site names.
    let api_key = category == "api" && url.trim().is_empty();
    let url = url.trim();
    let service = if api_key {
        title.trim().to_owned()
    } else if url.is_empty() {
        title.trim().to_lowercase()
    } else {
        url::Url::parse(url)
            .map(|url| url.to_string())
            .unwrap_or_else(|_| url.to_owned())
    };
    (api_key, service, username.trim().to_owned())
}

impl SavePasswordInput {
    pub fn valid(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.password.is_empty()
            && self
                .totp_secret
                .as_deref()
                .filter(|v| !v.is_empty())
                .is_none_or(|v| Totp::parse(v).is_ok())
            && matches!(self.category.as_str(), "website" | "server" | "api")
            && !url::Url::parse(&self.service_url).is_ok_and(|u| u.password().is_some())
    }
}

impl SecretVault {
    fn read_rows<T: DeserializeOwned>(&self) -> Result<Vec<T>> {
        match File::open(self.dir.join(DATABASE)) {
            Ok(file) => {
                serde_json::from_reader(BufReader::new(file)).context("invalid credential database")
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(vec![]),
            Err(err) => Err(err.into()),
        }
    }

    fn persist_records(&self, records: &[Record]) -> Result<()> {
        persist(
            &self.dir,
            &self.dir.join(DATABASE),
            &serde_json::to_vec(records)?,
        )
    }

    fn seal_record(&self, fields: EncryptedFields) -> Result<Record> {
        let key = format!("cred:{}", fields.summary.id);
        let payload = self.seal(&serde_json::to_vec(&fields)?, key.as_bytes())?;
        Ok(Record {
            key,
            payload,
            index: fields.summary,
        })
    }

    fn checked_fields(&self, row: &Record) -> Result<EncryptedFields> {
        let fields: EncryptedFields =
            serde_json::from_slice(&self.unseal(&row.payload, row.key.as_bytes())?)?;
        ensure!(
            fields.summary == row.index && row.key == format!("cred:{}", row.index.id),
            "unauthenticated credential index"
        );
        ensure!(
            fields
                .summary
                .has_totp
                .is_none_or(|has| has == fields.totp_secret.is_some()),
            "inconsistent credential fields"
        );
        Ok(fields)
    }

    // Call only after authorizing access to the private fields of this record.
    fn resolve_legacy_totp(&self, row: &Record, fields: &mut EncryptedFields) -> Result<()> {
        if fields.summary.has_totp.is_none() {
            // Earlier imports appended a separate final paragraph with the seed.
            let aad = format!("{}:notes", row.key);
            let bytes = self.unseal(&fields.notes, aad.as_bytes())?;
            let notes = std::str::from_utf8(&bytes)?;
            let (body, last) = notes.rsplit_once("\n\n").unwrap_or(("", notes));
            if let Some(seed) = last
                .strip_prefix("OTP: ")
                .filter(|s| !s.contains(['\n', '\r']) && Totp::parse(s).is_ok())
            {
                fields.totp_secret =
                    Some(self.seal(seed.as_bytes(), format!("{}:totp", row.key).as_bytes())?);
                fields.notes = self.seal(body.as_bytes(), aad.as_bytes())?;
            }
            fields.summary.has_totp = Some(fields.totp_secret.is_some());
        }
        Ok(())
    }

    fn private_fields(&self, row: &Record) -> Result<PasswordDetails> {
        let mut fields = self.checked_fields(row)?;
        self.resolve_legacy_totp(row, &mut fields)?;
        Ok(PasswordDetails {
            password: String::from_utf8(
                self.unseal(&fields.password, format!("{}:password", row.key).as_bytes())?,
            )?,
            notes: String::from_utf8(
                self.unseal(&fields.notes, format!("{}:notes", row.key).as_bytes())?,
            )?,
        })
    }

    fn make_record(
        &self,
        input: SavePasswordInput,
        id: String,
        existing_seed: Option<Sealed>,
    ) -> Result<(PasswordSummary, Record)> {
        ensure!(input.valid(), "invalid credential fields");
        let totp_secret = match input.totp_secret.as_deref() {
            None => existing_seed,
            Some("") => None,
            Some(seed) => Some(self.seal(seed.as_bytes(), format!("cred:{id}:totp").as_bytes())?),
        };
        let summary = PasswordSummary {
            has_totp: Some(totp_secret.is_some()),
            id,
            title: input.title.trim().into(),
            service_url: input.service_url.trim().into(),
            username: input.username,
            category: input.category,
            allow_agents: input.allow_agents,
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let fields = EncryptedFields {
            totp_secret,
            password: self.seal(
                input.password.as_bytes(),
                format!("cred:{}:password", summary.id).as_bytes(),
            )?,
            notes: self.seal(
                input.notes.as_bytes(),
                format!("cred:{}:notes", summary.id).as_bytes(),
            )?,
            summary: summary.clone(),
        };
        let row = self.seal_record(fields)?;
        Ok((summary, row))
    }

    pub fn list_passwords(&self) -> Result<Vec<PasswordSummary>> {
        Ok(self
            .read_rows::<IndexRow>()?
            .into_iter()
            .map(|row| row.index)
            .collect())
    }

    pub fn save_password(&self, input: SavePasswordInput) -> Result<PasswordSummary> {
        let _lock = writer_lock(&self.dir)?;
        let mut rows = self.read_rows::<Record>()?;
        let index = input
            .id
            .as_deref()
            .map(|id| position(&rows, id))
            .transpose()?;
        let existing_seed = if let Some(i) = index {
            let mut fields = self.checked_fields(&rows[i])?;
            let current = &fields.summary;
            let compatible = match input.expected_updated_at.as_ref() {
                Some(version) => *version == current.updated_at,
                None => !input.allow_agents || current.allow_agents,
            };
            ensure!(compatible, "credential changed while editing");
            self.resolve_legacy_totp(&rows[i], &mut fields)?;
            fields.totp_secret
        } else {
            None
        };
        let id = input
            .id
            .clone()
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let (summary, row) = self.make_record(input, id, existing_seed)?;
        if let Some(i) = index {
            rows[i] = row
        } else {
            rows.push(row)
        }
        self.persist_records(&rows)?;
        Ok(summary)
    }

    pub fn reveal_password(&self, id: &str) -> Result<PasswordDetails> {
        let rows = self.read_rows::<Record>()?;
        let row = &rows[position(&rows, id)?];
        self.private_fields(row)
    }

    pub fn delete_password(&self, id: &str) -> Result<()> {
        self.bulk_update_passwords(&[id.to_owned()], PasswordBulkAction::Delete)
    }

    pub fn set_password_agent_access(&self, id: &str, allow: bool) -> Result<()> {
        self.bulk_update_passwords(
            &[id.to_owned()],
            if allow {
                PasswordBulkAction::AllowAgents
            } else {
                PasswordBulkAction::DenyAgents
            },
        )
    }

    pub fn bulk_update_passwords(&self, ids: &[String], action: PasswordBulkAction) -> Result<()> {
        let ids: HashSet<_> = ids.iter().map(String::as_str).collect();
        if ids.is_empty() {
            return Ok(());
        }
        let _lock = writer_lock(&self.dir)?;
        let mut records = self.read_rows::<Record>()?;
        let mut remaining = ids.clone();
        for row in &mut records {
            if !ids.contains(row.index.id.as_str()) {
                continue;
            }
            let mut fields = self.checked_fields(row)?;
            ensure!(
                remaining.remove(row.index.id.as_str()),
                "duplicate credential id"
            );
            if action != PasswordBulkAction::Delete {
                fields.summary.allow_agents = action == PasswordBulkAction::AllowAgents;
                fields.summary.updated_at = chrono::Utc::now().to_rfc3339();
                *row = self.seal_record(fields)?;
            }
        }
        ensure!(remaining.is_empty(), "credential not found");
        if action == PasswordBulkAction::Delete {
            records.retain(|row| !ids.contains(row.index.id.as_str()));
        }
        self.persist_records(&records)
    }

    pub fn password_totp(&self, id: &str) -> Result<Option<TotpCodes>> {
        let _lock = writer_lock(&self.dir)?;
        let mut records = self.read_rows::<Record>()?;
        let i = position(&records, id)?;
        let row = &records[i];
        let mut fields = self.checked_fields(row)?;
        let legacy = fields.summary.has_totp.is_none();
        self.resolve_legacy_totp(row, &mut fields)?;
        let codes = if let Some(seed) = &fields.totp_secret {
            let bytes = self.unseal(seed, format!("{}:totp", row.key).as_bytes())?;
            let totp = Totp::parse(std::str::from_utf8(&bytes)?)?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            Some(totp.codes(now)?)
        } else {
            None
        };
        if legacy {
            records[i] = self.seal_record(fields)?;
            self.persist_records(&records)?;
        }
        Ok(codes)
    }

    pub fn list_allowed_passwords(&self) -> Result<Vec<PasswordSummary>> {
        self.read_rows::<Record>()?
            .iter()
            .filter(|r| r.index.allow_agents)
            .map(|r| self.checked_fields(r).map(|fields| fields.summary))
            .collect()
    }

    pub fn allowed_password(
        &self,
        key: &str,
    ) -> Result<Option<(PasswordSummary, PasswordDetails)>> {
        // Authorize and decrypt from one immutable snapshot, never re-open by title.
        let rows = self.read_rows::<Record>()?;
        let mut by_title = None;
        let mut ambiguous = false;
        for row in &rows {
            let summary = row.index.clone();
            if summary.id == key {
                return if summary.allow_agents {
                    Ok(Some((summary, self.private_fields(row)?)))
                } else {
                    Ok(None)
                };
            }
            if summary.allow_agents && summary.title == key {
                ambiguous |= by_title.is_some();
                by_title = Some((summary, row));
            }
        }
        if ambiguous {
            return Ok(None);
        }
        by_title
            .map(|(summary, row)| Ok((summary, self.private_fields(row)?)))
            .transpose()
    }

    /// Count and (unless previewing) atomically persist a whole deduplicated batch.
    pub fn import_passwords(
        &self,
        inputs: Vec<SavePasswordInput>,
        preview: bool,
    ) -> Result<(usize, usize)> {
        let _lock = writer_lock(&self.dir)?;
        let mut rows = self.read_rows::<Record>()?;
        let mut seen = HashSet::new();
        for row in &rows {
            let s = &row.index;
            seen.insert(duplicate_key(
                &s.category,
                &s.service_url,
                &s.title,
                &s.username,
            ));
        }
        let mut added = 0;
        let mut duplicates = 0;
        for mut input in inputs {
            ensure!(input.valid(), "invalid import row");
            if !seen.insert(duplicate_key(
                &input.category,
                &input.service_url,
                &input.title,
                &input.username,
            )) {
                duplicates += 1;
                continue;
            }
            if !preview {
                input.allow_agents = false;
                rows.push(self.make_record(input, Uuid::new_v4().to_string(), None)?.1);
            }
            added += 1;
        }
        if !preview && added > 0 {
            self.persist_records(&rows)?;
        }
        Ok((added, duplicates))
    }
}

fn position(rows: &[Record], id: &str) -> Result<usize> {
    let key = format!("cred:{id}");
    rows.iter()
        .position(|r| r.key == key)
        .context("credential not found")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(name: &str) -> SavePasswordInput {
        serde_json::from_value(json!({
            "title": name, "password": "fake", "notes":"memo", "category": "api",
            "totpSecret":"JBSWY3DPEHPK3PXP"
        }))
        .unwrap()
    }

    #[test]
    fn batch_operations_are_atomic_and_preserve_seeds_and_stale_edit_guards() -> Result<()> {
        use PasswordBulkAction::*;
        let dir = tempfile::tempdir()?;
        let vault = SecretVault::open(dir.path())?;
        let a = vault.save_password(fixture("a"))?;
        let b = vault.save_password(fixture("b"))?;
        let ids = vec![a.id.clone(), b.id.clone(), a.id.clone()];
        let db = dir.path().join(DATABASE);
        let before = std::fs::read(&db)?;
        assert!(!String::from_utf8_lossy(&before).contains("JBSWY3DPEHPK3PXP"));
        for action in [AllowAgents, DenyAgents, Delete] {
            assert!(vault
                .bulk_update_passwords(&[a.id.clone(), "missing".into()], action)
                .is_err());
            assert_eq!(std::fs::read(&db)?, before);
        }
        vault.bulk_update_passwords(&ids, AllowAgents)?;
        assert_eq!(vault.list_allowed_passwords()?.len(), 2);
        let (_, agent) = vault.allowed_password(&a.id)?.unwrap();
        assert_eq!(
            serde_json::to_value(agent)?,
            json!({"password":"fake","notes":"memo"})
        );
        let mut edit = fixture("renamed");
        edit.id = Some(a.id.clone());
        edit.totp_secret = None;
        let fresh = vault.save_password(edit)?;
        assert_eq!(fresh.has_totp, Some(true));
        assert_eq!(vault.password_totp(&a.id)?.unwrap().code.len(), 6);
        vault.bulk_update_passwords(&ids, DenyAgents)?;
        assert!(vault.list_allowed_passwords()?.is_empty());
        vault.bulk_update_passwords(&ids, Delete)?;
        assert!(vault.list_passwords()?.is_empty());
        Ok(())
    }

    #[test]
    fn metadata_and_grants_do_not_open_legacy_notes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = SecretVault::open(dir.path())?;
        let mut input = fixture("legacy");
        input.totp_secret = None;
        input.allow_agents = true;
        let id = vault.save_password(input)?.id;
        let mut records = vault.read_rows::<Record>()?;
        let mut fields = vault.checked_fields(&records[0])?;
        fields.summary.has_totp = None;
        fields.notes.ciphertext_b64 = "invalid ciphertext".into();
        records[0] = vault.seal_record(fields)?;
        vault.persist_records(&records)?;
        assert_eq!(vault.list_passwords()?[0].has_totp, None);
        assert_eq!(vault.list_allowed_passwords()?[0].has_totp, None);
        vault.set_password_agent_access(&id, false)?;
        assert!(vault.list_allowed_passwords()?.is_empty());
        assert!(vault.allowed_password(&id)?.is_none());
        assert!(vault.password_totp(&id).is_err());
        assert!(vault.reveal_password(&id).is_err());
        Ok(())
    }

    #[test]
    fn previous_import_shape_migrates_before_reveal_and_preserves_original_notes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = SecretVault::open(dir.path())?;
        let mut input = fixture("legacy");
        input.notes = "original\n\nsecond\n\nOTP: JBSWY3DPEHPK3PXP".into();
        input.totp_secret = None;
        input.allow_agents = true;
        let record = vault.save_password(input)?;
        let mut rows = vault.read_rows::<Record>()?;
        let row = &mut rows[0];
        let mut fields: serde_json::Value =
            serde_json::from_slice(&vault.unseal(&row.payload, row.key.as_bytes())?)?;
        fields.as_object_mut().unwrap().remove("hasTotp");
        row.payload = vault.seal(&serde_json::to_vec(&fields)?, row.key.as_bytes())?;
        let mut db = serde_json::to_value(&rows)?;
        db[0]["index"].as_object_mut().unwrap().remove("hasTotp");
        std::fs::write(dir.path().join(DATABASE), serde_json::to_vec(&db)?)?;
        assert_eq!(
            vault.allowed_password(&record.id)?.unwrap().1.notes,
            "original\n\nsecond"
        );
        assert_eq!(vault.list_passwords()?[0].has_totp, None);
        vault.set_password_agent_access(&record.id, false)?;
        assert_eq!(vault.list_passwords()?[0].has_totp, None);
        assert_eq!(
            vault.reveal_password(&record.id)?.notes,
            "original\n\nsecond"
        );
        assert_eq!(vault.password_totp(&record.id)?.unwrap().code.len(), 6);
        assert_eq!(vault.list_passwords()?[0].has_totp, Some(true));
        Ok(())
    }
}
