//! master-stack: new tiled windows are placed in one of two layouts, picked
//! in the layout menu (desktop/placement.nix).
//!
//! Master and stack: a new window opens right of the one it opened from, at
//! the bottom of what's there (the stack); when a master closes or floats,
//! the top of its stack takes its place.
//!
//! Dwindle (while $XDG_STATE_HOME/master-stack/dwindle exists), as
//! Hyprland's: a new window splits the space of the one it opened from,
//! side by side if that's wider than tall, else top and bottom, the new one
//! right or below. After a close or float, each split of two turns to fit
//! its space again.
//!
//! In both, a window taken off floating is placed like a new one, and a
//! binding with "split" lets the next window open where sway puts it. Runs
//! in app-group's thread.

use crate::json::Node;
use crate::state_file;

const MARK: &str = "__master_stack";

/// The workspace holding the tiled window `id`.
fn workspace_of(n: &Node, id: i64) -> Option<&Node> {
    if n.is_scratchpad() {
        return None;
    }
    if n.kind == "workspace" {
        return contains(n, id).then_some(n);
    }
    n.nodes.iter().find_map(|c| workspace_of(c, id))
}

fn contains(n: &Node, id: i64) -> bool {
    n.id == id || n.nodes.iter().any(|c| contains(c, id))
}

/// The container holding the tiled window `id` (a workspace or a con).
fn parent_of(n: &Node, id: i64) -> Option<&Node> {
    if n.nodes.iter().any(|c| c.id == id) {
        return Some(n);
    }
    // tiled only: floating containers are left alone
    n.nodes.iter().find_map(|c| parent_of(c, id))
}

/// Whether the binding's command chooses a split by hand.
pub fn chooses_split(command: &str) -> bool {
    !command.trim_start().starts_with("exec") && command.contains("split")
}

/// The command that focuses what has focus now: a window, or an empty
/// workspace.
fn refocus(root: &Node) -> Option<String> {
    let mut out = None;
    root.each(&mut |n| {
        if n.focused && out.is_none() {
            out = Some(if n.kind == "workspace" {
                let name = n.name.replace('\\', "\\\\").replace('"', "\\\"");
                format!("workspace --no-auto-back-and-forth \"{name}\"")
            } else {
                format!("[con_id={}] focus", n.id)
            });
        }
    });
    out
}

/// Whether the dwindle layout is on.
pub fn dwindle_mode() -> bool {
    state_file("master-stack/dwindle").exists()
}

/// Moves `id` after `to` (into it, at the end, if `to` is a container).
fn after(to: i64, id: i64) -> String {
    format!("[con_id={to}] mark --add {MARK}; [con_id={id}] move container to mark {MARK}; [con_id={to}] unmark {MARK}")
}

/// Moves `id` to the bottom of `stack` (a window or a vertical container).
/// Err: `stack` is a tab group or a side-by-side split, to be wrapped in a
/// vertical container first (see `finish`).
fn bottom_of(stack: &Node, id: i64) -> Result<String, i64> {
    if stack.nodes.is_empty() {
        Ok(format!("[con_id={}] splitv; {}", stack.id, after(stack.id, id)))
    } else if stack.layout == "splitv" {
        Ok(after(stack.id, id))
    } else {
        Err(stack.id)
    }
}

/// Moves `id` out of vertical container `parent` to its right, full height.
fn move_right(parent: &Node, id: i64) -> Option<String> {
    if parent.layout != "splitv" || parent.nodes.len() < 2 {
        return None;
    }
    let mut c = format!("[con_id={id}] move right");
    c += &unwrap_left(parent, id);
    Some(c)
}

/// When `id` leaves vertical container `parent` and one window is left in it:
/// the command that takes away the container around that one.
fn unwrap_left(parent: &Node, id: i64) -> String {
    match parent.nodes.as_slice() {
        [a, b] if parent.layout == "splitv" => {
            let other = if a.id == id { b } else { a };
            format!("; [con_id={}] split none", other.id)
        }
        _ => String::new(),
    }
}

