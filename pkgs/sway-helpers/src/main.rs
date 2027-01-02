//! sway-helpers: small additions to sway, in one process.
//!
//!   group-drag   Super+Shift+drag moves a whole tab group
//!   app-group    related apps join one tabbed group when they open
//!   group-end    a tab group left with one window ends (10s later if moved)
//!   master-stack new windows go into a master and stack, or dwindle
//!                (runs in app-group's thread)
//!   attention    XWayland attention requests are counted in the title
//!   steam-rpc    the Steam game running shown as Discord Rich Presence
//!
//! Each runs in its own thread, restarted with backoff if it panics.
//!
//! `sway-helpers master` and `sway-helpers rotate` (Super+Ctrl+k/j) instead
//! make the focused window the master, or move every window one place on,
//! and exit; `sway-helpers group` (Super+g) groups the focused window with
//! what's beside it, or splits its group up in the layout in use;
//! `sway-helpers tab-split [--group NAME=APP,APP...]... [--music APP,APP...]`
//! (Super+Ctrl+g) puts a music player and chats side by side in one tab,
//! or takes them back out.
//!
//! Usage: sway-helpers [--group NAME=APP,APP...]... [--title-suffix TEXT]
//!                     [--steam-game STEAM_ID=DISCORD_ID]...
//!                     [--no-group-drag] [--no-app-group] [--no-group-end]
//!                     [--no-master-stack] [--no-attention] [--no-steam-rpc]

mod app_group;
mod attention;
mod group_drag;
mod group_end;
mod ipc;
mod json;
mod master_stack;
mod steam_rpc;
mod tab_split;
mod x11;

use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::process::exit;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

extern "C" {
    // glibc
    fn malloc_trim(pad: usize) -> i32;
    fn mallopt(param: i32, value: i32) -> i32;
}

const M_ARENA_MAX: i32 = -8;

/// Gives freed heap memory back to the system (after reading a tree).
pub fn trim() {
    unsafe {
        malloc_trim(0);
    }
}

/// Ends the whole program; systemd starts it again.
pub fn die(feature: &str, msg: &str) -> ! {
    eprintln!("{feature}: {msg}");
    exit(1)
}

/// $XDG_STATE_HOME/<rel>, for the flag files the toggles create.
pub fn state_file(rel: &str) -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local/state")
        });
    base.join(rel)
}

pub struct Config {
    pub groups: Vec<(String, Vec<String>)>, // name -> lower-cased apps
    pub title_suffix: String,
    pub app_group: bool,
    pub master_stack: bool,
    pub steam_games: Vec<(u32, String)>, // steam id -> discord app id
}

/// Small stacks: nothing here recurses deeper than sway's tree.
pub const STACK: usize = 256 * 1024;

/// Runs `feature` in its own thread, starting it again if it panics.
fn supervise(name: &'static str, cfg: Arc<Config>, feature: fn(&Config)) {
    thread::Builder::new()
        .name(name.into())
        .stack_size(STACK)
        .spawn(move || {
            let mut wait = Duration::from_secs(1);
            loop {
                let started = Instant::now();
                match panic::catch_unwind(AssertUnwindSafe(|| feature(&cfg))) {
                    Ok(()) => return,
                    Err(_) => {
                        // the panic message was already printed
                        if started.elapsed() > Duration::from_secs(60) {
                            wait = Duration::from_secs(1);
                        }
                        eprintln!("{name}: restarting in {}s", wait.as_secs());
                        thread::sleep(wait);
                        wait = (wait * 2).min(Duration::from_secs(30));
                    }
                }
            }
        })
        .unwrap_or_else(|e| die(name, &format!("can't start thread: {e}")));
}

/// NAME=APP,APP... as a group: its name and lower-cased apps.
fn parse_group(g: &str) -> (String, Vec<String>) {
    let (name, list) = g
        .split_once('=')
        .filter(|(n, l)| !n.is_empty() && !l.is_empty())
        .unwrap_or_else(|| usage(&format!("bad group {g:?}, expected NAME=APP,APP...")));
    let apps = list
        .split(',')
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    (name.to_string(), apps)
}

/// APP,APP... as lower-cased app ids.
fn parse_apps(list: &str) -> Vec<String> {
    list.split(',').map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).collect()
}

