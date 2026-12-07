//! The session tests that hold for more than one backend: one body per case. A body names no backend and reads no
//! field only one backend has; what differs is the rig's (how a start is made, and what it checks is left behind).
#![allow(dead_code)] // each test file uses the cases it runs

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use fence::session::{Error, Outcome, Session, Start};

pub const FENCE: &str = env!("CARGO_BIN_EXE_workroom-fence");
pub const NOW: i64 = 1_796_256_000; // 2026-12-03 00:00:00 UTC

pub struct Place {
    pub base: PathBuf,
}

impl Place {
    /// `base/session` (empty, mode 0700) and `base/host` with one file.
    pub fn new(tag: &str) -> Place {
        let base =
            std::env::temp_dir().join(format!("workroom-session-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("host")).expect("folders");
        let base = std::fs::canonicalize(&base).expect("its real path");
        std::fs::create_dir(base.join("session")).expect("a folder");
        std::fs::set_permissions(base.join("session"), std::fs::Permissions::from_mode(0o700))
            .expect("mode");
        std::fs::write(base.join("host/notes.txt"), "from the host\n").expect("a file");
        Place { base }
    }

    pub fn session(&self) -> PathBuf {
        self.base.join("session")
    }

    pub fn host(&self) -> PathBuf {
        self.base.join("host")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

pub fn sh(script: &str) -> Vec<OsString> {
    ["/bin/sh", "-c", script]
        .iter()
        .map(OsString::from)
        .collect()
}

pub fn refusal<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
    match result {
        Err(Error::Refused(why)) => why,
        other => panic!("wanted a refusal, got {other:?}"),
    }
}

/// What a backend's test file gives the shared bodies.
pub trait Rig {
    /// A word for this rig in folder names.
    fn tag(&self) -> &'static str;
    /// A start for this rig's backend in `place`, with nothing asked for beyond what the backend needs.
    fn start(&self, place: &Place) -> Start;
    /// A start whose running commands `Session::stop` ends. Behind bubblewrap that needs a scope; elsewhere it is
    /// the plain start.
    fn stoppable(&self, place: &Place) -> Start {
        self.start(place)
    }
    /// Called while a session runs: the rig notes what it will look for once the session is gone.
    fn note_running(&self, _session: &Path) {}
    /// Called once a session is discarded: the rig checks that nothing of it is left.
    fn check_nothing_left(&self) {}
}

/// Take a test's folders away whatever is in them, without the code under test.
pub fn scrub(base: &Path) {
    let _ = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "[ -e \"$1\" ] || exit 0; chmod -R u+rwx \"$1\" 2>/dev/null; rm -rf \"$1\"",
            "sh",
        ])
        .arg(base)
        .status();
}

/// The five jobs, with streams: what goes in on standard input comes back on standard output, the program's own
/// exit code is told from the fence's, files go in and come back with a receipt, and stop and discard leave the
/// session's folder empty.
pub fn the_five_jobs(rig: &dyn Rig) {
    let place = Place::new(&format!("five-{}", rig.tag()));
    let mut session = Session::start(rig.start(&place)).expect("starts");
    rig.note_running(&place.session());
    // Report.
    let said = session.describe().expect("describes");
    assert!(
        said.lines.iter().any(|l| l == "network: none"),
        "{:?}",
        said.lines
    );
    // Files in.
    let report = session.hand_in(&place.host()).expect("handed in");
    assert_eq!(report.files, 1);
    assert!(refusal(session.hand_in(&place.host())).contains("filled already"));
    // Run, with streams.
    let home = std::env::var("HOME").unwrap_or_default();
    let script = format!(
        "cat notes.txt; cat > echoed.txt; echo to-stderr >&2; test -e {home}/.bashrc && echo SEES-HOME; exit 7"
    );
    let mut run = session.command(&sh(&script), NOW).expect("a command");
    let mut child = run
        .command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"typed by the caller\n")
        .expect("written");
    let (mut out, mut err) = (String::new(), String::new());
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_string(&mut out)
        .expect("read");
    child
        .stderr
        .take()
        .expect("stderr")
        .read_to_string(&mut err)
        .expect("read");
    let status = child.wait().expect("ends");
    assert_eq!(out, "from the host\n", "stderr: {err}");
    assert!(err.contains("to-stderr"), "{err}");
    assert_eq!(session.outcome(&run, status), Outcome::Program(7));
    // Files out, with a receipt.
    let receipt = session.take_back().expect("taken back");
    assert_eq!(receipt.host(), place.host());
    assert_eq!(receipt.report().written, ["echoed.txt"]);
    assert_eq!(
        std::fs::read_to_string(place.host().join("echoed.txt")).expect("on the host"),
        "typed by the caller\n"
    );
    // Stop and discard.
    session.stop();
    session.discard().expect("discarded");
    assert_eq!(
        std::fs::read_dir(place.session()).expect("listed").count(),
        0
    );
    rig.check_nothing_left();
}

/// A program that itself ends with 70 (the fence's own refusal code) or 1 (the code a bubblewrap that fails ends
/// with) is reported as the program's.
pub fn a_programs_own_exit_codes_are_the_programs(rig: &dyn Rig) {
    let place = Place::new(&format!("own-codes-{}", rig.tag()));
    let mut session = Session::start(rig.start(&place)).expect("starts");
    for code in [70, 1] {
        let mut run = session
            .command(&sh(&format!("exit {code}")), NOW)
            .expect("a command");
        let status = run.command.status().expect("ends");
        assert_eq!(session.outcome(&run, status), Outcome::Program(code));
    }
    session.discard().expect("discarded");
}

