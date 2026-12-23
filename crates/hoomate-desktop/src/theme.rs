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
    /// Times, counts and other small words.
    pub faint: Hsla,
    /// A card on the window: a decision, a list, the box.
    pub card: Hsla,
    pub accent: Hsla,
    /// Text on the accent.
    pub on_accent: Hsla,
    /// The selected row and selected text.
    pub selection: Hsla,
    pub amber: Hsla,
    pub amber_soft: Hsla,
    /// The edge of what waits on you, and its dot.
    pub amber_line: Hsla,
    /// The dot on what you have not seen.
    pub new: Hsla,
    pub green: Hsla,
    pub red: Hsla,
}

/// `a` with `part` of `b` in it, as CSS mixes colours.
pub fn mix(a: Hsla, b: Hsla, part: f32) -> Hsla {
    let (a, b) = (gpui::Rgba::from(a), gpui::Rgba::from(b));
    let m = |x: f32, y: f32| x + (y - x) * part;
    gpui::Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
    .into()
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

impl Theme {
    pub fn light() -> Theme {
        Theme {
            dark: false,
            bg: c(0xfdfcfa),
            panel: c(0xf6f4ef),
            surface: c(0xefece5),
            hover: c(0xebe8e1),
            border: c(0xe4e0d7),
            text: c(0x1c1d20),
            muted: c(0x6a6b72),
            faint: c(0x706f68),
            card: c(0xfffefc),
            accent: c(0x4b45c0),
            on_accent: c(0xffffff),
            selection: c(0xe9e7f6),
            amber: c(0xb45309),
            amber_soft: c(0xfef6e0),
            amber_line: c(0xc07a10),
            new: c(0x4b45c0),
            green: c(0x15803d),
            red: c(0xb91c1c),
        }
    }

    pub fn dark() -> Theme {
        Theme {
            dark: true,
            bg: c(0x18181b),
            panel: c(0x1d1d21),
            surface: c(0x242429),
            hover: c(0x2a2a30),
            border: c(0x303037),
            text: c(0xececef),
            muted: c(0x9d9da7),
            faint: c(0x93939d),
            card: c(0x1e1e22),
            accent: c(0xa5a0f5),
            on_accent: c(0x15132e),
            selection: c(0x2d2b45),
            amber: c(0xfbbf24),
            amber_soft: c(0x2e2310),
            amber_line: c(0xe3a33b),
            new: c(0xa5a0f5),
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
