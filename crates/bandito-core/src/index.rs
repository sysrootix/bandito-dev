use crate::model::{Note, SearchHit};
use anyhow::Result;
use rusqlite::{functions::FunctionFlags, params, Connection};

pub(crate) fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
            topic_id, topic_title, note_id, title, body, tokenize='unicode61'
        )",
    )?;
    Ok(())
}

pub(crate) fn insert(db: &Connection, topic_title: &str, note: &Note) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO notes_fts(topic_id, topic_title, note_id, title, body)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        note.topic_id,
        topic_title,
        note.id,
        note.title,
        note.body
    ])?;
    Ok(())
}

pub(crate) fn search(
    db: &Connection,
    query: &str,
    allowed_topics: Option<&[String]>,
) -> Result<Vec<SearchHit>> {
    let query = query.trim();
    if query.is_empty() || allowed_topics.is_some_and(<[String]>::is_empty) {
        return Ok(Vec::new());
    }
    let allowed = allowed_topics.map(serde_json::to_string).transpose()?;
    let prefixes = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" ");

    if !prefixes.is_empty() {
        let hits = query_hits(
            db,
            "SELECT topic_id, topic_title, note_id, title,
                    snippet(notes_fts, 4, '', '', '…', 20)
             FROM notes_fts WHERE notes_fts MATCH ?1",
            &format!("{{topic_title title body}} : ({prefixes})"),
            allowed.as_deref(),
            "rank, rowid",
            None,
        )?;
        if !hits.is_empty() {
            return Ok(hits);
        }
    }

    // SQLite's built-in lower() and LIKE only fold ASCII.
    db.create_scalar_function(
        "unicode_lower",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get::<String>(0)?.to_lowercase()),
    )?;
    let folded = query.to_lowercase();
    let escaped = folded
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    query_hits(
        db,
        "SELECT topic_id, topic_title, note_id, title, body FROM notes_fts
         WHERE (unicode_lower(body) LIKE ?1 ESCAPE '!'
             OR unicode_lower(title) LIKE ?1 ESCAPE '!'
             OR unicode_lower(topic_title) LIKE ?1 ESCAPE '!')",
        &format!("%{escaped}%"),
        allowed.as_deref(),
        "rowid",
        Some(&folded),
    )
}

fn query_hits(
    db: &Connection,
    select: &str,
    needle: &str,
    allowed: Option<&str>,
    order: &str,
    excerpt_needle: Option<&str>,
) -> Result<Vec<SearchHit>> {
    let sql = format!(
        "{select} AND (?2 IS NULL OR topic_id IN (SELECT value FROM json_each(?2)))
         ORDER BY {order}"
    );
    let mut stmt = db.prepare(&sql)?;
    let hits = stmt.query_map(params![needle, allowed], |row| {
        let body: String = row.get(4)?;
        Ok(SearchHit {
            topic_id: row.get(0)?,
            topic_title: row.get(1)?,
            note_id: row.get(2)?,
            title: row.get(3)?,
            snippet: excerpt(&body, excerpt_needle),
        })
    })?;
    Ok(hits.collect::<rusqlite::Result<_>>()?)
}

fn excerpt(body: &str, folded_needle: Option<&str>) -> String {
    const WIDTH: usize = 160;
    let clean = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let offset = folded_needle
        .and_then(|needle| {
            let needle = needle.split_whitespace().collect::<Vec<_>>().join(" ");
            clean.to_lowercase().find(&needle)
        })
        .unwrap_or(0);
    // Lowercasing can change a character's byte width. Count original characters
    // while consuming the offset in folded bytes to preserve UTF-8 boundaries.
    let mut remaining = offset;
    let matched_at = clean
        .chars()
        .take_while(|c| {
            if remaining == 0 {
                return false;
            }
            remaining = remaining.saturating_sub(c.to_lowercase().map(char::len_utf8).sum());
            true
        })
        .count();
    let skip = matched_at.saturating_sub(WIDTH / 4);
    let mut visible = clean.chars().skip(skip);
    let mut snippet = String::new();
    if skip > 0 {
        snippet.push('…');
    }
    snippet.extend(visible.by_ref().take(WIDTH));
    if visible.next().is_some() {
        snippet.push('…');
    }
    snippet
}
