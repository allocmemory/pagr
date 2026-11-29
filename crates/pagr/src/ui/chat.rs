//! The main screen: sidebar, double rule, messages, composer.

use super::widgets::*;
use super::{SIDEBAR_MIN_W, SIDEBAR_W, day_label, hit};
use crate::app::{Action, App, Compose, Focus, Hit, Side};
use pagr_core::model::{Body, Entry, Message, RoomKind, SendState};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

pub fn render(app: &App, buf: &mut Buffer, area: Rect) {
    let t = &app.theme;
    let show_sidebar = buf.area.width >= SIDEBAR_MIN_W;
    let pane = if show_sidebar {
        sidebar(app, buf, Rect::new(area.x, area.y, SIDEBAR_W, area.height));
        vrule(
            buf,
            area.x + SIDEBAR_W + 1,
            area.y,
            area.height,
            "║",
            t.on_window(),
        );
        let x = area.x + SIDEBAR_W + 3;
        Rect::new(x, area.y, area.right().saturating_sub(x + 1), area.height)
    } else {
        Rect::new(
            area.x + 1,
            area.y,
            area.width.saturating_sub(2),
            area.height,
        )
    };
    conversation(app, buf, pane);
}

fn sidebar(app: &App, buf: &mut Buffer, area: Rect) {
    let t = &app.theme;
    let mut y = area.y;
    let mut pos = 0;
    let bottom = area.bottom();
    let open = app.open.as_ref();
    for line in app.sidebar() {
        if y >= bottom {
            break;
        }
        match line {
            Side::Header(title) => {
                if y > area.y {
                    y += 1;
                }
                text(
                    buf,
                    area.x + 1,
                    y,
                    &title,
                    area.width - 1,
                    bold(t.muted_on_window()),
                );
                y += 1;
            }
            Side::Room(i) => {
                if y + 1 >= bottom {
                    break;
                }
                let r = &app.rooms[i];
                let row = Rect::new(area.x, y, area.width, 2);
                let selected = app.focus == Focus::Sidebar && app.side_sel == pos;
                let is_open = open == Some(&r.id);
                let style = if selected {
                    t.selected()
                } else if is_open {
                    Style::new().fg(t.text).bg(t.button_bg)
                } else {
                    t.on_window()
                };
                fill(buf, Rect::new(row.x + 6, y, row.width - 6, 2), style);
                app.avatars.borrow_mut().draw(
                    buf,
                    Rect::new(row.x + 1, y, 4, 2),
                    r.avatar.as_deref(),
                    &r.name,
                    Style::new().bg(t.avatar),
                    Style::new().fg(t.window).bg(t.avatar),
                );
                let name = match r.kind {
                    RoomKind::Channel => format!("# {}", r.name),
                    _ => r.name.clone(),
                };
                let name_style = if r.unread > 0 && !selected {
                    bold(style)
                } else {
                    style
                };
                text(buf, row.x + 6, y, &name, row.width - 7, name_style);
                let sub = if r.mentions > 0 {
                    format!("{} mention(s)", r.mentions)
                } else if r.unread > 0 {
                    format!("{} new", r.unread)
                } else if r.kind == RoomKind::Direct {
                    "direct".to_owned()
                } else {
                    String::new()
                };
                let sub_style = if selected { style } else { style.fg(t.muted) };
                text(buf, row.x + 6, y + 1, &sub, row.width - 7, sub_style);
                hit(app, row, Hit::Sidebar(pos));
                pos += 1;
                y += 3;
            }
        }
    }
    if pos == 0 && y + 2 < bottom {
        text(
            buf,
            area.x + 1,
            y + 1,
            "Nothing here yet.",
            area.width - 1,
            t.muted_on_window(),
        );
        text(
            buf,
            area.x + 1,
            y + 2,
            "⌃N new channel",
            area.width - 1,
            t.muted_on_window(),
        );
        text(
            buf,
            area.x + 1,
            y + 3,
            "⌃K jump anywhere",
            area.width - 1,
            t.muted_on_window(),
        );
    }
}

