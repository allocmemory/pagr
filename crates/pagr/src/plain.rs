//! `pagr --plain`: a line-mode client. Temporary; replaced by the full UI in M2.

use anyhow::{Result, anyhow};
use pagr_core::matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use pagr_core::model::{Entry, Membership, RoomKind, RoomSummary};
use pagr_core::{Accounts, Cmd, Engine, Event};
use std::collections::HashSet;
use tokio::io::{AsyncBufReadExt, BufReader};

const HELP: &str = "\
  text            send to the open room
  /rooms          list rooms (numbered)
  /open N         open room N
  /older          load older messages
  /reply N text   reply to message N (numbers shown in brackets)
  /react N emoji  toggle a reaction
  /delete N       delete message N
  /requests       list invites; /accept N, /decline N
  /space NAME     create a space
  /channel NAME [SPACE#]   create an encrypted channel
  /invite @user:server      invite to the open room
  /dm @user:server          start a direct message
  /join #alias:server       join a room
  /leave          leave the open room
  /recovery       create a recovery key (first device)
  /recover KEY    enter your recovery key on this device
  /quit";

pub async fn run(accounts: &Accounts, profile: &str, server: &str) -> Result<()> {
    let client = match accounts.restore(profile).await? {
        Some(c) => c,
        None => {
            let (client, login) = accounts.start_device_login(profile, server).await?;
            let code = login.code();
            println!("To log in, open:");
            println!(
                "  {}",
                code.verification_uri_complete
                    .as_ref()
                    .unwrap_or(&code.verification_uri)
            );
            println!("and enter the code  {}", code.user_code);
            println!("Waiting for approval…");
            accounts
                .finish_device_login(profile, &client, login)
                .await?;
            client
        }
    };

    let mut engine = Engine::start(client);
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let mut ui = Plain::default();
    println!("connecting… (/help for commands)");

    loop {
        tokio::select! {
            line = stdin.next_line() => {
                let Some(line) = line? else { break };
                match ui.command(line.trim()) {
                    Ok(Some(Action::Quit)) => break,
                    Ok(Some(Action::Send(cmd))) => engine.cmds.send(cmd)?,
                    Ok(None) => {}
                    Err(e) => println!("! {e}"),
                }
            }
            ev = engine.events.recv() => {
                let Some(ev) = ev else { break };
                ui.event(ev);
            }
        }
    }
    Ok(())
}

enum Action {
    Send(Cmd),
    Quit,
}

#[derive(Default)]
struct Plain {
    rooms: Vec<RoomSummary>,
    open: Option<OwnedRoomId>,
    /// Message ids already printed for the open room.
    printed: HashSet<String>,
    /// Numbered messages of the open room, for /reply etc.
    numbered: Vec<pagr_core::ItemId>,
}

impl Plain {
    fn joined(&self) -> Vec<&RoomSummary> {
        self.rooms
            .iter()
            .filter(|r| r.membership == Membership::Joined)
            .collect()
    }

    fn invites(&self) -> Vec<&RoomSummary> {
        self.rooms
            .iter()
            .filter(|r| r.membership == Membership::Invited)
            .collect()
    }

    fn nth<'a>(list: &[&'a RoomSummary], arg: &str) -> Result<&'a RoomSummary> {
        let n: usize = arg
            .trim()
            .parse()
            .map_err(|_| anyhow!("expected a number"))?;
        list.get(n.wrapping_sub(1))
            .copied()
            .ok_or_else(|| anyhow!("no room {n}"))
    }

    fn message(&self, arg: &str) -> Result<pagr_core::ItemId> {
        let n: usize = arg
            .trim()
            .parse()
            .map_err(|_| anyhow!("expected a message number"))?;
        self.numbered
            .get(n.wrapping_sub(1))
            .cloned()
            .ok_or_else(|| anyhow!("no message {n}"))
    }

    fn command(&mut self, line: &str) -> Result<Option<Action>> {
        if line.is_empty() {
            return Ok(None);
        }
        if !line.starts_with('/') {
            if self.open.is_none() {
                return Err(anyhow!("open a room first: /rooms, then /open N"));
            }
            return Ok(Some(Action::Send(Cmd::Send {
                body: line.to_owned(),
            })));
        }
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let send = |c| Ok(Some(Action::Send(c)));
        match cmd {
            "/help" => {
                println!("{HELP}");
                Ok(None)
            }
            "/quit" | "/q" => Ok(Some(Action::Quit)),
            "/rooms" => {
                for (i, r) in self.joined().iter().enumerate() {
                    let kind = match r.kind {
                        RoomKind::Space => "space",
                        RoomKind::Channel => "channel",
                        RoomKind::Direct => "dm",
                    };
                    let unread = if r.unread > 0 {
                        format!("  ({} new)", r.unread)
                    } else {
                        String::new()
                    };
                    println!("  {:>2}  {:<7} {}{unread}", i + 1, kind, r.name);
                }
                Ok(None)
            }
            "/requests" => {
                for (i, r) in self.invites().iter().enumerate() {
                    println!(
                        "  {:>2}  {}  from {}",
                        i + 1,
                        r.name,
                        r.inviter.as_deref().unwrap_or("?")
                    );
                }
                Ok(None)
            }
            "/open" => {
                let room = Self::nth(&self.joined(), rest)?.id.clone();
                println!(
                    "── {} ──",
                    self.joined()
                        .iter()
                        .find(|r| r.id == room)
                        .map(|r| r.name.as_str())
                        .unwrap_or("")
                );
                self.open = Some(room.clone());
                self.printed.clear();
                self.numbered.clear();
                send(Cmd::Open(room))
            }
            "/older" => send(Cmd::LoadOlder),
            "/reply" => {
                let (n, body) = rest
                    .split_once(' ')
                    .ok_or_else(|| anyhow!("/reply N text"))?;
                send(Cmd::Reply {
                    to: self.message(n)?,
                    body: body.to_owned(),
                })
            }
            "/react" => {
                let (n, key) = rest
                    .split_once(' ')
                    .ok_or_else(|| anyhow!("/react N emoji"))?;
                send(Cmd::React {
                    item: self.message(n)?,
                    key: key.trim().to_owned(),
                })
            }
            "/delete" => send(Cmd::Delete {
                item: self.message(rest)?,
            }),
            "/accept" => send(Cmd::Accept {
                room: Self::nth(&self.invites(), rest)?.id.clone(),
            }),
            "/decline" => send(Cmd::Decline {
                room: Self::nth(&self.invites(), rest)?.id.clone(),
            }),
            "/space" => send(Cmd::CreateSpace {
                name: rest.to_owned(),
            }),
            "/channel" => {
                let (name, space) = match rest.rsplit_once(' ') {
                    Some((name, n)) if n.parse::<usize>().is_ok() => (
                        name.to_owned(),
                        Some(Self::nth(&self.joined(), n)?.id.clone()),
                    ),
                    _ => (rest.to_owned(), None),
                };
                send(Cmd::CreateChannel { name, space })
            }
            "/invite" => {
                let room = self
                    .open
                    .clone()
                    .ok_or_else(|| anyhow!("open a room first"))?;
                send(Cmd::Invite {
                    room,
                    user: parse_user(rest)?,
                })
            }
            "/dm" => send(Cmd::StartDm {
                user: parse_user(rest)?,
            }),
            "/join" => send(Cmd::Join {
                target: rest.to_owned(),
            }),
            "/leave" => {
                let room = self.open.take().ok_or_else(|| anyhow!("no room open"))?;
                send(Cmd::Leave { room })
            }
            "/recovery" => send(Cmd::EnableRecovery),
            "/recover" => send(Cmd::Recover {
                key: rest.to_owned(),
            }),
            other => Err(anyhow!("unknown command {other}; /help")),
        }
    }

    fn event(&mut self, ev: Event) {
        match ev {
            Event::Ready { user_id } => println!("logged in as {user_id}"),
            Event::Rooms(rooms) => {
                let new_invites = rooms
                    .iter()
                    .filter(|r| r.membership == Membership::Invited)
                    .filter(|r| {
                        !self
                            .rooms
                            .iter()
                            .any(|o| o.id == r.id && o.membership == Membership::Invited)
                    })
                    .count();
                if new_invites > 0 {
                    println!("* {new_invites} new request(s): /requests");
                }
                self.rooms = rooms;
            }
            Event::Timeline { room, entries, .. } => {
                if self.open.as_ref() != Some(&room) {
                    return;
                }
                self.numbered.clear();
                for entry in &entries {
                    let Entry::Message(m) = entry else { continue };
                    self.numbered.push(m.id.clone());
                    let n = self.numbered.len();
                    // Keyed by position, not id: a sent message changes id when the server confirms it.
                    let key = format!(
                        "{n}|{}|{:?}|{:?}|{}",
                        m.sender, m.body, m.reactions, m.edited
                    );
                    if !self.printed.insert(key) {
                        continue;
                    }
                    let reply = m
                        .reply_to
                        .as_ref()
                        .map(|r| format!(" ↳ {}: {}", r.sender, r.body))
                        .unwrap_or_default();
                    let reactions: String = m
                        .reactions
                        .iter()
                        .map(|r| format!(" {}{}", r.key, r.count))
                        .collect();
                    let edited = if m.edited { " (edited)" } else { "" };
                    println!(
                        "[{n}] {}: {}{edited}{reply}{reactions}",
                        m.sender_name,
                        m.body.preview()
                    );
                }
            }
            Event::Recovery(state) => println!("* encryption recovery: {state:?}"),
            Event::RecoveryKey(key) => {
                println!("* Your recovery key. Save it somewhere safe; it's the only way to read");
                println!("  old messages on a new device:\n\n    {key}\n");
            }
            Event::Recovered => println!("* recovery key accepted"),
            Event::Avatar { .. } | Event::Profile(_) | Event::FriendRequests(_) => {}
            Event::FriendCode(c) if c.is_empty() => println!("* this server has no friend codes"),
            Event::FriendCode(c) => println!("* your friend code: {c}"),
            Event::FriendRequestSent => println!("* request sent"),
            Event::Members(m) => {
                for member in m.members {
                    let role = member.role.map(|r| format!("  {r}")).unwrap_or_default();
                    println!("  {}  {}{role}", member.name, member.user_id);
                }
            }
            Event::SessionEnded => {
                println!("! your session ended; run pagr --logout, then log in again")
            }
            Event::Created(id) => println!("* ready: {id} (see /rooms)"),
            Event::SyncError(e) => println!("! sync: {e}"),
            Event::Error(e) => println!("! {e}"),
        }
    }
}

fn parse_user(s: &str) -> Result<OwnedUserId> {
    OwnedUserId::try_from(s.trim()).map_err(|_| anyhow!("expected a user like @name:server"))
}
