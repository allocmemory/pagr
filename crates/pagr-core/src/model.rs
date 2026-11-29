//! Plain data the UI renders. No SDK handles, nothing async.

use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, OwnedUserId};
use matrix_sdk_ui::timeline::TimelineEventItemId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomKind {
    /// A server, in Discord terms.
    Space,
    /// A group room, usually inside a space.
    Channel,
    /// A one-to-one conversation.
    Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    Joined,
    /// Someone invited us; lives in REQUESTS until answered.
    Invited,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomSummary {
    pub id: OwnedRoomId,
    pub name: String,
    pub kind: RoomKind,
    pub membership: Membership,
    /// Spaces this room belongs to.
    pub parents: Vec<OwnedRoomId>,
    pub unread: u64,
    pub mentions: u64,
    pub encrypted: bool,
    /// For invites: who sent it.
    pub inviter: Option<String>,
    /// `mxc://` URI of the room's picture; for DMs, the other person's photo.
    pub avatar: Option<String>,
}

/// Someone in a room, with their role in the room's server (space).
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub user_id: OwnedUserId,
    pub name: String,
    pub avatar: Option<String>,
    /// Free text like "Webmaster", from the `chat.pagr.role` state event.
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Members {
    pub room: OwnedRoomId,
    /// The server (space) roles come from, if the room is in one.
    pub space: Option<(OwnedRoomId, String)>,
    pub members: Vec<Member>,
    /// Whether you may set roles where they're stored.
    pub can_set_roles: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub user_id: OwnedUserId,
    pub name: Option<String>,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendState {
    Sending,
    Failed,
    Sent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Text(String),
    Notice(String),
    Emote(String),
    Image(String),
    File(String),
    /// Couldn't decrypt; the string says why if we know.
    Undecryptable(String),
    Redacted,
    /// Membership changes, room renames and the like, as one line.
    State(String),
    Unsupported(String),
}

impl Body {
    /// One-line text for previews and replies.
    pub fn preview(&self) -> String {
        match self {
            Body::Text(s) | Body::Notice(s) | Body::State(s) => s.clone(),
            Body::Emote(s) => format!("* {s}"),
            Body::Image(s) => format!("[image] {s}"),
            Body::File(s) => format!("[file] {s}"),
            Body::Undecryptable(_) => "[can't decrypt]".to_owned(),
            Body::Redacted => "[deleted]".to_owned(),
            Body::Unsupported(s) => format!("[{s}]"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub key: String,
    pub count: usize,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyPreview {
    pub sender: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: TimelineEventItemId,
    pub event_id: Option<OwnedEventId>,
    pub sender: OwnedUserId,
    pub sender_name: String,
    /// Milliseconds since the Unix epoch.
    pub ts: u64,
    pub body: Body,
    pub own: bool,
    pub edited: bool,
    pub editable: bool,
    pub reply_to: Option<ReplyPreview>,
    pub reactions: Vec<Reaction>,
    pub send_state: SendState,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Message(Message),
    /// Start of a new day; milliseconds since the Unix epoch.
    Day(u64),
    /// Everything below is unread.
    ReadMarker,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recovery {
    /// Nothing set up for this account yet: offer to create a recovery key.
    NotSetUp,
    /// Set up on the account, but this device hasn't entered the key.
    Incomplete,
    Enabled,
    Unknown,
}
