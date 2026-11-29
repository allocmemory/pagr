//! App state and `update`: keys, mouse and engine events in; state and effects out.
//!
//! Nothing here touches the terminal or the network, so every screen can be
//! driven by tests.

use crate::ui::theme::Theme;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use pagr_core::ItemId;
use pagr_core::matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use pagr_core::model::{Entry, Membership, Message, Recovery, RoomKind, RoomSummary};
use pagr_core::{Cmd, Event};
use ratatui::layout::Rect;
use std::cell::RefCell;

pub const MENUS: [(&str, &[Action]); 4] = [
    (
        "FILE",
        &[
            Action::NewSpace,
            Action::NewChannel,
            Action::NewDm,
            Action::AddFriend,
            Action::Join,
            Action::Invite,
            Action::Requests,
            Action::Profile,
            Action::Leave,
            Action::Logout,
            Action::Quit,
        ],
    ),
    (
        "EDIT",
        &[Action::Reply, Action::Edit, Action::React, Action::Delete],
    ),
    (
        "VIEW",
        &[
            Action::Jump,
            Action::Members,
            Action::Theme,
            Action::LoadOlder,
            Action::Call,
            Action::RecoveryKey,
        ],
    ),
    ("HELP", &[Action::Keys]),
];

pub const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "🎉", "👀", "✅"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewSpace,
    NewChannel,
    NewDm,
    Join,
    Invite,
    Requests,
    Leave,
    Logout,
    Quit,
    Reply,
    Edit,
    React,
    Delete,
    Jump,
    Theme,
    LoadOlder,
    Call,
    RecoveryKey,
    Keys,
    Members,
    Profile,
    AddFriend,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::NewSpace => "NEW SERVER",
            Action::NewChannel => "NEW CHANNEL",
            Action::NewDm => "NEW DIRECT MESSAGE",
            Action::AddFriend => "ADD FRIEND",
            Action::Join => "JOIN ROOM",
            Action::Invite => "INVITE",
            Action::Requests => "REQUESTS",
            Action::Leave => "LEAVE ROOM",
            Action::Logout => "LOG OUT",
            Action::Quit => "QUIT",
            Action::Reply => "REPLY",
            Action::Edit => "EDIT",
            Action::React => "REACT",
            Action::Delete => "DELETE",
            Action::Jump => "JUMP TO…",
            Action::Theme => "LIGHT / DARK",
            Action::LoadOlder => "LOAD OLDER",
            Action::Call => "CALL",
            Action::RecoveryKey => "RECOVERY KEY",
            Action::Keys => "KEYS",
            Action::Members => "MEMBERS",
            Action::Profile => "YOUR PROFILE",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Action::NewChannel => "⌃N",
            Action::Invite => "⌃G",
            Action::Quit => "⌃Q",
            Action::Reply => "⌃R",
            Action::Jump => "⌃K",
            Action::Theme => "⌃T",
            Action::Members => "⌃P",
            _ => "",
        }
    }
}

/// What the runtime should do after an update.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Core(Cmd),
    StartLogin {
        server: String,
    },
    CancelLogin,
    OpenUrl(String),
    /// Forget the session; `reason` is shown on the welcome screen.
    Logout {
        reason: Option<String>,
    },
    Quit,
}

