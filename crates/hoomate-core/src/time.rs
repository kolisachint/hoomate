//! Short relative times for rows and messages.

/// "now" under a minute, then "5m", "2h", "3d", "4w".
pub fn ago(then_ms: i64, now_ms: i64) -> String {
    let s = (now_ms - then_ms).max(0) / 1000;
    match s {
        0..60 => "now".to_string(),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        86_400..604_800 => format!("{}d", s / 86_400),
        _ => format!("{}w", s / 604_800),
    }
}

#[cfg(test)]
mod tests {
    use super::ago;

    #[test]
    fn steps() {
        let m = 60_000;
        assert_eq!(ago(0, 59_999), "now");
        assert_eq!(ago(0, 5 * m), "5m");
        assert_eq!(ago(0, 125 * m), "2h");
        assert_eq!(ago(0, 3 * 24 * 60 * m), "3d");
        assert_eq!(ago(0, 15 * 24 * 60 * m), "2w");
        assert_eq!(ago(10, 0), "now");
    }
}
