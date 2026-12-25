//! `hoomate`: run the host, pair devices, and use it from a terminal.

use std::io::Write;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hoomate_client::{Client, Pairing, Status};
use hoomate_core::sidebar::{self, NodeId, RowKind, SidebarState};
use hoomate_core::{Workspace, board};
use hoomate_engine::Engine;
use hoomate_engine::hoocode::HoocodeEngine;
use hoomate_engine::scripted::ScriptedEngine;
use hoomate_host::alert::{Alerts, NtfyAlerts};
use hoomate_host::coordinator::access::Access;
use hoomate_host::service::{self, Service};
use hoomate_host::store::Store;
use hoomate_host::{Host, Listen, MakeEngine, Paths, Workers, config, now_ms, token};
use hoomate_protocol::ClientMessage;

const HELP: &str = "\
hoomate: one person and a swarm of agents, on your own laptop.

Usage:
  hoomate host [--demo] [--listen ADDR]   run the host (the desktop app keeps it running for you)
  hoomate pair [--rotate]                 print the line that pairs a device
  hoomate channel add GROUP/NAME [--folder PATH] [--emoji E] [--description TEXT] [--group-emoji E]
                                          add a channel (the group is made when missing)
  hoomate ask [--channel NAME] [--file PATH]... TEXT...
                                          ask in General or a channel; a task starts for it
  hoomate chat TEXT...                    start a chat: an answer, no task
  hoomate add [--channel NAME] PATH...    add files to a channel's artefacts
  hoomate tree                            print the sidebar tree
  hoomate watch                           print the tree again on every change
  hoomate service [start|remove|print]    the host in the background: how it stands, set it up
                                          and start it, take it away, or print its unit
  hoomate version

Everything lives in ~/.hoomate (set HOOMATE_HOME to move it).
--demo runs a scripted worker instead of hoocode, to try the apps.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hoomate: {e}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<(), String> {
    let (cmd, rest) = args
        .split_first()
        .map(|(c, r)| (c.as_str(), r))
        .unwrap_or(("help", &[]));
    match cmd {
        "host" => host(rest),
        "pair" => pair(rest),
        "channel" => match rest.split_first() {
            Some((sub, rest)) if sub == "add" => channel_add(rest),
            _ => Err("usage: hoomate channel add GROUP/NAME [--folder PATH] [--emoji E] [--description TEXT] [--group-emoji E]".into()),
        },
        "ask" => ask(rest),
        "chat" => chat(rest),
        "add" => add(rest),
        "tree" => tree_cmd(false),
        "watch" => tree_cmd(true),
        "service" => service(rest),
        "version" | "--version" | "-V" => {
            println!("hoomate {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown command `{other}`; try `hoomate help`")),
    }
}

/// Splits `--flag value` options from the words.
struct Args {
    words: Vec<String>,
    opts: Vec<(String, Option<String>)>,
}

fn parse(args: &[String], with_value: &[&str], switches: &[&str]) -> Result<Args, String> {
    let mut out = Args {
        words: Vec::new(),
        opts: Vec::new(),
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--" {
            out.words.extend(it.by_ref().cloned());
        } else if with_value.contains(&a.as_str()) {
            let v = it.next().ok_or_else(|| format!("{a} needs a value"))?;
            out.opts.push((a.clone(), Some(v.clone())));
        } else if switches.contains(&a.as_str()) {
            out.opts.push((a.clone(), None));
        } else if a.starts_with("--") {
            return Err(format!("unknown option {a}"));
        } else {
            out.words.push(a.clone());
        }
    }
    Ok(out)
}

impl Args {
    fn get(&self, name: &str) -> Option<&str> {
        self.opts
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }
    /// Every value of an option given more than once, in order.
    fn all(&self, name: &str) -> Vec<&str> {
        self.opts
            .iter()
            .filter(|(n, _)| n == name)
            .filter_map(|(_, v)| v.as_deref())
            .collect()
    }
    fn has(&self, name: &str) -> bool {
        self.opts.iter().any(|(n, _)| n == name)
    }
}

fn paths() -> Result<Paths, String> {
    Paths::from_env().map_err(|e| e.to_string())
}

fn host(args: &[String]) -> Result<(), String> {
    let paths = paths()?;
    let _only = service::only_one(&paths).map_err(|e| e.to_string())?;
    let done = run_host(args, &paths);
    if let Err(why) = &done {
        // The app shows it: nobody reads the log of a service.
        service::note_error(&paths, Some(why));
    }
    done
}

