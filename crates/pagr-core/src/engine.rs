//! The engine: owns the SDK, runs sync, and turns commands into Matrix calls.
//!
//! The UI holds a `Sender<Cmd>` and a `Receiver<Event>` and nothing else.

use crate::model::*;
use anyhow::{Context, Result, anyhow};
use eyeball_im::Vector;
use futures_util::StreamExt;
use matrix_sdk::room::edit::EditedContent;
use matrix_sdk::ruma::events::space::{
    child::SpaceChildEventContent, parent::SpaceParentEventContent,
};
use matrix_sdk::{
    Client, LoopCtrl, Room, RoomState,
    config::SyncSettings,
    encryption::recovery::RecoveryState,
    ruma::{
        OwnedRoomId, OwnedRoomOrAliasId, OwnedUserId, RoomId,
        api::client::{
            receipt::create_receipt::v3::ReceiptType,
            room::{
                Visibility,
                create_room::v3::{CreationContent, Request as CreateRoom, RoomPreset},
            },
        },
        events::{
            AnyMessageLikeEventContent, InitialStateEvent,
            room::{
                encryption::RoomEncryptionEventContent,
                message::{
                    MessageType, RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
                },
            },
        },
        room::RoomType,
        serde::Raw,
    },
};
use matrix_sdk_ui::{
    spaces::SpaceService,
    timeline::{
        EventSendState, EventTimelineItem, MsgLikeKind, RoomExt, Timeline, TimelineDetails,
        TimelineEventItemId, TimelineItem, TimelineItemContent, TimelineItemKind,
        VirtualTimelineItem,
    },
};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// Show this room's timeline; replaces whatever was open.
    Open(OwnedRoomId),
    Close,
    /// Load older messages in the open room.
    LoadOlder,
    Send {
        body: String,
    },
    Reply {
        to: TimelineEventItemId,
        body: String,
    },
    Edit {
        item: TimelineEventItemId,
        body: String,
    },
    React {
        item: TimelineEventItemId,
        key: String,
    },
    Delete {
        item: TimelineEventItemId,
    },
    MarkRead,
    CreateSpace {
        name: String,
    },
    CreateChannel {
        name: String,
        space: Option<OwnedRoomId>,
    },
    StartDm {
        user: OwnedUserId,
    },
    Invite {
        room: OwnedRoomId,
        user: OwnedUserId,
    },
    Join {
        target: String,
    },
    Accept {
        room: OwnedRoomId,
    },
    Decline {
        room: OwnedRoomId,
    },
    Leave {
        room: OwnedRoomId,
    },
    /// Create a recovery key for this account (first device).
    EnableRecovery,
    /// Enter the recovery key on a new device.
    Recover {
        key: String,
    },
    /// Download a small thumbnail for an `mxc://` URI.
    FetchAvatar {
        mxc: String,
    },
    /// Members of a room, with their roles in its server.
    Members {
        room: OwnedRoomId,
    },
    /// Set someone's role in a server (the room roles are stored in).
    SetRole {
        source: OwnedRoomId,
        user: OwnedUserId,
        role: String,
    },
    MyProfile,
    SetName {
        name: String,
    },
    /// Upload a profile photo from a file; it's shrunk and re-encoded first.
    SetPhoto {
        path: std::path::PathBuf,
    },
    /// Your friend code (created on first use).
    FriendCode,
    /// Retire your code and get a new one.
    RollCode,
    /// Send a friend request to whoever owns this code.
    AddFriend {
        code: String,
    },
    FriendRequests,
    /// Answer a friend request; accepting opens a DM with them.
    AnswerFriend {
        id: i64,
        answer: crate::directory::Answer,
    },
}

#[derive(Debug, Clone)]
pub enum Event {
    /// First sync finished (it returns at once); the room list is current.
    Ready {
        user_id: OwnedUserId,
    },
    Rooms(Vec<RoomSummary>),
    Timeline {
        room: OwnedRoomId,
        entries: Vec<Entry>,
        at_start: bool,
    },
    Recovery(Recovery),
    /// A new recovery key. Show it once and make the user save it.
    RecoveryKey(String),
    /// The recovery key was accepted; old history will decrypt.
    Recovered,
    /// The server no longer accepts this session; log in again.
    SessionEnded,
    Avatar {
        mxc: String,
        bytes: Vec<u8>,
    },
    FriendCode(String),
    FriendRequests(Vec<crate::directory::FriendRequest>),
    /// The request went out (it looks the same whether or not the code exists).
    FriendRequestSent,
    Members(crate::model::Members),
    Profile(crate::model::Profile),
    /// A room the user just created or joined.
    Created(OwnedRoomId),
    SyncError(String),
    Error(String),
}

