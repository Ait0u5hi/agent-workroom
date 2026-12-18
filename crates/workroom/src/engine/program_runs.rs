//! A program's own sign-in, update or install, run by Workroom in a terminal of its own and shown on the page.
//!
//! Only commands from a fixed list run here (`AgentKind::sign_in_args`, `update_args`, `install_line`): the page names
//! an account and what to do, never a command. Each runs on this machine, outside the sandbox, as the person, with
//! Workroom's own environment and the account's folder variable (`COPILOT_HOME`, `CLAUDE_CONFIG_DIR`), and without a
//! display (`DISPLAY` and `WAYLAND_DISPLAY` are taken out), so a program signs in the way it does over SSH: it prints
//! a link and a code, and the person opens the link in their own browser. It gets a terminal (a pseudo-terminal of
//! its own, 100 columns), so a program that asks a question (Copilot's "store the token in a plain text file?") can
//! be answered from the page. What it prints is kept in memory, with the terminal's colour and cursor codes taken
//! out, at most the last 400 lines, and is not written to the record or to any file; the record has that a run
//! started and how it ended. A run is stopped after 15 minutes. Workroom never reads what the program keeps.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// How long a run may last before it is stopped.
const RUN_TIME: Duration = Duration::from_secs(15 * 60);
/// The most lines of what a run printed that are kept.
const MAX_LINES: usize = 400;
/// The longest line kept, in bytes.
const MAX_LINE: usize = 4000;
/// An ended run is let go after this long.
const KEEP_ENDED: Duration = Duration::from_secs(3600);
/// The terminal's size.
const COLUMNS: u16 = 100;
const ROWS: u16 = 40;

/// What a run does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum What {
    SignIn,
    Update,
    Install,
}

impl What {
    pub(crate) fn parse(word: &str) -> Option<What> {
        match word {
            "sign_in" => Some(What::SignIn),
            "update" => Some(What::Update),
            "install" => Some(What::Install),
            _ => None,
        }
    }
    pub(crate) fn word(self) -> &'static str {
        match self {
            What::SignIn => "sign_in",
            What::Update => "update",
            What::Install => "install",
        }
    }
}

/// The terminal's text as a person reads it: the colour and cursor codes taken out, a line drawn again over itself
/// (a spinner, a progress bar) kept as its last drawing.
#[derive(Default)]
pub(crate) struct Screen {
    lines: VecDeque<Vec<u8>>,
    line: Vec<u8>,
    /// Inside an escape code: 0 none, 1 after ESC, 2 a CSI code (`ESC [`), 3 an OSC string (`ESC ]`), 4 an ESC inside
    /// an OSC string.
    esc: u8,
    /// A carriage return was the last byte: the next one either ends the line (`\r\n`) or draws it again.
    cr: bool,
}

impl Screen {
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match self.esc {
                1 => {
                    self.esc = match b {
                        b'[' => 2,
                        b']' => 3,
                        _ => 0,
                    };
                    continue;
                }
                2 => {
                    if (0x40..=0x7e).contains(&b) {
                        self.esc = 0;
                    }
                    continue;
                }
                3 => {
                    self.esc = match b {
                        0x07 => 0,
                        0x1b => 4,
                        _ => 3,
                    };
                    continue;
                }
                4 => {
                    self.esc = if b == b'\\' { 0 } else { 3 };
                    continue;
                }
                _ => {}
            }
            if self.cr && b != b'\n' && b != b'\r' {
                // A line drawn again over itself: what follows replaces it. (The terminal turns a program's "\r\n"
                // into "\r\r\n": two returns end the line as one does.)
                self.line.clear();
            }
            self.cr = false;
            match b {
                0x1b => self.esc = 1,
                b'\r' => self.cr = true,
                b'\n' => self.end_line(),
                0x08 => {
                    self.line.pop();
                }
                b'\t' => self.push(b' '),
                b if b < 0x20 || b == 0x7f => {}
                b => self.push(b),
            }
        }
    }

    fn push(&mut self, b: u8) {
        if self.line.len() < MAX_LINE {
            self.line.push(b);
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        self.lines.push_back(line);
        while self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }

    /// Everything kept, one line after another, the line being drawn last.
    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        for l in self.lines.iter().chain(std::iter::once(&self.line)) {
            out.push_str(String::from_utf8_lossy(l).trim_end());
            out.push('\n');
        }
        out.trim_end_matches('\n').to_string()
    }
}

