//! Google token grants shared by the Bandito broker and the desktop's own OAuth client.
use crate::model::{GoogleAccessToken, GoogleAccountTokens, GoogleExchange, GoogleRefresh};
use reqwest::{redirect::Policy, Client, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize};
use std::{fmt, sync::Arc, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoogleOAuthError {
    NotConfigured,
    InvalidRedirect,
    InvalidRequest,
    InvalidGrant,
    ClientInit,
    Provider,
}

impl GoogleOAuthError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "google_oauth_disabled",
            Self::InvalidRedirect => "invalid_redirect_uri",
            Self::InvalidRequest => "invalid_oauth_request",
            Self::InvalidGrant => "google_invalid_grant",
            Self::ClientInit => "google_client_init_failed",
            Self::Provider => "google_oauth_failed",
        }
    }
}

impl fmt::Display for GoogleOAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for GoogleOAuthError {}
type Result<T> = std::result::Result<T, GoogleOAuthError>;

#[derive(Clone)]
pub struct GoogleOAuth {
    http: Client,
    settings: Arc<Settings>,
}

struct Settings {
    client_id: String,
    client_secret: String,
    token_url: String,
    userinfo_url: String,
}

impl GoogleOAuth {
    pub fn new(client_id: String, client_secret: String) -> Result<Self> {
        Self::with_endpoints(
            client_id,
            client_secret,
            "https://oauth2.googleapis.com/token",
            "https://www.googleapis.com/oauth2/v2/userinfo",
        )
    }

    fn with_endpoints(
        client_id: String,
        client_secret: String,
        token_url: &str,
        userinfo_url: &str,
    ) -> Result<Self> {
        if client_id.trim().is_empty() || client_secret.trim().is_empty() {
            return Err(GoogleOAuthError::NotConfigured);
        }
        let http = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| GoogleOAuthError::ClientInit)?;
        Ok(Self {
            http,
            settings: Arc::new(Settings {
                client_id,
                client_secret,
                token_url: token_url.to_owned(),
                userinfo_url: userinfo_url.to_owned(),
            }),
        })
    }

    pub fn client_id(&self) -> &str {
        &self.settings.client_id
    }

    async fn token(&self, grant: &[(&str, &str)]) -> Result<TokenResponse> {
        let mut form = grant.to_vec();
        form.push(("client_id", &self.settings.client_id));
        form.push(("client_secret", &self.settings.client_secret));
        let response = self
            .http
            .post(&self.settings.token_url)
            .form(&form)
            .send()
            .await
            .map_err(|_| GoogleOAuthError::Provider)?;
        if response.status() == StatusCode::BAD_REQUEST {
            #[derive(Deserialize)]
            struct GrantError {
                error: String,
            }
            if response
                .json::<GrantError>()
                .await
                .is_ok_and(|err| err.error == "invalid_grant")
            {
                return Err(GoogleOAuthError::InvalidGrant);
            }
            return Err(GoogleOAuthError::Provider);
        }
        let token: TokenResponse = provider_json(response).await?;
        if token.access_token.trim().is_empty() || token.expires_in == 0 {
            return Err(GoogleOAuthError::Provider);
        }
        Ok(token)
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    #[serde(default)]
    scope: String,
}

#[derive(Deserialize)]
struct Profile {
    email: String,
    name: Option<String>,
    picture: Option<String>,
}

async fn provider_json<T: DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    if !response.status().is_success() {
        return Err(GoogleOAuthError::Provider);
    }
    response
        .json()
        .await
        .map_err(|_| GoogleOAuthError::Provider)
}

fn loopback_redirect(value: &str) -> bool {
    // Check the original authority as well as the URL. Browser parsers normalize alternative
    // spellings of 127.0.0.1 and elide the explicit default port.
    let Some((host, port)) = value
        .strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .and_then(|authority| authority.split_once(':'))
    else {
        return false;
    };
    matches!(host, "127.0.0.1" | "localhost")
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p > 0)
        && !value.contains(['#', '?', '\\'])
        && !value.chars().any(|c| c.is_ascii_control() || c == ' ')
        && Url::parse(value).is_ok()
}