fn usage(msg: &str) -> ! {
    eprintln!("sway-helpers: {msg}");
    eprintln!("usage: sway-helpers [--group NAME=APP,APP...]... [--title-suffix TEXT]");
    eprintln!("                    [--steam-game STEAM_ID=DISCORD_ID]...");
    eprintln!("                    [--no-group-drag] [--no-app-group] [--no-group-end]");
    eprintln!("                    [--no-master-stack] [--no-attention] [--no-steam-rpc]");
    exit(2)
}

fn main() {
    // one malloc arena for all threads: they're idle nearly all the time,
    // and an arena each would keep more memory around
    unsafe {
        mallopt(M_ARENA_MAX, 1);
    }

    let mut cfg = Config {
        groups: Vec::new(),
        title_suffix: String::new(),
        app_group: true,
        master_stack: true,
        steam_games: Vec::new(),
    };
    let (mut drag, mut group, mut end, mut beside, mut attention, mut steam) = (true, true, true, true, true, true);
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "tab-split") {
        args.next();
        let (mut groups, mut music) = (Vec::new(), Vec::new());
        while let Some(a) = args.next() {
            match a.as_str() {
                "--group" => groups.push(parse_group(&args.next().unwrap_or_else(|| usage("--group needs NAME=APP,APP...")))),
                "--music" => music.extend(parse_apps(&args.next().unwrap_or_else(|| usage("--music needs APP,APP...")))),
                other => usage(&format!("unknown argument {other:?}")),
            }
        }
        let mut sway = ipc::Sway::connect("tab-split");
        let root = sway.tree();
        let plan = tab_split::plan(&root, &groups, &music);
        drop(root);
        if let Some(plan) = plan {
            tab_split::run(&mut sway, plan);
        }
        return;
    }
    if let Some(one) = args.peek().filter(|a| matches!(a.as_str(), "master" | "rotate" | "group")).cloned() {
        let mut sway = ipc::Sway::connect("sway-helpers");
        let root = sway.tree();
        let c = match one.as_str() {
            "master" => master_stack::make_master(&root),
            "rotate" => master_stack::rotate(&root),
            _ => Some(master_stack::group(&root, master_stack::dwindle_mode())),
        };
        if let Some(c) = c {
            sway.run(&c);
        }
        return;
    }
    while let Some(a) = args.next() {
        match a.as_str() {
            "--group" => {
                let g = args.next().unwrap_or_else(|| usage("--group needs NAME=APP,APP..."));
                cfg.groups.push(parse_group(&g));
            }
            "--steam-game" => {
                let g = args.next().unwrap_or_else(|| usage("--steam-game needs STEAM_ID=DISCORD_ID"));
                let pair = g.split_once('=').and_then(|(s, d)| {
                    let s = s.parse::<u32>().ok()?;
                    (!d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then(|| (s, d.to_string()))
                });
                cfg.steam_games
                    .push(pair.unwrap_or_else(|| usage(&format!("bad steam game {g:?}, expected STEAM_ID=DISCORD_ID"))));
            }
            "--title-suffix" => {
                cfg.title_suffix = args.next().unwrap_or_else(|| usage("--title-suffix needs a value"));
            }
            "--no-group-drag" => drag = false,
            "--no-app-group" => group = false,
            "--no-group-end" => end = false,
            "--no-master-stack" => beside = false,
            "--no-attention" => attention = false,
            "--no-steam-rpc" => steam = false,
            other => usage(&format!("unknown argument {other:?}")),
        }
    }
    if cfg.groups.is_empty() {
        group = false;
    }
    if !(drag || group || end || beside || attention || steam) {
        usage("nothing to do");
    }
    cfg.app_group = group;
    cfg.master_stack = beside;

    let cfg = Arc::new(cfg);
    if drag {
        supervise("group-drag", cfg.clone(), group_drag::run);
    }
    if group || beside {
        supervise("app-group", cfg.clone(), app_group::run);
    }
    if end {
        supervise("group-end", cfg.clone(), group_end::run);
    }
    if attention {
        supervise("attention", cfg.clone(), attention::run);
    }
    if steam {
        supervise("steam-rpc", cfg.clone(), steam_rpc::run);
    }
    // the features end the program themselves if sway goes away
    loop {
        thread::park();
    }
}
