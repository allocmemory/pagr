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
async fn profile_photo_and_server_roles() -> Result<()> {
    let Some(hs) = server() else {
        eprintln!("PAGR_DEV_SERVER not set; skipping");
        return Ok(());
    };
    let alice_name = register("ana")?;
    let bob_name = register("ben")?;
    let alice = accounts("ana")
        .login_password("ana", &hs, &alice_name, PASSWORD)
        .await?;
    let bob = accounts("ben")
        .login_password("ben", &hs, &bob_name, PASSWORD)
        .await?;
    let bob_id = bob.user_id().unwrap().to_owned();
    let mut a = Engine::start(alice.clone());
    let mut b = Engine::start(bob);
    wait_for(&mut a, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;
    wait_for(&mut b, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;

    // Name and photo: the upload is re-encoded, and comes back as an avatar.
    let png = std::env::temp_dir().join(format!("pagr-it-photo-{}.png", std::process::id()));
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        900,
        600,
        image::Rgb([10, 120, 200]),
    ))
    .save(&png)?;
    a.cmds.send(Cmd::SetName { name: "Ana".into() })?;
    a.cmds.send(Cmd::SetPhoto { path: png.clone() })?;
    let mxc = wait_for(&mut a, |e| match e {
        Event::Profile(p) if p.name.as_deref() == Some("Ana") => p.avatar.clone(),
        _ => None,
    })
    .await?;
    a.cmds.send(Cmd::FetchAvatar { mxc: mxc.clone() })?;
    let bytes = wait_for(&mut a, |e| match e {
        Event::Avatar { mxc: m, bytes } if *m == mxc => Some(bytes.clone()),
        _ => None,
    })
    .await?;
    let thumb = image::load_from_memory(&bytes)?;
    assert!(thumb.width() <= 512 && thumb.height() <= 512);

    // A server with a channel; Bob joins the channel.
    a.cmds.send(Cmd::CreateSpace {
        name: "friends".into(),
    })?;
    let space = wait_for(&mut a, |e| match e {
        Event::Created(id) => Some(id.clone()),
        _ => None,
    })
    .await?;
    a.cmds.send(Cmd::CreateChannel {
        name: "general".into(),
        space: Some(space.clone()),
    })?;
    let channel = wait_for(&mut a, |e| match e {
        Event::Created(id) if *id != space => Some(id.clone()),
        _ => None,
    })
    .await?;
    a.cmds.send(Cmd::Invite {
        room: channel.clone(),
        user: bob_id.clone(),
    })?;
    wait_for(&mut b, |e| match e {
        Event::Rooms(rooms) => rooms
            .iter()
            .any(|r| r.id == channel && r.membership == Membership::Invited)
            .then_some(()),
        _ => None,
    })
    .await?;
    b.cmds.send(Cmd::Accept {
        room: channel.clone(),
    })?;

    // Alice gives Bob a role in the server; the channel's members show it.
    a.cmds.send(Cmd::SetRole {
        source: space.clone(),
        user: bob_id.clone(),
        role: "Webmaster".into(),
    })?;
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        a.cmds.send(Cmd::Members {
            room: channel.clone(),
        })?;
        let m = wait_for(&mut a, |e| match e {
            Event::Members(m) => Some(m.clone()),
            _ => None,
        })
        .await?;
        let bob_role = m
            .members
            .iter()
            .find(|x| x.user_id == bob_id)
            .and_then(|x| x.role.clone());
        if bob_role.as_deref() == Some("Webmaster") {
            assert_eq!(m.space.as_ref().map(|s| &s.0), Some(&space));
            assert!(m.can_set_roles);
            break;
        }
        if std::time::Instant::now() > deadline {
            bail!("bob's role never showed up: {:?}", m.members);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    std::fs::remove_file(png).ok();
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn friend_codes_end_in_a_dm() -> Result<()> {
    let Some(hs) = server() else {
        eprintln!("PAGR_DEV_SERVER not set; skipping");
        return Ok(());
    };
    // The directory, in-process, checking real tokens against the dev homeserver.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let app = pagr_directory::router(
        pagr_directory::store::Store::memory()?,
        pagr_directory::HomeserverAuth::new(&hs),
    );
    tokio::spawn(async move { axum_serve(listener, app).await });
    // SAFETY: only this test reads PAGR_DIRECTORY.
    unsafe { std::env::set_var("PAGR_DIRECTORY", format!("http://{addr}")) };

    let ana_name = register("fana")?;
    let ben_name = register("fben")?;
    let ana = accounts("fana")
        .login_password("fana", &hs, &ana_name, PASSWORD)
        .await?;
    let ben = accounts("fben")
        .login_password("fben", &hs, &ben_name, PASSWORD)
        .await?;
    let ben_id = ben.user_id().unwrap().to_owned();
    let mut a = Engine::start(ana);
    let mut b = Engine::start(ben);
    wait_for(&mut a, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;
    wait_for(&mut b, |e| matches!(e, Event::Ready { .. }).then_some(())).await?;

    b.cmds.send(Cmd::FriendCode)?;
    let code = wait_for(&mut b, |e| match e {
        Event::FriendCode(c) => Some(c.clone()),
        _ => None,
    })
    .await?;
    assert_eq!(code.len(), 7);

    // A wrong code and the right one look the same to Ana.
    a.cmds.send(Cmd::AddFriend {
        code: "1000000".into(),
    })?;
    wait_for(&mut a, |e| {
        matches!(e, Event::FriendRequestSent).then_some(())
    })
    .await?;
    a.cmds.send(Cmd::AddFriend {
        code: format!("{} {}", &code[..3], &code[3..]),
    })?;
    wait_for(&mut a, |e| {
        matches!(e, Event::FriendRequestSent).then_some(())
    })
    .await?;

    b.cmds.send(Cmd::FriendRequests)?;
    let req = wait_for(&mut b, |e| match e {
        Event::FriendRequests(r) if !r.is_empty() => Some(r[0].clone()),
        _ => None,
    })
    .await?;
    assert!(req.from.starts_with(&format!("@{ana_name}:")));

    b.cmds.send(Cmd::AnswerFriend {
        id: req.id,
        answer: pagr_core::directory::Answer::Accept,
    })?;
    let dm = wait_for(&mut b, |e| match e {
        Event::Created(id) => Some(id.clone()),
        _ => None,
    })
    .await?;

    // Ana gets the DM invite from Ben, and only now learns who it is.
    let inviter = wait_for(&mut a, |e| match e {
        Event::Rooms(rooms) => rooms
            .iter()
            .find(|r| r.id == dm && r.membership == Membership::Invited)
            .map(|r| r.inviter.clone()),
        _ => None,
    })
    .await?;
    assert!(inviter.is_some(), "invite has no inviter");
    let _ = ben_id;
    Ok(())
}

async fn axum_serve(listener: tokio::net::TcpListener, app: axum::Router) {
    let _ = axum::serve(listener, app).await;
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
