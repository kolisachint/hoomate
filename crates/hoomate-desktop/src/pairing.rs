//! Which host this app talks to: a saved pairing line, or the host on this machine.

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

/// A host, and whether it is this machine's own. Only that one is the app's to look after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paired {
    pub pairing: Pairing,
    pub own: bool,
}

pub fn load() -> Option<Paired> {
    let saved = file().and_then(|f| std::fs::read_to_string(f).ok());
    match saved.and_then(|s| Pairing::parse(s.trim()).ok()) {
        Some(p) => Some(paired(p)),
        None => own(),
    }
}

/// The host of a pairing line. The line of this machine's own host may hold its Tailscale address:
/// here the app goes straight to it, so it works without a network.
pub fn paired(p: Pairing) -> Paired {
    which(p, own())
}

fn which(p: Pairing, own: Option<Paired>) -> Paired {
    match own {
        Some(mut own) if own.pairing.token == p.token => {
            // A host before v0.1.23 answers on that address only.
            own.pairing.also = Some(p.addr).filter(|a| *a != own.pairing.addr);
            own
        }
        _ => Paired {
            pairing: p,
            own: false,
        },
    }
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

/// The host on this machine, when there is one: its token, and the port it listens on.
pub fn own() -> Option<Paired> {
    let home = match std::env::var_os("HOOMATE_HOME").filter(|h| !h.is_empty()) {
        Some(h) => PathBuf::from(h),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".hoomate"),
    };
    let token = std::fs::read_to_string(home.join("token")).ok()?;
    let config = std::fs::read_to_string(home.join("config.json")).unwrap_or_default();
    Some(Paired {
        pairing: Pairing {
            addr: format!("127.0.0.1:{}", port(&config)),
            token: Some(token.trim().to_string()).filter(|t| !t.is_empty())?,
            also: None,
        },
        own: true,
    })
}

/// The port in the host's config.json.
fn port(config: &str) -> u16 {
    serde_json::from_str::<serde_json::Value>(config)
        .ok()
        .and_then(|c| c["listen"].as_str()?.rsplit_once(':')?.1.parse().ok())
        .unwrap_or(hoomate_protocol::DEFAULT_PORT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(addr: &str, token: &str) -> Pairing {
        Pairing::parse(&format!("hoomate://{addr}?token={token}")).unwrap()
    }

    fn here() -> Option<Paired> {
        Some(Paired {
            pairing: line("127.0.0.1:7466", "mine"),
            own: true,
        })
    }

    #[test]
    fn this_machines_own_host_needs_no_tailscale() {
        let p = which(line("100.64.0.1:7466", "mine"), here());
        assert!(p.own);
        assert_eq!(p.pairing.addr, "127.0.0.1:7466");
        assert_eq!(p.pairing.also.as_deref(), Some("100.64.0.1:7466"));
        assert_eq!(
            which(line("127.0.0.1:7466", "mine"), here()),
            here().unwrap()
        );
    }

    #[test]
    fn another_machine_stays_another_machine() {
        let there = line("100.64.0.2:7466", "theirs");
        for own in [here(), None] {
            let p = which(there.clone(), own);
            assert!(!p.own);
            assert_eq!(p.pairing, there);
        }
    }

    #[test]
    fn the_port_comes_from_the_hosts_own_file() {
        assert_eq!(port(r#"{ "listen": "100.64.0.1:7500" }"#), 7500);
        assert_eq!(port(""), 7466);
        assert_eq!(port(r#"{ "listen": "0.0.0.0" }"#), 7466);
    }
}
