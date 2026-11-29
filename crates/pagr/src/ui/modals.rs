//! Dialogs over the main screen: switcher, requests, prompts, actions,
//! reactions, recovery, help.

use super::hit;
use super::widgets::*;
use crate::app::{Action, App, Hit, Modal, REACTIONS};
use crossterm::event::KeyCode;
use pagr_core::model::RoomKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

/// A centered window with a titled box inside; returns the box's inner area.
pub fn dialog(app: &App, buf: &mut Buffer, w: u16, h: u16, title: &str) -> Rect {
    let t = &app.theme;
    let a = buf.area;
    let w = w.min(a.width.saturating_sub(4));
    let h = h.min(a.height.saturating_sub(3));
    let r = Rect::new(
        (a.width - w) / 2,
        (a.height.saturating_sub(h + 1)) / 2,
        w,
        h,
    );
    window(buf, r, t);
    let b = Rect::new(r.x + 2, r.y + 1, r.width - 4, r.height - 2);
    titled_box(buf, b, title, t);
    Rect::new(b.x + 2, b.y + 1, b.width - 4, b.height - 2)
}

/// Key buttons along the bottom row of a dialog: left group, right group.
pub fn buttons(
    app: &App,
    buf: &mut Buffer,
    inner: Rect,
    left: &[(&str, &str, Hit)],
    right: &[(&str, &str, Hit)],
) {
    let t = &app.theme;
    let y = inner.bottom() + 1;
    let mut x = inner.x - 2;
    for (k, l, h) in left {
        let w = key_button(buf, x, y, k, l, t);
        hit(app, Rect::new(x, y, w, 1), *h);
        x += w + 1;
    }
    let total: u16 = right
        .iter()
        .map(|(k, l, _)| (k.width() + l.width() + 4) as u16 + 1)
        .sum();
    let mut x = (inner.right() + 2).saturating_sub(total);
    for (k, l, h) in right {
        let w = key_button(buf, x, y, k, l, t);
        hit(app, Rect::new(x, y, w, 1), *h);
        x += w + 1;
    }
}

fn input_line(app: &App, buf: &mut Buffer, x: u16, y: u16, w: u16, s: &str, cursor: usize) {
    let t = &app.theme;
    let chars: Vec<char> = s.chars().collect();
    let cursor = cursor.min(chars.len());
    let before: String = chars[..cursor].iter().collect();
    let after: String = chars[cursor..].iter().collect();
    // Keep the cursor in view: show the tail of the text before it.
    let room = w.saturating_sub(2) as usize;
    let mut shown_before = before.clone();
    while shown_before.width() > room {
        shown_before.remove(0);
    }
    let n = text(buf, x, y, &shown_before, w, t.on_window());
    text(buf, x + n, y, "█", 1, t.on_window());
    text(
        buf,
        x + n + 1,
        y,
        &after,
        w.saturating_sub(n + 1),
        t.on_window(),
    );
}

