//! Rendering. `render` draws the whole screen from `App` and records click
//! targets in `app.hits`.

pub mod chat;
pub mod modals;
pub mod people;
pub mod theme;
pub mod welcome;
pub mod widgets;

use crate::app::{Action, App, Focus, Hit, MENUS, Phase};
use crossterm::event::KeyCode;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;
use widgets::*;

/// Below this the app asks for a bigger window.
pub const MIN_W: u16 = 60;
pub const MIN_H: u16 = 20;
/// At or above this width the sidebar is shown.
pub const SIDEBAR_MIN_W: u16 = 100;
pub const SIDEBAR_W: u16 = 26;

pub fn render(app: &App, buf: &mut Buffer) {
    app.hits.borrow_mut().clear();
    let t = &app.theme;
    let area = buf.area;
    fill(buf, area, Style::new().bg(t.page));

    if area.width < MIN_W || area.height < MIN_H {
        too_small(app, buf);
        return;
    }

    match &app.phase {
        Phase::Welcome(w) => welcome::render(app, w, buf),
        Phase::Main => {
            let win = Rect::new(0, 0, area.width - 1, area.height - 2);
            window(buf, win, t);
            menu_bar(app, buf, win);
            chat::render(
                app,
                buf,
                Rect::new(win.x + 1, win.y + 2, win.width - 2, win.height - 3),
            );
            footer(app, buf, area.height - 1);
            if let Some(m) = app.menu_open {
                dropdown(app, buf, m);
            }
            if let Some(modal) = &app.modal {
                modals::render(app, modal, buf);
            }
        }
    }
}

pub fn hit(app: &App, r: Rect, h: Hit) {
    app.hits.borrow_mut().push((r, h));
}

fn too_small(app: &App, buf: &mut Buffer) {
    let t = &app.theme;
    let a = buf.area;
    let w = a.width.clamp(4, 30);
    let h = 5.min(a.height);
    let r = Rect::new(
        a.width.saturating_sub(w) / 2,
        a.height.saturating_sub(h) / 2,
        w,
        h,
    );
    window(buf, r, t);
    text(
        buf,
        r.x + 2,
        r.y + 1,
        "MAKE THE WINDOW",
        w.saturating_sub(4),
        bold(t.on_window()),
    );
    text(
        buf,
        r.x + 2,
        r.y + 2,
        "BIGGER",
        w.saturating_sub(4),
        bold(t.on_window()),
    );
    let need = format!("{MIN_W}×{MIN_H} or more");
    text(
        buf,
        r.x + 2,
        r.y + 3,
        &need,
        w.saturating_sub(4),
        t.muted_on_window(),
    );
}

/// Positions of the menu buttons, shared by the bar and its dropdowns.
fn menu_positions(win: Rect) -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    let mut x = win.x + 4;
    for (i, (label, _)) in MENUS.iter().enumerate() {
        let w = label.width() as u16 + 2;
        if i == MENUS.len() - 1 {
            out.push((win.right() - 2 - w, w));
        } else {
            out.push((x, w));
            x += w + 1;
        }
    }
    out
}

fn menu_bar(app: &App, buf: &mut Buffer, win: Rect) {
    let t = &app.theme;
    let y = win.y;
    text(buf, win.x + 2, y, "✶", 1, bold(t.on_window()));
    for (i, ((label, _), (x, w))) in MENUS.iter().zip(menu_positions(win)).enumerate() {
        let active = app.menu_open == Some(i) || (app.focus == Focus::Menu && app.menu_sel == i);
        button(buf, x, y, label, active, t);
        hit(app, Rect::new(x, y, w, 1), Hit::Menu(i));
    }
    // Who and whether we're online, left of HELP.
    let who = match (&app.me, app.connected) {
        (Some(me), true) => format!("{me} ●"),
        (Some(me), false) => format!("{me} ○ OFFLINE"),
        (None, _) => "CONNECTING…".to_owned(),
    };
    let help_x = menu_positions(win)
        .last()
        .map(|p| p.0)
        .unwrap_or(win.right());
    let ww = who.width() as u16;
    let after_menus = menu_positions(win)[MENUS.len() - 2].0 + 8;
    if help_x > ww + 2 && help_x - ww - 2 > after_menus {
        text(buf, help_x - ww - 2, y, &who, ww, t.muted_on_window());
    }
    hrule(buf, win.x + 1, y + 1, win.width - 2, "═", t.on_window());
}

