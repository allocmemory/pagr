//! pagr-directory: friend codes for one pagr server.
//!
//! Clients call it with their Matrix access token; the directory asks the
//! homeserver who that is. Routes live under `/_pagr/v1`, served next to the
//! homeserver by the reverse proxy.

pub mod store;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::{Add, Store};

/// Turns a bearer token into a Matrix user ID.
pub trait Auth: Send + Sync + 'static {
    fn user(&self, token: &str) -> impl std::future::Future<Output = Option<String>> + Send;
}

/// Asks the homeserver's whoami, caching answers for a few minutes.
pub struct HomeserverAuth {
    http: reqwest::Client,
    whoami: String,
    cache: Mutex<HashMap<String, (String, Instant)>>,
}

impl HomeserverAuth {
    pub fn new(homeserver: &str) -> Self {
        Self {
            http: reqwest::Client::new(),
            whoami: format!(
                "{}/_matrix/client/v3/account/whoami",
                homeserver.trim_end_matches('/')
            ),
            cache: Mutex::new(HashMap::new()),
        }
    }
}

impl Auth for HomeserverAuth {
    async fn user(&self, token: &str) -> Option<String> {
        const TTL: Duration = Duration::from_secs(300);
        if let Some((user, at)) = self.cache.lock().unwrap().get(token)
            && at.elapsed() < TTL
        {
            return Some(user.clone());
        }
        #[derive(Deserialize)]
        struct WhoAmI {
            user_id: String,
        }
        let resp = self
            .http
            .get(&self.whoami)
            .bearer_auth(token)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let who: WhoAmI = resp.json().await.ok()?;
        let mut cache = self.cache.lock().unwrap();
        cache.retain(|_, (_, at)| at.elapsed() < TTL);
        cache.insert(token.to_owned(), (who.user_id.clone(), Instant::now()));
        Some(who.user_id)
    }
}

struct App<A> {
    store: Store,
    auth: A,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

enum Error {
    Unauthorized,
    Limited,
    NotFound,
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Error::Internal(e)
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            Error::Unauthorized => (StatusCode::UNAUTHORIZED, "sign in again".to_owned()),
            Error::Limited => (
                StatusCode::TOO_MANY_REQUESTS,
                "too many tries; wait a while".to_owned(),
            ),
            Error::NotFound => (StatusCode::NOT_FOUND, "no such request".to_owned()),
            Error::Internal(e) => {
                tracing::error!("{e:#}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "something went wrong".to_owned(),
                )
            }
        };
        (status, Json(serde_json::json!({ "error": msg }))).into_response()
    }
}

async fn caller<A: Auth>(app: &App<A>, headers: &HeaderMap) -> Result<String, Error> {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(Error::Unauthorized)?;
    app.auth.user(token).await.ok_or(Error::Unauthorized)
}

async fn my_code<A: Auth>(
    State(app): State<Arc<App<A>>>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, Error> {
    let me = caller(&app, &h).await?;
    Ok(Json(
        serde_json::json!({ "code": app.store.code(&me, now())? }),
    ))
}

async fn roll<A: Auth>(
    State(app): State<Arc<App<A>>>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, Error> {
    let me = caller(&app, &h).await?;
    Ok(Json(
        serde_json::json!({ "code": app.store.roll(&me, now())? }),
    ))
}

#[derive(Deserialize)]
struct AddBody {
    code: String,
}

async fn add<A: Auth>(
    State(app): State<Arc<App<A>>>,
    h: HeaderMap,
    Json(body): Json<AddBody>,
) -> Result<StatusCode, Error> {
    let me = caller(&app, &h).await?;
    match app.store.add(&me, &body.code, now())? {
        // Same answer for real and unknown codes: nothing to learn by guessing.
        Add::Sent => Ok(StatusCode::ACCEPTED),
        Add::Limited => Err(Error::Limited),
    }
}

async fn incoming<A: Auth>(
    State(app): State<Arc<App<A>>>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, Error> {
    let me = caller(&app, &h).await?;
    Ok(Json(
        serde_json::json!({ "requests": app.store.incoming(&me, now())? }),
    ))
}

async fn answer<A: Auth>(
    State(app): State<Arc<App<A>>>,
    h: HeaderMap,
    Path((id, action)): Path<(i64, String)>,
) -> Result<Json<serde_json::Value>, Error> {
    let me = caller(&app, &h).await?;
    let from = app.store.take(&me, id)?.ok_or(Error::NotFound)?;
    match action.as_str() {
        "accept" | "decline" => {}
        "block" => app.store.block(&me, &from)?,
        _ => return Err(Error::NotFound),
    }
    // Only an accept tells the owner who to start a DM with; they knew already.
    Ok(Json(serde_json::json!({ "from": from })))
}

pub fn router<A: Auth>(store: Store, auth: A) -> Router {
    let app = Arc::new(App { store, auth });
    Router::new()
        .route("/_pagr/v1/code", get(my_code::<A>))
        .route("/_pagr/v1/code/roll", post(roll::<A>))
        .route("/_pagr/v1/requests", get(incoming::<A>).post(add::<A>))
        .route("/_pagr/v1/requests/{id}/{action}", post(answer::<A>))
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// Token "t-ana" is @ana, "t-ben" is @ben; anything else is rejected.
    struct FakeAuth;
    impl Auth for FakeAuth {
        async fn user(&self, token: &str) -> Option<String> {
            token.strip_prefix("t-").map(|n| format!("@{n}:pagr.test"))
        }
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        token: &str,
        body: Option<&str>,
    ) -> (StatusCode, serde_json::Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(
                body.map(|b| Body::from(b.to_owned()))
                    .unwrap_or_else(Body::empty),
            )
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn end_to_end_over_http() {
        let app = router(Store::memory().unwrap(), FakeAuth);
        let (s, v) = call(&app, "GET", "/_pagr/v1/code", "bad", None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{v}");

        let (_, v) = call(&app, "GET", "/_pagr/v1/code", "t-ben", None).await;
        let code = v["code"].as_str().unwrap().to_owned();

        let body = format!(r#"{{"code":"{code}"}}"#);
        let (s, _) = call(&app, "POST", "/_pagr/v1/requests", "t-ana", Some(&body)).await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let (s, _) = call(
            &app,
            "POST",
            "/_pagr/v1/requests",
            "t-ana",
            Some(r#"{"code":"1234567"}"#),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED, "unknown codes look identical");

        let (_, v) = call(&app, "GET", "/_pagr/v1/requests", "t-ben", None).await;
        let id = v["requests"][0]["id"].as_i64().unwrap();
        assert_eq!(v["requests"][0]["from"], "@ana:pagr.test");

        // Ana can't answer Ben's request.
        let (s, _) = call(
            &app,
            "POST",
            &format!("/_pagr/v1/requests/{id}/accept"),
            "t-ana",
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, v) = call(
            &app,
            "POST",
            &format!("/_pagr/v1/requests/{id}/accept"),
            "t-ben",
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["from"], "@ana:pagr.test");
    }
}
