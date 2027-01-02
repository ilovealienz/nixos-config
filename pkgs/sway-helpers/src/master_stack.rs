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
//! In both, a window taken off floating or sent from another workspace is
//! placed like a new one, and a binding with "split" lets the next window
//! open where sway puts it. Runs in app-group's thread.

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

/// Whether the tiled window `id` is somewhere inside a tab group in `n`
/// (in a tab, or in a split that is a tab).
fn in_group(n: &Node, id: i64) -> bool {
    n.nodes.iter().any(|c| {
        contains(c, id) && (((n.layout == "tabbed" || n.layout == "stacked") && n.kind == "con") || in_group(c, id))
    })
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

/// Whether the binding's command sends a window to another workspace or
/// output ("move container to workspace 1", not "move workspace to ...").
pub fn sends_away(command: &str) -> bool {
    command.split([';', ',']).any(|part| {
        let w: Vec<&str> = part.split_whitespace().collect();
        w.first() == Some(&"move") && w.get(1) != Some(&"workspace") && w.iter().any(|x| *x == "workspace" || *x == "output")
    })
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
/// it right after that one) gets its space split. Sent from another
/// workspace, it lands after the last column: the last window in that gets
/// split.
fn dwindle(parent: &Node, id: i64) -> Option<Result<String, i64>> {
    let i = parent.nodes.iter().position(|n| n.id == id)?;
    let before = parent.nodes.get(i.checked_sub(1)?)?;
    let mut from = before;
    while !from.nodes.is_empty() {
        if from.layout != "splith" && from.layout != "splitv" {
            return None; // tab groups are left alone
        }
        from = from.nodes.last()?;
    }
    // its size before: sway gave the new one an even share, taken from all
    let n = parent.nodes.len() as i32;
    let (w, h) = match parent.layout.as_str() {
        "splith" => (from.w * n / (n - 1), from.h),
        "splitv" => (from.w, from.h * n / (n - 1)),
        _ => return None, // tab groups are left alone
    };
    let split = split_for(w, h);
    if n == 2 && parent.layout == split && from.id == before.id {
        return None; // already split that way
    }
    Some(Ok(format!("[con_id={}] {split}; {}", from.id, after(from.id, id))))
}

/// The sway commands that move new (or no longer floating) tiled window `id`
/// into place.
pub fn command(root: &Node, id: i64, dwindle_mode: bool) -> Option<Plan> {
    let ws = workspace_of(root, id)?;
    // tab groups are left alone, and what's in their tabs
    if in_group(ws, id) {
        return None;
    }
    let parent = parent_of(ws, id)?;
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
            if let Some(f) = refocus(root) {
                c += &format!("; {f}");
            }
            Some((c, None))
        }
        Some(Err(stack)) => Some((format!("[con_id={stack}] splitv"), Some(stack))),
        None => None,
    }
}

