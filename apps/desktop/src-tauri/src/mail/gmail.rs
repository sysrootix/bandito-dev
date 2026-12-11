use super::{
    mime::{self, Part},
    Attachment, GoogleAccount, MailDetail, MailPage, MailProvider, MailSummary, MailThread,
    Outgoing, Result, SentMessage,
};
use futures_util::{stream, StreamExt, TryStreamExt};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
const NETWORK_ERROR: &str = "Не удалось связаться с Gmail. Проверьте подключение.";
const RESPONSE_ERROR: &str = "Gmail вернул письмо в неожиданном формате.";

pub(super) struct Gmail {
    client: Client,
    base: String,
    account: GoogleAccount,
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: String,
    thread_id: String,
    #[serde(default)]
    label_ids: Vec<String>,
    #[serde(default)]
    snippet: String,
    #[serde(default)]
    internal_date: String,
    #[serde(default)]
    payload: Part,
}

#[derive(Deserialize)]
struct MessageId {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    #[serde(default)]
    messages: Vec<MessageId>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct Thread {
    id: String,
    messages: Vec<Message>,
}

impl Gmail {
    pub(super) fn new(client: Client, account: GoogleAccount, token: String) -> Self {
        Self {
            client,
            base: API.into(),
            account,
            token,
        }
    }

    fn request(&self, method: Method, segments: &[&str]) -> Result<RequestBuilder> {
        let mut url = reqwest::Url::parse(&self.base).map_err(|_| NETWORK_ERROR)?;
        {
            let mut path = url.path_segments_mut().map_err(|_| NETWORK_ERROR)?;
            for segment in segments {
                if segment.is_empty()
                    || matches!(*segment, "." | "..")
                    || segment.chars().any(char::is_control)
                {
                    return Err("Неверный идентификатор письма.".into());
                }
                path.push(segment);
            }
        }
        Ok(self.client.request(method, url).bearer_auth(&self.token))
    }

    fn summary(&self, message: &Message) -> MailSummary {
        let part = &message.payload;
        MailSummary {
            id: message.id.clone(),
            thread_id: message.thread_id.clone(),
            account_id: self.account.id.clone(),
            account_email: self.account.email.clone(),
            account_color: self.account.color.clone(),
            message_id_header: part.header("Message-ID"),
            from: part.header("From"),
            to: part.header("To"),
            subject: part.header("Subject"),
            snippet: mime::snippet(&message.snippet),
            date: message
                .internal_date
                .parse()
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .or_else(|| {
                    mailparse::dateparse(&part.header("Date"))
                        .ok()
                        .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
                })
                .map_or(0, |date| date.timestamp_millis()),
            unread: message.label_ids.iter().any(|id| id == "UNREAD"),
        }
    }

    async fn summary_by_id(&self, id: &str) -> Result<Option<MailSummary>> {
        // The fields mask preserves the Gmail snippet without transferring any body data.
        let request = self.request(Method::GET, &["messages", id])?.query(&[
            ("format", "full"),
            (
                "fields",
                "id,threadId,labelIds,internalDate,snippet,payload(headers)",
            ),
        ]);
        let response = request.send().await.map_err(|_| NETWORK_ERROR)?;
        if response.status() == StatusCode::NOT_FOUND {
            // It may have been deleted between the inbox listing and this read.
            return Ok(None);
        }
        let message = parse(response).await?;
        Ok(Some(self.summary(&message)))
    }

    async fn detail(&self, message: Message) -> Result<MailDetail> {
        let mut remote_ids = Vec::new();
        let mut attachments: Vec<Attachment> = Vec::new();
        message.payload.inventory(&mut remote_ids, &mut attachments);
        let mut remote = HashMap::new();
        for id in remote_ids {
            let request =
                self.request(Method::GET, &["messages", &message.id, "attachments", id])?;
            let data: mime::PartBody = execute(request).await?;
            remote.insert(id, data.data);
        }
        let body = message.payload.text(&remote)?;
        Ok(MailDetail {
            summary: self.summary(&message),
            reply_to: message.payload.reply_recipient(
                &self.account.email,
                message.label_ids.iter().any(|label| label == "SENT"),
            ),
            body,
            attachments,
        })
    }
}

async fn parse<T: serde::de::DeserializeOwned>(response: Response) -> Result<T> {
    match response.status() {
        status if status.is_success() => response.json().await.map_err(|_| RESPONSE_ERROR.into()),
        StatusCode::UNAUTHORIZED => {
            Err("Срок доступа к Gmail истёк. Подключите аккаунт снова.".into())
        }
        StatusCode::FORBIDDEN => {
            Err("Google запретил доступ. Проверьте разрешения Gmail для этого аккаунта.".into())
        }
        StatusCode::NOT_FOUND => Err("Письмо больше недоступно.".into()),
        StatusCode::TOO_MANY_REQUESTS => {
            Err("Gmail временно ограничил запросы. Попробуйте чуть позже.".into())
        }
        status => Err(format!(
            "Не удалось выполнить запрос к Gmail (HTTP {}).",
            status.as_u16()
        )),
    }
}

async fn execute<T: serde::de::DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    parse(request.send().await.map_err(|_| NETWORK_ERROR)?).await
}

impl MailProvider for Gmail {
    async fn inbox(&self, query: &str, limit: usize, page_token: &str) -> Result<MailPage> {
        let mut request = self
            .request(Method::GET, &["messages"])?
            .query(&[("maxResults", limit.to_string())]);
        if !page_token.is_empty() {
            request = request.query(&[("pageToken", page_token)]);
        }
        if query.is_empty() {
            request = request.query(&[("labelIds", "INBOX")]);
        } else {
            request = request.query(&[("q", query)]);
        }
        let listing: Listing = execute(request).await?;
        let rows: Vec<Option<MailSummary>> = stream::iter(listing.messages.into_iter().take(limit))
            .map(|item| async move { self.summary_by_id(&item.id).await })
            .buffer_unordered(4)
            .try_collect()
            .await?;
        Ok(MailPage {
            messages: rows.into_iter().flatten().collect(),
            next: listing.next_page_token,
        })
    }

    async fn thread(&self, message_id: &str) -> Result<MailThread> {
        let request = self
            .request(Method::GET, &["messages", message_id])?
            .query(&[("format", "minimal"), ("fields", "threadId")]);
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ThreadId {
            thread_id: String,
        }
        let message: ThreadId = execute(request).await?;
        let request = self
            .request(Method::GET, &["threads", &message.thread_id])?
            .query(&[("format", "full")]);
        let thread: Thread = execute(request).await?;
        let mut messages: Vec<_> = stream::iter(thread.messages)
            .map(|message| self.detail(message))
            .buffered(4)
            .try_collect()
            .await?;
        messages.sort_by_key(|message| message.summary.date);
        Ok(MailThread {
            id: thread.id,
            account_id: self.account.id.clone(),
            messages,
        })
    }

    async fn send(&self, draft: Outgoing) -> Result<SentMessage> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct SendRequest<'a> {
            raw: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            thread_id: Option<&'a str>,
        }
        let raw = mime::compose(&self.account.email, &draft)?;
        let request = self
            .request(Method::POST, &["messages", "send"])?
            .json(&SendRequest {
                raw,
                thread_id: draft.thread_id.as_deref(),
            });
        execute(request).await
    }

    async fn mark_read(&self, message_id: &str) -> Result<()> {
        let request = self
            .request(Method::POST, &["messages", message_id, "modify"])?
            .query(&[("fields", "id")])
            .json(&serde_json::json!({"removeLabelIds": ["UNREAD"]}));
        let _: MessageId = execute(request).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