/// What to run for a new window: commands, and then (for a stack that's a
/// tab group or side-by-side split, which needs wrapping first) the stack to
/// pass to `finish` once they've run.
pub type Plan = (String, Option<i64>);

/// Placing `id` in the normal mode.
fn normal(ws: &Node, parent: &Node, id: i64) -> Option<Result<String, i64>> {
    if ws.layout != "splith" {
        // a vertical workspace: moved to the right, full height
        return move_right(parent, id).map(Ok);
    }
    let cols = &ws.nodes;
    let k = cols.iter().position(|c| contains(c, id))?;
    if parent.id == ws.id {
        // opened as a column of its own: into the next column, or below the
        // one it opened from if it's the last (not with just the two)
        if let Some(next) = cols.get(k + 1) {
            Some(bottom_of(next, id))
        } else if k >= 1 && cols.len() > 2 {
            Some(bottom_of(&cols[k - 1], id))
        } else {
            None
        }
    } else if parent.id == cols[k].id && parent.layout == "splitv" {
        // opened in a column: into the next one, or to the bottom of this
        if let Some(next) = cols.get(k + 1) {
            Some(bottom_of(next, id).map(|c| c + &unwrap_left(parent, id)))
        } else {
            // after its last window (before sway 1.11 a move into its own
            // column did nothing)
            let last = parent.nodes.last().filter(|n| n.id != id && n.nodes.is_empty())?;
            Some(Ok(after(last.id, id)))
        }
    } else {
        // inside a split made in the dwindle layout: to the bottom of its stack
        let i = parent.nodes.iter().position(|n| n.id == id)?;
        match parent.layout.as_str() {
            "splith" => parent.nodes.get(i + 1).map(|s| bottom_of(s, id)),
            "splitv" => {
                let last = parent.nodes.last().filter(|n| n.id != id && n.nodes.is_empty())?;
                Some(Ok(after(last.id, id)))
            }
            _ => None, // tab groups are left alone
        }
    }
}

/// The split for a space this size: side by side if it's wider than tall.
fn split_for(w: i32, h: i32) -> &'static str {
    if w > h {
        "splith"
    } else {
        "splitv"
    }
}

/// Placing `id` in the dwindle layout: the window it opened from (sway puts
/// it right after that one) gets its space split.
fn dwindle(parent: &Node, id: i64) -> Option<Result<String, i64>> {
    let i = parent.nodes.iter().position(|n| n.id == id)?;
    let from = parent.nodes.get(i.checked_sub(1)?).filter(|n| n.nodes.is_empty())?;
    // its size before: sway gave the new one an even share, taken from all
    let n = parent.nodes.len() as i32;
    let (w, h) = match parent.layout.as_str() {
        "splith" => (from.w * n / (n - 1), from.h),
        "splitv" => (from.w, from.h * n / (n - 1)),
        _ => return None, // tab groups are left alone
    };
    let split = split_for(w, h);
    if n == 2 && parent.layout == split {
        return None; // already split that way
    }
    Some(Ok(format!("[con_id={}] {split}; {}", from.id, after(from.id, id))))
}

/// Focus back on `stay` (the window focused before `id` opened), if `id` took
/// focus from it on the same workspace.
fn stay_on(ws: &Node, id: i64, stay: Option<i64>) -> Option<String> {
    let p = stay.filter(|&p| p != id)?;
    let (mut here, mut took) = (false, false);
    ws.each(&mut |n| {
        here |= n.id == p;
        took |= n.id == id && n.focused;
    });
    (here && took).then(|| format!("[con_id={p}] focus"))
}

