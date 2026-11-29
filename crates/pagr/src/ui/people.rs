//! People: the members list (photo strip, then photo + NAME + role) and your
//! own profile.

use super::modals::{buttons, dialog};
use super::{hit, widgets::*};
use crate::app::{App, Hit};
use crossterm::event::KeyCode;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

/// List avatars are 4×2 cells; profile photos 8×4 (spec).
pub const LIST_AV: (u16, u16) = (4, 2);
pub const PROFILE_AV: (u16, u16) = (8, 4);

fn avatar_styles(app: &App) -> (Style, Style) {
    let t = &app.theme;
    (
        Style::new().bg(t.avatar),
        Style::new().fg(t.window).bg(t.avatar),
    )
}

pub fn members(app: &App, buf: &mut Buffer, sel: usize) {
    let t = &app.theme;
    let mut title = match app.members.as_ref().and_then(|m| m.space.as_ref()) {
        Some((_, name)) => format!("MEMBERS · {}", name.to_uppercase()),
        None => "MEMBERS".to_owned(),
    };
    if let Some(m) = &app.members {
        title.push_str(&format!(" · {}", m.members.len()));
    }
    let h = buf.area.height.saturating_sub(4).min(40);
    let inner = dialog(app, buf, 64, h, &title);
    let Some(ms) = &app.members else {
        text(
            buf,
            inner.x,
            inner.y,
            "Loading…",
            inner.width,
            t.muted_on_window(),
        );
        buttons(
            app,
            buf,
            inner,
            &[("ESC", "CLOSE", Hit::Key(KeyCode::Esc))],
            &[],
        );
        return;
    };
    let (bg, fg) = avatar_styles(app);
    let mut av = app.avatars.borrow_mut();

    // Photo strip across the top.
    let mut x = inner.x;
    for m in &ms.members {
        if x + LIST_AV.0 > inner.right() {
            break;
        }
        av.draw(
            buf,
            Rect::new(x, inner.y, LIST_AV.0, LIST_AV.1),
            m.avatar.as_deref(),
            &m.name,
            bg,
            fg,
        );
        x += LIST_AV.0;
    }

    // Then one row per person: photo, NAME, role.
    let list_top = inner.y + LIST_AV.1 + 1;
    let per_page = ((inner.bottom().saturating_sub(list_top)) / LIST_AV.1).max(1) as usize;
    let first = (sel / per_page) * per_page;
    for (i, m) in ms.members.iter().enumerate().skip(first).take(per_page) {
        let y = list_top + ((i - first) as u16) * LIST_AV.1;
        let row = Rect::new(inner.x, y, inner.width, LIST_AV.1);
        let style = if i == sel {
            t.selected()
        } else {
            t.on_window()
        };
        fill(
            buf,
            Rect::new(row.x + LIST_AV.0, y, row.width - LIST_AV.0, LIST_AV.1),
            style,
        );
        av.draw(
            buf,
            Rect::new(row.x, y, LIST_AV.0, LIST_AV.1),
            m.avatar.as_deref(),
            &m.name,
            bg,
            fg,
        );
        text(
            buf,
            row.x + LIST_AV.0 + 1,
            y,
            &m.name.to_uppercase(),
            row.width - LIST_AV.0 - 2,
            style,
        );
        let role = m.role.clone().unwrap_or_else(|| m.user_id.to_string());
        let role_style = if i == sel || m.role.is_some() {
            style
        } else {
            style.fg(t.muted)
        };
        text(
            buf,
            row.x + LIST_AV.0 + 1,
            y + 1,
            &role,
            row.width - LIST_AV.0 - 2,
            role_style,
        );
        hit(app, row, Hit::Row(i));
    }
    drop(av);
    buttons(
        app,
        buf,
        inner,
        &[("ESC", "CLOSE", Hit::Key(KeyCode::Esc))],
        &[("↵", "ACTIONS", Hit::Key(KeyCode::Enter))],
    );
}

pub fn member_actions(app: &App, buf: &mut Buffer, sel: usize) {
    let t = &app.theme;
    let name = app
        .picked_member()
        .map(|m| m.name.to_uppercase())
        .unwrap_or_default();
    let acts = app.member_actions();
    let inner = dialog(app, buf, 40, acts.len() as u16 + 6, &name);
    for (i, a) in acts.iter().enumerate() {
        let y = inner.y + i as u16;
        let row = Rect::new(inner.x, y, inner.width, 1);
        let style = if i == sel {
            t.selected()
        } else {
            t.on_window()
        };
        fill(buf, row, style);
        text(buf, row.x + 1, y, a, row.width - 2, style);
        hit(app, row, Hit::Row(i));
    }
    buttons(
        app,
        buf,
        inner,
        &[("ESC", "BACK", Hit::Key(KeyCode::Esc))],
        &[],
    );
}

pub fn profile(app: &App, buf: &mut Buffer, sel: usize) {
    let t = &app.theme;
    let inner = dialog(app, buf, 60, 14, "YOUR PROFILE");
    let (bg, fg) = avatar_styles(app);
    let (name, avatar, uid) = match &app.profile {
        Some(p) => (
            p.name.clone().unwrap_or_default(),
            p.avatar.clone(),
            p.user_id.to_string(),
        ),
        None => (
            String::new(),
            None,
            app.me.as_ref().map(|m| m.to_string()).unwrap_or_default(),
        ),
    };
    app.avatars.borrow_mut().draw(
        buf,
        Rect::new(inner.x, inner.y, PROFILE_AV.0, PROFILE_AV.1),
        avatar.as_deref(),
        if name.is_empty() { &uid } else { &name },
        bg,
        fg,
    );
    let tx = inner.x + PROFILE_AV.0 + 2;
    let tw = inner.width.saturating_sub(PROFILE_AV.0 + 2);
    let shown = if name.is_empty() {
        "NO NAME YET".to_owned()
    } else {
        name.to_uppercase()
    };
    text(buf, tx, inner.y, &shown, tw, bold(t.on_window()));
    text(buf, tx, inner.y + 1, &uid, tw, t.muted_on_window());

    let code = match app.friend_code.as_deref() {
        None => "…".to_owned(),
        Some("") => "— this server has no friend codes".to_owned(),
        Some(c) if c.len() == 7 => format!("{} {}", &c[..3], &c[3..]),
        Some(c) => c.to_owned(),
    };
    text(buf, tx, inner.y + 3, "CODE", 4, bold(t.on_window()));
    text(
        buf,
        tx + 6,
        inner.y + 3,
        &code,
        tw.saturating_sub(6),
        Style::new().fg(t.own_fg).bg(t.own_bg),
    );

    let items = ["CHANGE NAME", "CHANGE PHOTO", "NEW CODE"];
    for (i, label) in items.iter().enumerate() {
        let y = inner.y + PROFILE_AV.1 + 1 + i as u16;
        let row = Rect::new(inner.x, y, inner.width, 1);
        let style = if i == sel {
            t.selected()
        } else {
            t.on_window()
        };
        fill(buf, row, style);
        text(buf, row.x + 1, y, label, row.width - 2, style);
        hit(app, row, Hit::Row(i));
    }
    buttons(
        app,
        buf,
        inner,
        &[("ESC", "CLOSE", Hit::Key(KeyCode::Esc))],
        &[("↵", "SELECT", Hit::Key(KeyCode::Enter))],
    );
}
