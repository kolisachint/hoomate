//! Files sent with a message: the limits, the names they are saved under in the channel's
//! folder, and the note that tells the agent where they are.
//!
//! The host saves each file under [`FOLDER`] in the channel's folder and adds [`note`] to the
//! words the agent gets. hoocode's read tool opens text, documents and pictures from there, so
//! the agent sees them with the tool it already uses for files.

use hoomate_protocol::Attachment;

/// The folder, inside a channel's folder, that holds sent files.
pub const FOLDER: &str = "attachments";

/// The most bytes one message may carry, all its files together. Base64 makes them a third
/// bigger, and a frame on the wire holds 8 MiB.
pub const MAX_BYTES: usize = 5 * 1024 * 1024;

/// The most files one message may carry.
pub const MAX_FILES: usize = 10;

/// Picture types hoocode reads as pictures. Pick a different file type to send it as a file.
const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Whether `name` is a picture the agent sees as a picture.
pub fn is_picture(name: &str) -> bool {
    extension(name).is_some_and(|e| PICTURES.contains(&e.to_ascii_lowercase().as_str()))
}

/// The kind of picture the bytes hold, by their first bytes: "png", "jpeg", "gif" or "webp".
/// None for anything else, whatever the file is called.
pub fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

pub fn extension(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

/// The last part of a picked path, made safe as a file name: no folder separators, no
/// control characters, no leading dots, at most 100 characters (the extension kept).
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.').trim();
    if trimmed.is_empty() {
        return "file".into();
    }
    if trimmed.chars().count() <= 100 {
        return trimmed.into();
    }
    match extension(trimmed).filter(|e| e.chars().count() <= 10) {
        Some(ext) => {
            let keep = 100 - ext.chars().count() - 1;
            let stem: String = trimmed.chars().take(keep).collect();
            format!("{}.{ext}", stem.trim_end())
        }
        None => trimmed.chars().take(100).collect(),
    }
}

/// Where a file named `name` is saved, relative to the channel folder. A name already
/// `taken` gets " 2", " 3" and so on before its extension.
pub fn place(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let at = |n: &str| format!("{FOLDER}/{n}");
    at(&free_name(name, |n| taken(&at(n))))
}

/// A safe name that is not taken: "plan.pdf", then "plan 2.pdf".
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let first = safe_name(name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = match extension(&first) {
        Some(ext) => (&first[..first.len() - ext.len() - 1], Some(ext)),
        None => (first.as_str(), None),
    };
    (2..)
        .map(|n| match ext {
            Some(ext) => format!("{stem} {n}.{ext}"),
            None => format!("{stem} {n}"),
        })
        .find(|p| !taken(p))
        .unwrap_or_else(|| first.clone())
}

/// Checks what a message carries before anything is saved: the files decoded, or the reason
/// in plain words.
pub fn decode(files: &[Attachment]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if files.len() > MAX_FILES {
        return Err(format!(
            "A message can carry {MAX_FILES} files at most. Send the rest in another message."
        ));
    }
    let mut out = Vec::with_capacity(files.len());
    let mut total = 0usize;
    for f in files {
        let Some(bytes) = base64_decode(&f.data) else {
            return Err(format!(
                "{} could not be read. Try attaching it again.",
                f.name
            ));
        };
        total += bytes.len();
        if total > MAX_BYTES {
            return Err(format!(
                "The files are over {} MB together. Send fewer or smaller files.",
                MAX_BYTES / (1024 * 1024)
            ));
        }
        out.push((f.name.clone(), bytes));
    }
    Ok(out)
}

/// The note added to the person's words so the agent knows where the files are.
pub fn note(paths: &[String]) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "<attachments>\nThe person sent these files with this message. They are saved in this \
         channel's folder (a full path says where); open them with your read tool:\n",
    );
    for p in paths {
        out.push_str("- ");
        out.push_str(p);
        out.push('\n');
    }
    out.push_str("</attachments>");
    out
}

/// The person's words with the note after them, for the agent.
pub fn with_note(text: &str, paths: &[String]) -> String {
    let note = note(paths);
    match (text.trim().is_empty(), note.is_empty()) {
        (_, true) => text.to_string(),
        (true, false) => note,
        (false, false) => format!("{text}\n\n{note}"),
    }
}

/// A file's name as the feed shows it: the part after the last `/`.
pub fn shown_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A picked file, ready for the wire.
pub fn attachment(name: &str, bytes: &[u8]) -> Attachment {
    Attachment {
        name: safe_name(name),
        data: base64_encode(bytes),
    }
}