/// The sway commands that move new (or no longer floating) tiled window `id`
/// into place. `stay`: the window to keep focus on (master and stack layout
/// with a new window), None to keep it where it is.
pub fn command(root: &Node, id: i64, dwindle_mode: bool, stay: Option<i64>) -> Option<Plan> {
    let ws = workspace_of(root, id)?;
    let parent = parent_of(ws, id)?;
    let stay = stay_on(ws, id, stay);
    let step = (|| if dwindle_mode {
        dwindle(parent, id)
    } else if ws.layout == "splith" && ws.nodes.len() == 1 && parent.id == ws.nodes[0].id && parent.layout == "splitv" {
        // a column with no master (it closed on a workspace not in view):
        // its top window becomes the master, the new one goes to the bottom
        let first = &parent.nodes[0];
        if first.id == id {
            Some(Ok(move_right(parent, id)?))
        } else {
            let mut c = format!("[con_id={}] move left", first.id);
            let last = parent.nodes.last()?;
            if parent.nodes.len() == 2 {
                c += &format!("; [con_id={id}] split none");
            } else if last.id != id && last.nodes.is_empty() {
                c += &format!("; {}", after(last.id, id));
            }
            Some(Ok(c))
        }
    } else {
        normal(ws, parent, id)
    })();
    match step {
        // a move can hand focus to a neighbour: put it back where it was
        Some(Ok(mut c)) => {
            if let Some(f) = stay.or_else(|| refocus(root)) {
                c += &format!("; {f}");
            }
            Some((c, None))
        }
        Some(Err(stack)) => Some((format!("[con_id={stack}] splitv"), Some(stack))),
        // not moved: only the focus kept
        None => stay.map(|f| (f, None)),
    }
}

/// The second half of a plan: `stack` has been wrapped in a vertical
/// container, and `id` goes to its bottom. `stay` as for `command`.
pub fn finish(root: &Node, stack: i64, id: i64, stay: Option<i64>) -> Option<String> {
    let w = parent_of(root, stack)?;
    if w.kind != "con" || w.layout != "splitv" || w.nodes.len() != 1 {
        return None;
    }
    let mut c = after(w.id, id);
    if let Some(p) = parent_of(root, id) {
        c += &unwrap_left(p, id);
    }
    let stay = workspace_of(root, id).and_then(|ws| stay_on(ws, id, stay));
    if let Some(f) = stay.or_else(|| refocus(root)) {
        c += &format!("; {f}");
    }
    Some(c)
}

/// The workspaces on screen (one per output), where a window can have just
/// closed or floated.
fn visible_workspaces(root: &Node) -> Vec<&Node> {
    root.nodes
        .iter()
        .filter(|o| o.kind == "output" && !o.current.is_empty())
        .filter_map(|o| o.nodes.iter().find(|w| w.kind == "workspace" && w.name == o.current))
        .collect()
}

/// A split (or workspace) left holding only a stack of two or more: its
/// master closed.
pub fn masterless(n: &Node) -> bool {
    matches!(n.nodes.as_slice(), [s] if n.layout == "splith" && s.layout == "splitv" && s.nodes.len() >= 2)
}

/// The first masterless split in `n`, `n` included (tiled only).
fn find_masterless(n: &Node) -> Option<&Node> {
    if masterless(n) {
        return Some(n);
    }
    n.nodes.iter().find_map(find_masterless)
}

/// A game fullscreen-toggle floated is tiled again: if its stack was left
/// without a master meanwhile, it takes that place again.
pub fn restore(root: &Node, id: i64) -> Option<String> {
    let ws = workspace_of(root, id)?;
    let col = find_masterless(ws)?;
    if !contains(&col.nodes[0], id) || parent_of(col, id)?.id != col.nodes[0].id {
        return None;
    }
    let mut c = format!("[con_id={id}] move left");
    c += &unwrap_left(&col.nodes[0], id);
    if let Some(f) = refocus(root) {
        c += &format!("; {f}");
    }
    Some(c)
}

