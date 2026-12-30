//! audio-ui: the Super+Shift+A audio picker, a row of devices per group.
//!
//! Usage: audio-ui --config FILE [--frame] [--list] [--select N] [--note TEXT] < ITEMS
//!   FILE: msqu's config ("color NAME HEX" lines)
//!   ITEMS: "GROUP<tab>LABEL<tab>FLAGS" lines; consecutive lines with the
//!   same GROUP share a row under that title (an empty GROUP: no title).
//!   FLAGS: "cur" (in use), "muted", "noise" (noise filter on)
//!   N: the item that starts selected
//!   TEXT: a line above the rows (what's in use)
//!   --list: one item per line instead (Up/Down), only Enter and Esc
//!
//! Prints what was chosen, by item number: "pick N", "hide N", "reset N",
//! "noise N" or "rename N NAME". Esc prints nothing and exits 1.

use msqu_ui::{model, term};
use term::{BOLD, Key, Pal, RESET, cut, width};

/// longest label shown in a cell
const CELL: usize = 28;

struct Item {
    label: String,
    cur: bool,
    muted: bool,
    noise: bool,
}

struct Group {
    title: String,
    items: Vec<usize>,
}

struct Ui {
    items: Vec<Item>,
    groups: Vec<Group>,
    /// (group, position in it)
    at: (usize, usize),
    /// typing a new name for the selected item
    naming: Option<String>,
    note: String,
    list: bool,
}

fn parse(input: &str) -> (Vec<Item>, Vec<Group>) {
    let mut items = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    for line in input.lines().filter(|l| !l.trim().is_empty()) {
        let mut f = line.splitn(3, '\t');
        let group = f.next().unwrap_or("").to_string();
        let label = f.next().unwrap_or("").to_string();
        let flags: Vec<&str> = f.next().unwrap_or("").split(',').collect();
        if groups.last().is_none_or(|g| g.title != group) {
            groups.push(Group { title: group, items: Vec::new() });
        }
        groups.last_mut().unwrap().items.push(items.len());
        items.push(Item {
            label,
            cur: flags.contains(&"cur"),
            muted: flags.contains(&"muted"),
            noise: flags.contains(&"noise"),
        });
    }
    (items, groups)
}

/// --list: a group per item, titled by the first of each
fn one_per_line(groups: Vec<Group>) -> Vec<Group> {
    groups
        .into_iter()
        .flat_map(|g| {
            let title = g.title;
            g.items.into_iter().enumerate().map(move |(i, n)| Group {
                title: if i == 0 { title.clone() } else { String::new() },
                items: vec![n],
            })
        })
        .collect()
}

impl Ui {
    fn selected(&self) -> usize {
        self.groups[self.at.0].items[self.at.1]
    }

    fn select(&mut self, n: usize) {
        for (g, group) in self.groups.iter().enumerate() {
            if let Some(i) = group.items.iter().position(|&x| x == n) {
                self.at = (g, i);
            }
        }
    }

    fn up(&mut self) {
        if self.at.0 > 0 {
            self.at.0 -= 1;
            self.at.1 = self.at.1.min(self.groups[self.at.0].items.len() - 1);
        }
    }

    fn down(&mut self) {
        if self.at.0 + 1 < self.groups.len() {
            self.at.0 += 1;
            self.at.1 = self.at.1.min(self.groups[self.at.0].items.len() - 1);
        }
    }

    /// through every item, row by row (Tab, Shift+Tab)
    fn step(&mut self, forward: bool) {
        let n = self.selected();
        let order: Vec<usize> = self.groups.iter().flat_map(|g| g.items.iter().copied()).collect();
        let at = order.iter().position(|&x| x == n).unwrap_or(0);
        let next = if forward { (at + 1) % order.len() } else { (at + order.len() - 1) % order.len() };
        self.select(order[next]);
    }

