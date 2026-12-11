//! Parse local exports in memory. Diagnostics contain counts, never field values.
use super::Result;
use bandito_secrets::SavePasswordInput;
use serde_json::{Map, Value};

pub(super) struct Parsed {
    pub format: &'static str,
    pub inputs: Vec<SavePasswordInput>,
    pub failed: usize,
}

fn input(
    title: &str,
    url: &str,
    username: &str,
    password: &str,
    notes: &str,
    otp: &str,
) -> SavePasswordInput {
    SavePasswordInput {
        id: None,
        expected_updated_at: None,
        title: if title.trim().is_empty() { url } else { title }
            .trim()
            .into(),
        service_url: url.trim().into(),
        username: username.into(),
        password: password.into(),
        notes: notes.into(),
        totp_secret: (!otp.trim().is_empty()).then(|| otp.trim().to_owned()),
        category: "website".into(),
        allow_agents: false,
    }
}

fn normalized(key: &str) -> String {
    key.trim().to_lowercase().replace([' ', '_', '-'], "")
}

const TITLE: &[&str] = &["title", "name", "service", "sitename", "название"];
const URL: &[&str] = &[
    "url",
    "website",
    "loginuri",
    "loginurl",
    "serviceurl",
    "uri",
    "origin",
    "сайт",
];
const USER: &[&str] = &["username", "loginusername", "login", "email", "логин"];
const PASS: &[&str] = &["password", "loginpassword", "pass", "пароль"];
const NOTE: &[&str] = &["notes", "note", "comment", "extra", "заметки"];
const OTP: &[&str] = &["otpauth", "logintotp", "totp", "onetimepassword"];

fn parse_csv(text: &str, hint: &str) -> Result<Parsed> {
    let first = text.lines().next().unwrap_or("");
    let delimiter = [b',', b';', b'\t']
        .into_iter()
        .max_by_key(|b| first.bytes().filter(|c| c == b).count())
        .unwrap();
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .from_reader(text.as_bytes());
    let headers: Vec<_> = reader
        .headers()
        .map_err(|_| "Не удалось прочитать заголовки CSV.")?
        .iter()
        .map(normalized)
        .collect();
    let col = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| headers.iter().position(|h| h == key))
    };
    let (title, url, user, pass, note, otp, kind) = (
        col(TITLE),
        col(URL),
        col(USER),
        col(PASS),
        col(NOTE),
        col(OTP),
        col(&["type"]),
    );
    if pass.is_none() || (url.is_none() && title.is_none()) {
        return Err("В экспорте нужны столбцы с паролем и названием или сайтом.".into());
    }
    let has = |key: &str| headers.iter().any(|h| h == key);
    let format = if has("loginpassword") && (has("loginuri") || has("reprompt")) {
        "Bitwarden CSV"
    } else if has("title")
        && (has("website")
            || (has("url") && (hint == "1password" || (has("archived") && has("tags")))))
    {
        "1Password CSV"
    } else if has("otpauth") || (has("title") && has("url") && hint == "apple") {
        "Apple Passwords CSV"
    } else if has("httprealm") || has("formactionorigin") {
        "Firefox CSV"
    } else if has("name") && has("url") && has("username") {
        "Chrome / Edge / Brave CSV"
    } else {
        "CSV"
    };
    let mut parsed = Parsed {
        format,
        inputs: vec![],
        failed: 0,
    };
    for record in reader.records() {
        let Ok(row) = record else {
            parsed.failed += 1;
            continue;
        };
        let field = |index: Option<usize>| index.and_then(|i| row.get(i)).unwrap_or("");
        if format == "Bitwarden CSV" && !matches!(field(kind), "" | "login" | "1") {
            continue;
        }
        parsed.push(input(
            field(title),
            field(url),
            field(user),
            field(pass),
            field(note),
            field(otp),
        ));
    }
    Ok(parsed)
}

fn value<'a>(object: &'a Map<String, Value>, key: &str) -> &'a str {
    object.get(key).and_then(Value::as_str).unwrap_or("")
}

fn generic_json(object: &Map<String, Value>) -> SavePasswordInput {
    let fields: Vec<_> = object
        .iter()
        .map(|(k, v)| (normalized(k), v.as_str().unwrap_or("")))
        .collect();
    let get = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| fields.iter().find(|(k, _)| k == key).map(|(_, v)| *v))
            .unwrap_or("")
    };
    input(
        get(TITLE),
        get(URL),
        get(USER),
        get(PASS),
        get(NOTE),
        get(OTP),
    )
}

