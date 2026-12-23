//! An end-to-end check of a running `hoomate host` driving the real hoocode.
//!
//! `scripts/e2e/run.sh` starts the host (with hoocode on a scripted mock model, or a real one),
//! then runs this with the pairing line:
//!
//! ```text
//! cargo run -p hoomate-client --example e2e -- --pair 'hoomate://127.0.0.1:7466?token=…' [--live]
//! ```
//!
//! It goes through the app's surface as a person would: groups and channels made, edited and
//! moved; an ask in a channel that the channel agent turns into a task; the task's plan, its
//! approval and its result; a rename, a reply from the channel, close, reopen, restart and stop;
//! archive and restore. It prints one PASS or FAIL line per step, then the channel's feed and the
//! task's checklist as the person would read them, and exits non-zero when a step failed.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hoomate_client::{Client, Event, Pairing, Status};
use hoomate_core::Workspace;
use hoomate_core::board;
use hoomate_core::feed::{self, LineKind};
use hoomate_core::when::Zone;
use hoomate_protocol::{
    AskKind, AskMode, AskWhen, Author, Channel, ClientMessage, ContextKind, Group, Place, Rule,
    Task, TaskState,
};

const PROMPT: &str = "Write a short packing list for a weekend trip to the hills into packing.md";
const REPLY: &str = "Add sunscreen too, please.";

/// What the listener heard besides changes.
#[derive(Default)]
struct Heard {
    refused: Vec<String>,
    documents: Vec<(String, Result<String, String>)>,
}

struct Run {
    client: Client,
    heard: Arc<Mutex<Heard>>,
    /// How long one wait may take: short with the mock model, long with a real one.
    patience: Duration,
    live: bool,
    lines: Vec<(bool, String, String)>,
}

