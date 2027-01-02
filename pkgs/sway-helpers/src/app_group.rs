//! app-group: a window from a group joins that group's tab group when it
//! opens. Paused while $XDG_STATE_HOME/app-group/off exists.
//!
//! Sway sends "new" before applying rules and focus, so tiling and focus are
//! read from the tree fetched afterwards. Shares its thread with master-stack.

use crate::ipc::{Sway, BINDING_EVENT, WINDOW_EVENT};
use crate::json::{binding_command, Node, WindowEvent};
use crate::{master_stack, state_file, trim, Config};

const NAME: &str = "app-group";

fn group_of<'a>(cfg: &'a Config, n: &Node) -> Option<&'a str> {
    let app = n.app().to_lowercase();
    cfg.groups
        .iter()
        .find(|(_, apps)| apps.contains(&app))
        .map(|(name, _)| name.as_str())
}

/// The new window as the tree has it now: whether it is tiled (not
/// floating or in the scratchpad), and whether it has focus.
fn placed(root: &Node, id: i64) -> Option<(bool, bool)> {
    fn find(n: &Node, id: i64, tiled: bool) -> Option<(bool, bool)> {
        if n.is_scratchpad() {
            return find_in(n, id, false);
        }
        for c in &n.nodes {
            if c.id == id {
                return Some((tiled, c.focused));
            }
            if let Some(r) = find(c, id, tiled) {
                return Some(r);
            }
        }
        for c in &n.floating_nodes {
            if c.id == id {
                return Some((false, c.focused));
            }
            if let Some(r) = find(c, id, false) {
                return Some(r);
            }
        }
        None
    }
    fn find_in(n: &Node, id: i64, tiled: bool) -> Option<(bool, bool)> {
        for c in n.nodes.iter().chain(&n.floating_nodes) {
            if c.id == id {
                return Some((tiled, c.focused));
            }
            if let Some(r) = find_in(c, id, tiled) {
                return Some(r);
            }
        }
        None
    }
    find(root, id, true)
}

/// Another tiled window from group `g` to join, preferring one already in
/// a tabbed or stacked container: (its id, whether it is grouped).
fn target(cfg: &Config, root: &Node, skip: i64, g: &str) -> Option<(i64, bool)> {
    fn walk(cfg: &Config, n: &Node, skip: i64, g: &str, best: &mut Option<(i64, bool)>) {
        if n.is_scratchpad() {
            return;
        }
        for c in &n.nodes {
            // tiled children only
            if c.id != skip && c.nodes.is_empty() && c.is_window() && group_of(cfg, c) == Some(g) {
                let grouped = n.layout == "tabbed" || n.layout == "stacked";
                if best.is_none() || (grouped && !best.unwrap().1) {
                    *best = Some((c.id, grouped));
                }
            }
            walk(cfg, c, skip, g, best);
        }
    }
    let mut best = None;
    walk(cfg, root, skip, g, &mut best);
    best
}

fn paused() -> bool {
    state_file("app-group/off").exists()
}

/// Runs a master-stack plan for window `id`.
fn run_plan(sway: &mut Sway, (c, stack): master_stack::Plan, id: i64) {
    sway.run(&c);
    // a tab group or split as the stack: wrapped above, now moved into
    if let Some(stack) = stack {
        let root = sway.tree();
        let c = master_stack::finish(&root, stack, id);
        drop(root);
        trim();
        if let Some(c) = c {
            sway.run(&c);
        }
    }
}

/// Window `id` was sent to another workspace: placed there like a new one,
/// then the workspace it left tidied as after a close.
fn sent_away(sway: &mut Sway, id: i64) {
    let dwindle = master_stack::dwindle_mode();
    let root = sway.tree();
    let plan = master_stack::command(&root, id, dwindle);
    drop(root);
    trim();
    if let Some(plan) = plan {
        run_plan(sway, plan, id);
    }
    let root = sway.tree();
    let c = if dwindle { master_stack::rebalance(&root) } else { master_stack::promote(&root) };
    drop(root);
    trim();
    if let Some(c) = c {
        sway.run(&c);
    }
}

