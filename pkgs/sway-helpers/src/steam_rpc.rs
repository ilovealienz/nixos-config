//! steam-rpc: the Steam game running, shown as Discord Rich Presence under
//! Discord's own app for that game. Steam starts every game (Proton or not)
//! through `reaper SteamLaunch AppId=N`; the Steam id is matched to a Discord
//! app id from --steam-game, then from $XDG_STATE_HOME/steam-rpc/discord-games
//! ("<steam id> <discord id>" lines). Checked when a window opens or closes,
//! and when the shown game's launcher exits: the launcher waits for the
//! game's other processes (wineserver, say), so it's often still there when
//! the game's window closes. The kernel says when it exits (a pidfd), so
//! nothing is polled.

use crate::ipc::{Sway, WINDOW_EVENT};
use crate::json::WindowEvent;
use crate::{state_file, Config, STACK};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const NAME: &str = "steam-rpc";
/// Discord's socket answers at once; don't hold sway's events up for long
const TIMEOUT: Duration = Duration::from_secs(2);
/// no Discord reply is anywhere near this
const MAX_FRAME: usize = 1 << 20;
/// if the kernel can't say when a process exits (before Linux 5.3): how
/// often the launcher is looked for instead
const FALLBACK: Duration = Duration::from_secs(60);

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    // glibc
    fn syscall(num: i64, ...) -> i64;
    fn poll(fds: *mut PollFd, nfds: u64, timeout: i32) -> i32;
    fn close(fd: i32) -> i32;
}

const SYS_PIDFD_OPEN: i64 = 434;
const POLLIN: i16 = 1;

/// Blocks until process `pid` has exited. False if the kernel can't watch
/// it (no pidfds); true at once if it's already gone.
fn wait_exit(pid: u32) -> bool {
    let fd = unsafe { syscall(SYS_PIDFD_OPEN, pid as i64, 0i64) } as i32;
    if fd < 0 {
        // ESRCH: gone already
        return std::io::Error::last_os_error().raw_os_error() == Some(3);
    }
    let mut p = PollFd { fd, events: POLLIN, revents: 0 };
    // EINTR: poll again
    while unsafe { poll(&mut p, 1, -1) } < 0 && std::io::Error::last_os_error().kind() == ErrorKind::Interrupted {}
    unsafe { close(fd) };
    true
}

/// Watches the launcher of the game just shown, and asks for a check once
/// it has exited. A thread per game, ending with its launcher.
fn watch(tx: &Sender<()>, proc_dir: &'static Path, id: u32, pid: u32) {
    let tx = tx.clone();
    let _ = thread::Builder::new().name("steam-rpc-pid".into()).stack_size(STACK).spawn(move || {
        if !wait_exit(pid) {
            while still_running(proc_dir, id, pid) {
                thread::sleep(FALLBACK);
            }
        }
        let _ = tx.send(());
    });
}

/// The Steam app id in a `reaper SteamLaunch AppId=N -- ...` command line.
fn app_id(cmdline: &[u8]) -> Option<u32> {
    let mut args = cmdline.split(|&b| b == 0);
    let exe = args.next()?;
    if !(exe == b"reaper" || exe.ends_with(b"/reaper")) {
        return None;
    }
    let mut launch = false;
    for a in args {
        if a == b"--" {
            break; // the game's own arguments follow
        }
        if a == b"SteamLaunch" {
            launch = true;
        } else if let Some(id) = a.strip_prefix(b"AppId=") {
            let id: u32 = std::str::from_utf8(id).ok()?.parse().ok()?;
            return (launch && id != 0).then_some(id);
        }
    }
    None
}

/// The running Steam game: its app id and its launcher's pid.
fn running(proc_dir: &Path) -> Option<(u32, u32)> {
    for e in fs::read_dir(proc_dir).ok()?.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if let Some(id) = fs::read(e.path().join("cmdline")).ok().and_then(|c| app_id(&c)) {
            return Some((id, pid));
        }
    }
    None
}

/// Whether launcher `pid` of Steam game `id` is still running.
fn still_running(proc_dir: &Path, id: u32, pid: u32) -> bool {
    fs::read(proc_dir.join(pid.to_string()).join("cmdline")).ok().and_then(|c| app_id(&c)) == Some(id)
}

