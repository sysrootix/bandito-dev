//! Dates belong to the path in the linked branch, so a freshly cloned checkout
//! has the same chronology as the source repository.
use super::{checkout, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    path::Path,
    time::SystemTime,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileDates {
    pub created: String,
    pub updated: String,
}

impl FileDates {
    pub fn from_mtime(time: SystemTime) -> Self {
        let updated = DateTime::<Utc>::from(time).to_rfc3339();
        Self {
            created: updated.clone(),
            updated,
        }
    }
}

pub(super) fn file_dates(
    dir: &Path,
    tracked: impl Fn(&str) -> bool,
) -> Result<HashMap<String, FileDates>> {
    let mut dates: HashMap<String, FileDates> = HashMap::new();
    let mut fields = BufReader::new(checkout::history(dir)?).split(0);
    let mut stamp = None;
    let mut first_path = false;
    let invalid = "Некорректная история Git.";
    while let Some(field) = fields.next() {
        let bytes = field.map_err(|_| invalid)?;
        if bytes.is_empty() {
            // %x00 starts each commit. No valid path is empty.
            let raw = fields.next().ok_or(invalid)?.map_err(|_| invalid)?;
            let seconds = std::str::from_utf8(&raw).ok().and_then(|s| s.parse().ok());
            stamp = seconds
                .and_then(|s| DateTime::<Utc>::from_timestamp(s, 0))
                .map(|t| t.to_rfc3339());
            first_path = true;
            continue;
        }
        // Git emits a single layout newline immediately before the first path.
        let path = if first_path {
            bytes.strip_prefix(b"\n").unwrap_or(&bytes)
        } else {
            &bytes
        };
        first_path = false;
        let Ok(path) = std::str::from_utf8(path) else {
            continue;
        };
        let Some(stamp) = stamp.as_ref() else {
            continue;
        };
        if tracked(path) {
            dates
                .entry(path.to_owned())
                .and_modify(|dates| dates.created.clone_from(stamp))
                .or_insert_with(|| FileDates {
                    created: stamp.clone(),
                    updated: stamp.clone(),
                });
        }
    }
    Ok(dates)
}
