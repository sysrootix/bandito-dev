use super::*;
use crate::mail::{merge, select_account};
use axum::{
    extract::{OriginalUri, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Records(Arc<Mutex<Vec<(String, String, Value)>>>);

async fn mock(
    State(records): State<Records>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Json<Value> {
    let token = headers["authorization"].to_str().unwrap().to_owned();
    records.0.lock().unwrap().push((
        token.clone(),
        uri.to_string(),
        body.map(|x| x.0).unwrap_or_default(),
    ));
    let message = |id: &str, date: &str| {
        json!({
            "id":id, "threadId":"conversation", "internalDate":date, "labelIds":["UNREAD"],
            "payload":{"mimeType":"text/plain","headers":[{"name":"Message-Id","value":"<a@test.example>"}],"body":{"data":URL_SAFE_NO_PAD.encode("Письмо")}}
        })
    };
    Json(match uri.path() {
        "/messages" => json!({"messages":[{"id":"same"}],"nextPageToken":"second-page"}),
        "/messages/same" if uri.query().unwrap().contains("minimal") => {
            json!({"threadId":"conversation"})
        }
        "/messages/same" => message("same", if token.ends_with('b') { "20" } else { "10" }),
        "/threads/conversation" => {
            json!({"id":"conversation","messages":[message("same","20"), message("first","10")]})
        }
        "/messages/send" => json!({"id":"sent","threadId":"conversation"}),
        "/messages/same/modify" => json!({"id":"same"}),
        _ => panic!("unexpected request {}", uri),
    })
}

fn account(id: &str) -> GoogleAccount {
    GoogleAccount {
        id: id.to_owned(),
        email: format!("{id}@example.test"),
        name: None,
        picture: None,
        color: format!("#{id}"),
        scopes: vec![],
        connected_at: String::new(),
    }
}

#[tokio::test]
async fn two_mailboxes_with_identical_message_ids_keep_their_token_sender_and_cursor() {
    let records = Records::default();
    let app = Router::new()
        .route("/messages", get(mock))
        .route("/messages/same", get(mock))
        .route("/threads/conversation", get(mock))
        .route("/messages/send", post(mock))
        .route("/messages/same/modify", post(mock))
        .with_state(records.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let worker = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let gmail = |id| {
        let selected = select_account(vec![account("a"), account("b")], id).unwrap();
        let mut provider = Gmail::new(Client::new(), selected, id.into());
        provider.base = url.clone();
        provider
    };
    assert!(select_account(vec![account("a")], "missing").is_err());
    let a = gmail("a");
    let b = gmail("b");
    let (one, two) = tokio::join!(a.inbox("", 1, ""), b.inbox("пример", 1, "cursor-b"));
    let list = merge(vec![
        ("a".into(), "".into(), one),
        ("b".into(), "cursor-b".into(), two),
        ("offline".into(), "old".into(), Err("Ошибка".into())),
    ]);
    assert_eq!(list.messages.len(), 2);
    assert_eq!(list.messages[0].account_id, "b");
    assert_eq!(list.messages[0].account_email, "b@example.test");
    assert_eq!(list.messages[1].account_color, "#a");
    assert_eq!(list.messages[0].id, list.messages[1].id);
    assert_eq!(list.next_page_tokens["a"], "second-page");
    assert_eq!(list.next_page_tokens["offline"], "old");
    assert_eq!(list.errors.len(), 1);
    let thread = b.thread("same").await.unwrap();
    assert_eq!(thread.messages.len(), 2);
    assert_eq!(thread.messages[0].summary.id, "first");
    assert_eq!(thread.messages[1].body, "Письмо");
    assert_eq!(
        thread.messages[0].summary.message_id_header,
        "<a@test.example>"
    );
    b.mark_read("same").await.unwrap();
    b.send(Outgoing {
        to: "friend@example.test".into(),
        subject: "Ответ".into(),
        body: "Текст".into(),
        html: None,
        attachments: vec![],
        thread_id: Some(thread.id),
        in_reply_to: Some(thread.messages[0].summary.message_id_header.clone()),
    })
    .await
    .unwrap();
    let calls = records.0.lock().unwrap();
    assert!(calls
        .iter()
        .any(|(auth, path, _)| auth == "Bearer a" && path.contains("labelIds=INBOX")));
    assert!(calls.iter().any(|(auth, path, _)| auth == "Bearer b"
        && path.contains("pageToken=cursor-b")
        && path.contains("q=")));
    for (auth, path, value) in calls
        .iter()
        .filter(|(_, p, _)| p.contains("threads/") || p.contains("/modify") || p.contains("/send"))
    {
        assert_eq!(auth, "Bearer b");
        if path.contains("/modify") {
            assert_eq!(value, &json!({"removeLabelIds":["UNREAD"]}));
        }
        if path.contains("/send") {
            assert_eq!(value["threadId"], "conversation");
            let raw = URL_SAFE_NO_PAD
                .decode(value["raw"].as_str().unwrap())
                .unwrap();
            assert!(String::from_utf8(raw)
                .unwrap()
                .contains("From: b@example.test\r\n"));
        }
    }
    worker.abort();
}

#[test]
fn mailbox_metadata_exposes_provider_alongside_flat_account_fields() {
    let value = serde_json::to_value(crate::mail::MailAccount::from(account("a"))).unwrap();
    assert_eq!(value["provider"], "gmail");
    assert_eq!(value["id"], "a");
    assert_eq!(value["email"], "a@example.test");
    assert!(value.get("account").is_none());
}
