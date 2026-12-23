//! What the v2 iPhone screens add: feed items with their actions, the 🙋 Needs you and 🏠 Home
//! feeds, per-channel state counts, the composer's override and the task actions of the four
//! states (Close, Reopen, Resume, Restart). The lists come from `hoomate_core::feed`, the same
//! code the desktop draws from.

use hoomate_core::{Workspace, feed, shown, sidebar, summary, words};
use hoomate_protocol::{self as model, AskMode, ClientMessage, ItemKind};

use crate::{
    AskInfo, ChannelInfo, FileToSend, HoomateClient, HoomateError, MessageInfo, TaskInfo, Writer,
    ask_info, attachments_of, channel_info, infos, messages, task_info,
};

/// What a feed item is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ItemType {
    /// 🙋 The task or the channel agent waits on the person.
    Ask,
    /// ✅ The task is done: the message text is its result.
    Result,
    /// ⏸️ The task stopped: the message text says why.
    Stop,
}

/// A task event in a feed, with what its buttons need.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ItemInfo {
    pub kind: ItemType,
    /// For an ask: the question and its buttons, while it still waits.
    pub ask: Option<AskInfo>,
    /// For a result: files the task changed, each a chip that opens the document viewer.
    pub documents: Vec<crate::DocumentInfo>,
    /// The one line that stays once the person acted, such as "✓ You approved".
    pub settled: Option<String>,
    /// The item still has its buttons: nobody acted, and the task still stands where the item
    /// says. An ask the task moved past shows "Moved on" instead.
    pub live: bool,
}

/// A feed message and the channel it came from (Home and Needs you mix channels).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FeedEntry {
    pub channel_id: String,
    pub channel_name: String,
    pub channel_emoji: String,
    /// "Garden agent": the name over the channel agent's lines.
    pub agent_name: String,
    /// "in 🌱 Garden": shown on lines in Home and Needs you that come from another channel.
    pub place: String,
    pub message: MessageInfo,
}

/// A feed entry with its channel's names, from the shared words.
fn feed_entry(ws: &Workspace, info: &ChannelInfo, message: MessageInfo) -> FeedEntry {
    FeedEntry {
        channel_id: info.id.clone(),
        channel_name: info.name.clone(),
        channel_emoji: info.emoji.clone(),
        agent_name: words::agent_name(ws, &info.id),
        place: words::place_label(ws, &info.id),
        message,
    }
}

/// A group of the iPhone workspace list, with its channels in order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WorkspaceGroup {
    pub id: String,
    pub name: String,
    /// The group's emoji, or 🗂️ when the person picked none.
    pub emoji: String,
    pub channels: Vec<ChannelInfo>,
}

/// One block of a task's conversation: a message, or a run of tool activity folded under one
/// line ("3 steps").
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ThreadBlock {
    /// The first message's id, so the app remembers which blocks are open.
    pub id: String,
    pub activity: bool,
    /// For an activity block: "3 steps".
    pub summary: String,
    pub messages: Vec<MessageInfo>,
}

/// One block of a channel's feed: an entry, or a run of tool activity folded under one line
/// ("▸ Activity · 3 steps"), so no raw command shows until the person opens it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FeedBlock {
    /// The first entry's message id, so the app remembers which blocks are open.
    pub id: String,
    pub activity: bool,
    /// For an activity block: "3 steps".
    pub summary: String,
    pub entries: Vec<FeedEntry>,
}

/// The composer's override menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ComposeMode {
    /// Let the agent decide.
    Auto,
    /// Just answer: start no task.
    Answer,
    /// Start a task.
    Task,
}

impl From<ComposeMode> for AskMode {
    fn from(m: ComposeMode) -> Self {
        match m {
            ComposeMode::Auto => AskMode::Auto,
            ComposeMode::Answer => AskMode::Answer,
            ComposeMode::Task => AskMode::Task,
        }
    }
}

#[uniffi::export]
impl HoomateClient {
    /// Every open ask from every channel, oldest first.
    pub fn needs_you_feed(&self) -> Vec<FeedEntry> {
        self.with(|ws| entries(ws, feed::needs_you(ws)))
    }