/// One rendered row of the message list.
struct Row {
    /// Which message it belongs to, for selection and clicks.
    msg: Option<usize>,
    cells: Vec<(u16, String, Style)>,
    /// Background fill for part of the row: (x offset, width, style).
    fill: Option<(u16, u16, Style)>,
}

fn conversation(app: &App, buf: &mut Buffer, area: Rect) {
    let t = &app.theme;
    let Some(room) = app.open_room() else {
        let msg = if app.rooms.is_empty() && !app.connected {
            "Connecting…"
        } else {
            "Pick a room on the left, or press ⌃K to jump."
        };
        text(
            buf,
            area.x,
            area.y + 1,
            msg,
            area.width,
            t.muted_on_window(),
        );
        return;
    };

    // Header: name, encryption, call button.
    let name = match room.kind {
        RoomKind::Channel => format!("# {}", room.name),
        _ => room.name.clone(),
    };
    let w = text(
        buf,
        area.x,
        area.y,
        &name,
        area.width.saturating_sub(24),
        bold(t.on_window()),
    );
    if room.encrypted {
        text(
            buf,
            area.x + w + 2,
            area.y,
            "░ ENCRYPTED",
            11,
            Style::new().fg(t.ok).bg(t.window),
        );
    }
    let call = "[ CALL ]";
    let cx = area.right().saturating_sub(call.width() as u16);
    text(buf, cx, area.y, call, call.width() as u16, t.on_window());
    hit(
        app,
        Rect::new(cx, area.y, call.width() as u16, 1),
        Hit::Act(Action::Call),
    );

    // Composer at the bottom: label + one input line.
    let input_y = area.bottom() - 1;
    let label_y = input_y - 1;
    let label = match &app.compose {
        Compose::Normal => "Message".to_owned(),
        Compose::Reply { preview, .. } => format!("Reply to {preview}   ESC CANCEL"),
        Compose::Edit { .. } => "Edit message   ESC CANCEL".to_owned(),
    };
    text(buf, area.x, label_y, &label, area.width, t.on_window());
    composer(app, buf, Rect::new(area.x, input_y, area.width, 1));
    hit(
        app,
        Rect::new(area.x, label_y, area.width, 2),
        Hit::Composer,
    );

    let list = Rect::new(
        area.x,
        area.y + 2,
        area.width,
        label_y.saturating_sub(area.y + 3),
    );
    messages(app, buf, list);
}

fn composer(app: &App, buf: &mut Buffer, area: Rect) {
    let t = &app.theme;
    let shown: String = app.composer.text.replace('\n', "⏎");
    let chars: Vec<char> = shown.chars().collect();
    let cursor = app.composer.cursor.min(chars.len());
    let width = area.width.saturating_sub(1) as usize;
    // Keep the cursor in view.
    let mut start = 0;
    while chars[start..cursor].iter().collect::<String>().width() > width {
        start += 1;
    }
    let before: String = chars[start..cursor].iter().collect();
    let after: String = chars[cursor..].iter().collect();
    let w = text(buf, area.x, area.y, &before, area.width, t.on_window());
    if app.focus == Focus::Composer {
        text(buf, area.x + w, area.y, "█", 1, t.on_window());
        text(
            buf,
            area.x + w + 1,
            area.y,
            &after,
            area.width.saturating_sub(w + 1),
            t.on_window(),
        );
    } else {
        text(
            buf,
            area.x + w,
            area.y,
            &after,
            area.width.saturating_sub(w),
            t.on_window(),
        );
    }
}

