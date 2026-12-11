mod gmail;
mod mime;

use super::{google_oauth, with_services, Result, Shared};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{stream, StreamExt};
use gmail::Gmail;
use google_oauth::GoogleAccount;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum ProviderKind {
    Gmail,
}

#[derive(Serialize)]
pub(super) struct MailAccount {
    provider: ProviderKind,
    #[serde(flatten)]
    account: GoogleAccount,
}

impl From<GoogleAccount> for MailAccount {
    fn from(account: GoogleAccount) -> Self {
        Self {
            provider: ProviderKind::Gmail,
            account,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MailSummary {
    id: String,
    thread_id: String,
    account_id: String,
    account_email: String,
    account_color: String,
    message_id_header: String,
    from: String,
    to: String,
    subject: String,
    snippet: String,
    date: i64,
    unread: bool,
}

#[derive(Serialize)]
struct Attachment {
    filename: String,
    size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MailDetail {
    #[serde(flatten)]
    summary: MailSummary,
    reply_to: String,
    body: String,
    attachments: Vec<Attachment>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MailThread {
    id: String,
    account_id: String,
    messages: Vec<MailDetail>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountError {
    account_id: String,
    message: String,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct MailList {
    messages: Vec<MailSummary>,
    errors: Vec<AccountError>,
    next_page_tokens: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SentMessage {
    id: String,
    thread_id: String,
}

const MAX_ATTACHMENT_BYTES: usize = 15 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
pub(super) struct OutgoingAttachment {
    filename: String,
    size: usize,
    data: String,
}

fn read_attachment(path: &Path) -> Result<OutgoingAttachment> {
    use std::io::Read;
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|_| "Не удалось открыть файл.")?;
    let metadata = file.metadata().map_err(|_| "Не удалось проверить файл.")?;
    if !metadata.is_file() || metadata.len() > MAX_ATTACHMENT_BYTES as u64 {
        return Err("Выберите файл размером до 15 МБ.".into());
    }
    let filename = path
        .file_name()
        .ok_or("У файла нет имени.")?
        .to_string_lossy()
        .into_owned();
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take((MAX_ATTACHMENT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Не удалось прочитать файл.")?;
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err("Размер вложения превышает 15 МБ.".into());
    }
    Ok(OutgoingAttachment {
        filename,
        size: bytes.len(),
        data: STANDARD.encode(bytes),
    })
}

#[tauri::command]
pub(super) async fn pick_mail_attachment() -> Result<Option<OutgoingAttachment>> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Прикрепить файл или фото")
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || read_attachment(file.path()))
        .await
        .map_err(|_| "Не удалось загрузить вложение.".to_owned())?
        .map(Some)
}

struct Outgoing {
    to: String,
    subject: String,
    body: String,
    html: Option<String>,
    attachments: Vec<OutgoingAttachment>,
    thread_id: Option<String>,
    in_reply_to: Option<String>,
}

struct MailPage {
    messages: Vec<MailSummary>,
    next: Option<String>,
}

/// A connected mailbox. Its credentials and sender identity belong to one account.
trait MailProvider: Send + Sync {
    fn inbox(
        &self,
        query: &str,
        limit: usize,
        page_token: &str,
    ) -> impl std::future::Future<Output = Result<MailPage>> + Send;
    fn thread(
        &self,
        message_id: &str,
    ) -> impl std::future::Future<Output = Result<MailThread>> + Send;
    fn send(
        &self,
        draft: Outgoing,
    ) -> impl std::future::Future<Output = Result<SentMessage>> + Send;
    fn mark_read(&self, message_id: &str) -> impl std::future::Future<Output = Result<()>> + Send;
}

async fn root(state: State<'_, Shared>) -> Result<PathBuf> {
    with_services(state, |services| Ok(services.vault.root().to_owned())).await
}

async fn connected(root: &Path) -> Result<Vec<GoogleAccount>> {
    let root = root.to_owned();
    tauri::async_runtime::spawn_blocking(move || google_oauth::accounts(&root))
        .await
        .map_err(|_| "Не удалось получить аккаунты Google.".to_owned())?
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Не удалось подключиться к почте.".into())
}

async fn provider(
    root: &Path,
    account: GoogleAccount,
    client: reqwest::Client,
) -> Result<impl MailProvider> {
    let id = account.id.clone();
    let root = root.to_owned();
    let token =
        tauri::async_runtime::spawn_blocking(move || google_oauth::valid_access_token(&root, &id))
            .await
            .map_err(|_| "Не удалось получить доступ к почте.")??;
    Ok(Gmail::new(client, account, token))
}

fn select_account(accounts: Vec<GoogleAccount>, id: &str) -> Result<GoogleAccount> {
    accounts
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| "Этот аккаунт Google отключён.".into())
}

async fn mailbox(state: State<'_, Shared>, account_id: String) -> Result<impl MailProvider> {
    let root = root(state).await?;
    let account = select_account(connected(&root).await?, &account_id)?;
    provider(&root, account, client()?).await
}

#[tauri::command]
pub(super) async fn list_mail_accounts(state: State<'_, Shared>) -> Result<Vec<MailAccount>> {
    Ok(connected(&root(state).await?)
        .await?
        .into_iter()
        .map(MailAccount::from)
        .collect())
}

#[tauri::command]
pub(super) async fn list_mail_messages(
    state: State<'_, Shared>,
    account_id: Option<String>,
    query: Option<String>,
    max_results: Option<u32>,
    page_tokens: Option<BTreeMap<String, String>>,
) -> Result<MailList> {
    let root = root(state).await?;
    let accounts = connected(&root).await?;
    let accounts = match account_id {
        Some(id) => vec![select_account(accounts, &id)?],
        None => accounts,
    };
    let client = client()?;
    let query = query.as_deref().unwrap_or("").trim();
    let limit = max_results.unwrap_or(25).clamp(1, 100) as usize;
    let tokens = page_tokens.unwrap_or_default();
    let accounts = accounts
        .into_iter()
        .filter(|a| tokens.is_empty() || tokens.contains_key(&a.id));
    let requests = stream::iter(accounts).map(|account| {
        let id = account.id.clone();
        let cursor = tokens.get(&id).cloned().unwrap_or_default();
        let connection = provider(&root, account, client.clone());
        async move {
            let rows = match connection.await {
                Ok(provider) => provider.inbox(query, limit, &cursor).await,
                Err(err) => Err(err),
            };
            (id, cursor, rows)
        }
    });
    let results = requests.buffer_unordered(3).collect::<Vec<_>>().await;
    Ok(merge(results))
}

fn merge(results: Vec<(String, String, Result<MailPage>)>) -> MailList {
    let mut list = MailList::default();
    for (account_id, cursor, rows) in results {
        match rows {
            Ok(page) => {
                // Keep all rows from each Gmail page; trimming the merged list would skip
                // messages when the independent account cursors advance.
                list.messages.extend(page.messages);
                if let Some(next) = page.next {
                    list.next_page_tokens.insert(account_id, next);
                }
            }
            Err(message) => {
                list.next_page_tokens.insert(account_id.clone(), cursor);
                list.errors.push(AccountError {
                    account_id,
                    message,
                });
            }
        }
    }
    list.messages.sort_unstable_by(|a, b| {
        (Reverse(a.date), &a.account_id, &a.id).cmp(&(Reverse(b.date), &b.account_id, &b.id))
    });
    list.errors
        .sort_unstable_by(|a, b| a.account_id.cmp(&b.account_id));
    list
}

#[tauri::command]
pub(super) async fn get_mail_message(
    state: State<'_, Shared>,
    account_id: String,
    message_id: String,
) -> Result<MailThread> {
    mailbox(state, account_id).await?.thread(&message_id).await
}

// Keep the flat IPC arguments compatible with existing drafts.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(super) async fn send_mail_message(
    state: State<'_, Shared>,
    account_id: String,
    to: String,
    subject: String,
    body: String,
    thread_id: Option<String>,
    in_reply_to: Option<String>,
    html: Option<String>,
    attachments: Option<Vec<OutgoingAttachment>>,
) -> Result<SentMessage> {
    mailbox(state, account_id)
        .await?
        .send(Outgoing {
            to,
            subject,
            body,
            html,
            attachments: attachments.unwrap_or_default(),
            thread_id,
            in_reply_to,
        })
        .await
}

#[tauri::command]
pub(super) async fn mark_mail_read(
    state: State<'_, Shared>,
    account_id: String,
    message_id: String,
) -> Result<()> {
    mailbox(state, account_id)
        .await?
        .mark_read(&message_id)
        .await
}