    /// The Home feed, oldest first: Home's own messages plus every channel's asks and results.
    pub fn home_feed(&self) -> Vec<FeedEntry> {
        self.with(|ws| entries(ws, feed::home(ws)))
    }

    /// A channel's feed (Home's mixed feed for Home), oldest first, with runs of activity lines
    /// folded into one block each.
    pub fn feed_blocks(&self, channel_id: String) -> Vec<FeedBlock> {
        self.with(|ws| {
            let Some(c) = ws.channel(&channel_id) else {
                return Vec::new();
            };
            let list = if c.home {
                entries(ws, feed::home(ws))
            } else {
                let info = channel_info(ws, c);
                messages(
                    ws,
                    Some(&channel_id),
                    ws.messages(&model::Place::Channel(channel_id.clone())),
                )
                .into_iter()
                .map(|message| feed_entry(ws, &info, message))
                .collect()
            };
            fold_feed(list, shown::every_step(ws))
        })
    }

    /// The workspace list: each group with its channels (Home left out; it has its own row).
    /// `emoji` is the person's "Use emoji for states" setting, for the line under each channel.
    pub fn workspace_groups(&self, emoji: bool) -> Vec<WorkspaceGroup> {
        self.with(|ws| workspace_groups(ws, emoji))
    }

    /// The line under the 🏠 Home row: every channel's open tasks by state.
    pub fn home_line(&self) -> String {
        self.with(summary::home_line)
    }

    /// Home's morning line ("Good morning. 2 need you, 1 working, …"), or None when it does not
    /// show now: `chosen_hour` is the device's "Morning line in Home" hour (None: Off) and
    /// `hour` the local hour now (0–23). It shows from the chosen hour until noon.
    pub fn morning_line(&self, chosen_hour: Option<u8>, hour: u8) -> Option<String> {
        feed::morning_line_shows(chosen_hour, hour).then(|| self.with(feed::morning_line))
    }

    /// The channel's live tasks for the Active tray above the composer, newest first.
    pub fn active(&self, channel_id: String) -> Vec<TaskInfo> {
        self.with(|ws| {
            feed::active(ws, &channel_id)
                .into_iter()
                .map(|t| task_info(ws, t))
                .collect()
        })
    }

    /// A task's conversation with runs of activity folded.
    pub fn task_thread(&self, task_id: String) -> Vec<ThreadBlock> {
        self.with(|ws| {
            let place = model::Place::Task(task_id);
            let list = ws.messages(&place);
            feed::thread(list, shown::every_step(ws), shown::working(ws, &place))
                .into_iter()
                .map(|b| match b {
                    feed::Block::Message(m) => ThreadBlock {
                        id: m.id.clone(),
                        activity: false,
                        summary: String::new(),
                        messages: infos(ws, None, vec![m]),
                    },
                    feed::Block::Activity { id, lines } => ThreadBlock {
                        id: id.to_string(),
                        activity: true,
                        summary: feed::activity_summary(lines.len()),
                        messages: lines
                            .into_iter()
                            .flat_map(|m| infos(ws, None, vec![m]))
                            .collect(),
                    },
                })
                .collect()
        })
    }

    /// The question the channel agent itself waits on, if any.
    pub fn channel_ask(&self, channel_id: String) -> Option<AskInfo> {
        self.with(|ws| {
            ws.channel(&channel_id)
                .and_then(|c| c.ask.as_ref())
                .map(ask_info)
        })
    }

    /// Say something in a channel. `mode` is the composer's override; with `task_id` the words
    /// go to that task (Reply on a task item).
    pub fn say(
        &self,
        channel_id: String,
        text: String,
        mode: ComposeMode,
        task_id: Option<String>,
        files: Vec<FileToSend>,
    ) -> Result<(), HoomateError> {
        self.post(ClientMessage::Ask {
            attachments: attachments_of(files),
            channel_id,
            text,
            task_id,
            mode: mode.into(),
        })
    }

