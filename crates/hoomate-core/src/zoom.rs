//! Text size in the desktop apps: ⌘+ / ⌘− / ⌘0 on the Mac, Ctrl + / Ctrl − / Ctrl 0 elsewhere.
//! The scale multiplies the window's base text size; it steps through [`STEPS`] and is kept on
//! the device.

/// The sizes the keys step through, as a share of the normal size.
pub const STEPS: [f32; 9] = [0.75, 0.85, 0.9, 1.0, 1.1, 1.25, 1.4, 1.6, 1.8];

/// The normal size.
pub const NORMAL: f32 = 1.0;

/// The next size up (the largest stays).
pub fn bigger(scale: f32) -> f32 {
    STEPS
        .iter()
        .copied()
        .find(|s| *s > scale + 0.001)
        .unwrap_or(STEPS[STEPS.len() - 1])
}

/// The next size down (the smallest stays).
pub fn smaller(scale: f32) -> f32 {
    STEPS
        .iter()
        .rev()
        .copied()
        .find(|s| *s < scale - 0.001)
        .unwrap_or(STEPS[0])
}

/// A scale read back from the device's settings: one of [`STEPS`], else normal.
pub fn checked(scale: f32) -> f32 {
    STEPS
        .iter()
        .copied()
        .find(|s| (s - scale).abs() < 0.001)
        .unwrap_or(NORMAL)
}

/// "110%": shown for a moment after a change.
pub fn label(scale: f32) -> String {
    format!("Text size {}%", (scale * 100.0).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_up_and_down_and_stops_at_the_ends() {
        assert_eq!(bigger(1.0), 1.1);
        assert_eq!(smaller(1.0), 0.9);
        assert_eq!(bigger(1.8), 1.8);
        assert_eq!(smaller(0.75), 0.75);
        assert_eq!(bigger(smaller(1.0)), 1.0);
    }

    #[test]
    fn odd_values_read_as_normal() {
        assert_eq!(checked(1.25), 1.25);
        assert_eq!(checked(3.0), NORMAL);
        assert_eq!(label(1.1), "Text size 110%");
    }
}
