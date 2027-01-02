use super::*;
use crate::alert::Silent;
use hoomate_protocol::{AskOption, OptionStyle, SessionRef, Standing};
use serde_json::json;
use std::sync::mpsc;

#[path = "access_tests.rs"]
mod access;
#[path = "more_tests.rs"]
mod more;

fn host_with(settings: Settings) -> (Host, mpsc::Receiver<EngineCmd>) {
    let (tx, rx) = mpsc::channel();
    let mut h = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000))
        .with_settings(settings);
    h.boot("laptop");
    (h, rx)
}

fn host() -> (Host, mpsc::Receiver<EngineCmd>) {
    host_with(Settings::default())
}

fn home(h: &Host) -> String {
    h.store.ws.home().unwrap().id.clone()
}

fn turn(eng: &mpsc::Receiver<EngineCmd>) -> TaskBrief {
    match eng.try_recv() {
        Ok(EngineCmd::Turn(b)) => b,
        other => panic!("expected a turn, got {other:?}"),
    }
}

/// A worker's prompt without the note on who else works in its folder.
fn words(b: &TaskBrief) -> String {
    b.prompt
        .split("\n\n<context>\nAlso at work")
        .next()
        .unwrap()
        .to_string()
}

fn ask(h: &mut Host, channel: &str, text: &str) {
    ask_in(h, channel, text, AskMode::Auto);
}

fn ask_in(h: &mut Host, channel: &str, text: &str, mode: AskMode) {
    h.client(ClientMessage::Ask {
        attachments: vec![],
        channel_id: channel.into(),
        text: text.into(),
        task_id: None,
        mode,
    });
}

fn session(id: &str, thread: &str) -> SessionRef {
    SessionRef {
        id: id.into(),
        cwd: "/w".into(),
        thread: thread.into(),
    }
}

/// The agent calls a tool; returns what the host answered.
fn call(
    h: &mut Host,
    eng: &mpsc::Receiver<EngineCmd>,
    c: &str,
    tool: &str,
    args: Value,
) -> (String, bool) {
    h.engine_event(EngineEvent::ToolCall {
        task_id: channel_key(c),
        call_id: "call1".into(),
        tool: tool.into(),
        arguments: args,
    });
    let mut got = None;
    for cmd in eng.try_iter() {
        if let EngineCmd::ToolResult {
            task_id,
            call_id,
            text,
            success,
        } = cmd
        {
            assert_eq!(
                (task_id.as_str(), call_id.as_str()),
                (channel_key(c).as_str(), "call1")
            );
            got = Some((text, success));
        }
    }
    got.expect("the host answers every tool call")
}

/// Task ids by title, in the order given.
fn ids_of(h: &Host, titles: &[&str]) -> Vec<String> {
    titles
        .iter()
        .map(|n| {
            h.store
                .ws
                .tasks()
                .iter()
                .find(|t| t.title == *n)
                .unwrap()
                .id
                .clone()
        })
        .collect()
}

fn feed(h: &Host, c: &str) -> Vec<Message> {
    h.store.ws.messages(&Place::Channel(c.into())).to_vec()
}

fn approval(id: &str) -> Ask {
    Ask {
        id: id.into(),
        kind: AskKind::Approval,
        question: "Change these files?".into(),
        detail: String::new(),
        options: hoomate_engine::approval_options(),
    }
}

#[test]
fn boot_makes_the_home_channel_once() {
    let (mut h, _) = host();
    assert_eq!(h.store.ws.workstation.as_ref().unwrap().name, "laptop");
    let c = home(&h);
    h.boot("laptop");
    assert_eq!(h.store.ws.channels.len(), 1);
    assert_eq!(h.store.ws.messages(&Place::Channel(c)).len(), 1);
}

#[test]
fn an_ask_goes_to_the_channels_own_session_and_reopens_it() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "What is on this week?");
    let b = turn(&eng);
    assert_eq!(b.task_id, channel_key(&c));
    assert_eq!(b.role, Role::Coordinator);
    assert_eq!(b.resume, None);
    assert!(
        b.prompt
            .starts_with("<context>\nThis channel has no open tasks.")
    );
    assert!(b.prompt.ends_with("</context>\n\nWhat is on this week?"));
    assert!(!b.prompt.contains(ASK_FIRST));
    assert!(h.store.ws.tasks().is_empty(), "a question starts no task");

    h.engine_event(EngineEvent::Started {
        task_id: channel_key(&c),
        session: session("s-c", "th-c"),
    });
    h.engine_event(EngineEvent::Said {
        task_id: channel_key(&c),
        text: "Nothing yet.".into(),
    });
    let f = feed(&h, &c);
    assert_eq!(f.last().unwrap().text, "Nothing yet.");
    assert_eq!(f.last().unwrap().author, Author::Coordinator);

    // The next ask goes into the same session, reopened if the engine lost it.
    ask(&mut h, &c, "And next week?");
    assert_eq!(turn(&eng).resume.as_deref(), Some("th-c"));
}

#[test]
fn the_agent_starts_tasks_with_its_tool() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "Pick seed kits for spring and order one");
    let _ = turn(&eng);
    h.engine_event(EngineEvent::ToolCall {
        task_id: channel_key(&c),
        call_id: "k1".into(),
        tool: tools::TASK_START.into(),
        arguments: json!({"title": "Pick seed kits for spring", "brief": "Pick three seed kits that ship by 14 Aug."}),
    });
    let t = h.store.ws.tasks()[0].clone();
    assert_eq!(t.title, "Pick seed kits for spring");
    assert_eq!(t.state, TaskState::Working);
    let w = turn(&eng);
    assert_eq!((w.task_id.as_str(), w.role), (t.id.as_str(), Role::Worker));
    assert_eq!(w.prompt, "Pick three seed kits that ship by 14 Aug.");
    match eng.try_recv().unwrap() {
        EngineCmd::ToolResult {
            call_id,
            text,
            success,
            ..
        } => {
            assert_eq!(call_id, "k1");
            assert!(success);
            assert_eq!(
                text,
                format!("Started task {}: Pick seed kits for spring.", t.id)
            );
        }
        other => panic!("{other:?}"),
    }
    let first = &h.store.ws.messages(&Place::Task(t.id.clone()))[0];
    assert_eq!(first.author, Author::Coordinator);

    // One line carries the agent's words and the task's card.
    h.engine_event(EngineEvent::Said {
        task_id: channel_key(&c),
        text: "I'll start on that.".into(),
    });
    h.engine_event(EngineEvent::Finished {
        task_id: channel_key(&c),
        result: Ok(()),
    });
    let f = feed(&h, &c);
    let n = f.len();
    assert_eq!(f[n - 1].text, "I'll start on that.");
    assert_eq!(f[n - 1].task_id.as_deref(), Some(t.id.as_str()));
    assert_eq!(f[n - 2].author, Author::You);

    // The next turn tells the agent where its tasks stand.
    ask(&mut h, &c, "How is it going?");
    assert!(turn(&eng).prompt.contains(&format!(
        "- [{}] Pick seed kits for spring (Working): Starting.",
        t.id
    )));
}

#[test]
fn a_task_the_agent_says_nothing_about_still_gets_its_card() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "Two things");
    let _ = turn(&eng);
    call(
        &mut h,
        &eng,
        &c,
        tools::TASK_START,
        json!({"title": "A", "brief": "do a"}),
    );
    h.engine_event(EngineEvent::Finished {
        task_id: channel_key(&c),
        result: Ok(()),
    });
    let f = feed(&h, &c);
    assert_eq!(f.last().unwrap().text, "");
    assert!(f.last().unwrap().task_id.is_some());
}

#[test]
fn the_agent_passes_follow_ups_stops_renames_and_posts() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Pick seed kits for spring");
    let t = h.store.ws.tasks()[0].clone();
    let _ = turn(&eng);
    h.engine_event(EngineEvent::Started {
        task_id: t.id.clone(),
        session: session("s1", "th1"),
    });

    ask(&mut h, &c, "Also ask about parking");
    let b = turn(&eng);
    assert!(b.prompt.contains(&format!("- [{}] Pick seed kits", t.id)));
    assert!(b.prompt.contains("task_message"));
    let (_, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::TASK_MESSAGE,
        json!({"task_id": t.id, "text": "Also ask each place about parking."}),
    );
    assert!(ok);
    // The words went into the task's own session, not a new task.
    assert_eq!(h.store.ws.tasks().len(), 1);
    let thread = h.store.ws.messages(&Place::Task(t.id.clone()));
    assert_eq!(thread.last().unwrap().author, Author::Coordinator);
    assert_eq!(
        thread.last().unwrap().text,
        "Also ask each place about parking."
    );

    // A task it cannot name gets a plain no, and nothing changes.
    let (text, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::TASK_MESSAGE,
        json!({"task_id": "t999", "text": "x"}),
    );
    assert!(!ok && text.contains("t999"), "{text}");

    let (_, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::TASK_RENAME,
        json!({"task_id": t.id, "title": "Seed kits"}),
    );
    assert!(ok);
    assert_eq!(h.store.ws.task(&t.id).unwrap().title, "Seed kits");

    let (_, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::CHANNEL_POST,
        json!({"text": "Checking prices."}),
    );
    assert!(ok);
    assert_eq!(feed(&h, &c).last().unwrap().text, "Checking prices.");

    h.engine_event(EngineEvent::ToolCall {
        task_id: channel_key(&c),
        call_id: "s".into(),
        tool: tools::TASK_STOP.into(),
        arguments: json!({"task_id": t.id}),
    });
    let cmds: Vec<_> = eng.try_iter().collect();
    assert!(
        cmds.contains(&EngineCmd::Stop {
            task_id: t.id.clone()
        }),
        "{cmds:?}"
    );
    let stopped = h.store.ws.task(&t.id).unwrap();
    assert_eq!(
        (stopped.state, stopped.failure.as_deref()),
        (TaskState::Stopped, None)
    );
    let item = feed(&h, &c).last().unwrap().clone();
    assert_eq!(item.item.unwrap().kind, ItemKind::Stop);

    let (_, ok) = call(&mut h, &eng, &c, "rm_rf", json!({}));
    assert!(!ok);
}

