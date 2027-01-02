//! group-end: a tab group down to one window is removed (`split none`): at
//! once after a close, after GRACE if the window was moved out. Splits left
//! with one window after a close go too. Groups made with one window on
//! purpose wait until they've had two.
//!
//! Sway has no event for a new group, so the tree is also read after each
//! binding.

use crate::ipc::{Sway, BINDING_EVENT, WINDOW_EVENT};
use crate::json::{Node, WindowEvent, GUEST};
use crate::{master_stack, trim, Config, STACK};
use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const NAME: &str = "group-end";
/// how long a group left with one window is kept
const GRACE: Duration = Duration::from_secs(10);
/// a binding's command (Super+g's script, say) has had time to run
const AFTER_BINDING: Duration = Duration::from_millis(300);

/// Whether group `n`'s one tab holds what tab-split moved in: kept as a tab.
fn tab_split(n: &Node) -> bool {
    matches!(n.nodes.as_slice(), [t] if t.nodes.iter().any(|c| c.guest))
}

/// Tab groups (workspaces aren't groups): id -> (tabs, the first tab).
/// Not ones left with a tab that tab-split made.
fn groups(root: &Node) -> HashMap<i64, (usize, i64)> {
    let mut out = HashMap::new();
    root.each(&mut |n| {
        if n.kind == "con" && (n.layout == "tabbed" || n.layout == "stacked") && !n.nodes.is_empty() && !tab_split(n) {
            out.insert(n.id, (n.nodes.len(), n.nodes[0].id));
        }
    });
    out
}

/// Splits left holding only what tab-split moved in (what was beside it
/// closed or moved away): (split, what's in it).
fn lone_guests(root: &Node) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    root.each(&mut |n| {
        if let [g] = n.nodes.as_slice() {
            if n.kind == "con" && (n.layout == "splith" || n.layout == "splitv") && g.guest {
                out.push((n.id, g.id));
            }
        }
    });
    out
}

/// What tab-split moved in that is no longer in a split inside a tab group
/// (the group was split up, say): marked for nothing.
fn stale_guests(root: &Node) -> Vec<i64> {
    fn walk(n: &Node, tab: bool, out: &mut Vec<i64>) {
        let split = n.kind == "con" && (n.layout == "splith" || n.layout == "splitv");
        for c in &n.nodes {
            if c.guest && !(split && tab) {
                out.push(c.id);
            }
            walk(c, n.kind == "con" && (n.layout == "tabbed" || n.layout == "stacked"), out);
        }
    }
    let mut out = Vec::new();
    walk(root, false, &mut out);
    out
}

/// Split containers (not workspaces): id -> (children, the first child).
/// Not ones master-stack sees to (a stack whose master closed, in the master
/// and stack layout).
fn splits(root: &Node, master_stack: bool) -> HashMap<i64, (usize, i64)> {
    let mut out = HashMap::new();
    root.each(&mut |n| {
        if master_stack && master_stack::masterless(n) {
            return;
        }
        if n.kind == "con" && (n.layout == "splith" || n.layout == "splitv") && !n.nodes.is_empty() {
            out.insert(n.id, (n.nodes.len(), n.nodes[0].id));
        }
    });
    out
}

enum Msg {
    Binding, // a key binding ran
    Closed,  // a window closed
    Changed, // a window opened, moved or floated
}

#[derive(Default)]
struct State {
    seen: HashMap<i64, (usize, i64)>, // the groups as last read
    splits: HashMap<i64, (usize, i64)>, // the split containers as last read
    ends: HashMap<i64, Instant>,      // group down to one -> when it ends
    master_stack: bool,
}

impl State {
    /// Reads the tree: a group down to one from two or more gets its time,
    /// or after a window closed, is ended now.
    fn update(&mut self, sway: &mut Sway, closed: bool) {
        let root = sway.tree();
        let now = groups(&root);
        let splits = splits(&root, self.master_stack && !master_stack::dwindle_mode());
        let lone = lone_guests(&root);
        let stale = stale_guests(&root);
        drop(root);
        trim();
        let t = Instant::now();
        let mut end_now = Vec::new();
        for (id, &(tabs, tab)) in &now {
            let before = self.seen.get(id).map_or(0, |g| g.0);
            if tabs >= 2 {
                self.ends.remove(id);
            } else if before >= 2 && closed {
                end_now.push((*id, tab));
            } else if before >= 2 {
                self.ends.entry(*id).or_insert(t + GRACE);
            }
        }
        self.ends.retain(|id, _| now.contains_key(id));
        self.seen = now;
        if closed {
            for (id, &(n, child)) in &splits {
                if n == 1 && self.splits.get(id).is_some_and(|s| s.0 >= 2) {
                    end_now.push((*id, child));
                }
            }
        }
        self.splits = splits;
        for &(s, g) in &lone {
            if !end_now.iter().any(|e| e.0 == s) {
                end_now.push((s, g));
            }
        }
        self.end(sway, end_now);
        // no longer beside anything: an ordinary group again
        let unmark: Vec<String> =
            lone.iter().map(|&(_, g)| g).chain(stale).map(|g| format!("[con_id={g}] unmark {GUEST}{g}")).collect();
        if !unmark.is_empty() {
            sway.run_quiet(&unmark.join("; "));
        }
    }

