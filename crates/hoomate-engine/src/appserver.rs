//! A JSON-RPC connection to one `hoocode app-server` (LF-delimited JSON on its stdin and
//! stdout). Requests wait for their response; notifications and server requests (approvals) go
//! to a handler on the reader thread.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

/// What the server sends that is not a response.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Notification {
        method: String,
        params: Value,
    },
    /// A request from the server (an approval): answer it with [`Connection::respond`].
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    /// The server's output ended (it exited or crashed).
    Closed,
}

type Pending = Arc<Mutex<HashMap<i64, Sender<Result<Value, String>>>>>;

pub struct Connection {
    writer: Mutex<Box<dyn Write + Send>>,
    pending: Pending,
    next_id: AtomicI64,
    timeout: Duration,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Connection {
    /// Starts reading `reader` on a thread; `handler` gets every [`Incoming`].
    pub fn new(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        handler: impl Fn(Incoming) + Send + 'static,
    ) -> io::Result<Arc<Connection>> {
        let pending: Pending = Arc::default();
        let conn = Arc::new(Connection {
            writer: Mutex::new(Box::new(writer)),
            pending: pending.clone(),
            next_id: AtomicI64::new(1),
            timeout: Duration::from_secs(60),
        });
        thread::Builder::new()
            .name("hoomate-appserver-read".into())
            .spawn(move || read_loop(BufReader::new(reader), pending, handler))?;
        Ok(conn)
    }

    fn send(&self, v: &Value) -> io::Result<()> {
        let mut line = serde_json::to_vec(v).map_err(io::Error::other)?;
        line.push(b'\n');
        let mut w = lock(&self.writer);
        w.write_all(&line)?;
        w.flush()
    }

    /// Sends a request and waits for its result.
    pub fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        self.request_within(method, params, self.timeout)
    }

    /// The same, for one that hoocode answers at once when it is well.
    pub fn request_within(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx): (_, Receiver<Result<Value, String>>) = mpsc::channel();
        lock(&self.pending).insert(id, tx);
        let sent =
            self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        if let Err(e) = sent {
            lock(&self.pending).remove(&id);
            return Err(format!("hoocode is not running: {e}"));
        }
        match rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&id);
                Err(format!("hoocode did not answer {method} in time"))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("hoocode stopped".into()),
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    /// Answers a server request.
    pub fn respond(&self, id: &Value, result: Value) -> io::Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    pub fn respond_error(&self, id: &Value, code: i64, message: &str) -> io::Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
    }
}

fn read_loop<R: BufRead>(mut r: R, pending: Pending, handler: impl Fn(Incoming)) {
    let mut line = String::new();
    loop {
        line.clear();
        match r.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue; // Not JSON: a stray log line.
        };
        let method = v.get("method").and_then(Value::as_str).map(str::to_string);
        let id = v.get("id").cloned().filter(|i| !i.is_null());
        match (method, id) {
            (Some(method), Some(id)) => handler(Incoming::Request {
                id,
                method,
                params: v.get("params").cloned().unwrap_or(Value::Null),
            }),
            (Some(method), None) => handler(Incoming::Notification {
                method,
                params: v.get("params").cloned().unwrap_or(Value::Null),
            }),
            (None, Some(id)) => {
                let Some(id) = id.as_i64() else { continue };
                let Some(tx) = lock(&pending).remove(&id) else {
                    continue;
                };
                let r = match v.get("error") {
                    Some(e) => Err(e
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("hoocode refused the request")
                        .to_string()),
                    None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = tx.send(r);
            }
            (None, None) => {}
        }
    }
    // Wake every waiter: their sender drops with the map entries.
    lock(&pending).clear();
    handler(Incoming::Closed);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{PipeReader, PipeWriter, pipe};

    /// A fake server: what the connection writes comes out of `from_client`, and lines written
    /// to `to_client` reach the connection.
    pub struct Fake {
        pub from_client: BufReader<PipeReader>,
        pub to_client: PipeWriter,
    }

    impl Fake {
        pub fn next(&mut self) -> Value {
            let mut l = String::new();
            self.from_client.read_line(&mut l).unwrap();
            serde_json::from_str(&l).unwrap()
        }

        pub fn send(&mut self, v: Value) {
            writeln!(self.to_client, "{v}").unwrap();
        }
    }

    pub fn fake() -> ((PipeReader, PipeWriter), Fake) {
        let (cr, sw) = pipe().unwrap();
        let (sr, cw) = pipe().unwrap();
        (
            (cr, cw),
            Fake {
                from_client: BufReader::new(sr),
                to_client: sw,
            },
        )
    }

    #[test]
    fn request_response_and_incoming() {
        let ((r, w), mut server) = fake();
        let (tx, rx) = mpsc::channel();
        let conn = Connection::new(r, w, move |i| tx.send(i).unwrap()).unwrap();
        let c2 = conn.clone();
        let call = thread::spawn(move || c2.request("thread/start", json!({"cwd": "/w"})));
        let req = server.next();
        assert_eq!(req["method"], "thread/start");
        server.send(json!({"jsonrpc":"2.0","method":"thread/started","params":{"x":1}}));
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"ok":true}}));
        assert_eq!(call.join().unwrap(), Ok(json!({"ok": true})));
        assert_eq!(
            rx.recv().unwrap(),
            Incoming::Notification {
                method: "thread/started".into(),
                params: json!({"x":1})
            }
        );
        server.send(json!({"jsonrpc":"2.0","id":"a1","method":"item/fileChange/requestApproval","params":{}}));
        assert!(
            matches!(rx.recv().unwrap(), Incoming::Request { method, .. } if method == "item/fileChange/requestApproval")
        );
        drop(server);
        assert_eq!(rx.recv().unwrap(), Incoming::Closed);
    }

    #[test]
    fn errors_come_back_as_text() {
        let ((r, w), mut server) = fake();
        let conn = Connection::new(r, w, |_| {}).unwrap();
        let c2 = conn.clone();
        let call = thread::spawn(move || c2.request("turn/start", json!({})));
        let req = server.next();
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"error":{"code":-32600,"message":"no such thread"}}));
        assert_eq!(call.join().unwrap(), Err("no such thread".into()));
    }
}
