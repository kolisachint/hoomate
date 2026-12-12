//! A fake engine for demos and tests. A worker reads, asks to write two files, and finishes;
//! replies are answered with one line. A channel's coordinator hands every ask to a task, the
//! way the real one hands over real work. Steps are spaced by `pace` so a demo can be watched.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use hoomate_protocol::{Ask, AskKind, SessionRef};

use crate::{
    APPROVE, APPROVE_TASK, DECLINE, Engine, EngineError, EngineEvent, Role, TaskBrief,
    approval_options,
};

pub struct ScriptedEngine {
    events: Sender<EngineEvent>,
    pace: Duration,
    /// task id -> (open ask id, title).
    open: HashMap<String, (Option<String>, String)>,
    next: u64,
}

impl ScriptedEngine {
    pub fn new(events: Sender<EngineEvent>, pace: Duration) -> Self {
        ScriptedEngine {
            events,
            pace,
            open: HashMap::new(),
            next: 0,
        }
    }

    fn later(&self, steps: Vec<EngineEvent>) {
        let (tx, pace) = (self.events.clone(), self.pace);
        let run = move || {
            for e in steps {
                thread::sleep(pace);
                if tx.send(e).is_err() {
                    return;
                }
            }
        };
        if pace.is_zero() {
            run();
        } else {
            let _ = thread::Builder::new()
                .name("hoomate-scripted".into())
                .spawn(run);
        }
    }
}

impl ScriptedEngine {
    fn start(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        self.next += 1;
        let ask_id = format!("ask{}", self.next);
        let t = brief.task_id.clone();
        self.open
            .insert(t.clone(), (Some(ask_id.clone()), brief.title.clone()));
        self.later(vec![
            EngineEvent::Started {
                task_id: t.clone(),
                session: SessionRef {
                    id: format!("demo-{t}"),
                    cwd: brief.folder.clone(),
                    thread: format!("demo-{t}"),
                },
            },
            EngineEvent::Did {
                task_id: t.clone(),
                text: "Read the channel's notes".into(),
            },
            EngineEvent::Said {
                task_id: t.clone(),
                text: format!("I have a first draft for \"{}\".", brief.title),
            },
            EngineEvent::Asks {
                task_id: t,
                ask: Ask {
                    id: ask_id,
                    kind: AskKind::Approval,
                    question: "Change these files?".into(),
                    detail: format!("Write notes.md and plan.md in {}", brief.folder),
                    options: approval_options(),
                },
            },
        ]);
        Ok(())
    }

    fn reply(&mut self, task_id: &str, text: &str) -> Result<(), EngineError> {
        self.later(vec![
            EngineEvent::Said {
                task_id: task_id.into(),
                text: format!("Noted: {text}"),
            },
            EngineEvent::Finished {
                task_id: task_id.into(),
                result: Ok(()),
            },
        ]);
        Ok(())
    }

    /// The demo coordinator: one line, and the ask handed to a task.
    fn coordinate(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        let key = brief.task_id.clone();
        let mut steps = Vec::new();
        if !self.open.contains_key(&key) {
            self.open.insert(key.clone(), (None, brief.title.clone()));
            steps.push(EngineEvent::Started {
                task_id: key.clone(),
                session: SessionRef {
                    id: format!("demo-{key}"),
                    cwd: brief.folder.clone(),
                    thread: format!("demo-{key}"),
                },
            });
        }
        // The host puts its context block first; the person's words follow it.
        let asked = match brief.prompt.split_once("</context>") {
            Some((_, words)) => words.trim(),
            None => brief.prompt.trim(),
        };
        let title = asked.lines().next().unwrap_or("").trim();
        // "Also …" adds to the newest open task, when there is one.
        let newest = brief
            .prompt
            .lines()
            .find_map(|l| l.strip_prefix("- [")?.split_once(']'))
            .map(|(id, _)| id.to_string());
        let text = match newest {
            Some(id) if asked.to_lowercase().starts_with("also") => {
                format!("I'll add that to the task.\n<reply task=\"{id}\">{asked}</reply>")
            }
            _ => format!(
                "I'll hand this to a task.\n<task title=\"{}\">{asked}</task>",
                title.replace('"', "'")
            ),
        };
        steps.push(EngineEvent::Said {
            task_id: key.clone(),
            text,
        });
        steps.push(EngineEvent::Finished {
            task_id: key,
            result: Ok(()),
        });
        // The coordinator answers at once: the demo's pace is for the workers.
        for e in steps {
            let _ = self.events.send(e);
        }
        Ok(())
    }
}

