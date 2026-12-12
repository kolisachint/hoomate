//! The pairing secret: 32 random hex characters in `~/.hoomate/token`.

use std::io::{self, Read};
use std::path::Path;

/// Reads the token, making one first if there is none.
pub fn load_or_create(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => return Ok(s.trim().to_string()),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let token = fresh()?;
    crate::config::write_atomic(path, token.as_bytes())?;
    restrict(path)?;
    Ok(token)
}

/// A new token, replacing the old one (pairs every client again).
pub fn rotate(path: &Path) -> io::Result<String> {
    let token = fresh()?;
    crate::config::write_atomic(path, token.as_bytes())?;
    restrict(path)?;
    Ok(token)
}

fn fresh() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(unix)]
fn restrict(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn restrict(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Compares in time that does not depend on where the first difference is.
pub fn matches(given: &str, expected: &str) -> bool {
    let (a, b) = (given.as_bytes(), expected.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_once_and_kept() {
        let dir = std::env::temp_dir().join(format!("hoomate-token-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("token");
        let _ = std::fs::remove_file(&p);
        let t = load_or_create(&p).unwrap();
        assert_eq!(t.len(), 32);
        assert_eq!(load_or_create(&p).unwrap(), t);
        assert_ne!(rotate(&p).unwrap(), t);
        assert!(matches(&t, &t));
        assert!(!matches(&t, &t[1..]));
        assert!(!matches("aa", "ab"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
