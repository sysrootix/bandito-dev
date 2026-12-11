//! Gemini CLI 0.73 appends replacements and history edits to the same JSONL file.
//! Retain only each caller's projection (usage counters or redacted excerpts).
use indexmap::IndexMap;
use serde_json::Value;
use std::io::{self, BufRead};

pub(crate) fn replay<R: BufRead, T>(
    mut reader: R,
    mut project: impl FnMut(&Value) -> T,
    mut patch_message: impl FnMut(&mut T, &Value),
) -> io::Result<(Option<String>, Vec<T>)> {
    let mut messages = IndexMap::<String, T>::new();
    let mut start = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let Ok(row) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if let Some(target) = row["$rewindTo"].as_str() {
            messages.truncate(messages.get_index_of(target).unwrap_or(0));
        } else if let Some(patch) = row.get("$patch") {
            for update in
                std::iter::once(patch).chain(patch["updates"].as_array().into_iter().flatten())
            {
                if let Some(existing) = update["id"].as_str().and_then(|id| messages.get_mut(id)) {
                    patch_message(existing, update);
                }
            }
            for id in ids(&patch["removeIds"]) {
                messages.shift_remove(id);
            }
            for id in ids(&patch["orderIds"]) {
                if let Some(index) = messages.get_index_of(id) {
                    messages.move_index(index, messages.len() - 1);
                }
            }
        } else if let Some(id) = row["id"].as_str() {
            messages.insert(id.to_owned(), project(&row));
        } else {
            let update = row.get("$set");
            let metadata = update.unwrap_or(&row);
            if let Some(time) = metadata["startTime"].as_str() {
                start = Some(time.to_owned());
            }
            if let Some(batch) = metadata["messages"].as_array() {
                if update.is_some() {
                    messages.clear();
                }
                for msg in batch {
                    if let Some(id) = msg["id"].as_str() {
                        messages.insert(id.to_owned(), project(msg));
                    }
                }
            }
        }
    }
    Ok((start, messages.into_values().collect()))
}

fn ids(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_patches_reorders_and_rewinds_history_before_exposing_messages() {
        let log = br#"{"sessionId":"s","startTime":"first","messages":[{"id":"old","v":0}]}
{"$set":{"startTime":"latest","messages":[{"id":"a","v":1},{"id":"b","v":2},{"id":"c","v":3}]}}
{"id":"a","v":4}
{"id":"removed","v":0}
{"$patch":{"updates":[{"id":"a","v":5}],"removeIds":["removed"],"orderIds":["a","c"]}}
{"$rewindTo":"c"}
{"incomplete""#;
        let (start, values) = replay(
            &log[..],
            |m| m["v"].as_i64().unwrap(),
            |v, patch| *v = patch["v"].as_i64().unwrap(),
        )
        .unwrap();
        assert_eq!(start.as_deref(), Some("latest"));
        assert_eq!(values, [2, 5]);
    }
}