fn run_host(args: &[String], paths: &Paths) -> Result<(), String> {
    let a = parse(args, &["--listen"], &["--demo"])?;
    let mut cfg = paths.load_config().map_err(|e| e.to_string())?;
    if let Some(l) = a.get("--listen") {
        cfg.listen = l.into();
    }
    hoomate_host::nobody_else(&cfg.listen).map_err(|e| e.to_string())?;
    let token = token::load_or_create(&paths.token()).map_err(|e| e.to_string())?;
    let store = Store::open(paths.state()).map_err(|e| e.to_string())?;
    let name = cfg.name.clone().unwrap_or_else(config::host_name);

    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let demo = a.has("--demo");
    let hoocode = cfg.hoocode.clone();
    let engine: MakeEngine = Box::new(move || -> Box<dyn Engine> {
        if demo {
            Box::new(ScriptedEngine::new(
                ev_tx.clone(),
                Duration::from_millis(1500),
            ))
        } else {
            Box::new(HoocodeEngine::new(&hoocode, ev_tx.clone()))
        }
    });
    // The ntfy server and topic are in Settings (config.json's old `ntfy` moves there once).
    let alerts: Box<dyn Alerts> = Box::new(NtfyAlerts);
    let mut host = Host::new(store, cmd_tx, alerts, Box::new(now_ms))
        .with_dirs(paths.channels(), paths.tasks())
        .with_settings_file(paths.settings(), cfg.ntfy.clone());
    if let Some(home) = std::env::var_os("HOME") {
        let mac = cfg!(target_os = "macos");
        let keeps = mac && service::keeps_approvals();
        host = host.with_access(Access::new(home.into(), paths.access(), mac, keeps));
    }
    host.boot(&name);

    hoomate_host::run(
        host,
        Listen {
            addr: cfg.listen.clone(),
            token,
            name,
        },
        Workers {
            engine,
            cmds: cmd_rx,
            events: ev_rx,
            newer: std::env::var_os(service::UNDER_SERVICE)
                .and_then(|_| std::env::current_exe().ok())
                .map(service::Newer::of),
        },
        |addr| {
            service::note_error(paths, None);
            eprintln!(
                "hoomate host: listening on {addr}{}; state in {}",
                if demo { " (demo worker)" } else { "" },
                paths.home.display()
            );
            eprintln!("hoomate host: run `hoomate pair` to pair a device");
        },
    )
    .map_err(|e| e.to_string())
}

/// The address devices should use: the listen address, or this laptop's Tailscale address when
/// the host listens on every interface.
fn reachable(listen: &str) -> String {
    let (ip, port) = listen.rsplit_once(':').unwrap_or((listen, "7466"));
    if (ip == "0.0.0.0" || ip == "[::]")
        && let Some(ts) = tailscale_ip()
    {
        return format!("{ts}:{port}");
    }
    listen.to_string()
}

fn tailscale_ip() -> Option<String> {
    let out = std::process::Command::new("tailscale")
        .args(["ip", "-4"])
        .output()
        .ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    s.lines()
        .next()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
}

fn pair(args: &[String]) -> Result<(), String> {
    let a = parse(args, &[], &["--rotate"])?;
    let paths = paths()?;
    let cfg = paths.load_config().map_err(|e| e.to_string())?;
    let token = if a.has("--rotate") {
        token::rotate(&paths.token())
    } else {
        token::load_or_create(&paths.token())
    }
    .map_err(|e| e.to_string())?;
    let addr = reachable(&cfg.listen);
    let line = format!("hoomate://{addr}?token={token}");
    println!("{line}");
    if addr.starts_with("127.") || addr.starts_with("localhost") {
        eprintln!(
            "\nThe host listens on {addr}, which only this laptop can reach. To pair your phone, \
             set \"listen\" in {} to this laptop's Tailscale address (or 0.0.0.0:7466) and \
             restart the host.",
            paths.config().display()
        );
    }
    if a.has("--rotate") {
        eprintln!("Restart the host: devices paired with the old line will be refused.");
    }
    Ok(())
}