fn parse_json(text: &str) -> Result<Parsed> {
    let doc: Value =
        serde_json::from_str(text).map_err(|_| "Не удалось прочитать экспорт JSON.")?;
    if doc["encrypted"] == true {
        return Err("Выберите незашифрованный экспорт JSON из Bitwarden.".into());
    }
    let rows = doc
        .as_array()
        .or_else(|| doc["items"].as_array())
        .or_else(|| doc["passwords"].as_array())
        .or_else(|| doc["logins"].as_array())
        .ok_or("В JSON не найден список учётных записей.")?;
    let bitwarden = doc.get("items").is_some()
        && (doc.get("encrypted").is_some()
            || rows.iter().any(|r| {
                r["login"].is_object() || (r["type"].is_number() && r.get("name").is_some())
            }));
    let mut parsed = Parsed {
        format: if bitwarden { "Bitwarden JSON" } else { "JSON" },
        inputs: vec![],
        failed: 0,
    };
    for row in rows {
        let Some(object) = row.as_object() else {
            parsed.failed += 1;
            continue;
        };
        if bitwarden {
            if row["type"].as_u64().is_some_and(|k| k != 1) {
                continue;
            }
            let Some(login) = row["login"].as_object() else {
                parsed.failed += 1;
                continue;
            };
            parsed.push(input(
                value(object, "name"),
                row["login"]["uris"][0]["uri"].as_str().unwrap_or(""),
                value(login, "username"),
                value(login, "password"),
                value(object, "notes"),
                value(login, "totp"),
            ));
        } else {
            parsed.push(generic_json(object));
        }
    }
    Ok(parsed)
}

impl Parsed {
    fn push(&mut self, input: SavePasswordInput) {
        if input.valid() {
            self.inputs.push(input);
        } else {
            self.failed += 1;
        }
    }
}

// Read only the chosen text. Shell substitutions and process environment variables
// are never evaluated, even when the export contains a dollar sign.
fn env_assignment<'a>(line: &'a str, lines: &mut std::str::Lines<'a>) -> Option<(&'a str, String)> {
    let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
    let (key, raw) = line.split_once('=')?;
    let key = key.trim();
    let mut bytes = key.bytes();
    if !bytes
        .next()
        .is_some_and(|c| c == b'_' || c.is_ascii_alphabetic())
        || !bytes.all(|c| c == b'_' || c.is_ascii_alphanumeric())
    {
        return None;
    }
    let raw = raw.trim_start();
    let value = if raw.starts_with(['\'', '"']) {
        let quote = raw.chars().next()?;
        let mut chars = raw[1..].chars();
        let mut value = String::new();
        loop {
            let Some(c) = chars.next() else {
                chars = lines.next()?.chars();
                value.push('\n');
                continue;
            };
            if c == quote {
                break;
            }
            if quote == '"' && c == '\\' {
                let Some(escaped) = chars.next() else {
                    // A backslash at the end of a double-quoted line joins the lines.
                    chars = lines.next()?.chars();
                    continue;
                };
                match escaped {
                    '"' => value.push('"'),
                    '\\' => value.push('\\'),
                    'n' => value.push('\n'),
                    'r' => value.push('\r'),
                    't' => value.push('\t'),
                    other => {
                        value.push('\\');
                        value.push(other);
                    }
                }
            } else {
                value.push(c);
            }
        }
        let suffix = chars.as_str().trim_start();
        if !suffix.is_empty() && !suffix.starts_with('#') {
            return None;
        }
        value
    } else {
        let mut last_space = false;
        let end = raw
            .char_indices()
            .find_map(|(i, c)| {
                let comment = c == '#' && last_space;
                last_space = c.is_whitespace();
                comment.then_some(i)
            })
            .unwrap_or(raw.len());
        raw[..end].trim_end().to_owned()
    };
    Some((key, value))
}

fn parse_env(text: &str) -> Parsed {
    let mut result = Parsed {
        format: "Brain / .env",
        inputs: vec![],
        failed: 0,
    };
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = env_assignment(line, &mut lines) {
            let mut credential = input(key, "", "", &value, "", "");
            credential.category = "api".into();
            result.push(credential);
        } else {
            result.failed += 1;
        }
    }
    result
}

pub(super) fn parse(text: &str, hint: &str) -> Result<Parsed> {
    let text = text.trim_start_matches('\u{feff}');
    if matches!(hint, "env" | "brain") {
        return Ok(parse_env(text));
    }
    if text.trim_start().starts_with(['{', '[']) {
        parse_json(text)
    } else {
        parse_csv(text, hint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_multiline_env_values_preserve_whitespace_without_importing_inner_assignments() {
        let export = concat!(
            "TOKEN=first # trailing comment\r\n",
            "PEM='line one  \r\n",
            "# still content\r\n",
            "INNER=part of the key\r\n",
            "\r\n",
            "  last line' # outside\r\n",
            "QUOTED=\"line one\n",
            r#"line two \"quoted\""#,
            "\n",
            "line three\"\n",
            "BAD-NAME=skip\n",
            "AFTER=literal${HOME}\n",
            "UNCLOSED='tail",
        );
        let parsed = parse_env(export);
        assert_eq!(parsed.failed, 2);
        let pairs: Vec<_> = parsed
            .inputs
            .iter()
            .map(|v| (v.title.as_str(), v.password.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("TOKEN", "first"),
                (
                    "PEM",
                    "line one  \n# still content\nINNER=part of the key\n\n  last line"
                ),
                ("QUOTED", "line one\nline two \"quoted\"\nline three"),
                ("AFTER", "literal${HOME}"),
            ]
        );
    }
}