fn dropdown(app: &App, buf: &mut Buffer, m: usize) {
    let t = &app.theme;
    let win = Rect::new(0, 0, buf.area.width - 1, buf.area.height - 2);
    let (x, _) = menu_positions(win)[m];
    let items = MENUS[m].1;
    let w = items
        .iter()
        .map(|a| a.label().width() + a.shortcut().width() + 4)
        .max()
        .unwrap_or(10) as u16
        + 2;
    let x = x.min(buf.area.width.saturating_sub(w + 2));
    let r = Rect::new(x, 1, w, items.len() as u16 + 2);
    window(buf, r, t);
    titled_box(buf, r, "", t);
    for (i, a) in items.iter().enumerate() {
        let y = r.y + 1 + i as u16;
        let row = Rect::new(r.x + 1, y, w - 2, 1);
        let style = if i == app.menu_item {
            t.selected()
        } else {
            t.on_window()
        };
        fill(buf, row, style);
        text(buf, row.x + 1, y, a.label(), row.width - 2, style);
        let sc = a.shortcut();
        if !sc.is_empty() {
            let sx = row.right() - 1 - sc.width() as u16;
            text(buf, sx, y, sc, sc.width() as u16, style);
        }
        hit(app, row, Hit::MenuItem(m, i));
    }
}

/// Key hints for the focused area, then the status line.
fn footer(app: &App, buf: &mut Buffer, y: u16) {
    let t = &app.theme;
    type K = (&'static str, &'static str, Hit);
    let keys: Vec<K> = match (app.menu_open.is_some(), app.focus) {
        (true, _) => vec![
            ("↑↓", "MOVE", Hit::Key(KeyCode::Down)),
            ("↵", "SELECT", Hit::Key(KeyCode::Enter)),
            ("ESC", "CLOSE", Hit::Key(KeyCode::Esc)),
        ],
        (_, Focus::Menu) => vec![
            ("←→", "MENU", Hit::Key(KeyCode::Right)),
            ("↵", "OPEN", Hit::Key(KeyCode::Enter)),
            ("ESC", "BACK", Hit::Key(KeyCode::Esc)),
        ],
        (_, Focus::Sidebar) => vec![
            ("↑↓", "MOVE", Hit::Key(KeyCode::Down)),
            ("↵", "OPEN", Hit::Key(KeyCode::Enter)),
            ("⌃K", "JUMP", Hit::Act(Action::Jump)),
            ("⌃N", "NEW", Hit::Act(Action::NewChannel)),
            ("F10", "MENU", Hit::Key(KeyCode::F(10))),
            ("⌃Q", "QUIT", Hit::Act(Action::Quit)),
        ],
        (_, Focus::Messages) => vec![
            ("↑↓", "MOVE", Hit::Key(KeyCode::Down)),
            ("↵", "ACTIONS", Hit::Key(KeyCode::Enter)),
            ("⌃R", "REPLY", Hit::Act(Action::Reply)),
            ("←", "ROOMS", Hit::Key(KeyCode::Left)),
            ("ESC", "BACK", Hit::Key(KeyCode::Esc)),
        ],
        (_, Focus::Composer) => vec![
            ("↵", "SEND", Hit::Key(KeyCode::Enter)),
            ("⌃K", "JUMP", Hit::Act(Action::Jump)),
            ("⌃G", "INVITE", Hit::Act(Action::Invite)),
            ("↑", "MESSAGES", Hit::Key(KeyCode::Up)),
            ("F10", "MENU", Hit::Key(KeyCode::F(10))),
            ("⌃Q", "QUIT", Hit::Act(Action::Quit)),
        ],
    };
    let keys = if app.modal.is_some() { vec![] } else { keys };
    let mut x = 0;
    for (k, label, h) in keys {
        let need = (k.width() + label.width() + 4) as u16;
        if x + need >= buf.area.width {
            break;
        }
        let w = key_button(buf, x, y, k, label, t);
        hit(app, Rect::new(x, y, w, 1), h);
        x += w + 1;
    }
    if let Some(s) = &app.status {
        let room = buf.area.width.saturating_sub(x + 1);
        if room > 8 {
            let s = clip(s, room as usize);
            let sx = buf.area.width - s.width() as u16;
            text(buf, sx, y, &s, room, Style::new().fg(t.muted).bg(t.page));
        }
    }
}

