//! Integration tests against the local dev server (server/dev/up.sh).
//!
//! Skipped unless PAGR_DEV_SERVER is set, e.g.
//!   PAGR_DEV_SERVER=http://localhost:18008 cargo test -p pagr-core --test dev_server

use anyhow::{Context, Result, bail};
use pagr_core::model::{Body, Entry, Membership};
use pagr_core::secrets::MemoryStore;
use pagr_core::{Accounts, Cmd, Engine, Event};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

const PASSWORD: &str = "pagr-test-pass";
const WAIT: Duration = Duration::from_secs(60);

fn server() -> Option<String> {
    std::env::var("PAGR_DEV_SERVER").ok()
}

fn compose_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../server/dev/compose.yml")
}

/// A fresh user per test run, so state from earlier runs never leaks in.
fn register(prefix: &str) -> Result<String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let name = format!("{prefix}{}", nanos % 1_000_000_000);
    let status = Command::new("docker")
        .args(["compose", "-f"])
        .arg(compose_file())
        .args(["run", "--rm", "--no-deps", "mas", "manage", "register-user"])
        .args([
            "--config",
            "/config/config.yaml",
            "--yes",
            "--ignore-password-complexity",
        ])
        .args(["--password", PASSWORD, &name])
        .output()
        .context("running docker compose")?;
    if !status.status.success() {
        bail!(
            "register-user failed: {}",
            String::from_utf8_lossy(&status.stderr)
        );
    }
    Ok(name)
}

