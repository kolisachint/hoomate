//! Colours and sizes. One accent (indigo) for selection and the main action, one warning colour
//! (amber) for what waits on you, red only for what stops or declines. Spacing on a 4 px grid.

use gpui::{App, Hsla, Pixels, Window, WindowAppearance, rgb};

use crate::device::{DeviceSettings, ThemeChoice};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// The window behind everything.
    pub bg: Hsla,
    /// The sidebar.
    pub panel: Hsla,
    /// Cards: the ask box, the composer, a message from the worker.
    pub surface: Hsla,
    pub hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    /// Text on the accent.
    pub on_accent: Hsla,
    /// The selected row and selected text.
    pub selection: Hsla,
    pub amber: Hsla,
    pub amber_soft: Hsla,
    pub green: Hsla,
    pub red: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

impl Theme {
    pub fn light() -> Theme {
        Theme {
            dark: false,
            bg: c(0xffffff),
            panel: c(0xf6f6f8),
            surface: c(0xf4f4f7),
            hover: c(0xececf1),
            border: c(0xe3e3e8),
            text: c(0x18181b),
            muted: c(0x6b6b76),
            accent: c(0x4f46e5),
            on_accent: c(0xffffff),
            selection: c(0xe0e7ff),
            amber: c(0xb45309),
            amber_soft: c(0xfef3c7),
            green: c(0x15803d),
            red: c(0xb91c1c),
        }
    }

    pub fn dark() -> Theme {
        Theme {
            dark: true,
            bg: c(0x141416),
            panel: c(0x1b1b1f),
            surface: c(0x222227),
            hover: c(0x2a2a30),
            border: c(0x2e2e35),
            text: c(0xededf0),
            muted: c(0x9a9aa6),
            accent: c(0x818cf8),
            on_accent: c(0x0f0f23),
            selection: c(0x312e81),
            amber: c(0xfbbf24),
            amber_soft: c(0x3a2a0a),
            green: c(0x4ade80),
            red: c(0xf87171),
        }
    }

    /// The system's choice, unless `HOOMATE_THEME` says `light` or `dark`.
    pub fn for_appearance(a: WindowAppearance) -> Theme {
        match std::env::var("HOOMATE_THEME").as_deref() {
            Ok("dark") => return Theme::dark(),
            Ok("light") => return Theme::light(),
            _ => {}
        }
        match a {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Theme::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Theme::light(),
        }
    }

    /// Sizes go through here so they scale with ⌘+ / ⌘−.
    pub fn px(&self, v: f32) -> Pixels {
        crate::device::zpx(v)
    }
}

/// The theme for `window`: this machine's choice in Settings › Appearance, else the system's.
/// `HOOMATE_THEME` still wins, for screenshots.
pub fn current(window: &Window, cx: &App) -> Theme {
    if std::env::var("HOOMATE_THEME").is_err() {
        match cx.try_global::<DeviceSettings>().map(|d| d.theme) {
            Some(ThemeChoice::Light) => return Theme::light(),
            Some(ThemeChoice::Dark) => return Theme::dark(),
            _ => {}
        }
    }
    Theme::for_appearance(window.appearance())
}
