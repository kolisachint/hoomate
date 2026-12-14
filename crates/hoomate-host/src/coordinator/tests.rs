use super::*;
use crate::alert::Silent;
use hoomate_protocol::{AskOption, OptionStyle, SessionRef};
use serde_json::json;
use std::sync::mpsc;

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

fn ask(h: &mut Host, channel: &str, text: &str) {
    ask_in(h, channel, text, AskMode::Auto);
}

fn ask_in(h: &mut Host, channel: &str, text: &str, mode: AskMode) {
    h.client(ClientMessage::Ask {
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
    assert_eq!(f.last().unwrap().text, "On it. Running this as a task.");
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
    h.engine_failed(&channel_key(&c), "hoocode is not installed");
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
    assert_eq!(result.text, "Found 3 seed kits.");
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

    // A reply to a done task asks for a change: it works again in the same session.
    h.client(ClientMessage::Reply {
        task_id: id.clone(),
        text: "Make it four".into(),
    });
    let b = turn(&eng);
    assert_eq!(
        (b.prompt.as_str(), b.resume.as_deref()),
        ("Make it four", Some("th1"))
    );
    assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);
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
            EngineCmd::Turn(b) => b.prompt,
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
        (b.task_id.as_str(), b.prompt.as_str()),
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
    assert_eq!(turn(&eng).prompt, "four");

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
    assert!(h.store.ws.channel(&c).unwrap().session.is_none());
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
    });
    h.client(ClientMessage::AddChannel {
        group: "personal".into(),
        name: "Paperwork".into(),
        folder: None,
        emoji: String::new(),
        description: String::new(),
        group_emoji: String::new(),
    });
    h.client(ClientMessage::AddChannel {
        group: "Personal".into(),
        name: "garden plan".into(),
        folder: None,
        emoji: String::new(),
        description: String::new(),
        group_emoji: String::new(),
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
