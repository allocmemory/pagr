//! Profile photos: which ones we have, which we've asked for, and drawing them
//! with the best protocol the terminal supports (kitty, iTerm2, sixel), or
//! half-blocks, or initials in a box.

use image::DynamicImage;
use image::imageops::FilterType;
use ratatui::buffer::Buffer;
use ratatui::layout::{Rect, Size};
use ratatui::style::Style;
use ratatui::widgets::Widget;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;
use ratatui_image::{Image, Resize};
use std::collections::{HashMap, HashSet};

pub struct Avatars {
    pub picker: Picker,
    images: HashMap<String, DynamicImage>,
    requested: HashSet<String>,
    /// Encoded for the terminal at a given cell size.
    protocols: HashMap<(String, u16, u16), Protocol>,
}

impl Avatars {
    pub fn new(picker: Picker) -> Self {
        Self {
            picker,
            images: HashMap::new(),
            requested: HashSet::new(),
            protocols: HashMap::new(),
        }
    }

    /// URIs not fetched or asked for yet; marks them asked for.
    pub fn wanted<'a>(&mut self, mxcs: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut out = Vec::new();
        for m in mxcs {
            if m.starts_with("mxc://") && self.requested.insert(m.to_owned()) {
                out.push(m.to_owned());
            }
        }
        out
    }

    /// Store downloaded bytes. Undecodable images just stay as initials.
    pub fn insert_bytes(&mut self, mxc: &str, bytes: &[u8]) {
        if let Ok(img) = image::load_from_memory(bytes) {
            self.insert(mxc, img);
        }
    }

    pub fn insert(&mut self, mxc: &str, img: DynamicImage) {
        self.protocols.retain(|(k, _, _), _| k != mxc);
        self.requested.insert(mxc.to_owned());
        self.images.insert(mxc.to_owned(), img);
    }

    #[cfg(test)]
    pub fn has(&self, mxc: &str) -> bool {
        self.images.contains_key(mxc)
    }

    /// Draw a photo filling `area`, or the initial of `name` if there's none.
    pub fn draw(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        mxc: Option<&str>,
        name: &str,
        bg: Style,
        fg: Style,
    ) {
        let area = area.intersection(buf.area);
        if area.is_empty() {
            return;
        }
        if let Some(mxc) = mxc
            && let Some(img) = self.images.get(mxc)
        {
            let key = (mxc.to_owned(), area.width, area.height);
            if !self.protocols.contains_key(&key) {
                // Crop to fill the cells exactly, so faces aren't letterboxed.
                let font = self.picker.font_size();
                let (pw, ph) = (
                    area.width as u32 * font.width as u32,
                    area.height as u32 * font.height as u32,
                );
                let filled = img.resize_to_fill(pw.max(1), ph.max(1), FilterType::Triangle);
                if let Ok(p) = self.picker.new_protocol(
                    filled,
                    Size::new(area.width, area.height),
                    Resize::Fit(None),
                ) {
                    self.protocols.insert(key.clone(), p);
                }
            }
            if let Some(p) = self.protocols.get(&key) {
                Image::new(p).render(area, buf);
                return;
            }
        }
        initials(buf, area, name, bg, fg);
    }
}

/// A gray square with the first letter of the name in the middle.
pub fn initials(buf: &mut Buffer, area: Rect, name: &str, bg: Style, fg: Style) {
    crate::ui::widgets::fill(buf, area, bg);
    let letter: String = name
        .trim_start_matches(['#', '@', '!'])
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    if !letter.is_empty() {
        let x = area.x + area.width.saturating_sub(1) / 2;
        let y = area.y + area.height.saturating_sub(1) / 2;
        buf.set_string(x, y, &letter, fg);
    }
}
