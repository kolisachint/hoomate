//! The host end to end: a real listener, the scripted worker, and the client library.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use hoomate_client::{Client, Pairing, Status};
use hoomate_core::Workspace;
use hoomate_engine::scripted::ScriptedEngine;
use hoomate_host::alert::Silent;
use hoomate_host::store::Store;
use hoomate_host::{Host, Listen, MakeEngine, Workers, now_ms, run};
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
    start_host_on("127.0.0.1:0", token)
}

fn start_host_on(listen: &str, token: &str) -> std::net::SocketAddr {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let mut host = Host::new(
        Store::in_memory(),
        cmd_tx,
        Box::new(Silent),
        Box::new(now_ms),
    );
    host.boot("test laptop");
    let engine: MakeEngine =
        Box::new(move || Box::new(ScriptedEngine::new(ev_tx.clone(), Duration::from_millis(5))));
    let (addr_tx, addr_rx) = mpsc::channel();
    let (listen, token) = (listen.to_string(), token.to_string());
    std::thread::spawn(move || {
        run(
            host,
            Listen {
                addr: listen,
                token,
                name: "test laptop".into(),
            },
            Workers {
                engine,
                cmds: cmd_rx,
                events: ev_rx,
                newer: None,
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
            attachments: vec![],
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
    assert_eq!(items[0].settled.as_deref(), Some("You approved."));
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

#[test]
fn open_a_document_in_a_channel_folder() {
    use hoomate_client::Event;

    let folder = std::env::temp_dir().join(format!("hoomate-it-docs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("notes")).unwrap();
    std::fs::write(folder.join("notes/plan.md"), "# Garden plan\n").unwrap();

    let addr = start_host("secret");
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let client = Client::start(
        pairing,
        "test",
        Box::new(move |e| {
            if matches!(e, Event::Document { .. } | Event::DocumentRefused { .. }) {
                let _ = tx.lock().unwrap().send(e);
            }
        }),
    );
    wait_for(&client, "the welcome", |ws| ws.home().is_some());
    let start = Instant::now();
    while !client.status().is_connected() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            client.status()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    client
        .send(&ClientMessage::AddChannel {
            group: "Personal".into(),
            name: "Garden".into(),
            folder: Some(folder.to_string_lossy().into_owned()),
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
            group_id: None,
        })
        .unwrap();
    let ws = wait_for(&client, "the channel", |ws| {
        ws.channels.iter().any(|c| c.name == "Garden")
    });
    let channel = ws
        .channels
        .iter()
        .find(|c| c.name == "Garden")
        .unwrap()
        .id
        .clone();

    client.open_document(&channel, "notes/plan.md").unwrap();
    let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        got,
        Event::Document {
            channel_id: channel.clone(),
            path: "notes/plan.md".into(),
            text: "# Garden plan\n".into(),
            picture: Vec::new(),
        }
    );

    client.open_document(&channel, "../outside.md").unwrap();
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        Event::DocumentRefused { path, reason, .. } => {
            assert_eq!(path, "../outside.md");
            assert!(reason.contains("channel folder"), "{reason}");
        }
        other => panic!("{other:?}"),
    }

    client.open_document("no-such-channel", "plan.md").unwrap();
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        Event::DocumentRefused { .. }
    ));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Starts a client that counts the times it read as offline.
fn counted(
    addr: std::net::SocketAddr,
    name: &str,
) -> (Client, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let offline = std::sync::Arc::new(AtomicUsize::new(0));
    let seen = offline.clone();
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let client = Client::start(
        pairing,
        name,
        Box::new(move |e| {
            if let hoomate_client::Event::Status(Status::Offline { .. }) = e {
                seen.fetch_add(1, Ordering::SeqCst);
            }
        }),
    );
    (client, offline)
}

#[test]
fn every_device_shows_the_same_workspace_however_they_join() {
    use std::sync::atomic::Ordering;
    let addr = start_host("secret");
    let (mac, mac_offline) = counted(addr, "mac");
    wait_for(&mac, "the welcome", |ws| ws.home().is_some());

    // The Mac adds, renames and archives groups and channels while phones join at odd moments.
    let mut phones = Vec::new();
    for i in 0..24 {
        mac.send(&ClientMessage::AddGroup {
            name: format!("Group {i}"),
            emoji: String::new(),
        })
        .unwrap();
        if i % 6 == 3 {
            phones.push(counted(addr, &format!("phone {i}")));
        }
        if i % 4 == 1 {
            let ws = wait_for(&mac, "the new group", |ws| {
                ws.groups.iter().any(|g| g.name == format!("Group {i}"))
            });
            let mut g = ws
                .groups
                .iter()
                .find(|g| g.name == format!("Group {i}"))
                .unwrap()
                .clone();
            mac.send(&ClientMessage::AddChannel {
                group: String::new(),
                group_id: Some(g.id.clone()),
                name: format!("Channel {i}"),
                folder: Some(std::env::temp_dir().to_string_lossy().into()),
                emoji: String::new(),
                description: String::new(),
                group_emoji: String::new(),
            })
            .unwrap();
            g.archived = i % 8 == 1;
            mac.send(&ClientMessage::EditGroup { group: g }).unwrap();
        }
    }
    mac.send(&ClientMessage::AddGroup {
        name: "Last".into(),
        emoji: String::new(),
    })
    .unwrap();
    let want = wait_for(&mac, "the last group", |ws| {
        ws.groups.iter().any(|g| g.name == "Last")
    });
    for (phone, offline) in &phones {
        let got = wait_for(phone, "the same revision", |ws| ws.rev == want.rev);
        assert_eq!(got, want, "a phone shows something else than the Mac");
        assert_eq!(
            got.live_groups().map(|g| &g.id).collect::<Vec<_>>(),
            want.live_groups().map(|g| &g.id).collect::<Vec<_>>()
        );
        assert_eq!(offline.load(Ordering::SeqCst), 0, "a phone read as offline");
    }
    assert_eq!(mac_offline.load(Ordering::SeqCst), 0);
    mac.stop();
    for (p, _) in phones {
        p.stop();
    }
}

#[test]
fn a_page_gets_its_files_one_by_one() {
    let addr = start_host("secret");
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let folder = std::env::temp_dir().join(format!("hoomate-page-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("site")).unwrap();
    std::fs::write(folder.join("site/app.js"), "go()").unwrap();
    std::fs::write(
        folder.join("site/page.html"),
        "<script src=app.js></script>",
    )
    .unwrap();
    let client = Client::start(pairing, "test", Box::new(|_| {}));
    assert_eq!(
        client.page_file("c", "site/page.html", "site/app.js"),
        None,
        "not connected"
    );
    wait_for(&client, "the welcome", |ws| ws.home().is_some());
    client
        .send(&ClientMessage::AddChannel {
            group: "Personal".into(),
            name: "Garden".into(),
            folder: Some(folder.to_string_lossy().into_owned()),
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
            group_id: None,
        })
        .unwrap();
    let named = |ws: &Workspace| ws.channels.iter().find(|c| c.name == "Garden").cloned();
    let ws = wait_for(&client, "the channel", |ws| named(ws).is_some());
    let id = named(&ws).unwrap().id;
    let get = |file: &str| client.page_file(&id, "site/page.html", file);
    assert_eq!(get("site/app.js").as_deref(), Some(&b"go()"[..]));
    assert_eq!(get("site/gone.png"), None);
    assert_eq!(client.page_file("nowhere", "a.html", "a.html"), None);
    // Many at once each get their own answer.
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                assert_eq!(get("site/app.js").as_deref(), Some(&b"go()"[..]));
                assert!(get("site/page.html").unwrap().starts_with(b"<script"));
            });
        }
    });
    client.stop();
    let _ = std::fs::remove_dir_all(folder);
}

/// A way to a host that can be cut, like a laptop that is closed.
fn a_way_to(host: std::net::SocketAddr) -> (std::net::SocketAddr, impl Fn()) {
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    // `None` once it is cut.
    let open: Arc<Mutex<Option<Vec<TcpStream>>>> = Arc::new(Mutex::new(Some(Vec::new())));
    let all = open.clone();
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let mut all = all.lock().unwrap();
            let Some(all) = all.as_mut() else { return };
            let host = TcpStream::connect(host).unwrap();
            for (from, to) in [(&client, &host), (&host, &client)] {
                let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
                std::thread::spawn(move || std::io::copy(&mut from, &mut to));
            }
            all.extend([client, host]);
        }
    });
    let cut = move || {
        for s in open.lock().unwrap().take().into_iter().flatten() {
            let _ = s.shutdown(Shutdown::Both);
        }
    };
    (addr, cut)
}

