//! Color tokens. Light is the default; dark mirrors it.

use ratatui::style::{Color, Modifier, Style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub mode: Mode,
    /// Behind every window.
    pub page: Color,
    /// Window body.
    pub window: Color,
    /// Drop shadow, 1 column right and 1 row down.
    pub shadow: Color,
    pub text: Color,
    pub muted: Color,
    /// Table header bar.
    pub header_bg: Color,
    pub header_fg: Color,
    /// Key-hint buttons: the key part and the label part.
    pub key_bg: Color,
    pub button_bg: Color,
    /// Your own messages.
    pub own_bg: Color,
    pub own_fg: Color,
    /// Status words like ACTIVE, ENCRYPTED.
    pub ok: Color,
    pub error: Color,
    pub avatar: Color,
}

impl Theme {
    pub fn light() -> Self {
        Self {
            mode: Mode::Light,
            page: Color::Rgb(0xff, 0xff, 0xff),
            window: Color::Rgb(0xe4, 0xe4, 0xe4),
            shadow: Color::Rgb(0xa8, 0xa8, 0xa8),
            text: Color::Rgb(0x00, 0x00, 0x00),
            muted: Color::Rgb(0x6c, 0x6c, 0x6c),
            header_bg: Color::Rgb(0x4e, 0x4e, 0x4e),
            header_fg: Color::Rgb(0xff, 0xff, 0xff),
            key_bg: Color::Rgb(0xa8, 0xa8, 0xa8),
            button_bg: Color::Rgb(0xc6, 0xc6, 0xc6),
            own_bg: Color::Rgb(0x4d, 0xff, 0x4d),
            own_fg: Color::Rgb(0x00, 0x00, 0x00),
            ok: Color::Rgb(0x00, 0xa0, 0x00),
            error: Color::Rgb(0xd7, 0x00, 0x00),
            avatar: Color::Rgb(0x9e, 0x9e, 0x9e),
        }
    }

    pub fn dark() -> Self {
        Self {
            mode: Mode::Dark,
            page: Color::Rgb(0x00, 0x00, 0x00),
            window: Color::Rgb(0x3a, 0x3a, 0x3a),
            shadow: Color::Rgb(0x26, 0x26, 0x26),
            text: Color::Rgb(0xff, 0xff, 0xff),
            muted: Color::Rgb(0xa8, 0xa8, 0xa8),
            header_bg: Color::Rgb(0x58, 0x58, 0x58),
            header_fg: Color::Rgb(0xff, 0xff, 0xff),
            key_bg: Color::Rgb(0x26, 0x26, 0x26),
            button_bg: Color::Rgb(0x4e, 0x4e, 0x4e),
            own_bg: Color::Rgb(0x00, 0xff, 0x00),
            own_fg: Color::Rgb(0x00, 0x00, 0x00),
            ok: Color::Rgb(0x00, 0xff, 0x00),
            error: Color::Rgb(0xff, 0x5f, 0x5f),
            avatar: Color::Rgb(0x6c, 0x6c, 0x6c),
        }
    }

    pub fn toggled(self) -> Self {
        match self.mode {
            Mode::Light => Self::dark(),
            Mode::Dark => Self::light(),
        }
    }

    pub fn on_window(&self) -> Style {
        Style::new().fg(self.text).bg(self.window)
    }

    pub fn muted_on_window(&self) -> Style {
        Style::new().fg(self.muted).bg(self.window)
    }

    /// Selected row: inverted.
    pub fn selected(&self) -> Style {
        Style::new()
            .fg(self.window)
            .bg(self.text)
            .add_modifier(Modifier::BOLD)
    }
}
