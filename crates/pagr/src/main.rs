//! pagr: chat in the terminal.

mod app;
mod avatars;
mod plain;
mod runtime;
mod server_init;
mod ui;

use anyhow::Result;
use pagr_core::Accounts;
use pagr_core::secrets::platform_store;
use std::sync::Arc;

const USAGE: &str = "\
usage: pagr [--dark | --light] [--profile <name>]
       pagr --plain [--server <server>] [--profile <name>]
       pagr --logout [--profile <name>]
       pagr server init          set up your own pagr server

  --dark, --light  color theme (default: light, or PAGR_THEME)
  --plain          line-mode client, no full screen
  --server         Matrix server for a new --plain login (default: matrix.org)
  --profile        keep several accounts apart (default: default)";

#[derive(Default)]
struct Args {
    plain: bool,
    logout: bool,
    dark: Option<bool>,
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
            "--dark" => args.dark = Some(true),
            "--light" => args.dark = Some(false),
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

    // `pagr server init …` sets up a server; it needs no account.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.first().map(String::as_str) == Some("server") {
        return match raw.get(1).map(String::as_str) {
            Some("init") => server_init::run(&raw[2..]),
            _ => {
                eprintln!("{}", server_init::USAGE);
                std::process::exit(2);
            }
        };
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
        let dark = args
            .dark
            .unwrap_or_else(|| std::env::var("PAGR_THEME").is_ok_and(|v| v == "dark"));
        let theme = if dark {
            ui::theme::Theme::dark()
        } else {
            ui::theme::Theme::light()
        };
        return runtime::run(accounts, profile.to_owned(), theme).await;
    }

    let server = args.server.as_deref().unwrap_or("matrix.org");
    plain::run(&accounts, profile, server).await
}
