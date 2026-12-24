//! Chats, what agents remember, artefacts and schedules.

use super::*;
use hoomate_protocol::{ContextKind, KeepChats, Missed, Rule};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;

/// A host on disk with a clock the test moves. It starts on Thursday, 1 January 2026, 08:00 UTC.
struct Desk {
    h: Host,
    eng: mpsc::Receiver<EngineCmd>,
    dir: PathBuf,
    clock: Arc<AtomicI64>,
}

impl Desk {
    fn new(name: &str) -> Desk {
        let dir = std::env::temp_dir().join(format!("hoomate-more-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let clock = Arc::new(AtomicI64::new(1_767_254_400_000));
        let read = clock.clone();
        let (tx, eng) = mpsc::channel();
        let mut h = Host::new(
            Store::in_memory(),
            tx,
            Box::new(Silent),
            Box::new(move || read.load(Ordering::Relaxed)),
        )
        .with_dirs(dir.join("channels"), dir.join("tasks"));
        h.zone = Zone::utc();
        h.boot("laptop");
        Desk { h, eng, dir, clock }
    }

    fn later(&self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::Relaxed);
    }

    fn send(&mut self, m: ClientMessage) {
        if let Some(HostMessage::Refused { reason }) = self.h.client(m) {
            panic!("refused: {reason}");
        }
    }

    fn refused(&mut self, m: ClientMessage) -> String {
        refusal(self.h.client(m))
    }

    /// Adds a channel and gives its id.
    fn channel(&mut self, name: &str) -> String {
        add(&mut self.h, "Personal", name);
        let ws = &self.h.store.ws;
        ws.channels
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
            .clone()
    }

    /// Starts a chat with `text` and gives the turn its agent got.
    fn chat(&mut self, id: &str, text: &str) -> TaskBrief {
        self.send(ClientMessage::NewChat {
            chat_id: id.into(),
            text: text.into(),
            attachments: vec![],
        });
        turn(&self.eng)
    }

    /// The channel's or chat's agent answers with `text` and its turn ends.
    fn answer(&mut self, id: &str, text: &str) {
        let key = channel_key(id);
        self.h.engine_event(EngineEvent::Started {
            task_id: key.clone(),
            session: session("s", &format!("th-{id}")),
        });
        self.h.engine_event(EngineEvent::Said {
            task_id: key.clone(),
            text: text.into(),
        });
        self.h.engine_event(EngineEvent::Finished {
            task_id: key,
            result: Ok(()),
        });
    }

    /// The agent behind `key` writes a file in the channel's folder.
    fn writes(&mut self, channel: &str, key: &str, name: &str, text: &str, chosen: bool) {
        let path = self.path(channel, name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        self.h.engine_event(EngineEvent::Wrote {
            task_id: key.into(),
            files: vec![Document {
                path: path.to_string_lossy().into_owned(),
                kind: String::new(),
                title: name.into(),
            }],
            chosen,
        });
    }

    fn path(&self, channel: &str, name: &str) -> PathBuf {
        PathBuf::from(&self.ch(channel).folder).join(name)
    }

    fn read(&self, channel: &str, name: &str) -> String {
        std::fs::read_to_string(self.path(channel, name)).unwrap()
    }

    fn ch(&self, id: &str) -> &Channel {
        self.h.store.ws.channel(id).unwrap()
    }

    fn remembers(&self, id: &str) -> Vec<String> {
        let c = &self.ch(id).context;
        c.items.iter().map(|i| i.title.clone()).collect()
    }

    fn task(&self, title: &str) -> Task {
        let ws = &self.h.store.ws;
        ws.tasks()
            .iter()
            .find(|t| t.title == title)
            .unwrap()
            .clone()
    }

    /// Runs `text` as a task that writes `file`, and gives the task's id.
    fn result(&mut self, channel: &str, text: &str, file: &str) -> String {
        ask_in(&mut self.h, channel, text, AskMode::Task);
        let id = turn(&self.eng).task_id;
        self.writes(channel, &id, file, "# Plan\n", false);
        self.h.engine_event(EngineEvent::Said {
            task_id: id.clone(),
            text: "Done.".into(),
        });
        self.h.engine_event(EngineEvent::Finished {
            task_id: id.clone(),
            result: Ok(()),
        });
        id
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ---- chats ----------------------------------------------------------------------------------

#[test]
fn a_chat_answers_and_writes_in_its_own_folder() {
    let mut d = Desk::new("chat");
    let b = d.chat("q1", "Compare two tents for me");
    assert_eq!(
        (b.role, b.prompt.as_str()),
        (Role::Chat, "Compare two tents for me")
    );
    assert!(b.folder.ends_with("chat-compare-two-tents-for-me"));
    let c = d.ch("q1");
    assert!(c.chat && c.name == "Compare two tents for me");
    d.writes("q1", &channel_key("q1"), "tents.md", "# Tents", false);
    d.writes("q1", &channel_key("q1"), "scratch.rs", "fn", false);
    d.answer("q1", "I put them side by side.");
    let last = feed(&d.h, "q1").pop().unwrap();
    assert_eq!(
        last.documents.len(),
        1,
        "code it wrote on the way is no artefact"
    );
    let a = d.h.store.ws.artefacts[0].clone();
    assert_eq!(
        (a.path.as_str(), a.version, a.task_id),
        ("tents.md", 1, None)
    );
    assert_eq!(d.ch("q1").context.items[0].note, "Wrote tents.md");
    // The next turn that writes it again makes a new version of the same one.
    ask(&mut d.h, "q1", "Add the weights");
    assert_eq!(turn(&d.eng).resume.as_deref(), Some("th-q1"));
    d.writes("q1", &channel_key("q1"), "tents.md", "# Tents 2", false);
    d.answer("q1", "Changed.");
    assert_eq!(d.h.store.ws.artefacts.len(), 1);
    assert_eq!(d.h.store.ws.artefacts[0].version, 2);
    // Task mode means nothing in a chat, and an id is used once.
    ask_in(&mut d.h, "q1", "Again", AskMode::Task);
    assert_eq!(turn(&d.eng).role, Role::Chat);
    assert!(d.h.store.ws.tasks().is_empty());
    let twice = ClientMessage::NewChat {
        chat_id: "q1".into(),
        text: "x".into(),
        attachments: vec![],
    };
    assert!(d.refused(twice).contains("could not start"));
}

#[test]
fn a_chat_hands_what_it_cannot_do_to_a_channel() {
    let mut d = Desk::new("offer");
    let garden = d.channel("Garden");
    // Words with a repeating time never reach the agent.
    d.send(ClientMessage::NewChat {
        chat_id: "q1".into(),
        text: "Every weekday at 7, water plan for the garden".into(),
        attachments: vec![],
    });
    assert!(!d.eng.try_iter().any(|c| matches!(c, EngineCmd::Turn(_))));
    let offer = feed(&d.h, "q1").pop().unwrap();
    assert!(
        matches!(&offer.note, Some(Note::Offer { channel_id, rule: Some(Rule::Weekdays { minute: 420 }), .. }) if *channel_id == garden)
    );
    let take = ClientMessage::TakeOffer {
        chat_id: "q1".into(),
        message_id: offer.id,
        channel_id: garden.clone(),
    };
    d.send(take.clone());
    d.send(take); // From another device: once is enough.
    let s = &d.h.store.ws.schedules;
    assert_eq!(
        (s.len(), s[0].title.as_str()),
        (1, "Water plan for the garden")
    );
    // A time that is only part of a story is the agent's to read.
    let b = d.chat("q3", "Write a story about a girl who runs every morning");
    assert!(b.prompt.contains("every morning"));
    // The agent offers one with its tool, and its last words add nothing.
    let _ = d.chat("q2", "Fix the pump");
    let (said, ok) = call(
        &mut d.h,
        &d.eng,
        "q2",
        tools::OFFER_CHANNEL,
        json!({"work": "fix it"}),
    );
    assert!(ok, "{said}");
    d.answer("q2", "I offered it.");
    let last = feed(&d.h, "q2").pop().unwrap();
    let Some(Note::Offer { text, .. }) = &last.note else {
        panic!("{last:?}")
    };
    assert_eq!(text, "Fix the pump", "the person's own words go along");
    d.send(ClientMessage::TakeOffer {
        chat_id: "q2".into(),
        message_id: last.id,
        channel_id: garden.clone(),
    });
    assert_eq!(d.task("Fix the pump").channel_id, garden);
    let (_, ok) = call(
        &mut d.h,
        &d.eng,
        "q2",
        tools::TASK_START,
        json!({"title": "x", "brief": "x"}),
    );
    assert!(!ok, "a chat starts no task");
}

#[test]
fn an_offer_takes_its_files_along() {
    let mut d = Desk::new("offer-files");
    let garden = d.channel("Garden");
    d.send(ClientMessage::NewChat {
        chat_id: "q1".into(),
        text: "Send this to the accountant".into(),
        attachments: vec![file("invoice.pdf", b"12 pounds")],
    });
    let _ = turn(&d.eng);
    let (_, ok) = call(
        &mut d.h,
        &d.eng,
        "q1",
        tools::OFFER_CHANNEL,
        json!({"work": "send it"}),
    );
    assert!(ok);
    let offer = feed(&d.h, "q1").pop().unwrap();
    d.send(ClientMessage::TakeOffer {
        chat_id: "q1".into(),
        message_id: offer.id,
        channel_id: garden.clone(),
    });
    assert_eq!(d.read(&garden, "attachments/invoice.pdf"), "12 pounds");
    assert!(turn(&d.eng).prompt.contains("attachments/invoice.pdf"));
}

#[test]
fn a_fresh_start_in_the_middle_of_an_offer_hears_the_next_answer() {
    let mut d = Desk::new("offer-fresh");
    d.channel("Garden");
    let _ = d.chat("q1", "Fix the pump");
    let (_, ok) = call(
        &mut d.h,
        &d.eng,
        "q1",
        tools::OFFER_CHANNEL,
        json!({"work": "fix it"}),
    );
    assert!(ok);
    d.send(ClientMessage::StartFresh {
        channel_id: "q1".into(),
    });
    let _ = d.eng.try_iter().count();
    ask(&mut d.h, "q1", "What is a pump?");
    d.answer("q1", "It moves water.");
    assert_eq!(feed(&d.h, "q1").pop().unwrap().text, "It moves water.");
}

#[test]
fn unused_chats_archive_themselves_and_channels_never() {
    let mut d = Desk::new("archive");
    let garden = d.channel("Garden");
    let _ = d.chat("q1", "One");
    d.later(20 * DAY);
    let _ = d.chat("q2", "Two");
    d.later(15 * DAY);
    d.h.tick();
    assert!(d.ch("q1").archived && !d.ch("q2").archived && !d.ch(&garden).archived);
    // It says where to restore it, and restoring starts its month again.
    let write = ClientMessage::Ask {
        channel_id: "q1".into(),
        text: "Hello".into(),
        task_id: None,
        mode: AskMode::Auto,
        attachments: vec![],
    };
    assert_eq!(
        d.refused(write),
        "One is archived. Restore it in Chat first."
    );
    let mut c = d.ch("q1").clone();
    c.archived = false;
    d.send(ClientMessage::EditChannel {
        channel: Box::new(c),
    });
    d.h.tick();
    assert!(!d.ch("q1").archived);
    let mut s = d.h.store.ws.settings.clone();
    s.agents.keep_chats = KeepChats::Never;
    d.send(ClientMessage::SetSettings { settings: s });
    d.later(400 * DAY);
    d.h.tick();
    assert!(!d.ch("q1").archived);
}

#[test]
fn a_chat_becomes_a_channel_with_everything_in_it() {
    let mut d = Desk::new("promote");
    d.channel("Garden");
    let group = d.h.store.ws.groups[0].id.clone();
    let _ = d.chat("q1", "Trip ideas");
    d.answer("q1", "Go north.");
    let make = |name: &str| ClientMessage::MakeChannel {
        chat_id: "q1".into(),
        group_id: group.clone(),
        name: name.into(),
        emoji: "🏝️".into(),
        description: "The trip".into(),
    };
    assert!(d.refused(make("garden")).contains("already"));
    d.send(make("Trip"));
    let c = d.ch("q1");
    assert!(!c.chat && c.name == "Trip" && c.session.is_none());
    assert_eq!(d.remembers("q1"), ["Trip ideas"]);
    let _ = d.eng.try_iter().count();
    ask(&mut d.h, "q1", "And then?");
    let b = turn(&d.eng);
    assert_eq!(b.role, Role::Coordinator);
    assert!(b.prompt.contains("You: Go north."), "{}", b.prompt);
}

#[test]
fn a_deleted_channel_can_come_back_until_it_is_gone() {
    let mut d = Desk::new("delete");
    let c = d.channel("Garden");
    let t = d.result(&c, "Plan it", "plan.md");
    d.send(ClientMessage::SetSchedule {
        schedule_id: None,
        channel_id: c.clone(),
        text: "Water".into(),
        rule: Rule::Day { minute: 60 },
        post: false,
    });
    let delete = ClientMessage::Delete {
        channel_id: c.clone(),
    };
    let undelete = ClientMessage::Undelete {
        channel_id: c.clone(),
    };
    d.send(delete.clone());
    assert!(!d.h.store.ws.is_live(&c));
    d.h.tick();
    d.send(undelete.clone());
    assert!(d.h.store.ws.is_live(&c) && d.h.store.ws.schedules.len() == 1);
    d.send(delete);
    d.later(2 * MIN);
    d.h.tick();
    let ws = &d.h.store.ws;
    assert!(ws.channel(&c).is_none() && ws.task(&t).is_none() && ws.schedules.is_empty());
    let a = &ws.artefacts[0];
    assert_eq!(a.channel_id, "");
    assert!(
        PathBuf::from(&a.folder).join(&a.path).is_file(),
        "its files stay"
    );
    assert!(d.refused(undelete).contains("gone for good"));
    let general = home(&d.h);
    let stays = d.refused(ClientMessage::Delete {
        channel_id: general,
    });
    assert_eq!(stays, "General stays.");
}

// ---- what an agent remembers ------------------------------------------------------------------

#[test]
fn start_fresh_keeps_the_pinned_and_tells_the_new_session() {
    let mut d = Desk::new("fresh");
    let _ = d.chat("q1", "My balcony faces north");
    d.answer("q1", "Then pick shade plants.");
    ask(&mut d.h, "q1", "Which pots?");
    let _ = turn(&d.eng);
    d.answer("q1", "Clay ones.");
    let first = d.ch("q1").context.items[0].id.clone();
    d.send(ClientMessage::Pin {
        channel_id: "q1".into(),
        kind: ContextKind::Talk,
        id: first,
        on: true,
    });
    d.send(ClientMessage::StartFresh {
        channel_id: "q1".into(),
    });
    assert_eq!(d.remembers("q1"), ["My balcony faces north"]);
    let last = feed(&d.h, "q1").pop().unwrap();
    assert!(matches!(last.note, Some(Note::Fresh { kept: 1, .. })));
    assert!(
        d.refused(ClientMessage::StartFresh {
            channel_id: "q1".into()
        })
        .contains("already fresh")
    );
    let _ = d.eng.try_iter().count();
    // The new session is told once what stayed, and nothing of what went.
    ask(&mut d.h, "q1", "Which soil?");
    let b = turn(&d.eng);
    assert_eq!(b.resume, None);
    assert!(b.prompt.contains("faces north") && b.prompt.contains("shade plants"));
    assert!(!b.prompt.contains("pots"), "{}", b.prompt);
    assert!(b.prompt.ends_with("Which soil?"));
    d.answer("q1", "Peat-free.");
    ask(&mut d.h, "q1", "Thanks");
    assert_eq!(turn(&d.eng).prompt, "Thanks");
}

#[test]
fn undo_brings_the_context_and_its_session_back() {
    let mut d = Desk::new("undo");
    let _ = d.chat("q1", "One");
    d.answer("q1", "First.");
    let undo = ClientMessage::UndoContext {
        channel_id: "q1".into(),
    };
    d.send(ClientMessage::StartFresh {
        channel_id: "q1".into(),
    });
    let lines = feed(&d.h, "q1").len();
    d.send(undo.clone());
    assert_eq!(d.remembers("q1"), ["One"]);
    assert_eq!(d.ch("q1").session.as_ref().unwrap().thread, "th-q1");
    assert_eq!(feed(&d.h, "q1").len(), lines - 1, "its line goes too");
    assert!(d.refused(undo.clone()).contains("any more"));
    // What was said since a fresh start stays when it is taken back.
    d.send(ClientMessage::StartFresh {
        channel_id: "q1".into(),
    });
    let _ = d.eng.try_iter().count();
    ask(&mut d.h, "q1", "Two");
    let _ = turn(&d.eng);
    d.send(undo);
    assert_eq!(d.remembers("q1"), ["One", "Two"]);
    assert!(d.ch("q1").session.is_none());
}

#[test]
fn checkpoints_go_back_and_start_new_chats() {
    let mut d = Desk::new("checkpoint");
    let _ = d.chat("q1", "One");
    d.answer("q1", "First.");
    d.send(ClientMessage::SaveCheckpoint {
        channel_id: "q1".into(),
        name: "Before the trip".into(),
    });
    let p = d.ch("q1").context.checkpoints[0].clone();
    ask(&mut d.h, "q1", "Two");
    let _ = turn(&d.eng);
    d.answer("q1", "Second.");
    d.send(ClientMessage::GoBack {
        channel_id: "q1".into(),
        checkpoint_id: p.id.clone(),
    });
    assert_eq!(d.remembers("q1"), ["One"]);
    let c = &d.ch("q1").context;
    assert_eq!(
        c.checkpoints.len(),
        2,
        "what it left is kept as a checkpoint"
    );
    assert_eq!(c.checkpoints[0].items.len(), 2);
    // A new chat from the checkpoint knows what was said in the first one.
    d.send(ClientMessage::BranchChat {
        chat_id: "q9".into(),
        channel_id: "q1".into(),
        checkpoint_id: p.id.clone(),
    });
    assert_eq!(d.ch("q9").name, "Before the trip");
    let _ = d.eng.try_iter().count();
    ask(&mut d.h, "q9", "Go on");
    assert!(turn(&d.eng).prompt.contains("You: First."));
    d.send(ClientMessage::DeleteCheckpoint {
        channel_id: "q1".into(),
        checkpoint_id: p.id,
    });
    assert_eq!(d.ch("q1").context.checkpoints.len(), 1);
}

#[test]
fn a_task_takes_the_place_of_the_words_that_started_it() {
    let mut d = Desk::new("became");
    let c = d.channel("Garden");
    ask(&mut d.h, &c, "Plan the beds");
    let _ = turn(&d.eng);
    assert_eq!(d.ch(&c).context.items[0].kind, ContextKind::Talk);
    let (_, ok) = call(
        &mut d.h,
        &d.eng,
        &c,
        tools::TASK_START,
        json!({"title": "Bed plan", "brief": "Plan the beds"}),
    );
    assert!(ok);
    let items = &d.ch(&c).context.items;
    assert_eq!((items.len(), items[0].kind), (1, ContextKind::Task));
    // The agent forgets one thing: a new session takes over with the rest.
    let id = items[0].id.clone();
    d.answer(&c, "On it.");
    ask(&mut d.h, &c, "Is it cold?");
    d.answer(&c, "No.");
    d.send(ClientMessage::Remember {
        channel_id: c.clone(),
        kind: ContextKind::Task,
        id,
        on: false,
    });
    assert_eq!(d.remembers(&c), ["Is it cold?"]);
    assert!(d.ch(&c).session.is_none() && d.ch(&c).context.hand_over);
}

// ---- artefacts --------------------------------------------------------------------------------

#[test]
fn asking_about_a_chat_artefact_during_its_approval_is_refused() {
    let mut d = Desk::new("artefact-chat-approval");
    let _ = d.chat("q1", "Draw a kite");
    d.writes("q1", &channel_key("q1"), "kite.md", "# Kite", false);
    d.answer("q1", "Here it is.");
    let a = d.h.store.ws.artefacts[0].clone();
    assert_eq!(a.task_id, None);
    // The chat's agent is now waiting on an approval.
    d.h.engine_event(EngineEvent::Asks {
        task_id: channel_key("q1"),
        ask: approval("a1"),
    });
    let before = feed(&d.h, "q1").len();
    let reason = d.refused(ClientMessage::AskArtefact {
        artefact_id: a.id.clone(),
        text: "make it blue".into(),
    });
    assert_eq!(
        reason,
        "This chat is waiting for your approval. Answer it first, then reply."
    );
    assert_eq!(feed(&d.h, "q1").len(), before);
    assert!(d.ch("q1").ask.is_some());
    assert!(d.eng.try_recv().is_err());
}

#[test]
fn a_result_is_new_until_it_is_seen() {
    let mut d = Desk::new("seen");
    let c = d.channel("Garden");
    let t = d.result(&c, "Plan it", "plan.md");
    let a = d.h.store.ws.artefacts[0].clone();
    assert_eq!((a.task_id.as_deref(), a.by_you), (Some(t.as_str()), false));
    assert!(!d.task("Plan it").seen);
    d.send(ClientMessage::Seen {
        task_ids: vec![t.clone()],
    });
    assert!(d.task("Plan it").seen);
    // Asking for a change goes to its task, names the file, and its result is new again.
    let _ = d.eng.try_iter().count();
    d.send(ClientMessage::AskArtefact {
        artefact_id: a.id.clone(),
        text: "Add tomatoes".into(),
    });
    let b = turn(&d.eng);
    assert_eq!(b.task_id, t);
    assert!(b.prompt.contains("plan.md: Add tomatoes"), "{}", b.prompt);
    let said =
        d.h.store
            .ws
            .messages(&Place::Task(t))
            .last()
            .unwrap()
            .clone();
    assert_eq!(said.text, "Add tomatoes");
    assert_eq!(said.note, Some(Note::About { artefact_id: a.id }));
    assert!(!d.task("Plan it").seen);
}

#[test]
fn a_renamed_file_takes_its_messages_and_links_along() {
    let mut d = Desk::new("rename");
    let c = d.channel("Garden");
    d.result(&c, "Plan it", "docs/plan.md");
    std::fs::write(d.path(&c, "docs/index.md"), "See [the plan](plan.md).\n").unwrap();
    std::fs::write(d.path(&c, "top.html"), "<a href=\"docs/plan.md\">p</a>").unwrap();
    let id = d.h.store.ws.artefacts[0].id.clone();
    let rename = |name: &str| ClientMessage::RenameArtefact {
        artefact_id: id.clone(),
        name: name.into(),
    };
    assert!(d.refused(rename("index")).contains("already"));
    d.send(rename("Beds"));
    let a = d.h.store.ws.artefacts[0].clone();
    assert_eq!(a.path, "docs/Beds.md");
    assert!(d.path(&c, "docs/Beds.md").is_file() && !d.path(&c, "docs/plan.md").exists());
    assert_eq!(d.read(&c, "docs/index.md"), "See [the plan](Beds.md).\n");
    assert_eq!(d.read(&c, "top.html"), "<a href=\"docs/Beds.md\">p</a>");
    let last = feed(&d.h, &c).pop().unwrap().item.unwrap();
    assert_eq!(last.documents[0].path, "docs/Beds.md");
    // A later run that writes the new name makes the next version.
    assert_eq!(a.version, 1);
}

#[test]
fn a_file_moves_between_folders_and_comes_back_when_removed() {
    let mut d = Desk::new("move");
    let (c, other) = (d.channel("Garden"), d.channel("House"));
    d.result(&c, "Plan it", "plan.md");
    std::fs::write(d.path(&other, "plan.md"), "taken").unwrap();
    let id = d.h.store.ws.artefacts[0].id.clone();
    d.send(ClientMessage::MoveArtefact {
        artefact_id: id.clone(),
        channel_id: other.clone(),
    });
    assert_eq!(d.h.store.ws.artefacts[0].path, "plan 2.md");
    assert_eq!(d.read(&other, "plan.md"), "taken");
    let doc = feed(&d.h, &c)
        .pop()
        .unwrap()
        .item
        .unwrap()
        .documents
        .remove(0);
    let found = hoomate_core::artefacts::of_document(&d.h.store.ws, &c, &doc);
    assert_eq!(
        found.map(|a| a.id.clone()),
        Some(id.clone()),
        "its result still shows it"
    );
    d.send(ClientMessage::RemoveArtefact {
        artefact_id: id.clone(),
    });
    assert!(!d.path(&other, "plan 2.md").exists());
    assert!(d.h.store.ws.artefacts[0].removed_at.is_some());
    d.send(ClientMessage::RestoreArtefact {
        artefact_id: id.clone(),
    });
    assert!(d.path(&other, "plan 2.md").is_file());
    // A file that is gone from the disk says so.
    std::fs::remove_file(d.path(&other, "plan 2.md")).unwrap();
    let gone = d.refused(ClientMessage::RenameArtefact {
        artefact_id: id,
        name: "new".into(),
    });
    assert_eq!(gone, "plan 2.md is not on the laptop any more.");
}

#[test]
fn what_a_deleted_channel_leaves_is_kept_apart_and_opens() {
    let mut d = Desk::new("left");
    let (a, b) = (d.channel("Garden"), d.channel("Work"));
    d.result(&a, "Plan it", "plan.md");
    d.result(&b, "Plan work", "plan.md");
    let folders = [&a, &b].map(|c| d.ch(c).folder.clone());
    for c in [&a, &b] {
        d.send(ClientMessage::Delete {
            channel_id: c.clone(),
        });
    }
    d.later(2 * MIN);
    d.h.tick();
    let paths: Vec<String> =
        d.h.store
            .ws
            .artefacts
            .iter()
            .map(hoomate_core::artefacts::open_path)
            .collect();
    assert_eq!(paths, folders.clone().map(|f| format!("{f}/plan.md")));
    // The next Garden gets a folder of its own.
    let again = d.channel("Garden");
    assert_ne!(d.ch(&again).folder, folders[0]);
}

#[test]
fn a_channel_with_a_new_folder_still_finds_its_artefacts() {
    let mut d = Desk::new("new-folder");
    let c = d.channel("Garden");
    d.result(&c, "Plan it", "plan.md");
    let old = d.ch(&c).folder.clone();
    let mut edit = d.ch(&c).clone();
    edit.folder = d.dir.join("elsewhere").to_string_lossy().into_owned();
    d.send(ClientMessage::EditChannel {
        channel: Box::new(edit),
    });
    let ws = &d.h.store.ws;
    let id = ws.artefacts[0].id.clone();
    assert_eq!(
        hoomate_core::artefacts::full_path(ws, &ws.artefacts[0]),
        format!("{old}/plan.md")
    );
    let doc = feed(&d.h, &c)
        .pop()
        .unwrap()
        .item
        .unwrap()
        .documents
        .remove(0);
    let found = hoomate_core::artefacts::of_document(ws, &c, &doc);
    assert_eq!(found.map(|a| a.id.clone()), Some(id.clone()));
    d.send(ClientMessage::RenameArtefact {
        artefact_id: id,
        name: "Beds".into(),
    });
    assert!(std::path::Path::new(&old).join("Beds.md").is_file());
}

#[test]
fn files_you_add_are_yours() {
    let mut d = Desk::new("added");
    let c = d.channel("Garden");
    d.send(ClientMessage::AddArtefacts {
        channel_id: c.clone(),
        files: vec![file("map.png", b"\x89PNG")],
    });
    let a = &d.h.store.ws.artefacts[0];
    assert!(a.by_you && a.path == "attachments/map.png");
}

// ---- schedules --------------------------------------------------------------------------------

#[test]
fn a_schedule_runs_its_task_at_its_time() {
    let mut d = Desk::new("schedule");
    let c = d.channel("Garden");
    d.send(ClientMessage::SetSchedule {
        schedule_id: None,
        channel_id: c.clone(),
        text: "check the weather for tomorrow".into(),
        rule: Rule::Day { minute: 540 },
        post: true,
    });
    let s = d.h.store.ws.schedules[0].clone();
    assert_eq!(
        (s.title.as_str(), s.on),
        ("Check the weather for tomorrow", true)
    );
    let lines = feed(&d.h, &c);
    assert_eq!(
        lines[lines.len() - 2].text,
        "check the weather for tomorrow"
    );
    d.h.tick();
    assert!(d.h.store.ws.tasks().is_empty());
    d.later(61 * MIN);
    d.h.tick();
    let b = turn(&d.eng);
    assert_eq!(b.prompt, "Check the weather for tomorrow");
    let t = d.task("Check the weather for tomorrow");
    assert_eq!(t.schedule_id.as_deref(), Some(s.id.as_str()));
    let now = d.h.store.ws.schedules[0].clone();
    assert_eq!(now.last.unwrap().0, t.id);
    assert_eq!(now.next, s.next + DAY);
    d.h.tick();
    assert_eq!(d.h.store.ws.tasks().len(), 1, "once a day");
    // The laptop was off for three days: one run, not three.
    d.later(3 * DAY);
    d.h.tick();
    assert_eq!(d.h.store.ws.tasks().len(), 2);
    // Set to skip, a missed run only says so.
    let mut set = d.h.store.ws.settings.clone();
    set.agents.missed = Missed::Skip;
    d.send(ClientMessage::SetSettings { settings: set });
    d.later(DAY + 10 * MIN);
    d.h.tick();
    assert_eq!(d.h.store.ws.tasks().len(), 2);
    assert!(feed(&d.h, &c).pop().unwrap().text.contains("asleep"));
    // Off, nothing runs; deleted, it is gone and its line in the feed stays.
    d.send(ClientMessage::TurnSchedule {
        schedule_id: s.id.clone(),
        on: false,
    });
    d.later(DAY);
    d.h.tick();
    assert_eq!(d.h.store.ws.tasks().len(), 2);
    d.send(ClientMessage::RunSchedule {
        schedule_id: s.id.clone(),
    });
    assert_eq!(d.h.store.ws.tasks().len(), 3);
    d.send(ClientMessage::DeleteSchedule { schedule_id: s.id });
    assert!(d.h.store.ws.schedules.is_empty());
}

#[test]
fn a_time_that_passed_is_refused_and_once_runs_once() {
    let mut d = Desk::new("once");
    let c = d.channel("Garden");
    let now = d.clock.load(Ordering::Relaxed);
    let set = |at| ClientMessage::SetSchedule {
        schedule_id: None,
        channel_id: c.clone(),
        text: "Call the shop".into(),
        rule: Rule::Once { at },
        post: false,
    };
    assert!(d.refused(set(now - 1)).contains("passed"));
    d.send(set(now + 5 * MIN));
    d.later(6 * MIN);
    d.h.tick();
    d.h.tick();
    assert_eq!(d.h.store.ws.tasks().len(), 1);
    let s = d.h.store.ws.schedules[0].clone();
    assert!(s.ran && !s.on);
    let again = ClientMessage::TurnSchedule {
        schedule_id: s.id,
        on: true,
    };
    assert!(d.refused(again).contains("passed"));
    let _ = d.chat("q1", "Hi");
    let ClientMessage::SetSchedule { text, rule, .. } = set(now + DAY) else {
        unreachable!()
    };
    let in_chat = ClientMessage::SetSchedule {
        schedule_id: None,
        channel_id: "q1".into(),
        text,
        rule,
        post: false,
    };
    assert_eq!(d.refused(in_chat), "Pick a channel for it.");
}

// ---- older state ------------------------------------------------------------------------------

#[test]
fn state_from_before_artefacts_is_brought_up_to_date() {
    let mut d = Desk::new("older");
    let c = home(&d.h);
    d.h.change_channel(&c, |c| {
        c.name = "Home".into();
        c.emoji = "🏠".into();
    });
    ask(&mut d.h, &c, "What is on?");
    let _ = turn(&d.eng);
    d.answer(&c, "Nothing.");
    let t = d.result(&c, "Plan it", "plan.md");
    d.result(&c, "Plan it again", "gone.md");
    std::fs::remove_file(d.path(&c, "gone.md")).unwrap();
    // As v0.1.18 left it.
    d.h.store.ws.artefacts.clear();
    d.h.change_channel(&c, |c| {
        c.context = Default::default();
        c.used_at = 0;
    });
    d.h.store.before_artefacts = true;
    d.later(3 * DAY);
    d.h.boot("laptop");
    let general = d.ch(&c);
    assert_eq!(
        (general.name.as_str(), general.emoji.as_str()),
        ("General", "📥")
    );
    assert!(general.used_at > 0);
    let a = &d.h.store.ws.artefacts;
    assert_eq!(a.len(), 1, "a file that is gone has nothing to open");
    assert_eq!(
        (a[0].path.as_str(), a[0].task_id.as_ref()),
        ("plan.md", Some(&t))
    );
    assert_eq!(d.remembers(&c), ["What is on?", "Plan it", "Plan it again"]);
    assert!(d.task("Plan it").seen, "old results are not news");
}

#[test]
fn a_made_picture_is_kept_once_under_a_name_that_says_what_it_shows() {
    let mut r = Desk::new("made-picture");
    r.chat("qa", "Draw a kite and a boat");
    let images = PathBuf::from(&r.ch("qa").folder).with_extension("images");
    std::fs::create_dir_all(&images).unwrap();
    // The agent copied the boat into the folder itself. (The disk's clock ticks more slowly than
    // the one that notes when a turn began.)
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(r.path("qa", "boat.png"), b"\x89PNG\r\n\x1a\nboat").unwrap();
    for (n, title) in [(1, "a red kite over a green hill at dawn"), (2, "a boat")] {
        let path = images.join(format!("img-{n}.png"));
        let what = if n == 1 { "kite" } else { "boat" };
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(what.as_bytes());
        std::fs::write(&path, bytes).unwrap();
        r.h.engine_event(EngineEvent::Wrote {
            task_id: channel_key("qa"),
            files: vec![Document {
                path: path.to_string_lossy().into_owned(),
                kind: "image".into(),
                title: title.into(),
            }],
            chosen: false,
        });
    }
    r.writes("qa", &channel_key("qa"), "notes.md", "x", true);
    r.answer("qa", "Here they are.");
    let mut paths: Vec<&str> =
        r.h.store
            .ws
            .artefacts
            .iter()
            .map(|a| a.path.as_str())
            .collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "attachments/a-red-kite-over-a-green.png",
            "boat.png",
            "notes.md"
        ]
    );
    let _ = std::fs::remove_dir_all(&images);
}

#[test]
fn code_behind_a_result_is_no_result() {
    let mut r = Desk::new("code-behind");
    let made = |r: &mut Desk, id: &str| -> Vec<String> {
        let list = r.h.store.ws.artefacts.iter();
        let mut paths: Vec<String> = list
            .filter(|a| a.channel_id == id)
            .map(|a| a.path.clone())
            .collect();
        paths.sort();
        paths
    };
    // hoocode lists every file that Write made. A script then drew the chart, and the Image tool
    // made a picture that only its own step names.
    r.chat("qa", "Draw a chart");
    let key = channel_key("qa");
    r.writes("qa", &key, "kite.png", "\u{89}PNG", false);
    for name in ["chart.py", "chart.css", "page.html"] {
        r.writes("qa", &key, name, "x", true);
    }
    // The disk's clock ticks more slowly than the one that notes when a turn began.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(r.path("qa", "chart.svg"), "<svg/>").unwrap();
    r.answer("qa", "Here is the chart.");
    assert_eq!(made(&mut r, "qa"), ["chart.svg", "kite.png", "page.html"]);

    // Code alone is what was asked for.
    r.chat("qb", "Write a script");
    r.writes("qb", &channel_key("qb"), "tidy.py", "x", true);
    r.answer("qb", "Here is the script.");
    assert_eq!(made(&mut r, "qb"), ["tidy.py"]);
}