pub fn render(app: &App, modal: &Modal, buf: &mut Buffer) {
    let t = &app.theme;
    let esc = || ("ESC", "EXIT", Hit::Key(KeyCode::Esc));
    match modal {
        Modal::Switcher { filter, sel } => {
            let rows = app.switcher_rows(&filter.text);
            let page = app.page_size();
            let pages = rows.len().div_ceil(page).max(1);
            let p = sel / page;
            let title = format!("JUMP [Page {} of {}]", p + 1, pages);
            let inner = dialog(app, buf, 72, page as u16 + 9, &title);
            text(buf, inner.x, inner.y, "FIND", 4, bold(t.on_window()));
            input_line(
                app,
                buf,
                inner.x + 6,
                inner.y,
                inner.width - 6,
                &filter.text,
                filter.cursor,
            );
            let hy = inner.y + 2;
            let cols = [
                (0, "NAME"),
                (inner.width.saturating_sub(26), "KIND"),
                (inner.width.saturating_sub(10), "UNREAD"),
            ];
            header_bar(buf, Rect::new(inner.x, hy, inner.width, 1), &cols, t);
            for (i, r) in rows.iter().enumerate().skip(p * page).take(page) {
                let y = hy + 1 + (i - p * page) as u16;
                let row = Rect::new(inner.x, y, inner.width, 1);
                let style = if i == *sel {
                    t.selected()
                } else {
                    t.on_window()
                };
                fill(buf, row, style);
                let (kind, name) = match r.kind {
                    RoomKind::Space => ("SERVER", r.name.clone()),
                    RoomKind::Channel => ("CHANNEL", format!("# {}", r.name)),
                    RoomKind::Direct => ("DIRECT", r.name.clone()),
                };
                text(buf, row.x, y, &name, cols[1].0.saturating_sub(2), style);
                text(buf, row.x + cols[1].0, y, kind, 10, style);
                if r.unread > 0 {
                    let s = if i == *sel {
                        style
                    } else {
                        Style::new().fg(t.ok).bg(t.window)
                    };
                    text(
                        buf,
                        row.x + cols[2].0,
                        y,
                        &format!("{} NEW", r.unread),
                        10,
                        bold(s),
                    );
                }
                hit(app, row, Hit::Row(i));
            }
            if rows.is_empty() {
                text(
                    buf,
                    inner.x,
                    hy + 1,
                    "Nothing matches.",
                    inner.width,
                    t.muted_on_window(),
                );
            }
            buttons(
                app,
                buf,
                inner,
                &[esc()],
                &[
                    ("←", "PREV", Hit::Key(KeyCode::Left)),
                    ("→", "NEXT", Hit::Key(KeyCode::Right)),
                ],
            );
        }
        Modal::Requests { sel } => {
            // Room invites first, then friend requests: (name, from) per row.
            let mut lines: Vec<(String, String)> = app
                .requests()
                .iter()
                .map(|r| {
                    (
                        r.name.clone(),
                        r.inviter.clone().unwrap_or_else(|| "?".to_owned()),
                    )
                })
                .collect();
            lines.extend(
                app.friend_requests
                    .iter()
                    .map(|f| (f.from.clone(), "FRIEND CODE".to_owned())),
            );
            let reqs = &lines;
            let inner = dialog(app, buf, 64, reqs.len().max(1) as u16 + 7, "REQUESTS");
            let cols = [(0, "NAME"), (inner.width / 2, "FROM")];
            header_bar(buf, Rect::new(inner.x, inner.y, inner.width, 1), &cols, t);
            for (i, (name, from)) in reqs.iter().enumerate() {
                let y = inner.y + 1 + i as u16;
                let row = Rect::new(inner.x, y, inner.width, 1);
                let style = if i == *sel {
                    t.selected()
                } else {
                    t.on_window()
                };
                fill(buf, row, style);
                text(buf, row.x, y, name, cols[1].0.saturating_sub(2), style);
                text(buf, row.x + cols[1].0, y, from, inner.width / 2, style);
                hit(app, row, Hit::Row(i));
            }
            if reqs.is_empty() {
                text(
                    buf,
                    inner.x,
                    inner.y + 1,
                    "No requests.",
                    inner.width,
                    t.muted_on_window(),
                );
            }
            buttons(
                app,
                buf,
                inner,
                &[esc()],
                &[
                    ("↵", "ACCEPT", Hit::Key(KeyCode::Enter)),
                    ("B", "BLOCK", Hit::Key(KeyCode::Char('b'))),
                    ("D", "DECLINE", Hit::Key(KeyCode::Char('d'))),
                ],
            );
        }
        Modal::Prompt { kind, input, error } => {
            let inner = dialog(app, buf, 60, 9, kind.title());
            text(
                buf,
                inner.x,
                inner.y,
                kind.label(),
                inner.width,
                bold(t.on_window()),
            );
            input_line(
                app,
                buf,
                inner.x,
                inner.y + 1,
                inner.width,
                &input.text,
                input.cursor,
            );
            if let Some(e) = error {
                text(
                    buf,
                    inner.x,
                    inner.y + 2,
                    e,
                    inner.width,
                    Style::new().fg(t.error).bg(t.window),
                );
            }
            buttons(
                app,
                buf,
                inner,
                &[("ESC", "CANCEL", Hit::Key(KeyCode::Esc))],
                &[("↵", "OK", Hit::Key(KeyCode::Enter))],
            );
        }
        Modal::Actions { sel } => {
            let acts = [Action::Reply, Action::Edit, Action::React, Action::Delete];
            let inner = dialog(app, buf, 36, acts.len() as u16 + 6, "MESSAGE");
            for (i, a) in acts.iter().enumerate() {
                let y = inner.y + i as u16;
                let row = Rect::new(inner.x, y, inner.width, 1);
                let style = if i == *sel {
                    t.selected()
                } else {
                    t.on_window()
                };
                fill(buf, row, style);
                text(buf, row.x + 1, y, a.label(), row.width - 2, style);
                hit(app, row, Hit::Row(i));
            }
            buttons(
                app,
                buf,
                inner,
                &[("ESC", "CLOSE", Hit::Key(KeyCode::Esc))],
                &[],
            );
        }
        Modal::React { sel } => {
            let inner = dialog(app, buf, 40, 6, "REACT");
            let mut x = inner.x;
            for (i, e) in REACTIONS.iter().enumerate() {
                let style = if i == *sel {
                    t.selected()
                } else {
                    t.on_window()
                };
                let cell = format!(" {e} ");
                let w = text(buf, x, inner.y, &cell, cell.width() as u16, style);
                hit(app, Rect::new(x, inner.y, w, 1), Hit::Row(i));
                x += w + 1;
            }
            buttons(
                app,
                buf,
                inner,
                &[("ESC", "CANCEL", Hit::Key(KeyCode::Esc))],
                &[("↵", "OK", Hit::Key(KeyCode::Enter))],
            );
        }
        Modal::Members { sel } => super::people::members(app, buf, *sel),
        Modal::MemberActions { sel } => super::people::member_actions(app, buf, *sel),
        Modal::Profile { sel } => super::people::profile(app, buf, *sel),
        Modal::RecoverySetup => {
            let inner = dialog(app, buf, 60, 10, "PROTECT YOUR MESSAGES");
            let body = "Create a recovery key. It's the only way to read your old encrypted messages on a new device.";
            for (i, line) in wrap(body, inner.width as usize).iter().enumerate() {
                text(
                    buf,
                    inner.x,
                    inner.y + i as u16,
                    line,
                    inner.width,
                    t.on_window(),
                );
            }
            buttons(
                app,
                buf,
                inner,
                &[("ESC", "LATER", Hit::Key(KeyCode::Esc))],
                &[("↵", "CREATE KEY", Hit::Key(KeyCode::Enter))],
            );
        }
        Modal::RecoveryKey { key } => {
            let inner = dialog(app, buf, 64, 12, "YOUR RECOVERY KEY");
            let note = "Save this somewhere safe, like a password manager. It's shown once.";
            let mut y = inner.y;
            for line in wrap(note, inner.width as usize) {
                text(buf, inner.x, y, &line, inner.width, t.on_window());
                y += 1;
            }
            y += 1;
            for line in wrap(key, inner.width as usize) {
                text(buf, inner.x, y, &line, inner.width, bold(t.on_window()));
                y += 1;
            }
            buttons(
                app,
                buf,
                inner,
                &[],
                &[("↵", "I SAVED IT", Hit::Key(KeyCode::Enter))],
            );
        }
        Modal::Help => {
            let keys = [
                ("↑ ↓", "move"),
                ("← →", "switch pane, change page"),
                ("↵", "open, send, select"),
                ("ESC", "back"),
                ("TAB", "next pane"),
                ("⌃K", "jump to any room or server"),
                ("⌃N", "new channel"),
                ("⌃G", "invite to this room"),
                ("⌃R", "reply"),
                ("⌃T", "light / dark"),
                ("F10", "menu"),
                ("⌃Q", "quit"),
            ];
            let inner = dialog(app, buf, 50, keys.len() as u16 + 6, "KEYS");
            for (i, (k, what)) in keys.iter().enumerate() {
                let y = inner.y + i as u16;
                text(buf, inner.x, y, k, 6, bold(t.on_window()));
                text(buf, inner.x + 8, y, what, inner.width - 8, t.on_window());
            }
            buttons(
                app,
                buf,
                inner,
                &[("ESC", "CLOSE", Hit::Key(KeyCode::Esc))],
                &[],
            );
        }
        Modal::Notice { title, body } => {
            let lines = wrap(body, 50);
            let inner = dialog(app, buf, 58, lines.len() as u16 + 6, title);
            for (i, line) in lines.iter().enumerate() {
                text(
                    buf,
                    inner.x,
                    inner.y + i as u16,
                    line,
                    inner.width,
                    t.on_window(),
                );
            }
            buttons(
                app,
                buf,
                inner,
                &[],
                &[("↵", "OK", Hit::Key(KeyCode::Enter))],
            );
        }
    }
}
