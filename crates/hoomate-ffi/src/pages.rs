//! The reads: one call a page, worked out in the core from the workspace as it stands.

use hoomate_core::artefacts::{self, ArtefactGroup, ArtefactRow, FileKind};
use hoomate_core::ask::{self, Around, AskRow, Opened};
use hoomate_core::board::{
    self, Decision, Fresh, ScheduleForm, ScheduleGroup, ScheduleRow, Turn, WorkRow,
};
use hoomate_core::context::{self, ContextPage};
use hoomate_core::feed::{self, TaskPage};
use hoomate_core::reorganise::{self as rules, MenuItem, Node};
use hoomate_core::sidebar::{self, ChatRow, GroupRow};
use hoomate_core::{Workspace, places, rich};
use hoomate_protocol::Rule;

use crate::views::{FeedLine, RichLine};
use crate::{HoomateClient, now};

/// How much Home and Now list before they say how many more there are.
const SOME_WORK: usize = 5;
const SOME_NEXT: usize = 2;
const SOME_RECENT: usize = 4;
const SOME_DECIDED: usize = 20;

/// Home, top down.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HomePage {
    /// "Good morning".
    pub greeting: String,
    /// "2 things need you, 1 in progress."
    pub line: String,
    /// "Since last night, 3 tasks finished." in the morning.
    pub morning: Option<String>,
    pub turns: Vec<Turn>,
    pub fresh: Vec<Fresh>,
    pub working: Vec<WorkRow>,
    /// More agents at work than `working` lists.
    pub more_working: u32,
    /// The schedules that run next.
    pub next: Vec<ScheduleRow>,
    /// The newest decisions; `decided_count` counts them all.
    pub decided: Vec<Decision>,
    pub decided_count: u32,
}

/// What the Now button and its sheet show.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NowPage {
    /// "1 agent is working, 2 in line."
    pub line: String,
    /// What the button says aloud: the line, with what waits.
    pub spoken: String,
    /// An agent does something right now: then the ring is bright.
    pub moving: bool,
    /// Agents at work, the number on the button.
    pub running: u32,
    /// How far they are together, for the ring: 0 to 1.
    pub part: f32,
    pub working: Vec<WorkRow>,
    pub more_working: u32,
    pub waits: u32,
    /// The titles of what waits, in one line.
    pub waits_for: String,
    pub next: Option<ScheduleRow>,
    pub recent: Vec<AskRow>,
}

/// A channel or a chat, for its page and the bottom bar.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    /// Empty for a chat.
    pub emoji: String,
    pub chat: bool,
    /// General: it can't be moved, archived or deleted.
    pub general: bool,
    pub description: String,
    /// The group's name; empty for General and for a chat.
    pub group: String,
    /// "3 things in context": opens the context.
    pub context_line: String,
    pub artefacts: u32,
    /// Not archived and not deleted.
    pub live: bool,
    /// The line that opens its agent in hoocode; empty until it has a session.
    pub session: String,
}

/// One artefact, for its page.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ArtefactInfo {
    pub row: ArtefactRow,
    pub channel_id: String,
    /// "🌱 Garden", or a chat's name.
    pub channel: String,
    /// What `open_document` takes, with `channel_id`.
    pub path: String,
    pub version: u32,
    pub task_id: Option<String>,
}

/// A place to pick in a list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlaceChoice {
    pub id: String,
    pub label: String,
    /// It is there now.
    pub here: bool,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn channel_info(ws: &Workspace, id: &str) -> Option<ChannelInfo> {
    let c = ws.channel(id)?;
    Some(ChannelInfo {
        id: c.id.clone(),
        name: c.name.clone(),
        emoji: if c.chat {
            String::new()
        } else {
            Workspace::channel_emoji(c).to_string()
        },
        chat: c.chat,
        general: c.home,
        description: c.description.clone(),
        group: ws
            .group(&c.group_id)
            .filter(|_| !c.home && !c.chat)
            .map(|g| g.name.clone())
            .unwrap_or_default(),
        context_line: context::line(&c.context),
        artefacts: count(artefacts::list(ws, Some(id)).len()),
        live: ws.is_live(id),
        session: c
            .session
            .as_ref()
            .map(|s| s.open_command())
            .unwrap_or_default(),
    })
}

#[uniffi::export]
impl HoomateClient {
    // ---- Home and Now -----------------------------------------------------------------------

    /// Home. `morning_from` is the hour the morning line starts at (`None`: never).
    pub fn home(&self, morning_from: Option<u8>) -> HomePage {
        let now = now();
        self.read(|ws| {
            let mut working = board::working(ws, None, now);
            let more = working.len().saturating_sub(SOME_WORK);
            working.truncate(SOME_WORK);
            let mut decided = board::decided(ws, None, now);
            let decided_count = count(decided.len());
            decided.truncate(SOME_DECIDED);
            HomePage {
                greeting: board::greeting(self.zone.hour(now)).into(),
                line: board::home_line(ws),
                morning: board::morning_line(ws, morning_from, now, &self.zone),
                turns: board::turns(ws, now),
                fresh: board::fresh(ws, now),
                working,
                more_working: count(more),
                next: board::schedules(ws, None)
                    .into_iter()
                    .filter(|s| s.on)
                    .take(SOME_NEXT)
                    .map(|s| board::schedule_row(ws, s, now, &self.zone))
                    .collect(),
                decided,
                decided_count,
            }
        })
    }

