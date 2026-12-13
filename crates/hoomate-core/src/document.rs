//! A document the person opened in the viewer (a result file in a channel's folder): its title
//! and where its text stands. Both apps keep one of these for the open viewer.

/// Where an opened document stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocState {
    /// Asked the host; no answer yet.
    Loading,
    Ready {
        text: String,
    },
    /// The host could not read it; the reason is in plain words.
    Refused {
        reason: String,
    },
}

/// The open document: which file, and its text once the host sends it.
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

    /// The title bar's words: the first `# ` heading once the text is here, else the file name.
    pub fn title(&self) -> String {
        if let DocState::Ready { text } = &self.state
            && let Some(h) = first_heading(text)
        {
            return h;
        }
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

/// The text of the first level-one ATX heading, outside code fences and front matter.
fn first_heading(text: &str) -> Option<String> {
    let mut fence: Option<&str> = None;
    let mut lines = text.lines().peekable();
    if lines.peek().map(|l| l.trim_end()) == Some("---") {
        lines.next();
        for l in lines.by_ref() {
            if matches!(l.trim_end(), "---" | "...") {
                break;
            }
        }
    }
    for line in lines {
        let t = line.trim_start();
        if let Some(open) = fence {
            if t.starts_with(open) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(&t[..3]);
            continue;
        }
        if line.len() - t.len() > 3 {
            continue;
        }
        if let Some(rest) = t.strip_prefix("# ") {
            let h = rest.trim().trim_end_matches('#').trim();
            if !h.is_empty() {
                return Some(h.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(path: &str, text: &str) -> OpenDocument {
        OpenDocument {
            state: DocState::Ready { text: text.into() },
            ..OpenDocument::new("c", path)
        }
    }

    #[test]
    fn title_is_the_first_heading_or_the_file_name() {
        assert_eq!(OpenDocument::new("c", "notes/plan.md").title(), "plan.md");
        assert_eq!(
            ready("a/plan.md", "intro\n# Garden plan #\n# Two").title(),
            "Garden plan"
        );
        assert_eq!(ready("plan.md", "## Only a sub\ntext").title(), "plan.md");
        assert_eq!(
            ready("plan.md", "```\n# not this\n```\n# This").title(),
            "This"
        );
        assert_eq!(
            ready("plan.md", "---\ntitle: x\n# no\n---\n# Yes").title(),
            "Yes"
        );
        assert_eq!(ready("plan.md", "    # code\n").title(), "plan.md");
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
