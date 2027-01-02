//! tab-split (Super+Ctrl+g, run as `sway-helpers tab-split`): two things
//! side by side inside one tab of a tab group.
//!
//! - A window or tab group beside a tab group goes into its visible tab,
//!   on the side it came from. With a music player on one side only, the
//!   other side goes in beside it, whichever was pressed on; a music player
//!   that's a window of its own becomes one tab with it.
//! - In a tab group, the tabs from an app group (chat, say) come out into
//!   their own tab group beside a music player's tab, inside it (from any
//!   tab). With no music player: beside the tab pressed on, or on one of
//!   them, the tab used before.
//! - Inside such a tab (or from another tab of its group), what was moved
//!   in goes back out beside the group; in a split made by hand in a tab,
//!   the part with focus does.
//!
//! What was moved in is marked (GUEST), so the last one knows what to move.

use crate::ipc::Sway;
use crate::json::{Node, GUEST};
use crate::trim;

/// How many single steps a move out may take (each passes one tab or split).
const MAX_STEPS: usize = 64;
const MARK: &str = "__tab_split";

fn grouped(n: &Node) -> bool {
    n.layout == "tabbed" || n.layout == "stacked"
}

fn split(n: &Node) -> bool {
    n.layout == "splith" || n.layout == "splitv"
}

/// The nodes from the root down to `id` (tiled only).
fn path(root: &Node, id: i64) -> Option<Vec<&Node>> {
    if root.id == id {
        return Some(vec![root]);
    }
    if root.is_scratchpad() {
        return None;
    }
    root.nodes.iter().find_map(|c| {
        let mut p = path(c, id)?;
        p.insert(0, root);
        Some(p)
    })
}

fn find(n: &Node, id: i64) -> Option<&Node> {
    if n.id == id {
        return Some(n);
    }
    n.nodes.iter().find_map(|c| find(c, id))
}

fn parent_of(root: &Node, id: i64) -> Option<&Node> {
    let p = path(root, id)?;
    p.len().checked_sub(2).map(|i| p[i])
}

/// The focused tiled window or container.
fn focused(root: &Node) -> Option<i64> {
    let mut f = None;
    root.each(&mut |n| {
        if n.focused && n.kind == "con" {
            f = Some(n.id);
        }
    });
    f
}

fn group_of<'a>(groups: &'a [(String, Vec<String>)], n: &Node) -> Option<&'a str> {
    if !n.nodes.is_empty() {
        return None;
    }
    let app = n.app().to_lowercase();
    groups.iter().find(|(_, apps)| apps.contains(&app)).map(|(g, _)| g.as_str())
}

/// Moves `id` after window `to`, or to the end inside container `to`.
fn after(to: i64, id: i64) -> String {
    format!("[con_id={to}] mark --add {MARK}; [con_id={id}] move container to mark {MARK}; [con_id={to}] unmark {MARK}")
}

