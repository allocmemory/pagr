//! The terminal loop: draws `App`, feeds it keys, mouse and engine events, and
//! carries out its effects (login, open a link, log out).

use crate::app::{App, Effect, Msg};
use crate::ui;
use crate::ui::theme::Theme;
use anyhow::Result;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture, Event as TermEvent, EventStream};
use crossterm::execute;
use futures_util::StreamExt;
use pagr_core::matrix_sdk::Client;
use pagr_core::{Accounts, Engine};
use ratatui::DefaultTerminal;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

enum LoginUpdate {
    Code { url: String, code: String },
    Done(Client),
    Failed(String),
}

pub async fn run(accounts: Accounts, profile: String, theme: Theme) -> Result<()> {
    let restored = accounts.restore(&profile).await?;
    let mut app = App::new(theme, restored.is_some());
    app.utc_offset_min = chrono::Local::now().offset().local_minus_utc() / 60;
    let mut engine = restored.map(Engine::start);

    let mut terminal = ratatui::init();
    // Ask the terminal which image protocol it speaks (kitty, iTerm2, sixel);
    // fall back to half-blocks. PAGR_IMAGES=halfblocks skips the query: a
    // terminal that never answers it leaves a reader that eats the first key.
    let force_halfblocks = std::env::var("PAGR_IMAGES").is_ok_and(|v| v == "halfblocks");
    if !force_halfblocks && let Ok(picker) = ratatui_image::picker::Picker::from_query_stdio() {
        app.avatars.borrow_mut().picker = picker;
    }
    execute!(std::io::stdout(), EnableMouseCapture)?;
    let result = event_loop(&mut terminal, &mut app, &mut engine, &accounts, &profile).await;
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

async fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    engine: &mut Option<Engine>,
    accounts: &Accounts,
    profile: &str,
) -> Result<()> {
    let mut input = EventStream::new();
    let (login_tx, mut login_rx) = mpsc::unbounded_channel::<LoginUpdate>();
    let mut login: Option<JoinHandle<()>> = None;

    loop {
        terminal.draw(|f| ui::render(app, f.buffer_mut()))?;

        let msg = tokio::select! {
            ev = input.next() => match ev {
                Some(Ok(TermEvent::Key(k))) => Msg::Key(k),
                Some(Ok(TermEvent::Mouse(m))) => Msg::Mouse(m),
                Some(Ok(_)) => continue, // resize and friends: just redraw
                Some(Err(e)) => return Err(e.into()),
                None => return Ok(()),
            },
            Some(ev) = async {
                match engine.as_mut() {
                    Some(e) => e.events.recv().await,
                    None => std::future::pending().await,
                }
            } => Msg::Core(ev),
            Some(update) = login_rx.recv() => match update {
                LoginUpdate::Code { url, code } => {
                    open_url(&url);
                    Msg::LoginCode { url, code }
                }
                LoginUpdate::Done(client) => {
                    login = None;
                    *engine = Some(Engine::start(client));
                    Msg::LoggedIn
                }
                LoginUpdate::Failed(e) => {
                    login = None;
                    Msg::LoginFailed(e)
                }
            },
        };

        for effect in app.update(msg) {
            match effect {
                Effect::Core(cmd) => {
                    if let Some(e) = engine.as_ref() {
                        let _ = e.cmds.send(cmd);
                    }
                }
                Effect::StartLogin { server } => {
                    if let Some(h) = login.take() {
                        h.abort();
                    }
                    let tx = login_tx.clone();
                    let accounts = accounts.clone();
                    let profile = profile.to_owned();
                    login = Some(tokio::spawn(async move {
                        let result = async {
                            let (client, dl) =
                                accounts.start_device_login(&profile, &server).await?;
                            let code = dl.code();
                            let url = code
                                .verification_uri_complete
                                .clone()
                                .unwrap_or_else(|| code.verification_uri.clone());
                            let _ = tx.send(LoginUpdate::Code {
                                url: url.to_string(),
                                code: code.user_code.clone(),
                            });
                            accounts.finish_device_login(&profile, &client, dl).await?;
                            anyhow::Ok(client)
                        }
                        .await;
                        let _ = tx.send(match result {
                            Ok(c) => LoginUpdate::Done(c),
                            Err(e) => LoginUpdate::Failed(format!("{e:#}")),
                        });
                    }));
                }
                Effect::CancelLogin => {
                    if let Some(h) = login.take() {
                        h.abort();
                    }
                }
                Effect::OpenUrl(url) => open_url(&url),
                Effect::Logout { reason } => {
                    drop(engine.take());
                    // Server-side logout fails for a dead session; local wipe still happens.
                    if let Ok(Some(client)) = accounts.restore(profile).await {
                        let _ = accounts.logout(profile, &client).await;
                    }
                    *app = App::logged_out(app.theme, reason);
                }
                Effect::Quit => return Ok(()),
            }
        }
    }
}

/// Open a link in the browser, unless we're over SSH (the user can't see it).
fn open_url(url: &str) {
    if std::env::var_os("SSH_CONNECTION").is_some() {
        return;
    }
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(cmd)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