pub struct Engine {
    pub cmds: mpsc::UnboundedSender<Cmd>,
    pub events: mpsc::UnboundedReceiver<Event>,
    task: JoinHandle<()>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Engine {
    /// Start syncing a logged-in client.
    pub fn start(client: Client) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(client, cmd_rx, ev_tx));
        Self {
            cmds: cmd_tx,
            events: ev_rx,
            task,
        }
    }
}

struct OpenRoom {
    id: OwnedRoomId,
    timeline: Arc<Timeline>,
    task: JoinHandle<()>,
}

impl Drop for OpenRoom {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Worker {
    client: Client,
    spaces: SpaceService,
    tx: mpsc::UnboundedSender<Event>,
    open: Option<OpenRoom>,
}

async fn run(
    client: Client,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
    tx: mpsc::UnboundedSender<Event>,
) {
    let changed = Arc::new(Notify::new());
    let sync = tokio::spawn(sync_loop(client.clone(), changed.clone(), tx.clone()));
    let recovery = tokio::spawn(watch_recovery(client.clone(), tx.clone()));
    let session = tokio::spawn(watch_session(client.clone(), tx.clone()));

    let mut w = Worker {
        spaces: SpaceService::new(client.clone()).await,
        client,
        tx,
        open: None,
    };

    loop {
        tokio::select! {
            cmd = cmds.recv() => match cmd {
                Some(cmd) => {
                    if let Err(e) = w.handle(cmd).await {
                        let _ = w.tx.send(Event::Error(format!("{e:#}")));
                    }
                }
                None => break,
            },
            _ = changed.notified() => {
                let rooms = w.rooms().await;
                let _ = w.tx.send(Event::Rooms(rooms));
            }
        }
    }
    sync.abort();
    recovery.abort();
    session.abort();
}

async fn sync_loop(client: Client, changed: Arc<Notify>, tx: mpsc::UnboundedSender<Event>) {
    // Cached rooms go to the UI right away.
    changed.notify_one();

    let ready_sent = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut backoff = Duration::from_secs(1);
    loop {
        let changed = changed.clone();
        let tx2 = tx.clone();
        let ready_sent = ready_sent.clone();
        let user_id = client.user_id().map(ToOwned::to_owned);
        // The first sync returns at once instead of long-polling for 30s, so a
        // restored session is "ready" in about a second.
        let settings = SyncSettings::default()
            .timeout(Duration::from_secs(30))
            .ignore_timeout_on_first_sync(true);
        let result = client
            .sync_with_callback(settings, move |_| {
                let changed = changed.clone();
                let tx = tx2.clone();
                let ready_sent = ready_sent.clone();
                let user_id = user_id.clone();
                async move {
                    if !ready_sent.swap(true, std::sync::atomic::Ordering::SeqCst)
                        && let Some(user_id) = user_id
                    {
                        let _ = tx.send(Event::Ready { user_id });
                    }
                    changed.notify_one();
                    LoopCtrl::Continue
                }
            })
            .await;
        match result {
            Ok(()) => return,
            Err(e) => {
                if session_is_dead(&e) {
                    let _ = tx.send(Event::SessionEnded);
                    return;
                }
                let _ = tx.send(Event::SyncError(format!("{e:#}")));
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

/// True when retrying can't help: the server revoked the token or no longer
/// knows this app (its registration was removed, e.g. the server was reset).
///
/// The SDK only flags `invalid_grant` as a rejected session; `invalid_client`
/// would make sync retry forever. Its error types for this live in private
/// modules, so we match the message.
fn session_is_dead(e: &matrix_sdk::Error) -> bool {
    use matrix_sdk::ruma::api::error::ErrorKind;
    if matches!(e.client_api_error_kind(), Some(ErrorKind::UnknownToken(_))) {
        return true;
    }
    let msg = format!("{e:#}");
    msg.contains("failed to refresh token")
        && (msg.contains("invalid_grant") || msg.contains("invalid_client"))
}

/// Report when the SDK itself decides the session is gone.
async fn watch_session(client: Client, tx: mpsc::UnboundedSender<Event>) {
    let mut changes = client.subscribe_to_session_changes();
    while let Ok(change) = changes.recv().await {
        if matches!(change, matrix_sdk::SessionChange::UnknownToken(_)) {
            let _ = tx.send(Event::SessionEnded);
        }
    }
}

async fn watch_recovery(client: Client, tx: mpsc::UnboundedSender<Event>) {
    let recovery = client.encryption().recovery();
    let mut states = recovery.state_stream();
    let mut last = None;
    while let Some(state) = states.next().await {
        let state = match state {
            RecoveryState::Disabled => Recovery::NotSetUp,
            RecoveryState::Incomplete => Recovery::Incomplete,
            RecoveryState::Enabled => Recovery::Enabled,
            _ => Recovery::Unknown,
        };
        // The stream repeats on unrelated changes; only report real ones.
        if last.as_ref() != Some(&state) {
            last = Some(state.clone());
            let _ = tx.send(Event::Recovery(state));
        }
    }
}

impl Worker {
    fn timeline(&self) -> Result<&Arc<Timeline>> {
        self.open
            .as_ref()
            .map(|o| &o.timeline)
            .ok_or_else(|| anyhow!("no room is open"))
    }

    fn room(&self, id: &RoomId) -> Result<Room> {
        self.client
            .get_room(id)
            .ok_or_else(|| anyhow!("unknown room {id}"))
    }

    async fn handle(&mut self, cmd: Cmd) -> Result<()> {
        match cmd {
            Cmd::Open(id) => self.open_room(id).await?,
            Cmd::Close => self.open = None,
            Cmd::LoadOlder => {
                self.timeline()?.paginate_backwards(30).await?;
            }
            Cmd::Send { body } => {
                let content = RoomMessageEventContent::text_markdown(body);
                self.timeline()?
                    .send(AnyMessageLikeEventContent::RoomMessage(content))
                    .await?;
            }
            Cmd::Reply { to, body } => {
                let TimelineEventItemId::EventId(event_id) = to else {
                    return Err(anyhow!("that message hasn't been sent yet"));
                };
                let content = RoomMessageEventContentWithoutRelation::text_markdown(body);
                self.timeline()?.send_reply(content, event_id).await?;
            }
            Cmd::Edit { item, body } => {
                let content = RoomMessageEventContentWithoutRelation::text_markdown(body);
                self.timeline()?
                    .edit(&item, EditedContent::RoomMessage(content))
                    .await?;
            }
            Cmd::React { item, key } => {
                self.timeline()?.toggle_reaction(&item, &key).await?;
            }
            Cmd::Delete { item } => {
                self.timeline()?.redact(&item, None).await?;
            }
            Cmd::MarkRead => {
                self.timeline()?.mark_as_read(ReceiptType::Read).await?;
            }
            Cmd::CreateSpace { name } => {
                let mut req = CreateRoom::new();
                req.name = Some(name);
                req.preset = Some(RoomPreset::PrivateChat);
                req.visibility = Visibility::Private;
                let mut creation = CreationContent::new();
                creation.room_type = Some(RoomType::Space);
                req.creation_content = Some(Raw::new(&creation)?);
                let room = self.client.create_room(req).await?;
                let _ = self.tx.send(Event::Created(room.room_id().to_owned()));
            }
            Cmd::CreateChannel { name, space } => {
                let mut req = CreateRoom::new();
                req.name = Some(name);
                req.preset = Some(RoomPreset::PrivateChat);
                req.visibility = Visibility::Private;
                req.initial_state = vec![
                    InitialStateEvent::with_empty_state_key(
                        RoomEncryptionEventContent::with_recommended_defaults(),
                    )
                    .to_raw_any(),
                ];
                let room = self.client.create_room(req).await?;
                let id = room.room_id().to_owned();
                if let Some(space) = space {
                    // Written directly: SpaceService checks permissions against
                    // local state, which a just-created server doesn't have
                    // until the next sync. The homeserver enforces them anyway.
                    let space_room = self.room(&space)?;
                    let via = vec![
                        self.client
                            .user_id()
                            .ok_or_else(|| anyhow!("not logged in"))?
                            .server_name()
                            .to_owned(),
                    ];
                    space_room
                        .send_state_event_for_key(&id, SpaceChildEventContent::new(via.clone()))
                        .await
                        .context("adding the channel to the server")?;
                    if let Err(e) = room
                        .send_state_event_for_key(&space, SpaceParentEventContent::new(via))
                        .await
                    {
                        tracing::warn!("couldn't link the channel back to its server: {e:#}");
                    }
                }
                let _ = self.tx.send(Event::Created(id));
            }
            Cmd::StartDm { user } => {
                let room = match self.client.get_dm_room(&user) {
                    Some(room) => room,
                    None => self.client.create_dm(&user).await?,
                };
                let _ = self.tx.send(Event::Created(room.room_id().to_owned()));
            }
            Cmd::Invite { room, user } => {
                self.room(&room)?.invite_user_by_id(&user).await?;
            }
            Cmd::Join { target } => {
                let target = OwnedRoomOrAliasId::try_from(target.trim())
                    .map_err(|_| anyhow!("that's not a room ID or #alias"))?;
                let room = self.client.join_room_by_id_or_alias(&target, &[]).await?;
                let _ = self.tx.send(Event::Created(room.room_id().to_owned()));
            }
            Cmd::Accept { room } => {
                self.room(&room)?.join().await?;
                let _ = self.tx.send(Event::Created(room));
            }
            Cmd::Decline { room } | Cmd::Leave { room } => {
                if self.open.as_ref().is_some_and(|o| o.id == room) {
                    self.open = None;
                }
                self.room(&room)?.leave().await?;
            }
            Cmd::EnableRecovery => {
                let key = self.client.encryption().recovery().enable().await?;
                let _ = self.tx.send(Event::RecoveryKey(key));
            }
            Cmd::Recover { key } => {
                self.client
                    .encryption()
                    .recovery()
                    .recover(key.trim())
                    .await
                    .context("that recovery key didn't work")?;
                let _ = self.tx.send(Event::Recovered);
            }
            Cmd::FetchAvatar { mxc } => {
                // Off the command loop: a slow download shouldn't stall typing.
                let client = self.client.clone();
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    match crate::profiles::fetch_avatar(&client, &mxc).await {
                        Ok(bytes) => {
                            let _ = tx.send(Event::Avatar { mxc, bytes });
                        }
                        Err(e) => tracing::debug!("avatar {mxc}: {e:#}"),
                    }
                });
            }
            Cmd::Members { room } => {
                let m = crate::profiles::members(&self.client, &self.spaces, &room).await?;
                let _ = self.tx.send(Event::Members(m));
            }
            Cmd::SetRole { source, user, role } => {
                crate::profiles::set_role(&self.client, &source, &user, &role).await?;
            }
            Cmd::MyProfile => {
                let p = crate::profiles::my_profile(&self.client).await?;
                let _ = self.tx.send(Event::Profile(p));
            }
            Cmd::SetName { name } => {
                self.client
                    .account()
                    .set_display_name(Some(name.trim()))
                    .await?;
                let p = crate::profiles::my_profile(&self.client).await?;
                let _ = self.tx.send(Event::Profile(p));
            }
            Cmd::FriendCode => {
                // Quiet on servers without a directory (e.g. matrix.org): empty code.
                let code = crate::directory::Directory::for_client(&self.client)
                    .code(&self.client)
                    .await
                    .unwrap_or_else(|e| {
                        tracing::debug!("friend code: {e:#}");
                        String::new()
                    });
                let _ = self.tx.send(Event::FriendCode(code));
            }
            Cmd::RollCode => {
                let code = crate::directory::Directory::for_client(&self.client)
                    .roll(&self.client)
                    .await?;
                let _ = self.tx.send(Event::FriendCode(code));
            }
            Cmd::AddFriend { code } => {
                crate::directory::Directory::for_client(&self.client)
                    .add(&self.client, &code)
                    .await?;
                let _ = self.tx.send(Event::FriendRequestSent);
            }
            Cmd::FriendRequests => {
                // Background poll: quiet when the server has no directory.
                let reqs = crate::directory::Directory::for_client(&self.client)
                    .incoming(&self.client)
                    .await
                    .unwrap_or_else(|e| {
                        tracing::debug!("friend requests: {e:#}");
                        Vec::new()
                    });
                let _ = self.tx.send(Event::FriendRequests(reqs));
            }
            Cmd::AnswerFriend { id, answer } => {
                let dir = crate::directory::Directory::for_client(&self.client);
                let from = dir.answer(&self.client, id, answer).await?;
                if answer == crate::directory::Answer::Accept {
                    let user = OwnedUserId::try_from(from.as_str())
                        .map_err(|_| anyhow!("bad user id from directory"))?;
                    // The person who accepts starts the DM, so the sender learns who
                    // they added only now.
                    let room = match self.client.get_dm_room(&user) {
                        Some(room) => room,
                        None => self.client.create_dm(&user).await?,
                    };
                    let _ = self.tx.send(Event::Created(room.room_id().to_owned()));
                }
                let reqs = dir.incoming(&self.client).await?;
                let _ = self.tx.send(Event::FriendRequests(reqs));
            }
            Cmd::SetPhoto { path } => {
                crate::profiles::set_photo(&self.client, &path).await?;
                let p = crate::profiles::my_profile(&self.client).await?;
                let _ = self.tx.send(Event::Profile(p));
            }
        }
        Ok(())
    }

    async fn open_room(&mut self, id: OwnedRoomId) -> Result<()> {
        self.open = None;
        let room = self.room(&id)?;
        let timeline = Arc::new(room.timeline().await?);
        let own = self
            .client
            .user_id()
            .map(ToOwned::to_owned)
            .ok_or_else(|| anyhow!("not logged in"))?;

        let (items, mut stream) = timeline.subscribe().await;
        let tx = self.tx.clone();
        let room_id = id.clone();
        let tl = timeline.clone();
        let task = tokio::spawn(async move {
            let mut items: Vector<Arc<TimelineItem>> = items;
            let _ = tx.send(snapshot(&room_id, &items, &own, false));
            // Fill the screen on open.
            let mut at_start = tl.paginate_backwards(40).await.unwrap_or(false);
            while let Some(diffs) = stream.next().await {
                for diff in diffs {
                    diff.apply(&mut items);
                }
                if items.len() < 20 && !at_start {
                    at_start = tl.paginate_backwards(40).await.unwrap_or(true);
                }
                let _ = tx.send(snapshot(&room_id, &items, &own, at_start));
            }
        });
        self.open = Some(OpenRoom { id, timeline, task });
        Ok(())
    }

    async fn rooms(&self) -> Vec<RoomSummary> {
        let mut out = Vec::new();
        for room in self.client.rooms() {
            let membership = match room.state() {
                RoomState::Joined => Membership::Joined,
                RoomState::Invited => Membership::Invited,
                _ => continue,
            };
            let kind = if room.is_space() {
                RoomKind::Space
            } else if room.is_direct().await.unwrap_or(false) {
                RoomKind::Direct
            } else {
                RoomKind::Channel
            };
            let name = room
                .display_name()
                .await
                .map(|n| n.to_string())
                .unwrap_or_else(|_| room.room_id().to_string());
            let inviter = if membership == Membership::Invited {
                room.invite_details().await.ok().map(|i| match i.inviter {
                    Some(m) => m.name().to_owned(),
                    None => i.inviter_id.to_string(),
                })
            } else {
                None
            };
            let counts = room.unread_notification_counts();
            let mut avatar = room.avatar_url().map(|u| u.to_string());
            if avatar.is_none() && kind == RoomKind::Direct {
                // A DM shows the other person's photo.
                for target in room.direct_targets() {
                    if let Some(uid) = target.as_user_id()
                        && let Ok(Some(m)) = room.get_member_no_sync(uid).await
                        && let Some(url) = m.avatar_url()
                    {
                        avatar = Some(url.to_string());
                        break;
                    }
                }
            }
            out.push(RoomSummary {
                id: room.room_id().to_owned(),
                name,
                kind,
                membership,
                parents: self.spaces.joined_parent_ids_of_child(room.room_id()).await,
                unread: room.num_unread_messages().max(counts.notification_count),
                mentions: counts.highlight_count,
                encrypted: room.encryption_state().is_encrypted(),
                inviter,
                avatar,
            });
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }
}

fn snapshot(
    room: &RoomId,
    items: &Vector<Arc<TimelineItem>>,
    own: &OwnedUserId,
    at_start: bool,
) -> Event {
    let entries = items
        .iter()
        .filter_map(|item| match item.kind() {
            TimelineItemKind::Event(ev) => Some(Entry::Message(message(ev, own))),
            TimelineItemKind::Virtual(VirtualTimelineItem::DateDivider(ts)) => {
                Some(Entry::Day(u64::from(ts.get())))
            }
            TimelineItemKind::Virtual(VirtualTimelineItem::ReadMarker) => Some(Entry::ReadMarker),
            _ => None,
        })
        .collect();
    Event::Timeline {
        room: room.to_owned(),
        entries,
        at_start,
    }
}

fn display_name<T>(
    details: &TimelineDetails<matrix_sdk_ui::timeline::Profile>,
    fallback: &T,
) -> String
where
    T: std::fmt::Display + ?Sized,
{
    match details {
        TimelineDetails::Ready(p) => p
            .display_name
            .clone()
            .unwrap_or_else(|| fallback.to_string()),
        _ => fallback.to_string(),
    }
}

fn body_of(content: &TimelineItemContent) -> Body {
    match content {
        TimelineItemContent::MsgLike(m) => match &m.kind {
            MsgLikeKind::Message(msg) => match msg.msgtype() {
                MessageType::Text(t) => Body::Text(t.body.clone()),
                MessageType::Notice(n) => Body::Notice(n.body.clone()),
                MessageType::Emote(e) => Body::Emote(e.body.clone()),
                MessageType::Image(i) => Body::Image(i.body.clone()),
                MessageType::File(f) => Body::File(f.body.clone()),
                MessageType::Video(v) => Body::File(v.body.clone()),
                MessageType::Audio(a) => Body::File(a.body.clone()),
                other => Body::Text(other.body().to_owned()),
            },
            MsgLikeKind::Redacted => Body::Redacted,
            MsgLikeKind::UnableToDecrypt(_) => Body::Undecryptable(
                "waiting for the key from another device, or this device isn't verified".to_owned(),
            ),
            MsgLikeKind::Sticker(_) => Body::Unsupported("sticker".to_owned()),
            MsgLikeKind::Poll(_) => Body::Unsupported("poll".to_owned()),
            _ => Body::Unsupported("message".to_owned()),
        },
        TimelineItemContent::MembershipChange(c) => Body::State(match c.change() {
            Some(change) => format!(
                "{} {}",
                c.display_name().unwrap_or_else(|| c.user_id().to_string()),
                membership_verb(change)
            ),
            None => format!("{} updated their membership", c.user_id()),
        }),
        TimelineItemContent::ProfileChange(p) => {
            Body::State(format!("{} changed their profile", p.user_id()))
        }
        TimelineItemContent::OtherState(s) => Body::State(format!(
            "room setting changed ({})",
            s.content().event_type()
        )),
        _ => Body::Unsupported("event".to_owned()),
    }
}

fn membership_verb(change: matrix_sdk_ui::timeline::MembershipChange) -> &'static str {
    use matrix_sdk_ui::timeline::MembershipChange as M;
    match change {
        M::Joined => "joined",
        M::Left => "left",
        M::Invited => "was invited",
        M::Kicked | M::KickedAndBanned => "was removed",
        M::Banned => "was banned",
        M::InvitationAccepted => "accepted the invite",
        M::InvitationRejected => "declined the invite",
        M::InvitationRevoked => "invite was withdrawn",
        _ => "membership changed",
    }
}

fn message(ev: &EventTimelineItem, own: &OwnedUserId) -> Message {
    let content = ev.content();
    let (reply_to, edited) = match content {
        TimelineItemContent::MsgLike(m) => {
            let reply = m.in_reply_to.as_ref().map(|r| match &r.event {
                TimelineDetails::Ready(e) => ReplyPreview {
                    sender: display_name(&e.sender_profile, e.sender.as_str()),
                    body: body_of(&e.content).preview(),
                },
                _ => ReplyPreview {
                    sender: String::new(),
                    body: "…".to_owned(),
                },
            });
            let edited = matches!(&m.kind, MsgLikeKind::Message(msg) if msg.is_edited());
            (reply, edited)
        }
        _ => (None, false),
    };

    let reactions = ev
        .reactions()
        .iter()
        .map(|(key, senders)| Reaction {
            key: key.clone(),
            count: senders.len(),
            mine: senders.contains_key(own),
        })
        .collect();

    let send_state = match ev.send_state() {
        None | Some(EventSendState::Sent { .. }) => SendState::Sent,
        Some(EventSendState::NotSentYet { .. }) => SendState::Sending,
        Some(EventSendState::SendingFailed { .. }) => SendState::Failed,
    };

    Message {
        id: ev.identifier(),
        event_id: ev.event_id().map(ToOwned::to_owned),
        sender: ev.sender().to_owned(),
        sender_name: display_name(ev.sender_profile(), ev.sender().as_str()),
        ts: u64::from(ev.timestamp().get()),
        body: body_of(content),
        own: ev.is_own(),
        edited,
        editable: ev.is_editable(),
        reply_to,
        reactions,
        send_state,
    }
}
