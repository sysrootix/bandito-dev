use super::{Attachment, Outgoing, OutgoingAttachment, Result, MAX_ATTACHMENT_BYTES};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use dom_query::Document;
use encoding_rs::{Encoding, UTF_8};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct PartBody {
    pub(super) data: String,
    attachment_id: String,
    size: u64,
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Part {
    mime_type: String,
    filename: String,
    headers: Vec<Header>,
    body: PartBody,
    parts: Vec<Part>,
}

impl Part {
    pub(super) fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| decode_header(&h.value))
            .unwrap_or_default()
    }

    // Parse the original header before decoding display names: an encoded comma
    // in a sender's name is not a separator between two recipients.
    fn addresses(&self, name: &str) -> Vec<String> {
        let mut recipients = Vec::new();
        for header in self
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name))
        {
            let raw = format!("X: {}", header.value);
            let Ok((header, _)) = mailparse::parse_header(raw.as_bytes()) else {
                continue;
            };
            let Ok(list) = mailparse::addrparse_header(&header) else {
                continue;
            };
            for address in list.iter() {
                match address {
                    mailparse::MailAddr::Single(a) => recipients.push(a.addr.clone()),
                    mailparse::MailAddr::Group(g) => {
                        recipients.extend(g.addrs.iter().map(|a| a.addr.clone()))
                    }
                }
            }
        }
        recipients.retain(|address| bare_address(address));
        recipients
    }

    pub(super) fn reply_recipient(&self, account_email: &str, sent: bool) -> String {
        let from = self.addresses("From");
        if sent
            || from
                .iter()
                .any(|address| address.eq_ignore_ascii_case(account_email))
        {
            return self.addresses("To").join(", ");
        }
        let reply_to = self.addresses("Reply-To");
        if reply_to.is_empty() {
            from.join(", ")
        } else {
            reply_to.join(", ")
        }
    }

    fn attachment_name(&self) -> Option<String> {
        if !self.filename.is_empty() {
            return Some(decode_header(&self.filename));
        }
        let disposition = mailparse::parse_content_disposition(&self.header("Content-Disposition"));
        if let Some(filename) = disposition.params.get("filename") {
            return Some(filename.to_owned());
        }
        if disposition.disposition == mailparse::DispositionType::Attachment {
            return Some("Вложение".into());
        }
        None
    }

    pub(super) fn inventory<'a>(&'a self, remote: &mut Vec<&'a str>, files: &mut Vec<Attachment>) {
        if let Some(filename) = self.attachment_name() {
            files.push(Attachment {
                filename,
                size: self.body.size,
            });
            return;
        }
        if is_text(&self.mime_type)
            && self.body.data.is_empty()
            && !self.body.attachment_id.is_empty()
        {
            remote.push(&self.body.attachment_id);
        }
        for part in &self.parts {
            part.inventory(remote, files);
        }
    }

    pub(super) fn text(&self, remote: &HashMap<&str, String>) -> Result<String> {
        Ok(self.best_body(remote)?.1)
    }

    // Prefer plain text over HTML in alternatives and keep all parts of a mixed body.
    fn best_body(&self, remote: &HashMap<&str, String>) -> Result<(u8, String)> {
        if self.attachment_name().is_some() {
            return Ok((0, String::new()));
        }
        if !self.parts.is_empty() {
            let mut rank = 0;
            let mut text = String::new();
            let alternative = self.mime_type.eq_ignore_ascii_case("multipart/alternative");
            for part in &self.parts {
                let (quality, value) = part.best_body(remote)?;
                if value.is_empty() {
                    continue;
                }
                if alternative {
                    if quality >= rank {
                        text = value;
                    }
                } else {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(&value);
                }
                rank = rank.max(quality);
            }
            return Ok((rank, text));
        }
        if !is_text(&self.mime_type) {
            return Ok((0, String::new()));
        }
        let data = remote
            .get(self.body.attachment_id.as_str())
            .unwrap_or(&self.body.data);
        let bytes = URL_SAFE_NO_PAD
            .decode(data)
            .or_else(|_| URL_SAFE.decode(data))
            .map_err(|_| "Не удалось прочитать текст письма.")?;
        let content_type = mailparse::parse_content_type(&self.header("Content-Type"));
        let encoding = content_type
            .params
            .get("charset")
            .and_then(|s| Encoding::for_label(s.as_bytes()))
            .unwrap_or(UTF_8);
        let (text, _, _) = encoding.decode(&bytes);
        if self.mime_type.eq_ignore_ascii_case("text/html") {
            Ok((1, html_text(&text)))
        } else {
            Ok((
                2,
                text.replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .trim_end()
                    .to_owned(),
            ))
        }
    }
}

