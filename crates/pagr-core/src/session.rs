//! Accounts on disk: building the client, logging in, restoring, logging out.
//!
//! Each profile has its own encrypted SQLite store. The store passphrase and
//! the session tokens live in the platform secret store, never on disk in the
//! clear.

use crate::device_flow::DeviceLogin;
use crate::secrets::SecretStore;
use anyhow::{Context, Result, anyhow};
use matrix_sdk::{
    AuthSession, Client, SessionChange,
    authentication::{matrix::MatrixSession, oauth::OAuthSession},
    encryption::{BackupDownloadStrategy, EncryptionSettings},
};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use url::Url;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StoredAuth {
    OAuth { session: OAuthSession },
    Password { session: MatrixSession },
}

#[derive(Serialize, Deserialize)]
struct Stored {
    homeserver: Url,
    auth: StoredAuth,
}

/// Every account pagr knows about on this machine.
#[derive(Clone)]
pub struct Accounts {
    secrets: Arc<dyn SecretStore>,
    root: PathBuf,
}

impl Accounts {
    pub fn new(secrets: Arc<dyn SecretStore>, root: PathBuf) -> Self {
        Self { secrets, root }
    }

    /// `~/Library/Application Support/pagr` on macOS, `~/.local/share/pagr` on Linux.
    pub fn default_root() -> Result<PathBuf> {
        Ok(dirs::data_dir().context("no data directory")?.join("pagr"))
    }

    fn store_dir(&self, profile: &str) -> PathBuf {
        self.root.join("profiles").join(profile).join("store")
    }

    fn session_key(profile: &str) -> String {
        format!("{profile}/session")
    }

    fn passphrase_key(profile: &str) -> String {
        format!("{profile}/store-passphrase")
    }

    fn passphrase(&self, profile: &str) -> Result<String> {
        let key = Self::passphrase_key(profile);
        if let Some(p) = self.secrets.get(&key)? {
            return Ok(p);
        }
        let bytes: [u8; 32] = rand::rng().random();
        let p: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        self.secrets.set(&key, &p)?;
        Ok(p)
    }

    async fn build(&self, profile: &str, homeserver: &str) -> Result<Client> {
        let dir = self.store_dir(profile);
        std::fs::create_dir_all(&dir)?;
        let passphrase = self.passphrase(profile)?;
        Client::builder()
            .server_name_or_homeserver_url(homeserver)
            .sqlite_store(&dir, Some(&passphrase))
            .handle_refresh_tokens()
            // The SDK's default never pulls keys from the backup, so a new device
            // could never read old messages. Fetch a key whenever one is missing.
            .with_encryption_settings(EncryptionSettings {
                auto_enable_cross_signing: true,
                backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
                auto_enable_backups: true,
            })
            .build()
            .await
            .with_context(|| format!("connecting to {homeserver}"))
    }

    /// Start from an empty store: a new login is a new device.
    async fn fresh(&self, profile: &str, homeserver: &str) -> Result<Client> {
        let dir = self.store_dir(profile);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        self.secrets.delete(&Self::passphrase_key(profile))?;
        self.secrets.delete(&Self::session_key(profile))?;
        self.build(profile, homeserver).await
    }

    /// Log back in from the saved session, if there is one.
    pub async fn restore(&self, profile: &str) -> Result<Option<Client>> {
        let Some(raw) = self.secrets.get(&Self::session_key(profile))? else {
            return Ok(None);
        };
        let stored: Stored = serde_json::from_str(&raw).context("saved session is unreadable")?;
        let client = self.build(profile, stored.homeserver.as_str()).await?;
        match stored.auth {
            StoredAuth::OAuth { session } => {
                client
                    .oauth()
                    .restore_session(session, Default::default())
                    .await?
            }
            StoredAuth::Password { session } => {
                client
                    .matrix_auth()
                    .restore_session(session, Default::default())
                    .await?
            }
        }
        self.watch_tokens(profile, &client);
        Ok(Some(client))
    }

    /// Username + password through the server's compatibility login.
    /// Tests use this; people use the device flow.
    pub async fn login_password(
        &self,
        profile: &str,
        homeserver: &str,
        user: &str,
        password: &str,
    ) -> Result<Client> {
        let client = self.fresh(profile, homeserver).await?;
        client
            .matrix_auth()
            .login_username(user, password)
            .initial_device_display_name("pagr")
            .await
            .context("login failed")?;
        self.persist(profile, &client)?;
        self.watch_tokens(profile, &client);
        Ok(client)
    }

    /// Step one of the browser login: returns the code to show.
    pub async fn start_device_login(
        &self,
        profile: &str,
        homeserver: &str,
    ) -> Result<(Client, DeviceLogin)> {
        let client = self.fresh(profile, homeserver).await?;
        let login = DeviceLogin::start(&client).await?;
        Ok((client, login))
    }

    /// Step two: wait for approval, then save the session.
    pub async fn finish_device_login(
        &self,
        profile: &str,
        client: &Client,
        login: DeviceLogin,
    ) -> Result<()> {
        login.finish(client).await?;
        self.persist(profile, client)?;
        self.watch_tokens(profile, client);
        Ok(())
    }

    /// Save the client's current tokens.
    pub fn persist(&self, profile: &str, client: &Client) -> Result<()> {
        let auth = match client.session().ok_or_else(|| anyhow!("not logged in"))? {
            AuthSession::OAuth(session) => StoredAuth::OAuth { session: *session },
            AuthSession::Matrix(session) => StoredAuth::Password { session },
            _ => return Err(anyhow!("unsupported session type")),
        };
        let stored = Stored {
            homeserver: client.homeserver(),
            auth,
        };
        self.secrets.set(
            &Self::session_key(profile),
            &serde_json::to_string(&stored)?,
        )
    }

    /// Keep saved tokens current as the SDK refreshes them.
    fn watch_tokens(&self, profile: &str, client: &Client) {
        let mut changes = client.subscribe_to_session_changes();
        let accounts = self.clone();
        let profile = profile.to_owned();
        let client = client.clone();
        tokio::spawn(async move {
            while let Ok(change) = changes.recv().await {
                match change {
                    SessionChange::TokensRefreshed => {
                        if let Err(e) = accounts.persist(&profile, &client) {
                            tracing::error!("saving refreshed tokens: {e:#}");
                        }
                    }
                    SessionChange::UnknownToken(_) => {
                        tracing::warn!("server no longer accepts this session");
                    }
                }
            }
        });
    }

    /// Log out on the server and forget everything local for this profile.
    pub async fn logout(&self, profile: &str, client: &Client) -> Result<()> {
        if let Err(e) = client.logout().await {
            tracing::warn!("server logout failed, wiping locally anyway: {e:#}");
        }
        self.secrets.delete(&Self::session_key(profile))?;
        self.secrets.delete(&Self::passphrase_key(profile))?;
        let dir = self.store_dir(profile);
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}