#[derive(Debug, PartialEq)]
pub enum Plan {
    /// `guest` goes into tab `tab` of a group: `tab` is wrapped in a split
    /// first, then `guest` put in it (first if `first`).
    In { tab: i64, guest: i64, first: bool, unwrap: Option<i64>, focus: i64 },
    /// `guest` goes beside window `host`, the two then one tab of a group.
    Wrap { host: i64, guest: i64, first: bool, focus: i64 },
    /// App group tabs `tabs` come out into their own group beside `tab`.
    Out { tab: i64, tabs: Vec<i64>, focus: i64 },
    /// `guest` goes back out of `group`, stepping `dir`; `split` is the
    /// split it leaves.
    Back { guest: i64, group: i64, split: i64, dir: &'static str, focus: i64 },
}

fn is_music(music: &[String], n: &Node) -> bool {
    n.nodes.is_empty() && music.contains(&n.app().to_lowercase())
}

/// The tab of `g` to put things beside: a music player's (the one used
/// last), else `or`.
fn beside_music<'a>(g: &'a Node, music: &[String], or: Option<&'a Node>) -> Option<&'a Node> {
    g.focus.iter().filter_map(|id| g.nodes.iter().find(|t| t.id == *id)).chain(&g.nodes).find(|t| is_music(music, t)).or(or)
}

/// What the key does for the focused window. `music`: lower-cased app ids
/// of music players.
pub fn plan(root: &Node, groups: &[(String, Vec<String>)], music: &[String]) -> Option<Plan> {
    let f = focused(root)?;
    let p = path(root, f)?;
    let ws = p.iter().position(|n| n.kind == "workspace")?;

    // inside a split that is a tab: what was moved in goes back out
    for i in (ws + 1..p.len()).rev() {
        let (s, g) = (p[i], p[i - 1]);
        if s.kind == "con" && split(s) && s.nodes.len() >= 2 && grouped(g) {
            let guest = s.nodes.iter().find(|n| n.guest).or_else(|| p.get(i + 1).copied())?;
            let dir = if s.nodes[0].id == guest.id { "left" } else { "right" };
            return Some(Plan::Back { guest: guest.id, group: g.id, split: s.id, dir, focus: f });
        }
    }

    // a tab: app group tabs beside it
    if let Some(i) = (ws + 1..p.len()).rev().find(|&i| grouped(p[i]) && p[i].kind == "con") {
        let (g, tab) = (p[i], p.get(i + 1).copied()?);
        // another tab already holds what was moved in: that goes back out
        for s in g.nodes.iter().filter(|s| split(s) && s.nodes.len() >= 2) {
            if let Some(guest) = s.nodes.iter().find(|n| n.guest) {
                let dir = if s.nodes[0].id == guest.id { "left" } else { "right" };
                return Some(Plan::Back { guest: guest.id, group: g.id, split: s.id, dir, focus: f });
            }
        }
        let mine = group_of(groups, tab);
        let pick = mine.or_else(|| {
            groups
                .iter()
                .map(|(n, _)| n.as_str())
                .find(|n| g.nodes.iter().any(|t| t.id != tab.id && group_of(groups, t) == Some(n)))
        });
        if let Some(name) = pick {
            let tabs: Vec<i64> = g.nodes.iter().filter(|t| group_of(groups, t) == Some(name)).map(|t| t.id).collect();
            // on one of them: beside the tab used before
            let other = if mine.is_some() {
                g.focus
                    .iter()
                    .filter_map(|id| g.nodes.iter().find(|t| t.id == *id))
                    .find(|t| group_of(groups, t) != Some(name))
                    .or_else(|| g.nodes.iter().find(|t| group_of(groups, t) != Some(name)))
            } else {
                Some(tab)
            };
            let main = beside_music(g, music, other);
            if let (Some(main), false) = (main, tabs.is_empty()) {
                return Some(Plan::Out { tab: main.id, tabs, focus: f });
            }
        }
    }

    // a window or tab group beside a tab group: into its visible tab
    let j = p.len() - 1;
    let u = if j > ws + 1 && grouped(p[j - 1]) { j - 1 } else { j };
    let (unit, parent) = (p[u], p[u - 1]);
    if !(split(parent) || parent.kind == "workspace") {
        return None;
    }
    let k = parent.nodes.iter().position(|n| n.id == unit.id)?;
    let side = |d: isize| {
        let i = k.checked_add_signed(d)?;
        parent.nodes.get(i).filter(|n| grouped(n) && n.nodes.len() >= 2).map(|n| (n, d > 0))
    };
    let has_music = |n: &Node| {
        if n.nodes.is_empty() {
            is_music(music, n)
        } else {
            grouped(n) && beside_music(n, music, None).is_some()
        }
    };
    // a group of one can't have its tab split (sway would turn the group)
    if grouped(unit) && unit.nodes.len() < 2 && has_music(unit) {
        return None;
    }
    // a split left with just one of them is taken away
    let unwrap = |stays: &Node| (parent.kind == "con" && parent.nodes.len() == 2).then_some(stays.id);
    let Some((group, right)) = side(-1).or_else(|| side(1)) else {
        let next = |d: isize, want: &dyn Fn(&Node) -> bool| {
            let i = k.checked_add_signed(d)?;
            parent.nodes.get(i).filter(|n| want(n)).map(|n| (n, d > 0))
        };
        // a music player window beside a group without one, or beside a
        // chat window of its own: they become one tab
        if (grouped(unit) && !has_music(unit)) || group_of(groups, unit).is_some() {
            let player = |n: &Node| is_music(music, n);
            let (host, right) = next(-1, &player).or_else(|| next(1, &player))?;
            return Some(Plan::Wrap { host: host.id, guest: unit.id, first: right, focus: f });
        }
        // a chat window of its own beside a music player (or a group with one)
        if has_music(unit) {
            let chat = |n: &Node| group_of(groups, n).is_some();
            let (guest, right) = next(-1, &chat).or_else(|| next(1, &chat))?;
            if unit.nodes.is_empty() {
                return Some(Plan::Wrap { host: unit.id, guest: guest.id, first: !right, focus: f });
            }
            let tab = beside_music(unit, music, None)?;
            return Some(Plan::In { tab: tab.id, guest: guest.id, first: !right, unwrap: unwrap(unit), focus: f });
        }
        return None;
    };
    if has_music(unit) && !has_music(group) {
        // the other side moves in beside the music player
        if unit.nodes.is_empty() {
            return Some(Plan::Wrap { host: unit.id, guest: group.id, first: !right, focus: f });
        }
        let tab = beside_music(unit, music, None)?;
        return Some(Plan::In { tab: tab.id, guest: group.id, first: !right, unwrap: unwrap(unit), focus: f });
    }
    let shown = group.focus.iter().find_map(|id| group.nodes.iter().find(|n| n.id == *id)).unwrap_or(&group.nodes[0]);
    let tab = beside_music(group, music, Some(shown))?;
    Some(Plan::In { tab: tab.id, guest: unit.id, first: right, unwrap: unwrap(group), focus: f })
}

/// The split `tab` was wrapped in (by `splith`), if that's what it's in.
fn wrapper(root: &Node, tab: i64) -> Option<i64> {
    let w = parent_of(root, tab)?;
    (w.kind == "con" && w.layout == "splith" && w.nodes.len() == 1).then_some(w.id)
}

fn tree(sway: &mut Sway) -> Node {
    let root = sway.tree();
    trim();
    root
}

/// Carries out `plan`: moves that depend on containers sway makes on the
/// way read the tree again.
pub fn run(sway: &mut Sway, plan: Plan) {
    match plan {
        Plan::In { tab, guest, first, unwrap, focus } => {
            sway.run(&format!("[con_id={tab}] splith"));
            let Some(w) = wrapper(&tree(sway), tab) else {
                return;
            };
            let mut c = after(w, guest);
            if first {
                c += &format!("; [con_id={guest}] swap container with con_id {tab}");
            }
            if let Some(g) = unwrap {
                c += &format!("; [con_id={g}] split none");
            }
            c += &format!("; [con_id={guest}] mark --add {GUEST}{guest}; [con_id={focus}] focus");
            sway.run(&c);
        }
        Plan::Wrap { host, guest, first, focus } => {
            sway.run(&format!("[con_id={host}] splith"));
            let Some(w) = wrapper(&tree(sway), host) else {
                return;
            };
            let mut c = after(w, guest);
            if first {
                c += &format!("; [con_id={guest}] swap container with con_id {host}");
            }
            // the two wrapped again, and that made a tab group (layout sets
            // what holds the container; a workspace wraps what it holds)
            sway.run(&format!(
                "{c}; [con_id={w}] splith; [con_id={w}] layout tabbed; \
                 [con_id={guest}] mark --add {GUEST}{guest}; [con_id={focus}] focus"
            ));
        }
        Plan::Out { tab, tabs, focus } => {
            // the first of them made a group of its own (from splith, as
            // app-group does), the rest moved into it
            let mut c = format!("[con_id={tab}] splith; [con_id={}] splith; [con_id={}] layout tabbed", tabs[0], tabs[0]);
            for w in tabs.windows(2) {
                c += &format!("; {}", after(w[0], w[1]));
            }
            sway.run(&c);
            let root = tree(sway);
            let (Some(w), Some(g)) = (wrapper(&root, tab), parent_of(&root, tabs[0]).map(|g| g.id)) else {
                return;
            };
            drop(root);
            sway.run(&format!("{}; [con_id={g}] mark --add {GUEST}{g}; [con_id={focus}] focus", after(w, g)));
        }
        Plan::Back { guest, group, split, dir, focus } => {
            // a step at a time until it's out of the group: each step passes
            // one tab, or leaves one container
            for _ in 0..MAX_STEPS {
                sway.run(&format!("[con_id={guest}] move {dir}"));
                let root = tree(sway);
                match find(&root, group) {
                    Some(g) if find(g, guest).is_some() => continue,
                    _ => break,
                }
            }
            let root = tree(sway);
            let mut c = format!("[con_id={guest}] unmark {GUEST}{guest}");
            if let Some(s) = find(&root, split).filter(|s| s.nodes.len() == 1) {
                c += &format!("; [con_id={}] split none", s.nodes[0].id);
            }
            drop(root);
            sway.run_quiet(&format!("{c}; [con_id={focus}] focus"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(nodes: &str) -> Node {
        Node::from(
            format!(
                r#"{{"id":1,"type":"root","nodes":[{{"id":2,"type":"output","nodes":[{{"id":3,"type":"workspace","name":"1","layout":"splith","nodes":[{nodes}],"floating_nodes":[]}}],"floating_nodes":[]}}],"floating_nodes":[]}}"#
            )
            .as_bytes(),
        )
        .unwrap()
    }
    fn win(id: i64, app: &str) -> String {
        format!(
            r#"{{"id":{id},"type":"con","shell":"xdg_shell","app_id":"{app}","layout":"none","nodes":[],"floating_nodes":[]}}"#
        )
    }
    fn focused(id: i64, app: &str) -> String {
        format!(
            r#"{{"id":{id},"type":"con","shell":"xdg_shell","app_id":"{app}","focused":true,"layout":"none","nodes":[],"floating_nodes":[]}}"#
        )
    }
    fn con(id: i64, layout: &str, focus: &[i64], nodes: &[String]) -> String {
        let focus: Vec<String> = focus.iter().map(|f| f.to_string()).collect();
        format!(
            r#"{{"id":{id},"type":"con","layout":"{layout}","focus":[{}],"nodes":[{}],"floating_nodes":[]}}"#,
            focus.join(","),
            nodes.join(",")
        )
    }
    fn guest(id: i64, layout: &str, nodes: &[String]) -> String {
        format!(
            r#"{{"id":{id},"type":"con","layout":"{layout}","marks":["{GUEST}{id}"],"nodes":[{}],"floating_nodes":[]}}"#,
            nodes.join(",")
        )
    }
    fn music() -> Vec<String> {
        vec!["spot".into()]
    }
    fn chat() -> Vec<(String, Vec<String>)> {
        vec![("chat".into(), vec!["vesk".into(), "sig".into()])]
    }

    #[test]
    fn chat_tabs_come_out_beside_a_tab() {
        // spotify focused among tabs: the chat ones beside it
        let t = ws(&con(20, "tabbed", &[10], &[focused(10, "spot"), win(11, "claude"), win(12, "vesk"), win(13, "sig")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Out { tab: 10, tabs: vec![12, 13], focus: 10 }));
        // from any tab: beside the music player
        let t = ws(&con(20, "tabbed", &[13, 11, 10], &[win(10, "spot"), win(11, "claude"), win(12, "vesk"), focused(13, "sig")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Out { tab: 10, tabs: vec![12, 13], focus: 13 }));
        let t = ws(&con(20, "tabbed", &[11, 10], &[win(10, "spot"), focused(11, "steam"), win(12, "vesk"), win(13, "sig")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Out { tab: 10, tabs: vec![12, 13], focus: 11 }));
        // no music player: on Signal, beside the tab used before it (Claude)
        let t = ws(&con(20, "tabbed", &[13, 11, 14], &[win(14, "term"), win(11, "claude"), win(12, "vesk"), focused(13, "sig")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Out { tab: 11, tabs: vec![12, 13], focus: 13 }));
        // ...or beside the tab pressed on
        let t = ws(&con(20, "tabbed", &[14], &[focused(14, "term"), win(11, "claude"), win(12, "vesk")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Out { tab: 14, tabs: vec![12], focus: 14 }));
        // only chat tabs: nothing to put them beside, and no group beside
        let t = ws(&con(20, "tabbed", &[12], &[focused(12, "vesk"), win(13, "sig")]));
        assert_eq!(plan(&t, &chat(), &music()), None);
    }

    #[test]
    fn beside_a_group_goes_into_its_tab() {
        // the chat group right of a group showing spotify
        let t = ws(&format!(
            "{},{}",
            con(20, "tabbed", &[10, 11], &[win(10, "spot"), win(11, "claude")]),
            con(21, "tabbed", &[12], &[focused(12, "vesk"), win(13, "sig")])
        ));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::In { tab: 10, guest: 21, first: false, unwrap: None, focus: 12 }));
        // a group with a music player: its tab, whichever is showing
        let t = ws(&format!(
            "{},{}",
            con(20, "tabbed", &[11, 10], &[win(10, "spot"), win(11, "claude")]),
            con(21, "tabbed", &[12], &[focused(12, "vesk"), win(13, "sig")])
        ));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::In { tab: 10, guest: 21, first: false, unwrap: None, focus: 12 }));
        // a window left of a group showing claude: first, in claude's tab
        let t = ws(&format!("{},{}", focused(14, "term"), con(20, "tabbed", &[11, 10], &[win(10, "ed"), win(11, "claude")])));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::In { tab: 11, guest: 14, first: true, unwrap: None, focus: 14 }));
        // in a column with the group: the column goes once it's left with it
        let t = ws(&format!(
            "{},{}",
            win(15, "term"),
            con(22, "splitv", &[], &[con(20, "tabbed", &[10], &[win(10, "spot"), win(11, "claude")]), focused(14, "x")])
        ));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::In { tab: 10, guest: 14, first: false, unwrap: Some(20), focus: 14 }));
        // spotify as a window of its own beside the chat group: one tab, from
        // either of them
        let t = |fs: bool| {
            ws(&format!(
                "{},{},{}",
                if fs { focused(10, "spot") } else { win(10, "spot") },
                con(21, "tabbed", &[12], &[if fs { win(12, "vesk") } else { focused(12, "vesk") }, win(13, "sig")]),
                win(15, "steam")
            ))
        };
        assert_eq!(plan(&t(true), &chat(), &music()), Some(Plan::Wrap { host: 10, guest: 21, first: false, focus: 10 }));
        assert_eq!(plan(&t(false), &chat(), &music()), Some(Plan::Wrap { host: 10, guest: 21, first: false, focus: 12 }));
        // the group with spotify in it gets the chat group, pressed on either
        let t = ws(&format!(
            "{},{}",
            con(20, "tabbed", &[11, 10], &[win(10, "spot"), focused(11, "steam")]),
            con(21, "tabbed", &[12], &[win(12, "vesk"), win(13, "sig")])
        ));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::In { tab: 10, guest: 21, first: false, unwrap: None, focus: 11 }));
        // one chat window beside the group with spotify, pressed on either
        let t = |on_spot: bool| {
            ws(&format!(
                "{},{}",
                con(20, "tabbed", &[10], &[if on_spot { focused(10, "spot") } else { win(10, "spot") }, win(11, "steam")]),
                if on_spot { win(13, "sig") } else { focused(13, "sig") }
            ))
        };
        assert_eq!(
            plan(&t(true), &chat(), &music()),
            Some(Plan::In { tab: 10, guest: 13, first: false, unwrap: None, focus: 10 })
        );
        assert_eq!(
            plan(&t(false), &chat(), &music()),
            Some(Plan::In { tab: 10, guest: 13, first: false, unwrap: None, focus: 13 })
        );
        // a group of one (spotify) beside the chat group: nothing
        let t = ws(&format!(
            "{},{}",
            con(20, "tabbed", &[10], &[focused(10, "spot")]),
            con(21, "tabbed", &[12], &[win(12, "vesk"), win(13, "sig")])
        ));
        assert_eq!(plan(&t, &chat(), &music()), None);
        // a chat group of one beside the group with spotify: moves in
        let t = ws(&format!(
            "{},{}",
            con(20, "tabbed", &[10], &[win(10, "spot"), win(11, "steam")]),
            con(21, "tabbed", &[13], &[focused(13, "sig")])
        ));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::In { tab: 10, guest: 21, first: false, unwrap: None, focus: 13 }));
        // one chat window beside spotify as a window: one tab
        let t = ws(&format!("{},{}", win(13, "sig"), focused(10, "spot")));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Wrap { host: 10, guest: 13, first: true, focus: 10 }));
        // nothing grouped beside it: nothing
        let t = ws(&format!("{},{}", win(10, "spot"), focused(14, "term")));
        assert_eq!(plan(&t, &chat(), &music()), None);
    }

    #[test]
    fn what_came_in_goes_back_out() {
        // spotify | chat group, in a tab beside claude's: from either side
        let inner = |f: bool| {
            con(
                30,
                "splith",
                &[],
                &[
                    if f { focused(10, "spot") } else { win(10, "spot") },
                    guest(21, "tabbed", &[if f { win(12, "vesk") } else { focused(12, "vesk") }, win(13, "sig")]),
                ],
            )
        };
        for f in [true, false] {
            let t = ws(&con(20, "tabbed", &[30], &[inner(f), win(11, "claude")]));
            let focus = if f { 10 } else { 12 };
            assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Back { guest: 21, group: 20, split: 30, dir: "right", focus }));
        }
        // a window moved in on the left goes out left
        let t = ws(&con(
            20,
            "tabbed",
            &[30],
            &[con(30, "splith", &[], &[guest(14, "none", &[]), focused(10, "spot")]), win(11, "claude")],
        ));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Back { guest: 14, group: 20, split: 30, dir: "left", focus: 10 }));
        // from another tab of the group
        let t = ws(&con(20, "tabbed", &[11], &[inner(false).replace(r#""focused":true,"#, ""), focused(11, "steam")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Back { guest: 21, group: 20, split: 30, dir: "right", focus: 11 }));
        // a split made by hand in a tab: the part with focus goes
        let t = ws(&con(20, "tabbed", &[30], &[con(30, "splitv", &[], &[win(10, "a"), focused(14, "b")]), win(11, "c")]));
        assert_eq!(plan(&t, &chat(), &music()), Some(Plan::Back { guest: 14, group: 20, split: 30, dir: "right", focus: 14 }));
    }
}
