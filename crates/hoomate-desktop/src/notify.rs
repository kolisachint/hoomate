//! System notifications on this machine when a task changes state, by the toggles and quiet
//! hours in Settings › Notifications. The host's ntfy alerts to the iPhone are separate.

use hoomate_core::Workspace;
use hoomate_protocol::{Ask, Pulse, TaskState};

use crate::device::Notify;

/// One notification: a title and a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// What changed from `old` to `new` that the person asked to hear about, at `minute` after
/// midnight. Nothing on the first look at a workspace (a fresh connection is not news).
pub fn notices(old: &Workspace, new: &Workspace, n: &Notify, minute: u16) -> Vec<Notice> {
    if old.workstation.is_none() || n.quiet.is_some_and(|q| q.contains(minute)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let id = |a: &Option<Ask>| a.as_ref().map(|a| a.id.clone());
    // A chat or a channel's own agent asks.
    for c in new.channels.iter().filter(|c| new.is_live(&c.id)) {
        let Some(ask) = c.ask.as_ref().filter(|_| n.needs_you) else {
            continue;
        };
        if old.channel(&c.id).and_then(|o| id(&o.ask)).as_ref() != Some(&ask.id) {
            out.push(Notice {
                title: format!("🙋 {}", c.name),
                body: ask.question.clone(),
            });
        }
    }
    for t in new.tasks() {
        let was = old.task(&t.id);
        let before = was.map(|o| o.state);
        // One question can follow another without work between them.
        let next_question = t.ask.is_some() && was.is_some_and(|o| id(&o.ask) != id(&t.ask));
        let stuck = |t: &hoomate_protocol::Task| {
            t.work
                .as_ref()
                .filter(|w| w.pulse == Pulse::Stuck)
                .map(|w| w.why.clone())
        };
        if n.needs_you
            && let Some(why) = stuck(t).filter(|_| was.is_none_or(|o| stuck(o).is_none()))
        {
            out.push(Notice {
                title: format!("⚠️ {}", t.title),
                body: format!("May be stuck. {why}"),
            });
            continue;
        }
        if before == Some(t.state) && !next_question {
            continue;
        }
        let (on, mark, line) = match t.state {
            TaskState::Working if before.is_none() => (n.started, "🔄", "Started".to_string()),
            TaskState::Working => continue,
            TaskState::NeedsYou => (
                n.needs_you,
                "🙋",
                t.ask
                    .as_ref()
                    .map(|a| a.question.clone())
                    .unwrap_or_else(|| "Needs you".into()),
            ),
            // The person knows that they stopped it.
            TaskState::Stopped => (
                n.stopped && t.failure.is_some(),
                "⏸️",
                hoomate_core::board::stop_reason(t),
            ),
            TaskState::Done => (n.done, "✅", "Done".to_string()),
        };
        if on {
            out.push(Notice {
                title: format!("{mark} {}", t.title),
                body: line,
            });
        }
    }
    out
}

/// The local time as minutes after midnight.
pub fn local_minute() -> u16 {
    let now = jiff::Zoned::now();
    (now.hour() as u16) * 60 + now.minute() as u16
}

/// Says which app the notifications are from. Without it, the notification library looks for
/// an application called "use_default" with AppleScript, and macOS asks the person where that is.
#[cfg(target_os = "macos")]
fn name_the_app() {
    // Only the first call counts. It fails where the app is not installed (a build run from a
    // folder): the notifications then show without its icon, and nothing is asked either way.
    let _ = notify_rust::set_application(APP_ID);
}

/// The bundle id in `packaging/macos/Info.plist`.
#[cfg(any(target_os = "macos", test))]
const APP_ID: &str = "dev.hoomate.desktop";

/// Shows them, off the UI thread (the system call can block).
pub fn show(notices: Vec<Notice>) {
    if notices.is_empty() || !crate::permissions::may_notify() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("hoomate-notify".into())
        .spawn(move || {
            #[cfg(target_os = "macos")]
            name_the_app();
            for n in notices {
                let mut notice = notify_rust::Notification::new();
                notice.appname("hoomate").summary(&n.title).body(&n.body);
                // The icon the Linux archive installs; macOS shows the app's own.
                if cfg!(target_os = "linux") {
                    notice.icon("dev.hoomate.Hoomate");
                }
                if let Err(e) = notice.show() {
                    eprintln!("hoomate-desktop: could not show a notification: {e}");
                    return;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use hoomate_protocol::{Change, Task, Workstation};

    use super::*;

    fn ws(tasks: &[(&str, TaskState)]) -> Workspace {
        let mut w = Workspace::default();
        w.apply_unchecked(Change::Workstation {
            workstation: Workstation {
                id: "w1".into(),
                name: "laptop".into(),
                host_version: String::new(),
                hoocode_version: String::new(),
                hoocode_trouble: String::new(),
                mac: false,
                folders: Vec::new(),
            },
        });
        for (id, state) in tasks {
            w.apply_unchecked(Change::Task {
                task: Task {
                    id: (*id).into(),
                    channel_id: "c1".into(),
                    title: format!("Task {id}"),
                    state: *state,
                    summary: String::new(),
                    ask: None,
                    steps: Vec::new(),
                    session: None,
                    created_at: 1,
                    updated_at: 1,
                    closed: false,
                    queued: false,
                    failure: None,
                    named_by_you: false,
                    after: Vec::new(),
                    past_plans: Vec::new(),
                    seen: false,
                    schedule_id: None,
                    started_by: None,
                    folder: String::new(),
                    work: None,
                    took: None,
                },
            });
        }
        w
    }

    #[test]
    fn toggles_and_quiet_hours_decide() {
        let n = Notify::default();
        let old = ws(&[("t1", TaskState::Working), ("t2", TaskState::Working)]);
        let new = ws(&[
            ("t1", TaskState::Done),
            ("t2", TaskState::Working),
            ("t3", TaskState::Working),
        ]);
        let noon = 12 * 60;
        // Only what needs the person, unless they ask for more.
        assert!(notices(&old, &new, &n, noon).is_empty());
        let n = Notify {
            done: true,
            started: true,
            ..n
        };
        let got = notices(&old, &new, &n, noon);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].title, "✅ Task t1");
        assert!(
            notices(&old, &new, &n, 23 * 60).is_empty(),
            "quiet at night"
        );
        assert!(notices(&Workspace::default(), &new, &n, noon).is_empty());
    }

    #[test]
    fn a_task_that_may_be_stuck_or_failed_is_heard_once() {
        let with = |state, pulse: Option<Pulse>, failure: Option<&str>| {
            let mut w = ws(&[("t1", state)]);
            let mut t = w.task("t1").unwrap().clone();
            t.work = pulse.map(|pulse| hoomate_protocol::Work {
                pulse,
                why: "Its agent doesn't answer.".into(),
                ..Default::default()
            });
            t.failure = failure.map(str::to_string);
            w.apply_unchecked(Change::Task { task: t });
            w
        };
        let n = Notify::default();
        let heard = |a: &Workspace, b: &Workspace| notices(a, b, &n, 12 * 60);
        let works = with(TaskState::Working, Some(Pulse::Working), None);
        let quiet = with(TaskState::Working, Some(Pulse::Quiet), None);
        let stuck = with(TaskState::Working, Some(Pulse::Stuck), None);
        assert!(heard(&works, &quiet).is_empty());
        assert_eq!(
            heard(&quiet, &stuck)[0].body,
            "May be stuck. Its agent doesn't answer."
        );
        assert!(heard(&stuck, &stuck).is_empty());
        let failed = with(
            TaskState::Stopped,
            None,
            Some("The agent quit unexpectedly"),
        );
        assert_eq!(
            heard(&works, &failed)[0].body,
            "The agent quit unexpectedly."
        );
        // The person stopped it: no news.
        assert!(heard(&works, &with(TaskState::Stopped, None, None)).is_empty());
    }

    #[test]
    fn a_chats_question_and_a_second_one_are_heard() {
        use hoomate_protocol::{AskKind, Channel};
        let ask = |id: &str| Ask {
            id: id.into(),
            kind: AskKind::Approval,
            question: format!("OK to {id}?"),
            detail: String::new(),
            options: Vec::new(),
        };
        let asked = |id: Option<&str>| {
            let mut w = ws(&[("t1", TaskState::NeedsYou)]);
            let mut t = w.task("t1").unwrap().clone();
            t.ask = id.map(ask);
            w.apply_unchecked(Change::Task { task: t });
            w.apply_unchecked(Change::Channel {
                channel: Channel {
                    id: "q1".into(),
                    name: "Kites".into(),
                    chat: true,
                    ask: id.map(ask),
                    ..Default::default()
                },
            });
            w
        };
        let n = Notify::default();
        let heard = |a, b| notices(&asked(a), &asked(b), &n, 12 * 60);
        assert_eq!(heard(Some("draw"), Some("draw")), []);
        let both = heard(Some("draw"), Some("copy"));
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].title, "🙋 Kites");
        assert!(both.iter().all(|n| n.body == "OK to copy?"));
        assert_eq!(heard(Some("draw"), None), []);
    }

    #[test]
    fn the_notifications_name_the_installed_app() {
        let plist = include_str!("../../../packaging/macos/Info.plist");
        assert!(plist.contains(&format!("<string>{APP_ID}</string>")));
    }
}