struct Shared {
    screen: Screen,
    /// How it ended: its exit code, or the signal that ended it as a negative number.
    ended: Option<i32>,
    /// Stopped by the person or by its time.
    stopped: Option<&'static str>,
    ended_at: Option<Instant>,
}

/// One run, as long as it is kept.
pub(crate) struct Run {
    pub(crate) id: u64,
    pub(crate) account: String,
    pub(crate) kind: String,
    pub(crate) what: What,
    /// The words a person would type for it, as the page shows them.
    pub(crate) command: String,
    pub(crate) started: i64,
    pid: i32,
    input: Mutex<File>,
    shared: Arc<Mutex<Shared>>,
}

impl Run {
    pub(crate) fn running(&self) -> bool {
        lock(&self.shared).ended.is_none()
    }

    pub(crate) fn view(&self) -> Value {
        let s = lock(&self.shared);
        let text = s.screen.text();
        json!({
            "id": self.id,
            "account": self.account,
            "kind": self.kind,
            "what": self.what.word(),
            "command": self.command,
            "started": self.started,
            "running": s.ended.is_none(),
            "exit_code": s.ended.filter(|c| *c >= 0),
            "ok": s.ended == Some(0),
            "stopped": s.stopped,
            "links": links(&text),
            "output": text,
        })
    }

    /// Types `text` and Enter into the program's terminal.
    pub(crate) fn type_line(&self, text: &str) -> Result<(), String> {
        if !self.running() {
            return Err("it has ended".into());
        }
        let line: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(2000)
            .collect();
        let mut w = self.input.lock().unwrap_or_else(|p| p.into_inner());
        w.write_all(line.as_bytes())
            .and_then(|_| w.write_all(b"\r"))
            .and_then(|_| w.flush())
            .map_err(|e| format!("it could not be written to: {e}"))
    }

    pub(crate) fn stop(&self, why: &'static str) {
        {
            let mut s = lock(&self.shared);
            if s.ended.is_some() {
                return;
            }
            s.stopped.get_or_insert(why);
        }
        stop_group(self.pid);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ends the run's process group: what it started ends with it.
fn stop_group(pid: i32) {
    let Some(pid) = rustix::process::Pid::from_raw(pid) else {
        return;
    };
    let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::TERM);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    });
}