#[test]
fn the_agent_only_reads() {
    let (mut h, eng) = host();
    let c = home(&h);
    h.engine_event(EngineEvent::Asks {
        task_id: channel_key(&c),
        ask: approval("a1"),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: channel_key(&c),
            ask_id: "a1".into(),
            option_id: DECLINE.into()
        }
    );
    assert_eq!(h.store.ws.needs_you(), 0);
    h.engine_failed(&channel_key(&c), "hoocode is not installed", None);
    assert!(
        feed(&h, &c)
            .last()
            .unwrap()
            .text
            .ends_with("hoocode is not installed")
    );

    // A worker can't call the agent's tools.
    h.engine_event(EngineEvent::ToolCall {
        task_id: "t1".into(),
        call_id: "x".into(),
        tool: tools::TASK_START.into(),
        arguments: json!({}),
    });
    assert!(matches!(
        eng.try_recv().unwrap(),
        EngineCmd::ToolResult { success: false, .. }
    ));
}

/// A chat (id `q1`) whose agent is waiting on approval `a1`. Returns the ask item's id.
fn chat_waiting_on_approval(h: &mut Host, eng: &mpsc::Receiver<EngineCmd>) -> String {
    assert_eq!(
        h.client(ClientMessage::NewChat {
            chat_id: "q1".into(),
            text: "Make a kite picture".into(),
            attachments: vec![],
        }),
        None
    );
    let _ = turn(eng);
    h.engine_event(EngineEvent::Asks {
        task_id: channel_key("q1"),
        ask: approval("a1"),
    });
    feed(h, "q1").last().unwrap().id.clone()
}

#[test]
fn a_chats_approval_goes_to_the_person() {
    let (mut h, eng) = host();
    let item_id = chat_waiting_on_approval(&mut h, &eng);
    // Nothing was sent to the engine: the person is asked instead of a silent decline.
    assert!(eng.try_recv().is_err());
    assert_eq!(
        h.store
            .ws
            .channel("q1")
            .unwrap()
            .ask
            .as_ref()
            .map(|a| a.id.as_str()),
        Some("a1")
    );
    // "Approve for this task" is relabelled for a chat, keeping its id.
    let stored = h.store.ws.channel("q1").unwrap().ask.clone().unwrap();
    assert_eq!(
        stored
            .options
            .iter()
            .find(|o| o.id == hoomate_engine::APPROVE_TASK)
            .unwrap()
            .label,
        "Approve for this chat"
    );
    let item = feed(&h, "q1").last().unwrap().clone();
    assert_eq!(item.id, item_id);
    assert_eq!(item.text, "Change these files?");
    let fi = item.item.clone().unwrap();
    assert_eq!((fi.kind, fi.ask_id.as_deref()), (ItemKind::Ask, Some("a1")));

    h.client(ClientMessage::AnswerChannel {
        channel_id: "q1".into(),
        ask_id: "a1".into(),
        option_id: "approve".into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: channel_key("q1"),
            ask_id: "a1".into(),
            option_id: "approve".into()
        }
    );
    assert!(h.store.ws.channel("q1").unwrap().ask.is_none());
    let settled = feed(&h, "q1")
        .into_iter()
        .find(|m| m.id == item_id)
        .unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("You approved.")
    );
}

#[test]
fn a_chats_approval_can_be_declined() {
    let (mut h, eng) = host();
    let item_id = chat_waiting_on_approval(&mut h, &eng);
    assert!(eng.try_recv().is_err());
    h.client(ClientMessage::AnswerChannel {
        channel_id: "q1".into(),
        ask_id: "a1".into(),
        option_id: DECLINE.into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: channel_key("q1"),
            ask_id: "a1".into(),
            option_id: DECLINE.into()
        }
    );
    assert!(h.store.ws.channel("q1").unwrap().ask.is_none());
    let settled = feed(&h, "q1")
        .into_iter()
        .find(|m| m.id == item_id)
        .unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("You declined.")
    );
}

#[test]
fn words_typed_during_a_chats_approval_are_refused_and_nothing_is_posted() {
    let (mut h, eng, dir) = host_on_disk("chat-approval-words");
    let _item_id = chat_waiting_on_approval(&mut h, &eng);
    let folder = h.store.ws.channel("q1").unwrap().folder.clone();
    let before = feed(&h, "q1").len();
    let reason = refusal(h.client(ClientMessage::Ask {
        channel_id: "q1".into(),
        text: "make it blue".into(),
        task_id: None,
        mode: AskMode::Auto,
        attachments: vec![file("kite.png", b"png")],
    }));
    assert_eq!(
        reason,
        "This chat is waiting for your approval. Answer it first, then reply."
    );
    assert_eq!(feed(&h, "q1").len(), before);
    assert!(h.store.ws.channel("q1").unwrap().ask.is_some());
    assert!(eng.try_recv().is_err());
    // The file was not saved either: the refusal came first.
    assert!(
        !std::path::Path::new(&folder)
            .join("attachments/kite.png")
            .exists()
    );

    // Starting fresh still clears the ask, as it did before.
    ask(&mut h, "q1", "/new");
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Forget {
            task_id: channel_key("q1")
        }
    );
    assert!(h.store.ws.channel("q1").unwrap().ask.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_a_chat_asks_meanwhile_waits_its_turn() {
    let (mut h, eng) = host();
    let _item_id = chat_waiting_on_approval(&mut h, &eng);
    let asks = |h: &mut Host, id: &str| {
        h.engine_event(EngineEvent::Asks {
            task_id: channel_key("q1"),
            ask: approval(id),
        })
    };
    let open = |h: &Host| {
        let ask = h.store.ws.channel("q1").unwrap().ask.clone();
        ask.map(|a| a.id)
    };
    let before = feed(&h, "q1").len();
    asks(&mut h, "a2");
    asks(&mut h, "a3");
    asks(&mut h, "a4");
    // Nothing is declined for the person, and nothing is lost.
    assert!(eng.try_recv().is_err());
    assert_eq!(open(&h).as_deref(), Some("a1"));
    assert_eq!(feed(&h, "q1").len(), before);
    // One of them was settled elsewhere before its turn.
    h.engine_event(EngineEvent::AskSettled {
        task_id: channel_key("q1"),
        ask_id: "a2".into(),
    });
    for (id, option, next) in [("a1", DECLINE, Some("a3")), ("a3", "approve", Some("a4"))] {
        h.client(ClientMessage::AnswerChannel {
            channel_id: "q1".into(),
            ask_id: id.into(),
            option_id: option.into(),
        });
        assert_eq!(
            eng.try_recv().unwrap(),
            EngineCmd::Answer {
                task_id: channel_key("q1"),
                ask_id: id.into(),
                option_id: option.into()
            }
        );
        assert_eq!(open(&h).as_deref(), next);
        let item = feed(&h, "q1").last().unwrap().item.clone().unwrap();
        assert_eq!((item.ask_id.as_deref(), item.settled), (next, None));
    }
    // The turn ends: nothing of it is asked any more.
    asks(&mut h, "a5");
    h.engine_event(EngineEvent::Finished {
        task_id: channel_key("q1"),
        result: Ok(()),
    });
    assert_eq!(open(&h), None);
    assert!(h.asks_next.is_empty() && h.began.is_empty());
}

#[test]
fn two_questions_of_a_task_are_both_answered() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask_in(&mut h, &c, "Sort the photos", AskMode::Task);
    let id = turn(&eng).task_id;
    for ask in ["a1", "a2"] {
        h.engine_event(EngineEvent::Asks {
            task_id: id.clone(),
            ask: approval(ask),
        });
    }
    for ask in ["a1", "a2"] {
        let t = h.store.ws.task(&id).unwrap();
        assert_eq!(t.state, TaskState::NeedsYou);
        assert_eq!(t.ask.as_ref().unwrap().id, ask);
        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: ask.into(),
            option_id: "approve".into(),
        });
        assert!(matches!(eng.try_recv(), Ok(EngineCmd::Answer { ask_id, .. }) if ask_id == ask));
    }
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);
}