/// The second half of a plan: `stack` has been wrapped in a vertical
/// container, and `id` goes to its bottom.
pub fn finish(root: &Node, stack: i64, id: i64) -> Option<String> {
    let w = parent_of(root, stack)?;
    if w.kind != "con" || w.layout != "splitv" || w.nodes.len() != 1 {
        return None;
    }
    let mut c = after(w.id, id);
    if let Some(p) = parent_of(root, id) {
        c += &unwrap_left(p, id);
    }
    if let Some(f) = refocus(root) {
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

// ── Super+Ctrl+k / Super+Ctrl+j: run as `sway-helpers master` / `rotate` ──

/// The windows of workspace `ws` in order (the master first), a tab group
/// counting as one.
fn units(n: &Node, out: &mut Vec<i64>) {
    for c in &n.nodes {
        if c.nodes.is_empty() || c.layout == "tabbed" || c.layout == "stacked" {
            out.push(c.id);
        } else {
            units(c, out);
        }
    }
}

/// The focused tiled window's workspace, its windows in order, and which of
/// them has focus.
fn focused_units(root: &Node) -> Option<(Vec<i64>, usize)> {
    let mut focus = None;
    root.each(&mut |n| {
        if n.focused && n.kind == "con" {
            focus = Some(n.id);
        }
    });
    let focus = focus?;
    let ws = workspace_of(root, focus)?;
    let mut list = Vec::new();
    units(ws, &mut list);
    let at = list.iter().position(|&u| contains_id(ws, u, focus))?;
    Some((list, at))
}

/// Whether unit `u` (somewhere in `ws`) is or holds window `id`.
fn contains_id(ws: &Node, u: i64, id: i64) -> bool {
    fn find(n: &Node, u: i64) -> Option<&Node> {
        if n.id == u {
            return Some(n);
        }
        n.nodes.iter().find_map(|c| find(c, u))
    }
    find(ws, u).is_some_and(|n| contains(n, id))
}

/// The focused window becomes the master (swapped with it); the master
/// focused: swapped with the next window. Focus stays on the window.
pub fn make_master(root: &Node) -> Option<String> {
    let (list, at) = focused_units(root)?;
    let other = if at == 0 { *list.get(1)? } else { list[0] };
    Some(format!("[con_id={}] swap container with con_id {other}", list[at]))
}

/// Every window moves one place on: the master to the end, the next one up
/// to master. Focus stays on the window it was on.
pub fn rotate(root: &Node) -> Option<String> {
    let (list, _) = focused_units(root)?;
    if list.len() < 2 {
        return None;
    }
    let first = list[0];
    let mut c: Vec<String> = list[1..].iter().map(|u| format!("[con_id={first}] swap container with con_id {u}")).collect();
    c.extend(refocus(root));
    Some(c.join("; "))
}

// ── Super+g: run as `sway-helpers group` ──

/// The focused tiled window, its workspace and what holds it.
fn focus_in(root: &Node) -> Option<(&Node, &Node)> {
    let mut focus = None;
    root.each(&mut |n| {
        if n.focused && n.kind == "con" {
            focus = Some(n.id);
        }
    });
    let ws = workspace_of(root, focus?)?;
    Some((ws, parent_of(ws, focus?)?))
}

/// The windows in `n`, in order.
fn windows(n: &Node, out: &mut Vec<i64>) {
    for c in &n.nodes {
        if c.nodes.is_empty() {
            out.push(c.id);
        } else {
            windows(c, out);
        }
    }
}

/// Super+g: in a tab group, splits it up (`ungroup`); otherwise the focused
/// window and everything beside it (splits and groups in it included) become
/// one tab group, in their order on screen.
pub fn group(root: &Node, dwindle: bool) -> String {
    let Some((_, p)) = focus_in(root) else { return "layout tabbed".into() };
    if p.layout == "tabbed" || p.layout == "stacked" {
        return ungroup(root, dwindle);
    }
    if p.nodes.iter().all(|n| n.nodes.is_empty()) {
        return "layout tabbed".into();
    }
    let mut w = Vec::new();
    windows(p, &mut w);
    // all into the first one's container, which then becomes the group
    let mut c: Vec<String> = w.windows(2).map(|x| after(x[0], x[1])).collect();
    c.push(format!("[con_id={}] layout tabbed", w[0]));
    c.extend(refocus(root));
    c.join("; ")
}

/// The focused window's tab group split up in the layout in use. Master and
/// stack: a group that's all the workspace holds gets a master and stack, a
/// group as the master keeps its first window there and sends the rest to
/// the stack. Dwindle: its windows split its space as if opened in turn.
/// Otherwise (or with containers in the group) it gets back the split it
/// had before.
fn ungroup(root: &Node, dwindle: bool) -> String {
    const BACK: &str = "layout toggle split";
    let Some((ws, g)) = focus_in(root) else { return BACK.into() };
    if !(g.layout == "tabbed" || g.layout == "stacked") || g.nodes.len() < 2 || g.nodes.iter().any(|n| !n.nodes.is_empty()) {
        return BACK.into();
    }
    let u: Vec<i64> = g.nodes.iter().map(|n| n.id).collect();
    // nesting with one child each down to the group: it's all the workspace holds
    let mut n = ws;
    while n.id != g.id && n.nodes.len() == 1 {
        n = &n.nodes[0];
    }
    let whole = n.id == g.id;
    let mut c = Vec::new();
    if dwindle {
        let (mut w, mut h) = (g.w, g.h);
        let mut split = split_for(w, h);
        c.push(format!("[con_id={}] layout {split}", u[0]));
        for i in 1..u.len() - 1 {
            if split == "splith" { w /= 2 } else { h /= 2 }
            split = split_for(w, h);
            c.push(format!("[con_id={}] {split}", u[i]));
            c.push(after(u[i], u[i + 1]));
        }
    } else if whole {
        c.push(format!("[con_id={}] layout splith", u[0]));
        if u.len() > 2 {
            c.push(format!("[con_id={}] splitv", u[1]));
            for i in 2..u.len() {
                c.push(after(u[i - 1], u[i]));
            }
        }
    } else if let [m, s] = ws.nodes.as_slice() {
        // the master: the rest to the bottom of the stack (a window or a column)
        if ws.layout != "splith" || m.id != g.id {
            return BACK.into();
        }
        let Ok(first) = bottom_of(s, u[1]) else { return BACK.into() };
        c.push(first);
        for i in 2..u.len() {
            c.push(after(u[i - 1], u[i]));
        }
        c.push(format!("[con_id={}] split none", u[0]));
    } else {
        return BACK.into();
    }
    c.extend(refocus(root));
    c.join("; ")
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
        // tab groups are left alone, and what's in their tabs
        if n.kind == "con" && (n.layout == "tabbed" || n.layout == "stacked") {
            return;
        }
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
                (true, _) => (w, h),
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
        let cmd = |t: &Node, id: i64| command(t, id, false);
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
    }

    #[test]
    fn dwindle_windows() {
        let f = |c: &str| Some((c.to_string(), None));
        let cmd = |t: &Node, id: i64| command(t, id, true);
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
        // in a tab group: left alone
        let t = ws("splith", &format!("{},{}", win(10), con(20, "tabbed", &[win(11), focused(12)])));
        assert_eq!(cmd(&t, 12), None);
        // sent from another workspace, after a column (640 wide of three, so
        // 960x527 before): the last window in it is split side by side
        let t = ws("splith", &format!("{},{},{}", sized(10, 640, 1055), sized_con(20, "splitv", 640, 1055, &[sized(11, 640, 527), sized(12, 640, 527)]), win(13)));
        assert_eq!(cmd(&t, 13), f(&format!("[con_id=12] splith; {}", mv(12, 13))));
        // after a tab group: left alone
        let t = ws("splith", &format!("{},{},{}", win(10), con(20, "tabbed", &[win(11), win(12)]), win(13)));
        assert_eq!(cmd(&t, 13), None);
    }

    #[test]
    fn sent_away() {
        assert!(sends_away("move container to workspace number 1"));
        assert!(sends_away("move to workspace 3"));
        assert!(sends_away("move container to output left, focus output left"));
        assert!(!sends_away("move workspace to output left"));
        assert!(!sends_away("move left"));
        assert!(!sends_away("workspace number 1"));
        // the normal layout puts a window sent over at the bottom of the stack
        let t = ws("splith", &format!("{},{},{}", win(10), con(20, "splitv", &[win(11), win(12)]), win(13)));
        assert_eq!(command(&t, 13, false), Some((mv(20, 13), None)));
        // beside a lone master: left as it lands
        assert_eq!(command(&ws("splith", &format!("{},{}", win(10), win(13))), 13, false), None);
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
    fn master_and_rotate() {
        // master | stack of two, the bottom of the stack focused
        let t = ws("splith", &format!("{},{}", win(10), con(20, "splitv", &[win(11), focused(12)])));
        assert_eq!(make_master(&t).as_deref(), Some("[con_id=12] swap container with con_id 10"));
        assert_eq!(
            rotate(&t).as_deref(),
            Some("[con_id=10] swap container with con_id 11; [con_id=10] swap container with con_id 12; [con_id=12] focus")
        );
        // the master focused: swapped with the next
        let t = ws("splith", &format!("{},{}", focused(10), con(20, "splitv", &[win(11), win(12)])));
        assert_eq!(make_master(&t).as_deref(), Some("[con_id=10] swap container with con_id 11"));
        // a tab group moves as one
        let t = ws("splith", &format!("{},{}", win(10), con(20, "tabbed", &[win(11), focused(12)])));
        assert_eq!(make_master(&t).as_deref(), Some("[con_id=20] swap container with con_id 10"));
        // one window, or nothing tiled focused: nothing
        assert_eq!(make_master(&ws("splith", &focused(10))), None);
        assert_eq!(rotate(&ws("splith", &focused(10))), None);
        assert_eq!(make_master(&ws("splith", &win(10))), None);
    }

    #[test]
    fn finish_wrapped() {
        // the tab group 20 wrapped in 30: the new window goes in at the bottom
        let t = ws("splith", &format!("{},{},{}", win(10), focused(13), con(30, "splitv", &[con(20, "tabbed", &[win(11), win(12)])])));
        assert_eq!(finish(&t, 20, 13), Some(format!("{}; [con_id=13] focus", mv(30, 13))));
        // moved out of a column of two: the one left unwrapped
        let t = ws("splith", &format!("{},{},{}", win(10), con(21, "splitv", &[win(14), focused(13)]), con(30, "splitv", &[con(20, "tabbed", &[win(11), win(12)])])));
        assert_eq!(finish(&t, 20, 13), Some(format!("{}; [con_id=14] split none; [con_id=13] focus", mv(30, 13))));
        // not wrapped after all: nothing
        let t = ws("splith", &format!("{},{},{}", win(10), focused(13), con(20, "tabbed", &[win(11), win(12)])));
        assert_eq!(finish(&t, 20, 13), None);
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

    #[test]
    fn ungroups() {
        let back = "layout toggle split";
        let grp = |n: &[String]| sized_con(20, "tabbed", 1920, 1080, n);
        let three = [win(10), focused(11), win(12)];
        // all the workspace holds: master and stack
        assert_eq!(
            ungroup(&ws("splith", &grp(&three)), false),
            format!("[con_id=10] layout splith; [con_id=11] splitv; {}; [con_id=11] focus", mv(11, 12))
        );
        assert_eq!(ungroup(&ws("splith", &grp(&[win(10), focused(11)])), false), "[con_id=10] layout splith; [con_id=11] focus");
        // dwindle: each split fits its space
        assert_eq!(
            ungroup(&ws("splith", &grp(&[win(10), focused(11), win(12), win(13)])), true),
            format!(
                "[con_id=10] layout splith; [con_id=11] splitv; {}; [con_id=12] splith; {}; [con_id=11] focus",
                mv(11, 12),
                mv(12, 13)
            )
        );
        // the master: the rest to the bottom of the stack
        let t = ws("splith", &format!("{},{}", grp(&three), con(30, "splitv", &[win(31), win(32)])));
        assert_eq!(ungroup(&t, false), format!("{}; {}; [con_id=10] split none; [con_id=11] focus", mv(30, 11), mv(11, 12)));
        // in the stack, or holding a split: the split it had
        let t = ws("splith", &format!("{},{}", win(31), grp(&three)));
        assert_eq!(ungroup(&t, false), back);
        assert_eq!(ungroup(&ws("splith", &grp(&[focused(10), con(21, "splitv", &[win(11), win(12)])])), false), back);
        // not in a group
        assert_eq!(ungroup(&ws("splith", &focused(10)), false), back);
    }

    #[test]
    fn groups() {
        // windows only: the split becomes the group
        assert_eq!(group(&ws("splith", &format!("{},{}", focused(10), win(11))), false), "layout tabbed");
        // master and stack: all flat, in order
        let t = ws("splith", &format!("{},{}", focused(10), con(20, "splitv", &[win(11), win(12)])));
        assert_eq!(group(&t, false), format!("{}; {}; [con_id=10] layout tabbed; [con_id=10] focus", mv(10, 11), mv(11, 12)));
        // beside a group: its tabs kept in order around the window
        let t = ws("splith", &format!("{},{}", con(20, "tabbed", &[win(11), win(12)]), focused(13)));
        assert_eq!(group(&t, false), format!("{}; {}; [con_id=11] layout tabbed; [con_id=13] focus", mv(11, 12), mv(12, 13)));
        // in a group: split up
        assert_eq!(group(&ws("splith", &sized_con(20, "tabbed", 1920, 1080, &[focused(10), win(11)])), false), "[con_id=10] layout splith; [con_id=10] focus");
    }
}
