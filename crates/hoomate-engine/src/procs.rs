//! What a hoocode's commands do, as the system sees it. hoocode says when a command begins and
//! ends, and nothing in between: a build that takes twenty minutes and one that hangs look alike
//! from there. The system knows which one uses the computer. And when hoocode dies, its commands
//! go on without it: they are ended here.

use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};

/// One process: its parent, its group, and its computing time as the system writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Proc {
    parent: u32,
    group: u32,
    time: String,
}

/// The processes that one hoocode started, at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Procs(HashMap<u32, Proc>);

/// Every process of the system, or `None` when it won't say.
fn all() -> Option<HashMap<u32, Proc>> {
    let out = Command::new("ps")
        .args(["-axo", "pid=,ppid=,pgid=,time="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(parse(&String::from_utf8_lossy(&out.stdout)))
}

fn parse(text: &str) -> HashMap<u32, Proc> {
    text.lines()
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            let mut number = || words.next()?.parse::<u32>().ok();
            let (pid, parent, group) = (number()?, number()?, number()?);
            Some((
                pid,
                Proc {
                    parent,
                    group,
                    time: words.next()?.to_string(),
                },
            ))
        })
        .collect()
}

fn under(all: &HashMap<u32, Proc>, root: u32) -> Procs {
    let mut found = HashMap::new();
    let mut parents = HashSet::from([root]);
    loop {
        let before = found.len();
        for (pid, p) in all {
            if parents.contains(&p.parent) && *pid != root && !found.contains_key(pid) {
                found.insert(*pid, p.clone());
            }
        }
        if found.len() == before {
            return Procs(found);
        }
        parents.extend(found.keys());
    }
}

impl Procs {
    /// What runs under the process `root` now.
    pub fn under(root: u32) -> Option<Procs> {
        Some(under(&all()?, root))
    }

    /// Whether something was done between `before` and now: a process computed, or a new one began.
    pub fn moved_since(&self, before: &Procs) -> bool {
        self.0
            .iter()
            .any(|(pid, p)| before.0.get(pid).is_none_or(|b| b.time != p.time))
    }

    /// Ends what is left of them after their hoocode died. Only a command that hoocode gave a group
    /// of its own and that nobody else took over: never a process that the system reused a number
    /// for, and never this one's own group.
    pub fn end_orphans(&self) {
        let Some(now) = all() else { return };
        let mine = now.get(&std::process::id()).map(|p| p.group);
        for group in orphans(&self.0, &now, mine) {
            let _ = Command::new("kill")
                .args(["-TERM", "--", &format!("-{group}")])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn orphans(was: &HashMap<u32, Proc>, now: &HashMap<u32, Proc>, mine: Option<u32>) -> Vec<u32> {
    let mut groups: Vec<u32> = was
        .iter()
        .filter(|(pid, p)| {
            // The group's leader, still there, and left alone.
            p.group == **pid
                && p.group > 1
                && Some(p.group) != mine
                && now.get(pid).is_some_and(|n| {
                    n.group == p.group && n.parent != p.parent && !was.contains_key(&n.parent)
                })
        })
        .map(|(_, p)| p.group)
        .collect();
    groups.sort_unstable();
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = "  1  0  1 00:00:09
 50  1 50 00:01:00
 51 50 50 00:00:02
 60 51 60 00:00:00
 61 60 60   0:12.34
 70  1 70 00:00:00
bad line
";

    #[test]
    fn finds_what_a_hoocode_started() {
        let p = under(&parse(BEFORE), 51);
        let mut pids: Vec<_> = p.0.keys().copied().collect();
        pids.sort_unstable();
        assert_eq!(pids, [60, 61]);
    }

    #[test]
    fn computing_and_new_processes_are_work_and_waiting_is_not() {
        let before = under(&parse(BEFORE), 51);
        assert!(!before.moved_since(&before));
        let later = under(&parse(&BEFORE.replace("0:12.34", "0:12.90")), 51);
        assert!(later.moved_since(&before));
        let more = under(&parse(&format!("{BEFORE} 62 60 60 00:00:00\n")), 51);
        assert!(more.moved_since(&before));
        // One that ended is not: the event of the step says so.
        assert!(!before.moved_since(&more));
    }

    #[test]
    fn only_its_own_left_over_commands_are_ended() {
        let was = under(&parse(BEFORE), 51).0;
        // hoocode (51) died: its command (60) has the system as its parent now.
        let now = parse(
            &BEFORE
                .replace(" 51 50 50 00:00:02\n", "")
                .replace("60 51 60", "60 1 60"),
        );
        assert_eq!(orphans(&was, &now, Some(50)), [60]);
        assert!(orphans(&was, &now, Some(60)).is_empty());
        // The number belongs to another program by now.
        let reused = parse(&BEFORE.replace("60 51 60", "60 1 99"));
        assert!(orphans(&was, &reused, Some(50)).is_empty());
        // Still under its hoocode: leave it.
        assert!(orphans(&was, &parse(BEFORE), Some(50)).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_left_over_command_really_ends() {
        use std::os::unix::process::CommandExt;
        // A shell that starts a command in a group of its own, as hoocode does, and dies.
        let mut shell = Command::new("bash")
            .args(["-c", "set -m; sleep 300 & wait"])
            .process_group(0)
            .spawn()
            .unwrap();
        let mut procs = Procs::default();
        for _ in 0..50 {
            procs = Procs::under(shell.id()).unwrap();
            if !procs.0.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        let pid = *procs.0.keys().next().unwrap();
        shell.kill().unwrap();
        shell.wait().unwrap();
        procs.end_orphans();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let left = all().unwrap();
        // Nobody may collect it here, so it can still be listed as ended.
        let state = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&state.stdout).trim().to_string();
        assert!(
            !left.contains_key(&pid) || state.starts_with('Z'),
            "{state}"
        );
    }
}
