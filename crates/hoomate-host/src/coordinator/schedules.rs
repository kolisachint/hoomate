//! Work that starts by itself. A run is an ordinary task in the schedule's channel.

use hoomate_core::when;
use hoomate_protocol::{
    Author, Change, ClientMessage, Millis, Missed, Note, Place, Rule, Schedule,
};

use super::{Host, Origin, title_of};

type Done = Result<(), String>;

/// A run this much after its time was missed: the laptop slept, or the host was off.
const LATE: Millis = 5 * 60_000;

impl Host {
    /// Handles a request about schedules. `Err` is the refusal.
    pub(super) fn schedules(&mut self, m: ClientMessage) -> Done {
        match m {
            ClientMessage::SetSchedule {
                schedule_id,
                channel_id,
                text,
                rule,
                post,
            } => self.set_schedule(schedule_id, &channel_id, &text, rule, post),
            ClientMessage::TurnSchedule { schedule_id, on } => {
                let mut s = self.schedule_here(&schedule_id)?;
                let now = self.now();
                s.next = when::next_run(s.rule, now, &self.zone);
                if on && s.next <= now {
                    return Err("That time has passed. Pick another one.".into());
                }
                s.on = on;
                self.store.commit(Change::Schedule { schedule: s });
                Ok(())
            }
            ClientMessage::RunSchedule { schedule_id } => {
                let s = self.schedule_here(&schedule_id)?;
                self.run_schedule(s);
                Ok(())
            }
            ClientMessage::DeleteSchedule { schedule_id } => {
                self.schedule_here(&schedule_id)?;
                self.store.commit(Change::Gone {
                    channels: vec![],
                    tasks: vec![],
                    schedules: vec![schedule_id],
                    messages: vec![],
                });
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn schedule_here(&self, id: &str) -> Result<Schedule, String> {
        self.store
            .ws
            .schedule(id)
            .cloned()
            .ok_or_else(|| "That schedule is gone.".into())
    }

    pub(super) fn set_schedule(
        &mut self,
        schedule_id: Option<String>,
        channel_id: &str,
        text: &str,
        rule: Rule,
        post: bool,
    ) -> Done {
        let c = self.channel_here(channel_id)?;
        if c.chat || !self.store.ws.is_live(channel_id) {
            return Err("Pick a channel for it.".into());
        }
        let said = text.trim();
        if said.is_empty() {
            return Err("Write what it should do first.".into());
        }
        let now = self.now();
        let next = when::next_run(rule, now, &self.zone);
        if next <= now {
            return Err("That time has passed. Pick another one.".into());
        }
        // The task is told what to do; when is the schedule's part.
        let text = when::scan(said, now, &self.zone)
            .map(|f| f.rest)
            .filter(|r| r.chars().count() > 2)
            .unwrap_or_else(|| said.to_string());
        let text = capital(&text);
        let old = match &schedule_id {
            Some(id) => Some(self.schedule_here(id)?),
            None => None,
        };
        let id = match schedule_id {
            Some(id) => id,
            None => self.store.id("s"),
        };
        self.store.commit(Change::Schedule {
            schedule: Schedule {
                id: id.clone(),
                channel_id: channel_id.into(),
                title: title_of(&text),
                text,
                rule,
                on: true,
                next,
                last: old.and_then(|s| s.last),
                ran: false,
            },
        });
        if post {
            self.say(Place::Channel(channel_id.into()), Author::You, said, None);
            self.note(
                channel_id,
                Author::Coordinator,
                "Scheduled.",
                Note::Schedule { schedule_id: id },
            );
            self.used(channel_id);
        }
        Ok(())
    }

    /// Starts the task of a schedule now, and posts its card.
    fn run_schedule(&mut self, mut s: Schedule) {
        let Ok(channel) = self.channel_here(&s.channel_id) else {
            return;
        };
        let task_id = self.start_task(
            &channel,
            &s.title,
            &s.text,
            Origin {
                schedule_id: Some(&s.id),
                ..Default::default()
            },
        );
        self.say(
            Place::Channel(channel.id),
            Author::Coordinator,
            "",
            Some(&task_id),
        );
        s.last = Some((task_id, self.now()));
        self.store.commit(Change::Schedule { schedule: s });
    }

    /// Runs what is due.
    pub(super) fn run_due(&mut self) {
        let now = self.now();
        let due: Vec<Schedule> = self
            .store
            .ws
            .schedules
            .iter()
            .filter(|s| s.on && s.next <= now && self.store.ws.is_live(&s.channel_id))
            .cloned()
            .collect();
        for mut s in due {
            let skip = now - s.next > LATE && self.store.ws.settings.agents.missed == Missed::Skip;
            if matches!(s.rule, Rule::Once { .. }) {
                s.on = false;
                s.ran = !skip;
            } else {
                // Runs missed in between become one.
                s.next = when::next_run(s.rule, now, &self.zone);
            }
            if skip {
                self.say(
                    Place::Channel(s.channel_id.clone()),
                    Author::Activity,
                    &format!("The laptop was asleep, so this did not run: {}", s.title),
                    None,
                );
                self.store.commit(Change::Schedule { schedule: s });
            } else {
                self.run_schedule(s);
            }
        }
    }
}

fn capital(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
