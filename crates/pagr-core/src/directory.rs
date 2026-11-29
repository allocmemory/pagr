//! Client for the server's friend-code directory (`/_pagr/v1`).

use anyhow::{Result, anyhow, bail};
use matrix_sdk::Client;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FriendRequest {
    pub id: i64,
    /// Matrix user ID of the person asking.
    pub from: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Decline,
    Block,
}

pub struct Directory {
    http: reqwest::Client,
    base: String,
}

impl Directory {
    /// The directory lives next to the homeserver, unless PAGR_DIRECTORY says otherwise.
    pub fn for_client(client: &Client) -> Self {
        let base = std::env::var("PAGR_DIRECTORY")
            .unwrap_or_else(|_| client.homeserver().to_string())
            .trim_end_matches('/')
            .to_owned();
        Self {
            http: reqwest::Client::new(),
            base,
        }
    }

    fn token(client: &Client) -> Result<String> {
        client
            .access_token()
            .ok_or_else(|| anyhow!("not logged in"))
    }

    async fn send(
        &self,
        client: &Client,
        req: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        let resp = req.bearer_auth(Self::token(client)?).send().await?;
        match resp.status().as_u16() {
            200..=299 => Ok(resp),
            404 if !resp
                .headers()
                .get("content-type")
                .is_some_and(|v| v.to_str().unwrap_or("").contains("json")) =>
            {
                bail!("this server doesn't offer friend codes")
            }
            429 => bail!("too many tries; wait a while and try again"),
            401 => bail!("sign in again to use friend codes"),
            s => {
                let body = resp.text().await.unwrap_or_default();
                bail!("friend codes failed ({s}): {body}")
            }
        }
    }

    pub async fn code(&self, client: &Client) -> Result<String> {
        #[derive(Deserialize)]
        struct R {
            code: String,
        }
        let r: R = self
            .send(
                client,
                self.http.get(format!("{}/_pagr/v1/code", self.base)),
            )
            .await?
            .json()
            .await?;
        Ok(r.code)
    }

    pub async fn roll(&self, client: &Client) -> Result<String> {
        #[derive(Deserialize)]
        struct R {
            code: String,
        }
        let r: R = self
            .send(
                client,
                self.http.post(format!("{}/_pagr/v1/code/roll", self.base)),
            )
            .await?
            .json()
            .await?;
        Ok(r.code)
    }

    /// Ask the owner of `code`. Succeeds the same way whether or not it exists.
    pub async fn add(&self, client: &Client, code: &str) -> Result<()> {
        let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() != 7 {
            bail!("a friend code is 7 digits");
        }
        let req = self
            .http
            .post(format!("{}/_pagr/v1/requests", self.base))
            .json(&serde_json::json!({ "code": digits }));
        self.send(client, req).await?;
        Ok(())
    }

    pub async fn incoming(&self, client: &Client) -> Result<Vec<FriendRequest>> {
        #[derive(Deserialize)]
        struct R {
            requests: Vec<FriendRequest>,
        }
        let r: R = self
            .send(
                client,
                self.http.get(format!("{}/_pagr/v1/requests", self.base)),
            )
            .await?
            .json()
            .await?;
        Ok(r.requests)
    }

    /// Answer a request; returns who sent it.
    pub async fn answer(&self, client: &Client, id: i64, answer: Answer) -> Result<String> {
        let action = match answer {
            Answer::Accept => "accept",
            Answer::Decline => "decline",
            Answer::Block => "block",
        };
        #[derive(Deserialize)]
        struct R {
            from: String,
        }
        let url = format!("{}/_pagr/v1/requests/{id}/{action}", self.base);
        let r: R = self.send(client, self.http.post(url)).await?.json().await?;
        Ok(r.from)
    }
}
