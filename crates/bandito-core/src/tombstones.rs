use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

pub const PATH: &str = ".bandito/tombstones.json";

#[derive(Default, Serialize, Deserialize)]
pub struct Tombstones {
    pub deleted_topics: BTreeMap<String, String>,
    pub deleted_notes: BTreeMap<String, String>,
}

impl Tombstones {
    pub fn load(root: &Path) -> Result<Self> {
        let path = crate::storage::path(root, Path::new(PATH))?;
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Self::parse(&fs::read(path)?)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut log: Self = serde_json::from_slice(bytes)?;
        let cutoff = Utc::now() - Duration::days(90);
        for entries in [&mut log.deleted_topics, &mut log.deleted_notes] {
            for date in entries.values() {
                DateTime::parse_from_rfc3339(date)?;
            }
            entries.retain(|_, date| DateTime::parse_from_rfc3339(date).is_ok_and(|d| d >= cutoff));
        }
        Ok(log)
    }
}
