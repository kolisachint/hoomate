//! How the running agents are. The host decides it, from what the engine hears and what hoocode
//! answers when it is asked, and every app shows the same ([`Work`]).
//!
//! A long command says nothing while it runs, so silence alone is no sign of trouble: such a task
//! is quiet. It may be stuck when hoocode doesn't answer, when hoocode says that nothing runs, or
//! when nothing came for very long. Then the person is told once. Nothing is ever stopped here.

use hoomate_core::shown;
use hoomate_engine::{Alive, EngineEvent, channel_key, channel_of};
use hoomate_protocol::{Change, Millis, Pulse, Task, TaskState, Work};

use super::Host;

const MINUTE: Millis = 60_000;
/// Without news for this long an agent is quiet.
const QUIET: Millis = MINUTE;
/// An agent that thinks says nothing either, but not for this long.
const THINKS: Millis = 10 * MINUTE;
/// A command that says nothing and does nothing for this long is worth a look.
const LONG: Millis = 30 * MINUTE;
/// The clock went on this far between two looks: the laptop slept, and its agents with it.
const SLEPT: Millis = 3 * MINUTE;

/// What the host knows of one task's running agent.
#[derive(Debug, Clone)]
pub(super) struct Live {
    work: Work,
    /// What hoocode answered last, since the last news.
    alive: Option<Alive>,
    /// How often in a row hoocode said that nothing runs: once can be a turn that just ended.
    idle: u8,
    /// The person was told that it may be stuck.
    told: bool,
}

impl Live {
    fn new(now: Millis) -> Live {
        Live {
            work: Work {
                heard: now,
                began: now,
                ..Default::default()
            },
            alive: None,
            idle: 0,
            told: false,
        }
    }

    fn heard(&mut self, now: Millis) {
        self.work.heard = now;
        self.alive = None;
        self.idle = 0;
        self.told = false;
    }

    /// Works the pulse out for `now`.
    fn judge(&mut self, now: Millis) {
        let silent = now - self.work.heard;
        let why = match self.alive {
            Some(Alive::Silent) => "Its agent doesn't answer.",
            Some(Alive::Idle) if self.idle > 1 => "Its agent stopped without a word.",
            _ if self.work.doing.is_empty() && silent >= THINKS => {
                "Nothing came for 10 minutes, and no step runs."
            }
            _ if silent >= LONG => {
                "Nothing came from this step for 30 minutes. It may be stuck, or only slow."
            }
            _ => "",
        };
        self.work.why = why.into();
        self.work.pulse = if !why.is_empty() {
            Pulse::Stuck
        } else if silent >= QUIET {
            Pulse::Quiet
        } else {
            Pulse::Working
        };
    }
}

impl Host {
    /// Puts how its agent is on a task that is about to be saved: it is there only while one runs.
    pub(super) fn with_work(&mut self, t: &mut Task) {
        let now = self.now();
        t.work = match t.state {
            TaskState::Working if !t.queued => {
                let live = self
                    .live
                    .entry(t.id.clone())
                    .or_insert_with(|| Live::new(now));
                if t.work.is_none() {
                    // It starts, or goes on after an answer.
                    live.heard(now);
                }
                live.judge(now);
                Some(live.work.clone())
            }
            // The run goes on after the answer.
            TaskState::NeedsYou => None,
            _ => {
                if let Some(live) = self.live.remove(&t.id)
                    && t.state == TaskState::Done
                {
                    t.took = Some(now - live.work.began);
                }
                None
            }
        };
    }

    /// A channel's or chat's agent begins to answer. A task's begins with the task's state.
    pub(super) fn answers(&mut self, key: &str) {
        if channel_of(key).is_none() {
            return;
        }
        let now = self.now();
        let live = self
            .live
            .entry(key.to_string())
            .or_insert_with(|| Live::new(now));
        live.heard(now);
        self.show_work(key);
    }

    /// Its turn is over.
    pub(super) fn answered_all(&mut self, key: &str) {
        self.live.remove(key);
        if let Some(channel) = channel_of(key) {
            self.change_channel(channel, |c| c.work = None);
        }
    }

    /// Takes in what an event tells about an agent. `true`: it told nothing else.
    pub(super) fn hear(&mut self, key: &str, e: &EngineEvent) -> bool {
        let now = self.now();
        let Some(live) = self.live.get_mut(key) else {
            return matches!(
                e,
                EngineEvent::Doing { .. } | EngineEvent::Heard { .. } | EngineEvent::Checked { .. }
            );
        };
        match e {
            EngineEvent::Checked { alive, .. } => {
                live.work.checked = now;
                live.alive = Some(*alive);
                match alive {
                    // Its command says nothing and works.
                    Alive::Busy => {
                        live.heard(now);
                    }
                    Alive::Idle => live.idle = live.idle.saturating_add(1),
                    Alive::Runs | Alive::Silent => live.idle = 0,
                }
            }
            EngineEvent::Doing { text, .. } => {
                live.heard(now);
                live.work.doing = if text.is_empty() {
                    String::new()
                } else {
                    shown::doing(text)
                };
                live.work.since = if text.is_empty() { 0 } else { now };
            }
            _ => live.heard(now),
        }
        self.show_work(key);
        matches!(
            e,
            EngineEvent::Doing { .. } | EngineEvent::Heard { .. } | EngineEvent::Checked { .. }
        )
    }

