//! The whole window with a small workspace: every place, pane, menu and form draws, and the keys
//! go where the design says.

use gpui::{Entity, TestAppContext, VisualTestContext};
use hoomate_protocol::{
    Artefact, Ask, AskKind, AskOption, Author, Change, Channel, Group, Message, OptionStyle,
    Schedule, Step, Task, TaskState,
};

use super::*;
use hoomate_core::reorganise::Node;

const NOW: i64 = 1_798_000_000_000;

fn workspace() -> Workspace {
    let mut ws = Workspace::default();
    let channel = |id: &str, name: &str, chat: bool| Channel {
        id: id.into(),
        group_id: if chat { "" } else { "personal" }.into(),
        name: name.into(),
        emoji: "🌱".into(),
        folder: format!("/w/{id}"),
        chat,
        ..Default::default()
    };
    let said = |id: &str, author: Author, text: &str, task: Option<&str>| Message {
        id: id.into(),
        author,
        text: text.into(),
        at: NOW,
        task_id: task.map(str::to_string),
        ..Default::default()
    };
    let place = |id: &str| Place::Channel(id.into());
    let task = |id: &str, title: &str, state: TaskState| Task {
        id: id.into(),
        channel_id: "garden".into(),
        title: title.into(),
        state,
        updated_at: NOW,
        steps: vec![
            Step {
                text: "Measure the beds".into(),
                done: true,
            },
            Step {
                text: "Order the seeds".into(),
                done: false,
            },
        ],
        ..Default::default()
    };
    let mut waits = task("t1", "Plan the beds", TaskState::NeedsYou);
    waits.ask = Some(Ask {
        id: "a1".into(),
        kind: AskKind::Approval,
        question: "Order the seeds?".into(),
        detail: "It costs £12.".into(),
        options: ["Approve", "Decline"]
            .map(|l| AskOption {
                id: l.to_lowercase(),
                label: l.into(),
                style: OptionStyle::Default,
            })
            .into(),
    });
    let mut done = task("t3", "Compare the kits", TaskState::Done);
    done.summary = "Kit B **fits** best.".into();
    let artefact = |id: &str, channel: &str, path: &str, task: Option<&str>| Artefact {
        id: id.into(),
        channel_id: channel.into(),
        path: path.into(),
        task_id: task.map(str::to_string),
        at: NOW,
        ..Default::default()
    };
    for c in [
        Change::Group {
            group: Group {
                id: "personal".into(),
                name: "Personal".into(),
                emoji: "🏡".into(),
                ..Default::default()
            },
        },
        Change::Channel {
            channel: Channel {
                home: true,
                ..channel("general", "General", false)
            },
        },
        Change::Channel {
            channel: channel("garden", "Garden", false),
        },
        Change::Channel {
            channel: channel("q1", "What grows in shade?", true),
        },
        Change::Task { task: waits },
        Change::Task {
            task: task("t2", "Dig the beds", TaskState::Working),
        },
        Change::Task { task: done },
        Change::Artefact {
            artefact: artefact("d1", "garden", "plan.md", Some("t3")),
        },
        Change::Artefact {
            artefact: artefact("d2", "garden", "costs.csv", None),
        },
        Change::Artefact {
            artefact: artefact("d3", "q1", "shade.html", None),
        },
        Change::Schedule {
            schedule: Schedule {
                id: "s1".into(),
                channel_id: "garden".into(),
                title: "Water the beds".into(),
                text: "Water the beds".into(),
                rule: Rule::Day { minute: 420 },
                on: true,
                next: NOW + 3_600_000,
                last: None,
                ran: false,
            },
        },
        Change::Message {
            place: place("garden"),
            message: said("m1", Author::You, "Plan the beds", Some("t1")),
        },
        Change::Message {
            place: place("garden"),
            message: said("m2", Author::Coordinator, "- one\n- `two`", None),
        },
        Change::Message {
            place: place("q1"),
            message: said("m3", Author::You, "What grows in shade?", None),
        },
        Change::Message {
            place: place("q1"),
            message: said("m4", Author::Coordinator, "Ferns and **hostas**.", None),
        },
    ] {
        ws.apply_unchecked(c);
    }
    ws
}