/// Messages into `update`.
#[derive(Debug)]
pub enum Msg {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Core(Event),
    LoginCode { url: String, code: String },
    LoginFailed(String),
    LoggedIn,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Input {
    pub text: String,
    /// Cursor position in chars.
    pub cursor: usize,
}

impl Input {
    pub fn with(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            cursor: text.chars().count(),
        }
    }
    fn byte(&self, at: usize) -> usize {
        self.text
            .char_indices()
            .nth(at)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }
    pub fn insert(&mut self, ch: char) {
        let i = self.byte(self.cursor);
        self.text.insert(i, ch);
        self.cursor += 1;
    }
    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            let i = self.byte(self.cursor);
            self.text.remove(i);
        }
    }
    pub fn delete(&mut self) {
        if self.cursor < self.text.chars().count() {
            let i = self.byte(self.cursor);
            self.text.remove(i);
        }
    }
    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.text)
    }
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
    /// Edit keys common to every text field. Returns true if the key was used.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let len = self.text.chars().count();
        match key.code {
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.insert(c)
            }
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left if self.cursor > 0 => self.cursor -= 1,
            KeyCode::Right if self.cursor < len => self.cursor += 1,
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            _ => return false,
        }
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Menu,
    Sidebar,
    Messages,
    Composer,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Compose {
    Normal,
    Reply { to: ItemId, preview: String },
    Edit { item: ItemId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    NewSpace,
    NewChannel,
    NewDm,
    Join,
    Invite,
    Recover,
    SetName,
    SetPhoto,
    SetRole,
    AddFriend,
}

impl PromptKind {
    pub fn title(self) -> &'static str {
        match self {
            PromptKind::NewSpace => "NEW SERVER",
            PromptKind::NewChannel => "NEW CHANNEL",
            PromptKind::NewDm => "NEW DIRECT MESSAGE",
            PromptKind::Join => "JOIN ROOM",
            PromptKind::Invite => "INVITE",
            PromptKind::Recover => "ENTER RECOVERY KEY",
            PromptKind::SetName => "YOUR NAME",
            PromptKind::SetPhoto => "YOUR PHOTO",
            PromptKind::SetRole => "ROLE",
            PromptKind::AddFriend => "ADD FRIEND",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PromptKind::NewSpace | PromptKind::NewChannel => "NAME",
            PromptKind::NewDm | PromptKind::Invite => "USER  @name:server",
            PromptKind::Join => "ROOM  #alias:server",
            PromptKind::Recover => "KEY",
            PromptKind::SetName => "NAME",
            PromptKind::SetPhoto => "FILE  ~/Pictures/me.jpg",
            PromptKind::SetRole => "ROLE  e.g. Webmaster",
            PromptKind::AddFriend => "THEIR FRIEND CODE  7 digits",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Modal {
    Switcher {
        filter: Input,
        sel: usize,
    },
    Requests {
        sel: usize,
    },
    Prompt {
        kind: PromptKind,
        input: Input,
        error: Option<String>,
    },
    Actions {
        sel: usize,
    },
    React {
        sel: usize,
    },
    /// People in the open room, with photos and roles.
    Members {
        sel: usize,
    },
    /// What to do with the selected member.
    MemberActions {
        sel: usize,
    },
    Profile {
        sel: usize,
    },
    /// Offer to create a recovery key on a fresh account.
    RecoverySetup,
    /// Show a new key once.
    RecoveryKey {
        key: String,
    },
    Help,
    Notice {
        title: String,
        body: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Welcome {
    /// 0 = LOG IN, 1 = CREATE ACCOUNT, 2 = SERVER
    pub sel: usize,
    pub server: Input,
    pub editing_server: bool,
    pub waiting: Option<(String, String)>,
    pub pending: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Welcome(Welcome),
    Main,
}

/// Where a mouse click lands, recorded during render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Menu(usize),
    MenuItem(usize, usize),
    Sidebar(usize),
    Message(usize),
    Composer,
    Row(usize),
    Welcome(usize),
    Act(Action),
    Key(KeyCode),
}

/// A line in REQUESTS.
#[derive(Debug, Clone, PartialEq)]
pub enum ReqRow {
    Invite(OwnedRoomId),
    Friend(i64),
}

/// A sidebar line: a section header or a room (index into `rooms`).
#[derive(Debug, Clone, PartialEq)]
pub enum Side {
    Header(String),
    Room(usize),
}

pub struct App {
    pub theme: Theme,
    pub phase: Phase,
    pub me: Option<OwnedUserId>,
    pub connected: bool,
    pub rooms: Vec<RoomSummary>,
    /// The space whose channels the sidebar shows; None = everything.
    pub scope: Option<OwnedRoomId>,
    pub open: Option<OwnedRoomId>,
    pub entries: Vec<Entry>,
    pub at_start: bool,
    pub focus: Focus,
    pub side_sel: usize,
    pub msg_sel: Option<usize>,
    /// Rows scrolled up from the bottom in the message pane.
    pub scroll: u16,
    pub composer: Input,
    pub compose: Compose,
    pub modal: Option<Modal>,
    pub menu_sel: usize,
    pub menu_open: Option<usize>,
    pub menu_item: usize,
    pub recovery: Recovery,
    /// One-line status in the footer.
    pub status: Option<String>,
    /// Minutes east of UTC for dates.
    pub utc_offset_min: i32,
    pub hits: RefCell<Vec<(Rect, Hit)>>,
    pub avatars: RefCell<crate::avatars::Avatars>,
    pub members: Option<pagr_core::model::Members>,
    pub profile: Option<pagr_core::model::Profile>,
    /// Member index chosen before opening member actions.
    pub member_pick: Option<usize>,
    /// Where a SET ROLE prompt will write: (role source room, user).
    pub role_target: Option<(OwnedRoomId, OwnedUserId)>,
    /// Your friend code; empty when the server has no directory.
    pub friend_code: Option<String>,
    pub friend_requests: Vec<pagr_core::directory::FriendRequest>,
}

impl App {
    /// Back to the welcome screen, keeping the theme, with an optional message.
    pub fn logged_out(theme: Theme, reason: Option<String>) -> Self {
        let mut app = Self::new(theme, false);
        if let Phase::Welcome(w) = &mut app.phase {
            w.error = reason;
        }
        app
    }

    pub fn new(theme: Theme, logged_in: bool) -> Self {
        Self {
            theme,
            phase: if logged_in {
                Phase::Main
            } else {
                Phase::Welcome(Welcome {
                    sel: 0,
                    server: Input::with("matrix.org"),
                    editing_server: false,
                    waiting: None,
                    pending: false,
                    error: None,
                })
            },
            me: None,
            connected: false,
            rooms: Vec::new(),
            scope: None,
            open: None,
            entries: Vec::new(),
            at_start: false,
            focus: Focus::Sidebar,
            side_sel: 0,
            msg_sel: None,
            scroll: 0,
            composer: Input::default(),
            compose: Compose::Normal,
            modal: None,
            menu_sel: 0,
            menu_open: None,
            menu_item: 0,
            recovery: Recovery::Unknown,
            status: None,
            utc_offset_min: 0,
            hits: RefCell::new(Vec::new()),
            avatars: RefCell::new(crate::avatars::Avatars::new(
                ratatui_image::picker::Picker::halfblocks(),
            )),
            members: None,
            profile: None,
            member_pick: None,
            role_target: None,
            friend_code: None,
            friend_requests: Vec::new(),
        }
    }

    // ---- derived views -------------------------------------------------

    pub fn room(&self, id: &OwnedRoomId) -> Option<&RoomSummary> {
        self.rooms.iter().find(|r| &r.id == id)
    }

    pub fn open_room(&self) -> Option<&RoomSummary> {
        self.open.as_ref().and_then(|id| self.room(id))
    }

    pub fn requests(&self) -> Vec<&RoomSummary> {
        self.rooms
            .iter()
            .filter(|r| r.membership == Membership::Invited)
            .collect()
    }

    /// Sidebar lines for the current scope.
    pub fn sidebar(&self) -> Vec<Side> {
        let joined = |r: &&RoomSummary| r.membership == Membership::Joined;
        let mut out = Vec::new();
        let title = match &self.scope {
            Some(id) => self
                .room(id)
                .map(|r| r.name.to_uppercase())
                .unwrap_or_default(),
            None => "CHANNELS".to_owned(),
        };
        let channels: Vec<usize> = self
            .rooms
            .iter()
            .enumerate()
            .filter(|(_, r)| joined(r) && r.kind == RoomKind::Channel)
            .filter(|(_, r)| match &self.scope {
                Some(space) => r.parents.contains(space),
                None => true,
            })
            .map(|(i, _)| i)
            .collect();
        out.push(Side::Header(title));
        out.extend(channels.into_iter().map(Side::Room));
        let dms: Vec<usize> = self
            .rooms
            .iter()
            .enumerate()
            .filter(|(_, r)| joined(r) && r.kind == RoomKind::Direct)
            .map(|(i, _)| i)
            .collect();
        if !dms.is_empty() {
            out.push(Side::Header("DIRECT".to_owned()));
            out.extend(dms.into_iter().map(Side::Room));
        }
        out
    }

    /// Room indices selectable in the sidebar, in order.
    pub fn sidebar_rooms(&self) -> Vec<usize> {
        self.sidebar()
            .into_iter()
            .filter_map(|s| match s {
                Side::Room(i) => Some(i),
                Side::Header(_) => None,
            })
            .collect()
    }

    /// Everything the switcher can jump to, filtered.
    pub fn switcher_rows(&self, filter: &str) -> Vec<&RoomSummary> {
        let f = filter.to_lowercase();
        let mut rows: Vec<&RoomSummary> = self
            .rooms
            .iter()
            .filter(|r| r.membership == Membership::Joined)
            .filter(|r| f.is_empty() || r.name.to_lowercase().contains(&f))
            .collect();
        // Servers first, then by name.
        rows.sort_by_key(|r| (r.kind != RoomKind::Space, r.name.to_lowercase()));
        rows
    }

    pub fn messages(&self) -> Vec<&Message> {
        self.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Message(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn selected_message(&self) -> Option<&Message> {
        let msgs = self.messages();
        match self.msg_sel {
            Some(i) => msgs.get(i).copied(),
            None => msgs.iter().rev().find(|m| m.event_id.is_some()).copied(),
        }
    }

    // ---- update --------------------------------------------------------

    pub fn update(&mut self, msg: Msg) -> Vec<Effect> {
        match msg {
            Msg::Key(k) if k.kind == KeyEventKind::Release => vec![],
            Msg::Key(k) => self.key(k),
            Msg::Mouse(m) => self.mouse(m),
            Msg::Core(ev) => self.core(ev),
            Msg::LoginCode { url, code } => {
                if let Phase::Welcome(w) = &mut self.phase {
                    w.waiting = Some((url, code));
                    w.pending = false;
                }
                vec![]
            }
            Msg::LoginFailed(e) => {
                if let Phase::Welcome(w) = &mut self.phase {
                    w.waiting = None;
                    w.pending = false;
                    w.error = Some(e);
                }
                vec![]
            }
            Msg::LoggedIn => {
                self.phase = Phase::Main;
                self.focus = Focus::Sidebar;
                vec![]
            }
        }
    }

    fn core(&mut self, ev: Event) -> Vec<Effect> {
        let wants_photos = matches!(ev, Event::Rooms(_) | Event::Members(_) | Event::Profile(_));
        let mut fx = self.core_inner(ev);
        if wants_photos {
            fx.extend(self.fetch_missing_avatars());
        }
        fx
    }

    /// Ask for every photo we can show but don't have yet.
    fn fetch_missing_avatars(&self) -> Vec<Effect> {
        let mut mxcs: Vec<&str> = self
            .rooms
            .iter()
            .filter_map(|r| r.avatar.as_deref())
            .collect();
        if let Some(m) = &self.members {
            mxcs.extend(m.members.iter().filter_map(|m| m.avatar.as_deref()));
        }
        if let Some(p) = &self.profile {
            mxcs.extend(p.avatar.as_deref());
        }
        self.avatars
            .borrow_mut()
            .wanted(mxcs)
            .into_iter()
            .map(|mxc| Effect::Core(Cmd::FetchAvatar { mxc }))
            .collect()
    }

    /// The member picked in the members list.
    pub fn picked_member(&self) -> Option<&pagr_core::model::Member> {
        let sel = match self.modal {
            Some(Modal::Members { sel }) => sel,
            _ => self.member_pick?,
        };
        self.members.as_ref()?.members.get(sel)
    }

    /// Everything waiting for an answer: room invites, then friend requests.
    pub fn request_rows(&self) -> Vec<ReqRow> {
        let mut rows: Vec<ReqRow> = self
            .requests()
            .iter()
            .map(|r| ReqRow::Invite(r.id.clone()))
            .collect();
        rows.extend(self.friend_requests.iter().map(|r| ReqRow::Friend(r.id)));
        rows
    }

    /// What the member-actions list offers.
    pub fn member_actions(&self) -> Vec<&'static str> {
        let mut out = vec!["DIRECT MESSAGE"];
        if self.members.as_ref().is_some_and(|m| m.can_set_roles) {
            out.push("SET ROLE");
        }
        out
    }

    fn core_inner(&mut self, ev: Event) -> Vec<Effect> {
        match ev {
            Event::Avatar { mxc, bytes } => self.avatars.borrow_mut().insert_bytes(&mxc, &bytes),
            Event::Members(m) => {
                if self.open.as_ref() == Some(&m.room) {
                    self.members = Some(m);
                }
            }
            Event::Profile(p) => self.profile = Some(p),
            Event::FriendCode(c) => self.friend_code = Some(c),
            Event::FriendRequests(reqs) => {
                if reqs.len() > self.friend_requests.len() {
                    self.status = Some(format!(
                        "{} FRIEND REQUEST(S) · FILE → REQUESTS",
                        reqs.len()
                    ));
                }
                self.friend_requests = reqs;
            }
            Event::FriendRequestSent => {
                self.status =
                    Some("REQUEST SENT · IF THE CODE IS RIGHT, THEY'LL SEE IT".to_owned());
            }
            Event::Ready { user_id } => {
                self.me = Some(user_id);
                self.connected = true;
                return vec![Effect::Core(Cmd::FriendRequests)];
            }
            Event::Rooms(rooms) => {
                let before = self.requests().len();
                self.rooms = rooms;
                let after = self.requests().len();
                if after > before {
                    self.status = Some(format!("{after} REQUEST(S) WAITING · FILE → REQUESTS"));
                }
                let n = self.sidebar_rooms().len();
                if n > 0 && self.side_sel >= n {
                    self.side_sel = n - 1;
                }
            }
            Event::Timeline {
                room,
                entries,
                at_start,
            } => {
                if self.open.as_ref() == Some(&room) {
                    self.entries = entries;
                    self.at_start = at_start;
                    let n = self.messages().len();
                    if let Some(sel) = self.msg_sel
                        && sel >= n
                    {
                        self.msg_sel = n.checked_sub(1);
                    }
                }
            }
            Event::Recovery(state) => {
                self.recovery = state.clone();
                if self.modal.is_none() {
                    match state {
                        Recovery::NotSetUp => self.modal = Some(Modal::RecoverySetup),
                        Recovery::Incomplete => {
                            self.modal = Some(Modal::Prompt {
                                kind: PromptKind::Recover,
                                input: Input::default(),
                                error: None,
                            })
                        }
                        _ => {}
                    }
                }
            }
            Event::RecoveryKey(key) => self.modal = Some(Modal::RecoveryKey { key }),
            Event::Recovered => {
                self.modal = None;
                self.status = Some("RECOVERY KEY ACCEPTED · OLD MESSAGES WILL DECRYPT".to_owned());
            }
            Event::Created(id) => return self.open_id(id),
            Event::SessionEnded => {
                return vec![Effect::Logout {
                    reason: Some("Your session ended. Log in again.".to_owned()),
                }];
            }
            Event::SyncError(e) => {
                self.connected = false;
                self.status = Some(format!("OFFLINE · {e}"));
            }
            Event::Error(e) => {
                if let Some(Modal::Prompt {
                    error,
                    kind: PromptKind::Recover,
                    ..
                }) = &mut self.modal
                {
                    *error = Some(e);
                } else {
                    self.modal = Some(Modal::Notice {
                        title: "ERROR".to_owned(),
                        body: e,
                    });
                }
            }
        }
        vec![]
    }

    fn open_id(&mut self, id: OwnedRoomId) -> Vec<Effect> {
        let is_space = self.room(&id).is_some_and(|r| r.kind == RoomKind::Space);
        if is_space {
            self.scope = Some(id);
            self.side_sel = 0;
            self.focus = Focus::Sidebar;
            return vec![];
        }
        if self.open.as_ref() == Some(&id) {
            self.focus = Focus::Composer;
            return vec![];
        }
        self.open = Some(id.clone());
        self.entries.clear();
        self.at_start = false;
        self.msg_sel = None;
        self.scroll = 0;
        self.compose = Compose::Normal;
        self.focus = Focus::Composer;
        if let Some(pos) = self
            .sidebar_rooms()
            .iter()
            .position(|&i| self.rooms[i].id == id)
        {
            self.side_sel = pos;
        }
        vec![Effect::Core(Cmd::Open(id)), Effect::Core(Cmd::MarkRead)]
    }

    fn key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(k.code, KeyCode::Char('c') | KeyCode::Char('q')) {
            return vec![Effect::Quit];
        }
        if matches!(self.phase, Phase::Welcome(_)) {
            return self.welcome_key(k);
        }
        if self.modal.is_some() {
            return self.modal_key(k);
        }
        if self.menu_open.is_some() {
            return self.menu_key(k);
        }
        if ctrl {
            let act = match k.code {
                KeyCode::Char('k') => Some(Action::Jump),
                KeyCode::Char('n') => Some(Action::NewChannel),
                KeyCode::Char('g') => Some(Action::Invite),
                KeyCode::Char('r') => Some(Action::Reply),
                KeyCode::Char('t') => Some(Action::Theme),
                KeyCode::Char('p') => Some(Action::Members),
                _ => None,
            };
            if let Some(a) = act {
                return self.act(a);
            }
        }
        if k.code == KeyCode::F(10) {
            self.focus = Focus::Menu;
            return vec![];
        }
        if k.code == KeyCode::Tab {
            self.focus = match self.focus {
                Focus::Menu => Focus::Sidebar,
                Focus::Sidebar if self.open.is_some() => Focus::Messages,
                Focus::Sidebar => Focus::Sidebar,
                Focus::Messages => Focus::Composer,
                Focus::Composer => Focus::Sidebar,
            };
            return vec![];
        }
        match self.focus {
            Focus::Menu => self.menu_bar_key(k),
            Focus::Sidebar => self.sidebar_key(k),
            Focus::Messages => self.messages_key(k),
            Focus::Composer => self.composer_key(k),
        }
    }

    fn welcome_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let Phase::Welcome(w) = &mut self.phase else {
            return vec![];
        };
        if w.waiting.is_some() || w.pending {
            if k.code == KeyCode::Esc {
                w.waiting = None;
                w.pending = false;
                return vec![Effect::CancelLogin];
            }
            if k.code == KeyCode::Enter
                && let Some((url, _)) = &w.waiting
            {
                return vec![Effect::OpenUrl(url.clone())];
            }
            return vec![];
        }
        if w.editing_server {
            match k.code {
                KeyCode::Enter | KeyCode::Esc => w.editing_server = false,
                _ => {
                    w.server.key(&k);
                }
            }
            return vec![];
        }
        match k.code {
            KeyCode::Up => w.sel = w.sel.saturating_sub(1),
            KeyCode::Down => w.sel = (w.sel + 1).min(2),
            KeyCode::Esc => return vec![Effect::Quit],
            KeyCode::Enter => return self.welcome_select(),
            _ => {}
        }
        vec![]
    }

    fn welcome_select(&mut self) -> Vec<Effect> {
        let Phase::Welcome(w) = &mut self.phase else {
            return vec![];
        };
        match w.sel {
            2 => {
                w.editing_server = true;
                vec![]
            }
            _ => {
                w.error = None;
                w.pending = true;
                vec![Effect::StartLogin {
                    server: w.server.text.trim().to_owned(),
                }]
            }
        }
    }

    fn menu_bar_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        match k.code {
            KeyCode::Left => {
                self.menu_sel = self.menu_sel.checked_sub(1).unwrap_or(MENUS.len() - 1)
            }
            KeyCode::Right => self.menu_sel = (self.menu_sel + 1) % MENUS.len(),
            KeyCode::Enter | KeyCode::Down => {
                self.menu_open = Some(self.menu_sel);
                self.menu_item = 0;
            }
            KeyCode::Esc => self.focus = Focus::Sidebar,
            _ => {}
        }
        vec![]
    }

    fn menu_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let Some(m) = self.menu_open else {
            return vec![];
        };
        let items = MENUS[m].1;
        match k.code {
            KeyCode::Up => {
                self.menu_item = self.menu_item.checked_sub(1).unwrap_or(items.len() - 1)
            }
            KeyCode::Down => self.menu_item = (self.menu_item + 1) % items.len(),
            KeyCode::Left => {
                self.menu_sel = m.checked_sub(1).unwrap_or(MENUS.len() - 1);
                self.menu_open = Some(self.menu_sel);
                self.menu_item = 0;
            }
            KeyCode::Right => {
                self.menu_sel = (m + 1) % MENUS.len();
                self.menu_open = Some(self.menu_sel);
                self.menu_item = 0;
            }
            KeyCode::Esc => self.menu_open = None,
            KeyCode::Enter => {
                let a = items[self.menu_item];
                self.menu_open = None;
                self.focus = Focus::Sidebar;
                return self.act(a);
            }
            _ => {}
        }
        vec![]
    }

    fn sidebar_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let rooms = self.sidebar_rooms();
        match k.code {
            KeyCode::Up if self.side_sel == 0 => self.focus = Focus::Menu,
            KeyCode::Up => self.side_sel -= 1,
            KeyCode::Down if self.side_sel + 1 < rooms.len() => self.side_sel += 1,
            KeyCode::Right if self.open.is_some() => self.focus = Focus::Messages,
            KeyCode::Enter => {
                if let Some(&i) = rooms.get(self.side_sel) {
                    return self.open_id(self.rooms[i].id.clone());
                }
            }
            KeyCode::Esc if self.scope.is_some() => {
                self.scope = None;
                self.side_sel = 0;
            }
            KeyCode::Esc => self.focus = Focus::Menu,
            _ => {}
        }
        vec![]
    }

    fn messages_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let n = self.messages().len();
        if n == 0 {
            if matches!(k.code, KeyCode::Left | KeyCode::Esc) {
                self.focus = Focus::Sidebar;
            } else if matches!(k.code, KeyCode::Down) {
                self.focus = Focus::Composer;
            }
            return vec![];
        }
        let sel = self.msg_sel.unwrap_or(n - 1);
        match k.code {
            KeyCode::Up if sel == 0 => {
                self.msg_sel = Some(0);
                if !self.at_start {
                    return vec![Effect::Core(Cmd::LoadOlder)];
                }
            }
            KeyCode::Up => self.msg_sel = Some(sel - 1),
            KeyCode::Down if sel + 1 >= n => {
                self.msg_sel = None;
                self.focus = Focus::Composer;
            }
            KeyCode::Down => self.msg_sel = Some(sel + 1),
            KeyCode::Left => self.focus = Focus::Sidebar,
            KeyCode::Enter => {
                self.msg_sel = Some(sel);
                self.modal = Some(Modal::Actions { sel: 0 });
            }
            KeyCode::Esc => {
                self.msg_sel = None;
                self.focus = Focus::Composer;
            }
            _ => {}
        }
        vec![]
    }

    fn composer_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        if self.open.is_none() {
            self.focus = Focus::Sidebar;
            return vec![];
        }
        match k.code {
            KeyCode::Enter if k.modifiers.contains(KeyModifiers::SHIFT) => {
                self.composer.insert('\n')
            }
            KeyCode::Enter => {
                if self.composer.is_empty() {
                    return vec![];
                }
                let body = self.composer.take();
                let cmd = match std::mem::replace(&mut self.compose, Compose::Normal) {
                    Compose::Normal => Cmd::Send { body },
                    Compose::Reply { to, .. } => Cmd::Reply { to, body },
                    Compose::Edit { item } => Cmd::Edit { item, body },
                };
                self.scroll = 0;
                return vec![Effect::Core(cmd)];
            }
            KeyCode::Esc if self.compose != Compose::Normal => {
                self.compose = Compose::Normal;
                self.composer.take();
            }
            KeyCode::Esc => self.focus = Focus::Sidebar,
            KeyCode::Up if self.composer.text.is_empty() || !self.composer.text.contains('\n') => {
                self.focus = Focus::Messages;
                let n = self.messages().len();
                self.msg_sel = n.checked_sub(1);
            }
            KeyCode::Left if self.composer.cursor == 0 => self.focus = Focus::Sidebar,
            KeyCode::PageUp => self.scroll = self.scroll.saturating_add(10),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(10),
            _ => {
                self.composer.key(&k);
            }
        }
        vec![]
    }

    fn modal_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let Some(modal) = self.modal.take() else {
            return vec![];
        };
        let mut keep = true;
        let mut effects = vec![];
        let modal = match modal {
            Modal::Switcher {
                mut filter,
                mut sel,
            } => {
                let rows: Vec<OwnedRoomId> = self
                    .switcher_rows(&filter.text)
                    .iter()
                    .map(|r| r.id.clone())
                    .collect();
                let page = self.page_size();
                match k.code {
                    KeyCode::Esc => keep = false,
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down if sel + 1 < rows.len() => sel += 1,
                    KeyCode::Left => sel = sel.saturating_sub(page),
                    KeyCode::Right => sel = (sel + page).min(rows.len().saturating_sub(1)),
                    KeyCode::Enter => {
                        keep = false;
                        if let Some(id) = rows.get(sel) {
                            effects = self.open_id(id.clone());
                        }
                    }
                    _ => {
                        if filter.key(&k) {
                            sel = 0;
                        }
                    }
                }
                Modal::Switcher { filter, sel }
            }
            Modal::Requests { mut sel } => {
                use pagr_core::directory::Answer;
                let rows = self.request_rows();
                let answer = |row: &ReqRow, a: Answer| match row {
                    ReqRow::Invite(room) => match a {
                        Answer::Accept => Cmd::Accept { room: room.clone() },
                        _ => Cmd::Decline { room: room.clone() },
                    },
                    ReqRow::Friend(id) => Cmd::AnswerFriend { id: *id, answer: a },
                };
                let pick = match k.code {
                    KeyCode::Esc => {
                        keep = false;
                        None
                    }
                    KeyCode::Up => {
                        sel = sel.saturating_sub(1);
                        None
                    }
                    KeyCode::Down if sel + 1 < rows.len() => {
                        sel += 1;
                        None
                    }
                    KeyCode::Enter | KeyCode::Char('a') => Some(Answer::Accept),
                    KeyCode::Char('d') | KeyCode::Delete | KeyCode::Backspace => {
                        Some(Answer::Decline)
                    }
                    // Block applies to friend requests; for invites it declines.
                    KeyCode::Char('b') => Some(Answer::Block),
                    _ => None,
                };
                if let (Some(a), Some(row)) = (pick, rows.get(sel)) {
                    effects.push(Effect::Core(answer(row, a)));
                    match row {
                        ReqRow::Invite(_) => {}
                        ReqRow::Friend(id) => self.friend_requests.retain(|r| r.id != *id),
                    }
                    keep = rows.len() > 1;
                    sel = sel.min(rows.len().saturating_sub(2));
                }
                Modal::Requests { sel }
            }
            Modal::Prompt {
                kind,
                mut input,
                error,
            } => {
                match k.code {
                    KeyCode::Esc => keep = false,
                    KeyCode::Enter if !input.is_empty() => {
                        keep = kind == PromptKind::Recover;
                        match self.submit_prompt(kind, input.text.trim().to_owned()) {
                            Ok(e) => effects = e,
                            Err(msg) => {
                                return {
                                    self.modal = Some(Modal::Prompt {
                                        kind,
                                        input,
                                        error: Some(msg),
                                    });
                                    vec![]
                                };
                            }
                        }
                    }
                    _ => {
                        input.key(&k);
                    }
                }
                Modal::Prompt { kind, input, error }
            }
            Modal::Actions { mut sel } => {
                let acts = [Action::Reply, Action::Edit, Action::React, Action::Delete];
                match k.code {
                    KeyCode::Esc => keep = false,
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down => sel = (sel + 1).min(acts.len() - 1),
                    KeyCode::Enter => {
                        keep = false;
                        effects = self.act(acts[sel]);
                        if self.modal.is_some() {
                            return effects;
                        }
                    }
                    _ => {}
                }
                Modal::Actions { sel }
            }
            Modal::React { mut sel } => {
                match k.code {
                    KeyCode::Esc => keep = false,
                    KeyCode::Left => sel = sel.saturating_sub(1),
                    KeyCode::Right => sel = (sel + 1).min(REACTIONS.len() - 1),
                    KeyCode::Enter => {
                        keep = false;
                        if let Some(m) = self.selected_message() {
                            effects.push(Effect::Core(Cmd::React {
                                item: m.id.clone(),
                                key: REACTIONS[sel].to_owned(),
                            }));
                        }
                    }
                    _ => {}
                }
                Modal::React { sel }
            }
            Modal::Members { mut sel } => {
                let n = self.members.as_ref().map_or(0, |m| m.members.len());
                match k.code {
                    KeyCode::Esc => keep = false,
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down if sel + 1 < n => sel += 1,
                    KeyCode::Enter if sel < n => {
                        keep = false;
                        self.member_pick = Some(sel);
                        self.modal = Some(Modal::MemberActions { sel: 0 });
                    }
                    _ => {}
                }
                Modal::Members { sel }
            }
            Modal::MemberActions { mut sel } => {
                let acts = self.member_actions();
                match k.code {
                    KeyCode::Esc => {
                        keep = false;
                        self.modal = Some(Modal::Members {
                            sel: self.member_pick.unwrap_or(0),
                        });
                    }
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down => sel = (sel + 1).min(acts.len() - 1),
                    KeyCode::Enter => {
                        keep = false;
                        if let Some(m) = self.picked_member().cloned() {
                            match acts[sel] {
                                "DIRECT MESSAGE" => {
                                    effects.push(Effect::Core(Cmd::StartDm { user: m.user_id }))
                                }
                                _ => {
                                    let source = self.members.as_ref().map(|ms| {
                                        ms.space.as_ref().map_or(ms.room.clone(), |s| s.0.clone())
                                    });
                                    if let Some(source) = source {
                                        self.role_target = Some((source, m.user_id.clone()));
                                        self.modal = Some(Modal::Prompt {
                                            kind: PromptKind::SetRole,
                                            input: Input::with(m.role.as_deref().unwrap_or("")),
                                            error: None,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
                Modal::MemberActions { sel }
            }
            Modal::Profile { mut sel } => {
                match k.code {
                    KeyCode::Esc => keep = false,
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down => sel = (sel + 1).min(2),
                    KeyCode::Enter if sel == 2 => {
                        self.status = Some("NEW CODE · THE OLD ONE STOPPED WORKING".to_owned());
                        effects.push(Effect::Core(Cmd::RollCode));
                    }
                    KeyCode::Enter => {
                        keep = false;
                        let (kind, prefill) = if sel == 0 {
                            (
                                PromptKind::SetName,
                                self.profile
                                    .as_ref()
                                    .and_then(|p| p.name.clone())
                                    .unwrap_or_default(),
                            )
                        } else {
                            (PromptKind::SetPhoto, String::new())
                        };
                        self.modal = Some(Modal::Prompt {
                            kind,
                            input: Input::with(&prefill),
                            error: None,
                        });
                    }
                    _ => {}
                }
                Modal::Profile { sel }
            }
            Modal::RecoverySetup => {
                match k.code {
                    KeyCode::Enter => {
                        keep = false;
                        effects.push(Effect::Core(Cmd::EnableRecovery));
                        self.status = Some("CREATING YOUR RECOVERY KEY…".to_owned());
                    }
                    KeyCode::Esc => {
                        keep = false;
                        self.status = Some("NO RECOVERY KEY YET · VIEW → RECOVERY KEY".to_owned());
                    }
                    _ => {}
                }
                Modal::RecoverySetup
            }
            Modal::RecoveryKey { key } => {
                // Only an explicit ↵ closes it: the key is shown once.
                if k.code == KeyCode::Enter {
                    keep = false;
                    self.status = Some("RECOVERY KEY SAVED".to_owned());
                }
                Modal::RecoveryKey { key }
            }
            m @ (Modal::Help | Modal::Notice { .. }) => {
                if matches!(k.code, KeyCode::Esc | KeyCode::Enter) {
                    keep = false;
                }
                m
            }
        };
        if keep && self.modal.is_none() {
            self.modal = Some(modal);
        }
        effects
    }

    fn submit_prompt(&mut self, kind: PromptKind, text: String) -> Result<Vec<Effect>, String> {
        let user =
            |s: &str| OwnedUserId::try_from(s).map_err(|_| "expected @name:server".to_owned());
        Ok(match kind {
            PromptKind::NewSpace => vec![Effect::Core(Cmd::CreateSpace { name: text })],
            PromptKind::NewChannel => {
                vec![Effect::Core(Cmd::CreateChannel {
                    name: text,
                    space: self.scope.clone(),
                })]
            }
            PromptKind::NewDm => vec![Effect::Core(Cmd::StartDm { user: user(&text)? })],
            PromptKind::Join => vec![Effect::Core(Cmd::Join { target: text })],
            PromptKind::Invite => {
                let room = self.open.clone().ok_or("open a room first")?;
                vec![Effect::Core(Cmd::Invite {
                    room,
                    user: user(&text)?,
                })]
            }
            PromptKind::Recover => vec![Effect::Core(Cmd::Recover { key: text })],
            PromptKind::SetName => vec![Effect::Core(Cmd::SetName { name: text })],
            PromptKind::AddFriend => {
                let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
                if digits.len() != 7 {
                    return Err("a friend code is 7 digits".to_owned());
                }
                vec![Effect::Core(Cmd::AddFriend { code: digits })]
            }
            PromptKind::SetPhoto => {
                let path = match text.strip_prefix("~/") {
                    Some(rest) => dirs_home().join(rest),
                    None => std::path::PathBuf::from(&text),
                };
                if !path.is_file() {
                    return Err(format!("no file at {}", path.display()));
                }
                self.status = Some("UPLOADING YOUR PHOTO…".to_owned());
                vec![Effect::Core(Cmd::SetPhoto { path })]
            }
            PromptKind::SetRole => {
                let (source, user) = self.role_target.take().ok_or("pick a member first")?;
                // Show it right away; the server confirms on the next sync.
                if let Some(m) = self.members.as_mut()
                    && let Some(member) = m.members.iter_mut().find(|m| m.user_id == user)
                {
                    member.role = Some(pagr_core::profiles::clip_role(&text));
                }
                vec![Effect::Core(Cmd::SetRole {
                    source,
                    user,
                    role: text,
                })]
            }
        })
    }

    pub fn page_size(&self) -> usize {
        8
    }

    fn prompt(&mut self, kind: PromptKind) {
        self.modal = Some(Modal::Prompt {
            kind,
            input: Input::default(),
            error: None,
        });
    }

    pub fn act(&mut self, a: Action) -> Vec<Effect> {
        match a {
            Action::NewSpace => self.prompt(PromptKind::NewSpace),
            Action::NewChannel => self.prompt(PromptKind::NewChannel),
            Action::NewDm => self.prompt(PromptKind::NewDm),
            Action::Join => self.prompt(PromptKind::Join),
            Action::Invite if self.open.is_some() => self.prompt(PromptKind::Invite),
            Action::Invite => self.status = Some("OPEN A ROOM TO INVITE PEOPLE TO IT".to_owned()),
            Action::Requests => {
                self.modal = Some(Modal::Requests { sel: 0 });
                return vec![Effect::Core(Cmd::FriendRequests)];
            }
            Action::AddFriend => self.prompt(PromptKind::AddFriend),
            Action::Leave => {
                if let Some(room) = self.open.take() {
                    self.entries.clear();
                    self.focus = Focus::Sidebar;
                    return vec![Effect::Core(Cmd::Leave { room })];
                }
            }
            Action::Logout => return vec![Effect::Logout { reason: None }],
            Action::Quit => return vec![Effect::Quit],
            Action::Reply => {
                if let Some(m) = self.selected_message()
                    && m.event_id.is_some()
                {
                    self.compose = Compose::Reply {
                        to: m.id.clone(),
                        preview: format!("{}: {}", m.sender_name, m.body.preview()),
                    };
                    self.focus = Focus::Composer;
                }
            }
            Action::Edit => {
                if let Some(m) = self.selected_message()
                    && m.own
                    && m.editable
                {
                    let id = m.id.clone();
                    let text = m.body.preview();
                    self.compose = Compose::Edit { item: id };
                    self.composer = Input::with(&text);
                    self.focus = Focus::Composer;
                } else {
                    self.status = Some("YOU CAN ONLY EDIT YOUR OWN MESSAGES".to_owned());
                }
            }
            Action::React => {
                if self.selected_message().is_some() {
                    self.modal = Some(Modal::React { sel: 0 });
                }
            }
            Action::Delete => {
                if let Some(m) = self.selected_message()
                    && m.own
                {
                    return vec![Effect::Core(Cmd::Delete { item: m.id.clone() })];
                }
                self.status = Some("YOU CAN ONLY DELETE YOUR OWN MESSAGES".to_owned());
            }
            Action::Jump => {
                self.modal = Some(Modal::Switcher {
                    filter: Input::default(),
                    sel: 0,
                })
            }
            Action::Theme => self.theme = self.theme.toggled(),
            Action::LoadOlder => return vec![Effect::Core(Cmd::LoadOlder)],
            Action::Call => {
                if let Some(id) = &self.open {
                    return vec![Effect::OpenUrl(format!(
                        "https://app.element.io/#/room/{id}"
                    ))];
                }
            }
            Action::RecoveryKey => match self.recovery {
                Recovery::Incomplete => self.prompt(PromptKind::Recover),
                Recovery::Enabled => {
                    self.modal = Some(Modal::Notice {
                        title: "RECOVERY KEY".to_owned(),
                        body: "Recovery is set up on this device.".to_owned(),
                    })
                }
                _ => self.modal = Some(Modal::RecoverySetup),
            },
            Action::Keys => self.modal = Some(Modal::Help),
            Action::Members => {
                if let Some(room) = self.open.clone() {
                    if self.members.as_ref().is_none_or(|m| m.room != room) {
                        self.members = None;
                    }
                    self.modal = Some(Modal::Members { sel: 0 });
                    return vec![Effect::Core(Cmd::Members { room })];
                }
                self.status = Some("OPEN A ROOM TO SEE WHO'S IN IT".to_owned());
            }
            Action::Profile => {
                self.modal = Some(Modal::Profile { sel: 0 });
                return vec![Effect::Core(Cmd::MyProfile), Effect::Core(Cmd::FriendCode)];
            }
        }
        vec![]
    }

    // ---- mouse ---------------------------------------------------------

    fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        self.hits
            .borrow()
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
            .map(|(_, h)| *h)
    }

    fn mouse(&mut self, m: MouseEvent) -> Vec<Effect> {
        match m.kind {
            MouseEventKind::ScrollUp => {
                self.scroll = self.scroll.saturating_add(3);
                return vec![];
            }
            MouseEventKind::ScrollDown => {
                self.scroll = self.scroll.saturating_sub(3);
                return vec![];
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return vec![],
        }
        let Some(hit) = self.hit_at(m.column, m.row) else {
            self.menu_open = None;
            return vec![];
        };
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        match hit {
            Hit::Menu(i) => {
                self.menu_open = if self.menu_open == Some(i) {
                    None
                } else {
                    Some(i)
                };
                self.menu_sel = i;
                self.menu_item = 0;
                vec![]
            }
            Hit::MenuItem(m, i) => {
                self.menu_open = None;
                self.act(MENUS[m].1[i])
            }
            Hit::Sidebar(pos) => {
                self.menu_open = None;
                self.side_sel = pos;
                self.focus = Focus::Sidebar;
                self.key(key(KeyCode::Enter))
            }
            Hit::Message(i) => {
                self.focus = Focus::Messages;
                if self.msg_sel == Some(i) {
                    self.modal = Some(Modal::Actions { sel: 0 });
                }
                self.msg_sel = Some(i);
                vec![]
            }
            Hit::Composer => {
                self.focus = Focus::Composer;
                vec![]
            }
            Hit::Row(i) => {
                match &mut self.modal {
                    Some(Modal::Switcher { sel, .. })
                    | Some(Modal::Requests { sel })
                    | Some(Modal::Actions { sel })
                    | Some(Modal::React { sel })
                    | Some(Modal::Members { sel })
                    | Some(Modal::MemberActions { sel })
                    | Some(Modal::Profile { sel }) => *sel = i,
                    _ => {}
                }
                if let Phase::Welcome(w) = &mut self.phase {
                    w.sel = i;
                }
                self.key(key(KeyCode::Enter))
            }
            Hit::Welcome(i) => {
                if let Phase::Welcome(w) = &mut self.phase {
                    w.sel = i;
                }
                self.key(key(KeyCode::Enter))
            }
            Hit::Act(a) => {
                self.menu_open = None;
                self.act(a)
            }
            Hit::Key(code) => self.key(key(code)),
        }
    }
}

fn dirs_home() -> std::path::PathBuf {
    std::env::var_os("HOME").map(Into::into).unwrap_or_default()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use pagr_core::matrix_sdk::ruma::{owned_event_id, owned_room_id, owned_user_id};
    use pagr_core::model::{Body, Reaction, ReplyPreview, SendState};

    pub fn room(id: &str, name: &str, kind: RoomKind, parents: &[&str]) -> RoomSummary {
        RoomSummary {
            id: OwnedRoomId::try_from(id).unwrap(),
            name: name.to_owned(),
            kind,
            membership: Membership::Joined,
            parents: parents
                .iter()
                .map(|p| OwnedRoomId::try_from(*p).unwrap())
                .collect(),
            unread: 0,
            mentions: 0,
            encrypted: kind != RoomKind::Space,
            inviter: None,
            avatar: None,
        }
    }

    /// A 64×64 test photo: a diagonal two-tone split, so half-blocks show shape.
    pub fn photo() -> image::DynamicImage {
        image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 64, |x, y| {
            if x > y {
                image::Rgb([30, 30, 30])
            } else {
                image::Rgb([220, 180, 140])
            }
        }))
    }

    pub fn members_fixture(app: &mut App) {
        use pagr_core::model::{Member, Members};
        let m = |id: &str, name: &str, role: Option<&str>, avatar: Option<&str>| Member {
            user_id: OwnedUserId::try_from(id).unwrap(),
            name: name.to_owned(),
            avatar: avatar.map(str::to_owned),
            role: role.map(str::to_owned),
        };
        app.members = Some(Members {
            room: app.open.clone().unwrap(),
            space: Some((owned_room_id!("!friends:pagr.chat"), "friends".to_owned())),
            members: vec![
                m(
                    "@arthur:pagr.chat",
                    "Arthur",
                    Some("Webmaster"),
                    Some("mxc://pagr.chat/arthur"),
                ),
                m("@ariadne:pagr.chat", "Ariadne", Some("Architect"), None),
                m(
                    "@alloc:pagr.chat",
                    "alloc",
                    None,
                    Some("mxc://pagr.chat/alloc"),
                ),
            ],
            can_set_roles: true,
        });
    }

    pub fn msg(n: u64, sender: &str, name: &str, body: &str, own: bool) -> Entry {
        Entry::Message(Message {
            id: ItemId::EventId(
                pagr_core::matrix_sdk::ruma::OwnedEventId::try_from(format!("$e{n}:pagr.test"))
                    .unwrap(),
            ),
            event_id: Some(
                pagr_core::matrix_sdk::ruma::OwnedEventId::try_from(format!("$e{n}:pagr.test"))
                    .unwrap(),
            ),
            sender: OwnedUserId::try_from(sender).unwrap(),
            sender_name: name.to_owned(),
            ts: 1_764_400_000_000 + n * 60_000,
            body: Body::Text(body.to_owned()),
            own,
            edited: false,
            editable: own,
            reply_to: None,
            reactions: vec![],
            send_state: SendState::Sent,
        })
    }

    /// A logged-in app with a server, channels, a DM and an open conversation.
    pub fn fixture() -> App {
        let mut app = App::new(Theme::light(), true);
        app.me = Some(owned_user_id!("@alloc:pagr.chat"));
        app.connected = true;
        app.recovery = Recovery::Enabled;
        let mut general = room(
            "!general:pagr.chat",
            "general",
            RoomKind::Channel,
            &["!friends:pagr.chat"],
        );
        general.unread = 2;
        let mut invite = room("!secret:pagr.chat", "secret plans", RoomKind::Channel, &[]);
        invite.membership = Membership::Invited;
        invite.inviter = Some("Ariadne".to_owned());
        app.rooms = vec![
            room("!friends:pagr.chat", "friends", RoomKind::Space, &[]),
            room("!work:pagr.chat", "work", RoomKind::Space, &[]),
            general,
            room(
                "!games:pagr.chat",
                "games",
                RoomKind::Channel,
                &["!friends:pagr.chat"],
            ),
            room(
                "!standup:pagr.chat",
                "standup",
                RoomKind::Channel,
                &["!work:pagr.chat"],
            ),
            room("!arthur:pagr.chat", "Arthur", RoomKind::Direct, &[]),
            invite,
        ];
        app.rooms.sort_by_key(|r| r.name.to_lowercase());
        if let Some(r) = app.rooms.iter_mut().find(|r| r.name == "Arthur") {
            r.avatar = Some("mxc://pagr.chat/arthur".into());
        }
        app.avatars
            .borrow_mut()
            .insert("mxc://pagr.chat/arthur", photo());
        app.avatars
            .borrow_mut()
            .insert("mxc://pagr.chat/alloc", photo());
        app.open = Some(owned_room_id!("!arthur:pagr.chat"));
        let mut reply = msg(4, "@arthur:pagr.chat", "Arthur", "Converge?", false);
        if let Entry::Message(m) = &mut reply {
            m.reply_to = Some(ReplyPreview {
                sender: "alloc".into(),
                body: "the projections converge".into(),
            });
        }
        let mut reacted = msg(
            3,
            "@alloc:pagr.chat",
            "alloc",
            "Because someone else is creating this world. The more you change things, the quicker the projections converge on you.",
            true,
        );
        if let Entry::Message(m) = &mut reacted {
            m.reactions = vec![Reaction {
                key: "👀".into(),
                count: 2,
                mine: false,
            }];
        }
        app.entries = vec![
            Entry::Day(1_764_400_000_000),
            msg(
                1,
                "@arthur:pagr.chat",
                "Arthur",
                "Why are they all looking at me?",
                false,
            ),
            reacted,
            reply,
            msg(5, "@alloc:pagr.chat", "alloc", "No. Just you.", true),
        ];
        app.at_start = true;
        app.focus = Focus::Composer;
        let _ = owned_event_id!("$x:pagr.test");
        app
    }

    pub fn key(code: KeyCode) -> Msg {
        Msg::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    pub fn ctrl(c: char) -> Msg {
        Msg::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    #[test]
    fn jump_opens_switcher_and_enter_opens_a_room() {
        let mut app = fixture();
        app.update(ctrl('k'));
        assert!(matches!(app.modal, Some(Modal::Switcher { .. })));
        // Servers come first: friends, work, then rooms by name.
        for c in "gen".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert_eq!(app.modal, None);
        assert_eq!(
            app.open.as_ref().map(|r| r.as_str()),
            Some("!general:pagr.chat")
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Core(Cmd::Open(_)))));
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn jumping_to_a_server_scopes_the_sidebar() {
        let mut app = fixture();
        app.update(ctrl('k'));
        app.update(key(KeyCode::Enter)); // first row: friends
        assert_eq!(
            app.scope.as_ref().map(|r| r.as_str()),
            Some("!friends:pagr.chat")
        );
        let names: Vec<_> = app
            .sidebar_rooms()
            .iter()
            .map(|&i| app.rooms[i].name.clone())
            .collect();
        assert_eq!(names, vec!["games", "general", "Arthur"]);
        app.focus = Focus::Sidebar;
        app.update(key(KeyCode::Esc));
        assert_eq!(app.scope, None);
    }

    #[test]
    fn composer_sends_replies_and_edits() {
        let mut app = fixture();
        for c in "hi".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert!(matches!(&fx[..], [Effect::Core(Cmd::Send { body })] if body == "hi"));

        // ↑ into messages, ↵ for actions, ↵ on REPLY.
        app.update(key(KeyCode::Up));
        assert_eq!(app.focus, Focus::Messages);
        app.update(key(KeyCode::Up)); // Arthur's "Converge?"
        app.update(key(KeyCode::Enter));
        assert!(matches!(app.modal, Some(Modal::Actions { .. })));
        app.update(key(KeyCode::Enter));
        assert!(matches!(app.compose, Compose::Reply { .. }));
        assert_eq!(app.focus, Focus::Composer);
        app.update(key(KeyCode::Char('y')));
        let fx = app.update(key(KeyCode::Enter));
        assert!(matches!(&fx[..], [Effect::Core(Cmd::Reply { .. })]));
        assert_eq!(app.compose, Compose::Normal);
    }

    #[test]
    fn menus_reach_every_action_with_arrows() {
        let mut app = fixture();
        app.update(key(KeyCode::F(10)));
        assert_eq!(app.focus, Focus::Menu);
        app.update(key(KeyCode::Enter)); // FILE
        assert_eq!(app.menu_open, Some(0));
        app.update(key(KeyCode::Down)); // NEW CHANNEL
        app.update(key(KeyCode::Enter));
        assert!(matches!(
            app.modal,
            Some(Modal::Prompt {
                kind: PromptKind::NewChannel,
                ..
            })
        ));
        for c in "lobby".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert!(
            matches!(&fx[..], [Effect::Core(Cmd::CreateChannel { name, .. })] if name == "lobby")
        );
    }

    #[test]
    fn requests_accept_with_enter() {
        let mut app = fixture();
        app.act(Action::Requests);
        let fx = app.update(key(KeyCode::Enter));
        assert!(
            matches!(&fx[..], [Effect::Core(Cmd::Accept { room })] if room.as_str() == "!secret:pagr.chat")
        );
    }

    #[test]
    fn recovery_key_only_closes_on_enter() {
        let mut app = fixture();
        app.update(Msg::Core(Event::RecoveryKey("EsTc abcd".into())));
        app.update(key(KeyCode::Esc));
        assert!(matches!(app.modal, Some(Modal::RecoveryKey { .. })));
        app.update(key(KeyCode::Enter));
        assert_eq!(app.modal, None);
    }

    #[test]
    fn welcome_starts_device_login() {
        let mut app = App::new(Theme::light(), false);
        let fx = app.update(key(KeyCode::Enter));
        assert_eq!(
            fx,
            vec![Effect::StartLogin {
                server: "matrix.org".into()
            }]
        );
        app.update(Msg::LoginCode {
            url: "https://x/link".into(),
            code: "4F7K".into(),
        });
        let fx = app.update(key(KeyCode::Esc));
        assert_eq!(fx, vec![Effect::CancelLogin]);
    }

    #[test]
    fn photos_are_requested_once() {
        let mut app = App::new(Theme::light(), true);
        let mut r = room("!a:pagr.chat", "a", RoomKind::Direct, &[]);
        r.avatar = Some("mxc://pagr.chat/a".into());
        let fx = app.update(Msg::Core(Event::Rooms(vec![r.clone()])));
        assert_eq!(
            fx,
            vec![Effect::Core(Cmd::FetchAvatar {
                mxc: "mxc://pagr.chat/a".into()
            })]
        );
        let fx = app.update(Msg::Core(Event::Rooms(vec![r])));
        assert!(fx.is_empty());
        app.update(Msg::Core(Event::Avatar {
            mxc: "mxc://pagr.chat/a".into(),
            bytes: vec![1, 2, 3],
        }));
        // Garbage bytes don't crash; the initial is shown instead.
        assert!(!app.avatars.borrow().has("mxc://pagr.chat/a"));
    }

    #[test]
    fn members_then_set_a_role() {
        let mut app = fixture();
        let fx = app.update(ctrl('p'));
        assert!(matches!(&fx[..], [Effect::Core(Cmd::Members { .. })]));
        members_fixture(&mut app);
        app.update(key(KeyCode::Down)); // Ariadne
        app.update(key(KeyCode::Enter));
        assert!(matches!(app.modal, Some(Modal::MemberActions { .. })));
        assert_eq!(app.member_actions(), vec!["DIRECT MESSAGE", "SET ROLE"]);
        app.update(key(KeyCode::Down));
        app.update(key(KeyCode::Enter));
        // Prefilled with the current role.
        assert!(
            matches!(&app.modal, Some(Modal::Prompt { kind: PromptKind::SetRole, input, .. }) if input.text == "Architect")
        );
        for _ in 0.."Architect".len() {
            app.update(key(KeyCode::Backspace));
        }
        for c in "Janitor".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert!(
            matches!(&fx[..], [Effect::Core(Cmd::SetRole { source, role, .. })]
            if source.as_str() == "!friends:pagr.chat" && role == "Janitor")
        );
        let ariadne = &app.members.as_ref().unwrap().members[1];
        assert_eq!(ariadne.role.as_deref(), Some("Janitor"));
    }

    #[test]
    fn profile_name_and_photo() {
        let mut app = fixture();
        let fx = app.act(Action::Profile);
        assert_eq!(
            fx,
            vec![Effect::Core(Cmd::MyProfile), Effect::Core(Cmd::FriendCode)]
        );
        app.update(Msg::Core(Event::Profile(pagr_core::model::Profile {
            user_id: owned_user_id!("@alloc:pagr.chat"),
            name: Some("alloc".into()),
            avatar: None,
        })));
        app.update(key(KeyCode::Enter)); // CHANGE NAME
        assert!(
            matches!(&app.modal, Some(Modal::Prompt { kind: PromptKind::SetName, input, .. }) if input.text == "alloc")
        );
        app.update(key(KeyCode::Char('!')));
        let fx = app.update(key(KeyCode::Enter));
        assert!(matches!(&fx[..], [Effect::Core(Cmd::SetName { name })] if name == "alloc!"));

        app.act(Action::Profile);
        app.update(key(KeyCode::Down));
        app.update(key(KeyCode::Enter)); // CHANGE PHOTO
        for c in "/no/such/file.jpg".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert!(fx.is_empty());
        assert!(matches!(
            &app.modal,
            Some(Modal::Prompt { error: Some(_), .. })
        ));
    }

    #[test]
    fn friend_codes_add_accept_block_roll() {
        use pagr_core::directory::{Answer, FriendRequest};
        let mut app = fixture();
        // Ready polls for friend requests.
        let fx = app.update(Msg::Core(Event::Ready {
            user_id: owned_user_id!("@alloc:pagr.chat"),
        }));
        assert!(fx.contains(&Effect::Core(Cmd::FriendRequests)));

        // ADD FRIEND takes 7 digits, spaces allowed.
        app.act(Action::AddFriend);
        for c in "123".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        assert!(app.update(key(KeyCode::Enter)).is_empty());
        assert!(matches!(
            &app.modal,
            Some(Modal::Prompt { error: Some(_), .. })
        ));
        for c in " 4567".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert_eq!(
            fx,
            vec![Effect::Core(Cmd::AddFriend {
                code: "1234567".into()
            })]
        );

        // REQUESTS lists the room invite, then friend requests.
        app.update(Msg::Core(Event::FriendRequests(vec![
            FriendRequest {
                id: 7,
                from: "@ariadne:pagr.chat".into(),
                created_at: 0,
            },
            FriendRequest {
                id: 8,
                from: "@saito:pagr.chat".into(),
                created_at: 0,
            },
        ])));
        app.act(Action::Requests);
        assert_eq!(app.request_rows().len(), 3);
        app.update(key(KeyCode::Down));
        let fx = app.update(key(KeyCode::Enter));
        assert_eq!(
            fx,
            vec![Effect::Core(Cmd::AnswerFriend {
                id: 7,
                answer: Answer::Accept
            })]
        );
        let fx = app.update(key(KeyCode::Char('b')));
        assert_eq!(
            fx,
            vec![Effect::Core(Cmd::AnswerFriend {
                id: 8,
                answer: Answer::Block
            })]
        );

        // NEW CODE in the profile.
        app.modal = None;
        app.act(Action::Profile);
        app.update(key(KeyCode::Down));
        app.update(key(KeyCode::Down));
        let fx = app.update(key(KeyCode::Enter));
        assert_eq!(fx, vec![Effect::Core(Cmd::RollCode)]);
        assert!(matches!(app.modal, Some(Modal::Profile { .. })));
    }

    #[test]
    fn a_dead_session_returns_to_welcome() {
        let mut app = fixture();
        let fx = app.update(Msg::Core(Event::SessionEnded));
        assert!(matches!(&fx[..], [Effect::Logout { reason: Some(_) }]));
        let app = App::logged_out(app.theme, Some("Your session ended. Log in again.".into()));
        assert!(matches!(&app.phase, Phase::Welcome(w) if w.error.is_some()));
    }

    #[test]
    fn bad_user_id_keeps_the_prompt_open_with_an_error() {
        let mut app = fixture();
        app.act(Action::NewDm);
        for c in "bob".chars() {
            app.update(key(KeyCode::Char(c)));
        }
        let fx = app.update(key(KeyCode::Enter));
        assert!(fx.is_empty());
        assert!(matches!(
            &app.modal,
            Some(Modal::Prompt { error: Some(_), .. })
        ));
    }
}