    /// Removes groups (or split containers), leaving their one tab in their
    /// place: (group, tab).
    fn end(&mut self, sway: &mut Sway, groups: Vec<(i64, i64)>) {
        if groups.is_empty() {
            return;
        }
        // `split none` on the only child removes the container
        let c: Vec<String> = groups.iter().map(|(_, tab)| format!("[con_id={tab}] split none")).collect();
        for (id, _) in &groups {
            self.ends.remove(id);
            self.seen.remove(id);
            self.splits.remove(id);
        }
        sway.run(&c.join("; "));
    }

    /// Ends the groups whose time is up and still have one window.
    fn end_due(&mut self, sway: &mut Sway) {
        self.update(sway, false);
        let t = Instant::now();
        let due: Vec<i64> = self.ends.iter().filter(|(_, &at)| at <= t).map(|(&id, _)| id).collect();
        let mut groups = Vec::new();
        for id in due {
            self.ends.remove(&id);
            if let Some(&(1, tab)) = self.seen.get(&id) {
                groups.push((id, tab));
            }
        }
        self.end(sway, groups);
    }
}

pub fn run(cfg: &Config) {
    let mut sway = Sway::connect(NAME);
    let mut events = Sway::connect(NAME).subscribe(r#"["window","binding"]"#);
    let _closer = events.closer(); // ends the reader if this returns or panics
    let (tx, rx) = mpsc::channel::<Msg>();
    thread::Builder::new()
        .name("group-end-ev".into())
        .stack_size(STACK)
        .spawn(move || {
            while let Some((typ, body)) = events.next() {
                let msg = match typ {
                    BINDING_EVENT => Msg::Binding,
                    WINDOW_EVENT => match WindowEvent::from(&body) {
                        Some(ev) if ev.change == "close" => Msg::Closed,
                        Some(ev) if matches!(ev.change.as_str(), "new" | "move" | "floating") => Msg::Changed,
                        _ => continue,
                    },
                    _ => continue,
                };
                if tx.send(msg).is_err() {
                    return;
                }
            }
        })
        .expect("start event reader");

    let mut st = State { master_stack: cfg.master_stack, ..State::default() };
    st.update(&mut sway, false);
    let mut reread: Option<Instant> = None; // after a binding

    loop {
        // sleep until an event, a re-read after a binding, or a group's time
        let wake = st.ends.values().copied().chain(reread).min();
        let got = match wake {
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match got {
            Ok(Msg::Binding) => reread = Some(Instant::now() + AFTER_BINDING),
            Ok(Msg::Closed) => st.update(&mut sway, true),
            Ok(Msg::Changed) => st.update(&mut sway, false),
            Err(RecvTimeoutError::Disconnected) => panic!("event reader stopped"),
            Err(RecvTimeoutError::Timeout) => {
                if reread.is_some_and(|at| at <= Instant::now()) {
                    reread = None;
                }
                st.end_due(&mut sway);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(nodes: &str) -> Node {
        Node::from(format!(r#"{{"id":1,"type":"root","nodes":[{{"id":3,"type":"workspace","name":"1","layout":"splith","nodes":[{nodes}]}}]}}"#).as_bytes())
            .unwrap()
    }
    fn win(id: i64) -> String {
        format!(r#"{{"id":{id},"type":"con","layout":"none","nodes":[]}}"#)
    }
    fn con(id: i64, layout: &str, marked: bool, nodes: &[String]) -> String {
        let m = if marked { format!(r#""marks":["{GUEST}{id}"],"#) } else { String::new() };
        format!(r#"{{"id":{id},"type":"con","layout":"{layout}",{m}"nodes":[{}]}}"#, nodes.join(","))
    }

    #[test]
    fn what_tab_split_made() {
        // spotify | chat group, in a tab of a group
        let chats = con(21, "tabbed", true, &[win(12), win(13)]);
        let t = tree(&con(20, "tabbed", false, &[con(30, "splith", false, &[win(10), chats.clone()]), win(11)]));
        assert!(lone_guests(&t).is_empty() && stale_guests(&t).is_empty());
        assert_eq!(groups(&t).get(&20), Some(&(2, 30)));
        // the group down to that one tab: kept
        let t = tree(&con(20, "tabbed", false, &[con(30, "splith", false, &[win(10), chats.clone()])]));
        assert_eq!(groups(&t).get(&20), None);
        // spotify gone: the split around the chat group goes, and its mark
        let t = tree(&con(20, "tabbed", false, &[con(30, "splith", false, std::slice::from_ref(&chats)), win(11)]));
        assert_eq!(lone_guests(&t), vec![(30, 21)]);
        // the outer group split up: the mark goes
        let t = tree(&con(20, "splith", false, &[con(30, "splith", false, &[win(10), chats]), win(11)]));
        assert_eq!(stale_guests(&t), vec![21]);
    }
}
