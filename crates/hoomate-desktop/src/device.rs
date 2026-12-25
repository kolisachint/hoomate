//! Settings that belong to this Mac or Linux machine, not to the host: Notifications and
//! Appearance. They are kept next to the pairing line (`device.json`), so each machine can
//! differ.

use std::path::PathBuf;

use gpui::{App, Global, Pixels, px};
use hoomate_protocol::QuietHours;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    Small,
    #[default]
    Default,
    Large,
}

/// Which task changes show a system notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notify {
    pub needs_you: bool,
    /// Off unless the person asks for it. Under a new name: the old one was on by default, and in
    /// every saved file.
    #[serde(rename = "also_done")]
    pub done: bool,
    pub stopped: bool,
    pub started: bool,
    /// None: notifications any time.
    pub quiet: Option<QuietHours>,
    /// Minute of the day for the morning line in Home; None turns it off.
    pub morning: Option<u16>,
}

impl Notify {
    /// The hour the morning line in Home starts (it shows until noon); None: off.
    pub fn morning_hour(&self) -> Option<u8> {
        self.morning.map(|m| (m / 60).min(23) as u8)
    }
}

impl Default for Notify {
    fn default() -> Self {
        Notify {
            needs_you: true,
            done: false,
            stopped: true,
            started: false,
            quiet: Some(QuietHours::default()),
            morning: Some(8 * 60),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
    pub theme: ThemeChoice,
    /// 🔄 🙋 ⏸️ ✅ for task states; off: coloured dots.
    pub emoji_states: bool,
    pub show_tasks_in_sidebar: bool,
    pub density: Density,
    pub text_size: TextSize,
    pub notify: Notify,
    /// Settings › General › On open, show: an index into `hoomate_core::choices::OPEN_TO`.
    pub open_to: usize,
    /// The channel shown last, for "Where you were".
    pub last_channel: Option<String>,
    /// The sidebar's width as the person dragged it; none: `hoomate_core::panes::SIDEBAR`'s.
    pub sidebar_width: Option<u16>,
    /// The task or file pane's width beside the channel; none: the default.
    pub pane_width: Option<u16>,
    /// ⌘+ / ⌘− / ⌘0 (Ctrl elsewhere): the text size as a percent of the one chosen in
    /// Appearance, one of `hoomate_core::zoom::STEPS`.
    pub text_zoom: u16,
    /// The permissions the person doesn't want to hear about (`hoomate_core::needs::About::key`).
    /// Settings › Permissions still lists them.
    pub skipped: Vec<String>,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        DeviceSettings {
            theme: ThemeChoice::System,
            emoji_states: true,
            show_tasks_in_sidebar: true,
            density: Density::Comfortable,
            text_size: TextSize::Default,
            notify: Notify::default(),
            open_to: 0,
            last_channel: None,
            sidebar_width: None,
            pane_width: None,
            text_zoom: 100,
            skipped: Vec::new(),
        }
    }
}

impl Global for DeviceSettings {}

/// The ⌘+ / ⌘− scale of the whole window, as f32 bits: every size drawn with [`zpx`] follows it.
static UI_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// The scale ⌘+ / ⌘− chose for the whole window (1.0 is normal).
pub fn ui_scale() -> f32 {
    f32::from_bits(UI_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// A size that grows and shrinks with ⌘+ / ⌘−, like the text: buttons, bubbles, icons, gaps.
pub fn zpx(v: f32) -> Pixels {
    px(v * ui_scale())
}

/// Makes `s`'s zoom the window's scale; called whenever the settings change.
pub fn follow_zoom(s: &DeviceSettings) {
    UI_SCALE.store(s.zoom().to_bits(), std::sync::atomic::Ordering::Relaxed);
}

impl DeviceSettings {
    /// `device.json` beside the pairing line.
    pub fn file() -> Option<PathBuf> {
        crate::pairing::file().and_then(|f| f.parent().map(|d| d.join("device.json")))
    }

    pub fn load() -> DeviceSettings {
        Self::file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(f) = Self::file() else {
            return Err(std::io::Error::other("HOME is not set"));
        };
        if let Some(dir) = f.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = f.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, f)
    }

    /// The rem size: gpui's text_sm and text_xs scale with it.
    pub fn rem(&self) -> Pixels {
        let base = match self.text_size {
            TextSize::Small => 13.,
            TextSize::Default => 14.,
            TextSize::Large => 16.,
        };
        px(base * self.zoom())
    }

    /// The ⌘+ / ⌘− scale (1.0 is the size chosen in Appearance).
    pub fn zoom(&self) -> f32 {
        hoomate_core::zoom::checked(f32::from(self.text_zoom) / 100.)
    }

    /// Keeps a new scale from `hoomate_core::zoom`.
    pub fn set_zoom(&mut self, scale: f32) {
        self.text_zoom = (hoomate_core::zoom::checked(scale) * 100.).round() as u16;
    }

    /// The height of a sidebar row.
    pub fn row_height(&self) -> Pixels {
        match self.density {
            Density::Comfortable => px(28. * self.zoom()),
            Density::Compact => px(24. * self.zoom()),
        }
    }

    /// Changes the settings, saves them and redraws every window.
    pub fn update(cx: &mut App, f: impl FnOnce(&mut DeviceSettings)) {
        let mut s = cx.global::<DeviceSettings>().clone();
        f(&mut s);
        if let Err(e) = s.save() {
            eprintln!("hoomate-desktop: could not save the device settings: {e}");
        }
        follow_zoom(&s);
        cx.set_global(s);
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_spec_and_old_files_still_read() {
        let d = DeviceSettings::default();
        assert!(d.emoji_states && d.show_tasks_in_sidebar);
        assert_eq!((d.theme, d.density, d.text_size), Default::default());
        assert!(d.notify.needs_you && !d.notify.done && d.notify.stopped && !d.notify.started);
        assert_eq!(
            d.notify.quiet,
            Some(QuietHours {
                from: 22 * 60,
                to: 7 * 60
            })
        );
        assert_eq!(d.notify.morning, Some(8 * 60));
        assert_eq!(d.notify.morning_hour(), Some(8));
        let partial: DeviceSettings =
            serde_json::from_str(r#"{"density":"compact","notify":{"started":true}}"#).unwrap();
        assert_eq!(partial.density, Density::Compact);
        assert!(partial.notify.started && partial.notify.needs_you);
        assert!(partial.emoji_states);
        assert_eq!(partial.zoom(), 1.0);
    }

    #[test]
    fn the_text_zoom_scales_the_rem_and_odd_values_read_as_normal() {
        let mut d = DeviceSettings::default();
        assert_eq!(d.rem(), px(14.));
        d.set_zoom(hoomate_core::zoom::bigger(d.zoom()));
        assert_eq!(d.text_zoom, 110);
        assert_eq!(d.rem(), px(14. * 1.1));
        d.text_zoom = 333;
        assert_eq!(d.zoom(), 1.0);
    }
}