fn messages(app: &App, buf: &mut Buffer, area: Rect) {
    let t = &app.theme;
    if area.height == 0 || area.width < 10 {
        return;
    }
    let rows = layout(app, area.width);
    let h = area.height as usize;
    let total = rows.len();

    // Bottom of the visible window, in rows.
    let mut bottom = total.saturating_sub(app.scroll as usize).max(h.min(total));
    if let Some(sel) = app.msg_sel.filter(|_| app.focus == Focus::Messages) {
        let first = rows.iter().position(|r| r.msg == Some(sel));
        let last = rows.iter().rposition(|r| r.msg == Some(sel));
        if let (Some(first), Some(last)) = (first, last) {
            if last + 1 > bottom {
                bottom = last + 1;
            }
            if first < bottom.saturating_sub(h) {
                bottom = (first + h).min(total);
            }
        }
    }
    let top = bottom.saturating_sub(h);
    // Anchor short conversations to the bottom, like a chat.
    let y0 = area.y + (h - (bottom - top)) as u16;

    for (i, row) in rows[top..bottom].iter().enumerate() {
        let y = y0 + i as u16;
        let selected = app.focus == Focus::Messages && row.msg.is_some() && row.msg == app.msg_sel;
        if let Some((dx, w, style)) = row.fill {
            fill(buf, Rect::new(area.x + dx, y, w, 1), style);
        }
        for (dx, s, style) in &row.cells {
            text(
                buf,
                area.x + dx,
                y,
                s,
                area.width.saturating_sub(*dx),
                *style,
            );
        }
        if selected {
            text(buf, area.x, y, "▌", 1, t.on_window());
        }
        if let Some(m) = row.msg {
            hit(app, Rect::new(area.x, y, area.width, 1), Hit::Message(m));
        }
    }
}

/// Lay out every entry into rows at this width.
fn layout(app: &App, width: u16) -> Vec<Row> {
    let t = &app.theme;
    let mut rows = Vec::new();
    let mut msg_index = 0;
    let mut last_sender: Option<String> = None;
    let blank = |msg| Row {
        msg,
        cells: vec![],
        fill: None,
    };
    if app.at_start {
        rows.push(Row {
            msg: None,
            cells: vec![(
                2,
                "Start of the conversation.".to_owned(),
                t.muted_on_window(),
            )],
            fill: None,
        });
        rows.push(blank(None));
    }
    for entry in &app.entries {
        match entry {
            Entry::Day(ts) => {
                let label = format!("── {} ──", day_label(*ts, app.utc_offset_min));
                let x = width.saturating_sub(label.width() as u16) / 2;
                rows.push(Row {
                    msg: None,
                    cells: vec![(x, label, t.muted_on_window())],
                    fill: None,
                });
                rows.push(blank(None));
                last_sender = None;
            }
            Entry::ReadMarker => {
                let label = "── NEW ──".to_owned();
                let x = width.saturating_sub(label.width() as u16) / 2;
                rows.push(Row {
                    msg: None,
                    cells: vec![(x, label, Style::new().fg(t.error).bg(t.window))],
                    fill: None,
                });
            }
            Entry::Message(m) => {
                let same = last_sender.as_deref() == Some(m.sender.as_str());
                if !same && !rows.is_empty() {
                    rows.push(blank(None));
                }
                if m.own {
                    own_message(&mut rows, m, msg_index, width, app);
                } else {
                    other_message(&mut rows, m, msg_index, width, !same, app);
                }
                last_sender = Some(m.sender.to_string());
                msg_index += 1;
            }
        }
    }
    rows
}

fn body_style(m: &Message, app: &App, base: Style) -> Style {
    let t = &app.theme;
    match m.body {
        Body::Undecryptable(_) | Body::Redacted | Body::State(_) | Body::Unsupported(_) => {
            base.fg(t.muted)
        }
        _ => base,
    }
}

fn body_text(m: &Message) -> String {
    match &m.body {
        Body::Undecryptable(why) => format!("[can't decrypt: {why}]"),
        other => other.preview(),
    }
}