    /// The Now button's ring and the sheet it opens.
    pub fn now_page(&self) -> NowPage {
        let now = now();
        let list = self.kept().recent.clone();
        self.read(|ws| {
            let mut working = board::working(ws, None, now);
            let more = working.len().saturating_sub(SOME_WORK);
            working.truncate(SOME_WORK);
            let mut recent = ask::recent(ws, &list);
            recent.truncate(SOME_RECENT);
            NowPage {
                line: board::now_line(ws),
                spoken: board::now_spoken(ws),
                running: count(board::running(ws)),
                moving: board::is_moving(ws, now),
                part: board::overall(ws).part(),
                working,
                more_working: count(more),
                waits: count(ws.needs_you()),
                waits_for: board::turns(ws, now)
                    .into_iter()
                    .map(|t| t.title)
                    .collect::<Vec<_>>()
                    .join(", "),
                next: board::next_schedule(ws).map(|s| board::schedule_row(ws, s, now, &self.zone)),
                recent,
            }
        })
    }

    /// What waits on the person: the amber number on Home.
    pub fn waits(&self) -> u32 {
        self.read(|ws| count(ws.needs_you()))
    }

    /// A new artefact waits to be seen: the dot on Artefacts.
    pub fn has_new_artefacts(&self) -> bool {
        self.read(board::has_fresh_artefacts)
    }

    // ---- Chat and Channels ------------------------------------------------------------------

    /// The chats, newest first, or the archived ones.
    pub fn chats(&self, archived: bool) -> Vec<ChatRow> {
        self.read(|ws| sidebar::chats(ws, archived, now()))
    }

    /// "Chats archive themselves a month after their last message."
    pub fn chats_note(&self) -> Option<String> {
        self.read(sidebar::archive_note)
    }

    /// General first (in a group with no name), then the groups with their channels.
    pub fn groups(&self) -> Vec<GroupRow> {
        self.read(sidebar::groups)
    }

    pub fn channel(&self, channel_id: String) -> Option<ChannelInfo> {
        self.read(|ws| channel_info(ws, &channel_id))
    }

    /// What was said and done in a channel or a chat, oldest first.
    pub fn feed(&self, channel_id: String) -> Vec<FeedLine> {
        self.read(|ws| feed::lines(ws, &channel_id, now(), &self.zone))
    }

    /// What an empty channel or chat says.
    pub fn empty_feed(&self, chat: bool) -> String {
        feed::empty(chat).into()
    }

    /// The channels that take work, to pick one.
    pub fn work_channels(&self) -> Vec<PlaceChoice> {
        self.read(|ws| {
            ws.work_channels()
                .into_iter()
                .map(|c| PlaceChoice {
                    id: c.id.clone(),
                    label: hoomate_core::words::channel_name(c),
                    here: false,
                })
                .collect()
        })
    }

    pub fn task_page(&self, task_id: String) -> Option<TaskPage> {
        self.read(|ws| feed::task_page(ws, &task_id, now(), &self.zone))
    }

    pub fn context_page(&self, channel_id: String) -> ContextPage {
        self.read(|ws| context::page(ws, &channel_id, now(), &self.zone))
    }

    // ---- Artefacts --------------------------------------------------------------------------

    /// The kinds there are, for the filter; one kind needs none.
    pub fn artefact_kinds(&self, channel_id: Option<String>) -> Vec<FileKind> {
        self.read(|ws| artefacts::kinds(ws, channel_id.as_deref()))
    }

    /// The artefacts by day, or by channel.
    pub fn artefact_groups(
        &self,
        channel_id: Option<String>,
        kind: Option<FileKind>,
        by_channel: bool,
    ) -> Vec<ArtefactGroup> {
        self.read(|ws| {
            artefacts::groups(
                ws,
                channel_id.as_deref(),
                kind,
                by_channel,
                now(),
                &self.zone,
            )
        })
    }

    /// The removed ones that can still be put back.
    pub fn removed_artefacts(&self, channel_id: Option<String>) -> Vec<ArtefactRow> {
        self.read(|ws| {
            artefacts::removed(ws, channel_id.as_deref())
                .into_iter()
                .map(|a| artefacts::row(ws, a, now(), true))
                .collect()
        })
    }

    /// What an empty list says.
    pub fn empty_artefacts(&self, in_channel: bool) -> String {
        artefacts::empty(in_channel).into()
    }

