//! Which host this app talks to: a saved pairing line, or the host on this laptop.

use std::path::PathBuf;

use hoomate_client::Pairing;

/// Where the pairing line is kept: `~/Library/Application Support/hoomate/pairing` on macOS,
/// `$XDG_CONFIG_HOME/hoomate/pairing` (or `~/.config/hoomate/pairing`) elsewhere.
pub fn file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support/hoomate")
    } else {
        match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            Some(x) => PathBuf::from(x).join("hoomate"),
            None => home?.join(".config/hoomate"),
        }
    };
    Some(dir.join("pairing"))
}

pub fn load() -> Option<Pairing> {
    let saved = file().and_then(|f| std::fs::read_to_string(f).ok());
    if let Some(p) = saved.and_then(|s| Pairing::parse(s.trim()).ok()) {
        return Some(p);
    }
    local()
}

pub fn save(p: &Pairing) -> std::io::Result<()> {
    let Some(f) = file() else {
        return Err(std::io::Error::other("HOME is not set"));
    };
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&f, p.to_line())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// The host on this laptop, when there is one: its token and the address it listens on.
fn local() -> Option<Pairing> {
    let home = match std::env::var_os("HOOMATE_HOME").filter(|h| !h.is_empty()) {
        Some(h) => PathBuf::from(h),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".hoomate"),
    };
    let token = std::fs::read_to_string(home.join("token")).ok()?;
    let listen = std::fs::read_to_string(home.join("config.json"))
        .ok()
        .and_then(|c| {
            let at = c.find("\"listen\"")?;
            let rest = &c[at + 8..];
            let start = rest.find('"')? + 1;
            let end = rest[start..].find('"')? + start;
            Some(rest[start..end].to_string())
        })
        .unwrap_or_else(|| format!("127.0.0.1:{}", hoomate_protocol::DEFAULT_PORT))
        .replace("0.0.0.0", "127.0.0.1");
    Pairing::parse(&format!("hoomate://{listen}?token={}", token.trim())).ok()
}