#[test]
fn artefacts_are_there_without_the_laptop() {
    use hoomate_client::Event;
    use hoomate_protocol::Attachment;

    let dir = std::env::temp_dir().join(format!("hoomate-it-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (work, kept) = (dir.join("work"), dir.join("kept"));
    std::fs::create_dir_all(&work).unwrap();
    let (addr, cut) = a_way_to(start_host("secret"));
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let start = |tx: mpsc::Sender<Event>| {
        let tx = std::sync::Mutex::new(tx);
        Client::start_in(
            pairing.clone(),
            "phone",
            Some(&kept),
            Box::new(move |e| {
                if matches!(e, Event::Document { .. } | Event::DocumentRefused { .. }) {
                    let _ = tx.lock().unwrap().send(e);
                }
            }),
        )
    };
    let (tx, rx) = mpsc::channel();
    let client = start(tx);
    wait_for(&client, "the welcome", |ws| ws.home().is_some());
    client
        .send(&ClientMessage::AddChannel {
            group: "Personal".into(),
            name: "Garden".into(),
            folder: Some(work.to_string_lossy().into_owned()),
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
            group_id: None,
        })
        .unwrap();
    let garden = |ws: &Workspace| {
        let c = ws.channels.iter().find(|c| c.name == "Garden");
        c.map(|c| c.id.clone())
    };
    let ws = wait_for(&client, "the channel", |ws| garden(ws).is_some());
    let channel = garden(&ws).unwrap();
    // Over the part size, so it comes in more than one; under what is copied quietly.
    let clip: Vec<u8> = (0..2_500_000u32).map(|i| (i % 251) as u8).collect();
    let file = |name: &str, bytes: &[u8]| Attachment {
        name: name.into(),
        data: hoomate_core::attach::base64_encode(bytes),
    };
    client
        .send(&ClientMessage::AddArtefacts {
            channel_id: channel.clone(),
            files: vec![file("plan.md", b"# Plan\n"), file("clip.mp4", &clip)],
        })
        .unwrap();
    let ws = wait_for(&client, "the artefacts", |ws| ws.artefacts.len() == 2);
    let id = |end: &str| {
        let a = ws.artefacts.iter().find(|a| a.path.ends_with(end)).unwrap();
        (a.id.clone(), hoomate_core::artefacts::open_path(a))
    };
    let ((plan, plan_path), (video, _)) = (id("plan.md"), id("clip.mp4"));

    // Asked for: here at once. The rest comes by itself, with what the phone last saw.
    let got = client.artefact_file(&video).unwrap();
    assert_eq!(got.file_name().unwrap(), "clip.mp4");
    assert!(std::fs::read(&got).unwrap() == clip);
    wait_for(&client, "the copies", |_| client.has_copy(&plan));

    client.stop();
    cut();
    std::thread::sleep(Duration::from_millis(300));

    // The laptop is away, and the app starts again.
    let (tx, rx2) = mpsc::channel();
    let client = start(tx);
    assert_eq!(client.workspace().artefacts.len(), 2);
    let got = client.artefact_file(&plan).unwrap();
    assert_eq!(std::fs::read(&got).unwrap(), b"# Plan\n");
    client.open_document(&channel, &plan_path).unwrap();
    assert!(matches!(
        rx2.recv_timeout(Duration::from_secs(5)).unwrap(),
        Event::Document { text, .. } if text == "# Plan\n"
    ));
    assert!(client.open_document(&channel, "never/seen.md").is_err());
    client.forget();
    let (tx, _rx) = mpsc::channel();
    let client = start(tx);
    assert!(client.workspace().artefacts.is_empty());
    assert!(client.artefact_file(&plan).is_err());
    client.stop();
    drop(rx);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The host was set to listen on the laptop's Tailscale address and ended when Tailscale was off.
#[test]
fn this_machine_needs_no_tailscale() {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    // An address this machine doesn't have.
    let addr = start_host_on(&format!("203.0.113.7:{port}"), "secret");
    assert_eq!(addr.to_string(), format!("127.0.0.1:{port}"));
    let pairing = Pairing::parse(&format!("hoomate://{addr}?token=secret")).unwrap();
    let client = Client::start(pairing, "test", Box::new(|_| {}));
    wait_for(&client, "the welcome", |ws| ws.home().is_some());
}