fn is_text(mime_type: &str) -> bool {
    mime_type.eq_ignore_ascii_case("text/plain") || mime_type.eq_ignore_ascii_case("text/html")
}

fn decode_header(value: &str) -> String {
    let header = format!("X: {value}");
    mailparse::parse_header(header.as_bytes())
        .map(|(h, _)| h.get_value())
        .unwrap_or_else(|_| value.to_owned())
}

pub(super) fn snippet(text: &str) -> String {
    if !text.contains('&') {
        return text.into();
    }
    // Gmail snippets are entity-escaped plain text, including literal angle brackets.
    Document::fragment(text.replace('<', "&lt;"))
        .text()
        .to_string()
}

fn html_text(value: &str) -> String {
    // Parse locally and extract visible text. No markup or network resources reach the webview.
    let document = Document::from(value);
    document
        .select("head, script, style, noscript, template, svg, iframe, [hidden]")
        .remove();
    document.formatted_text().to_string()
}

fn header_safe(value: &str) -> bool {
    !value.chars().any(char::is_control)
}

// Each encoded word must be <= 75 ASCII characters and independently decodable.
fn words(value: &str) -> String {
    let mut chunks = Vec::new();
    let mut remaining = value;
    while !remaining.is_empty() {
        let mut end = remaining.len().min(45);
        while !remaining.is_char_boundary(end) {
            end -= 1;
        }
        chunks.push(format!(
            "=?UTF-8?B?{}?=",
            STANDARD.encode(&remaining[..end])
        ));
        remaining = &remaining[end..];
    }
    chunks.join("\r\n ")
}

fn bare_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && address.len() <= 254
        && address.is_ascii()
        && !address
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control() || b"<>,;:".contains(&b))
}

fn mailboxes(value: &str) -> Result<String> {
    let error = "Проверьте адрес электронной почты.";
    if !header_safe(value) {
        return Err(error.into());
    }
    let parsed = mailparse::addrparse(value).map_err(|_| error)?;
    if parsed.is_empty() {
        return Err(error.into());
    }
    let mut addresses = vec![];
    for mailbox in parsed.iter() {
        let mailparse::MailAddr::Single(mailbox) = mailbox else {
            return Err(error.into());
        };
        let addr = &mailbox.addr;
        if !bare_address(addr) {
            return Err(error.into());
        }
        addresses.push(match mailbox.display_name.as_deref() {
            Some(name) if !name.is_empty() => format!("{} <{}>", words(name), addr),
            _ => addr.to_owned(),
        });
    }
    Ok(addresses.join(",\r\n "))
}

fn write_base64_part(raw: &mut String, encoded: &str) {
    raw.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
    for line in encoded.as_bytes().chunks(76) {
        raw.push_str(std::str::from_utf8(line).expect("validated base64"));
        raw.push_str("\r\n");
    }
}

fn write_text(raw: &mut String, subtype: &str, body: &str) {
    raw.push_str(&format!("Content-Type: text/{subtype}; charset=UTF-8\r\n"));
    let normalized = body
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    write_base64_part(raw, &STANDARD.encode(normalized));
}

fn begin_multipart(raw: &mut String, subtype: &str) -> String {
    // The underscore cannot occur in a base64 body.
    let boundary = format!("bandito_{}_{:032x}", subtype, rand::random::<u128>());
    raw.push_str(&format!(
        "Content-Type: multipart/{subtype}; boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\n"
    ));
    boundary
}