/// Day label like `29 NOV 2026`, in local time.
pub fn day_label(ts_ms: u64, offset_min: i32) -> String {
    let secs = (ts_ms / 1000) as i64 + offset_min as i64 * 60;
    match chrono::DateTime::from_timestamp(secs, 0) {
        Some(dt) => dt.format("%-d %b %Y").to_string().to_uppercase(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::*;
    use crate::app::{Modal, Msg};
    use crate::ui::theme::Theme;
    use ratatui::buffer::Buffer;

    fn draw(app: &App, w: u16, h: u16) -> String {
        let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
        render(app, &mut buf);
        let mut out = String::new();
        for y in 0..h {
            let mut line = String::new();
            let mut skip = 0;
            for x in 0..w {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let sym = buf[(x, y)].symbol();
                skip = sym.width().saturating_sub(1);
                line.push_str(sym);
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }

    fn both_sizes(name: &str, app: &mut App) {
        for (w, h) in [(80, 24), (160, 48)] {
            app.theme = Theme::light();
            let light = draw(app, w, h);
            insta::assert_snapshot!(format!("{name}_{w}x{h}"), light);
            // Same text in dark; colors are checked in `themes_differ_in_color`.
            app.theme = Theme::dark();
            assert_eq!(draw(app, w, h), light, "{name} {w}x{h} dark differs");
        }
        app.theme = Theme::light();
    }

    #[test]
    fn chat_screen() {
        let mut app = fixture();
        both_sizes("chat", &mut app);
    }

    #[test]
    fn switcher_screen() {
        let mut app = fixture();
        app.update(ctrl('k'));
        both_sizes("switcher", &mut app);
    }

    #[test]
    fn requests_screen() {
        let mut app = fixture();
        app.act(Action::Requests);
        both_sizes("requests", &mut app);
    }

    #[test]
    fn menu_dropdown() {
        let mut app = fixture();
        app.update(key(KeyCode::F(10)));
        app.update(key(KeyCode::Enter));
        both_sizes("menu", &mut app);
    }

    #[test]
    fn welcome_and_device_code() {
        let mut app = App::new(Theme::light(), false);
        both_sizes("welcome", &mut app);
        app.update(key(KeyCode::Enter));
        app.update(Msg::LoginCode {
            url: "https://account.matrix.org/link".into(),
            code: "4F7KQX".into(),
        });
        both_sizes("welcome_code", &mut app);
    }

    #[test]
    fn recovery_key_screen() {
        let mut app = fixture();
        app.modal = Some(Modal::RecoveryKey {
            key: "EsTc 9Jx2 hQ4m Lb7p Vr3k Nn8d Wz5t Ya6c Pq1s Fg2h Kk4j Mm7u".into(),
        });
        both_sizes("recovery_key", &mut app);
    }

    #[test]
    fn members_screen() {
        let mut app = fixture();
        app.update(ctrl('p'));
        members_fixture(&mut app);
        both_sizes("members", &mut app);
    }

    #[test]
    fn profile_screen() {
        let mut app = fixture();
        app.act(Action::Profile);
        app.update(Msg::Core(pagr_core::Event::Profile(
            pagr_core::model::Profile {
                user_id: pagr_core::matrix_sdk::ruma::owned_user_id!("@alloc:pagr.chat"),
                name: Some("alloc".into()),
                avatar: Some("mxc://pagr.chat/alloc".into()),
            },
        )));
        app.update(Msg::Core(pagr_core::Event::FriendCode("5343456".into())));
        both_sizes("profile", &mut app);
    }

    #[test]
    fn too_small_screen() {
        let app = fixture();
        insta::assert_snapshot!("too_small", draw(&app, 50, 16));
    }

    #[test]
    fn themes_differ_in_color() {
        let mut app = fixture();
        let mut a = Buffer::empty(Rect::new(0, 0, 80, 24));
        render(&app, &mut a);
        app.theme = Theme::dark();
        let mut b = Buffer::empty(Rect::new(0, 0, 80, 24));
        render(&app, &mut b);
        assert_ne!(a[(5, 5)].bg, b[(5, 5)].bg);
        assert_eq!(a[(5, 5)].bg, Theme::light().window);
        assert_eq!(b[(5, 5)].bg, Theme::dark().window);
    }

    #[test]
    fn clicks_map_to_the_same_actions_as_keys() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut app = fixture();
        let mut buf = Buffer::empty(Rect::new(0, 0, 160, 48));
        render(&app, &mut buf);
        // Click FILE in the menu bar.
        let file = app
            .hits
            .borrow()
            .iter()
            .find(|(_, h)| *h == Hit::Menu(0))
            .unwrap()
            .0;
        app.update(Msg::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: file.x,
            row: file.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.menu_open, Some(0));
        render(&app, &mut buf);
        let item = app
            .hits
            .borrow()
            .iter()
            .find(|(_, h)| {
                let requests = MENUS[0]
                    .1
                    .iter()
                    .position(|a| *a == Action::Requests)
                    .unwrap();
                *h == Hit::MenuItem(0, requests)
            })
            .unwrap()
            .0;
        app.update(Msg::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: item.x + 1,
            row: item.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(app.modal, Some(Modal::Requests { .. })));
    }
}
