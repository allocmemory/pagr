//! OAuth 2.0 device authorization grant (RFC 8628) against MAS.
//!
//! matrix-sdk 0.20 keeps its device grant private, so we run the grant here
//! and hand the result to `oauth().restore_session`. The flow works with no
//! browser on this machine: the user opens the URL anywhere and types the code.

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::{
    Client, SessionMeta, SessionTokens,
    authentication::oauth::{
        ClientId, OAuthSession, UserSession,
        registration::{ApplicationType, ClientMetadata, Localized, OAuthGrantType},
    },
    ruma::{DeviceId, OwnedDeviceId, OwnedUserId, serde::Raw},
};
use serde::Deserialize;
use std::time::{Duration, Instant};
use url::Url;

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const SCOPE_API: &str = "urn:matrix:client:api:*";
const SCOPE_DEVICE_PREFIX: &str = "urn:matrix:client:device:";

/// What the user needs to see to approve the login.
#[derive(Debug, Clone)]
pub struct DeviceCode {
    /// Short code to type, e.g. `4F7K-QX2M`.
    pub user_code: String,
    /// Page to open.
    pub verification_uri: Url,
    /// Page with the code already filled in, if the server offers one.
    pub verification_uri_complete: Option<Url>,
    pub expires_at: Instant,
}

/// A started device login. Show `code()`, then await `finish()`.
pub struct DeviceLogin {
    http: reqwest::Client,
    homeserver: Url,
    token_endpoint: Url,
    client_id: ClientId,
    device_code: String,
    interval: Duration,
    code: DeviceCode,
}

#[derive(Deserialize)]
struct DeviceAuthResponse {
    device_code: String,
    user_code: String,
    verification_uri: Url,
    verification_uri_complete: Option<Url>,
    expires_in: u64,
    #[serde(default = "default_interval")]
    interval: u64,
}

fn default_interval() -> u64 {
    5
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct TokenError {
    error: String,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct WhoAmI {
    user_id: OwnedUserId,
    device_id: Option<OwnedDeviceId>,
}

/// The metadata pagr registers itself with on each server.
pub fn client_metadata() -> Result<Raw<ClientMetadata>> {
    let mut metadata = ClientMetadata::new(
        ApplicationType::Native,
        vec![OAuthGrantType::DeviceCode],
        Localized::new(Url::parse("https://pagr.chat/")?, []),
    );
    metadata.client_name = Some(Localized::new("pagr".to_owned(), []));
    Ok(Raw::new(&metadata)?)
}

impl DeviceLogin {
    /// Register pagr with the server's account service and ask for a code.
    pub async fn start(client: &Client) -> Result<Self> {
        // `register_client` stores the client ID inside whatever client runs it,
        // and the SDK refuses to set auth data twice, so `restore_session` on the
        // real client would panic. Register through a throwaway client instead.
        let registrar = Client::builder()
            .homeserver_url(client.homeserver())
            .build()
            .await
            .context("connecting to the account service")?;
        let oauth = registrar.oauth();
        let server = oauth
            .server_metadata()
            .await
            .context("this server doesn't offer OAuth login")?;
        let device_endpoint = server
            .device_authorization_endpoint
            .clone()
            .ok_or_else(|| anyhow!("this server doesn't support device login"))?;

        let registration = oauth
            .register_client(&client_metadata()?)
            .await
            .context("registering pagr with the account service")?;
        let client_id = registration.client_id;

        let device_id = DeviceId::new();
        let scope = format!("{SCOPE_API} {SCOPE_DEVICE_PREFIX}{device_id}");

        let http = reqwest::Client::builder()
            .user_agent(concat!("pagr/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let resp = http
            .post(device_endpoint)
            .form(&[("client_id", client_id.as_str()), ("scope", scope.as_str())])
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            bail!("device authorization failed ({status}): {body}");
        }
        let auth: DeviceAuthResponse = resp.json().await?;

        Ok(Self {
            http,
            homeserver: client.homeserver(),
            token_endpoint: server.token_endpoint.clone(),
            client_id,
            device_code: auth.device_code,
            interval: Duration::from_secs(auth.interval.max(1)),
            code: DeviceCode {
                user_code: auth.user_code,
                verification_uri: auth.verification_uri,
                verification_uri_complete: auth.verification_uri_complete,
                expires_at: Instant::now() + Duration::from_secs(auth.expires_in),
            },
        })
    }

    pub fn code(&self) -> &DeviceCode {
        &self.code
    }

    /// Wait for the user to approve, then log the client in.
    pub async fn finish(mut self, client: &Client) -> Result<OAuthSession> {
        let tokens = loop {
            if Instant::now() >= self.code.expires_at {
                bail!("the login code expired");
            }
            tokio::time::sleep(self.interval).await;

            let resp = self
                .http
                .post(self.token_endpoint.clone())
                .form(&[
                    ("grant_type", DEVICE_GRANT),
                    ("device_code", self.device_code.as_str()),
                    ("client_id", self.client_id.as_str()),
                ])
                .send()
                .await?;
            if resp.status().is_success() {
                break resp.json::<TokenResponse>().await?;
            }
            let err: TokenError = resp.json().await.context("unexpected token response")?;
            match err.error.as_str() {
                "authorization_pending" => {}
                "slow_down" => self.interval += Duration::from_secs(5),
                "access_denied" => bail!("the login was declined"),
                "expired_token" => bail!("the login code expired"),
                other => bail!(
                    "login failed: {other} {}",
                    err.error_description.unwrap_or_default()
                ),
            }
        };

        let whoami: WhoAmI = self
            .http
            .get(self.homeserver.join("_matrix/client/v3/account/whoami")?)
            .bearer_auth(&tokens.access_token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let device_id = whoami
            .device_id
            .ok_or_else(|| anyhow!("server returned no device id"))?;

        let session = OAuthSession {
            client_id: self.client_id,
            user: UserSession {
                meta: SessionMeta {
                    user_id: whoami.user_id,
                    device_id,
                },
                tokens: SessionTokens {
                    access_token: tokens.access_token,
                    refresh_token: tokens.refresh_token,
                },
            },
        };
        client
            .oauth()
            .restore_session(session.clone(), Default::default())
            .await?;
        Ok(session)
    }
}