    /// Looks at every running agent's clock.
    pub(super) fn judge_all(&mut self) {
        let now = self.now();
        if self.looked_at > 0 && now - self.looked_at > SLEPT {
            for live in self.live.values_mut() {
                live.heard(now);
            }
        }
        self.looked_at = now;
        let ids: Vec<String> = self.live.keys().cloned().collect();
        for id in ids {
            self.show_work(&id);
        }
    }

    /// Sends a task's work to the apps when it says something new, and tells the person once when
    /// it may be stuck.
    fn show_work(&mut self, task_id: &str) {
        let now = self.now();
        if let Some(channel) = channel_of(task_id) {
            return self.show_channel_work(channel, now);
        }
        let Some(mut t) = self.task(task_id) else {
            self.live.remove(task_id);
            return;
        };
        if t.state != TaskState::Working || t.queued {
            return;
        }
        let Some(live) = self.live.get_mut(task_id) else {
            return;
        };
        live.judge(now);
        let work = live.work.clone();
        let tell = work.pulse == Pulse::Stuck && !live.told;
        live.told |= tell;
        let same = t.work.as_ref().is_some_and(|w| same(w, &work));
        if tell {
            self.alerts.needs_you(
                &self.store.ws.settings.alerts,
                &t.title,
                &format!("May be stuck. {}", work.why),
            );
        }
        if !same {
            t.work = Some(work);
            // Not `put`: this happens often, and the task's place in the list and its copy on disk
            // stay as they are.
            self.store.commit(Change::Task { task: t });
        }
    }

    /// The same for an agent that answers in its channel. The person waits there and sees it: no
    /// alert.
    fn show_channel_work(&mut self, channel: &str, now: Millis) {
        let Some(live) = self.live.get_mut(&channel_key(channel)) else {
            return;
        };
        live.judge(now);
        let work = live.work.clone();
        let asks = |c: &hoomate_protocol::Channel| c.ask.is_some();
        let Some(c) = self.store.ws.channel(channel) else {
            self.live.remove(&channel_key(channel));
            return;
        };
        if asks(c) {
            return;
        }
        if !c.work.as_ref().is_some_and(|w| same(w, &work)) {
            self.change_channel(channel, |c| c.work = Some(work));
        }
    }
}

