// Pre-render both public URLs from the same translation table as the app demo.
use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render(template: &str, translations: &Value, lang: &str) -> String {
    let dict = &translations[lang];
    let text = |key: &str| {
        dict[key]
            .as_str()
            .unwrap_or_else(|| panic!("Missing {lang}: {key}"))
    };
    let url = if lang == "ru" {
        "https://bandito.dev/ru/"
    } else {
        "https://bandito.dev/"
    };
    let (head, body) = template.split_once("<body>").unwrap();
    let mut head = head.to_owned();
    if lang == "ru" {
        head = head
            .replace("<html lang=\"en\">", "<html lang=\"ru\">")
            .replace(
                "rel=\"canonical\" href=\"https://bandito.dev/\"",
                &format!("rel=\"canonical\" href=\"{url}\""),
            )
            .replace(
                "property=\"og:url\" content=\"https://bandito.dev/\"",
                &format!("property=\"og:url\" content=\"{url}\""),
            )
            .replace("og:locale\" content=\"en_US", "og:locale\" content=\"ru_RU")
            .replace(
                "og:locale:alternate\" content=\"ru_RU",
                "og:locale:alternate\" content=\"en_US",
            );
    }
    for key in ["title", "desc"] {
        head = head.replace(
            &escape(translations["en"][key].as_str().unwrap()),
            &escape(text(key)),
        );
    }

    let mut questions = Vec::new();
    let mut html = String::from("<body>");
    // data-i18n marks text-only elements. Attributes and scripts are left alone.
    let mut rest = body;
    while let Some((prefix, after)) = rest.split_once(" data-i18n=\"") {
        let (key, content) = after.split_once("\">").unwrap();
        let (original, end) = content.split_once('<').unwrap();
        assert!(end.starts_with('/'), "Nested tags inside {key}");
        html.push_str(prefix);
        html.push_str(&format!(" data-i18n=\"{key}\">{}", escape(text(key))));
        rest = &content[original.len()..];
        if let Some(n) = key.strip_prefix("faq.q") {
            questions.push(json!({"@type":"Question","name":text(key),
                "acceptedAnswer":{"@type":"Answer","text":text(&format!("faq.a{n}"))}}));
        }
    }
    html.push_str(rest);
    if lang == "ru" {
        html = html
            .replace("hreflang=\"en\" aria-current=\"page\"", "hreflang=\"en\"")
            .replace(
                "hreflang=\"ru\">RU",
                "hreflang=\"ru\" aria-current=\"page\">RU",
            );
    }
    let schema = json!({
        "@context":"https://schema.org",
        "@graph":[
            {"@type":"WebSite","name":"Bandito","url":"https://bandito.dev/","inLanguage":["en","ru"]},
            {"@type":"SoftwareApplication","name":"Bandito","url":url,"inLanguage":lang,
            "image":"https://bandito.dev/og-image.jpg","description":text("desc"),
            "applicationCategory":"ProductivityApplication","operatingSystem":"macOS 13+, Windows 10/11, Linux",
            "downloadUrl":"https://bandito.dev/download","offers":{"@type":"Offer","price":"0","priceCurrency":"USD"},
            "featureList": [text("bento.c1.t"),text("bento.c2.t"),text("bento.c3.t"),text("bento.c4.t")]},
            {"@type":"FAQPage","url":format!("{url}#faq"),"inLanguage":lang,"mainEntity":questions}
        ]
    });
    let json = serde_json::to_string_pretty(&schema)
        .unwrap()
        .replace('<', "\\u003c");
    head.replace(
        "<!-- structured-data -->",
        &format!("<script type=\"application/ld+json\">{json}</script>"),
    ) + &html
}

fn main() {
    println!("cargo:rerun-if-changed=static/index.html");
    let template = include_str!("static/index.html");
    let (_, table) = template.split_once("const I18N = ").unwrap();
    let translations: Value = serde_json::Deserializer::from_str(table)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for lang in ["en", "ru"] {
        fs::write(
            out.join(format!("{lang}.html")),
            render(template, &translations, lang),
        )
        .unwrap();
    }
}