fn accounts(tag: &str) -> Accounts {
    let root = std::env::temp_dir().join(format!("pagr-it-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    Accounts::new(Arc::new(MemoryStore::default()), root)
}

/// Pull events until `pick` returns Some.
async fn wait_for<T>(engine: &mut Engine, mut pick: impl FnMut(&Event) -> Option<T>) -> Result<T> {
    timeout(WAIT, async {
        loop {
            let ev = engine.events.recv().await.context("engine stopped")?;
            if let Event::Error(e) = &ev {
                bail!("engine error: {e}");
            }
            if let Some(t) = pick(&ev) {
                return Ok(t);
            }
        }
    })
    .await
    .context("timed out")?
}

fn has_text(entries: &[Entry], text: &str) -> bool {
    entries
        .iter()
        .any(|e| matches!(e, Entry::Message(m) if m.body == Body::Text(text.to_owned())))
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_chat_and_history_recovery() -> Result<()> {
    let Some(hs) = server() else {
        eprintln!("PAGR_DEV_SERVER not set; skipping");
        return Ok(());
    };
    let alice_name = register("alice")?;
    let bob_name = register("bob")?;

    // Alice, first device: log in, set up recovery.
    let alice_acc = accounts("alice1");
    let alice = alice_acc
        .login_password("alice", &hs, &alice_name, PASSWORD)
        .await?;
    let mut a = Engine::start(alice.clone());
    wait_for(&mut a, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;
    a.cmds.send(Cmd::EnableRecovery)?;
    let key = wait_for(&mut a, |e| match e {
        Event::RecoveryKey(k) => Some(k.clone()),
        _ => None,
    })
    .await?;

    // Bob.
    let bob_acc = accounts("bob");
    let bob = bob_acc
        .login_password("bob", &hs, &bob_name, PASSWORD)
        .await?;
    let bob_id = bob.user_id().unwrap().to_owned();
    let mut b = Engine::start(bob.clone());
    wait_for(&mut b, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;

    // Alice makes an encrypted channel and invites Bob.
    a.cmds.send(Cmd::CreateChannel {
        name: "general".into(),
        space: None,
    })?;
    let room = wait_for(&mut a, |e| match e {
        Event::Created(id) => Some(id.clone()),
        _ => None,
    })
    .await?;
    a.cmds.send(Cmd::Invite {
        room: room.clone(),
        user: bob_id.clone(),
    })?;

    // Bob sees the invite in REQUESTS and accepts.
    wait_for(&mut b, |e| match e {
        Event::Rooms(rooms) => rooms
            .iter()
            .any(|r| r.id == room && r.membership == Membership::Invited && r.inviter.is_some())
            .then_some(()),
        _ => None,
    })
    .await?;
    b.cmds.send(Cmd::Accept { room: room.clone() })?;
    wait_for(&mut b, |e| match e {
        Event::Rooms(rooms) => rooms
            .iter()
            .any(|r| r.id == room && r.membership == Membership::Joined && r.encrypted)
            .then_some(()),
        _ => None,
    })
    .await?;

    // Alice waits until Bob is in, then sends.
    timeout(WAIT, async {
        loop {
            if let Some(r) = alice.get_room(&room)
                && let Ok(Some(m)) = r.get_member_no_sync(&bob_id).await
                && *m.membership()
                    == pagr_core::matrix_sdk::ruma::events::room::member::MembershipState::Join
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .context("bob never showed up as joined")?;
    a.cmds.send(Cmd::Open(room.clone()))?;
    a.cmds.send(Cmd::Send {
        body: "hello bob".into(),
    })?;

    // Bob decrypts it.
    b.cmds.send(Cmd::Open(room.clone()))?;
    wait_for(&mut b, |e| match e {
        Event::Timeline {
            room: r, entries, ..
        } if *r == room => has_text(entries, "hello bob").then_some(()),
        _ => None,
    })
    .await
    .context("bob never decrypted the message")?;

    // The room key reaches the server-side backup.
    timeout(WAIT, alice.encryption().backups().wait_for_steady_state())
        .await
        .context("backup never settled")??;

    // Alice, second device: recover with the key and read old history.
    let alice2_acc = accounts("alice2");
    let alice2 = alice2_acc
        .login_password("alice", &hs, &alice_name, PASSWORD)
        .await?;
    let mut a2 = Engine::start(alice2);
    wait_for(&mut a2, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;
    a2.cmds.send(Cmd::Recover { key })?;
    wait_for(&mut a2, |e| matches!(e, Event::Recovered).then_some(()))
        .await
        .context("recovery never completed")?;
    a2.cmds.send(Cmd::Open(room.clone()))?;
    wait_for(&mut a2, |e| match e {
        Event::Timeline {
            room: r, entries, ..
        } if *r == room => has_text(entries, "hello bob").then_some(()),
        _ => None,
    })
    .await
    .context("the new device never read old history")?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_session_ends_cleanly() -> Result<()> {
    let Some(hs) = server() else {
        eprintln!("PAGR_DEV_SERVER not set; skipping");
        return Ok(());
    };
    let name = register("gone")?;
    let acc = accounts("gone");
    let client = acc.login_password("gone", &hs, &name, PASSWORD).await?;
    let mut e = Engine::start(client);
    wait_for(&mut e, |ev| matches!(ev, Event::Ready { .. }).then_some(())).await?;

    let out = Command::new("docker")
        .args(["compose", "-f"])
        .arg(compose_file())
        .args(["run", "--rm", "--no-deps", "mas", "manage", "kill-sessions"])
        .args(["--config", "/config/config.yaml", &name])
        .output()?;
    if !out.status.success() {
        bail!(
            "kill-sessions failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Sync must stop and say so, not retry forever.
    timeout(WAIT, async {
        loop {
            match e.events.recv().await {
                Some(Event::SessionEnded) => return Ok(()),
                Some(_) => {}
                None => bail!("engine stopped without SessionEnded"),
            }
        }
    })
    .await
    .context("no SessionEnded after the server revoked the session")?
}

#[tokio::test(flavor = "multi_thread")]
async fn device_login_issues_a_code() -> Result<()> {
    let Some(hs) = server() else {
        eprintln!("PAGR_DEV_SERVER not set; skipping");
        return Ok(());
    };
    let acc = accounts("device");
    let (_client, login) = acc.start_device_login("dev", &hs).await?;
    let code = login.code();
    assert!(!code.user_code.is_empty());
    assert_eq!(code.verification_uri.host_str(), Some("localhost"));
    Ok(())
}
