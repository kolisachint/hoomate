//! Work in a folder that the system guards: it waits for the person's Allow, and goes on by itself.

use super::*;
use crate::coordinator::access::Access;

const HOME: &str = "/Users/me";
const DOCS: &str = "/Users/me/Documents/garden";

struct Mac {
    host: Host,
    eng: mpsc::Receiver<EngineCmd>,
    file: std::path::PathBuf,
}

/// A Mac's host whose General channel works in Documents.
fn mac(name: &str, before: &str, keeps: bool) -> Mac {
    let file = std::env::temp_dir().join(format!("hoomate-access-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    if !before.is_empty() {
        std::fs::write(&file, before).unwrap();
    }
    let (tx, eng) = mpsc::channel();
    let mut host = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000))
        .with_access(Access::new(HOME.into(), file.clone(), true, keeps));
    host.boot("laptop");
    let id = home(&host);
    host.change_channel(&id, |c| c.folder = DOCS.into());
    Mac { host, eng, file }
}

impl Mac {
    fn worker(&mut self, title: &str) -> String {
        let id = home(&self.host);
        call(
            &mut self.host,
            &self.eng,
            &id,
            "task_start",
            json!({"title": title, "brief": "Water the beds."}),
        );
        ids_of(&self.host, &[title])[0].clone()
    }

    fn ask_of(&self, id: &str) -> Ask {
        self.host.store.ws.task(id).unwrap().ask.clone().unwrap()
    }

    fn tries(&self) -> Vec<String> {
        self.eng
            .try_iter()
            .filter_map(|c| match c {
                EngineCmd::TryFolder { place, .. } => Some(place),
                _ => None,
            })
            .collect()
    }

    fn standing(&self) -> Standing {
        self.host.store.ws.workstation.as_ref().unwrap().folders[0].standing
    }
}

fn state(m: &Mac, id: &str) -> TaskState {
    m.host.store.ws.task(id).unwrap().state
}

#[test]
fn nothing_opens_a_guarded_folder_before_the_person_allows_it() {
    let mut m = mac("first", "", false);
    let id = m.worker("Beds");
    assert_eq!(state(&m, &id), TaskState::NeedsYou);
    let ask = m.ask_of(&id);
    assert!(ask.question.contains("open Documents"), "{}", ask.question);
    m.host.tick();
    // Neither a turn nor a try: each could show the system's question to nobody.
    assert!(m.eng.try_recv().is_err());
    assert_eq!(m.standing(), Standing::NotAsked);
    assert!(m.host.folder_refused(DOCS).is_some());

    m.host.client(ClientMessage::Answer {
        task_id: id.clone(),
        ask_id: ask.id,
        option_id: "allow".into(),
    });
    assert_eq!(m.tries(), ["Documents"]);
    m.host.place_tried("Documents", true);
    let brief = turn(&m.eng);
    assert_eq!(words(&brief), "Water the beds.");
    assert_eq!(state(&m, &id), TaskState::Working);
    assert_eq!(m.standing(), Standing::Allowed);
    // The next work there asks nothing.
    let next = m.worker("Hedge");
    assert_eq!(state(&m, &next), TaskState::Working);
    let _ = std::fs::remove_file(m.file);
}

#[test]
fn a_refused_folder_is_looked_at_again_and_the_work_goes_on() {
    let mut m = mac("refused", "", false);
    let id = m.worker("Beds");
    m.host.client(ClientMessage::AllowFolder {
        place: "Documents".into(),
    });
    assert_eq!(m.tries(), ["Documents"]);
    m.host.place_tried("Documents", false);
    assert!(m.ask_of(&id).detail.contains("System Settings"));
    assert_eq!(m.standing(), Standing::Refused);
    // The person turns it on in System Settings: the next look finds it.
    m.host.tick();
    assert_eq!(m.tries(), ["Documents"]);
    m.host.place_tried("Documents", true);
    assert_eq!(state(&m, &id), TaskState::Working);
    let _ = std::fs::remove_file(m.file);
}