type Step<T> = Result<T, String>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Run {
    fn send(&self, m: ClientMessage) -> Step<()> {
        self.client.send(&m).map_err(|e| e.to_string())
    }

    /// Polls the workspace until `f` gives a value, or `patience` runs out.
    fn wait<T>(&self, what: &str, mut f: impl FnMut(&Workspace) -> Option<T>) -> Step<T> {
        self.wait_for(self.patience, what, &mut f)
    }

    fn wait_for<T>(
        &self,
        patience: Duration,
        what: &str,
        f: &mut impl FnMut(&Workspace) -> Option<T>,
    ) -> Step<T> {
        let start = Instant::now();
        loop {
            if let Some(v) = self.client.with_workspace(&mut *f) {
                return Ok(v);
            }
            if let Some(r) = lock(&self.heard).refused.pop() {
                return Err(format!("the host refused while waiting for {what}: {r}"));
            }
            if start.elapsed() > patience {
                return Err(format!("timed out after {patience:?} waiting for {what}"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn record<T>(
        &mut self,
        name: &str,
        r: Step<T>,
        detail: impl FnOnce(&T) -> String,
    ) -> Option<T> {
        match r {
            Ok(v) => {
                let d = detail(&v);
                println!(
                    "PASS  {name}{}",
                    if d.is_empty() {
                        String::new()
                    } else {
                        format!(" — {d}")
                    }
                );
                self.lines.push((true, name.into(), d));
                Some(v)
            }
            Err(e) => {
                println!("FAIL  {name} — {e}");
                self.lines.push((false, name.into(), e));
                None
            }
        }
    }

    fn group_named(&self, name: &str) -> Step<Group> {
        self.wait(&format!("group {name}"), |ws| {
            ws.groups.iter().find(|g| g.name == name).cloned()
        })
    }

    fn channel(&self, id: &str) -> Option<Channel> {
        self.client.with_workspace(|ws| ws.channel(id).cloned())
    }

    fn task(&self, id: &str) -> Option<Task> {
        self.client.with_workspace(|ws| ws.task(id).cloned())
    }

    /// Answers whatever the task asks until it is Done: an approval with Approve (Approve for
    /// this task after the first), a question with its first option. Returns the approvals and
    /// questions answered, as (question, detail).
    fn drive_to_done(&self, task_id: &str) -> Step<Vec<(AskKind, String, String)>> {
        let mut answered = Vec::new();
        let start = Instant::now();
        loop {
            let t = self.task(task_id).ok_or("the task is gone")?;
            match t.state {
                TaskState::Done => return Ok(answered),
                TaskState::Stopped => {
                    return Err(format!(
                        "the task stopped: {}",
                        t.failure.as_deref().unwrap_or("no reason given")
                    ));
                }
                TaskState::NeedsYou => {
                    if let Some(ask) = &t.ask {
                        // The person sees it in the channel, with the ask's buttons.
                        let posted = self.client.with_workspace(|ws| {
                            feed::lines(ws, &t.channel_id, now(), &Zone::utc())
                                .iter()
                                .any(|l| match &l.kind {
                                    LineKind::Task { card } => {
                                        card.task_id == task_id
                                            && card.turn.as_ref().is_some_and(|x| {
                                                x.ask_id.as_deref() == Some(ask.id.as_str())
                                            })
                                    }
                                    _ => false,
                                })
                        });
                        if !posted {
                            return Err(format!(
                                "the ask \"{}\" has no live item in the channel",
                                ask.question
                            ));
                        }
                        let option = match ask.kind {
                            AskKind::Approval if answered.is_empty() => "approve",
                            AskKind::Approval => "approve_task",
                            _ => ask.options.first().map(|o| o.id.as_str()).unwrap_or(""),
                        };
                        if option.is_empty() {
                            self.send(ClientMessage::Reply {
                                task_id: task_id.into(),
                                text: "Use your best judgement.".into(),
                                attachments: Vec::new(),
                            })?;
                        } else {
                            self.send(ClientMessage::Answer {
                                task_id: task_id.into(),
                                ask_id: ask.id.clone(),
                                option_id: option.into(),
                            })?;
                        }
                        answered.push((ask.kind, ask.question.clone(), ask.detail.clone()));
                        let id = ask.id.clone();
                        self.wait("the answer to settle", |ws| {
                            let t = ws.task(task_id)?;
                            (t.ask.as_ref().map(|a| &a.id) != Some(&id)).then_some(())
                        })?;
                    }
                }
                TaskState::Working => {}
            }
            if start.elapsed() > self.patience * 3 {
                return Err("timed out waiting for Done".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Text that must never reach the person outside a task's activity: session ids and the line
/// that opens a session in the hoocode TUI.
fn leaks(text: &str, secrets: &[String]) -> Option<String> {
    if text.contains("hoocode --session") {
        return Some("a `hoocode --session` command".into());
    }
    secrets
        .iter()
        .find(|s| s.len() >= 6 && text.contains(s.as_str()))
        .map(|s| format!("session id {s}"))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

fn turn_text(out: &mut String, t: &board::Turn) {
    let labels: Vec<&str> = if t.stopped {
        vec!["Resume", "Start again"]
    } else {
        t.choices.iter().map(|c| c.label.as_str()).collect()
    };
    out.push_str(&format!(
        "       {}\n       [{}]\n",
        t.question,
        labels.join("] [")
    ));
}

/// Lines as the person reads them.
fn lines_text(lines: &[feed::Line]) -> String {
    let mut out = String::new();
    for l in lines {
        match &l.kind {
            LineKind::Time { text } => out.push_str(&format!("  ---- {text}\n")),
            LineKind::You { text, to, .. } => {
                if !to.is_empty() {
                    out.push_str(&format!("  {to}\n"));
                }
                out.push_str(&format!("  You: {text}\n"));
            }
            LineKind::Say {
                text,
                artefacts,
                turn,
                ..
            } => {
                out.push_str(&format!("  Agent: {text}\n"));
                for a in artefacts {
                    out.push_str(&format!("       [{}] {}\n", a.tag, a.name));
                }
                if let Some(t) = turn {
                    turn_text(&mut out, t);
                }
            }
            LineKind::Thinking => out.push_str("  …\n"),
            LineKind::Task { card } => {
                out.push_str(&format!(
                    "  {} {} {}\n       {}\n",
                    board::mark_emoji(card.mark),
                    card.title,
                    card.progress.short(),
                    card.line
                ));
                for a in &card.artefacts {
                    out.push_str(&format!("       [{}] {}\n", a.tag, a.name));
                }
                if let Some(t) = &card.turn {
                    turn_text(&mut out, t);
                }
            }
            LineKind::Schedule { title, detail, .. } => {
                out.push_str(&format!("  Schedule: {title} ({detail})\n"));
            }
            LineKind::Offer {
                text, channel_name, ..
            } => out.push_str(&format!("  {text} [Do it in {channel_name}]\n")),
            LineKind::Fresh { text, .. } | LineKind::Quiet { text, .. } => {
                out.push_str(&format!("  -- {text}\n"));
            }
        }
    }
    out
}

fn feed_text(ws: &Workspace, channel_id: &str) -> String {
    lines_text(&feed::lines(ws, channel_id, now(), &Zone::utc()))
}

/// The task's page as the task view draws it.
fn thread_text(ws: &Workspace, task_id: &str) -> String {
    let Some(p) = feed::task_page(ws, task_id, now(), &Zone::utc()) else {
        return String::new();
    };
    let mut out = format!("  {} in {}: {}\n  {}\n", p.title, p.channel, p.word, p.line);
    for d in &p.decisions {
        out.push_str(&format!("  {}: {}\n", d.answer, d.question));
    }
    out + &lines_text(&p.messages)
}

fn checklist_text(t: &Task) -> String {
    if t.steps.is_empty() {
        return "  (no checklist shown)\n".into();
    }
    let mut out = format!("  {}\n", board::Progress::of(t).short());
    for s in feed::checklist(t) {
        out.push_str(&format!("  {} {}\n", s.mark.glyph(), s.text));
    }
    out
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pair = std::env::var("HOOMATE_PAIR").unwrap_or_default();
    let mut live = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--pair" => pair = it.next().cloned().unwrap_or_default(),
            "--live" => live = true,
            "--mock" => live = false,
            other => {
                eprintln!("e2e: unknown argument {other}");
                return std::process::ExitCode::from(2);
            }
        }
    }
    let pairing = match Pairing::parse(&pair) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("e2e: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    let heard = Arc::new(Mutex::new(Heard::default()));
    let h = heard.clone();
    let client = Client::start(
        pairing,
        "hoomate-e2e",
        Box::new(move |e| match e {
            Event::Refused(r) => lock(&h).refused.push(r),
            Event::Document { path, text, .. } => lock(&h).documents.push((path, Ok(text))),
            Event::DocumentRefused { path, reason, .. } => {
                lock(&h).documents.push((path, Err(reason)))
            }
            _ => {}
        }),
    );
    let mut run = Run {
        client,
        heard,
        patience: if live {
            Duration::from_secs(300)
        } else {
            Duration::from_secs(45)
        },
        live,
        lines: Vec::new(),
    };
    println!(
        "hoomate e2e ({} model)\n",
        if live { "live" } else { "mock" }
    );
    scenario(&mut run);
    let failed = run.lines.iter().filter(|(ok, ..)| !ok).count();
    println!(
        "\n{} steps, {} passed, {failed} failed.",
        run.lines.len(),
        run.lines.len() - failed
    );
    run.client.stop();
    if failed == 0 {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

fn scenario(run: &mut Run) {
    // ---- connect --------------------------------------------------------------------------
    let start = Instant::now();
    let connected = loop {
        match run.client.status() {
            Status::Connected { host } if run.client.workspace().workstation.is_some() => {
                break Ok(host);
            }
            Status::Refused { reason } => break Err(reason),
            _ if start.elapsed() > Duration::from_secs(15) => {
                break Err("the host did not answer".to_string());
            }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    if run
        .record("connect with the pairing line", connected, |h| {
            format!("host {h}")
        })
        .is_none()
    {
        return;
    }

    // ---- Settings: ask once per task, so the worker's first step asks -----------------------
    let mut settings = run.client.workspace().settings;
    settings.approvals.ask = AskWhen::Once;
    let want = settings.clone();
    let r = run
        .send(ClientMessage::SetSettings { settings })
        .and_then(|()| run.wait("the settings", |ws| (ws.settings == want).then_some(())));
    run.record("set approvals to ask once per task", r, |_| String::new());

    // ---- groups and channels ----------------------------------------------------------------
    let r = run
        .send(ClientMessage::AddGroup {
            name: "E2E Trips".into(),
            emoji: "🏔️".into(),
        })
        .and_then(|()| run.group_named("E2E Trips"));
    let Some(g1) = run.record("create a group", r, |g| format!("{} {}", g.emoji, g.name)) else {
        return;
    };

    let r = run
        .send(ClientMessage::AddChannel {
            group: String::new(),
            name: "Weekend plans".into(),
            folder: None,
            emoji: "🎒".into(),
            description: "Trips and what to pack".into(),
            group_emoji: String::new(),
            group_id: Some(g1.id.clone()),
        })
        .and_then(|()| {
            run.wait("the channel", |ws| {
                ws.channels
                    .iter()
                    .find(|c| c.name == "Weekend plans" && c.group_id == g1.id)
                    .cloned()
            })
        })
        .and_then(|c| {
            if c.description == "Trips and what to pack" && c.emoji == "🎒" {
                Ok(c)
            } else {
                Err(format!("description or emoji not kept: {c:?}"))
            }
        });
    let Some(ch) = run.record("create a channel with a description", r, |c| {
        format!("{} {} — {} ({})", c.emoji, c.name, c.description, c.folder)
    }) else {
        return;
    };

    let edit = Channel {
        name: "Hill trip".into(),
        emoji: "⛰️".into(),
        description: "Packing for a weekend in the hills".into(),
        ..ch.clone()
    };
    let r = run
        .send(ClientMessage::EditChannel {
            channel: Box::new(edit),
        })
        .and_then(|()| {
            run.wait("the edited channel", |ws| {
                ws.channel(&ch.id)
                    .filter(|c| {
                        c.name == "Hill trip"
                            && c.emoji == "⛰️"
                            && c.description == "Packing for a weekend in the hills"
                    })
                    .cloned()
            })
        });
    let ch = run
        .record("edit the channel (name, emoji, description)", r, |c| {
            format!("{} {} — {}", c.emoji, c.name, c.description)
        })
        .unwrap_or(ch);

    let r = run
        .send(ClientMessage::EditGroup {
            group: Group {
                name: "E2E Travel".into(),
                emoji: "🧭".into(),
                ..g1.clone()
            },
        })
        .and_then(|()| {
            run.wait("the edited group", |ws| {
                ws.group(&g1.id)
                    .filter(|g| g.name == "E2E Travel" && g.emoji == "🧭")
                    .cloned()
            })
        });
    run.record("edit the group (name, emoji)", r, |g| {
        format!("{} {}", g.emoji, g.name)
    });

    let r = run
        .send(ClientMessage::AddChannel {
            group: String::new(),
            name: "Scratch".into(),
            folder: None,
            emoji: String::new(),
            description: "A second channel to move".into(),
            group_emoji: String::new(),
            group_id: Some(g1.id.clone()),
        })
        .and_then(|()| {
            run.wait("the second channel", |ws| {
                ws.channels
                    .iter()
                    .find(|c| c.name == "Scratch" && c.group_id == g1.id)
                    .cloned()
            })
        })
        .and_then(|c2| {
            run.send(ClientMessage::AddGroup {
                name: "E2E Other".into(),
                emoji: String::new(),
            })?;
            let g2 = run.group_named("E2E Other")?;
            run.send(ClientMessage::MoveChannel {
                channel_id: c2.id.clone(),
                group_id: g2.id.clone(),
                to_index: 0,
            })?;
            run.wait("the moved channel", |ws| {
                ws.channel(&c2.id).filter(|c| c.group_id == g2.id).cloned()
            })
            .map(|c| (c, g2))
        });
    let moved = run.record(
        "create a second channel and move it to another group",
        r,
        |(c, g)| format!("{} is now in {}", c.name, g.name),
    );

    // ---- the ask that becomes a task --------------------------------------------------------
    let r = run
        .send(ClientMessage::Ask {
            channel_id: ch.id.clone(),
            text: PROMPT.into(),
            task_id: None,
            mode: AskMode::Auto,
            attachments: Vec::new(),
        })
        .and_then(|()| {
            run.wait("the channel agent to start a task", |ws| {
                ws.tasks_in(&ch.id).next().cloned()
            })
        });
    let Some(task) = run.record(
        "ask in the channel; the channel agent starts a task",
        r,
        |t| format!("{} ({:?})", t.title, t.started_by),
    ) else {
        // Show what the channel agent said and did instead, so a failure can be read.
        run.client.with_workspace(|ws| {
            println!("--- the channel's messages ---");
            for m in ws.messages(&Place::Channel(ch.id.clone())) {
                let text: String = m.text.chars().take(400).collect();
                println!(
                    "{:?}{}: {}",
                    m.author,
                    if m.step { " (step)" } else { "" },
                    text.replace('\n', " / ")
                );
            }
        });
        return;
    };
    let tid = task.id.clone();

    // The plan comes first; a task that asks or ends without one has none.
    let r = run
        .wait("the task's plan or its first stop", |ws| {
            ws.task(&tid)
                .filter(|t| !t.steps.is_empty() || t.state != TaskState::Working)
                .cloned()
        })
        .and_then(|t| {
            if t.steps.is_empty() {
                Err(format!("no plan before the task was {:?}", t.state))
            } else {
                Ok(t)
            }
        });
    let plan = run.record("the task shows its plan", r, |t| {
        t.steps
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" / ")
    });

    let r = run.drive_to_done(&tid);
    let answered = run.record("answer the approval; the task reaches Done", r, |a| {
        a.iter()
            .map(|(k, q, d)| format!("{k:?}: {q} [{}]", d.replace('\n', " ")))
            .collect::<Vec<_>>()
            .join("; ")
    });
    // The checklist as it stood at Done; the restart below clears it.
    let done_checklist = run.task(&tid).map(|t| checklist_text(&t));
    if let Some(a) = &answered {
        let approvals = a.iter().filter(|(k, ..)| *k == AskKind::Approval).count();
        let r = if approvals > 0 {
            Ok(approvals)
        } else {
            Err("no approval was asked".to_string())
        };
        run.record("an approval was asked", r, |n| format!("{n} answered"));
        // The question is plain words; the command or files stay under Show details.
        let code: Vec<&str> = a
            .iter()
            .filter(|(k, ..)| *k == AskKind::Approval)
            .map(|(_, q, _)| q.as_str())
            .filter(|q| {
                q.contains('/') || q.contains('$') || q.contains('`') || q.starts_with("Allow")
            })
            .collect();
        let r = if code.is_empty() {
            Ok(())
        } else {
            Err(format!("code in the question: {}", code.join("; ")))
        };
        run.record("the approval question is plain words", r, |_| String::new());
    }

    // The checklist is the plan in plain words: no command text in it.
    if let (Some(_), Some(t)) = (&plan, run.task(&tid)) {
        let commands: Vec<String> = answered
            .iter()
            .flatten()
            .flat_map(|(_, _, d)| {
                d.lines()
                    .filter_map(|l| l.strip_prefix("$ "))
                    .map(str::to_string)
            })
            .collect();
        let bad: Vec<&str> = t
            .steps
            .iter()
            .map(|s| s.text.as_str())
            .filter(|s| {
                s.contains('$')
                    || s.contains('`')
                    || s.contains("hoocode")
                    || commands.iter().any(|c| s.contains(c.as_str()))
            })
            .collect();
        let r = if t.steps.is_empty() {
            Err("the task has no steps".into())
        } else if !bad.is_empty() {
            Err(format!("command text in the steps: {bad:?}"))
        } else if !run.live && t.steps.len() != 3 {
            Err(format!(
                "expected the 3 planned steps, got {}",
                t.steps.len()
            ))
        } else if t.state == TaskState::Done && !run.live && t.steps.iter().any(|s| !s.done) {
            Err("a step is not marked done".into())
        } else {
            Ok(())
        };
        run.record("task.steps are the plain plan", r, |()| {
            format!(
                "{} steps, {} done",
                t.steps.len(),
                t.steps.iter().filter(|s| s.done).count()
            )
        });
    }

    if answered.is_some() {
        // The result file, on disk and through the host.
        let path = std::path::Path::new(&ch.folder).join("packing.md");
        let r = std::fs::read_to_string(&path)
            .map_err(|e| format!("{}: {e}", path.display()))
            .and_then(|text| {
                lock(&run.heard).documents.clear();
                run.send(ClientMessage::OpenDocument {
                    channel_id: ch.id.clone(),
                    path: "packing.md".into(),
                })?;
                let start = Instant::now();
                loop {
                    if let Some((_, got)) = lock(&run.heard).documents.pop() {
                        let got = got.map_err(|e| format!("the host would not open it: {e}"))?;
                        return if got == text {
                            Ok(text.lines().count())
                        } else {
                            Err("the host sent other text than the file holds".into())
                        };
                    }
                    if start.elapsed() > Duration::from_secs(10) {
                        return Err("the host did not send the document".into());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
        run.record(
            "the result file exists (on disk and opened through the host)",
            r,
            |n| format!("packing.md, {n} lines"),
        );

        let r = run.client.with_workspace(|ws| {
            let t = ws.task(&tid).ok_or("the task is gone")?;
            let (m, docs) = feed::task_result(ws, t).ok_or("no result item in the channel")?;
            if docs.iter().any(|d| d.path.ends_with("packing.md")) {
                Ok(format!("\"{}\" with {} document(s)", m.text, docs.len()))
            } else {
                Err(format!("the result names no packing.md: {docs:?}"))
            }
        });
        run.record("the result item is posted in the channel", r, |s| s.clone());
    }

    // ---- rename, reply from the channel -----------------------------------------------------
    let r = run
        .send(ClientMessage::RenameTask {
            task_id: tid.clone(),
            title: "Hills packing list".into(),
        })
        .and_then(|()| {
            run.wait("the new title", |ws| {
                ws.task(&tid)
                    .filter(|t| t.title == "Hills packing list" && t.named_by_you)
                    .cloned()
            })
        });
    run.record("rename the task", r, |t| t.title.clone());

    let r = run
        .send(ClientMessage::Ask {
            channel_id: ch.id.clone(),
            text: REPLY.into(),
            task_id: Some(tid.clone()),
            mode: AskMode::Auto,
            attachments: Vec::new(),
        })
        .and_then(|()| {
            run.wait("the ↳ message in the channel", |ws| {
                ws.messages(&Place::Channel(ch.id.clone()))
                    .iter()
                    .find(|m| {
                        m.author == Author::You
                            && m.task_id.as_deref() == Some(tid.as_str())
                            && m.text == REPLY
                    })
                    .map(|_| ())
            })
        })
        .and_then(|()| {
            run.wait("the reply in the task's thread", |ws| {
                ws.messages(&Place::Task(tid.clone()))
                    .iter()
                    .any(|m| m.author == Author::You && m.text == REPLY)
                    .then_some(())
            })
        });
    run.record(
        "reply to the task from the channel (↳ message in the feed and the thread)",
        r,
        |()| String::new(),
    );
    let r = run
        .wait("the task to take the reply", |ws| {
            ws.task(&tid)
                .filter(|t| t.state != TaskState::Done)
                .map(|_| ())
        })
        .or(Ok(()))
        .and_then(|()| run.drive_to_done(&tid));
    run.record("the task answers the reply and is Done again", r, |_| {
        String::new()
    });

    // ---- close, reopen, restart, stop -------------------------------------------------------
    let r = run
        .send(ClientMessage::Close {
            task_id: tid.clone(),
        })
        .and_then(|()| {
            run.wait("closed", |ws| {
                ws.task(&tid).filter(|t| t.closed).map(|_| ())
            })
        });
    run.record("close the task", r, |()| String::new());

    let r = run
        .send(ClientMessage::Reopen {
            task_id: tid.clone(),
        })
        .and_then(|()| {
            run.wait("reopened", |ws| {
                ws.task(&tid).filter(|t| !t.closed).map(|_| ())
            })
        });
    run.record("reopen the task", r, |()| String::new());

    let mut sessions: Vec<String> = Vec::new();
    let old = run.task(&tid).and_then(|t| t.session);
    let r = match &old {
        None => Err("the task has no session before the restart".to_string()),
        Some(old) => run
            .send(ClientMessage::Restart {
                task_id: tid.clone(),
            })
            .and_then(|()| {
                run.wait("a new session", |ws| {
                    let t = ws.task(&tid)?;
                    let s = t.session.as_ref()?;
                    (s.id != old.id && matches!(t.state, TaskState::Working | TaskState::NeedsYou))
                        .then(|| s.clone())
                })
            }),
    };
    if let Some(o) = &old {
        sessions.push(o.id.clone());
        sessions.push(o.thread.clone());
    }
    if let Some(s) = run.record("restart the task (it gets a new session)", r, |s| {
        let o = old.as_ref().map(|o| short(&o.id)).unwrap_or_default();
        format!("session {o} → {}", short(&s.id))
    }) {
        sessions.push(s.id);
        sessions.push(s.thread);
    }

    let r = run
        .send(ClientMessage::Stop {
            task_id: tid.clone(),
        })
        .and_then(|()| {
            run.wait("stopped", |ws| {
                ws.task(&tid)
                    .filter(|t| t.state == TaskState::Stopped)
                    .map(|_| ())
            })
        });
    let stopped = run.record("stop the task", r, |()| String::new());
    if stopped.is_some() && !run.live {
        // The mock model answers the restarted session after 8 s: a stop that reached hoocode
        // means that answer never lands.
        std::thread::sleep(Duration::from_secs(12));
        let r = run.client.with_workspace(|ws| {
            let t = ws.task(&tid).ok_or("the task is gone")?;
            let late = ws
                .messages(&Place::Task(tid.clone()))
                .iter()
                .any(|m| m.author == Author::Worker && m.text == "Starting over.");
            match (t.state, late) {
                (TaskState::Stopped, false) => Ok(()),
                (state, late) => Err(format!(
                    "after the stop: state {state:?}, the worker's late answer posted: {late}"
                )),
            }
        });
        run.record("the stop reached hoocode (no late answer)", r, |()| {
            String::new()
        });
    }

    // ---- archive and restore ----------------------------------------------------------------
    if let Some((c2, g2)) = &moved {
        let c2 = run.channel(&c2.id).unwrap_or_else(|| c2.clone());
        let r = run
            .send(ClientMessage::EditChannel {
                channel: Box::new(Channel {
                    archived: true,
                    ..c2.clone()
                }),
            })
            .and_then(|()| {
                run.wait("archived", |ws| {
                    ws.channel(&c2.id).filter(|c| c.archived).map(|_| ())
                })
            })
            .and_then(|()| {
                run.send(ClientMessage::EditChannel {
                    channel: Box::new(Channel {
                        archived: false,
                        ..c2.clone()
                    }),
                })
            })
            .and_then(|()| {
                run.wait("restored", |ws| {
                    ws.channel(&c2.id).filter(|c| !c.archived).map(|_| ())
                })
            });
        run.record("archive and restore a channel", r, |()| c2.name.clone());

        // A group with channels may not be archived; an empty one may.
        lock(&run.heard).refused.clear();
        let r = run
            .send(ClientMessage::EditGroup {
                group: Group {
                    archived: true,
                    ..g2.clone()
                },
            })
            .and_then(|()| {
                let start = Instant::now();
                loop {
                    if let Some(r) = lock(&run.heard).refused.pop() {
                        return Ok(r);
                    }
                    if run
                        .client
                        .with_workspace(|ws| ws.group(&g2.id).is_some_and(|g| g.archived))
                    {
                        return Err("a group with a channel was archived".into());
                    }
                    if start.elapsed() > Duration::from_secs(5) {
                        return Err("no refusal came".into());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
        run.record("archiving a group that has channels is refused", r, |s| {
            format!("\"{s}\"")
        });
    }
    let r = run
        .send(ClientMessage::AddGroup {
            name: "E2E Empty".into(),
            emoji: String::new(),
        })
        .and_then(|()| run.group_named("E2E Empty"))
        .and_then(|g| {
            run.send(ClientMessage::EditGroup {
                group: Group {
                    archived: true,
                    ..g.clone()
                },
            })?;
            run.wait("the group archived", |ws| {
                ws.group(&g.id).filter(|g| g.archived).map(|_| ())
            })?;
            run.send(ClientMessage::EditGroup {
                group: Group {
                    archived: false,
                    ..g.clone()
                },
            })?;
            run.wait("the group restored", |ws| {
                ws.group(&g.id).filter(|g| !g.archived).map(|_| ())
            })
        });
    run.record("archive and restore an empty group", r, |()| String::new());
    context_and_chats(run, &ch.id, &tid);

    // ---- no session ids where the person reads ----------------------------------------------
    let r = run.client.with_workspace(|ws| {
        let mut secrets = sessions.clone();
        for t in ws.tasks() {
            if let Some(s) = &t.session {
                secrets.push(s.id.clone());
                secrets.push(s.thread.clone());
            }
        }
        for c in &ws.channels {
            if let Some(s) = &c.session {
                secrets.push(s.id.clone());
                secrets.push(s.thread.clone());
            }
        }
        secrets.retain(|s| !s.is_empty());
        let mut found = Vec::new();
        for m in ws.messages(&Place::Channel(ch.id.clone())) {
            let settled = m
                .item
                .as_ref()
                .and_then(|i| i.settled.clone())
                .unwrap_or_default();
            for text in [&m.text, &settled] {
                if let Some(what) = leaks(text, &secrets) {
                    found.push(format!("channel feed ({:?}): {what}", m.author));
                }
            }
        }
        for m in ws.messages(&Place::Task(tid.clone())) {
            if m.author == Author::Activity {
                continue;
            }
            if let Some(what) = leaks(&m.text, &secrets) {
                found.push(format!("task thread ({:?}): {what}", m.author));
            }
        }
        if let Some(t) = ws.task(&tid) {
            for s in &t.steps {
                if let Some(what) = leaks(&s.text, &secrets) {
                    found.push(format!("checklist: {what}"));
                }
            }
            if let Some(what) = leaks(&t.summary, &secrets) {
                found.push(format!("summary: {what}"));
            }
        }
        if found.is_empty() {
            Ok(secrets.len())
        } else {
            Err(found.join("; "))
        }
    });
    run.record(
        "no session ids or `hoocode --session` in the feed, thread, steps or summary",
        r,
        |n| format!("{n} ids checked"),
    );

    // ---- what the person reads --------------------------------------------------------------
    run.client.with_workspace(|ws| {
        if let Some(c) = ws.channel(&ch.id) {
            println!(
                "\n=== Channel feed: {} {} — {} ===",
                Workspace::channel_emoji(c),
                c.name,
                c.description
            );
        }
        print!("{}", feed_text(ws, &ch.id));
        if let Some(t) = ws.task(&tid) {
            println!(
                "\n=== Task: {} {} ({}) — checklist ===",
                board::mark_emoji(board::mark(t)),
                t.title,
                t.state.label()
            );
            print!("{}", checklist_text(t));
            if let Some(c) = &done_checklist {
                println!("\n=== The same checklist when the task was first Done ===");
                print!("{c}");
            }
            println!("\n=== Task thread ===");
            print!("{}", thread_text(ws, &tid));
        }
    });
}

/// The last 8 characters of an id (hoocode's ids start with the time, so their ends differ).
fn short(id: &str) -> String {
    let n = id.chars().count();
    id.chars().skip(n.saturating_sub(8)).collect()
}

/// What v9.2 adds: the agent's memory, chats and schedules.
fn context_and_chats(run: &mut Run, channel: &str, task: &str) {
    let r = run
        .send(ClientMessage::Pin {
            channel_id: channel.into(),
            kind: ContextKind::Task,
            id: task.into(),
            on: true,
        })
        .and_then(|()| {
            run.wait("the pin", |ws| {
                let c = &ws.channel(channel)?.context;
                c.items
                    .iter()
                    .any(|i| i.pinned && i.id == task)
                    .then_some(())
            })
        });
    run.record("pin a task in the channel's context", r, |()| String::new());

    // Something that is not pinned, for the fresh start to clear.
    let r = run
        .send(ClientMessage::Ask {
            channel_id: channel.into(),
            text: "In one line: is it cold in the hills in spring?".into(),
            task_id: None,
            mode: AskMode::Answer,
            attachments: Vec::new(),
        })
        .and_then(|()| {
            run.wait("the channel agent's answer", |ws| {
                let c = &ws.channel(channel)?.context;
                let i = c.items.iter().find(|i| i.kind == ContextKind::Talk)?;
                (!i.note.is_empty()).then(|| i.note.clone())
            })
        });
    run.record("the channel agent answers a question", r, |t| {
        t.chars().take(80).collect()
    });

    let r = run
        .send(ClientMessage::StartFresh {
            channel_id: channel.into(),
        })
        .and_then(|()| {
            run.wait("a fresh start", |ws| {
                let c = &ws.channel(channel)?.context;
                let kept = c.items.iter().all(|i| i.pinned) && !c.items.is_empty();
                (kept && !c.checkpoints.is_empty()).then(|| c.checkpoints[0].id.clone())
            })
        });
    let saved = run.record(
        "start fresh: the pin stays and a checkpoint is saved first",
        r,
        |_| String::new(),
    );
    if let Some(checkpoint_id) = saved {
        let r = run
            .send(ClientMessage::GoBack {
                channel_id: channel.into(),
                checkpoint_id,
            })
            .and_then(|()| {
                run.wait("the context of before", |ws| {
                    let n = ws.channel(channel)?.context.items.len();
                    (n > 1).then_some(n)
                })
            });
        run.record("go back to the checkpoint", r, |n| {
            format!("{n} things in the context")
        });
    }

    let chat = "qe2e1".to_string();
    let r = run
        .send(ClientMessage::NewChat {
            chat_id: chat.clone(),
            text: "In one line: what goes in a day bag?".into(),
            attachments: Vec::new(),
        })
        .and_then(|()| {
            run.wait("the chat's answer", |ws| {
                ws.messages(&Place::Channel(chat.clone()))
                    .iter()
                    .find(|m| m.author == Author::Coordinator && !m.step && !m.text.is_empty())
                    .map(|m| m.text.clone())
            })
        })
        .and_then(|t| {
            let tasks = run.client.with_workspace(|ws| {
                let turns = board::turns(ws, now());
                ws.tasks_in(&chat).count() + turns.iter().filter(|t| t.channel_id == chat).count()
            });
            if tasks == 0 {
                Ok(t)
            } else {
                Err("a chat made a task or a question".into())
            }
        });
    run.record("a chat answers, with no task", r, |t| {
        t.chars().take(80).collect()
    });

    let r = run
        .send(ClientMessage::Delete {
            channel_id: chat.clone(),
        })
        .and_then(|()| {
            run.wait("the chat to go", |ws| {
                (!ws.chats().iter().any(|c| c.id == chat)).then_some(())
            })
        })
        .and_then(|()| {
            run.send(ClientMessage::Undelete {
                channel_id: chat.clone(),
            })
        })
        .and_then(|()| {
            run.wait("the chat to be back", |ws| {
                ws.chats().iter().any(|c| c.id == chat).then_some(())
            })
        });
    run.record("delete a chat and undo it", r, |()| String::new());

    let r = run
        .send(ClientMessage::SetSchedule {
            schedule_id: None,
            channel_id: channel.into(),
            text: "Check the weather for the hills".into(),
            rule: Rule::Weekdays { minute: 7 * 60 },
            post: false,
        })
        .and_then(|()| {
            run.wait("the schedule", |ws| {
                ws.schedules
                    .iter()
                    .find(|s| s.channel_id == channel && s.on)
                    .map(|s| s.id.clone())
            })
        })
        .and_then(|id| {
            run.send(ClientMessage::DeleteSchedule {
                schedule_id: id.clone(),
            })?;
            run.wait("the schedule to go", |ws| {
                ws.schedule(&id).is_none().then_some(())
            })
        });
    run.record("make a schedule and remove it", r, |()| String::new());
}