fn status_suffix(m: &Message) -> &'static str {
    match m.send_state {
        SendState::Sending => " · SENDING",
        SendState::Failed => " · FAILED",
        SendState::Sent if m.edited => " · edited",
        SendState::Sent => "",
    }
}

fn reactions_line(m: &Message) -> Option<String> {
    if m.reactions.is_empty() {
        return None;
    }
    Some(
        m.reactions
            .iter()
            .map(|r| format!("{} {}", r.key, r.count))
            .collect::<Vec<_>>()
            .join("  "),
    )
}

fn other_message(rows: &mut Vec<Row>, m: &Message, i: usize, width: u16, header: bool, app: &App) {
    let t = &app.theme;
    let indent = 2;
    if header {
        rows.push(Row {
            msg: Some(i),
            cells: vec![(indent, m.sender_name.clone(), bold(t.on_window()))],
            fill: None,
        });
    }
    if let Some(r) = &m.reply_to {
        let line = format!("↳ {}: {}", r.sender, r.body);
        rows.push(Row {
            msg: Some(i),
            cells: vec![(
                indent,
                clip(&line, width.saturating_sub(indent) as usize),
                t.muted_on_window(),
            )],
            fill: None,
        });
    }
    let body = format!("{}{}", body_text(m), status_suffix(m));
    let max = (width.saturating_sub(indent + 4) as usize).min(72);
    for line in wrap(&body, max) {
        rows.push(Row {
            msg: Some(i),
            cells: vec![(indent, line, body_style(m, app, t.on_window()))],
            fill: None,
        });
    }
    if let Some(r) = reactions_line(m) {
        rows.push(Row {
            msg: Some(i),
            cells: vec![(indent, r, t.muted_on_window())],
            fill: None,
        });
    }
}

fn own_message(rows: &mut Vec<Row>, m: &Message, i: usize, width: u16, app: &App) {
    let t = &app.theme;
    let bubble = Style::new().fg(t.own_fg).bg(t.own_bg);
    let max_inner = ((width as usize) * 3 / 5).clamp(10, 60);
    let body = body_text(m);
    let lines = wrap(&body, max_inner);
    let inner = lines.iter().map(|l| l.width()).max().unwrap_or(0).max(1);
    // Bubble = 1 pad + text + 1 pad, then the tip column.
    let bw = inner as u16 + 2;
    let x = width.saturating_sub(bw + 2);
    if let Some(r) = &m.reply_to {
        let line = clip(&format!("↳ {}: {}", r.sender, r.body), max_inner);
        let rx = width.saturating_sub(line.width() as u16 + 2);
        rows.push(Row {
            msg: Some(i),
            cells: vec![(rx, line, t.muted_on_window())],
            fill: None,
        });
    }
    let n = lines.len();
    for (k, line) in lines.into_iter().enumerate() {
        // Right-align text inside the bubble, like the reference look.
        let lx = x + 1 + (inner - line.width()) as u16;
        let mut cells = vec![(lx, line, body_style(m, app, bubble))];
        if k == n - 1 {
            cells.push((
                x + bw,
                "▶".to_owned(),
                Style::new().fg(t.own_bg).bg(t.window),
            ));
        }
        rows.push(Row {
            msg: Some(i),
            cells,
            fill: Some((x, bw, bubble)),
        });
    }
    let suffix = status_suffix(m).trim_start_matches(" · ");
    let meta = match (reactions_line(m), suffix.is_empty()) {
        (Some(r), true) => Some(r),
        (Some(r), false) => Some(format!("{r}  {suffix}")),
        (None, false) => Some(suffix.to_owned()),
        (None, true) => None,
    };
    if let Some(meta) = meta {
        let mx = width.saturating_sub(meta.width() as u16 + 2);
        let style = if m.send_state == SendState::Failed {
            Style::new().fg(t.error).bg(t.window)
        } else {
            t.muted_on_window()
        };
        rows.push(Row {
            msg: Some(i),
            cells: vec![(mx, meta, style)],
            fill: None,
        });
    }
}