#[test]
fn files_a_script_made_are_kept_too() {
    let (mut h, eng, dir) = host_on_disk("found");
    h.client(ClientMessage::NewChat {
        chat_id: "q1".into(),
        text: "Draw the beds".into(),
        attachments: vec![file("mine.png", b"\x89PNG\r\n\x1a\nmine")],
    });
    let _ = turn(&eng);
    let folder = std::path::PathBuf::from(&h.store.ws.channel("q1").unwrap().folder);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let write = |name: &str, at: Option<std::time::SystemTime>| {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        if let Some(at) = at {
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(at).unwrap();
        }
    };
    write("before.html", Some(old));
    // The disk's clock ticks more slowly than the one that notes when a turn began.
    std::thread::sleep(std::time::Duration::from_millis(20));
    for made in [
        "charts/beds.png",
        "beds.html",
        "plot.py",
        ".cache/x.png",
        "node_modules/a/r.md",
    ] {
        write(made, None);
    }
    h.engine_event(EngineEvent::Finished {
        task_id: channel_key("q1"),
        result: Ok(()),
    });
    let mut docs: Vec<String> = feed(&h, "q1")
        .last()
        .unwrap()
        .documents
        .iter()
        .map(|d| d.path.clone())
        .collect();
    docs.sort();
    assert_eq!(docs, ["beds.html", "charts/beds.png"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn approve_for_this_chat_settles_as_for_this_chat() {
    let (mut h, eng) = host();
    let item_id = chat_waiting_on_approval(&mut h, &eng);
    h.client(ClientMessage::AnswerChannel {
        channel_id: "q1".into(),
        ask_id: "a1".into(),
        option_id: hoomate_engine::APPROVE_TASK.into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: channel_key("q1"),
            ask_id: "a1".into(),
            option_id: hoomate_engine::APPROVE_TASK.into()
        }
    );
    let settled = feed(&h, "q1")
        .into_iter()
        .find(|m| m.id == item_id)
        .unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("You approved for this chat.")
    );
}

#[test]
fn a_reply_during_a_task_approval_is_refused_and_nothing_is_posted() {
    let (mut h, eng, dir) = host_on_disk("reply-approval-refused");
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = turn(&eng);
    h.engine_event(EngineEvent::Asks {
        task_id: id.clone(),
        ask: approval("ask1"),
    });
    let folder = h.store.ws.channel(&c).unwrap().folder.clone();
    let feed_before = feed(&h, &c).len();
    let thread_before = h.store.ws.messages(&Place::Task(id.clone())).len();
    let reason = refusal(h.client(ClientMessage::Reply {
        task_id: id.clone(),
        text: "make it blue".into(),
        attachments: vec![file("kite.png", b"png")],
    }));
    assert_eq!(
        reason,
        "Plan the trip is waiting for your approval. Answer it first, then reply."
    );
    assert_eq!(feed(&h, &c).len(), feed_before);
    assert_eq!(
        h.store.ws.messages(&Place::Task(id.clone())).len(),
        thread_before
    );
    assert!(h.store.ws.task(&id).unwrap().ask.is_some());
    assert!(eng.try_recv().is_err());
    assert!(
        !std::path::Path::new(&folder)
            .join("attachments/kite.png")
            .exists()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_forgotten_chats_ask_is_dropped_not_left_locking_typing() {
    // Deleting a chat forgets its session: its ask goes with it, settled.
    let (mut h, eng) = host();
    let item_id = chat_waiting_on_approval(&mut h, &eng);
    h.client(ClientMessage::Delete {
        channel_id: "q1".into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Forget {
            task_id: channel_key("q1")
        }
    );
    assert!(h.store.ws.channel("q1").unwrap().ask.is_none());
    let settled = feed(&h, "q1")
        .into_iter()
        .find(|m| m.id == item_id)
        .unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("This channel was deleted.")
    );
    // Brought back (Undo), the chat takes words again instead of refusing them.
    h.client(ClientMessage::Undelete {
        channel_id: "q1".into(),
    });
    ask(&mut h, "q1", "hello again");
    assert_eq!(turn(&eng).task_id, channel_key("q1"));
}

#[test]
fn an_engine_failure_drops_a_chats_unanswerable_ask() {
    let (mut h, eng) = host();
    let item_id = chat_waiting_on_approval(&mut h, &eng);
    h.engine_failed(&channel_key("q1"), "hoocode is not installed", Some("a1"));
    assert!(eng.try_recv().is_err());
    assert!(h.store.ws.channel("q1").unwrap().ask.is_none());
    let settled = feed(&h, "q1")
        .into_iter()
        .find(|m| m.id == item_id)
        .unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("The question ended.")
    );
    // Typing is not locked behind the dead ask.
    ask(&mut h, "q1", "hello again");
    assert_eq!(turn(&eng).task_id, channel_key("q1"));
}

#[test]
fn a_failed_turn_keeps_the_live_ask() {
    let (mut h, eng) = host();
    let item_id = chat_waiting_on_approval(&mut h, &eng);
    // A failed Turn (no ask involved: the person's words in flight when the Asks
    // event landed) must not drop the approval hoocode is still blocked on.
    h.engine_failed(&channel_key("q1"), "the steer failed", None);
    assert_eq!(
        h.store.ws.channel("q1").unwrap().ask.as_ref().unwrap().id,
        "a1"
    );
    // A failure about another ask concerns that one, not the open one.
    h.engine_failed(&channel_key("q1"), "answer failed", Some("a2"));
    assert_eq!(
        h.store.ws.channel("q1").unwrap().ask.as_ref().unwrap().id,
        "a1"
    );
    let item = feed(&h, "q1")
        .into_iter()
        .find(|m| m.id == item_id)
        .unwrap();
    assert_eq!(item.item.unwrap().settled, None);
    // And the open ask can still be answered.
    h.client(ClientMessage::AnswerChannel {
        channel_id: "q1".into(),
        ask_id: "a1".into(),
        option_id: "approve".into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: channel_key("q1"),
            ask_id: "a1".into(),
            option_id: "approve".into()
        }
    );
}

#[test]
fn archiving_a_channel_drops_its_ask() {
    let (mut h, eng) = host();
    add(&mut h, "Personal", "Garden plan");
    let c = h.store.ws.channels.last().unwrap().id.clone();
    h.engine_event(EngineEvent::Asks {
        task_id: channel_key(&c),
        ask: Ask {
            id: "q1".into(),
            kind: AskKind::Input,
            question: "Which city?".into(),
            detail: String::new(),
            options: vec![choice("o0", "Goa", OptionStyle::Primary)],
        },
    });
    let item_id = feed(&h, &c).last().unwrap().id.clone();
    let mut edit = h.store.ws.channel(&c).unwrap().clone();
    edit.archived = true;
    assert_eq!(
        h.client(ClientMessage::EditChannel {
            channel: Box::new(edit)
        }),
        None
    );
    assert!(eng.try_iter().any(|cmd| cmd
        == EngineCmd::Forget {
            task_id: channel_key(&c)
        }));
    let archived = h.store.ws.channel(&c).unwrap();
    assert!(archived.archived && archived.ask.is_none());
    let settled = feed(&h, &c).into_iter().find(|m| m.id == item_id).unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("The session was closed.")
    );
}

fn choice(id: &str, label: &str, style: OptionStyle) -> AskOption {
    AskOption {
        id: id.into(),
        label: label.into(),
        style,
    }
}

#[test]
fn the_agents_question_is_the_channels_ask() {
    let (mut h, eng) = host();
    let c = home(&h);
    let question = Ask {
        id: "q1".into(),
        kind: AskKind::Input,
        question: "Which city?".into(),
        detail: String::new(),
        options: vec![
            choice("o0", "Goa", OptionStyle::Primary),
            choice("o1", "Pune", OptionStyle::Default),
        ],
    };
    h.engine_event(EngineEvent::Asks {
        task_id: channel_key(&c),
        ask: question.clone(),
    });
    assert_eq!(
        h.store.ws.channel(&c).unwrap().ask.as_ref(),
        Some(&question)
    );
    assert_eq!(h.store.ws.needs_you(), 1);
    let item = feed(&h, &c).last().unwrap().clone();
    assert_eq!(item.text, "Which city?");
    let fi = item.item.clone().unwrap();
    assert_eq!((fi.kind, fi.ask_id.as_deref()), (ItemKind::Ask, Some("q1")));

    h.client(ClientMessage::AnswerChannel {
        channel_id: c.clone(),
        ask_id: "q1".into(),
        option_id: "o1".into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: channel_key(&c),
            ask_id: "q1".into(),
            option_id: "o1".into()
        }
    );
    assert!(h.store.ws.channel(&c).unwrap().ask.is_none());
    // The item settled in place: same message, no new one.
    let settled = feed(&h, &c).into_iter().find(|m| m.id == item.id).unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("You chose Pune.")
    );
    assert_eq!(h.store.ws.needs_you(), 0);

    // Words typed while it asks answer the question, not a new turn.
    h.engine_event(EngineEvent::Asks {
        task_id: channel_key(&c),
        ask: Ask {
            id: "q2".into(),
            ..question
        },
    });
    ask(&mut h, &c, "Somewhere by the sea");
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::AnswerText {
            task_id: channel_key(&c),
            ask_id: "q2".into(),
            text: "Somewhere by the sea".into()
        }
    );
}

