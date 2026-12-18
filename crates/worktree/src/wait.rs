//! Waiting for a program that may not end by itself: the one loop that the git calls here and Workroom's own (a
//! project's check, a question to a program on this machine) share, so that the timeout, the stop, the end of the
//! program and the reading of what it printed are done one way and tested in one place.
//!
//! - The program is looked at every [`LOOK`] until it ends, its time runs out, or a stop is asked for.
//! - Once it is to be ended, the caller's `end` runs first (to end its process group or its systemd scope), then the
//!   program itself is ended and waited for, so no program is left behind unreaped and no loop spins on one that is
//!   still going down.
//! - What it printed is read on a thread of its own ([`Drain`]), up to a bound, and the rest is read and dropped, so a
//!   program that prints much is never left waiting for a reader. A program it started (ssh under git, a server
//!   under a script) can hold the output open after the program itself has ended: what was read is then taken
//!   without waiting for that one.

use std::io::Read;
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How often a running program is looked at.
pub const LOOK: Duration = Duration::from_millis(20);

/// How a program that was waited for ended.
#[derive(Debug)]
pub enum Waited {
    /// It ended by itself.
    Ended(ExitStatus),
    /// It ran past its time and was ended.
    TimedOut,
    /// A stop was asked for and it was ended.
    Stopped,
}

/// Wait for `child` at most `timeout`, or until `stop` is set. A stop that is asked for comes before the clock: it
/// was someone's word that ended it. When it is to be ended, `end` runs first, then the program is killed and waited
/// for. An error is the system's, from looking at the program; it is left as it is.
pub fn wait_bounded(
    child: &mut Child,
    timeout: Duration,
    stop: Option<&AtomicBool>,
    end: impl FnOnce(&mut Child),
) -> std::io::Result<Waited> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Waited::Ended(status));
        }
        let stopped = stop.is_some_and(|s| s.load(Ordering::SeqCst));
        if stopped || Instant::now() >= deadline {
            end(child);
            let _ = child.kill();
            let _ = child.wait();
            return Ok(if stopped {
                Waited::Stopped
            } else {
                Waited::TimedOut
            });
        }
        std::thread::sleep(LOOK);
    }
}

/// One output of a program, read on a thread of its own: its first `max` bytes kept, the rest read and dropped.
pub struct Drain {
    kept: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
}

impl Drain {
    /// Start reading `pipe`. None reads as nothing.
    pub fn start(pipe: Option<impl Read + Send + 'static>, max: u64) -> Drain {
        let kept = Arc::new(Mutex::new(Vec::new()));
        let (tx, done) = mpsc::channel();
        let into = kept.clone();
        std::thread::spawn(move || {
            if let Some(mut p) = pipe {
                let mut buf = [0u8; 8192];
                let mut left = max;
                while let Ok(n) = p.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let take = n.min(usize::try_from(left).unwrap_or(usize::MAX));
                    if take > 0 {
                        lock(&into).extend_from_slice(&buf[..take]);
                        left -= take as u64;
                    }
                }
            }
            let _ = tx.send(());
        });
        Drain { kept, done }
    }

    /// What was read, once the program has ended: the end of the output is waited for at most `within`, since a
    /// program it started may hold the output open long after; what came before is kept either way. Bytes that
    /// are not UTF-8 are shown as U+FFFD.
    pub fn text(self, within: Duration) -> String {
        let _ = self.done.recv_timeout(within);
        let kept = std::mem::take(&mut *lock(&self.kept));
        String::from_utf8_lossy(&kept).into_owned()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn sh(script: &str) -> Child {
        Command::new("/bin/sh")
            .args(["-c", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("sh starts")
    }

    #[test]
    fn a_program_that_ends_in_time_is_waited_for_without_a_long_look() {
        let mut child = sh("exit 3");
        let started = Instant::now();
        let waited = wait_bounded(&mut child, Duration::from_secs(10), None, |_| {
            panic!("not to be ended")
        })
        .unwrap();
        assert!(
            matches!(waited, Waited::Ended(s) if s.code() == Some(3)),
            "{waited:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_program_past_its_time_is_ended_after_the_callers_own_end() {
        let mut child = sh("sleep 30");
        let started = Instant::now();
        let mut ended = false;
        let waited = wait_bounded(&mut child, Duration::from_millis(100), None, |_| {
            ended = true
        })
        .unwrap();
        assert!(matches!(waited, Waited::TimedOut), "{waited:?}");
        assert!(ended, "the caller's end runs");
        assert!(started.elapsed() < Duration::from_secs(5));
        // Waited for already: nothing is left to reap.
        assert!(child.try_wait().unwrap().is_some());
    }

    #[test]
    fn a_stop_ends_it_and_counts_before_the_clock() {
        let mut child = sh("sleep 30");
        let stop = AtomicBool::new(true);
        let waited = wait_bounded(&mut child, Duration::ZERO, Some(&stop), |_| {}).unwrap();
        assert!(matches!(waited, Waited::Stopped), "{waited:?}");
    }

    #[test]
    fn output_held_open_by_what_the_program_started_is_not_waited_for() {
        // The program ends at once; what it started keeps its output open for half a minute.
        let mut child = sh("echo said; sleep 30 &");
        let out = Drain::start(child.stdout.take(), 1024);
        let started = Instant::now();
        let waited = wait_bounded(&mut child, Duration::from_secs(10), None, |_| {}).unwrap();
        assert!(matches!(waited, Waited::Ended(_)));
        let text = out.text(Duration::from_secs(1));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        // What came before the end is kept.
        assert_eq!(text, "said\n");
    }

    #[test]
    fn output_past_the_bound_is_read_and_dropped() {
        let mut child = sh("head -c 300000 /dev/zero | tr '\\0' a");
        let out = Drain::start(child.stdout.take(), 1000);
        let waited = wait_bounded(&mut child, Duration::from_secs(20), None, |_| {}).unwrap();
        assert!(
            matches!(waited, Waited::Ended(s) if s.success()),
            "{waited:?}"
        );
        assert_eq!(out.text(Duration::from_secs(5)), "a".repeat(1000));
    }
}
