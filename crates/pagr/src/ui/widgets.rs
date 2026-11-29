//! Drawing helpers for the look: windows with shadows, titled boxes, header
//! bars, key buttons. All of them draw straight into a ratatui Buffer.

use super::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Fill a rect with one style.
pub fn fill(buf: &mut Buffer, area: Rect, style: Style) {
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_symbol(" ").set_style(style);
            }
        }
    }
}

/// Text clipped to `max` columns, with an ellipsis when it doesn't fit.
pub fn clip(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw > max.saturating_sub(1) {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

/// Write text at (x, y), clipped to `max` columns. Returns the width written.
pub fn text(buf: &mut Buffer, x: u16, y: u16, s: &str, max: u16, style: Style) -> u16 {
    if y >= buf.area.bottom() || x >= buf.area.right() {
        return 0;
    }
    let max = max.min(buf.area.right() - x);
    let s = clip(s, max as usize);
    buf.set_stringn(x, y, &s, max as usize, style);
    s.width() as u16
}

/// A window: body color plus a drop shadow 1 right, 1 down.
pub fn window(buf: &mut Buffer, area: Rect, t: &Theme) {
    let shadow = Rect::new(area.x + 1, area.y + 1, area.width, area.height);
    fill(
        buf,
        shadow.intersection(buf.area),
        Style::new().bg(t.shadow),
    );
    fill(buf, area, t.on_window());
}

/// A square box with the title set into the top border: `┌─ TITLE ───┐`.
pub fn titled_box(buf: &mut Buffer, area: Rect, title: &str, t: &Theme) {
    if area.width < 4 || area.height < 2 {
        return;
    }
    let style = t.on_window();
    let (l, r, top, bot) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
    for x in l..=r {
        set(buf, x, top, "─", style);
        set(buf, x, bot, "─", style);
    }
    for y in top..=bot {
        set(buf, l, y, "│", style);
        set(buf, r, y, "│", style);
    }
    set(buf, l, top, "┌", style);
    set(buf, r, top, "┐", style);
    set(buf, l, bot, "└", style);
    set(buf, r, bot, "┘", style);
    if !title.is_empty() {
        let label = format!(" {title} ");
        text(buf, l + 2, top, &label, area.width.saturating_sub(4), style);
    }
}

fn set(buf: &mut Buffer, x: u16, y: u16, sym: &str, style: Style) {
    if let Some(c) = buf.cell_mut((x, y)) {
        c.set_symbol(sym).set_style(style);
    }
}

/// A horizontal rule across `area.width` at row `y`.
pub fn hrule(buf: &mut Buffer, x: u16, y: u16, width: u16, sym: &str, style: Style) {
    for i in 0..width {
        set(buf, x + i, y, sym, style);
    }
}

/// A vertical rule.
pub fn vrule(buf: &mut Buffer, x: u16, y: u16, height: u16, sym: &str, style: Style) {
    for i in 0..height {
        set(buf, x, y + i, sym, style);
    }
}

/// Gray header bar with column titles at the given x offsets.
pub fn header_bar(buf: &mut Buffer, area: Rect, cols: &[(u16, &str)], t: &Theme) {
    let style = Style::new().fg(t.header_fg).bg(t.header_bg);
    fill(buf, Rect::new(area.x, area.y, area.width, 1), style);
    for (dx, title) in cols {
        if *dx < area.width {
            text(buf, area.x + dx, area.y, title, area.width - dx, style);
        }
    }
}

/// A key hint: `[ESC][EXIT]`. Returns its width.
pub fn key_button(buf: &mut Buffer, x: u16, y: u16, key: &str, label: &str, t: &Theme) -> u16 {
    let key_style = Style::new().fg(t.text).bg(t.key_bg);
    let label_style = Style::new().fg(t.text).bg(t.button_bg);
    let k = format!(" {key} ");
    let l = format!(" {label} ");
    let mut w = text(buf, x, y, &k, k.width() as u16, key_style);
    w += text(buf, x + w, y, &l, l.width() as u16, label_style);
    w
}

/// A flat button like `[ FILE ]` in the menu bar. Returns its width.
pub fn button(buf: &mut Buffer, x: u16, y: u16, label: &str, active: bool, t: &Theme) -> u16 {
    let style = if active {
        t.selected()
    } else {
        Style::new().fg(t.text).bg(t.button_bg)
    };
    let l = format!(" {label} ");
    text(buf, x, y, &l, l.width() as u16, style)
}

/// An avatar block: a filled square, `w` cols × `h` rows.
pub fn avatar(buf: &mut Buffer, x: u16, y: u16, w: u16, h: u16, t: &Theme) {
    fill(
        buf,
        Rect::new(x, y, w, h).intersection(buf.area),
        Style::new().bg(t.avatar),
    );
}

/// Word-wrap to `width` columns. Long words are split.
pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        let mut w = 0;
        for word in para.split(' ') {
            let ww = word.width();
            if w > 0 && w + 1 + ww > width {
                lines.push(std::mem::take(&mut line));
                w = 0;
            }
            if ww > width {
                // Hard-split a word longer than the line.
                for ch in word.chars() {
                    let cw = ch.width().unwrap_or(0);
                    if w + cw > width {
                        lines.push(std::mem::take(&mut line));
                        w = 0;
                    }
                    line.push(ch);
                    w += cw;
                }
                continue;
            }
            if w > 0 {
                line.push(' ');
                w += 1;
            }
            line.push_str(word);
            w += ww;
        }
        lines.push(line);
    }
    lines
}

pub fn bold(style: Style) -> Style {
    style.add_modifier(Modifier::BOLD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_words_and_splits_long_ones() {
        assert_eq!(
            wrap("the quick brown fox", 9),
            vec!["the quick", "brown fox"]
        );
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\nb", 10), vec!["a", "b"]);
    }

    #[test]
    fn clips_with_ellipsis() {
        assert_eq!(clip("general", 10), "general");
        assert_eq!(clip("general-chat", 6), "gener…");
    }
}
