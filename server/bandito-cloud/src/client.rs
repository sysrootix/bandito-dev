//! HTTP client for accounts and whole-vault snapshots (Cargo feature `client`).
//! The caller owns the bearer token, local vault and last applied version.
//! On conflict, preserve local edits until the caller merges or explicitly forces a push.

use crate::model::*;
use reqwest::{redirect::Policy, Client, Method, RequestBuilder, Response, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize};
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

    pub async fn pull(&self, token: &str) -> Result<Snapshot, Error> {
        decode(self.request(Method::GET, "sync/pull").bearer_auth(token)).await
    }

    pub async fn push(&self, token: &str, update: &Push) -> Result<PushResult, Error> {
        let response = self
            .request(Method::POST, "sync/push")
            .bearer_auth(token)
            .json(update)
            .send()
            .await?;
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