/// Dwindle, after a close or float: each split of two on the workspaces on
/// screen turned to fit its space (sizes as they'll be once turned).
pub fn rebalance(root: &Node) -> Option<String> {
    // guess: a split above was turned, so sizes here are worked out (even
    // shares) rather than read
    fn walk(n: &Node, w: i32, h: i32, guess: bool, out: &mut Vec<String>) {
        let mut layout = n.layout.as_str();
        if let [a, _] = n.nodes.as_slice() {
            let want = split_for(w, h);
            if (layout == "splith" || layout == "splitv") && layout != want {
                // a layout command on a child turns its parent
                out.push(format!("[con_id={}] layout {want}", a.id));
                layout = want;
            }
        }
        let guess = guess || layout != n.layout;
        let k = n.nodes.len().max(1) as i32;
        for c in &n.nodes {
            let (cw, ch) = match (guess, layout) {
                (false, _) => (c.w, c.h),
                (true, "splith") => (w / k, h),
                (true, "splitv") => (w, h / k),
                (true, _) => (w, h), // tabbed: each tab the whole space
            };
            walk(c, cw, ch, guess, out);
        }
    }
    let mut out = Vec::new();
    for ws in visible_workspaces(root) {
        walk(ws, ws.w, ws.h, false, &mut out);
    }
    (!out.is_empty()).then(|| out.join("; "))
}

