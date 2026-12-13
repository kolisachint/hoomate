//! The host end to end: a real listener, the scripted worker, and the client library.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use hoomate_client::{Client, Pairing, Status};
use hoomate_core::Workspace;
use hoomate_engine::scripted::ScriptedEngine;
use hoomate_host::alert::Silent;
use hoomate_host::store::Store;
use hoomate_host::{Host, Listen, Workers, now_ms, run};
use hoomate_protocol::{AskKind, AskMode, ClientMessage, ItemKind, Place, TaskState};

fn wait_for(client: &Client, what: &str, f: impl Fn(&Workspace) -> bool) -> Workspace {
    let start = Instant::now();
    loop {
        let ws = client.workspace();
        if f(&ws) {
            return ws;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}; status {:?}",
            client.status()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn start_host(token: &str) -> std::net::SocketAddr {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let mut host = Host::new(
        Store::in_memory(),
        cmd_tx,
        Box::new(Silent),
        Box::new(now_ms),
    );
    host.boot("test laptop");
    let engine = Box::new(ScriptedEngine::new(ev_tx, Duration::from_millis(5)));
    let (addr_tx, addr_rx) = mpsc::channel();
    let token = token.to_string();
    std::thread::spawn(move || {
        run(
            host,
            Listen {
                addr: "127.0.0.1:0".into(),
                token,
                name: "test laptop".into(),
            },
            Workers {
                engine,
                cmds: cmd_rx,
                events: ev_rx,
            },
            |a| addr_tx.send(a).unwrap(),
        )
        .unwrap();
    });
    addr_rx.recv_timeout(Duration::from_secs(5)).unwrap()
}

#[test]
fn ask_answer_done_close() {
    let addr = start_host("secret");
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let client = Client::start(pairing, "test", Box::new(|_| {}));
    let ws = wait_for(&client, "the welcome", |ws| ws.home().is_some());
    assert_eq!(ws.workstation.as_ref().unwrap().name, "test laptop");
    let start = Instant::now();
    while !matches!(client.status(), Status::Connected { .. }) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            client.status()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let home = ws.home().unwrap().id.clone();

    client
        .send(&ClientMessage::Ask {
            channel_id: home,
            text: "Plan the garden beds".into(),
            task_id: None,
            mode: AskMode::Auto,
        })
        .unwrap();
    let ws = wait_for(&client, "the approval", |ws| {
        ws.tasks()
            .first()
            .is_some_and(|t| t.state == TaskState::NeedsYou)
    });
    let task = ws.tasks()[0].clone();
    assert!(task.session.is_some(), "the task shows its session");
    let ask = task.ask.unwrap();
    assert_eq!(ask.kind, AskKind::Approval);

    client
        .send(&ClientMessage::Answer {
            task_id: task.id.clone(),
            ask_id: ask.id,
            option_id: "approve".into(),
        })
        .unwrap();
    let ws = wait_for(&client, "done", |ws| {
        ws.task(&task.id)
            .is_some_and(|t| t.state == TaskState::Done)
    });
    // The channel feed: the ask settled in place with the choice, then one result item with the file.
    let feed = ws.messages(&Place::Channel(task.channel_id.clone()));
    let items: Vec<_> = feed
        .iter()
        .filter(|m| m.task_id.as_deref() == Some(task.id.as_str()))
        .filter_map(|m| m.item.as_ref())
        .collect();
    assert_eq!(items.len(), 2, "{feed:?}");
    assert_eq!(items[0].kind, ItemKind::Ask);
    assert_eq!(items[0].settled.as_deref(), Some("You chose Approve."));
    assert_eq!(items[1].kind, ItemKind::Result);
    assert_eq!(items[1].documents[0].path, "plan.md");

    client
        .send(&ClientMessage::Close {
            task_id: task.id.clone(),
        })
        .unwrap();
    wait_for(&client, "closed", |ws| {
        ws.task(&task.id)
            .is_some_and(|t| t.state == TaskState::Done && t.closed)
    });

    // A second client sees the same tree.
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let other = Client::start(pairing, "phone", Box::new(|_| {}));
    wait_for(&other, "the same tree", |ws| {
        ws.task(&task.id)
            .is_some_and(|t| t.state == TaskState::Done)
    });
    client.stop();
    other.stop();
}

#[test]
fn a_wrong_token_is_refused() {
    let addr = start_host("secret");
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=nope")).unwrap();
    let client = Client::start(pairing, "test", Box::new(|_| {}));
    let start = Instant::now();
    while !matches!(client.status(), Status::Refused { .. }) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            client.status()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    client.stop();
}