/// Whether picked files fit in one message, before they are read into memory: the reason in
/// plain words when they don't.
pub fn check_sizes(sizes: &[u64]) -> Result<(), String> {
    if sizes.len() > MAX_FILES {
        return Err(format!("A message can carry {MAX_FILES} files at most."));
    }
    if sizes.iter().sum::<u64>() > MAX_BYTES as u64 {
        return Err(format!(
            "The files are over {} MB together. Pick fewer or smaller files.",
            MAX_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard base64, padding optional; `None` for anything else.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        TABLE.iter().position(|&t| t == c).map(|p| p as u32)
    }
    let bytes: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let body = bytes
        .strip_suffix(b"==")
        .or_else(|| bytes.strip_suffix(b"="));
    let body = body.unwrap_or(&bytes);
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= value(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_every_length() {
        for len in 0..40 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            let text = base64_encode(&bytes);
            assert_eq!(base64_decode(&text).as_deref(), Some(&bytes[..]), "{len}");
        }
        assert_eq!(base64_encode(b"hoomate"), "aG9vbWF0ZQ==");
        assert_eq!(
            base64_decode("aG9vbWF0ZQ").as_deref(),
            Some(&b"hoomate"[..])
        );
        assert_eq!(base64_decode("not base64!"), None);
    }

    #[test]
    fn names_are_safe_file_names() {
        assert_eq!(safe_name("/Users/s/Desktop/plan.pdf"), "plan.pdf");
        assert_eq!(safe_name("C:\\docs\\a:b.txt"), "a_b.txt");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name(".hidden"), "hidden");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("  "), "file");
        let long = format!("{}.png", "x".repeat(300));
        let short = safe_name(&long);
        assert_eq!(short.chars().count(), 100);
        assert!(short.ends_with(".png"));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = [
            "attachments/plan.pdf",
            "attachments/plan 2.pdf",
            "attachments/notes",
        ];
        let is_taken = |p: &str| taken.contains(&p);
        assert_eq!(place("plan.pdf", is_taken), "attachments/plan 3.pdf");
        assert_eq!(place("notes", is_taken), "attachments/notes 2");
        assert_eq!(place("new.md", is_taken), "attachments/new.md");
    }

    #[test]
    fn pictures_are_known_by_extension() {
        assert!(is_picture("a.PNG"));
        assert!(is_picture("photo.jpeg"));
        assert!(!is_picture("a.heic"));
        assert!(!is_picture("png"));
    }

    #[test]
    fn decode_refuses_too_much_or_bad_data() {
        let ok = vec![attachment("a.txt", b"hi")];
        assert_eq!(decode(&ok).unwrap(), vec![("a.txt".into(), b"hi".to_vec())]);
        let bad = vec![Attachment {
            name: "a.txt".into(),
            data: "%%".into(),
        }];
        assert!(decode(&bad).unwrap_err().contains("a.txt"));
        let many: Vec<Attachment> = (0..=MAX_FILES).map(|_| attachment("a", b"x")).collect();
        assert!(decode(&many).unwrap_err().contains("10 files"));
        let big = vec![attachment("big.bin", &vec![0u8; MAX_BYTES + 1])];
        assert!(decode(&big).unwrap_err().contains("5 MB"));
        assert!(check_sizes(&[MAX_BYTES as u64 + 1]).is_err());
        assert!(check_sizes(&[1, 2]).is_ok());
    }

    #[test]
    fn the_note_lists_where_the_files_are() {
        let paths = vec!["attachments/plan.pdf".to_string()];
        let words = with_note("Read this", &paths);
        assert!(words.starts_with("Read this\n\n<attachments>"));
        assert!(words.contains("- attachments/plan.pdf\n"));
        assert!(with_note("", &paths).starts_with("<attachments>"));
        assert_eq!(with_note("Hi", &[]), "Hi");
        assert_eq!(shown_name("attachments/plan 2.pdf"), "plan 2.pdf");
    }

    #[test]
    fn pictures_are_known_by_their_first_bytes() {
        assert_eq!(picture_kind(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(picture_kind(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpeg"));
        assert_eq!(picture_kind(b"GIF89a.."), Some("gif"));
        assert_eq!(picture_kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(picture_kind(b"%PDF-1.4"), None);
        assert_eq!(picture_kind(b""), None);
    }
}
