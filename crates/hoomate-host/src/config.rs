//! Where the host keeps things, and its settings.
//!
//! Everything lives in one folder, `~/.hoomate` (or `$HOOMATE_HOME`):
//!
//! ```text
//! config.json      settings (written with defaults on first run)
//! token            the pairing secret (mode 600)
//! state.json       the workspace (the source of truth)
//! tasks/<id>.md    a readable copy of each task (written, never read)
//! channels/<name>  folders for channels made without one
//! ```

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Where to listen. Keep it on loopback and reach it over Tailscale, or set the laptop's
    /// Tailscale address here.
    pub listen: String,
    /// The hoocode binary.
    pub hoocode: String,
    /// The workstation's name in clients (defaults to the host name).
    pub name: Option<String>,
    /// Phone alerts through ntfy when a task needs you. Off unless set.
    pub ntfy: Option<Ntfy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ntfy {
    /// For example `https://ntfy.sh` or your own server.
    pub server: String,
    /// Pick a long random topic: anyone who knows it can read the alerts.
    pub topic: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            listen: format!("127.0.0.1:{}", hoomate_protocol::DEFAULT_PORT),
            hoocode: "hoocode".into(),
            name: None,
            ntfy: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub home: PathBuf,
}

impl Paths {
    /// `$HOOMATE_HOME`, else `~/.hoomate`.
    pub fn from_env() -> io::Result<Paths> {
        if let Some(h) = std::env::var_os("HOOMATE_HOME").filter(|h| !h.is_empty()) {
            return Ok(Paths { home: h.into() });
        }
        let home = std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .ok_or_else(|| io::Error::other("HOME is not set; set HOOMATE_HOME"))?;
        Ok(Paths {
            home: PathBuf::from(home).join(".hoomate"),
        })
    }

    pub fn at(home: impl Into<PathBuf>) -> Paths {
        Paths { home: home.into() }
    }

    pub fn config(&self) -> PathBuf {
        self.home.join("config.json")
    }
    pub fn token(&self) -> PathBuf {
        self.home.join("token")
    }
    pub fn state(&self) -> PathBuf {
        self.home.join("state.json")
    }
    pub fn tasks(&self) -> PathBuf {
        self.home.join("tasks")
    }
    pub fn channels(&self) -> PathBuf {
        self.home.join("channels")
    }

    /// Reads the settings, writing the defaults first if there are none.
    pub fn load_config(&self) -> io::Result<Config> {
        std::fs::create_dir_all(&self.home)?;
        let path = self.config();
        match std::fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} is not valid: {e}", path.display()),
                )
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let c = Config::default();
                let text = serde_json::to_string_pretty(&c).map_err(io::Error::other)?;
                write_atomic(&path, text.as_bytes())?;
                Ok(c)
            }
            Err(e) => Err(e),
        }
    }
}

/// Writes through a temporary file and a rename, so a crash leaves the old file or the new one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// `~/x` to the full path.
pub fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ if path == "~" => std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default(),
        _ => PathBuf::from(path),
    }
}

/// The machine's name, for the workstation.
pub fn host_name() -> String {
    for var in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(n) = std::env::var(var)
            && !n.is_empty()
        {
            return n;
        }
    }
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().trim_end_matches(".local").to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "laptop".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_are_written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("hoomate-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = Paths::at(&dir);
        let c = p.load_config().unwrap();
        assert_eq!(c, Config::default());
        assert!(p.config().exists());
        std::fs::write(p.config(), r#"{"listen":"100.64.0.1:7466"}"#).unwrap();
        assert_eq!(p.load_config().unwrap().listen, "100.64.0.1:7466");
        std::fs::write(p.config(), r#"{"lisen":"x"}"#).unwrap();
        assert!(p.load_config().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