pub fn run(cfg: &Config) {
    let mut sway = Sway::connect(NAME);
    // marks left behind if this stopped halfway through a move
    for (g, _) in &cfg.groups {
        sway.run_quiet(&format!("unmark __app_group_{g}"));
    }
    let events = if cfg.master_stack { r#"["window","binding"]"# } else { r#"["window"]"# };
    let mut events = Sway::connect(NAME).subscribe(events);
    // a split was chosen by hand: the next window opens where sway puts it
    let mut chosen = false;
    // the window last moved: sway sends the binding that moved it afterwards
    let mut moved = None;

    // read events as they come: everything here is quick, and sway drops
    // a client that falls far behind
    while let Some((typ, body)) = events.next() {
        if typ == BINDING_EVENT {
            let command = binding_command(&body);
            drop(body);
            if command.as_deref().is_some_and(master_stack::chooses_split) {
                chosen = true;
            }
            if let Some(id) = moved.take().filter(|_| command.as_deref().is_some_and(master_stack::sends_away)) {
                sent_away(&mut sway, id);
            }
            continue;
        }
        if typ != WINDOW_EVENT {
            continue;
        }
        let Some(ev) = WindowEvent::from(&body) else { continue };
        drop(body);
        if ev.change == "focus" {
            // the split chosen was for the window that had focus
            chosen = false;
        }
        if ev.change == "move" {
            // a window dropped into a tab group keeps focus, but sway doesn't
            // switch the group to its tab (when the drop made a new split);
            // focusing what holds it and back does (focusing it alone, as it
            // has focus, does nothing)
            if ev.container.focused && ev.container.is_window() {
                sway.run_quiet(&format!("[con_id={}] focus; focus parent; focus child", ev.container.id));
            }
            if cfg.master_stack {
                moved = Some(ev.container.id);
            }
            continue;
        }
        if ev.change == "close" && cfg.master_stack {
            let root = sway.tree();
            let c = if master_stack::dwindle_mode() {
                master_stack::rebalance(&root)
            } else {
                master_stack::promote(&root)
            };
            drop(root);
            trim();
            if let Some(c) = c {
                sway.run(&c);
            }
            continue;
        }
        if ev.change == "floating" && cfg.master_stack {
            let root = sway.tree();
            let dwindle = master_stack::dwindle_mode();
            let plan = if ev.container.fs_float {
                // fullscreen-toggle's float: a game back from it is the master again
                if ev.container.kind == "con" && !dwindle {
                    master_stack::restore(&root, ev.container.id).map(|c| (c, None))
                } else {
                    None
                }
            } else if ev.container.kind == "con" {
                // taken off floating: placed like a new window
                master_stack::command(&root, ev.container.id, dwindle)
            } else if dwindle {
                master_stack::rebalance(&root).map(|c| (c, None))
            } else {
                // floated: its stack may need a master
                master_stack::promote(&root).map(|c| (c, None))
            };
            drop(root);
            trim();
            if let Some(plan) = plan {
                run_plan(&mut sway, plan, ev.container.id);
            }
            continue;
        }
        if ev.change != "new" {
            continue;
        }
        let w = ev.container;
        let leave = std::mem::take(&mut chosen);
        let g = group_of(cfg, &w).filter(|_| cfg.app_group && !paused());
        if g.is_none() && (leave || !cfg.master_stack) {
            continue;
        }

        let root = sway.tree();
        let found = placed(&root, w.id);
        let tgt = g.and_then(|g| target(cfg, &root, w.id, g).map(|t| (g, t)));
        let beside = if tgt.is_none() && cfg.master_stack && !leave { master_stack::command(&root, w.id, master_stack::dwindle_mode()) } else { None };
        drop(root);
        trim();
        let Some((tiled, focused)) = found else { continue }; // already closed
        if !tiled {
            continue; // floating windows and dialogs are left alone
        }
        let Some((g, (t, grouped))) = tgt else {
            // not one app-group takes
            if let Some(plan) = beside {
                run_plan(&mut sway, plan, w.id);
            }
            continue;
        };

        let mark = format!("__app_group_{g}");
        let mut c = String::new();
        if !grouped {
            // wrap the existing window in its own tabbed container (made from
            // splith: sway remembers it, so untabbing goes side by side)
            c += &format!("[con_id={t}] splith; [con_id={t}] layout tabbed; ");
        }
        c += &format!("[con_id={t}] mark --add {mark}; ");
        c += &format!("[con_id={}] move container to mark {mark}; ", w.id);
        c += &format!("[con_id={t}] unmark {mark}");
        if focused {
            c += &format!("; [con_id={}] focus", w.id);
        }
        sway.run(&c);
    }
}
