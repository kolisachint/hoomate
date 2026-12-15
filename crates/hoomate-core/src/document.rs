//! A document the person opened in the viewer (a result file in a channel's folder): its name
//! and where its text stands. Both apps keep one of these for the open viewer.

/// Where an opened document stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocState {
    /// Asked the host; no answer yet.
    Loading,
    Ready {
        text: String,
    },
    /// A picture (PNG, JPEG, GIF or WebP), as its bytes.
    Picture {
        bytes: Vec<u8>,
    },
    /// The host could not read it; the reason is in plain words.
    Refused {
        reason: String,
    },
}

/// The open document: which file, and its text (or picture) once the host sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDocument {
    pub channel_id: String,
    /// Relative to the channel folder.
    pub path: String,
    pub state: DocState,
}

impl OpenDocument {
    pub fn new(channel_id: &str, path: &str) -> OpenDocument {
        OpenDocument {
            channel_id: channel_id.into(),
            path: path.into(),
            state: DocState::Loading,
        }
    }

    /// True when an answer from the host is about this document.
    pub fn is(&self, channel_id: &str, path: &str) -> bool {
        self.channel_id == channel_id && self.path == path
    }

    /// The title bar's words: the file name, as in the v2 prototype.
    pub fn name(&self) -> String {
        file_name(&self.path)
    }

    /// True for a file the Markdown viewer draws; other text shows as Source.
    pub fn is_markdown(&self) -> bool {
        is_markdown(&self.path)
    }
}

/// The last part of a path ("notes/plan.md" gives "plan.md").
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|p| !p.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// True for `.md`, `.markdown` and `.mdx` (any case).
pub fn is_markdown(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    [".md", ".markdown", ".mdx"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_file_name() {
        assert_eq!(OpenDocument::new("c", "notes/plan.md").name(), "plan.md");
    }

    #[test]
    fn markdown_by_extension() {
        assert!(is_markdown("a/B.MD"));
        assert!(is_markdown("x.markdown"));
        assert!(!is_markdown("main.rs"));
        assert!(!is_markdown("md"));
        assert_eq!(file_name("a/b/"), "b");
    }

    #[test]
    fn answers_match_the_open_document() {
        let d = OpenDocument::new("c", "plan.md");
        assert!(d.is("c", "plan.md"));
        assert!(!d.is("c", "other.md"));
        assert!(!d.is("d", "plan.md"));
    }
}
