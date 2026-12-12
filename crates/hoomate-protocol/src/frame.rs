//! Framing: one JSON value per line (LF). A line longer than [`MAX_LINE`] is refused, so a bad
//! peer cannot make the other side buffer without end.

use std::io::{self, BufRead, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// 8 MiB: a full snapshot of a busy workstation fits many times over.
pub const MAX_LINE: usize = 8 * 1024 * 1024;

/// Writes `value` as one line and flushes.
pub fn write<W: Write, T: Serialize>(out: &mut W, value: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(value).map_err(io::Error::other)?;
    line.push(b'\n');
    out.write_all(&line)?;
    out.flush()
}

/// Reads the next value. `Ok(None)` at the end of the stream. Blank lines are skipped.
pub fn read<R: BufRead, T: DeserializeOwned>(input: &mut R) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = read_line_limited(input, &mut line)?;
        if n == 0 {
            return Ok(None);
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        return serde_json::from_slice(&line)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
    }
}

fn read_line_limited<R: BufRead>(input: &mut R, line: &mut Vec<u8>) -> io::Result<usize> {
    let mut total = 0;
    loop {
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            return Ok(total);
        }
        let (chunk, done) = match buf.iter().position(|&b| b == b'\n') {
            Some(i) => (&buf[..=i], true),
            None => (buf, false),
        };
        let n = chunk.len();
        if line.len() + n > MAX_LINE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "line longer than the 8 MiB limit",
            ));
        }
        line.extend_from_slice(chunk);
        input.consume(n);
        total += n;
        if done {
            return Ok(total);
        }
    }
}

/// A reader that keeps a half-read line across read timeouts, so a socket with a read timeout
/// (to notice a peer that went away) never loses data.
pub struct Reader<R> {
    inner: io::BufReader<R>,
    line: Vec<u8>,
}

impl<R: io::Read> Reader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner: io::BufReader::new(inner),
            line: Vec::new(),
        }
    }

    /// The next value; `Ok(None)` at the end of the stream. A timeout (`WouldBlock` or
    /// `TimedOut`) is returned as is, and the part of the line read so far is kept for the next
    /// call.
    pub fn read<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        loop {
            let buf = self.inner.fill_buf()?;
            if buf.is_empty() {
                return Ok(None);
            }
            let (chunk, done) = match buf.iter().position(|&b| b == b'\n') {
                Some(i) => (&buf[..=i], true),
                None => (buf, false),
            };
            let n = chunk.len();
            if self.line.len() + n > MAX_LINE {
                self.line.clear();
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "line longer than the 8 MiB limit",
                ));
            }
            self.line.extend_from_slice(chunk);
            self.inner.consume(n);
            if !done {
                continue;
            }
            let line = std::mem::take(&mut self.line);
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            return serde_json::from_slice(&line)
                .map(Some)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClientMessage, PROTOCOL_VERSION};
    use std::io::Cursor;

    #[test]
    fn round_trip_and_end() {
        let mut buf = Vec::new();
        write(&mut buf, &ClientMessage::Ping).unwrap();
        buf.extend_from_slice(b"\n  \n");
        write(
            &mut buf,
            &ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                token: "t".into(),
                client: "test".into(),
            },
        )
        .unwrap();
        let mut r = Cursor::new(buf);
        assert_eq!(
            read::<_, ClientMessage>(&mut r).unwrap(),
            Some(ClientMessage::Ping)
        );
        assert!(matches!(
            read::<_, ClientMessage>(&mut r).unwrap(),
            Some(ClientMessage::Hello { .. })
        ));
        assert_eq!(read::<_, ClientMessage>(&mut r).unwrap(), None);
    }

    /// A source that times out once in the middle of a line.
    struct Stutter {
        parts: Vec<Option<&'static [u8]>>,
    }

    impl io::Read for Stutter {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            match self.parts.pop() {
                None => Ok(0),
                Some(None) => Err(io::ErrorKind::WouldBlock.into()),
                Some(Some(b)) => {
                    out[..b.len()].copy_from_slice(b);
                    Ok(b.len())
                }
            }
        }
    }

    #[test]
    fn reader_keeps_half_lines_across_timeouts() {
        let mut parts = vec![Some(&b"{\"type\":"[..]), None, Some(&b"\"ping\"}\n"[..])];
        parts.reverse();
        let mut r = Reader::new(Stutter { parts });
        let e = r.read::<ClientMessage>().unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(
            r.read::<ClientMessage>().unwrap(),
            Some(ClientMessage::Ping)
        );
        assert_eq!(r.read::<ClientMessage>().unwrap(), None);
    }

    #[test]
    fn bad_json_is_invalid_data() {
        let mut r = Cursor::new(b"{nope}\n".to_vec());
        let e = read::<_, ClientMessage>(&mut r).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    }
}