/// A client on this laptop, connected and caught up.
fn local_client() -> Result<Client, String> {
    let paths = paths()?;
    let cfg = paths.load_config().map_err(|e| e.to_string())?;
    let token = token::load_or_create(&paths.token()).map_err(|e| e.to_string())?;
    let addr = cfg.on_this_machine();
    let pairing =
        Pairing::parse(&format!("hoomate://{addr}?token={token}")).map_err(|e| e.to_string())?;
    let client = Client::start(
        pairing,
        format!("hoomate-cli {}", env!("CARGO_PKG_VERSION")),
        Box::new(|_| {}),
    );
    let start = Instant::now();
    loop {
        match client.status() {
            Status::Connected { .. } if client.workspace().workstation.is_some() => {
                return Ok(client);
            }
            Status::Refused { reason } => return Err(reason),
            Status::Offline { reason } if start.elapsed() > Duration::from_secs(3) => {
                return Err(format!("{reason} (start it with `hoomate service start`)"));
            }
            _ if start.elapsed() > Duration::from_secs(10) => {
                return Err("the host did not answer".into());
            }
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn send_and_close(client: Client, m: ClientMessage) -> Result<(), String> {
    client.send(&m).map_err(|e| e.to_string())?;
    // Give the host a moment to read before the socket closes.
    std::thread::sleep(Duration::from_millis(150));
    client.stop();
    Ok(())
}

fn channel_add(args: &[String]) -> Result<(), String> {
    let a = parse(
        args,
        &["--folder", "--emoji", "--description", "--group-emoji"],
        &[],
    )?;
    let [path] = a.words.as_slice() else {
        return Err("usage: hoomate channel add GROUP/NAME [--folder PATH] [--emoji E] [--description TEXT] [--group-emoji E]".into());
    };
    let Some((group, name)) = path.split_once('/') else {
        return Err("name the group too, like Personal/Garden plan".into());
    };
    let folder = a.get("--folder").map(|f| {
        let p = std::path::Path::new(f);
        if p.is_relative() && !f.starts_with('~') {
            std::env::current_dir()
                .map(|d| d.join(p))
                .unwrap_or_else(|_| p.into())
                .to_string_lossy()
                .into_owned()
        } else {
            f.to_string()
        }
    });
    let client = local_client()?;
    send_and_close(
        client,
        ClientMessage::AddChannel {
            group: group.trim().into(),
            name: name.trim().into(),
            folder,
            emoji: a.get("--emoji").unwrap_or_default().trim().into(),
            description: a.get("--description").unwrap_or_default().trim().into(),
            group_emoji: a.get("--group-emoji").unwrap_or_default().trim().into(),
            group_id: None,
        },
    )?;
    println!("Added {}/{}.", group.trim(), name.trim());
    Ok(())
}

/// The files on disk, as the wire carries them.
fn read_files(paths: &[&str]) -> Result<Vec<hoomate_protocol::Attachment>, String> {
    paths
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            let name = std::path::Path::new(path)
                .file_name()
                .map_or("file".into(), |n| n.to_string_lossy());
            Ok(hoomate_core::attach::attachment(&name, &bytes))
        })
        .collect()
}

/// The channel of that name, or General.
fn channel_named(ws: &Workspace, name: Option<&str>) -> Result<String, String> {
    match name {
        None => Ok(ws.home().ok_or("there is no channel yet")?.id.clone()),
        Some(name) => ws
            .channels
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
            .map(|c| c.id.clone())
            .ok_or_else(|| format!("no channel named {name}")),
    }
}

fn chat(args: &[String]) -> Result<(), String> {
    let text = parse(args, &[], &[])?.words.join(" ");
    if text.trim().is_empty() {
        return Err("usage: hoomate chat TEXT...".into());
    }
    let moment = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    send_and_close(
        local_client()?,
        ClientMessage::NewChat {
            chat_id: hoomate_core::nav::new_chat_id(moment),
            text,
            attachments: Vec::new(),
        },
    )?;
    println!("Asked. The answer comes in the app, in Chat.");
    Ok(())
}

fn add(args: &[String]) -> Result<(), String> {
    let a = parse(args, &["--channel"], &[])?;
    let paths: Vec<&str> = a.words.iter().map(String::as_str).collect();
    if paths.is_empty() {
        return Err("usage: hoomate add [--channel NAME] PATH...".into());
    }
    let files = read_files(&paths)?;
    let client = local_client()?;
    let channel_id = channel_named(&client.workspace(), a.get("--channel"))?;
    send_and_close(client, ClientMessage::AddArtefacts { channel_id, files })?;
    println!("Added.");
    Ok(())
}

fn ask(args: &[String]) -> Result<(), String> {
    let a = parse(args, &["--channel", "--file"], &[])?;
    let text = a.words.join(" ");
    let files: Vec<&str> = a.all("--file");
    if text.trim().is_empty() && files.is_empty() {
        return Err("usage: hoomate ask [--channel NAME] [--file PATH]... TEXT...".into());
    }
    let attachments = read_files(&files)?;
    let client = local_client()?;
    let channel = channel_named(&client.workspace(), a.get("--channel"))?;
    send_and_close(
        client,
        ClientMessage::Ask {
            attachments,
            channel_id: channel,
            text,
            task_id: None,
            mode: hoomate_protocol::AskMode::Auto,
        },
    )?;
    println!("Asked. Follow it with `hoomate watch` or in the app.");
    Ok(())
}

fn tree_text(ws: &Workspace) -> String {
    let st = SidebarState::default();
    let host = ws
        .workstation
        .as_ref()
        .map(|w| w.name.as_str())
        .unwrap_or("hoomate");
    let mut lines = vec![format!("{host}  ({} need you)", ws.needs_you())];
    for row in sidebar::rows(ws, &st) {
        let waits = match row.waits {
            0 => String::new(),
            n => format!("  ({n})"),
        };
        let emoji = match row.kind {
            RowKind::Task(mark) => board::mark_emoji(mark),
            _ => &row.emoji,
        };
        let space = if emoji.is_empty() { "" } else { " " };
        let indent = "  ".repeat(row.depth as usize);
        lines.push(format!("{indent}{emoji}{space}{}{waits}", row.label));
        if let NodeId::Task(id) = &row.id
            && let Some(t) = ws.task(id)
            && t.ask.is_some()
        {
            lines.push(format!("{indent}  ↳ {}", board::line(ws, t)));
        }
    }
    let chats = ws.chats();
    if !chats.is_empty() {
        lines.push("Chats".into());
        lines.extend(chats.iter().map(|c| format!("  {}", c.name)));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn print_tree(ws: &Workspace) {
    // `hoomate tree | head -1` closes the pipe early: that is no failure.
    let _ = std::io::stdout().write_all(tree_text(ws).as_bytes());
}

fn tree_cmd(watch: bool) -> Result<(), String> {
    let client = local_client()?;
    print_tree(&client.workspace());
    if !watch {
        client.stop();
        return Ok(());
    }
    let mut last = client.workspace().rev;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let ws = client.workspace();
        if ws.rev != last {
            last = ws.rev;
            println!();
            print_tree(&ws);
        }
    }
}

/// The host as a background service of this machine. With `--json` the answer is one line for the
/// desktop app.
fn service(args: &[String]) -> Result<(), String> {
    let a = parse(args, &[], &["--json"])?;
    let paths = paths()?;
    let here = Service::here().map_err(|e| e.to_string())?;
    let mut run = service::command;
    let report = match a.words.first().map(String::as_str) {
        None | Some("status") => here.status(&paths),
        Some("start") => here.start(&paths, &mut run),
        Some("remove") => {
            here.remove(&mut run).map_err(|e| e.to_string())?;
            println!("hoomate no longer runs in the background. ~/.hoomate stays as it is.");
            return Ok(());
        }
        Some("print") => {
            eprintln!("{}:", here.file().display());
            print!("{}", here.text());
            return Ok(());
        }
        Some(other) => return Err(format!("unknown command `service {other}`")),
    };
    if a.has("--json") {
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!(
        "{}",
        match (report.running, report.installed) {
            (true, true) => "hoomate runs in the background, and starts by itself.",
            (true, false) => "hoomate runs, but nothing starts it again after a restart.",
            (false, _) => "hoomate isn't running.",
        }
    );
    if report.why.is_empty() || report.running {
        return Ok(());
    }
    Err(report.why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn options_and_words() {
        let a = parse(
            &s(&[
                "Personal/Garden",
                "--folder",
                "~/x",
                "--",
                "--not-an-option",
            ]),
            &["--folder"],
            &[],
        )
        .unwrap();
        assert_eq!(a.words, s(&["Personal/Garden", "--not-an-option"]));
        assert_eq!(a.get("--folder"), Some("~/x"));
        assert!(parse(&s(&["--folder"]), &["--folder"], &[]).is_err());
        assert!(parse(&s(&["--nope"]), &[], &[]).is_err());
        assert!(
            parse(&s(&["--demo"]), &[], &["--demo"])
                .unwrap()
                .has("--demo")
        );
    }

    #[test]
    fn a_repeated_option_keeps_every_value() {
        let a = parse(
            &s(&["--file", "a.pdf", "look", "--file", "b.png"]),
            &["--file"],
            &[],
        )
        .unwrap();
        assert_eq!(a.all("--file"), vec!["a.pdf", "b.png"]);
        assert_eq!(a.words, s(&["look"]));
    }

    #[test]
    fn unknown_commands_fail() {
        assert!(dispatch(&s(&["frobnicate"])).is_err());
        assert!(dispatch(&s(&["channel", "remove"])).is_err());
    }
}