impl Engine for ScriptedEngine {
    fn send(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        match brief.role {
            Role::Coordinator => self.coordinate(brief),
            Role::Worker if self.open.contains_key(&brief.task_id) => {
                self.reply(&brief.task_id, &brief.prompt)
            }
            Role::Worker => self.start(brief),
        }
    }

    fn forget(&mut self, task_id: &str) {
        self.open.remove(task_id);
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError> {
        let Some((open, _)) = self.open.get_mut(task_id) else {
            return Err(EngineError("this task has no worker".into()));
        };
        if open.as_deref() != Some(ask_id) {
            return Err(EngineError("that question was already settled".into()));
        }
        *open = None;
        let t = task_id.to_string();
        let steps = match option_id {
            APPROVE | APPROVE_TASK => vec![
                EngineEvent::Did {
                    task_id: t.clone(),
                    text: "Changed 2 files: notes.md, plan.md".into(),
                },
                EngineEvent::Said {
                    task_id: t.clone(),
                    text: "Done. The plan is in plan.md.".into(),
                },
                EngineEvent::Finished {
                    task_id: t,
                    result: Ok(()),
                },
            ],
            DECLINE => vec![EngineEvent::Finished {
                task_id: t,
                result: Err("you declined the change".into()),
            }],
            other => return Err(EngineError(format!("unknown answer {other}"))),
        };
        self.later(steps);
        Ok(())
    }

    fn stop(&mut self, task_id: &str) -> Result<(), EngineError> {
        if self.open.remove(task_id).is_some() {
            let _ = self.events.send(EngineEvent::Finished {
                task_id: task_id.into(),
                result: Err("stopped".into()),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn walks_the_script() {
        let (tx, rx) = mpsc::channel();
        let mut e = ScriptedEngine::new(tx, Duration::ZERO);
        e.send(TaskBrief {
            task_id: "t".into(),
            title: "Plan".into(),
            folder: "/w".into(),
            prompt: "plan it".into(),
            ..Default::default()
        })
        .unwrap();
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got.len(), 4);
        let EngineEvent::Asks { ask, .. } = &got[3] else {
            panic!()
        };
        e.answer("t", &ask.id, APPROVE).unwrap();
        assert!(matches!(
            rx.try_iter().last(),
            Some(EngineEvent::Finished { result: Ok(()), .. })
        ));
        assert!(e.answer("t", &ask.id, APPROVE).is_err());
    }

    #[test]
    fn the_coordinator_hands_the_ask_to_a_task() {
        let (tx, rx) = mpsc::channel();
        let mut e = ScriptedEngine::new(tx, Duration::from_secs(60));
        e.send(TaskBrief {
            task_id: "channel:c1".into(),
            title: "Home".into(),
            folder: "/w".into(),
            prompt: "<context>\nNo tasks yet.\n</context>\n\nPlan the trip".into(),
            role: Role::Coordinator,
            resume: None,
        })
        .unwrap();
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got.len(), 3, "{got:?}");
        let EngineEvent::Said { text, .. } = &got[1] else {
            panic!()
        };
        assert!(
            text.ends_with("<task title=\"Plan the trip\">Plan the trip</task>"),
            "{text}"
        );

        // "Also …" with an open task in the context adds to that task.
        e.send(TaskBrief {
            prompt: "<context>\nOpen tasks in this channel, newest first:\n- [t7] Plan the trip (Working)\n</context>\n\nAlso book a car".into(),
            task_id: "channel:c1".into(),
            title: "Home".into(),
            folder: "/w".into(),
            role: Role::Coordinator,
            resume: None,
        })
        .unwrap();
        let said = rx.try_iter().find_map(|e| match e {
            EngineEvent::Said { text, .. } => Some(text),
            _ => None,
        });
        assert!(
            said.as_deref()
                .is_some_and(|t| t.ends_with("<reply task=\"t7\">Also book a car</reply>")),
            "{said:?}"
        );
    }
}