#[test]
fn a_folder_taken_away_while_a_task_runs_stops_it_until_it_opens_again() {
    let before = format!(r#"{{"Documents":{{"allowed":true,"version":"{HOST_VERSION}"}}}}"#);
    let mut m = mac("taken", &before, false);
    let id = m.worker("Beds");
    assert_eq!(state(&m, &id), TaskState::Working);
    m.host.engine_event(EngineEvent::Started {
        task_id: id.clone(),
        session: session("s1", "th1"),
    });
    m.host.engine_event(EngineEvent::NoAccess {
        task_id: id.clone(),
        folder: DOCS.into(),
        ran: true,
    });
    assert_eq!(state(&m, &id), TaskState::NeedsYou);
    assert_eq!(m.standing(), Standing::Refused);
    // Words that come meanwhile go with it.
    let refused = m.host.client(ClientMessage::Reply {
        task_id: id.clone(),
        text: "Only the roses.".into(),
        attachments: vec![],
    });
    assert!(refused.is_none(), "{refused:?}");
    m.host.place_tried("Documents", true);
    let again = turn(&m.eng);
    assert_eq!(again.resume.as_deref(), Some("th1"));
    assert!(!again.prompt.contains("Water the") && again.prompt.contains("Only the roses."));
    let _ = std::fs::remove_file(m.file);
}

#[test]
fn an_update_loses_an_approval_only_without_a_certificate() {
    let before = r#"{"Documents":{"allowed":true,"version":"0.0.1"}}"#;
    let mut m = mac("update", before, false);
    let id = m.worker("Beds");
    assert_eq!(m.standing(), Standing::Lost);
    assert!(m.ask_of(&id).detail.contains("updated"));
    let mut m = mac("update-signed", before, true);
    let id = m.worker("Beds");
    assert_eq!(state(&m, &id), TaskState::Working);
    let _ = std::fs::remove_file(m.file);
}

#[test]
fn a_restart_of_the_host_keeps_the_work_waiting() {
    let mut m = mac("restart", "", false);
    let id = m.worker("Beds");
    assert!(m.host.at_rest());
    let (tx, eng) = mpsc::channel();
    let store = std::mem::replace(&mut m.host.store, Store::in_memory());
    let mut host = Host::new(store, tx, Box::new(Silent), Box::new(|| 1000))
        .with_access(Access::new(HOME.into(), m.file.clone(), true, false));
    host.boot("laptop");
    assert_eq!(host.store.ws.task(&id).unwrap().state, TaskState::NeedsYou);
    host.place_tried("Documents", true);
    assert_eq!(words(&turn(&eng)), "Water the beds.");
    let _ = std::fs::remove_file(m.file);
}

#[test]
fn a_stopped_task_waits_no_more() {
    let mut m = mac("stopped", "", false);
    let id = m.worker("Beds");
    m.host.client(ClientMessage::Stop {
        task_id: id.clone(),
    });
    m.host.tick();
    m.host.place_tried("Documents", true);
    assert!(!m.eng.try_iter().any(|c| matches!(c, EngineCmd::Turn(_))));
    assert_ne!(state(&m, &id), TaskState::Working);
    let _ = std::fs::remove_file(m.file);
}

#[test]
fn linux_asks_only_about_what_the_system_refuses() {
    let file = std::env::temp_dir().join(format!("hoomate-access-linux-{}", std::process::id()));
    let (tx, eng) = mpsc::channel();
    let mut host = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000))
        .with_access(Access::new("/home/me".into(), file.clone(), false, false));
    host.boot("laptop");
    let id = home(&host);
    host.change_channel(&id, |c| c.folder = "/home/me/Documents/garden".into());
    ask(&mut host, &id, "Hello");
    let first = turn(&eng);
    assert!(
        host.store
            .ws
            .workstation
            .as_ref()
            .unwrap()
            .folders
            .is_empty()
    );
    host.engine_event(EngineEvent::NoAccess {
        task_id: first.task_id.clone(),
        folder: first.folder.clone(),
        ran: false,
    });
    let asked = host.store.ws.channel(&id).unwrap().ask.clone().unwrap();
    assert!(
        asked
            .question
            .contains("can't open /home/me/Documents/garden")
    );
    assert!(!asked.detail.contains("macOS") && !asked.detail.contains("System Settings"));
    ask(&mut host, &id, "And the roses?");
    host.place_tried("/home/me/Documents/garden", true);
    let again = turn(&eng).prompt;
    assert!(again.starts_with(&first.prompt) && again.contains("And the roses?"));
    assert!(
        host.store
            .ws
            .workstation
            .as_ref()
            .unwrap()
            .folders
            .is_empty()
    );
    let _ = std::fs::remove_file(file);
}