    /// One artefact; nothing once it is removed.
    pub fn artefact(&self, artefact_id: String) -> Option<ArtefactInfo> {
        self.read(|ws| {
            let a = ws
                .artefact(&artefact_id)
                .filter(|a| a.removed_at.is_none())?;
            Some(ArtefactInfo {
                row: artefacts::row(ws, a, now(), false),
                channel_id: a.channel_id.clone(),
                channel: artefacts::home_of(ws, a),
                path: artefacts::open_path(a),
                version: a.version,
                task_id: a.task_id.clone(),
            })
        })
    }

    /// The artefact a link in a document leads to, when the channel has one at that path.
    pub fn artefact_at(&self, channel_id: String, path: String) -> Option<String> {
        self.read(|ws| artefacts::by_path(ws, &channel_id, &path).map(|a| a.id.clone()))
    }

    /// What was asked about an artefact, for under its page.
    pub fn artefact_talk(&self, artefact_id: String) -> Vec<FeedLine> {
        self.read(|ws| feed::artefact_talk(ws, &artefact_id))
    }

    // ---- schedules --------------------------------------------------------------------------

    pub fn schedule_groups(&self) -> Vec<ScheduleGroup> {
        self.read(|ws| board::schedule_groups(ws, now(), &self.zone))
    }

    /// An empty form, or one with what was typed. Without a channel it takes the one used last.
    pub fn schedule_form(
        &self,
        text: String,
        channel_id: Option<String>,
        rule: Option<Rule>,
    ) -> ScheduleForm {
        let recent = self.kept().recent.clone();
        self.read(|ws| {
            let channel = channel_id
                .filter(|c| ws.is_live(c) && !ws.is_chat(c))
                .or_else(|| ask::last_channel(ws, &recent))
                .unwrap_or_default();
            ScheduleForm::new(&text, &channel, rule, now(), &self.zone)
        })
    }

    /// The form of a schedule there is.
    pub fn schedule_edit(&self, schedule_id: String) -> Option<ScheduleForm> {
        self.read(|ws| {
            ws.schedule(&schedule_id)
                .map(|s| ScheduleForm::edit(s, now(), &self.zone))
        })
    }

    // ---- ask or find ------------------------------------------------------------------------

    /// What the one box finds and offers for what is typed. `from` is the channel or chat that is
    /// open; `picked` the channel chosen with Change channel.
    pub fn ask_rows(
        &self,
        query: String,
        from: Option<String>,
        picked: Option<String>,
    ) -> Vec<AskRow> {
        let around = Around {
            from,
            picked,
            recent: self.kept().recent.clone(),
        };
        self.read(|ws| ask::rows(ws, &query, &around, now(), &self.zone))
    }

    /// Notes what was opened, for Recent and for the channel used last.
    pub fn opened(&self, thing: Opened) {
        let mut kept = self.kept();
        kept.recent.retain(|x| *x != thing);
        kept.recent.insert(0, thing);
        kept.recent.truncate(8);
    }

    // ---- the menus --------------------------------------------------------------------------

    /// The lines of a thing's menu.
    pub fn menu(&self, node: Node) -> Vec<MenuItem> {
        self.read(|ws| rules::menu(ws, &node))
    }

    pub fn name_of(&self, node: Node) -> String {
        self.read(|ws| rules::name_of(ws, &node))
    }

    /// Where a channel (the groups) or an artefact (the channels) can go.
    pub fn move_targets(&self, node: Node) -> Vec<PlaceChoice> {
        self.read(|ws| {
            rules::move_targets(ws, &node)
                .into_iter()
                .map(|(id, label, here)| PlaceChoice { id, label, here })
                .collect()
        })
    }

    /// The words of the agent after a question, for Copy the answer.
    pub fn answer_text(&self, channel_id: String, question_id: String) -> Option<String> {
        self.read(|ws| rules::answer_text(ws, &channel_id, &question_id))
    }

    /// Whether a row can be picked up while arranging.
    pub fn can_drag(&self, node: Node) -> bool {
        self.read(|ws| rules::can_drag(ws, &node))
    }

    pub fn can_drop(&self, dragged: Node, onto: Node) -> bool {
        self.read(|ws| rules::drop_on(ws, &dragged, &onto).is_some())
    }
}

/// An agent's words as lines to draw: paragraphs, lists, headings, code, bold and links.
#[uniffi::export]
pub fn rich_lines(text: String) -> Vec<RichLine> {
    rich::lines(&text)
}

/// "Pages", "Documents": a kind's word on the filter.
#[uniffi::export]
pub fn kind_name(kind: FileKind) -> String {
    kind.plural().into()
}

/// A place's name.
#[uniffi::export]
pub fn place_name(place: places::PlaceId) -> String {
    place.name().into()
}

/// The emoji of a state, with Appearance › Use emoji for states on.
#[uniffi::export]
pub fn mark_emoji(mark: board::StateMark) -> String {
    board::mark_emoji(mark).into()
}