/// A program ended by a signal reads the same on every backend: as the shell reads it, the
/// program's code 128 + the signal. Two ways: the program's own `kill -TERM $$` (143), and a reader of its output
/// that goes away (`yes`, ended by SIGPIPE: 141). Behind bubblewrap that is what bubblewrap records; a program
/// that itself exits 143 cannot be told from it there, so no backend says more.
pub fn a_program_ended_by_a_signal_reads_the_same_on_every_backend(rig: &dyn Rig) {
    let place = Place::new(&format!("signal-{}", rig.tag()));
    let mut session = Session::start(rig.start(&place)).expect("starts");
    let mut run = session
        .command(&sh("kill -TERM $$; sleep 5"), NOW)
        .expect("a command");
    let status = run.command.status().expect("ends");
    assert_eq!(session.outcome(&run, status), Outcome::Program(128 + 15));

    let mut run = session.command(&sh("exec yes"), NOW).expect("a command");
    let mut child = run
        .command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("starts");
    let mut out = child.stdout.take().expect("its output");
    let mut first = [0u8; 10];
    out.read_exact(&mut first).expect("some output");
    drop(out); // the reader goes away
    let until = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().expect("waits") {
            break status;
        }
        if Instant::now() > until {
            let _ = child.kill();
            panic!("a program whose reader went away still ran after 30 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(session.outcome(&run, status), Outcome::Program(128 + 13));
    session.discard().expect("discarded");
}

/// A program that is not there to be started has no exit code of its own, whatever the command ends with.
pub fn a_program_that_cannot_start_is_never_read_as_its_exit(rig: &dyn Rig) {
    let place = Place::new(&format!("unstarted-{}", rig.tag()));
    let mut session = Session::start(rig.start(&place)).expect("starts");
    let mut run = session
        .command(&[OsString::from("/usr/bin/workroom-no-such-program")], NOW)
        .expect("a command");
    let status = run.command.stderr(Stdio::null()).status().expect("ends");
    let outcome = session.outcome(&run, status);
    assert!(
        !matches!(outcome, Outcome::Program(_)),
        "a program that never started was given an exit code: {outcome:?}"
    );
    session.discard().expect("discarded");
}

/// Stop ends a running command: it ends within 10 s, by a signal (not a code a program chose), the stop names what
/// it stopped, and a second stop finds nothing.
pub fn stop_ends_a_running_command(rig: &dyn Rig) {
    use std::io::BufRead;
    let place = Place::new(&format!("stop-{}", rig.tag()));
    let mut session = Session::start(rig.stoppable(&place)).expect("starts");
    let mut run = session
        .command(&sh("echo started; sleep 300"), NOW)
        .expect("a command");
    let mut child = run
        .command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns");
    let mut first = String::new();
    std::io::BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut first)
        .expect("a line");
    assert_eq!(first, "started\n", "the program runs");
    let stopped = session.stop();
    let until = Instant::now() + Duration::from_secs(10);
    let mut ended = false;
    while !ended && Instant::now() < until {
        ended = child.try_wait().expect("asked").is_some();
        std::thread::sleep(Duration::from_millis(50));
    }
    if !ended {
        // Leave nothing running whatever the result.
        let _ = child.kill();
    }
    let status = child.wait().expect("ended");
    assert!(ended, "the command ended within 10 s of the stop");
    assert!(!stopped.is_empty(), "the stop names what it stopped");
    let outcome = session.outcome(&run, status);
    assert!(
        matches!(outcome, Outcome::Killed(_)),
        "a stopped command ends by a signal: {outcome:?}"
    );
    assert!(
        session.stop().is_empty(),
        "a second stop finds nothing left"
    );
    session.discard().expect("discarded");
}

/// A work copy can hold folders without permission bits, folders inside one another to any
/// depth, and a link that leads out of the work copy. Discarding takes all of it, and touches nothing the link
/// leads to. (They are made here from the host side, as a program in the work copy could make them.)
pub fn discarding_takes_away_a_work_copy_made_hard_to_remove(rig: &dyn Rig) {
    use fence::sys;
    use std::ffi::OsStr;
    let place = Place::new(&format!("discard-hard-{}", rig.tag()));
    let session = Session::start(rig.start(&place)).expect("starts");
    let work = session.work_copy().to_path_buf();
    std::fs::create_dir_all(work.join("locked/inner")).expect("folders");
    std::fs::write(work.join("locked/inner/f"), "x").expect("a file");
    std::os::unix::fs::symlink(place.host(), work.join("to-host")).expect("a link");
    // 2,000 folders inside one another: a path far longer than a path may be, so it is made step by step.
    let name = OsStr::new("a-folder-name");
    let mut cur = sys::open_dir_readable(&work).expect("opened");
    for _ in 0..2000 {
        sys::mkdir_at(&cur, name, 0o700).expect("a folder");
        let pin = sys::pin_at(&cur, name).expect("pinned");
        cur = sys::open_pinned_dir(&pin).expect("opened");
    }
    sys::create_at(&cur, OsStr::new("leaf"), 0o600).expect("a file");
    drop(cur);
    for locked in ["locked/inner", "locked"] {
        std::fs::set_permissions(work.join(locked), std::fs::Permissions::from_mode(0o000))
            .expect("mode");
    }
    let gone = session.discard();
    let left = std::fs::read_dir(place.session()).map(|entries| entries.count());
    let on_the_host = std::fs::read_to_string(place.host().join("notes.txt"));
    scrub(&place.base); // whatever happened: the tree does not stay for the next run
    gone.expect("discarded");
    assert_eq!(
        left.expect("listed"),
        0,
        "something is left in the session folder"
    );
    assert_eq!(on_the_host.expect("still there"), "from the host\n");
}
