//! HTTP client for accounts and whole-vault snapshots (Cargo feature `client`).
//! The caller owns the bearer token, local vault and last applied version.
//! On conflict, preserve local edits until the caller merges or explicitly forces a push.

use crate::model::*;
use flate2::{write::GzEncoder, Compression};
use reqwest::{redirect::Policy, Client, Method, RequestBuilder, Response, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize};
use std::io::Write;
use std::{fmt, net::IpAddr, time::Duration};

#[derive(Debug)]
pub enum Error {
    InvalidEndpoint,
    Transport(reqwest::Error),
    Api { status: StatusCode, error: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEndpoint => {
                f.write_str("expected an HTTPS origin or HTTP loopback address")
            }
            Self::Transport(e) => e.fmt(f),
            Self::Api { status, error } => write!(f, "{status} ({error})"),
        }
    }
}
impl std::error::Error for Error {}
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Self::Transport(e)
    }
}

pub enum PushResult {
    Saved(Saved),
    Conflict(Conflict),
}

#[derive(Clone)]
pub struct CloudClient {
    http: Client,
    origin: Url,
}

impl CloudClient {
    pub fn new(origin: &str) -> Result<Self, Error> {
        let origin = Url::parse(origin).map_err(|_| Error::InvalidEndpoint)?;
        let host = origin.host_str().ok_or(Error::InvalidEndpoint)?;
        let local = host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if !(origin.scheme() == "https" || origin.scheme() == "http" && local)
            || !origin.username().is_empty()
            || origin.password().is_some()
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
        {
            return Err(Error::InvalidEndpoint);
        }
        let http = Client::builder()
            .timeout(Duration::from_secs(120))
            .redirect(Policy::none())
            .build()?;
        Ok(Self { http, origin })
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let mut url = self.origin.clone();
        url.set_path(&format!("/api/v1/{path}"));
        self.http.request(method, url)
    }

    pub async fn register(&self, account: &Register) -> Result<SignedIn, Error> {
        decode(self.request(Method::POST, "auth/register").json(account)).await
    }

    pub async fn login(&self, credentials: &Login) -> Result<SignedIn, Error> {
        decode(self.request(Method::POST, "auth/login").json(credentials)).await
    }

    pub async fn me(&self, token: &str) -> Result<Me, Error> {
        decode(self.request(Method::GET, "auth/me").bearer_auth(token)).await
    }

    pub async fn logout(&self, token: &str) -> Result<(), Error> {
        checked(
            self.request(Method::POST, "auth/logout")
                .bearer_auth(token)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    pub async fn google_config(&self) -> Result<GoogleConfig, Error> {
        decode(self.request(Method::GET, "oauth/google/config")).await
    }

    pub async fn google_exchange(
        &self,
        session: &str,
        request: &GoogleExchange,
    ) -> Result<GoogleAccountTokens, Error> {
        decode(
            self.request(Method::POST, "oauth/google/exchange")
                .bearer_auth(session)
                .json(request),
        )
        .await
    }

    pub async fn google_refresh(
        &self,
        session: &str,
        request: &GoogleRefresh,
    ) -> Result<GoogleAccessToken, Error> {
        decode(
            self.request(Method::POST, "oauth/google/refresh")
                .bearer_auth(session)
                .json(request),
        )
        .await
    }

    /// A stream has no overall deadline. Two missed heartbeats indicate a dead link.
    pub async fn events(&self, token: &str) -> Result<Response, Error> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/events");
        let response = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(55))
            .build()?
            .get(url)
            .header("accept", "text/event-stream")
            .bearer_auth(token)
            .send()
            .await?;
        checked(response).await
    }

    pub async fn pull(&self, token: &str) -> Result<Snapshot, Error> {
        decode(
            self.request(Method::GET, "sync/pull")
                .header("accept-encoding", "gzip")
                .bearer_auth(token),
        )
        .await
    }

    fn push_request(&self, token: &str, update: &Push) -> Result<reqwest::Request, Error> {
        let mut request = self
            .request(Method::POST, "sync/push")
            .bearer_auth(token)
            .json(update)
            .build()?;
        // The legacy JSON envelope may exceed the gzip decoder's strict inflated limit.
        let compressed = request
            .body()
            .and_then(|body| body.as_bytes())
            .filter(|body| body.len() <= crate::MAX_PAYLOAD_BYTES)
            .and_then(|body| {
                let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
                encoder.write_all(body).ok()?;
                encoder.finish().ok()
            });
        if let Some(bytes) = compressed {
            request.headers_mut().insert(
                "content-encoding",
                reqwest::header::HeaderValue::from_static("gzip"),
            );
            *request.body_mut() = Some(bytes.into());
        }
        Ok(request)
    }

    pub async fn push(&self, token: &str, update: &Push) -> Result<PushResult, Error> {
        let request = self.push_request(token, update)?;
        let gzip = request.headers().contains_key("content-encoding");
        let mut response = self.http.execute(request).await?;
        // Pre-gzip servers reject encoded JSON before any write. Never replay an
        // ambiguous transport failure, conflict or server error.
        if gzip
            && matches!(
                response.status(),
                StatusCode::BAD_REQUEST
                    | StatusCode::UNSUPPORTED_MEDIA_TYPE
                    | StatusCode::UNPROCESSABLE_ENTITY
            )
        {
            response = self
                .request(Method::POST, "sync/push")
                .bearer_auth(token)
                .json(update)
                .send()
                .await?;
        }
        if response.status() == StatusCode::CONFLICT {
            return Ok(PushResult::Conflict(response.json().await?));
        }
        Ok(PushResult::Saved(checked(response).await?.json().await?))
    }
}

async fn decode<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, Error> {
    Ok(checked(request.send().await?).await?.json().await?)
}

async fn checked(response: Response) -> Result<Response, Error> {
    #[derive(Deserialize)]
    struct Message {
        error: String,
    }
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let error = response
        .json::<Message>()
        .await
        .map(|body| body.error)
        .unwrap_or_else(|_| "unexpected_response".into());
    Err(Error::Api { status, error })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_push_preserves_json_envelope_and_auth() {
        let client = CloudClient::new("https://example.org").unwrap();
        let update = Push {
            base_version: 8,
            force: false,
            device_name: "Desktop".into(),
            payload_json: serde_json::to_string(&"# Тест\n".repeat(4096)).unwrap(),
        };
        let request = client.push_request("session", &update).unwrap();
        assert_eq!(request.headers()["authorization"], "Bearer session");
        assert_eq!(request.headers()["content-encoding"], "gzip");
        assert_eq!(request.headers()["content-type"], "application/json");
        let bytes = request.body().unwrap().as_bytes().unwrap();
        assert!(bytes.len() < update.payload_json.len() / 6);
        let decoded: serde_json::Value =
            serde_json::from_reader(flate2::read::GzDecoder::new(bytes)).unwrap();
        assert_eq!(decoded, serde_json::to_value(update).unwrap());
    }
}