#[test]
fn a_task_waits_is_answered_and_finishes_with_a_result() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = eng.try_recv();
    h.engine_event(EngineEvent::Started {
        task_id: id.clone(),
        session: session("s1", "th1"),
    });
    h.engine_event(EngineEvent::Asks {
        task_id: id.clone(),
        ask: approval("ask1"),
    });
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(t.state, TaskState::NeedsYou);
    assert_eq!(h.store.ws.needs_you(), 1);
    let ask_item = feed(&h, &c).last().unwrap().clone();
    assert_eq!(
        ask_item.text,
        "Plan the trip needs you: Change these files?"
    );
    assert_eq!(
        ask_item.item.as_ref().unwrap().ask_id.as_deref(),
        Some("ask1")
    );

    // A wrong ask id (answered elsewhere) does nothing.
    h.client(ClientMessage::Answer {
        task_id: id.clone(),
        ask_id: "old".into(),
        option_id: "approve".into(),
    });
    assert!(eng.try_recv().is_err());
    // A reply does not settle an approval.
    h.client(ClientMessage::Reply {
        attachments: vec![],
        task_id: id.clone(),
        text: "only sea-facing".into(),
    });
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::NeedsYou);
    assert!(eng.try_recv().is_err());

    h.client(ClientMessage::Answer {
        task_id: id.clone(),
        ask_id: "ask1".into(),
        option_id: "approve".into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Answer {
            task_id: id.clone(),
            ask_id: "ask1".into(),
            option_id: "approve".into()
        }
    );
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);
    let settled = feed(&h, &c)
        .into_iter()
        .find(|m| m.id == ask_item.id)
        .unwrap();
    assert_eq!(
        settled.item.unwrap().settled.as_deref(),
        Some("You approved.")
    );

    let folder = h.store.ws.channel(&c).unwrap().folder.clone();
    let doc = |p: &str, chosen: bool| EngineEvent::Wrote {
        task_id: id.clone(),
        files: vec![Document {
            path: format!("{folder}/{p}"),
            kind: if chosen {
                "markdown".into()
            } else {
                "file".into()
            },
            title: p.into(),
        }],
        chosen,
    };
    h.engine_event(doc("scratch.md", false));
    h.engine_event(doc("plan.md", true));
    h.engine_event(EngineEvent::Said {
        task_id: id.clone(),
        text: "Found 3 seed kits.\n\nDetails follow.".into(),
    });
    h.engine_event(EngineEvent::Finished {
        task_id: id.clone(),
        result: Ok(()),
    });
    let t = h.store.ws.task(&id).unwrap().clone();
    assert_eq!(
        (t.state, t.closed, t.ask.is_none()),
        (TaskState::Done, false, true)
    );
    assert_eq!(h.store.ws.needs_you(), 0);
    let result = feed(&h, &c).last().unwrap().clone();
    assert_eq!(result.text, "Found 3 seed kits. …");
    let fi = result.item.clone().unwrap();
    assert_eq!(fi.kind, ItemKind::Result);
    // hoocode named plan.md as the result, so the scratch file is left out.
    assert_eq!(
        fi.documents,
        vec![Document {
            path: "plan.md".into(),
            kind: "markdown".into(),
            title: "plan.md".into()
        }]
    );
    // The same file shows as an attachment on the worker's last words in the task's thread.
    let said = h
        .store
        .ws
        .messages(&Place::Task(id.clone()))
        .iter()
        .rev()
        .find(|m| m.author == Author::Worker)
        .unwrap()
        .clone();
    assert_eq!(said.documents, fi.documents);

    h.client(ClientMessage::Close {
        task_id: id.clone(),
    });
    let t = h.store.ws.task(&id).unwrap();
    assert!(t.closed && t.state == TaskState::Done);
    let closed = feed(&h, &c)
        .into_iter()
        .find(|m| m.id == result.id)
        .unwrap();
    assert_eq!(closed.item.unwrap().settled.as_deref(), Some("Closed."));
    h.client(ClientMessage::Reopen {
        task_id: id.clone(),
    });
    assert!(!h.store.ws.task(&id).unwrap().closed);
    // The result is open again: its line no longer says Closed, and its actions are drawn.
    let reopened = feed(&h, &c)
        .into_iter()
        .find(|m| m.id == result.id)
        .unwrap();
    assert_eq!(reopened.item.unwrap().settled, None);

    // A reply to a done task asks for a change: it works again in the same session.
    h.client(ClientMessage::Reply {
        attachments: vec![],
        task_id: id.clone(),
        text: "Make it four".into(),
    });
    let b = turn(&eng);
    assert_eq!(
        (b.prompt.as_str(), b.resume.as_deref()),
        ("Make it four", Some("th1"))
    );
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);

    // This later turn that makes a file but says nothing leaves the earlier words as they were.
    h.engine_event(doc("budget.md", true));
    h.engine_event(EngineEvent::Finished {
        task_id: id.clone(),
        result: Ok(()),
    });
    let earlier = h
        .store
        .ws
        .messages(&Place::Task(id.clone()))
        .iter()
        .find(|m| m.id == said.id)
        .unwrap()
        .clone();
    assert_eq!(earlier.documents, fi.documents);
}

#[test]
fn reopening_a_closed_wait_keeps_its_ask_closed() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = eng.try_recv();
    h.engine_event(EngineEvent::Started {
        task_id: id.clone(),
        session: session("s1", "th1"),
    });
    h.engine_event(EngineEvent::Asks {
        task_id: id.clone(),
        ask: approval("ask1"),
    });
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::NeedsYou);
    let ask_item = feed(&h, &c).last().unwrap().clone();

    // Dropping a task that waits on an ask settles the ask, and stops the task.
    h.client(ClientMessage::Close {
        task_id: id.clone(),
    });
    let settled = |h: &Host| {
        feed(h, &c)
            .into_iter()
            .find(|m| m.id == ask_item.id)
            .and_then(|m| m.item.unwrap().settled)
    };
    assert_eq!(settled(&h).as_deref(), Some("Dropped."));
    let t = h.store.ws.task(&id).unwrap();
    assert!(t.closed && t.state == TaskState::Stopped);

    // Undo only un-settles a result, so the ask stays over.
    h.client(ClientMessage::Reopen {
        task_id: id.clone(),
    });
    assert!(!h.store.ws.task(&id).unwrap().closed);
    assert_eq!(settled(&h).as_deref(), Some("Dropped."));
}

#[test]
fn a_worker_question_is_answered_in_words() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = eng.try_recv();
    h.engine_event(EngineEvent::Asks {
        task_id: id.clone(),
        ask: Ask {
            id: "q".into(),
            kind: AskKind::Input,
            question: "Which week?".into(),
            detail: String::new(),
            options: vec![],
        },
    });
    h.client(ClientMessage::Reply {
        attachments: vec![],
        task_id: id.clone(),
        text: "The second".into(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::AnswerText {
            task_id: id.clone(),
            ask_id: "q".into(),
            text: "The second".into()
        }
    );
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);
}

