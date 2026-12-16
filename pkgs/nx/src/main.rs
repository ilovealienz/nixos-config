//! nx: the nx commands in one menu, each with its options to fill in.
//! Enter runs the pick in this terminal; `nx <name> [args]` runs one
//! directly.
//!
//! Usage: nx [--commands FILE] [--colors FILE]   the menu
//!        nx NAME [ARGS...]                      run a command
//!        nx --list                              the commands
//!        nx --complete                          name:description, for zsh

mod manifest;
mod ui;

use nxtui::{fuzzy, theme};
use manifest::Command;
use ratatui::style::Color;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use theme::Palette;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |flag: &str| {
        let i = args.iter().position(|a| a == flag)?;
        let v = args.get(i + 1).cloned();
        args.drain(i..(i + 2).min(args.len()));
        v
    };
    let (commands, colors) = (take("--commands"), take("--colors"));
    let cmds = match commands.as_deref().map(std::fs::read_to_string) {
        Some(Ok(t)) => manifest::parse(&t).unwrap_or_else(|e| die(&format!("bad command list: {e}"))),
        Some(Err(e)) => die(&format!("no command list: {e}")),
        None => die("no command list (--commands FILE)"),
    };
    let pal = colors
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| Palette::from_json(&t))
        .unwrap_or_default();

    match args.first().map(String::as_str) {
        Some("--complete") => {
            for c in &cmds {
                println!("{}:{}", c.name, c.desc);
            }
        }
        Some("--list" | "--help" | "-h") => print!("{}", listing(&cmds)),
        Some(name) => {
            let Some(c) = cmds.iter().find(|c| c.name == name) else {
                // a typo, or the old name (nxnewhost: nx host)
                let bare = name.strip_prefix("nx").unwrap_or(name);
                let old = |c: &Command| c.program.rsplit('/').next() == Some(name);
                let near = cmds
                    .iter()
                    .map(|c| {
                        let d = if old(c) { 0 } else { distance(bare, &c.name).min(distance(name, &c.name)) };
                        (d, &c.name)
                    })
                    .min()
                    // short names only one letter off, or everything is "near"
                    .filter(|(d, _)| *d <= if bare.chars().count() <= 4 { 1 } else { 2 })
                    .map(|(_, n)| format!(": nx {n}?"))
                    .unwrap_or_default();
                eprintln!("nx: no command {name}{near} (nx --list shows them)");
                std::process::exit(2);
            };
            run(c, args[1..].to_vec(), None);
        }
        None => {
            let recent = load_recent();
            let mut app = ui::App::new(cmds, recent, pal.clone());
            let mut term = ratatui::init();
            let result = app.run(&mut term);
            ratatui::restore();
            if let Err(e) = result {
                die(&e.to_string());
            }
            if let Some(i) = app.chosen {
                let c = &app.cmds[i];
                run(c, c.args(), Some(&pal));
            }
        }
    }
}

fn die(msg: &str) -> ! {
    eprintln!("nx: {msg}");
    std::process::exit(1);
}

/// the commands by group, for --list and a wrong name
fn listing(cmds: &[Command]) -> String {
    let w = cmds.iter().map(|c| c.name.len()).max().unwrap_or(0);
    let mut out = String::from("nx: pick a command, or nx <name> [args]\n");
    let mut group = None;
    for c in cmds {
        if group != Some(&c.group) {
            out.push_str(&format!("\n{}\n", c.group));
            group = Some(&c.group);
        }
        out.push_str(&format!("  {:<w$}  {}\n", c.name, c.desc));
    }
    out
}

/// says what runs (when picked in the menu), then becomes it
fn run(c: &Command, args: Vec<String>, shown: Option<&Palette>) -> ! {
    remember(&c.name);
    if let Some(p) = shown {
        let mut line = format!("nx {}", c.name);
        for a in &args {
            line.push(' ');
            line.push_str(&manifest::quote(a));
        }
        println!("{} {}", paint("›", p.accent), paint(&line, p.muted));
    }
    let err = std::process::Command::new(&c.program).args(&args).exec();
    die(&format!("couldn't start {}: {err}", c.program));
}

/// `s` in a theme colour (as is without the theme)
fn paint(s: &str, c: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("\x1b[38;2;{r};{g};{b}m{s}\x1b[0m"),
        _ => s.to_string(),
    }
}

/// how many letters to change, add or drop to make `a` into `b`
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != b[j])).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

fn recent_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("nx").join("recent"))
}

fn load_recent() -> Vec<String> {
    recent_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

/// the last few commands run, newest first
fn remember(name: &str) {
    let Some(f) = recent_file() else { return };
    let list = push_recent(load_recent(), name);
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(f, list.join("\n") + "\n");
}

fn push_recent(mut list: Vec<String>, name: &str) -> Vec<String> {
    list.retain(|n| n != name);
    list.insert(0, name.to_string());
    list.truncate(4);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_keeps_four_newest_first() {
        let l = push_recent(vec!["a".into(), "b".into(), "c".into(), "d".into()], "c");
        assert_eq!(l, ["c", "a", "b", "d"]);
        assert_eq!(push_recent(l, "e"), ["e", "c", "a", "b"]);
    }

    #[test]
    fn counts_edits() {
        assert_eq!(distance("pushh", "push"), 1);
        assert_eq!(distance("rebiuld", "rebuild"), 2);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("host", "host"), 0);
    }

    #[test]
    fn lists_by_group() {
        let l = listing(&manifest::tests::sample());
        assert!(l.contains("\ndaily\n  rebuild    Rebuild and switch\n"), "{l}");
        assert!(l.contains("\nsetup\n  host "), "{l}");
    }
}