fn window(cx: &mut TestAppContext) -> (Entity<Hoomate>, &mut VisualTestContext) {
    cx.update(|cx| {
        inkuno_ui::assets::init_fonts(cx);
        cx.set_global(DeviceSettings::default());
        cx.bind_keys(crate::line::bindings());
        cx.bind_keys(crate::field::bindings());
        cx.bind_keys(crate::document::bindings());
        cx.bind_keys(super::bindings());
    });
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut app = Hoomate::new(None, window, cx);
        // No host answers here: requests stay unsent, and the window shows what it holds.
        app.connect_to(Pairing {
            also: None,
            addr: "127.0.0.1:1".into(),
            token: "none".into(),
        });
        app.status = Status::Connected {
            host: "MacBook".into(),
        };
        app.started = true;
        app.ws = workspace();
        let ws = app.ws.clone();
        app.org.set_shape(&ws);
        app
    });
    draw(cx);
    (app, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
    });
    cx.run_until_parked();
}

/// Presses keys written with `cmd-`, as the platform here has them.
fn press(cx: &mut VisualTestContext, keys: &str) {
    let keys = if cfg!(target_os = "macos") {
        keys.to_string()
    } else {
        keys.replace("cmd-", "ctrl-")
    };
    cx.simulate_keystrokes(&keys);
    draw(cx);
}

#[gpui::test]
fn the_keys_go_to_the_places_in_order(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    for (i, p) in PLACES.into_iter().enumerate().skip(1) {
        press(cx, &format!("cmd-{}", i + 1));
        app.read_with(cx, |a, _| assert_eq!(a.view, View::Place(p)));
    }
    // Home and back.
    press(cx, "cmd-j");
    app.read_with(cx, |a, _| assert_eq!(a.view, View::Place(PlaceId::Home)));
    press(cx, "cmd-j");
    app.read_with(cx, |a, _| {
        assert_eq!(a.view, View::Place(PlaceId::Scheduled))
    });
    press(cx, "cmd-6");
    app.read_with(cx, |a, _| assert!(a.now_open));
    press(cx, "escape");
    app.read_with(cx, |a, _| assert!(!a.now_open));
}

#[gpui::test]
fn a_channel_its_task_and_its_panes_draw(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    app.update(cx, |a, _| a.show_channel("garden".into()));
    draw(cx);
    for t in ["t1", "t2", "t3"] {
        app.update(cx, |a, cx| a.open_task(t.into(), false, cx));
        draw(cx);
        app.read_with(cx, |a, _| assert_eq!(a.side, Some(Side::Task(t.into()))));
    }
    for s in [Side::Context, Side::Artefacts] {
        app.update(cx, |a, _| a.toggle_side(s.clone()));
        draw(cx);
        app.read_with(cx, |a, _| assert_eq!(a.side, Some(s)));
    }
    // Focus, then out, then the pane closes.
    press(cx, "cmd-.");
    app.read_with(cx, |a, _| assert!(a.alone.is_some()));
    press(cx, "escape");
    app.read_with(cx, |a, _| assert!(a.alone.is_none() && a.side.is_some()));
    press(cx, "cmd-w");
    app.read_with(cx, |a, _| assert!(a.side.is_none()));
}

#[gpui::test]
fn an_artefact_takes_the_whole_space_and_the_arrows_walk(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    press(cx, "cmd-4");
    app.update_in(cx, |a, window, cx| a.open_artefact("d1".into(), window, cx));
    draw(cx);
    let open = |a: &Hoomate| a.viewer.as_ref().map(|v| v.path.clone());
    let first = app.read_with(cx, |a, _| open(a));
    assert_eq!(first.as_deref(), Some("plan.md"));
    press(cx, "right");
    let next = app.read_with(cx, |a, _| open(a));
    press(cx, "left");
    press(cx, "left");
    let before = app.read_with(cx, |a, _| open(a));
    assert!(next != first || before != first, "the arrows open another");
    press(cx, "escape");
    app.read_with(cx, |a, _| {
        assert!(a.viewer.is_none());
        assert_eq!(a.view, View::Place(PlaceId::Artefacts));
    });
}