#[test]
fn a_failed_task_says_why_and_can_go_on_or_start_over() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip\nfor four");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = eng.try_recv();
    h.engine_event(EngineEvent::Started {
        task_id: id.clone(),
        session: session("s1", "th1"),
    });
    h.engine_event(EngineEvent::Finished {
        task_id: id.clone(),
        result: Err("rate limited".into()),
    });
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(
        (t.state, t.failure.as_deref()),
        (TaskState::Stopped, Some("rate limited"))
    );
    assert_eq!(
        feed(&h, &c).last().unwrap().text,
        "Plan the trip failed: rate limited."
    );

    h.client(ClientMessage::Resume {
        task_id: id.clone(),
    });
    let b = turn(&eng);
    assert_eq!(
        (b.prompt.as_str(), b.resume.as_deref()),
        ("Go on.", Some("th1"))
    );
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!((t.state, t.failure.as_deref()), (TaskState::Working, None));

    h.engine_event(EngineEvent::Finished {
        task_id: id.clone(),
        result: Err("stopped".into()),
    });
    h.client(ClientMessage::Restart {
        task_id: id.clone(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Forget {
            task_id: id.clone()
        }
    );
    let b = turn(&eng);
    assert_eq!(
        (b.prompt.as_str(), b.resume),
        ("Plan the trip\nfor four", None)
    );
    assert!(h.store.ws.task(&id).unwrap().session.is_none());
}

#[test]
fn tasks_beyond_the_limit_wait_in_line() {
    let (mut h, eng) = host_with(Settings {
        max_running: 2,
        ..Settings::default()
    });
    let c = home(&h);
    for n in ["one", "two", "three"] {
        ask(&mut h, &c, &format!("/task {n}"));
    }
    let started: Vec<String> = eng
        .try_iter()
        .map(|cmd| match cmd {
            EngineCmd::Turn(b) => words(&b),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(started, ["one", "two"]);
    let ids = ids_of(&h, &["one", "two", "three"]);
    let third = h.store.ws.task(&ids[2]).unwrap().clone();
    assert!(third.queued && third.state == TaskState::Working);
    assert_eq!(third.summary, WAITING_IN_LINE);
    // A reply while it waits goes with its first turn.
    h.client(ClientMessage::Reply {
        attachments: vec![],
        task_id: ids[2].clone(),
        text: "quickly".into(),
    });
    assert!(eng.try_recv().is_err());

    // A task that waits on the person frees its place.
    h.engine_event(EngineEvent::Asks {
        task_id: ids[0].clone(),
        ask: approval("a"),
    });
    let b = turn(&eng);
    assert_eq!(
        (b.task_id.as_str(), words(&b).as_str()),
        (ids[2].as_str(), "three\n\nquickly")
    );
    assert!(!h.store.ws.task(&ids[2]).unwrap().queued);

    // Answered, it runs past the limit for a while; nothing new starts until two finish.
    h.client(ClientMessage::Answer {
        task_id: ids[0].clone(),
        ask_id: "a".into(),
        option_id: "approve".into(),
    });
    let _ = eng.try_recv();
    ask(&mut h, &c, "/task four");
    assert!(eng.try_recv().is_err());
    h.engine_event(EngineEvent::Finished {
        task_id: ids[1].clone(),
        result: Ok(()),
    });
    assert!(eng.try_recv().is_err());
    h.engine_event(EngineEvent::Finished {
        task_id: ids[0].clone(),
        result: Ok(()),
    });
    assert_eq!(words(&turn(&eng)), "four");

    // Stopping a task that waits takes it out of line.
    ask(&mut h, &c, "/task five");
    ask(&mut h, &c, "/task six");
    let six = ids_of(&h, &["six"]).remove(0);
    let _: Vec<_> = eng.try_iter().collect();
    h.client(ClientMessage::Stop {
        task_id: six.clone(),
    });
    assert!(
        eng.try_recv().is_err(),
        "a task in line has no worker to stop"
    );
    assert_eq!(h.store.ws.task(&six).unwrap().state, TaskState::Stopped);
}

#[test]
fn only_a_task_that_needs_another_waits_for_it() {
    let (mut h, eng) = host();
    let c = home(&h);
    let start = |h: &mut Host, title: &str, after: &[&str]| {
        call(
            h,
            &eng,
            &c,
            "task_start",
            json!({"title": title, "brief": title, "after": after}),
        )
    };
    assert!(start(&mut h, "Read", &[]).1);
    let read = ids_of(&h, &["Read"]).remove(0);
    // Nothing to wait for: it starts at once, beside the first one.
    assert!(start(&mut h, "Draw", &[]).0.ends_with(": Draw."));
    let (said, ok) = start(&mut h, "Write", &[&read]);
    assert!(ok && said.contains("Waits for “Read”"), "{said}");
    assert!(!start(&mut h, "No", &["t99"]).1);
    let ids = ids_of(&h, &["Draw", "Write"]);
    let queued = |h: &Host, id: &str| h.store.ws.task(id).unwrap().queued;
    assert!(!queued(&h, &ids[0]) && queued(&h, &ids[1]));

    // Another end changes nothing; its own does, and hands over what was made.
    let end = |h: &mut Host, id: &str| {
        h.engine_event(EngineEvent::Finished {
            task_id: id.into(),
            result: Ok(()),
        });
    };
    end(&mut h, &ids[0]);
    assert!(queued(&h, &ids[1]));
    h.engine_event(EngineEvent::Said {
        task_id: read.clone(),
        text: "There are 12 beds.".into(),
    });
    end(&mut h, &read);
    assert!(!queued(&h, &ids[1]));
    // From here on it waits for nobody, also when the other one is opened again.
    assert!(h.store.ws.task(&ids[1]).unwrap().after.is_empty());
    assert_eq!(
        turn(&eng).prompt,
        "Write\n\nThe task before this one, “Read”, is done: There are 12 beds."
    );

    // A task that is done already holds nobody.
    assert!(start(&mut h, "More", &[&read]).0.ends_with(": More."));
}

#[test]
fn a_waiting_task_can_go_without_the_other_one() {
    let (mut h, eng) = host();
    let c = home(&h);
    call(
        &mut h,
        &eng,
        &c,
        "task_start",
        json!({"title": "A", "brief": "Do A."}),
    );
    let a = ids_of(&h, &["A"]).remove(0);
    call(
        &mut h,
        &eng,
        &c,
        "task_start",
        json!({"title": "B", "brief": "Do B.", "after": [a]}),
    );
    let b = ids_of(&h, &["B"]).remove(0);
    h.client(ClientMessage::Stop { task_id: b.clone() });
    assert!(eng.try_recv().is_err());
    h.client(ClientMessage::Resume { task_id: b.clone() });
    // Its agent never heard the brief, so it gets it now, and who else is at work here.
    let brief = turn(&eng);
    assert_eq!(words(&brief), "Do B.\n\nGo on.");
    assert!(
        brief
            .prompt
            .contains("Also at work in this folder now: “A”.")
    );
    assert!(h.store.ws.task(&b).unwrap().after.is_empty());
}

#[test]
fn the_agent_sees_what_its_tasks_do() {
    let (mut h, eng) = host();
    let c = home(&h);
    call(
        &mut h,
        &eng,
        &c,
        "task_start",
        json!({"title": "Login", "brief": "Fix it."}),
    );
    let id = ids_of(&h, &["Login"]).remove(0);
    h.engine_event(EngineEvent::Started {
        task_id: id.clone(),
        session: session("s", "th"),
    });
    for text in ["Ran cd app && cargo test", "Ran cd app && cargo test"] {
        h.engine_event(EngineEvent::Did {
            task_id: id.clone(),
            text: text.into(),
        });
    }
    // Twice the same is one line.
    assert_eq!(h.store.ws.messages(&Place::Task(id.clone())).len(), 2);
    ask(&mut h, &c, "How far is it?");
    let heard = turn(&eng).prompt;
    assert!(
        heard.contains("Login (Working): Ran the tests, just now."),
        "{heard}"
    );
    let (look, ok) = call(&mut h, &eng, &c, "task_look", json!({"task_id": id}));
    assert!(ok && look.contains("- Ran the tests, just now"), "{look}");
    assert!(!call(&mut h, &eng, &c, "task_look", json!({"task_id": "t99"})).1);
}

#[test]
fn ask_first_and_composer_modes() {
    let (mut h, eng) = host_with(Settings {
        start_tasks_without_asking: false,
        ..Settings::default()
    });
    let c = home(&h);
    ask(&mut h, &c, "Tidy the notes");
    assert!(turn(&eng).prompt.contains(ASK_FIRST));
    ask_in(&mut h, &c, "What's in the notes?", AskMode::Answer);
    let p = turn(&eng).prompt;
    assert!(p.contains(ANSWER_ONLY) && !p.contains(ASK_FIRST), "{p}");
    ask_in(&mut h, &c, "Tidy the notes", AskMode::Task);
    let w = turn(&eng);
    assert_eq!(
        (w.role, w.prompt.as_str()),
        (Role::Worker, "Tidy the notes")
    );
    assert_eq!(h.store.ws.tasks().len(), 1);
}

#[test]
fn slash_task_and_slash_new() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip\nno rush");
    let t = h.store.ws.tasks()[0].clone();
    assert_eq!(t.title, "Plan the trip");
    let w = turn(&eng);
    assert_eq!(w.role, Role::Worker);
    assert!(w.prompt.ends_with("no rush"));

    h.engine_event(EngineEvent::Started {
        task_id: channel_key(&c),
        session: session("s", "th"),
    });
    assert!(h.store.ws.channel(&c).unwrap().session.is_some());
    ask(&mut h, &c, "/new");
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Forget {
            task_id: channel_key(&c)
        }
    );
    let ch = h.store.ws.channel(&c).unwrap();
    assert!(ch.session.is_none() && ch.context.items.is_empty());
    assert_eq!(ch.context.checkpoints[0].name, "Plan the trip");
    ask(&mut h, &c, "hello");
    assert_eq!(turn(&eng).resume, None);
}

#[test]
fn a_reply_after_a_restart_reopens_the_same_session() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task x");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = turn(&eng);
    h.engine_event(EngineEvent::Started {
        task_id: id.clone(),
        session: session("s1", "th1"),
    });
    h.boot("laptop");
    assert_eq!(h.store.ws.tasks()[0].state, TaskState::Stopped);
    h.client(ClientMessage::Reply {
        attachments: vec![],
        task_id: id.clone(),
        text: "go on".into(),
    });
    let b = turn(&eng);
    assert_eq!(
        (b.task_id.as_str(), b.prompt.as_str(), b.resume.as_deref()),
        (id.as_str(), "go on", Some("th1"))
    );
    assert_eq!(h.store.ws.tasks()[0].state, TaskState::Working);
}

#[test]
fn boot_brings_older_state_up_to_date() {
    let (mut h, eng) = host_with(Settings {
        max_running: 1,
        ..Settings::default()
    });
    let c = home(&h);
    ask(&mut h, &c, "/task a");
    ask(&mut h, &c, "/task b");
    let _: Vec<_> = eng.try_iter().collect();
    let ids = ids_of(&h, &["a", "b"]);
    // A task from before v0.2 that waited on its review.
    let mut old = h.store.ws.task(&ids[0]).unwrap().clone();
    old.state = TaskState::NeedsYou;
    old.ask = Some(Ask {
        id: "r".into(),
        kind: AskKind::Review,
        question: "Ready for you to look over.".into(),
        detail: String::new(),
        options: vec![],
    });
    h.store.commit(Change::Task { task: old });
    h.boot("laptop");
    let a = h.store.ws.task(&ids[0]).unwrap();
    assert_eq!((a.state, a.ask.is_none()), (TaskState::Done, true));
    // The task that waited in line waits again, and its place is free now.
    let b = turn(&eng);
    assert_eq!(
        (b.task_id.as_str(), b.prompt.as_str()),
        (ids[1].as_str(), "b")
    );
}