/// The web addresses in what a run printed, in order, each once: the link a sign-in asks the person to open.
pub(crate) fn links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in
        text.split(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"' || c == '\'')
    {
        let Some(at) = word.find("https://") else {
            continue;
        };
        let link = word[at..].trim_end_matches(['.', ',', ')', ']', ';', ':']);
        if link.len() > "https://".len() && !out.iter().any(|l| l == link) {
            out.push(link.to_string());
        }
    }
    out
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static RUNS: LazyLock<Mutex<Vec<Arc<Run>>>> = LazyLock::new(Default::default);

/// The run of this account and kind of work that is running, when there is one.
pub(crate) fn running(account: &str, what: What) -> Option<Arc<Run>> {
    lock(&RUNS)
        .iter()
        .find(|r| r.account == account && r.what == what && r.running())
        .cloned()
}

pub(crate) fn get(id: u64) -> Option<Arc<Run>> {
    lock(&RUNS).iter().find(|r| r.id == id).cloned()
}

/// The runs kept, newest first.
pub(crate) fn all() -> Vec<Arc<Run>> {
    let mut v: Vec<_> = lock(&RUNS).iter().cloned().collect();
    v.reverse();
    v
}

/// What to start: the program and its words, the variables set for it, and the words shown for it.
pub(crate) struct Start {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub command: String,
    pub account: String,
    pub kind: String,
    pub what: What,
    /// Called once with its exit code (or the negative signal), when it has ended.
    pub on_end: OnEnd,
}

/// What is done once a run has ended, with its exit code (or the negative signal).
pub(crate) type OnEnd = Box<dyn FnOnce(&Run, Option<i32>) + Send>;

/// A new pseudo-terminal: the side Workroom reads and writes, and the side the program is given.
fn terminal() -> Result<(OwnedFd, OwnedFd), String> {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)
        .map_err(|e| format!("no terminal could be opened: {e}"))?;
    grantpt(&master).map_err(|e| format!("the terminal could not be set up: {e}"))?;
    unlockpt(&master).map_err(|e| format!("the terminal could not be set up: {e}"))?;
    let name =
        ptsname(&master, Vec::new()).map_err(|e| format!("the terminal has no name: {e}"))?;
    let side = rustix::fs::open(
        name.as_c_str(),
        rustix::fs::OFlags::RDWR | rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|e| format!("the terminal could not be opened: {e}"))?;
    let _ = rustix::termios::tcsetwinsize(
        &side,
        rustix::termios::Winsize {
            ws_row: ROWS,
            ws_col: COLUMNS,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    );
    Ok((master, side))
}

/// Starts a run in a terminal of its own and keeps it. Runs that ended long ago are let go.
pub(crate) fn start(s: Start) -> Result<Arc<Run>, String> {
    let (master, side) = terminal()?;
    let file = |fd: &OwnedFd| -> Result<File, String> {
        fd.as_fd()
            .try_clone_to_owned()
            .map(File::from)
            .map_err(|e| format!("the terminal could not be shared: {e}"))
    };
    let mut cmd = Command::new(&s.program);
    cmd.args(&s.args)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("TERM", "xterm-256color")
        .env("COLUMNS", COLUMNS.to_string())
        .env("LINES", ROWS.to_string())
        .envs(s.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::from(file(&side)?))
        .stdout(Stdio::from(file(&side)?))
        .stderr(Stdio::from(file(&side)?));
    // SAFETY: the closure runs in the child between fork and exec and makes only system calls (setsid, an ioctl),
    // which are async-signal-safe; it touches no memory of the parent's. The terminal becomes the new session's own,
    // so the program can ask a question there; when Workroom ends, its side of the terminal closes and the program
    // is hung up on. (Not a parent-death signal: that follows the thread that started it, which is a request's, and
    // ends with the request.)
    #[allow(unsafe_code)]
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::setsid()?;
            rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?;
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{} could not be started: {e}", s.program.display()))?;
    drop(side);
    // Kept from the start of its command, so a reload of the page finds it again.
    drop(cmd);
    let shared = Arc::new(Mutex::new(Shared {
        screen: Screen::default(),
        ended: None,
        stopped: None,
        ended_at: None,
    }));
    let run = Arc::new(Run {
        id: NEXT.fetch_add(1, Ordering::SeqCst),
        account: s.account,
        kind: s.kind,
        what: s.what,
        command: s.command,
        started: super::now(),
        pid: child.id() as i32,
        input: Mutex::new(file(&master)?),
        shared: shared.clone(),
    });
    {
        let mut runs = lock(&RUNS);
        runs.retain(|r| {
            r.running()
                || lock(&r.shared)
                    .ended_at
                    .is_none_or(|t| t.elapsed() < KEEP_ENDED)
        });
        while runs.len() >= 20 {
            runs.remove(0);
        }
        runs.push(run.clone());
    }
    // Read what it prints until its terminal closes.
    let mut reader = File::from(master);
    let screen = shared.clone();
    let reading = std::thread::Builder::new()
        .name("program-run-read".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => lock(&screen).screen.feed(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    // EIO: every holder of the program's side has closed it.
                    Err(_) => break,
                }
            }
        })
        .map_err(|e| format!("could not read the program: {e}"))?;
    let ended = run.clone();
    let on_end = s.on_end;
    std::thread::Builder::new()
        .name("program-run-wait".into())
        .spawn(move || {
            let started = Instant::now();
            let code = loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        use std::os::unix::process::ExitStatusExt;
                        break status.code().or(status.signal().map(|s| -s));
                    }
                    Ok(None) => {}
                    Err(_) => break None,
                }
                if started.elapsed() > RUN_TIME {
                    ended.stop("it ran for 15 minutes");
                }
                std::thread::sleep(Duration::from_millis(200));
            };
            // What it printed last is read before the end is said: its terminal closes when it does.
            let until = Instant::now() + Duration::from_secs(2);
            while !reading.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            {
                let mut s = lock(&ended.shared);
                s.ended = Some(code.unwrap_or(-1));
                s.ended_at = Some(Instant::now());
            }
            // Anything it left running in its group ends too.
            stop_group(ended.pid);
            on_end(&ended, code);
        })
        .map_err(|e| format!("could not wait for the program: {e}"))?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(bytes: &[u8]) -> String {
        let mut s = Screen::default();
        // In two pieces, split inside an escape code, as a read may split them.
        let (a, b) = bytes.split_at(bytes.len() / 2);
        s.feed(a);
        s.feed(b);
        s.text()
    }

    #[test]
    fn the_terminal_codes_are_taken_out_and_a_line_drawn_again_keeps_its_last_drawing() {
        let printed = b"\x1b[1mTo authenticate\x1b[0m, visit \x1b]8;;https://github.com/login/device\x07https://github.com/login/device\x1b]8;;\x07\r\r\n\
            and enter code \x1b[33mABCD-1234\x1b[0m\r\n\
            Waiting |\rWaiting /\rWaiting -\r\n\
            Store token in plaintext? (y/N) \x08";
        let text = screen(printed);
        assert_eq!(
            text,
            "To authenticate, visit https://github.com/login/device\nand enter code ABCD-1234\nWaiting -\nStore token in plaintext? (y/N)"
        );
        assert_eq!(
            links(&text),
            vec!["https://github.com/login/device".to_string()]
        );
    }

    #[test]
    fn only_the_last_lines_are_kept() {
        let mut s = Screen::default();
        for i in 0..(MAX_LINES + 50) {
            s.feed(format!("line {i}\n").as_bytes());
        }
        let text = s.text();
        assert!(text.starts_with("line 50\n"), "{}", &text[..20]);
        assert_eq!(text.lines().count(), MAX_LINES);
    }

    #[test]
    fn links_are_found_once_without_what_follows_them() {
        assert_eq!(
            links("Open https://a.example/x?y=1. Then (https://b.example/z) and https://a.example/x?y=1"),
            vec!["https://a.example/x?y=1".to_string(), "https://b.example/z".to_string()]
        );
        assert!(links("no link http://plain.example here").is_empty());
    }

    #[test]
    fn a_run_asks_in_its_terminal_takes_an_answer_and_says_how_it_ended() {
        let (tx, rx) = std::sync::mpsc::channel();
        let run = start(Start {
            program: PathBuf::from("/bin/sh"),
            args: vec![
                "-c".into(),
                "[ -t 0 ] && echo 'on a terminal'; echo \"cols $COLUMNS display ${DISPLAY:-none}\"; printf 'Store it? (y/N) '; read a; echo \"answered $a\"; exit 3".into(),
            ],
            env: vec![("SEEN".into(), "1".into())],
            command: "sh".into(),
            account: "test-account".into(),
            kind: "copilot".into(),
            what: What::SignIn,
            on_end: Box::new(move |_, code| {
                let _ = tx.send(code);
            }),
        })
        .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !run.view()["output"].as_str().unwrap().contains("(y/N)") && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(running("test-account", What::SignIn).is_some());
        run.type_line("y\u{7}").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), Some(3));
        let v = run.view();
        let out = v["output"].as_str().unwrap();
        assert!(
            out.contains("on a terminal") && out.contains("cols 100 display none"),
            "{out}"
        );
        assert!(out.contains("answered y"), "{out}");
        assert_eq!(
            (
                v["running"].clone(),
                v["exit_code"].clone(),
                v["ok"].clone()
            ),
            (json!(false), json!(3), json!(false))
        );
        assert!(run.type_line("again").is_err());
        assert!(get(run.id).is_some() && running("test-account", What::SignIn).is_none());
    }

    #[test]
    fn a_run_outlives_the_thread_that_started_it() {
        // As a request's thread starts it and ends at once.
        let run = std::thread::spawn(|| {
            start(Start {
                program: PathBuf::from("/bin/sh"),
                args: vec!["-c".into(), "sleep 1; echo still here".into()],
                env: vec![],
                command: "sh".into(),
                account: "thread-account".into(),
                kind: "claude".into(),
                what: What::SignIn,
                on_end: Box::new(|_, _| {}),
            })
            .unwrap()
        })
        .join()
        .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while run.running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let v = run.view();
        assert_eq!(
            (v["exit_code"].clone(), v["output"].clone()),
            (json!(0), json!("still here")),
            "{v}"
        );
    }

    #[test]
    fn a_run_stopped_by_the_person_ends_and_says_so() {
        let run = start(Start {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "sleep 60 & sleep 60".into()],
            env: vec![],
            command: "sh".into(),
            account: "stop-account".into(),
            kind: "claude".into(),
            what: What::Update,
            on_end: Box::new(|_, _| {}),
        })
        .unwrap();
        run.stop("stopped on the page");
        let until = Instant::now() + Duration::from_secs(10);
        while run.running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let v = run.view();
        assert_eq!(v["running"], false, "{v}");
        assert_eq!(v["stopped"], "stopped on the page");
    }
}