/// Whether two say the same to the person. While an agent works, the time of the last news changes
/// all the time and shows nowhere.
fn same(a: &Work, b: &Work) -> bool {
    a.pulse == b.pulse
        && a.doing == b.doing
        && a.since == b.since
        && a.why == b.why
        && a.checked == b.checked
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    use hoomate_protocol::{Ask, AskKind, AskMode, ClientMessage, PhoneAlerts};

    use super::super::EngineCmd;
    use super::*;
    use crate::alert::Alerts;
    use crate::store::Store;

    struct Heard(Arc<Mutex<Vec<String>>>);

    impl Alerts for Heard {
        fn needs_you(&self, _: &PhoneAlerts, _: &str, question: &str) {
            self.0.lock().unwrap().push(question.into());
        }
    }

    struct Lab {
        host: Host,
        clock: Arc<AtomicI64>,
        told: Arc<Mutex<Vec<String>>>,
        cmds: mpsc::Receiver<EngineCmd>,
        task: String,
    }

    impl Lab {
        /// A task that runs since minute 1000.
        fn new() -> Lab {
            let clock = Arc::new(AtomicI64::new(1000 * MINUTE));
            let told = Arc::default();
            let (tx, cmds) = mpsc::channel();
            let c = clock.clone();
            let mut host = Host::new(
                Store::in_memory(),
                tx,
                Box::new(Heard(Arc::clone(&told))),
                Box::new(move || c.load(Ordering::SeqCst)),
            );
            host.boot("laptop");
            let channel_id = host.store.ws.home().unwrap().id.clone();
            host.client(ClientMessage::Ask {
                channel_id,
                text: "Test the app".into(),
                task_id: None,
                mode: AskMode::Task,
                attachments: vec![],
            });
            host.tick();
            let task = host.store.ws.tasks()[0].id.clone();
            Lab {
                host,
                clock,
                told,
                cmds,
                task,
            }
        }

        /// Time goes on, with the host looking every 20 seconds.
        fn minutes(&mut self, n: i64) {
            for _ in 0..n * 3 {
                self.clock.fetch_add(20_000, Ordering::SeqCst);
                self.host.tick();
            }
        }

        fn says(&mut self, alive: Alive) {
            self.host.engine_event(EngineEvent::Checked {
                task_id: self.task.clone(),
                alive,
            });
        }

        fn does(&mut self, text: &str) {
            self.host.engine_event(EngineEvent::Doing {
                task_id: self.task.clone(),
                text: text.into(),
            });
        }

        fn task(&self) -> Task {
            self.host.store.ws.task(&self.task).unwrap().clone()
        }

        fn pulse(&self) -> Pulse {
            self.task().work.unwrap().pulse
        }

        fn told(&self) -> usize {
            self.told.lock().unwrap().len()
        }
    }

    #[test]
    fn a_long_quiet_command_is_quiet_and_runs_on() {
        let mut lab = Lab::new();
        lab.does("Ran cargo test");
        assert_eq!(lab.task().work.unwrap().doing, "Running the tests");
        assert_eq!(lab.pulse(), Pulse::Working);
        for _ in 0..12 {
            lab.minutes(1);
            lab.says(Alive::Runs);
        }
        assert_eq!(lab.pulse(), Pulse::Quiet);
        assert_eq!(lab.task().state, TaskState::Working);
        assert_eq!(lab.told(), 0);
        let stops = |c: &EngineCmd| matches!(c, EngineCmd::Stop { .. } | EngineCmd::Forget { .. });
        assert!(!lab.cmds.try_iter().any(|c| stops(&c)));
        // Its command computes: that is work.
        lab.says(Alive::Busy);
        assert_eq!(lab.pulse(), Pulse::Working);
        // Nothing at all for half an hour: the person hears of it once, and it still runs.
        lab.minutes(40);
        assert_eq!(lab.pulse(), Pulse::Stuck);
        assert_eq!((lab.told(), lab.task().state), (1, TaskState::Working));
        lab.does("");
        assert_eq!(lab.pulse(), Pulse::Working);
    }

    #[test]
    fn an_agent_that_does_not_answer_may_be_stuck() {
        let mut lab = Lab::new();
        lab.minutes(2);
        lab.says(Alive::Silent);
        assert_eq!(lab.pulse(), Pulse::Stuck);
        assert_eq!(lab.told(), 1);
        lab.says(Alive::Runs);
        assert_eq!(lab.pulse(), Pulse::Quiet);
        // hoocode says that nothing runs. Once can be a turn that just ended.
        lab.says(Alive::Idle);
        assert_eq!(lab.pulse(), Pulse::Quiet);
        lab.says(Alive::Idle);
        assert_eq!(lab.pulse(), Pulse::Stuck);
    }

    #[test]
    fn a_laptop_that_slept_has_no_stuck_tasks() {
        let mut lab = Lab::new();
        lab.clock.fetch_add(8 * 60 * MINUTE, Ordering::SeqCst);
        lab.host.tick();
        assert_eq!(lab.pulse(), Pulse::Working);
        assert_eq!(lab.told(), 0);
    }

    #[test]
    fn waiting_for_the_person_is_no_silence_and_the_run_has_one_length() {
        let mut lab = Lab::new();
        lab.minutes(1);
        lab.host.engine_event(EngineEvent::Asks {
            task_id: lab.task.clone(),
            ask: Ask {
                id: "a".into(),
                kind: AskKind::Approval,
                question: "Delete it?".into(),
                detail: String::new(),
                options: vec![],
            },
        });
        assert_eq!(lab.told(), 1);
        lab.minutes(60);
        assert_eq!(lab.task().work, None);
        assert_eq!(lab.told(), 1);
        lab.host.engine_event(EngineEvent::AskSettled {
            task_id: lab.task.clone(),
            ask_id: "a".into(),
        });
        assert_eq!(lab.pulse(), Pulse::Working);
        lab.minutes(1);
        lab.host.engine_event(EngineEvent::Finished {
            task_id: lab.task.clone(),
            result: Ok(()),
        });
        let t = lab.task();
        assert_eq!((t.state, t.work), (TaskState::Done, None));
        assert_eq!(t.took, Some(62 * MINUTE));
        // Done is no reason to call the person.
        assert_eq!(lab.told(), 1);
    }

    #[test]
    fn check_and_retry_reach_the_agent_of_a_running_task() {
        let mut lab = Lab::new();
        lab.minutes(5);
        lab.cmds.try_iter().count();
        let task_id = lab.task.clone();
        lab.host.client(ClientMessage::Check {
            task_id: task_id.clone(),
        });
        assert!(matches!(lab.cmds.try_recv(), Ok(EngineCmd::Check { .. })));
        lab.host.client(ClientMessage::Resume { task_id });
        let Ok(EngineCmd::Turn(brief)) = lab.cmds.try_recv() else {
            panic!("expected a turn");
        };
        assert!(brief.instead);
        assert_eq!(lab.pulse(), Pulse::Working);
        assert_eq!(lab.task().state, TaskState::Working);
    }
}