    fn draw(&self, p: &Pal, frame: bool) {
        let (rows, cols) = term::size();
        let inner = cols.saturating_sub(4).max(10);
        let mut b = format!("{}\x1b[2J", p.bg);
        let mut lines: Vec<String> = Vec::new();
        if !self.note.is_empty() {
            lines.push(format!("{}{}", p.bright, cut(&self.note, inner)));
            lines.push(String::new());
        }
        for (g, group) in self.groups.iter().enumerate() {
            if !group.title.is_empty() {
                lines.push(format!("{}{BOLD}{}{RESET}{}", p.muted, group.title, p.bg));
            }
            // cells, wrapped onto more lines if the row is too wide
            let mut line = String::new();
            let mut used = 0;
            for (i, &n) in group.items.iter().enumerate() {
                let it = &self.items[n];
                let mark = if it.cur { "● " } else { "" };
                let name = cut(&it.label, CELL);
                let tag = if it.muted { " muted" } else { "" };
                let ntag = if it.noise { " filter" } else { "" };
                let w = width(mark) + width(&name) + width(tag) + width(ntag) + 2;
                if used > 0 && used + 1 + w > inner {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                }
                if used > 0 {
                    line.push(' ');
                    used += 1;
                }
                let sel = (g, i) == self.at;
                let (on, text) = if sel { (p.surface_bg.as_str(), p.bright.as_str()) } else { ("", p.fg.as_str()) };
                let markc = if it.cur { p.accent.as_str() } else { text };
                line += &format!("{on} {markc}{mark}{text}{}{name}", if sel { BOLD } else { "" });
                if it.muted {
                    line += &format!("{}{tag}", p.red);
                }
                if it.noise {
                    line += &format!("{}{ntag}", p.green);
                }
                line += &format!(" {RESET}{}", p.bg);
                used += w;
            }
            lines.push(line);
            if !self.list || g + 1 == self.groups.len() {
                lines.push(String::new());
            }
        }
        let hint = match &self.naming {
            None if self.list => format!("{}enter: choose · esc: back", p.muted),
            Some(name) => format!("{}new name: {}{name}{}▏ {}enter: save · esc: cancel", p.fg, p.bright, p.accent, p.muted),
            None => format!("{}{}", p.muted, cut("enter: switch/mute · n noise filter · r rename · h hide · x reset name", inner)),
        };
        lines.push(hint);

        let top = if frame { 2 } else { 1 };
        for (r, l) in lines.iter().enumerate() {
            if top + r > rows.saturating_sub(if frame { 1 } else { 0 }) {
                break;
            }
            b += &format!("\x1b[{};3H{l}", top + r);
        }
        if frame {
            b += &term::frame(&p.accent, rows, cols);
        }
        b += RESET;
        term::out(&b);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut config, mut frame, mut select, mut note, mut list) = (String::new(), false, 0usize, String::new(), false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config = args.next().unwrap_or_default(),
            "--frame" => frame = true,
            "--select" => select = args.next().and_then(|n| n.parse().ok()).unwrap_or(0),
            "--note" => note = args.next().unwrap_or_default(),
            "--list" => list = true,
            _ => {
                eprintln!("usage: audio-ui --config FILE [--frame] [--list] [--select N] [--note TEXT] < ITEMS");
                std::process::exit(2);
            }
        }
    }
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let (items, mut groups) = parse(&input);
    if list {
        groups = one_per_line(groups);
    }
    if items.is_empty() {
        std::process::exit(1);
    }
    // stdin is the list and stdout the answer, so keys and drawing go
    // through the terminal itself
    let tty = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").unwrap_or_else(|e| {
        eprintln!("audio-ui: no terminal: {e}");
        std::process::exit(1);
    });
    let fd = std::os::fd::AsRawFd::as_raw_fd(&tty);
    let answer = unsafe { libc::dup(1) };
    unsafe {
        libc::dup2(fd, 0);
        libc::dup2(fd, 1);
    }

    let cfg = model::parse_config(&std::fs::read_to_string(&config).unwrap_or_default());
    let pal = Pal::new(&cfg.colors);
    let mut ui = Ui { items, groups, at: (0, 0), naming: None, note, list };
    ui.select(select.min(ui.items.len() - 1));

    let raw = term::Raw::enter().unwrap_or_else(|e| {
        eprintln!("audio-ui: {e}");
        std::process::exit(1);
    });
    let mut result: Option<String> = None;
    ui.draw(&pal, frame);
    'outer: loop {
        let keys = term::keys(1000);
        if keys.is_empty() {
            if term::resized() {
                ui.draw(&pal, frame);
            }
            continue;
        }
        for k in keys {
            if k == Key::Quit {
                break 'outer;
            }
            let n = ui.selected();
            if let Some(name) = ui.naming.as_mut() {
                match k {
                    Key::Esc => ui.naming = None,
                    Key::Enter => {
                        let name = name.trim().to_string();
                        if !name.is_empty() {
                            result = Some(format!("rename {n} {name}"));
                            break 'outer;
                        }
                        ui.naming = None;
                    }
                    Key::Backspace => {
                        name.pop();
                    }
                    Key::CtrlU => name.clear(),
                    Key::Char(c) if c != '\t' => name.push(c),
                    _ => {}
                }
                continue;
            }
            match k {
                Key::Esc | Key::Char('q') => break 'outer,
                Key::Left => ui.at.1 = ui.at.1.saturating_sub(1),
                Key::Right => ui.at.1 = (ui.at.1 + 1).min(ui.groups[ui.at.0].items.len() - 1),
                Key::Up => ui.up(),
                Key::Down => ui.down(),
                Key::Tab => ui.step(true),
                Key::BackTab => ui.step(false),
                Key::Home => ui.at.1 = 0,
                Key::End => ui.at.1 = ui.groups[ui.at.0].items.len() - 1,
                Key::Enter => {
                    result = Some(format!("pick {n}"));
                    break 'outer;
                }
                _ if ui.list && !matches!(k, Key::Up | Key::Down | Key::Tab | Key::BackTab) => {}
                Key::Char('h') | Key::Delete => {
                    result = Some(format!("hide {n}"));
                    break 'outer;
                }
                Key::Char('x') => {
                    result = Some(format!("reset {n}"));
                    break 'outer;
                }
                Key::Char('n') => {
                    result = Some(format!("noise {n}"));
                    break 'outer;
                }
                Key::Char('r') => ui.naming = Some(String::new()),
                _ => {}
            }
        }
        ui.draw(&pal, frame);
    }
    drop(raw);
    unsafe { libc::dup2(answer, 1) };
    match result {
        Some(r) => println!("{r}"),
        None => std::process::exit(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui(input: &str) -> Ui {
        let (items, groups) = parse(input);
        Ui { items, groups, at: (0, 0), naming: None, note: String::new(), list: false }
    }

    #[test]
    fn groups_and_moves() {
        let mut u = ui("output\tSpeakers\tcur\noutput\tHeadphones\t\noutput\tHDMI\t\n\
                        input\tYeti\tcur,muted\ninput\tCam\t\n\tshow hidden (1)\t\n");
        assert_eq!(u.groups.len(), 3);
        assert!(u.items[3].cur && u.items[3].muted && !u.items[3].noise);
        u.select(2);
        assert_eq!(u.at, (0, 2));
        u.down();
        assert_eq!((u.at, u.selected()), ((1, 1), 4));
        u.down();
        assert_eq!(u.selected(), 5);
        u.down();
        assert_eq!(u.selected(), 5);
        u.up();
        u.up();
        assert_eq!(u.selected(), 0);
        u.step(false);
        assert_eq!(u.selected(), 5);
        u.step(true);
        assert_eq!(u.selected(), 0);
    }

    #[test]
    fn list_mode() {
        let (items, groups) = parse("hidden\tA\t\nhidden\tB\t\nhidden\tC\t\n");
        let groups = one_per_line(groups);
        assert_eq!(groups.len(), 3);
        assert_eq!((groups[0].title.as_str(), groups[1].title.as_str()), ("hidden", ""));
        let mut u = Ui { items, groups, at: (0, 0), naming: None, note: String::new(), list: true };
        u.down();
        u.down();
        u.down();
        assert_eq!(u.selected(), 2);
        u.up();
        assert_eq!(u.selected(), 1);
    }

    #[test]
    fn noise_flag() {
        let (items, _) = parse("input\tYeti\tcur,noise\ninput\tCam\tnoise,muted\ninput\tElgato\t\n");
        assert!(items[0].cur && items[0].noise && !items[0].muted);
        assert!(!items[1].cur && items[1].noise && items[1].muted);
        assert!(!items[2].noise);
    }

    #[test]
    fn odd_input() {
        // blank lines skipped, missing fields empty, extra tabs kept in flags
        let (items, groups) = parse("\noutput\tOnly\n\ninput\tMic\tcur,muted\textra\n");
        assert_eq!(items.len(), 2);
        assert_eq!(groups.len(), 2);
        assert!(!items[0].cur);
        assert!(items[1].cur);
    }
}
