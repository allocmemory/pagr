//! pagr: chat in the terminal.
//!
//! M1 ships only `pagr --plain`, a line-mode client for exercising the core by
//! hand. The full-screen interface lands in M2.

mod plain;

use anyhow::Result;
use pagr_core::Accounts;
use pagr_core::secrets::platform_store;
use std::sync::Arc;

const USAGE: &str = "\
usage: pagr --plain [--server <server>] [--profile <name>]
       pagr --logout [--profile <name>]

  --server   Matrix server for a new login (default: matrix.org)
  --profile  keep several accounts apart (default: default)";

#[derive(Default)]
struct Args {
    plain: bool,
    logout: bool,
    server: Option<String>,
    profile: Option<String>,
}

fn parse() -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--plain" => args.plain = true,
            "--logout" => args.logout = true,
            "--server" => args.server = Some(it.next().ok_or("--server needs a value")?),
            "--profile" => args.profile = Some(it.next().ok_or("--profile needs a value")?),
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(args)
}

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::var_os("PAGR_LOG").is_some() {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_env("PAGR_LOG"))
            .with_writer(std::io::stderr)
            .init();
    }

    let args = match parse() {
        Ok(a) => a,
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("{msg}\n");
            }
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };

    // Overrides for tests and CI: keep secrets and data out of the real Keychain and home.
    let secrets: Arc<dyn pagr_core::secrets::SecretStore> =
        match std::env::var_os("PAGR_SECRETS_FILE") {
            Some(path) => Arc::new(pagr_core::secrets::FileStore::new(path.into())),
            None => Arc::from(platform_store()?),
        };
    let root = match std::env::var_os("PAGR_DATA_DIR") {
        Some(dir) => dir.into(),
        None => Accounts::default_root()?,
    };
    let accounts = Accounts::new(secrets, root);
    let profile = args.profile.as_deref().unwrap_or("default");

    if args.logout {
        match accounts.restore(profile).await? {
            Some(client) => {
                accounts.logout(profile, &client).await?;
                println!("logged out");
            }
            None => println!("not logged in"),
        }
        return Ok(());
    }

    if !args.plain {
        eprintln!("The full pagr interface arrives in the next milestone. For now: pagr --plain");
        std::process::exit(2);
    }

    let server = args.server.as_deref().unwrap_or("matrix.org");
    plain::run(&accounts, profile, server).await
}