#[gpui::test]
fn back_from_a_linked_document_is_the_one_with_the_link(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    press(cx, "cmd-4");
    app.update_in(cx, |a, window, cx| a.open_artefact("d1".into(), window, cx));
    draw(cx);
    let open = |a: &Hoomate| a.viewer.as_ref().map(|v| v.path.clone());
    for to in ["notes/more.md", "notes/last.md"] {
        app.update_in(cx, |a, _, cx| {
            let view = a.viewer.as_ref().unwrap().view.clone();
            view.update(cx, |_, cx| cx.emit(DocumentEvent::Follow(to.into())));
        });
        draw(cx);
        assert_eq!(app.read_with(cx, |a, _| open(a)).as_deref(), Some(to));
    }
    for back in [Some("notes/more.md"), Some("plan.md"), None] {
        press(cx, "escape");
        assert_eq!(app.read_with(cx, |a, _| open(a)).as_deref(), back);
    }
}

#[gpui::test]
fn every_menu_and_form_draws(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    let at = gpui::point(gpui::px(300.), gpui::px(200.));
    let ch = |c: &str| Node::Channel(c.into());
    for n in [
        Node::Group("personal".into()),
        ch("general"),
        ch("garden"),
        ch("q1"),
        Node::Task("t1".into()),
        Node::Artefact("d1".into()),
        Node::Talk {
            channel: "q1".into(),
            id: "m3".into(),
        },
    ] {
        app.update(cx, |a, cx| a.open_menu(n.clone(), at, cx));
        draw(cx);
        app.read_with(cx, |a, _| assert!(a.org.is_open(), "{n:?}"));
        press(cx, "escape");
        app.read_with(cx, |a, _| assert!(!a.org.is_open(), "{n:?}"));
        // A name is changed in place, or in a small form when it stands nowhere.
        if !matches!(n, Node::Talk { .. }) {
            app.update_in(cx, |a, window, cx| a.start_rename(n.clone(), window, cx));
            draw(cx);
            press(cx, "escape");
            app.read_with(cx, |a, _| assert!(!a.org.is_open(), "{n:?}"));
        }
    }
    app.update_in(cx, |a, window, cx| a.open_new(true, None, window, cx));
    draw(cx);
    // Without a name it stays open and says so.
    press(cx, "enter");
    app.read_with(cx, |a, _| assert!(a.org.is_open()));
    press(cx, "escape");
    app.update_in(cx, |a, window, cx| a.edit_schedule("s1", window, cx));
    draw(cx);
    app.read_with(cx, |a, _| assert!(a.org.is_open()));
    press(cx, "escape");
    app.update(cx, |a, _| a.show_channel("q1".into()));
    for menu in [
        Hoomate::open_options,
        Hoomate::open_plus_menu,
        Hoomate::open_new_menu,
    ] {
        app.update(cx, |a, cx| menu(a, at, cx));
        draw(cx);
        press(cx, "escape");
    }
}

#[gpui::test]
fn ask_or_find_finds_and_opens(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    press(cx, "cmd-k");
    app.read_with(cx, |a, _| assert!(a.ask.open));
    cx.simulate_input("garden");
    draw(cx);
    press(cx, "escape");
    app.read_with(cx, |a, _| assert!(!a.ask.open));
}

#[gpui::test]
fn a_changed_from_the_host_repaints_without_a_key(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    // The client's thread queues every workspace change for the next poll.
    app.update(cx, |a, _| {
        // No host answers in a test, and that news comes whenever it does: not in the middle of this.
        if let Some(client) = a.client.take() {
            client.stop();
        }
        a.inbox.lock().unwrap().push(hoomate_client::Event::Changed);
    });
    // That poll reports the change (so its caller refreshes the window), with no key pressed.
    let changed = app.update(cx, |a, cx| a.poll(cx));
    assert!(changed);
    draw(cx);
    // Drained: the next poll has nothing to say until the host speaks again (or 20 s pass).
    let changed = app.update(cx, |a, cx| a.poll(cx));
    assert!(!changed);
}

#[gpui::test]
fn small_and_dark_windows_draw(cx: &mut TestAppContext) {
    let (app, cx) = window(cx);
    app.update(cx, |a, cx| a.set_theme(Theme::dark(), cx));
    for (w, h) in [(640., 420.), (900., 600.), (1900., 1100.)] {
        cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
        for p in PLACES {
            app.update(cx, |a, _| a.show_place(p));
            draw(cx);
        }
        app.update(cx, |a, cx| {
            a.show_channel("garden".into());
            a.open_task("t1".into(), false, cx);
        });
        draw(cx);
    }
}
