//! First run: log in or create an account, then the device code.

use super::hit;
use super::widgets::*;
use crate::app::{App, Hit, Welcome};
use crossterm::event::KeyCode;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

pub fn render(app: &App, w: &Welcome, buf: &mut Buffer) {
    let t = &app.theme;
    let a = buf.area;
    let ww = 56.min(a.width - 4);
    let wh = 15.min(a.height - 3);
    let r = Rect::new((a.width - ww) / 2, (a.height - wh - 1) / 2, ww, wh);
    window(buf, r, t);
    let b = Rect::new(r.x + 2, r.y + 1, r.width - 4, r.height - 2);
    titled_box(buf, b, "WELCOME TO PAGR", t);
    let x = b.x + 3;
    let iw = b.width - 6;
    let mut y = b.y + 2;

    text(buf, x, y, "✶ pagr", 6, bold(t.on_window()));
    text(
        buf,
        x + 8,
        y,
        "chat in the terminal",
        iw - 8,
        t.muted_on_window(),
    );
    y += 2;

    let keys: Vec<(&str, &str, Hit)>;
    if let Some((url, code)) = &w.waiting {
        text(
            buf,
            x,
            y,
            "Open this link on any device:",
            iw,
            t.on_window(),
        );
        y += 1;
        text(buf, x, y, url, iw, bold(t.on_window()));
        y += 2;
        text(buf, x, y, "CODE", 4, t.on_window());
        let spaced: String = code.chars().map(|c| format!("{c} ")).collect();
        text(
            buf,
            x + 6,
            y,
            spaced.trim_end(),
            iw - 6,
            bold(Style::new().fg(t.own_fg).bg(t.own_bg)),
        );
        y += 2;
        text(
            buf,
            x,
            y,
            "Waiting for you to approve…",
            iw,
            t.muted_on_window(),
        );
        keys = vec![
            ("↵", "OPEN LINK", Hit::Key(KeyCode::Enter)),
            ("ESC", "CANCEL", Hit::Key(KeyCode::Esc)),
        ];
    } else if w.pending {
        text(buf, x, y, "Connecting to", iw, t.on_window());
        text(
            buf,
            x + 14,
            y,
            w.server.text.trim(),
            iw - 14,
            bold(t.on_window()),
        );
        text(buf, x, y + 1, "…", iw, t.muted_on_window());
        keys = vec![("ESC", "CANCEL", Hit::Key(KeyCode::Esc))];
    } else {
        let items = ["LOG IN", "CREATE ACCOUNT", "SERVER"];
        for (i, label) in items.iter().enumerate() {
            let row = Rect::new(x, y, iw, 1);
            let selected = w.sel == i;
            let style = if selected {
                t.selected()
            } else {
                t.on_window()
            };
            fill(buf, row, style);
            let marker = if selected { "▸" } else { " " };
            text(buf, x + 1, y, marker, 1, style);
            text(buf, x + 3, y, label, 16, style);
            if i == 2 {
                if w.editing_server {
                    let s = format!("{}█", w.server.text);
                    text(buf, x + 12, y, &s, iw - 12, style);
                } else {
                    text(buf, x + 12, y, w.server.text.trim(), iw - 12, style);
                }
            }
            hit(app, row, Hit::Welcome(i));
            y += 1;
        }
        y += 1;
        let note = match w.sel {
            1 => "Opens your server in the browser. Choose Create account there.",
            2 => "Your server, e.g. matrix.org or pagr.chat.",
            _ => "Signs in through your browser. No password here.",
        };
        for line in wrap(note, iw as usize) {
            text(buf, x, y, &line, iw, t.muted_on_window());
            y += 1;
        }
        keys = vec![
            ("↑↓", "MOVE", Hit::Key(KeyCode::Down)),
            ("↵", "SELECT", Hit::Key(KeyCode::Enter)),
            ("ESC", "QUIT", Hit::Key(KeyCode::Esc)),
        ];
    }
    if let Some(e) = &w.error {
        text(
            buf,
            x,
            b.bottom() - 2,
            e,
            iw,
            Style::new().fg(t.error).bg(t.window),
        );
    }

    let mut kx = 0;
    let ky = a.height - 1;
    for (k, l, h) in keys {
        let kw = key_button(buf, kx, ky, k, l, t);
        hit(app, Rect::new(kx, ky, kw, 1), h);
        kx += kw + 1;
    }
}
