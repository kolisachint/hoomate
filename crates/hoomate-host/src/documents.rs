//! Reading a document a client opens: a result file in a channel's folder.
//!
//! The phone is not on the laptop, so every client gets the text from the host (one path for
//! all apps). Only files inside the channel folder can be read: text up to [`MAX_BYTES`], and a
//! picture (a file the person sent, say) up to [`attach::MAX_BYTES`], as its bytes. A path that
//! leaves the folder, by `..` or by a link, is refused.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use hoomate_core::attach;

/// The largest document the host sends.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// Why a document could not be read, in words the app can show as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocError {
    /// The path is empty, absolute, or leaves the channel folder.
    Outside,
    /// No such file, or it is a folder.
    Missing,
    TooBig {
        bytes: u64,
    },
    /// Not UTF-8 text.
    NotText,
    Io(String),
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::Outside => f.write_str("only files in the channel folder can open"),
            DocError::Missing => f.write_str("the file is not there any more"),
            DocError::TooBig { bytes } => write!(
                f,
                "the file is {} MB; the viewer opens files up to {} MB",
                bytes.div_ceil(1024 * 1024),
                MAX_BYTES / (1024 * 1024)
            ),
            DocError::NotText => f.write_str(
                "this kind of file can't be shown here; it's saved in the channel folder",
            ),
            DocError::Io(e) => write!(f, "could not read the file: {e}"),
        }
    }
}

/// What an opened file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Text(String),
    /// A picture's bytes (PNG, JPEG, GIF or WebP).
    Picture(Vec<u8>),
}

/// Opens `rel` (relative to `folder`): a picture by its name and first bytes, else text.
pub fn open(folder: &Path, rel: &str) -> Result<Opened, DocError> {
    if attach::is_picture(rel) {
        let file = inside(folder, rel)?;
        let bytes = read_up_to(&file, attach::MAX_BYTES as u64)?;
        if attach::picture_kind(&bytes).is_some() {
            return Ok(Opened::Picture(bytes));
        }
    }
    read(folder, rel).map(Opened::Text)
}

/// Reads `rel` (relative to `folder`) as text.
pub fn read(folder: &Path, rel: &str) -> Result<String, DocError> {
    let file = inside(folder, rel)?;
    let bytes = read_up_to(&file, MAX_BYTES)?;
    String::from_utf8(bytes).map_err(|_| DocError::NotText)
}

/// The file `rel` names, once it is known to be a file inside `folder`.
fn inside(folder: &Path, rel: &str) -> Result<PathBuf, DocError> {
    let rel_path = Path::new(rel);
    if rel.trim().is_empty()
        || !rel_path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(DocError::Outside);
    }
    let root = fs::canonicalize(folder).map_err(|_| DocError::Missing)?;
    let file = fs::canonicalize(root.join(rel_path)).map_err(|_| DocError::Missing)?;
    if !file.starts_with(&root) {
        return Err(DocError::Outside);
    }
    let meta = fs::metadata(&file).map_err(|_| DocError::Missing)?;
    if !meta.is_file() {
        return Err(DocError::Missing);
    }
    Ok(file)
}

/// The whole file, when it is `max` bytes or less.
fn read_up_to(file: &Path, max: u64) -> Result<Vec<u8>, DocError> {
    let meta = fs::metadata(file).map_err(|_| DocError::Missing)?;
    if meta.len() > max {
        return Err(DocError::TooBig { bytes: meta.len() });
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(file)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| DocError::Io(e.to_string()))?;
    if bytes.len() as u64 > max {
        return Err(DocError::TooBig {
            bytes: bytes.len() as u64,
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for one test (nextest runs each test in its own process).
    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("hoomate-doc-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> Dir {
        let d = Dir::new(name);
        fs::create_dir(d.path().join("notes")).unwrap();
        fs::write(d.path().join("notes/plan.md"), "# Plan\n\n- one\n").unwrap();
        d
    }

    #[test]
    fn reads_a_file_in_the_folder() {
        let d = folder("reads");
        assert_eq!(
            read(d.path(), "notes/plan.md").unwrap(),
            "# Plan\n\n- one\n"
        );
        assert_eq!(
            read(d.path(), "./notes/plan.md").unwrap(),
            "# Plan\n\n- one\n"
        );
    }

    #[test]
    fn refuses_paths_that_leave_the_folder() {
        let d = folder("leave");
        let outside = Dir::new("outside");
        fs::write(outside.path().join("secret.md"), "no").unwrap();
        assert_eq!(read(d.path(), "../secret.md"), Err(DocError::Outside));
        assert_eq!(read(d.path(), ""), Err(DocError::Outside));
        let abs = outside.path().join("secret.md");
        assert_eq!(
            read(d.path(), abs.to_str().unwrap()),
            Err(DocError::Outside)
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&abs, d.path().join("link.md")).unwrap();
            assert_eq!(read(d.path(), "link.md"), Err(DocError::Outside));
        }
    }

    #[test]
    fn refuses_missing_big_and_binary_files() {
        let d = folder("missing");
        assert_eq!(read(d.path(), "nope.md"), Err(DocError::Missing));
        assert_eq!(read(d.path(), "notes"), Err(DocError::Missing));
        fs::write(d.path().join("big.md"), vec![b'a'; MAX_BYTES as usize + 1]).unwrap();
        assert!(matches!(
            read(d.path(), "big.md"),
            Err(DocError::TooBig { .. })
        ));
        fs::write(d.path().join("pic.png"), [0xff, 0xfe, 0x00, 0x81]).unwrap();
        assert_eq!(read(d.path(), "pic.png"), Err(DocError::NotText));
    }

    #[test]
    fn a_picture_opens_as_its_bytes() {
        let d = folder("picture");
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        fs::write(d.path().join("bed.PNG"), &png).unwrap();
        assert_eq!(open(d.path(), "bed.PNG"), Ok(Opened::Picture(png)));
        // Named like a picture but not one: read as text, as before.
        fs::write(d.path().join("fake.png"), "just words").unwrap();
        assert_eq!(
            open(d.path(), "fake.png"),
            Ok(Opened::Text("just words".into()))
        );
        assert_eq!(
            open(d.path(), "notes/plan.md"),
            Ok(Opened::Text("# Plan\n\n- one\n".into()))
        );
        assert_eq!(open(d.path(), "../x.png"), Err(DocError::Outside));
    }
}
