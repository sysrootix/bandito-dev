use super::*;
use mailparse::MailHeaderMap;
use serde_json::json;

fn draft() -> Outgoing {
    Outgoing {
        to: "Мария <maria@example.test>, second@example.test".into(),
        subject: "Обсудим встречу и поездку в Хабаровск? "
            .repeat(4)
            .trim()
            .into(),
        body: "Здравствуйте!\nВстречаемся завтра?\nДо встречи.".into(),
        html: None,
        attachments: vec![],
        thread_id: Some("thread-123".into()),
        in_reply_to: Some("<original@example.test>".into()),
    }
}

#[test]
fn russian_subject_body_and_reply_headers_round_trip() {
    let draft = draft();
    let raw = URL_SAFE_NO_PAD
        .decode(compose("sender@example.test", &draft).unwrap())
        .unwrap();
    let mail = mailparse::parse_mail(&raw).unwrap();
    assert_eq!(
        mail.headers.get_first_value("Subject").unwrap(),
        draft.subject
    );
    assert_eq!(
        mail.headers.get_first_value("To").unwrap(),
        "Мария <maria@example.test>, second@example.test"
    );
    assert_eq!(
        mail.headers.get_first_value("References"),
        draft.in_reply_to
    );
    assert_eq!(
        mail.headers.get_first_value("In-Reply-To"),
        draft.in_reply_to
    );
    assert_eq!(mail.get_body().unwrap(), draft.body.replace('\n', "\r\n"));
    assert!(raw.is_ascii());
    assert!(raw.split(|&b| b == b'\n').all(|line| line.len() < 998));
}

#[test]
fn rejects_header_injection_and_incomplete_thread_context() {
    let mut d = draft();
    assert!(compose("a@b.test\r\nBcc: c@d.test", &d).is_err());
    d.to.push_str("\nBcc: c@d.test");
    assert!(compose("a@b.test", &d).is_err());
    let mut d = draft();
    d.subject.push_str("\rBcc: c@d.test");
    assert!(compose("a@b.test", &d).is_err());
    let mut d = draft();
    d.in_reply_to = Some("<a@b.test>\r\nBcc: <c@d.test>".into());
    assert!(compose("a@b.test", &d).is_err());
    d.in_reply_to = None;
    assert!(compose("a@b.test", &d).is_err());
    d.thread_id = None;
    assert!(compose("a@b.test", &d).is_ok());
}

#[test]
fn prefers_plain_text_and_handles_detached_body_without_opening_attachments() {
    let (plain, _, _) = encoding_rs::WINDOWS_1251.encode("Здравствуйте");
    let payload: Part = serde_json::from_value(json!({
        "mimeType":"multipart/mixed","parts":[
            {"mimeType":"multipart/alternative","parts":[
                {"mimeType":"text/plain","headers":[{"name":"Content-type","value":"text/plain; charset=windows-1251"}],
                 "body":{"attachmentId":"longtext","size":12}},
                {"mimeType":"text/html","body":{"data":URL_SAFE_NO_PAD.encode("<p>HTML</p>")}}
            ]},
            {"mimeType":"text/plain","filename":"запись.txt","body":{"size":12,"attachmentId":"file"}}
        ]
    })).unwrap();
    let mut attachments = vec![];
    let mut remote = vec![];
    payload.inventory(&mut remote, &mut attachments);
    assert_eq!(remote, ["longtext"]);
    assert_eq!(
        (attachments[0].filename.as_str(), attachments[0].size),
        ("запись.txt", 12)
    );
    let parts = HashMap::from([("longtext", URL_SAFE_NO_PAD.encode(&plain))]);
    assert_eq!(payload.text(&parts).unwrap(), "Здравствуйте");
}

