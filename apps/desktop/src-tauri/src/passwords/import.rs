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
    let mut notes = notes.to_owned();
    if !otp.is_empty() {
        if !notes.is_empty() {
            notes.push_str("\n\n");
        }
        notes.push_str("OTP: ");
        notes.push_str(otp);
    }
    SavePasswordInput {
        id: None,
        expected_updated_at: None,
        title: if title.trim().is_empty() { url } else { title }
            .trim()
            .into(),
        service_url: url.trim().into(),
        username: username.into(),
        password: password.into(),
        notes,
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

pub(super) fn parse(text: &str, hint: &str) -> Result<Parsed> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().starts_with(['{', '[']) {
        parse_json(text)
    } else {
        parse_csv(text, hint)
    }
}