impl GoogleOAuth {
    pub async fn exchange(&self, request: &GoogleExchange) -> Result<GoogleAccountTokens> {
        if !loopback_redirect(&request.redirect_uri) {
            return Err(GoogleOAuthError::InvalidRedirect);
        }
        if request.code.trim().is_empty()
            || !(43..=128).contains(&request.code_verifier.len())
            || !request
                .code_verifier
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        {
            return Err(GoogleOAuthError::InvalidRequest);
        }
        let grant = self
            .token(&[
                ("grant_type", "authorization_code"),
                ("code", &request.code),
                ("code_verifier", &request.code_verifier),
                ("redirect_uri", &request.redirect_uri),
            ])
            .await?;
        let profile = self
            .http
            .get(&self.settings.userinfo_url)
            .bearer_auth(&grant.access_token)
            .send()
            .await
            .map_err(|_| GoogleOAuthError::Provider)?;
        let profile: Profile = provider_json(profile).await?;
        if profile.email.trim().is_empty() {
            return Err(GoogleOAuthError::Provider);
        }
        Ok(GoogleAccountTokens {
            access_token: grant.access_token,
            refresh_token: grant.refresh_token,
            expires_in: grant.expires_in,
            scope: grant.scope,
            email: profile.email,
            name: profile.name,
            picture: profile.picture,
        })
    }

    pub async fn refresh(&self, request: &GoogleRefresh) -> Result<GoogleAccessToken> {
        if request.refresh_token.trim().is_empty() {
            return Err(GoogleOAuthError::InvalidRequest);
        }
        let token = self
            .token(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &request.refresh_token),
            ])
            .await?;
        Ok(GoogleAccessToken {
            access_token: token.access_token,
            expires_in: token.expires_in,
            scope: token.scope,
        })
    }
}

pub(crate) mod routes {
    use crate::{auth::Session, ApiError, App, Body, Result};
    use crate::{
        model::{
            GoogleAccessToken, GoogleAccountTokens, GoogleConfig, GoogleExchange, GoogleRefresh,
        },
        oauth::{GoogleOAuth, GoogleOAuthError},
    };
    use axum::{extract::State, http::StatusCode, Json};

    impl From<GoogleOAuthError> for ApiError {
        fn from(error: GoogleOAuthError) -> Self {
            let status = match error {
                GoogleOAuthError::NotConfigured => StatusCode::SERVICE_UNAVAILABLE,
                GoogleOAuthError::InvalidRedirect
                | GoogleOAuthError::InvalidRequest
                | GoogleOAuthError::InvalidGrant => StatusCode::BAD_REQUEST,
                GoogleOAuthError::Provider => StatusCode::BAD_GATEWAY,
                GoogleOAuthError::ClientInit => StatusCode::INTERNAL_SERVER_ERROR,
            };
            Self(status, error.code())
        }
    }

    pub(crate) fn from_env() -> Result<Option<GoogleOAuth>> {
        let client_id = std::env::var("GOOGLE_OAUTH_CLIENT_ID").unwrap_or_default();
        let secret = std::env::var("GOOGLE_OAUTH_CLIENT_SECRET").unwrap_or_default();
        match GoogleOAuth::new(client_id, secret) {
            Ok(google) => Ok(Some(google)),
            Err(GoogleOAuthError::NotConfigured) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn enabled(app: &App) -> Result<&GoogleOAuth> {
        app.google
            .as_ref()
            .ok_or_else(|| GoogleOAuthError::NotConfigured.into())
    }

    pub(crate) async fn config(State(app): State<App>) -> Json<GoogleConfig> {
        Json(GoogleConfig {
            enabled: app.google.is_some(),
            client_id: app.google.as_ref().map(|g| g.client_id().to_owned()),
        })
    }

    pub(crate) async fn exchange(
        _session: Session,
        State(app): State<App>,
        Body(request): Body<GoogleExchange>,
    ) -> Result<Json<GoogleAccountTokens>> {
        Ok(Json(enabled(&app)?.exchange(&request).await?))
    }

    pub(crate) async fn refresh(
        _session: Session,
        State(app): State<App>,
        Body(request): Body<GoogleRefresh>,
    ) -> Result<Json<GoogleAccessToken>> {
        Ok(Json(enabled(&app)?.refresh(&request).await?))
    }
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