#[test]
fn channels_join_groups_by_name() {
    let (mut h, _) = host();
    h.client(ClientMessage::AddChannel {
        group: "Personal".into(),
        name: "Garden plan".into(),
        folder: None,
        emoji: String::new(),
        description: String::new(),
        group_emoji: String::new(),
        group_id: None,
    });
    h.client(ClientMessage::AddChannel {
        group: "personal".into(),
        name: "Paperwork".into(),
        folder: None,
        emoji: String::new(),
        description: String::new(),
        group_emoji: String::new(),
        group_id: None,
    });
    h.client(ClientMessage::AddChannel {
        group: "Personal".into(),
        name: "garden plan".into(),
        folder: None,
        emoji: String::new(),
        description: String::new(),
        group_emoji: String::new(),
        group_id: None,
    });
    assert_eq!(h.store.ws.groups.len(), 1);
    assert_eq!(h.store.ws.channels.len(), 3);
    assert!(
        h.store.ws.channels[1]
            .folder
            .ends_with("personal-garden-plan")
    );
}

#[test]
fn titles_and_slugs() {
    assert_eq!(relative("/w/a/b.md", "/w/"), "a/b.md");
    assert_eq!(relative("/x/b.md", "/w"), "/x/b.md");
    assert_eq!(title_of("\n  hello  \nworld"), "hello");
    let long = "Book a table for six on Saturday evening somewhere quiet near Bandra with parking";
    let t = title_of(long);
    assert!(t.chars().count() <= 61 && t.ends_with('…'), "{t}");
    assert_eq!(slug("Work / Inkuno!"), "work-inkuno");
    assert_eq!(slug("!!"), "channel");
}

fn refusal(m: Option<HostMessage>) -> String {
    match m {
        Some(HostMessage::Refused { reason }) => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn add(h: &mut Host, group: &str, name: &str) -> Option<HostMessage> {
    h.client(ClientMessage::AddChannel {
        group: group.into(),
        name: name.into(),
        folder: None,
        group_id: None,
        emoji: String::new(),
        description: String::new(),
        group_emoji: String::new(),
    })
}

fn names_in(h: &Host, group_id: &str) -> Vec<String> {
    h.store
        .ws
        .channels_in(group_id)
        .map(|c| c.name.clone())
        .collect()
}

#[test]
fn channels_move_within_and_between_groups() {
    let (mut h, _) = host();
    for (g, n) in [
        ("Personal", "Garden plan"),
        ("Personal", "Paperwork"),
        ("Code", "Inkuno"),
    ] {
        assert_eq!(add(&mut h, g, n), None);
    }
    let personal = h.store.ws.groups[0].id.clone();
    let code = h.store.ws.groups[1].id.clone();
    let id = |h: &Host, name: &str| {
        h.store
            .ws
            .channels
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
            .clone()
    };
    // Up and down in a group.
    let paperwork = id(&h, "Paperwork");
    assert_eq!(
        h.client(ClientMessage::MoveChannel {
            channel_id: paperwork.clone(),
            group_id: personal.clone(),
            to_index: 0,
        }),
        None
    );
    assert_eq!(names_in(&h, &personal), ["Paperwork", "Garden plan"]);
    // Into another group, between its channels.
    h.client(ClientMessage::MoveChannel {
        channel_id: paperwork.clone(),
        group_id: code.clone(),
        to_index: 0,
    });
    assert_eq!(names_in(&h, &personal), ["Garden plan"]);
    assert_eq!(names_in(&h, &code), ["Paperwork", "Inkuno"]);
    // A name the group has already is refused; Home stays where it is.
    add(&mut h, "Personal", "Inkuno");
    let reason = refusal(h.client(ClientMessage::MoveChannel {
        channel_id: id(&h, "Inkuno"),
        group_id: personal.clone(),
        to_index: 0,
    }));
    assert_eq!(reason, "Personal has a channel called Inkuno already.");
    assert_eq!(
        refusal(h.client(ClientMessage::MoveChannel {
            channel_id: home(&h),
            group_id: code.clone(),
            to_index: 0,
        })),
        "General stays where it is."
    );
    // Groups move too.
    h.client(ClientMessage::MoveGroup {
        group_id: code.clone(),
        to_index: 0,
    });
    assert_eq!(h.store.ws.groups[0].id, code);
}

#[test]
fn channels_are_added_by_group_id_and_get_a_free_folder() {
    let dir = std::env::temp_dir().join(format!("hoomate-reorganise-{}", std::process::id()));
    let (tx, _rx) = mpsc::channel();
    let mut h = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000))
        .with_dirs(dir.join("channels"), dir.join("tasks"));
    h.boot("laptop");
    add(&mut h, "Personal", "Garden plan");
    let personal = h.store.ws.groups[0].id.clone();
    let garden = h.store.ws.channels.last().unwrap().clone();
    // Its old folder is taken: a channel renamed away from "Garden plan" keeps it.
    let mut renamed = garden.clone();
    renamed.name = "Yard".into();
    h.store.commit(Change::Channel { channel: renamed });
    assert_eq!(
        h.client(ClientMessage::AddChannel {
            group: String::new(),
            name: " Garden   plan ".into(),
            folder: None,
            group_id: Some(personal.clone()),
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
        }),
        None
    );
    let new = h.store.ws.channels.last().unwrap().clone();
    assert_eq!(new.name, "Garden plan");
    assert!(
        new.folder.ends_with("personal-garden-plan-2"),
        "{}",
        new.folder
    );
    assert!(std::path::Path::new(&new.folder).is_dir());
    assert_eq!(
        refusal(h.client(ClientMessage::AddChannel {
            group: String::new(),
            name: "x".into(),
            folder: None,
            group_id: Some("g999".into()),
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
        })),
        "That group is gone. It may have changed on another device."
    );
    assert_eq!(
        refusal(add(&mut h, "Personal", "  ")),
        "A channel needs a name."
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_you_set_win() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Pick seed kits");
    ask(&mut h, &c, "/task Book the plumber");
    let t = ids_of(&h, &["Pick seed kits"])[0].clone();
    let order: Vec<String> = h.store.ws.tasks().iter().map(|t| t.id.clone()).collect();
    assert_eq!(
        h.client(ClientMessage::RenameTask {
            task_id: t.clone(),
            title: "Seed kits".into(),
        }),
        None
    );
    let renamed = h.store.ws.task(&t).unwrap();
    assert_eq!(
        (renamed.title.as_str(), renamed.named_by_you),
        ("Seed kits", true)
    );
    // It keeps its place in the list.
    let after: Vec<String> = h.store.ws.tasks().iter().map(|t| t.id.clone()).collect();
    assert_eq!(order, after);
    // The agent may not rename it now.
    while eng.try_recv().is_ok() {}
    let (text, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::TASK_RENAME,
        json!({"task_id": t, "title": "Spring seeds"}),
    );
    assert!(!ok && text.contains("named by the person"), "{text}");
    assert_eq!(h.store.ws.task(&t).unwrap().title, "Seed kits");
    assert_eq!(
        refusal(h.client(ClientMessage::RenameTask {
            task_id: t,
            title: " ".into(),
        })),
        "A task needs a name."
    );
}

#[test]
fn archived_channels_take_no_new_work() {
    let (mut h, _) = host();
    add(&mut h, "Personal", "Garden plan");
    let mut garden = h.store.ws.channels.last().unwrap().clone();
    ask(&mut h, &garden.id, "/task Pick seed kits");
    let t = ids_of(&h, &["Pick seed kits"])[0].clone();
    garden.archived = true;
    h.store.commit(Change::Channel {
        channel: garden.clone(),
    });
    let said = "Garden plan is archived. Restore it in Settings › Channels first.";
    assert_eq!(
        refusal(h.client(ClientMessage::Reply {
            attachments: vec![],
            task_id: t.clone(),
            text: "go on".into(),
        })),
        said
    );
    let before = h.store.ws.tasks().len();
    assert_eq!(
        refusal(h.client(ClientMessage::Ask {
            attachments: vec![],
            channel_id: garden.id.clone(),
            text: "/task Water".into(),
            task_id: None,
            mode: Default::default(),
        })),
        said
    );
    assert_eq!(h.store.ws.tasks().len(), before);
    // Home and live channels still take work.
    assert_eq!(
        h.client(ClientMessage::Ask {
            attachments: vec![],
            channel_id: home(&h),
            text: "hello".into(),
            task_id: None,
            mode: Default::default(),
        }),
        None
    );
}

/// A host whose channels keep real folders under a fresh temp dir.
fn host_on_disk(name: &str) -> (Host, mpsc::Receiver<EngineCmd>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hoomate-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = mpsc::channel();
    let mut h = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000))
        .with_dirs(dir.join("channels"), dir.join("tasks"));
    h.boot("laptop");
    (h, rx, dir)
}

fn file(name: &str, bytes: &[u8]) -> Attachment {
    hoomate_core::attach::attachment(name, bytes)
}