/// The Discord app id for a Steam app id.
fn discord_id(cfg: &Config, map: &Path, steam: u32) -> Option<String> {
    if let Some((_, d)) = cfg.steam_games.iter().find(|(s, _)| *s == steam) {
        return Some(d.clone());
    }
    let f = fs::File::open(map).ok()?;
    let want = steam.to_string();
    BufReader::new(f).lines().map_while(Result::ok).find_map(|l| {
        let (s, d) = l.split_once(' ')?;
        (s == want && !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then(|| d.to_string())
    })
}

/// Discord's local IPC: frames of u32 op + u32 length + JSON.
struct Rpc {
    s: UnixStream,
}

impl Rpc {
    fn frame(&mut self, op: u32, json: &str) -> Option<()> {
        let mut b = Vec::with_capacity(8 + json.len());
        b.extend_from_slice(&op.to_le_bytes());
        b.extend_from_slice(&(json.len() as u32).to_le_bytes());
        b.extend_from_slice(json.as_bytes());
        self.s.write_all(&b).ok()?;
        let mut head = [0u8; 8];
        self.s.read_exact(&mut head).ok()?;
        let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        if len > MAX_FRAME {
            return None;
        }
        let mut body = vec![0u8; len];
        self.s.read_exact(&mut body).ok()?;
        // op 2 is Discord closing the connection (a bad client id, say)
        (u32::from_le_bytes(head[0..4].try_into().unwrap()) != 2).then_some(())
    }

    /// Connects as Discord app `client` and sets it playing since `start`.
    fn start(dir: &Path, client: &str, pid: u32, start: u64) -> Option<Rpc> {
        let s = (0..10).find_map(|i| UnixStream::connect(dir.join(format!("discord-ipc-{i}"))).ok())?;
        s.set_read_timeout(Some(TIMEOUT)).ok()?;
        s.set_write_timeout(Some(TIMEOUT)).ok()?;
        let mut r = Rpc { s };
        r.frame(0, &format!(r#"{{"v":1,"client_id":"{client}"}}"#))?;
        r.frame(
            1,
            &format!(
                r#"{{"cmd":"SET_ACTIVITY","args":{{"pid":{pid},"activity":{{"timestamps":{{"start":{start}}}}}}},"nonce":"1"}}"#
            ),
        )?;
        Some(r)
    }

    /// Whether Discord still has the connection open.
    fn alive(&self) -> bool {
        if self.s.set_nonblocking(true).is_err() {
            return false;
        }
        let mut b = [0u8; 256];
        let open = match (&self.s).read(&mut b) {
            Ok(0) => false,
            Ok(_) => true, // something Discord sent unasked; it's still there
            Err(e) => e.kind() == ErrorKind::WouldBlock,
        };
        let _ = self.s.set_nonblocking(false);
        open
    }
}

/// What's shown: the Steam game and, once Discord took it, the connection.
#[derive(Default)]
struct Shown {
    game: Option<(u32, u32, u64)>, // steam id, launcher pid, start time
    rpc: Option<Rpc>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Brings what's shown up to date with what's running. A game Discord
/// couldn't take yet (Vesktop not open) is tried again on the next check.
fn check(cfg: &Config, sh: &mut Shown, proc_dir: &Path, run_dir: &Path, map: &Path) {
    let game = running(proc_dir);
    match (game, sh.game) {
        (Some((id, pid)), Some((old, oldpid, _))) if id == old && pid == oldpid => {}
        (Some((id, pid)), _) => {
            sh.rpc = None; // closing the connection clears the old game
            sh.game = Some((id, pid, now()));
        }
        (None, _) => {
            sh.rpc = None;
            sh.game = None;
            return;
        }
    }
    if sh.rpc.as_ref().is_some_and(|r| r.alive()) {
        return;
    }
    let (id, pid, start) = sh.game.unwrap();
    sh.rpc = discord_id(cfg, map, id).and_then(|c| Rpc::start(run_dir, &c, pid, start));
}

pub fn run(cfg: &Config) {
    let mut events = Sway::connect(NAME).subscribe(r#"["window"]"#);
    let Some(run_dir) = runtime_dir() else {
        eprintln!("{NAME}: XDG_RUNTIME_DIR is not set");
        return;
    };
    let _closer = events.closer(); // ends the reader if this returns or panics
    let (tx, rx) = mpsc::channel::<()>();
    let watcher = tx.clone();
    thread::Builder::new()
        .name("steam-rpc-ev".into())
        .stack_size(STACK)
        .spawn(move || {
            while let Some((typ, body)) = events.next() {
                if typ != WINDOW_EVENT {
                    continue;
                }
                let opened_or_closed = WindowEvent::from(&body).is_some_and(|ev| ev.change == "new" || ev.change == "close");
                if opened_or_closed && tx.send(()).is_err() {
                    return;
                }
            }
        })
        .expect("start event reader");

    let map = state_file("steam-rpc/discord-games");
    let proc_dir = Path::new("/proc");
    let mut sh = Shown::default();
    loop {
        let before = sh.game.map(|(id, pid, _)| (id, pid));
        check(cfg, &mut sh, proc_dir, &run_dir, &map);
        // a game newly shown: told when its launcher exits
        if let Some((id, pid, _)) = sh.game.filter(|g| Some((g.0, g.1)) != before) {
            watch(&watcher, proc_dir, id, pid);
        }
        if rx.recv().is_err() {
            panic!("event reader stopped");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;
    use std::thread;

    fn cfg(games: &[(u32, &str)]) -> Config {
        Config {
            groups: Vec::new(),
            title_suffix: String::new(),
            app_group: false,
            master_stack: false,
            steam_games: games.iter().map(|(s, d)| (*s, d.to_string())).collect(),
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("steam-rpc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reads_the_app_id() {
        let c = b"/home/pc/.local/share/Steam/steamrt64/reaper\0SteamLaunch\0AppId=1222670\0--\0/x/_v2-entry-point\0AppId=9\0";
        assert_eq!(app_id(c), Some(1222670));
        assert_eq!(app_id(b"reaper\0SteamLaunch\0AppId=3146520\0--\0game\0"), Some(3146520));
        // not the launcher, not a launch, an id only after "--", zero
        assert_eq!(app_id(b"/bin/sh\0SteamLaunch\0AppId=1\0"), None);
        assert_eq!(app_id(b"reaper\0AppId=1\0"), None);
        assert_eq!(app_id(b"reaper\0SteamLaunch\0--\0AppId=1\0"), None);
        assert_eq!(app_id(b"reaper\0SteamLaunch\0AppId=0\0"), None);
        assert_eq!(app_id(b"reaper\0SteamLaunch\0AppId=x\0"), None);
    }

    #[test]
    fn finds_the_game_in_proc() {
        let p = tmp("proc");
        for (pid, c) in [("12", &b"/usr/bin/sway\0"[..]), ("345", b"x/reaper\0SteamLaunch\0AppId=353540\0--\0g\0"), ("self", b"")] {
            fs::create_dir_all(p.join(pid)).unwrap();
            fs::write(p.join(pid).join("cmdline"), c).unwrap();
        }
        assert_eq!(running(&p), Some((353540, 345)));
        fs::remove_dir_all(p.join("345")).unwrap();
        assert_eq!(running(&p), None);
    }

    #[test]
    fn watches_the_launcher() {
        let p = tmp("watch");
        fs::create_dir_all(p.join("345")).unwrap();
        fs::write(p.join("345/cmdline"), b"x/reaper\0SteamLaunch\0AppId=353540\0--\0g\0").unwrap();
        assert!(still_running(&p, 353540, 345));
        assert!(!still_running(&p, 1, 345)); // another game
        assert!(!still_running(&p, 353540, 346)); // gone
        // its pid taken by something else since
        fs::write(p.join("345/cmdline"), b"/usr/bin/foot\0").unwrap();
        assert!(!still_running(&p, 353540, 345));
    }

    #[test]
    fn waits_for_an_exit() {
        let mut child = std::process::Command::new("sleep").arg("0.3").spawn().unwrap();
        let pid = child.id();
        let t = std::time::Instant::now();
        let reaped = thread::spawn(move || child.wait());
        assert!(wait_exit(pid));
        assert!(t.elapsed() >= Duration::from_millis(250));
        reaped.join().unwrap().unwrap();
        // gone already
        assert!(wait_exit(pid));
    }

    #[test]
    fn looks_up_discord_ids() {
        let d = tmp("map");
        let map = d.join("discord-games");
        fs::write(&map, "1222670 359509007423242240\n3146520 1295159185926783037\nbad line\n5 \n").unwrap();
        let c = cfg(&[(4691990, "111"), (3146520, "222")]);
        assert_eq!(discord_id(&c, &map, 1222670).as_deref(), Some("359509007423242240"));
        assert_eq!(discord_id(&c, &map, 3146520).as_deref(), Some("222")); // config first
        assert_eq!(discord_id(&c, &map, 4691990).as_deref(), Some("111"));
        assert_eq!(discord_id(&c, &map, 5), None);
        assert_eq!(discord_id(&c, &map, 7), None);
        assert_eq!(discord_id(&cfg(&[]), &d.join("missing"), 1222670), None);
    }

    /// A Discord stand-in: replies to every frame and reports what it got,
    /// with "closed" when the client hangs up.
    fn discord(dir: &Path, reply_op: u32) -> mpsc::Receiver<String> {
        let l = UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                loop {
                    let mut head = [0u8; 8];
                    if s.read_exact(&mut head).is_err() {
                        let _ = tx.send("closed".into());
                        break;
                    }
                    let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
                    let mut body = vec![0u8; len];
                    s.read_exact(&mut body).unwrap();
                    let _ = tx.send(format!("{}:{}", u32::from_le_bytes(head[0..4].try_into().unwrap()), String::from_utf8(body).unwrap()));
                    let r = br#"{"evt":"READY"}"#;
                    let mut out = reply_op.to_le_bytes().to_vec();
                    out.extend_from_slice(&(r.len() as u32).to_le_bytes());
                    out.extend_from_slice(r);
                    s.write_all(&out).unwrap();
                }
            }
        });
        rx
    }

    fn recv(rx: &mpsc::Receiver<String>) -> String {
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| "nothing".into())
    }

    #[test]
    fn shows_and_clears_a_game() {
        let d = tmp("rpc");
        let (procd, rund) = (d.join("proc"), d.join("run"));
        fs::create_dir_all(procd.join("99")).unwrap();
        fs::create_dir_all(&rund).unwrap();
        let map = d.join("map");
        fs::write(&map, "1222670 359509007423242240\n").unwrap();
        let c = cfg(&[]);
        let mut sh = Shown::default();

        // a game but no Discord yet: nothing shown, tried again later
        fs::write(procd.join("99/cmdline"), b"reaper\0SteamLaunch\0AppId=1222670\0--\0g\0").unwrap();
        check(&c, &mut sh, &procd, &rund, &map);
        assert!(sh.rpc.is_none() && sh.game.is_some());

        let rx = discord(&rund, 1);
        check(&c, &mut sh, &procd, &rund, &map);
        assert_eq!(recv(&rx), r#"0:{"v":1,"client_id":"359509007423242240"}"#);
        let set = recv(&rx);
        assert!(set.starts_with(r#"1:{"cmd":"SET_ACTIVITY","args":{"pid":99,"activity":{"timestamps":{"start":"#), "{set}");
        assert!(sh.rpc.is_some());

        // other windows: nothing sent again
        check(&c, &mut sh, &procd, &rund, &map);
        assert_eq!(rx.recv_timeout(Duration::from_millis(300)).ok(), None);

        // the game ends: the connection closes, which clears it
        fs::remove_dir_all(procd.join("99")).unwrap();
        check(&c, &mut sh, &procd, &rund, &map);
        assert_eq!(recv(&rx), "closed");
        assert!(sh.rpc.is_none() && sh.game.is_none());

        // a game Discord doesn't know: nothing sent
        fs::create_dir_all(procd.join("7")).unwrap();
        fs::write(procd.join("7/cmdline"), b"reaper\0SteamLaunch\0AppId=4691990\0").unwrap();
        check(&c, &mut sh, &procd, &rund, &map);
        assert!(sh.rpc.is_none());
        assert_eq!(rx.recv_timeout(Duration::from_millis(300)).ok(), None);
    }

    #[test]
    fn a_refused_client_id_is_not_kept() {
        let d = tmp("refused");
        let rx = discord(&d, 2);
        assert!(Rpc::start(&d, "1", 1, 0).is_none());
        assert!(recv(&rx).starts_with("0:"));
    }
}