    /// Answer the channel agent's own question.
    pub fn answer_channel(
        &self,
        channel_id: String,
        ask_id: String,
        option_id: String,
    ) -> Result<(), HoomateError> {
        self.post(ClientMessage::AnswerChannel {
            channel_id,
            ask_id,
            option_id,
        })
    }

    /// Go on with a stopped task in the same session.
    pub fn resume_task(&self, task_id: String) -> Result<(), HoomateError> {
        self.post(ClientMessage::Resume { task_id })
    }

    /// Start a stopped task over in a new session.
    pub fn restart_task(&self, task_id: String) -> Result<(), HoomateError> {
        self.post(ClientMessage::Restart { task_id })
    }
}

impl HoomateClient {
    fn with<T>(&self, f: impl FnOnce(&Workspace) -> T) -> T {
        self.client.with_workspace(f)
    }

    fn post(&self, message: ClientMessage) -> Result<(), HoomateError> {
        self.client.send(&message).map_err(|e| HoomateError::Send {
            reason: e.to_string(),
        })
    }
}

fn entries(ws: &Workspace, list: Vec<feed::Entry<'_>>) -> Vec<FeedEntry> {
    list.into_iter()
        .filter_map(|e| {
            let message = infos(ws, Some(e.channel), vec![e.message]).pop()?;
            let c = ws.channel(e.channel)?;
            let info = channel_info(ws, c);
            Some(feed_entry(ws, &info, message))
        })
        .collect()
}

/// Folds each run of plain activity lines (no item on them) into one block.
/// Runs of activity fold into one block, with every step only: with final answers the few plain
/// lines left stand alone (as on the Mac).
fn fold_feed(list: Vec<FeedEntry>, every_step: bool) -> Vec<FeedBlock> {
    let mut out: Vec<FeedBlock> = Vec::new();
    for e in list {
        let activity =
            every_step && e.message.writer == Writer::Activity && e.message.item.is_none();
        match out.last_mut() {
            // A run ends where the channel changes, as on the Mac (Home mixes channels).
            Some(last)
                if activity && last.activity && last.entries[0].channel_id == e.channel_id =>
            {
                last.entries.push(e)
            }
            _ => out.push(FeedBlock {
                id: e.message.id.clone(),
                activity,
                summary: String::new(),
                entries: vec![e],
            }),
        }
    }
    for b in out.iter_mut().filter(|b| b.activity) {
        b.summary = feed::activity_summary(b.entries.len());
    }
    out
}

/// The item a feed message carries, resolved by `hoomate_core::feed::entry`.
pub(crate) fn item_info(ws: &Workspace, channel_id: &str, m: &model::Message) -> Option<ItemInfo> {
    let item = feed::entry(ws, channel_id, m).item?;
    Some(ItemInfo {
        kind: match item.kind {
            ItemKind::Ask => ItemType::Ask,
            ItemKind::Result => ItemType::Result,
            ItemKind::Stop => ItemType::Stop,
        },
        ask: item.ask.map(ask_info),
        documents: item.documents.iter().map(crate::document_info).collect(),
        settled: item.settled,
        live: item.live,
    })
}