fn write_attachment(raw: &mut String, file: &OutgoingAttachment) -> Result<()> {
    use std::fmt::Write;
    if file.filename.is_empty()
        || file.filename.len() > 255
        || !header_safe(&file.filename)
        || file.filename.contains(['/', '\\'])
    {
        return Err("Недопустимое имя вложения.".into());
    }
    if file.size > MAX_ATTACHMENT_BYTES
        || file.data.len() != file.size.div_ceil(3) * 4
        || STANDARD
            .decode(&file.data)
            .map_or(true, |bytes| bytes.len() != file.size)
    {
        return Err("Не удалось проверить содержимое или размер вложения.".into());
    }
    let extension = std::path::Path::new(&file.filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime_type = match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    };
    write!(
        raw,
        "Content-Type: {mime_type}\r\nContent-Disposition: attachment"
    )
    .unwrap();
    // RFC 2231 continuations preserve Unicode names and keep header lines short.
    let mut remaining = file.filename.as_str();
    for index in 0.. {
        if remaining.is_empty() {
            break;
        }
        let mut end = remaining.len().min(16);
        while !remaining.is_char_boundary(end) {
            end -= 1;
        }
        let (chunk, rest) = remaining.split_at(end);
        remaining = rest;
        write!(raw, ";\r\n filename*{index}*=").unwrap();
        if index == 0 {
            raw.push_str("UTF-8''");
        }
        for byte in chunk.bytes() {
            write!(raw, "%{byte:02X}").unwrap();
        }
    }
    raw.push_str("\r\n");
    write_base64_part(raw, &file.data);
    Ok(())
}

pub(super) fn compose(sender: &str, draft: &Outgoing) -> Result<String> {
    let from = mailboxes(sender)?;
    let to = mailboxes(&draft.to)?;
    if !header_safe(&draft.subject) {
        return Err("Проверьте тему письма.".into());
    }
    let mut headers = vec![
        format!("Date: {}", chrono::Utc::now().to_rfc2822()),
        format!("From: {from}"),
        format!("To: {to}"),
        format!("Subject: {}", words(&draft.subject)),
    ];
    match (&draft.thread_id, &draft.in_reply_to) {
        (Some(thread), Some(id)) if !thread.is_empty() => {
            let id = id
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .filter(|s| {
                    s.contains('@')
                        && s.is_ascii()
                        && !s.contains(['<', '>', ' '])
                        && header_safe(s)
                })
                .ok_or("У исходного письма неверный Message-ID.")?;
            if id.len() > 950 {
                return Err("Слишком длинный Message-ID.".into());
            }
            headers.push(format!("In-Reply-To: <{id}>"));
            headers.push(format!("References: <{id}>"));
        }
        (None, None) => {}
        _ => return Err("Чтобы ответить в цепочке, откройте исходное письмо ещё раз.".into()),
    }
    headers.push("MIME-Version: 1.0".into());
    let mut raw = headers.join("\r\n");
    raw.push_str("\r\n");
    let mixed = (!draft.attachments.is_empty()).then(|| begin_multipart(&mut raw, "mixed"));
    if let Some(html) = &draft.html {
        let alternative = begin_multipart(&mut raw, "alternative");
        write_text(&mut raw, "plain", &draft.body);
        raw.push_str(&format!("\r\n--{alternative}\r\n"));
        write_text(&mut raw, "html", html);
        raw.push_str(&format!("\r\n--{alternative}--\r\n"));
    } else {
        write_text(&mut raw, "plain", &draft.body);
    }
    if let Some(boundary) = mixed {
        for file in &draft.attachments {
            raw.push_str(&format!("\r\n--{boundary}\r\n"));
            write_attachment(&mut raw, file)?;
        }
        raw.push_str(&format!("\r\n--{boundary}--\r\n"));
    }
    Ok(URL_SAFE_NO_PAD.encode(raw))
}

#[cfg(test)]
mod tests;