#[test]
fn a_picture_made_outside_the_folder_is_copied_in_and_kept() {
    let (mut h, _eng, dir) = host_on_disk("made-pictures");
    let c = home(&h);
    let folder = h.store.ws.channel(&c).unwrap().folder.clone();
    let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
    // The Image tool's place: a session images folder outside the channel.
    let outside = dir.join("images");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("img-3.png"), &png).unwrap();
    std::fs::write(outside.join("fake.png"), b"just words").unwrap();
    std::fs::write(format!("{folder}/kite.png"), &png).unwrap();
    let doc = |path: &str| Document {
        path: path.into(),
        kind: "image".into(),
        title: "img-3.png".into(),
    };
    let made = h.made(
        &c,
        None,
        vec![
            doc(outside.join("img-3.png").to_str().unwrap()),
            doc("kite.png"),
            doc(outside.join("fake.png").to_str().unwrap()),
        ],
    );
    let paths: Vec<&str> = made.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(paths, ["attachments/img-3.png", "kite.png"]);
    assert_eq!(
        std::fs::read(format!("{folder}/attachments/img-3.png")).unwrap(),
        png
    );
    assert!(hoomate_core::artefacts::by_path(&h.store.ws, &c, "attachments/img-3.png").is_some());
    assert!(hoomate_core::artefacts::by_path(&h.store.ws, &c, "kite.png").is_some());
    // The same picture made again takes the next free name in attachments/.
    let made = h.made(
        &c,
        None,
        vec![doc(outside.join("img-3.png").to_str().unwrap())],
    );
    assert_eq!(made[0].path, "attachments/img-3 2.png");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_made_video_is_copied_in_under_what_it_shows() {
    let (mut h, _eng, dir) = host_on_disk("made-video");
    let c = home(&h);
    let folder = h.store.ws.channel(&c).unwrap().folder.clone();
    let made = dir.join("vid-1.mp4");
    // Larger than a picture may be.
    let clip = vec![7u8; attach::MAX_BYTES + 1];
    std::fs::write(&made, &clip).unwrap();
    let docs = h.made(
        &c,
        None,
        vec![Document {
            path: made.to_string_lossy().into_owned(),
            kind: "video".into(),
            title: "A red kite over the hills".into(),
        }],
    );
    let path = &docs[0].path;
    assert!(
        path.starts_with("attachments/") && path.contains("kite") && path.ends_with(".mp4"),
        "{path}"
    );
    assert!(std::fs::read(format!("{folder}/{path}")).unwrap() == clip);
    assert!(hoomate_core::artefacts::by_path(&h.store.ws, &c, path).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_sent_in_a_channel_are_saved_and_named_to_the_agent() {
    let (mut h, eng, dir) = host_on_disk("attach-channel");
    let c = home(&h);
    let folder = h.store.ws.channel(&c).unwrap().folder.clone();
    std::fs::create_dir_all(format!("{folder}/attachments")).unwrap();
    std::fs::write(format!("{folder}/attachments/plan.pdf"), b"older").unwrap();
    let refused = h.client(ClientMessage::Ask {
        channel_id: c.clone(),
        text: "Read the plan".into(),
        task_id: None,
        mode: AskMode::Auto,
        attachments: vec![file("/Users/s/plan.pdf", b"%PDF"), file("bed.png", b"png")],
    });
    assert_eq!(refused, None);
    // An older file keeps its name; the new one gets a number.
    assert_eq!(
        std::fs::read(format!("{folder}/attachments/plan 2.pdf")).unwrap(),
        b"%PDF"
    );
    assert_eq!(
        std::fs::read(format!("{folder}/attachments/plan.pdf")).unwrap(),
        b"older"
    );
    let said = h
        .store
        .ws
        .messages(&Place::Channel(c.clone()))
        .last()
        .unwrap();
    assert_eq!(said.text, "Read the plan");
    assert_eq!(
        said.attachments,
        vec!["attachments/plan 2.pdf", "attachments/bed.png"]
    );
    let b = turn(&eng);
    assert!(
        b.prompt.contains("Read the plan\n\n<attachments>"),
        "{}",
        b.prompt
    );
    assert!(
        b.prompt
            .contains("- attachments/plan 2.pdf\n- attachments/bed.png\n")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn files_alone_can_start_a_task_and_reach_its_reply() {
    let (mut h, eng, dir) = host_on_disk("attach-task");
    let c = home(&h);
    h.client(ClientMessage::Ask {
        channel_id: c.clone(),
        text: String::new(),
        task_id: None,
        mode: AskMode::Task,
        attachments: vec![file("receipt.jpg", b"jpg")],
    });
    let t = h.store.ws.tasks()[0].clone();
    assert_eq!(t.title, "Look at receipt.jpg");
    let b = turn(&eng);
    assert!(b.prompt.starts_with("<attachments>"), "{}", b.prompt);
    let first = &h.store.ws.messages(&Place::Task(t.id.clone()))[0];
    assert_eq!(first.text, "");
    assert_eq!(first.attachments, vec!["attachments/receipt.jpg"]);
    h.client(ClientMessage::Reply {
        task_id: t.id.clone(),
        text: "And this one".into(),
        attachments: vec![file("receipt.jpg", b"jpg2")],
    });
    let b = turn(&eng);
    assert!(
        b.prompt.contains("- attachments/receipt 2.jpg"),
        "{}",
        b.prompt
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn too_many_bytes_are_refused_and_nothing_is_said() {
    let (mut h, eng, dir) = host_on_disk("attach-big");
    let c = home(&h);
    let big = vec![0u8; hoomate_core::attach::MAX_BYTES + 1];
    let before = h.store.ws.messages(&Place::Channel(c.clone())).len();
    let answer = h.client(ClientMessage::Ask {
        channel_id: c.clone(),
        text: "Here".into(),
        task_id: None,
        mode: AskMode::Auto,
        attachments: vec![file("big.bin", &big)],
    });
    assert!(matches!(answer, Some(HostMessage::Refused { reason }) if reason.contains("5 MB")));
    assert_eq!(h.store.ws.messages(&Place::Channel(c)).len(), before);
    assert!(eng.try_recv().is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_checklist_is_the_agents_own_plan() {
    let (mut h, eng) = host();
    h.store.ws.settings.agents.post = hoomate_protocol::PostToChannel::Everything;
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = eng.try_recv();
    // A command is activity, never a step.
    h.engine_event(EngineEvent::Did {
        task_id: id.clone(),
        text: "Ran ls -la".into(),
    });
    assert!(h.store.ws.task(&id).unwrap().steps.is_empty());
    let step = |text: &str, done| hoomate_protocol::Step {
        text: text.into(),
        done,
    };
    h.engine_event(EngineEvent::Plan {
        task_id: id.clone(),
        turn: "u1".into(),
        replay: false,
        steps: vec![step("Find trains", true), step("Book seats", false)],
    });
    h.engine_event(EngineEvent::Plan {
        task_id: id.clone(),
        turn: "u1".into(),
        replay: false,
        steps: vec![step("Find trains", true), step("Book seats", true)],
    });
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(
        t.steps,
        vec![step("Find trains", true), step("Book seats", true)]
    );
    // "Every step": each step posts once, when it is done.
    let posted: Vec<String> = feed(&h, &c)
        .iter()
        .filter(|m| m.author == Author::Activity && m.text.ends_with("· Plan the trip"))
        .map(|m| m.text.clone())
        .collect();
    assert_eq!(
        posted,
        vec!["Find trains · Plan the trip", "Book seats · Plan the trip"]
    );
}

#[test]
fn a_task_that_waits_on_you_stops_when_closed_or_started_over() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task One");
    ask(&mut h, &c, "/task Two");
    let ids = ids_of(&h, &["One", "Two"]);
    let _: Vec<_> = eng.try_iter().collect();
    for id in &ids {
        h.engine_event(EngineEvent::Asks {
            task_id: id.clone(),
            ask: approval(&format!("a-{id}")),
        });
    }
    h.client(ClientMessage::Restart {
        task_id: ids[0].clone(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Stop {
            task_id: ids[0].clone()
        }
    );
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Forget {
            task_id: ids[0].clone()
        }
    );
    let _ = turn(&eng);
    let t = h.store.ws.task(&ids[0]).unwrap();
    assert_eq!((t.state, t.ask.is_none()), (TaskState::Working, true));

    h.client(ClientMessage::Close {
        task_id: ids[1].clone(),
    });
    assert_eq!(
        eng.try_recv().unwrap(),
        EngineCmd::Stop {
            task_id: ids[1].clone()
        }
    );
    assert_eq!(h.store.ws.needs_you(), 0);
}

#[test]
fn a_reply_on_a_task_item_shows_in_the_channel() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _: Vec<_> = eng.try_iter().collect();
    h.client(ClientMessage::Ask {
        attachments: vec![],
        channel_id: c.clone(),
        text: "only sea-facing".into(),
        task_id: Some(id.clone()),
        mode: AskMode::Auto,
    });
    let last = feed(&h, &c).last().unwrap().clone();
    assert_eq!(
        (last.text.as_str(), last.task_id.as_deref()),
        ("only sea-facing", Some(id.as_str()))
    );
    // From the task's own view, the words stay in the task.
    let before = feed(&h, &c).len();
    h.client(ClientMessage::Reply {
        attachments: vec![],
        task_id: id.clone(),
        text: "and quiet".into(),
    });
    assert_eq!(feed(&h, &c).len(), before);
}

#[test]
fn boot_drops_old_command_lines_from_the_checklist() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task a");
    let _: Vec<_> = eng.try_iter().collect();
    let mut old = h.store.ws.tasks()[0].clone();
    let step = |text: &str| hoomate_protocol::Step {
        text: text.into(),
        done: true,
    };
    old.state = TaskState::Done;
    old.steps = vec![
        step("Ran ls -la"),
        step("Changed plan.md"),
        step("Find trains"),
        step("Error: boom"),
    ];
    h.store.commit(Change::Task { task: old });
    h.boot("laptop");
    let texts: Vec<&str> = h.store.ws.tasks()[0]
        .steps
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, ["Find trains"]);
}

#[test]
fn a_task_can_start_in_another_folder_named_in_full() {
    let dir = std::env::temp_dir().join(format!("hoomate-repo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let repo = dir.to_string_lossy().to_string();
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "Build and test hoomate");
    let _ = turn(&eng);

    // A folder that is not there is refused, so the agent asks instead of searching the disk.
    let (text, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::TASK_START,
        json!({"title": "Build", "brief": "build it", "folder": "/no/such/folder"}),
    );
    assert!(!ok);
    assert!(text.contains("do not search the disk"), "{text}");
    assert!(h.store.ws.tasks().is_empty());

    let (_, ok) = call(
        &mut h,
        &eng,
        &c,
        tools::TASK_START,
        json!({"title": "Build", "brief": "build it", "folder": format!("{repo}/")}),
    );
    assert!(ok);
    let t = h.store.ws.tasks()[0].clone();
    assert_eq!(t.folder, repo);
    // Its worker, and every reply to it, runs in that folder.
    assert_eq!(h.task_folder(&t), repo);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_task_folder_is_made_absolute() {
    let tmp = std::env::temp_dir();
    let home = Some(tmp.clone().into_os_string());
    let t = tmp.to_string_lossy().trim_end_matches('/').to_string();
    assert_eq!(task_folder_arg("~", home.clone()), Ok(t.clone()));
    assert_eq!(task_folder_arg(&format!(" {t}/ "), home.clone()), Ok(t));
    assert!(task_folder_arg("github/hoomate", home.clone()).is_err());
    assert!(task_folder_arg("~/surely-not-a-folder-here", home).is_err());
    assert!(task_folder_arg("~", None).is_err());
}

#[test]
fn a_worker_in_another_folder_gets_full_paths_to_sent_files() {
    assert_eq!(
        files_for("/repo", "/w/c/", &["a.png".to_string()]),
        ["/w/c/a.png"]
    );
    assert_eq!(files_for("", "/w/c", &["a.png".to_string()]), ["a.png"]);
}

#[test]
fn a_summary_has_no_code_and_no_note() {
    assert_eq!(
        summary_of("```sh\ncargo test\n```\n\nAll tests pass.").as_deref(),
        Some("All tests pass.")
    );
    assert_eq!(
        summary_of("Fixed it:\n```rust\nfn a() {}\n```").as_deref(),
        Some("Fixed it:")
    );
    assert_eq!(summary_of("```\nonly code\n```"), None);
    assert_eq!(
        summary_of("**The helper's report:**\n\n> Wrote heron.md.\n\nThat is all.").as_deref(),
        Some("Wrote heron.md. …")
    );
    // A list in one line would read "Made it. - Checked it. -…".
    assert_eq!(
        summary_of("- Made list.md.\n- Checked it.").as_deref(),
        Some("Made list.md. …")
    );
    // That it is done stands beside it. Muse Ember's own, from live runs.
    for (said, summary) in [
        (
            "**Status: complete**\n\nThe newest Rust is 1.101.0.",
            Some("The newest Rust is 1.101.0."),
        ),
        (
            "**Status: complete.** Page created: [a.html](a.html)",
            Some("Page created: [a.html](a.html)"),
        ),
        (
            "- Status: complete\n- Birds: heron and puffin",
            Some("Birds: heron and puffin"),
        ),
        (
            "- **Status:** Complete — I read the page itself.\n- **Newest:** Rust 1.101.0",
            Some("**Newest:** Rust 1.101.0"),
        ),
        ("Status: complete", None),
        (
            "Status: **failed** — no file.",
            Some("Status: **failed** — no file."),
        ),
        (
            "Status: complete list of birds",
            Some("Status: complete list of birds"),
        ),
    ] {
        assert_eq!(summary_of(said).as_deref(), summary, "{said}");
    }
}

#[test]
fn a_file_of_the_folder_goes_by_its_name() {
    let said = |text| by_name(text, "/home/ann/my work/birds/", false);
    assert_eq!(
        said("Saved to `/home/ann/my work/birds/owl.png`."),
        "Saved to `owl.png`."
    );
    assert_eq!(
        said("Done: [a.html](file:///home/ann/my%20work/birds/web/a.html)"),
        "Done: [a.html](web/a.html)"
    );
    assert_eq!(
        said("It is in /home/ann/other/a.md."),
        "It is in /home/ann/other/a.md."
    );
    assert_eq!(by_name("See /etc/hosts", "", false), "See /etc/hosts");
    // Inside a longer path it is another folder.
    assert_eq!(
        said("In /backup/home/ann/my work/birds/a.md."),
        "In /backup/home/ann/my work/birds/a.md."
    );
    // A task in a folder of its own: its link says where.
    assert_eq!(
        by_name(
            "Made /w/site/a.html: [a.html](file:///w/site/a.html), in /w/site/.",
            "/w/site",
            true
        ),
        "Made a.html: [a.html](/w/site/a.html), in /w/site/."
    );
}

/// A Mac's `/var` is `/private/var`: an agent's file is one file, whichever way it names it.
#[cfg(unix)]
#[test]
fn a_folder_behind_a_link_is_one_folder() {
    let dir = std::env::temp_dir().join(format!("hoomate-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("real")).unwrap();
    let real = dir.canonicalize().unwrap().join("real");
    let link = real.with_file_name("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let (real, link) = (real.to_str().unwrap(), link.to_str().unwrap());
    assert_eq!(relative(&format!("{real}/a.html"), link), "a.html");
    assert_eq!(relative(&format!("{link}/a.html"), link), "a.html");
    let said = format!("Ready: [a.html](file://{real}/a.html), at `{link}/a.html`.");
    assert_eq!(
        by_name(&said, link, false),
        "Ready: [a.html](a.html), at `a.html`."
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_new_turns_plan_keeps_the_old_one() {
    let (mut h, eng) = host();
    let c = home(&h);
    ask(&mut h, &c, "/task Plan the trip");
    let id = h.store.ws.tasks()[0].id.clone();
    let _ = eng.try_recv();
    let step = |text: &str, done| hoomate_protocol::Step {
        text: text.into(),
        done,
    };
    let send = |h: &mut Host, turn: &str, steps: Vec<hoomate_protocol::Step>, replay| {
        h.engine_event(EngineEvent::Plan {
            task_id: id.clone(),
            steps,
            turn: turn.into(),
            replay,
        });
    };
    let plan = |h: &mut Host, turn: &str, steps| send(h, turn, steps, false);
    let first = vec![step("Find trains", true), step("Book seats", true)];
    plan(
        &mut h,
        "u1",
        vec![step("Find trains", true), step("Book seats", false)],
    );
    plan(&mut h, "u1", first.clone());
    // The same turn updates its list in place.
    assert!(h.store.ws.task(&id).unwrap().past_plans.is_empty());
    let second = vec![step("Pack bags", false)];
    plan(&mut h, "u2", second.clone());
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(t.steps, second);
    assert_eq!(t.past_plans, vec![first.clone()]);
    // hoocode replays the earlier plans when a session resumes: they are kept once, and the
    // list stays the newest, even when a replay carries older ticks.
    send(&mut h, "u1", first.clone(), true);
    send(&mut h, "u2", vec![step("Pack bags", false)], true);
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(
        (t.steps.clone(), t.past_plans.clone()),
        (second.clone(), vec![first.clone()])
    );
    // A new turn whose plan is an old one again still shows it, and keeps the one before.
    plan(&mut h, "u3", first.clone());
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(
        (t.steps.clone(), t.past_plans.clone()),
        (first.clone(), vec![first.clone(), second.clone()])
    );
    // Starting over keeps the old session's plan in the history and starts an empty list.
    h.client(ClientMessage::Restart {
        task_id: id.clone(),
    });
    let t = h.store.ws.task(&id).unwrap();
    assert_eq!(
        (t.steps.clone(), t.past_plans.clone()),
        (vec![], vec![first.clone(), second, first])
    );
}

#[test]
fn without_a_turn_a_plan_with_no_step_in_common_is_new() {
    let step = |text: &str| hoomate_protocol::Step {
        text: text.into(),
        done: false,
    };
    let mut t = Task {
        work: None,
        took: None,
        id: "t1".into(),
        channel_id: "c1".into(),
        title: "Trip".into(),
        state: TaskState::Working,
        summary: String::new(),
        ask: None,
        steps: vec![step("A"), step("B")],
        session: None,
        created_at: 0,
        updated_at: 0,
        closed: false,
        queued: false,
        failure: None,
        named_by_you: false,
        started_by: None,
        folder: String::new(),
        past_plans: Vec::new(),
        seen: false,
        schedule_id: None,
        after: Vec::new(),
    };
    assert!(super::keep_old_plan(
        &mut t,
        &[step("A"), step("C")],
        None,
        "",
        false
    ));
    assert!(t.past_plans.is_empty());
    t.steps = vec![step("A"), step("C")];
    assert!(super::keep_old_plan(&mut t, &[step("D")], None, "", false));
    assert_eq!(t.past_plans, vec![vec![step("A"), step("C")]]);
}
