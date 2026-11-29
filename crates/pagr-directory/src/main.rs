//! Run the friend-code directory.
//!
//!   PAGR_HOMESERVER   homeserver URL used to check tokens (e.g. http://synapse:8008)
//!   PAGR_DIRECTORY_DB SQLite file (default: directory.db)
//!   PAGR_DIRECTORY_ADDR listen address (default: 0.0.0.0:8090)

use anyhow::Context;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let homeserver = std::env::var("PAGR_HOMESERVER").context("set PAGR_HOMESERVER")?;
    let db = std::env::var("PAGR_DIRECTORY_DB").unwrap_or_else(|_| "directory.db".to_owned());
    let addr = std::env::var("PAGR_DIRECTORY_ADDR").unwrap_or_else(|_| "0.0.0.0:8090".to_owned());

    let store = pagr_directory::store::Store::open(&db)?;
    let app = pagr_directory::router(store, pagr_directory::HomeserverAuth::new(&homeserver));
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("pagr-directory on {addr}, checking tokens with {homeserver}");
    axum::serve(listener, app).await?;
    Ok(())
}
