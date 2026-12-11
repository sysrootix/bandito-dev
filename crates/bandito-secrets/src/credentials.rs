//! Credentials have a separate database so generic secret commands (including the
//! shell environment injector) cannot access them. The searchable index and the
//! private fields are two independently authenticated parts of one atomic record.
//! Changing an agent grant never needs to open the private fields.
use super::{persist, writer_lock, Sealed, SecretVault};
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
}

fn duplicate_key(url: &str, title: &str, username: &str) -> (String, String) {
    let url = url.trim();
    let service = if url.is_empty() {
        title.trim().to_lowercase()
    } else {
        url::Url::parse(url)
            .map(|url| url.to_string())
            .unwrap_or_else(|_| url.to_owned())
    };
    (service, username.trim().to_owned())
}

impl SavePasswordInput {
    pub fn valid(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.password.is_empty()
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
        Ok(fields)
    }

    fn private_fields(&self, row: &Record) -> Result<PasswordDetails> {
        let fields = self.checked_fields(row)?;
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
    ) -> Result<(PasswordSummary, Record)> {
        ensure!(input.valid(), "invalid credential fields");
        let summary = PasswordSummary {
            id,
            title: input.title.trim().into(),
            service_url: input.service_url.trim().into(),
            username: input.username,
            category: input.category,
            allow_agents: input.allow_agents,
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let fields = EncryptedFields {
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
            .map(|r| r.index)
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
        if let Some(i) = index {
            let fields = self.checked_fields(&rows[i])?;
            let current = &fields.summary;
            let compatible = match input.expected_updated_at.as_ref() {
                Some(version) => *version == current.updated_at,
                None => !input.allow_agents || current.allow_agents,
            };
            ensure!(compatible, "credential changed while editing");
        }
        let id = input
            .id
            .clone()
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let (summary, row) = self.make_record(input, id)?;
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
        let _lock = writer_lock(&self.dir)?;
        let mut rows = self.read_rows::<Record>()?;
        rows.remove(position(&rows, id)?);
        self.persist_records(&rows)
    }

    pub fn set_password_agent_access(&self, id: &str, allow: bool) -> Result<()> {
        let _lock = writer_lock(&self.dir)?;
        let mut rows = self.read_rows::<Record>()?;
        let i = position(&rows, id)?;
        let mut fields = self.checked_fields(&rows[i])?;
        fields.summary.allow_agents = allow;
        fields.summary.updated_at = chrono::Utc::now().to_rfc3339();
        rows[i] = self.seal_record(fields)?;
        self.persist_records(&rows)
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
            seen.insert(duplicate_key(&s.service_url, &s.title, &s.username));
        }
        let mut added = 0;
        let mut duplicates = 0;
        for mut input in inputs {
            ensure!(input.valid(), "invalid import row");
            if !seen.insert(duplicate_key(
                &input.service_url,
                &input.title,
                &input.username,
            )) {
                duplicates += 1;
                continue;
            }
            if !preview {
                input.allow_agents = false;
                rows.push(self.make_record(input, Uuid::new_v4().to_string())?.1);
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