/// After a window closes or floats: a stack left without its master on a
/// workspace on screen gets its top window as the master (group-end unwraps
/// a stack left with one).
pub fn promote(root: &Node) -> Option<String> {
    let mut out = Vec::new();
    for ws in visible_workspaces(root) {
        let Some(col) = find_masterless(ws).map(|m| &m.nodes[0]) else { continue };
        out.push(format!("[con_id={}] move left", col.nodes[0].id));
        if col.nodes.len() == 2 && col.nodes[1].nodes.is_empty() {
            out.push(format!("[con_id={}] split none", col.nodes[1].id));
        }
    }
    if out.is_empty() {
        return None;
    }
    // a move hands focus to what it moved: put it back
    out.extend(refocus(root));
    Some(out.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(layout: &str, nodes: &str) -> Node {
        Node::from(
            format!(
                r#"{{"id":1,"type":"root","nodes":[{{"id":2,"type":"output","current_workspace":"1","nodes":[{{"id":3,"type":"workspace","name":"1","layout":"{layout}","rect":{{"width":1920,"height":1080}},"nodes":[{nodes}],"floating_nodes":[]}}],"floating_nodes":[]}}],"floating_nodes":[]}}"#
            )
            .as_bytes(),
        )
        .unwrap()
    }
    fn win(id: i64) -> String {
        format!(r#"{{"id":{id},"type":"con","app_id":"a","layout":"none","nodes":[],"floating_nodes":[]}}"#)
    }
    fn focused(id: i64) -> String {
        format!(r#"{{"id":{id},"type":"con","app_id":"a","focused":true,"layout":"none","nodes":[],"floating_nodes":[]}}"#)
    }
    fn sized(id: i64, w: i32, h: i32) -> String {
        format!(r#"{{"id":{id},"type":"con","app_id":"a","layout":"none","rect":{{"width":{w},"height":{h}}},"nodes":[],"floating_nodes":[]}}"#)
    }
    fn sized_con(id: i64, layout: &str, w: i32, h: i32, nodes: &[String]) -> String {
        format!(r#"{{"id":{id},"type":"con","layout":"{layout}","rect":{{"width":{w},"height":{h}}},"nodes":[{}],"floating_nodes":[]}}"#, nodes.join(","))
    }
    fn con(id: i64, layout: &str, nodes: &[String]) -> String {
        format!(r#"{{"id":{id},"type":"con","layout":"{layout}","nodes":[{}],"floating_nodes":[]}}"#, nodes.join(","))
    }
    fn mv(col: i64, id: i64) -> String {
        format!("[con_id={col}] mark --add {MARK}; [con_id={id}] move container to mark {MARK}; [con_id={col}] unmark {MARK}")
    }

    #[test]
    fn normal_mode_windows() {
        let f = |c: &str| Some((c.to_string(), None));
        let cmd = |t: &Node, id: i64| command(t, id, false, None);
        // first and second: left as they open
        assert_eq!(cmd(&ws("splith", &focused(10)), 10), None);
        assert_eq!(cmd(&ws("splith", &format!("{},{}", win(10), focused(11))), 11), None);
        // from the master: to the bottom of the stack
        let t = ws("splith", &format!("{},{},{}", win(10), focused(12), win(11)));
        assert_eq!(cmd(&t, 12), f(&format!("[con_id=11] splitv; {}; [con_id=12] focus", mv(11, 12))));
        let t = ws("splith", &format!("{},{},{}", win(10), focused(13), con(20, "splitv", &[win(11), win(12)])));
        assert_eq!(cmd(&t, 13), f(&format!("{}; [con_id=13] focus", mv(20, 13))));
        // a tab group as the stack: wrapped first
        let t = ws("splith", &format!("{},{},{}", win(10), focused(13), con(20, "tabbed", &[win(11), win(12)])));
        assert_eq!(cmd(&t, 13), Some(("[con_id=20] splitv".to_string(), Some(20))));
        // from the stack: to its bottom, wherever focus is
        let t = ws("splith", &format!("{},{}", win(10), con(20, "splitv", &[win(11), focused(13), win(12)])));
        assert_eq!(cmd(&t, 13), f(&format!("{}; [con_id=13] focus", mv(12, 13))));
                let t = ws("splith", &format!("{},{}", win(10), con(20, "splitv", &[win(11), focused(12)])));
        assert_eq!(cmd(&t, 12), None);
        // the last of three columns: below the one it opened from
        let t = ws("splith", &format!("{},{},{}", win(10), win(11), focused(12)));
        assert_eq!(cmd(&t, 12), f(&format!("[con_id=11] splitv; {}; [con_id=12] focus", mv(11, 12))));
        // a column in the middle: to the next one, the one left unwrapped
        let t = ws("splith", &format!("{},{},{}", win(10), con(20, "splitv", &[win(11), focused(12)]), win(13)));
        assert_eq!(cmd(&t, 12), f(&format!("[con_id=13] splitv; {}; [con_id=11] split none; [con_id=12] focus", mv(13, 12))));
        // in a tab group: left alone
        let t = ws("splith", &format!("{},{}", win(10), con(20, "tabbed", &[win(11), focused(12)])));
        assert_eq!(cmd(&t, 12), None);
        // inside a split made in the dwindle layout: to the bottom of its stack
        let t = ws("splith", &format!("{},{}", win(10), con(20, "splitv", &[con(21, "splith", &[win(11), focused(13), con(22, "splitv", &[win(14), win(15)])]), win(12)])));
        assert_eq!(cmd(&t, 13), f(&format!("{}; [con_id=13] focus", mv(22, 13))));
        // a vertical workspace: moved to the right
        let t = ws("splitv", &format!("{},{}", win(10), focused(11)));
        assert_eq!(cmd(&t, 11), f("[con_id=11] move right; [con_id=10] split none; [con_id=11] focus"));
        // a column with no master: its top becomes the master
        let t = ws("splith", &con(20, "splitv", &[win(10), focused(11)]));
        assert_eq!(cmd(&t, 11), f("[con_id=10] move left; [con_id=11] split none; [con_id=11] focus"));
        // opened without focus: the focus goes back to what had it
        let t = ws("splith", &format!("{},{},{}", focused(10), win(12), win(11)));
        assert_eq!(cmd(&t, 12), f(&format!("[con_id=11] splitv; {}; [con_id=10] focus", mv(11, 12))));
        // focus kept on the window that had it
        let t = ws("splith", &format!("{},{},{}", win(10), focused(12), win(11)));
        assert_eq!(command(&t, 12, false, Some(10)), f(&format!("[con_id=11] splitv; {}; [con_id=10] focus", mv(11, 12))));
        let t = ws("splith", &format!("{},{}", win(10), focused(11)));
        assert_eq!(command(&t, 11, false, Some(10)), f("[con_id=10] focus"));
        // not when it's on another workspace, or when the new one didn't take focus
        assert_eq!(command(&t, 11, false, Some(99)), None);
        let t = ws("splith", &format!("{},{}", focused(10), win(11)));
        assert_eq!(command(&t, 11, false, Some(10)), None);
    }

    #[test]
    fn dwindle_windows() {
        let f = |c: &str| Some((c.to_string(), None));
        let cmd = |t: &Node, id: i64| command(t, id, true, None);
        // first, and the second beside it: left as they open
        assert_eq!(cmd(&ws("splith", &focused(10)), 10), None);
        assert_eq!(cmd(&ws("splith", &format!("{},{}", sized(10, 960, 1055), focused(11))), 11), None);
        // from a tall window (640 of three, so 960x1055 before): split top and bottom
        let t = ws("splith", &format!("{},{},{}", sized(10, 640, 1055), sized(11, 640, 1055), focused(12)));
        assert_eq!(cmd(&t, 12), f(&format!("[con_id=11] splitv; {}; [con_id=12] focus", mv(11, 12))));
        // from a wide one (351 high of three, so 960x526 before): side by side
        let t = ws("splith", &format!("{},{}", sized(10, 960, 1055), con(20, "splitv", &[sized(11, 960, 351), sized(12, 960, 351), focused(13)])));
        assert_eq!(cmd(&t, 13), f(&format!("[con_id=12] splith; {}; [con_id=13] focus", mv(12, 13))));
        // two in a split already the right way: left alone
        let t = ws("splith", &format!("{},{}", sized(10, 960, 1055), con(20, "splitv", &[sized(11, 960, 527), focused(12)])));
        assert_eq!(cmd(&t, 12), None);
        // in a tab group, or opened from a container: left alone
        let t = ws("splith", &format!("{},{}", win(10), con(20, "tabbed", &[win(11), focused(12)])));
        assert_eq!(cmd(&t, 12), None);
        let t = ws("splith", &format!("{},{},{}", win(10), con(20, "splitv", &[win(11), win(12)]), focused(13)));
        assert_eq!(cmd(&t, 13), None);
    }

    #[test]
    fn dwindle_rebalance() {
        // left with a top-and-bottom split filling the screen: turned side by
        // side, and the split inside it (now 960 wide) turned top and bottom
        let inner = sized_con(21, "splith", 1920, 540, &[win(12), win(13)]);
        let t = ws("splith", &sized_con(20, "splitv", 1920, 1080, &[focused(11), inner]));
        assert_eq!(rebalance(&t).as_deref(), Some("[con_id=11] layout splith; [con_id=12] layout splitv"));
        // a split below a row of three, only off once the split above turns:
        // its size is worked out (320x1080), not read (640x540 before)
        let deep = sized_con(22, "splith", 640, 540, &[win(13), win(14)]);
        let mid = sized_con(21, "splith", 1920, 540, &[win(12), deep, win(15)]);
        let t = ws("splith", &sized_con(20, "splitv", 1920, 1080, &[focused(11), mid]));
        assert_eq!(rebalance(&t).as_deref(), Some("[con_id=11] layout splith; [con_id=13] layout splitv"));
        // already fitting: nothing
        let t = ws("splith", &format!("{},{}", sized(10, 960, 1055), sized_con(20, "splitv", 960, 1080, &[focused(11), win(12)])));
        assert_eq!(rebalance(&t), None);
        // a stack of three (master and stack layout): left alone
        let t = ws("splith", &format!("{},{}", sized(10, 960, 1055), sized_con(20, "splith", 960, 1080, &[focused(11), win(12), win(13)])));
        assert_eq!(rebalance(&t), None);
    }

    #[test]
    fn finish_wrapped() {
        // the tab group 20 wrapped in 30: the new window goes in at the bottom
        let t = ws("splith", &format!("{},{},{}", win(10), focused(13), con(30, "splitv", &[con(20, "tabbed", &[win(11), win(12)])])));
        assert_eq!(finish(&t, 20, 13, None), Some(format!("{}; [con_id=13] focus", mv(30, 13))));
        assert_eq!(finish(&t, 20, 13, Some(10)), Some(format!("{}; [con_id=10] focus", mv(30, 13))));
        // moved out of a column of two: the one left unwrapped
        let t = ws("splith", &format!("{},{},{}", win(10), con(21, "splitv", &[win(14), focused(13)]), con(30, "splitv", &[con(20, "tabbed", &[win(11), win(12)])])));
        assert_eq!(finish(&t, 20, 13, None), Some(format!("{}; [con_id=14] split none; [con_id=13] focus", mv(30, 13))));
        // not wrapped after all: nothing
        let t = ws("splith", &format!("{},{},{}", win(10), focused(13), con(20, "tabbed", &[win(11), win(12)])));
        assert_eq!(finish(&t, 20, 13, None), None);
    }

    #[test]
    fn master_closed() {
        let t = ws("splith", &con(20, "splitv", &[win(11), focused(12)]));
        assert_eq!(
            promote(&t).as_deref(),
            Some("[con_id=11] move left; [con_id=12] split none; [con_id=12] focus")
        );
        let t = ws("splith", &con(20, "splitv", &[focused(11), win(12), win(13)]));
        assert_eq!(promote(&t).as_deref(), Some("[con_id=11] move left; [con_id=11] focus"));
        // a stack inside a stack, its master closed
        let t = ws("splith", &format!("{},{}", win(10), con(20, "splitv", &[con(21, "splith", &[con(22, "splitv", &[focused(11), win(12), win(13)])]), win(14)])));
        assert_eq!(promote(&t).as_deref(), Some("[con_id=11] move left; [con_id=11] focus"));
        // a game back from fullscreen-toggle's float: the master again
        let t = ws("splith", &con(20, "splitv", &[win(11), win(12), focused(13)]));
        assert_eq!(restore(&t, 13).as_deref(), Some("[con_id=13] move left; [con_id=13] focus"));
        let t = ws("splith", &format!("{},{}", win(10), con(20, "splitv", &[win(11), focused(13)])));
        assert_eq!(restore(&t, 13), None);
        // on a second screen, not focused: done too
        let t = Node::from(
            format!(
                r#"{{"id":1,"type":"root","nodes":[{{"id":2,"type":"output","current_workspace":"1","nodes":[{{"id":3,"type":"workspace","name":"1","layout":"splith","nodes":[{}],"floating_nodes":[]}}],"floating_nodes":[]}},{{"id":4,"type":"output","current_workspace":"5","nodes":[{{"id":5,"type":"workspace","name":"5","layout":"splith","nodes":[{}],"floating_nodes":[]}},{{"id":6,"type":"workspace","name":"6","layout":"splith","nodes":[{}],"floating_nodes":[]}}],"floating_nodes":[]}}],"floating_nodes":[]}}"#,
                focused(10),
                con(20, "splitv", &[win(11), win(12), win(13)]),
                con(21, "splitv", &[win(14), win(15)])
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(promote(&t).as_deref(), Some("[con_id=11] move left; [con_id=10] focus"));
        // one left in the column: left to group-end
        assert_eq!(promote(&ws("splith", &con(20, "splitv", &[focused(11)]))), None);
        // master and stack both there, or a tab group left: nothing
        assert_eq!(promote(&ws("splith", &format!("{},{}", focused(10), con(20, "splitv", &[win(11), win(12)])))), None);
        assert_eq!(promote(&ws("splith", &con(20, "tabbed", &[focused(11), win(12)]))), None);
    }
}