#[test]
fn html_body_is_readable_inert_text() {
    let html = "<head><title>secret</title><style>.secret</style></head><body><p>Вопрос &amp; <b>ответ</b></p><script>secret()</script><p>Первая<br>Вторая<img src='https://secret.test/tracker'></p><p hidden>secret</p></body>";
    assert_eq!(html_text(html), "Вопрос & ответ\n\nПервая\nВторая");
    assert_eq!(snippet("An &amp; B <test>"), "An & B <test>");
}

#[test]
fn reply_uses_reply_to_or_sender_and_uses_recipient_for_own_sent_mail() {
    let part: Part = serde_json::from_value(json!({
        "headers": [
            {"name":"From", "value":"=?utf-8?B?dGhpcmRAZXhhbXBsZS50ZXN0LCBKYW5l?= <jane@example.test>"},
            {"name":"Reply-To", "value":"team@example.test"},
            {"name":"To", "value":"customer@example.test"}
        ]
    }))
    .unwrap();
    assert_eq!(
        part.reply_recipient("reader@example.test", false),
        "team@example.test"
    );
    assert_eq!(
        part.reply_recipient("jane@example.test", false),
        "customer@example.test"
    );
    assert_eq!(
        part.reply_recipient("alias@example.test", true),
        "customer@example.test"
    );
    let from_only: Part = serde_json::from_value(json!({"headers":[
        {"name":"From","value":"=?utf-8?B?dGhpcmRAZXhhbXBsZS50ZXN0LCBKYW5l?= <jane@example.test>"}
    ]}))
    .unwrap();
    assert_eq!(
        from_only.reply_recipient("reader@example.test", false),
        "jane@example.test"
    );
}

#[test]
fn mixed_mail_preserves_files_names_and_both_body_formats() {
    let mut mail = draft();
    mail.html = Some("<b>Здравствуйте!</b>".into());
    let dir = tempfile::tempdir().unwrap();
    let name = "большая фотография (1).png";
    let path = dir.path().join(name);
    let bytes: Vec<u8> = (0..=255).collect();
    std::fs::write(&path, &bytes).unwrap();
    mail.attachments
        .push(super::super::read_attachment(&path).unwrap());
    mail.attachments.push(OutgoingAttachment {
        filename: "empty.bin".into(),
        size: 0,
        data: String::new(),
    });
    let raw = URL_SAFE_NO_PAD
        .decode(compose("a@example.test", &mail).unwrap())
        .unwrap();
    let parsed = mailparse::parse_mail(&raw).unwrap();
    assert!(raw.is_ascii());
    assert_eq!(parsed.ctype.mimetype, "multipart/mixed");
    assert_eq!(parsed.subparts.len(), 3);
    let body = &parsed.subparts[0];
    assert_eq!(body.ctype.mimetype, "multipart/alternative");
    assert_eq!(
        body.subparts[0].get_body().unwrap(),
        mail.body.replace('\n', "\r\n")
    );
    assert_eq!(body.subparts[1].get_body().unwrap(), mail.html.unwrap());
    let image = &parsed.subparts[1];
    assert_eq!(image.ctype.mimetype, "image/png");
    assert_eq!(image.get_content_disposition().params["filename"], name);
    assert_eq!(image.get_body_raw().unwrap(), bytes);
    assert!(parsed.subparts[2].get_body_raw().unwrap().is_empty());
}

#[test]
fn attachment_guards_apply_to_picker_and_send() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("oversize.bin");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(MAX_ATTACHMENT_BYTES as u64 + 1)
        .unwrap();
    assert!(super::super::read_attachment(&path).is_err());
    let mut file = OutgoingAttachment {
        filename: "bad\r\nX: name".into(),
        size: 0,
        data: String::new(),
    };
    let mut raw = String::new();
    assert!(write_attachment(&mut raw, &file).is_err());
    file.filename = "photo.png".into();
    file.size = MAX_ATTACHMENT_BYTES + 1;
    assert!(write_attachment(&mut raw, &file).is_err());
    file.size = 1;
    file.data = "!!!!".into();
    assert!(write_attachment(&mut raw, &file).is_err());
}