/// The iPhone's workspace list, from the desktop's sidebar rows.
fn workspace_groups(ws: &Workspace, emoji: bool) -> Vec<WorkspaceGroup> {
    // Built from the desktop's own sidebar rows, so both apps list the same groups and
    // channels in the same order (archived ones left out).
    let st = sidebar::SidebarState {
        hide_tasks: true,
        ..Default::default()
    };
    let mut out: Vec<WorkspaceGroup> = Vec::new();
    for row in sidebar::rows(ws, &st) {
        match row.id {
            sidebar::NodeId::Group(id) => {
                if let Some(g) = ws.group(&id) {
                    out.push(WorkspaceGroup {
                        id,
                        name: g.name.clone(),
                        emoji: Workspace::group_emoji(g).to_string(),
                        channels: Vec::new(),
                    });
                }
            }
            sidebar::NodeId::Channel(id) => {
                if let (Some(c), Some(group)) = (ws.channel(&id), out.last_mut()) {
                    let mut info = channel_info(ws, c);
                    info.line = summary::channel_line(ws, &c.id, emoji);
                    group.channels.push(info);
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::{
        Ask, AskKind, AskOption, Author, Change, Channel, FeedItem, Group, OptionStyle, Place,
        Snapshot, Task, TaskState,
    };

    fn titles(documents: &[crate::DocumentInfo]) -> Vec<&str> {
        documents.iter().map(|d| d.title.as_str()).collect()
    }

    fn task(id: &str, state: TaskState, ask: Option<&str>) -> Task {
        Task {
            id: id.into(),
            channel_id: "garden".into(),
            title: id.into(),
            state,
            named_by_you: false,
            past_plans: Vec::new(),
            seen: false,
            schedule_id: None,
            summary: String::new(),
            ask: ask.map(|a| Ask {
                id: a.into(),
                kind: AskKind::Approval,
                question: "Run it?".into(),
                detail: String::new(),
                options: vec![AskOption {
                    id: "yes".into(),
                    label: "Approve".into(),
                    style: OptionStyle::Primary,
                }],
            }),
            steps: vec![],
            session: None,
            created_at: 0,
            updated_at: 0,
            closed: false,
            queued: false,
            failure: None,
            started_by: None,
            folder: String::new(),
        }
    }

    fn msg(
        id: &str,
        task: &str,
        kind: ItemKind,
        ask: Option<&str>,
        settled: bool,
    ) -> model::Message {
        model::Message {
            id: id.into(),
            author: Author::Coordinator,
            text: id.into(),
            at: 1,
            task_id: Some(task.into()),
            item: Some(FeedItem {
                kind,
                ask_id: ask.map(Into::into),
                documents: vec![model::Document {
                    path: "plan.md".into(),
                    kind: "markdown".into(),
                    title: String::new(),
                }],
                settled: settled.then(|| "✓ You approved".to_string()),
            }),
            attachments: vec![],
            step: false,
            note: None,
            documents: Vec::new(),
        }
    }

    fn ws() -> Workspace {
        ws_with(vec![])
    }

    fn ws_with(messages: Vec<(model::Place, Vec<model::Message>)>) -> Workspace {
        let ch = |id: &str, home: bool| Channel {
            id: id.into(),
            group_id: "g".into(),
            name: id.into(),
            folder: String::new(),
            home,
            session: None,
            ..Default::default()
        };
        Workspace::from_snapshot(
            0,
            Snapshot {
                workstation: None,
                groups: vec![Group {
                    id: "g".into(),
                    name: "g".into(),
                    ..Default::default()
                }],
                channels: vec![ch("home", true), ch("garden", false)],
                tasks: vec![
                    task("waits", TaskState::NeedsYou, Some("a2")),
                    task("done", TaskState::Done, None),
                    task("stopped", TaskState::Working, None),
                ],
                messages,
                ..Default::default()
            },
        )
    }

    #[test]
    fn the_iphone_lists_the_groups_and_channels_the_mac_does() {
        let mut ws = ws();
        let names = |ws: &Workspace| -> Vec<(String, Vec<String>)> {
            workspace_groups(ws, true)
                .into_iter()
                .map(|g| (g.id, g.channels.into_iter().map(|c| c.id).collect()))
                .collect()
        };
        assert_eq!(names(&ws), [("g".to_string(), vec!["garden".to_string()])]);
        ws.apply_unchecked(Change::Group {
            group: Group {
                id: "old".into(),
                name: "Old".into(),
                archived: true,
                ..Default::default()
            },
        });
        ws.apply_unchecked(Change::Channel {
            channel: Channel {
                id: "attic".into(),
                group_id: "old".into(),
                name: "attic".into(),
                ..Default::default()
            },
        });
        // An archived group, and the channels in it, show on neither app.
        assert_eq!(names(&ws), [("g".to_string(), vec!["garden".to_string()])]);
    }

    #[test]
    fn a_task_lists_the_files_on_its_newest_result() {
        let mut first = msg("r1", "done", ItemKind::Result, None, false);
        first.item.as_mut().unwrap().documents[0].title = "Old plan".into();
        let newest = msg("r2", "done", ItemKind::Result, None, false);
        let other = msg("r3", "waits", ItemKind::Result, None, false);
        let ws = ws_with(vec![(
            model::Place::Channel("garden".into()),
            vec![first, newest, other],
        )]);
        let done = ws.task("done").unwrap();
        assert_eq!(titles(&crate::task_info(&ws, done).documents), ["plan.md"]);
        let waits = ws.task("waits").unwrap();
        assert_eq!(titles(&crate::task_info(&ws, waits).documents), ["plan.md"]);
        let stopped = ws.task("stopped").unwrap();
        assert!(crate::task_info(&ws, stopped).documents.is_empty());
    }

    #[test]
    fn an_ask_is_live_only_while_the_task_waits_on_that_ask() {
        let ws = ws();
        let live = item_info(
            &ws,
            "garden",
            &msg("m", "waits", ItemKind::Ask, Some("a2"), false),
        )
        .unwrap();
        assert!(live.live);
        assert_eq!(live.ask.unwrap().options[0].label, "Approve");
        let moved = item_info(
            &ws,
            "garden",
            &msg("m", "waits", ItemKind::Ask, Some("a1"), false),
        )
        .unwrap();
        assert!(!moved.live && moved.ask.is_none());
        let settled = item_info(
            &ws,
            "garden",
            &msg("m", "waits", ItemKind::Ask, Some("a2"), true),
        )
        .unwrap();
        assert!(!settled.live);
        assert_eq!(settled.settled.as_deref(), Some("✓ You approved"));
    }

    #[test]
    fn a_result_is_live_until_closed_and_a_stop_until_resumed() {
        let ws = ws();
        let r = item_info(
            &ws,
            "garden",
            &msg("r", "done", ItemKind::Result, None, false),
        )
        .unwrap();
        assert!(r.live);
        assert_eq!(titles(&r.documents), ["plan.md"]);
        let s = item_info(
            &ws,
            "garden",
            &msg("s", "stopped", ItemKind::Stop, None, false),
        )
        .unwrap();
        assert!(!s.live, "the task is working again");
    }

    #[test]
    fn needs_you_entries_name_their_channel() {
        let mut ws = ws();
        ws.apply_unchecked(Change::Message {
            place: Place::Channel("garden".into()),
            message: msg("m", "waits", ItemKind::Ask, Some("a2"), false),
        });
        let list = entries(&ws, feed::needs_you(&ws));
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].channel_id.as_str(), list[0].channel_name.as_str()),
            ("garden", "garden")
        );
        assert!(list[0].message.item.as_ref().unwrap().live);
    }

    #[test]
    fn runs_of_activity_fold_into_one_block() {
        let line = |id: &str, writer: Writer| FeedEntry {
            channel_id: "garden".into(),
            channel_name: "garden".into(),
            channel_emoji: "🌱".into(),
            agent_name: "garden agent".into(),
            place: "in 🌱 garden".into(),
            message: crate::MessageInfo {
                id: id.into(),
                writer,
                who: String::new(),
                text: id.into(),
                at_ms: 0,
                task_id: None,
                card: false,
                item: None,
                attachments: vec![],
                documents: vec![],
                short: vec![],
                more: false,
            },
        };
        let blocks = fold_feed(
            vec![
                line("a", Writer::You),
                line("b", Writer::Activity),
                line("c", Writer::Activity),
                line("d", Writer::Coordinator),
                line("e", Writer::Activity),
            ],
            true,
        );
        let shape: Vec<(&str, bool, &str, usize)> = blocks
            .iter()
            .map(|b| {
                (
                    b.id.as_str(),
                    b.activity,
                    b.summary.as_str(),
                    b.entries.len(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("a", false, "", 1),
                ("b", true, "2 steps", 2),
                ("d", false, "", 1),
                ("e", true, "1 step", 1),
            ]
        );
    }

    #[test]
    fn compose_modes_map_to_the_wire() {
        assert_eq!(AskMode::from(ComposeMode::Task), AskMode::Task);
        assert_eq!(AskMode::from(ComposeMode::Answer), AskMode::Answer);
        assert_eq!(AskMode::from(ComposeMode::Auto), AskMode::Auto);
    }
}
