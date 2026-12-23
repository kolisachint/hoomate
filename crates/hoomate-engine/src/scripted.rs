//! A fake engine for demos and tests. A worker reads, asks to write two files, and finishes;
//! replies are answered with one line. A channel's agent hands every ask to a task with the
//! `task_start` tool, the way the real one hands over real work. A chat's agent answers, writes a
//! file when asked to write something, and offers a channel for real work. Steps are spaced by `pace` so a demo can be watched.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use hoomate_protocol::{Ask, AskKind, AskOption, Document, OptionStyle, SessionRef, Step};
use serde_json::json;

use crate::{ANSWER_ONLY, ASK_FIRST};
use crate::{
    APPROVE, APPROVE_TASK, DECLINE, Engine, EngineError, EngineEvent, Role, TaskBrief,
    approval_options, tools,
};

pub struct ScriptedEngine {
    events: Sender<EngineEvent>,
    pace: Duration,
    /// task id -> (open ask id, title).
    open: HashMap<String, (Option<String>, String)>,
    next: u64,
    /// tool call id -> (channel key, what the agent says once it is answered).
    calls: HashMap<String, (String, String)>,
    /// task id -> its folder.
    folders: HashMap<String, String>,
    /// The channel agent's open "Start a task?" question: (channel key, ask id, the words).
    pending_ask: Option<(String, String, String)>,
}

impl ScriptedEngine {
    pub fn new(events: Sender<EngineEvent>, pace: Duration) -> Self {
        ScriptedEngine {
            events,
            pace,
            open: HashMap::new(),
            next: 0,
            calls: HashMap::new(),
            folders: HashMap::new(),
            pending_ask: None,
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
        self.folders.insert(t.clone(), brief.folder.clone());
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
            EngineEvent::Plan {
                task_id: t.clone(),
                turn: String::new(),
                replay: false,
                steps: vec![
                    Step {
                        text: "Read the channel's notes".into(),
                        done: true,
                    },
                    Step {
                        text: "Write a first draft".into(),
                        done: true,
                    },
                    Step {
                        text: "Save the plan and notes".into(),
                        done: false,
                    },
                ],
            },
            EngineEvent::Said {
                task_id: t.clone(),
                // A block of code, as real agents write, so Show › Final answer has one to hide.
                text: format!(
                    "I have a first draft for \"{}\".\n\n```markdown\n# Plan\n- First steps\n```",
                    brief.title
                ),
            },
            EngineEvent::Asks {
                task_id: t,
                ask: Ask {
                    id: ask_id,
                    kind: AskKind::Approval,
                    question: "Save the plan and notes: OK to change these files?".into(),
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

    /// The demo channel agent: hands the ask to a task with `task_start` (or `task_message` for
    /// "Also …" with an open task), and says one line once the host answers the call. When the
    /// host's context says to ask first, it asks "Start a task" or "Just answer".
    fn coordinate(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        let key = brief.task_id.clone();
        if !self.open.contains_key(&key) {
            self.open.insert(key.clone(), (None, brief.title.clone()));
            let _ = self.events.send(EngineEvent::Started {
                task_id: key.clone(),
                session: SessionRef {
                    id: format!("demo-{key}"),
                    cwd: brief.folder.clone(),
                    thread: format!("demo-{key}"),
                },
            });
        }
        // The host puts its context block first; the person's words follow it.
        let (context, asked) = match brief.prompt.split_once("</context>") {
            Some((c, words)) => (c, words.trim()),
            None => ("", brief.prompt.trim()),
        };
        // Words about an artefact come with the file they are about, and what to do with it.
        let asked = match asked.strip_prefix("About the file ") {
            Some(rest) => rest
                .split_once(": ")
                .map_or(rest, |(_, words)| words)
                .split("\n\nWhen this asks for a change")
                .next()
                .unwrap_or(rest),
            None => asked,
        };
        let asked = asked.to_string();
        if context.contains(ANSWER_ONLY) {
            return self.say(&key, format!("Here's a short answer about \"{asked}\"."));
        }
        if context.contains(ASK_FIRST) {
            self.next += 1;
            let ask_id = format!("ask{}", self.next);
            self.pending_ask = Some((key.clone(), ask_id.clone(), asked));
            let _ = self.events.send(EngineEvent::Asks {
                task_id: key,
                ask: Ask {
                    id: ask_id,
                    kind: AskKind::Input,
                    question: "Start a task for this?".into(),
                    detail: String::new(),
                    options: vec![
                        AskOption {
                            id: "o0".into(),
                            label: "Start a task".into(),
                            style: OptionStyle::Primary,
                        },
                        AskOption {
                            id: "o1".into(),
                            label: "Just answer".into(),
                            style: OptionStyle::Default,
                        },
                    ],
                },
            });
            return Ok(());
        }
        // "Also …" adds to the newest open task, when there is one.
        let newest = context
            .lines()
            .find_map(|l| l.strip_prefix("- [")?.split_once(']'))
            .map(|(id, _)| id.to_string());
        match newest {
            Some(id) if asked.to_lowercase().starts_with("also") => self.call(
                &key,
                tools::TASK_MESSAGE,
                json!({"task_id": id, "text": asked}),
                "I've passed that on to the task.",
            ),
            _ => self.start_task(&key, &asked),
        }
    }

    /// The demo chat agent.
    fn chat(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        let key = brief.task_id.clone();
        if !self.open.contains_key(&key) {
            self.open.insert(key.clone(), (None, String::new()));
            let _ = self.events.send(EngineEvent::Started {
                task_id: key.clone(),
                session: SessionRef {
                    id: format!("demo-{key}"),
                    cwd: brief.folder.clone(),
                    thread: format!("demo-{key}"),
                },
            });
        }
        let remembers = brief.prompt.contains("</context>");
        let asked = match brief.prompt.split_once("</context>") {
            Some((_, words)) => words.trim(),
            None => brief.prompt.trim(),
        };
        let first = asked.split_whitespace().next().unwrap_or("").to_lowercase();
        let last = self.open.get(&key).map(|o| o.1.clone()).unwrap_or_default();
        match first.as_str() {
            "fix" | "build" | "run" | "install" | "send" | "book" | "deploy" | "buy" => self.call(
                &key,
                tools::OFFER_CHANNEL,
                json!({"work": asked}),
                "I've offered a channel.",
            ),
            "write" | "make" | "draft" | "list" | "compare" | "plan" => {
                let words: Vec<String> = asked
                    .split_whitespace()
                    .skip(1)
                    .map(|w| {
                        w.chars()
                            .filter(|c| c.is_alphanumeric())
                            .collect::<String>()
                    })
                    .filter(|w| {
                        !matches!(w.to_lowercase().as_str(), "" | "a" | "an" | "the" | "me")
                    })
                    .take(4)
                    .collect();
                let name = format!("{}.md", words.join("-").to_lowercase());
                let text = format!("# {}\n\n{}", words.join(" "), demo_note(asked));
                self.write(&key, &brief.folder, &name, &text, "Here it is.")
            }
            "add" | "change" | "shorten" | "update" | "remove" if !last.is_empty() => {
                let path = std::path::Path::new(&brief.folder).join(&last);
                let old = std::fs::read_to_string(&path).unwrap_or_default();
                let text = format!("{}\n\n## Changed\n\n- {asked}\n", old.trim_end());
                self.write(&key, &brief.folder, &last, &text, "Changed as you asked.")
            }
            _ if remembers => self.say(
                &key,
                format!("Here's a short answer about \"{asked}\", with what you kept in mind."),
            ),
            _ => self.say(&key, format!("Here's a short answer about \"{asked}\".")),
        }
    }

    fn write(
        &mut self,
        key: &str,
        folder: &str,
        name: &str,
        text: &str,
        say: &str,
    ) -> Result<(), EngineError> {
        let _ = std::fs::write(std::path::Path::new(folder).join(name), text);
        self.open.insert(key.to_string(), (None, name.to_string()));
        let _ = self.events.send(EngineEvent::Wrote {
            task_id: key.to_string(),
            files: vec![Document {
                path: format!("{folder}/{name}"),
                kind: "markdown".into(),
                title: name.to_string(),
            }],
            chosen: false,
        });
        self.say(key, say.to_string())
    }

    fn start_task(&mut self, key: &str, asked: &str) -> Result<(), EngineError> {
        let title = asked.lines().next().unwrap_or("").trim().to_string();
        self.call(
            key,
            tools::TASK_START,
            json!({"title": title, "brief": asked}),
            "On it. Running this as a task.",
        )
    }

    fn call(
        &mut self,
        key: &str,
        tool: &str,
        arguments: serde_json::Value,
        then: &str,
    ) -> Result<(), EngineError> {
        self.next += 1;
        let call_id = format!("call{}", self.next);
        self.calls
            .insert(call_id.clone(), (key.to_string(), then.to_string()));
        let _ = self.events.send(EngineEvent::ToolCall {
            task_id: key.to_string(),
            call_id,
            tool: tool.into(),
            arguments,
        });
        Ok(())
    }

    /// One line from the channel agent, and its turn ends. It answers at once: the demo's pace
    /// is for the workers.
    fn say(&mut self, key: &str, text: String) -> Result<(), EngineError> {
        let _ = self.events.send(EngineEvent::Said {
            task_id: key.into(),
            text,
        });
        let _ = self.events.send(EngineEvent::Finished {
            task_id: key.into(),
            result: Ok(()),
        });
        Ok(())
    }
}

impl Engine for ScriptedEngine {
    fn send(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        match brief.role {
            Role::Coordinator => self.coordinate(brief),
            Role::Chat => self.chat(brief),
            Role::Worker if self.open.contains_key(&brief.task_id) => {
                self.reply(&brief.task_id, &brief.prompt)
            }
            Role::Worker => self.start(brief),
        }
    }

    fn forget(&mut self, task_id: &str) {
        self.open.remove(task_id);
    }

    fn answer_text(&mut self, task_id: &str, ask_id: &str, text: &str) -> Result<(), EngineError> {
        match self.pending_ask.take() {
            Some((key, id, _)) if key == task_id && id == ask_id => {
                self.say(&key, format!("Noted: {text}"))
            }
            other => {
                self.pending_ask = other;
                Err(EngineError("that question was already settled".into()))
            }
        }
    }

    fn tool_result(
        &mut self,
        task_id: &str,
        call_id: &str,
        _text: &str,
        success: bool,
    ) -> Result<(), EngineError> {
        let (key, then) = self
            .calls
            .remove(call_id)
            .filter(|(k, _)| k == task_id)
            .ok_or_else(|| EngineError("that tool call was already answered".into()))?;
        let line = if success {
            then
        } else {
            "That didn't work.".to_string()
        };
        self.say(&key, line)
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError> {
        if let Some((key, id, words)) = self.pending_ask.take() {
            if key == task_id && id == ask_id {
                return match option_id {
                    "o0" => self.start_task(&key, &words),
                    _ => self.say(&key, format!("Here's a short answer about \"{words}\".")),
                };
            }
            self.pending_ask = Some((key, id, words));
        }
        let Some((open, _)) = self.open.get_mut(task_id) else {
            return Err(EngineError("this task has no worker".into()));
        };
        if open.as_deref() != Some(ask_id) {
            return Err(EngineError("that question was already settled".into()));
        }
        *open = None;
        let t = task_id.to_string();
        let folder = self.folders.get(task_id).cloned().unwrap_or_default();
        if matches!(option_id, APPROVE | APPROVE_TASK) && !folder.is_empty() {
            // The demo writes what it says it wrote, so the result opens in the viewer.
            let folder = std::path::Path::new(&folder);
            let _ = std::fs::write(folder.join("plan.md"), demo_plan(task_id));
            let _ = std::fs::write(
                folder.join("notes.md"),
                "# Notes\n\nWritten by the demo worker.\n",
            );
        }
        let steps = match option_id {
            APPROVE | APPROVE_TASK => vec![
                EngineEvent::Did {
                    task_id: t.clone(),
                    text: "Changed 2 files: notes.md, plan.md".into(),
                },
                EngineEvent::Plan {
                    task_id: t.clone(),
                    turn: String::new(),
                    replay: false,
                    steps: vec![
                        Step {
                            text: "Read the channel's notes".into(),
                            done: true,
                        },
                        Step {
                            text: "Write a first draft".into(),
                            done: true,
                        },
                        Step {
                            text: "Save the plan and notes".into(),
                            done: true,
                        },
                    ],
                },
                EngineEvent::Wrote {
                    task_id: t.clone(),
                    files: vec![Document {
                        path: format!("{folder}/plan.md"),
                        kind: "markdown".into(),
                        title: "Plan".into(),
                    }],
                    chosen: true,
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

fn demo_note(asked: &str) -> String {
    format!(
        "You asked: *{asked}*\n\n## In short\n\nA first version from the demo agent.\n\n\
         - One point\n- Another point\n"
    )
}

/// The plan the demo writes: headings for the outline, a list, a table and a task list.
fn demo_plan(task_id: &str) -> String {
    format!(
        "# Plan\n\nA first draft from the demo worker (task {task_id}).\n\n\
         ## Steps\n\n1. Read the channel's notes.\n2. **Draft** the plan.\n3. Ask before changing files.\n\n\
         ## Options\n\n| Option | Cost | Time |\n|---|---|---|\n| Small | Low | A day |\n| Full | Higher | A week |\n\n\
         ## Next\n\n- [x] Draft\n- [ ] Review\n"
    )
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
        assert_eq!(got.len(), 5);
        let EngineEvent::Asks { ask, .. } = &got[4] else {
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
    fn the_channel_agent_hands_the_ask_to_a_task() {
        let (tx, rx) = mpsc::channel();
        let mut e = ScriptedEngine::new(tx, Duration::from_secs(60));
        let brief = |prompt: &str| TaskBrief {
            task_id: "channel:c1".into(),
            title: "Home".into(),
            folder: "/w".into(),
            prompt: prompt.into(),
            role: Role::Coordinator,
            resume: None,
            ..Default::default()
        };
        e.send(brief(
            "<context>\nNo tasks yet.\n</context>\n\nPlan the trip",
        ))
        .unwrap();
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got.len(), 2, "{got:?}");
        let EngineEvent::ToolCall {
            call_id,
            tool,
            arguments,
            ..
        } = &got[1]
        else {
            panic!("{got:?}")
        };
        assert_eq!(tool, tools::TASK_START);
        assert_eq!(arguments["title"], "Plan the trip");
        // The turn waits for the host's answer.
        e.tool_result("channel:c1", call_id, "Started task t1", true)
            .unwrap();
        let got: Vec<_> = rx.try_iter().collect();
        assert!(
            matches!(&got[1], EngineEvent::Finished { result: Ok(()), .. }),
            "{got:?}"
        );
        assert!(e.tool_result("channel:c1", call_id, "", true).is_err());

        // "Also …" with an open task in the context adds to that task.
        e.send(brief("<context>\nOpen tasks in this channel, newest first:\n- [t7] Plan the trip (Working)\n</context>\n\nAlso book a car")).unwrap();
        let call = rx.try_iter().find_map(|e| match e {
            EngineEvent::ToolCall {
                tool, arguments, ..
            } => Some((tool, arguments)),
            _ => None,
        });
        let (tool, args) = call.unwrap();
        assert_eq!(tool, tools::TASK_MESSAGE);
        assert_eq!(args["task_id"], "t7");

        // Asked to ask first, it offers the two choices.
        e.send(brief(&format!(
            "<context>\n{ASK_FIRST}.\n</context>\n\nTidy the notes"
        )))
        .unwrap();
        let ask = rx.try_iter().find_map(|e| match e {
            EngineEvent::Asks { ask, .. } => Some(ask),
            _ => None,
        });
        let ask = ask.unwrap();
        assert_eq!(ask.options[1].label, "Just answer");
        e.answer("channel:c1", &ask.id, "o1").unwrap();
        assert!(matches!(
            rx.try_iter().last(),
            Some(EngineEvent::Finished { .. })
        ));
    }
}
