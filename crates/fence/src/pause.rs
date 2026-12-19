//! Holding a fenced program, and everything it started, still between two turns, and letting it go on again.
//!
//! A program kept ready for the next turn (`agent.warm_minutes`) is not left running: every process of its tree is
//! stopped with `SIGSTOP`, which no process can catch, block or ignore. Behind bubblewrap the tree is the whole
//! sandbox: the fence has a process namespace of its own, so a process that leaves its parent is taken in by the
//! namespace's first process, which is in the tree, and none can make a namespace of its own (`--disable-userns`).
//! While the tree is held nothing in it runs: it writes no file of the work copy while the work is brought out,
//! reaches nothing on the network, and uses no processor time.
//!
//! The tree is read from `/proc` (each process's parent), again and again until every process in it is stopped and
//! none came since the last look: a process that forks while the tree is being held is found on the next look, and a
//! stopped process makes no more. Each signal is sent through a process handle (`pidfd`) opened after the process was
//! found, and only to a process whose parent is still in the tree, so a number the system gave to another process
//! meanwhile is never signalled.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal};

/// How long [`hold`] waits between two looks at the tree.
const LOOK_EVERY: Duration = Duration::from_millis(5);

/// One process as `/proc/PID/stat` says it is: its parent and its state letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stat {
    parent: u32,
    state: char,
}

/// The parent and the state of a process from the text of its `/proc/PID/stat`. The name between the brackets may
/// hold brackets and spaces itself, so the fields are read after the last `)`.
fn parse_stat(text: &str) -> Option<Stat> {
    let after = &text[text.rfind(')')? + 1..];
    let mut fields = after.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let parent = fields.next()?.parse().ok()?;
    Some(Stat { parent, state })
}

fn stat_of(pid: u32) -> Option<Stat> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// Every process of the system now, with its parent and state.
fn all_processes() -> HashMap<u32, Stat> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return HashMap::new();
    };
    dir.filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| Some((pid, stat_of(pid)?)))
        .collect()
}

/// `root` and every process below it, by parent, as `all` has them.
fn tree_in(all: &HashMap<u32, Stat>, root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, stat) in all {
        children.entry(stat.parent).or_default().push(*pid);
    }
    let mut tree = Vec::new();
    let mut next = vec![root];
    let mut seen = HashSet::new();
    while let Some(pid) = next.pop() {
        if !all.contains_key(&pid) || !seen.insert(pid) {
            continue;
        }
        tree.push(pid);
        next.extend(children.get(&pid).into_iter().flatten().copied());
    }
    tree
}

/// `root` and every process below it now.
pub fn tree(root: u32) -> Vec<u32> {
    tree_in(&all_processes(), root)
}

/// A state in which a process does not run: stopped, stopped while traced, a zombie, or dead.
fn still(state: char) -> bool {
    matches!(state, 'T' | 't' | 'Z' | 'X' | 'x')
}

/// Send `signal` to `pid`, which was found in the tree: through a handle to the process, and only when its parent
/// is still one of `tree` (or it is the root, the caller's own child, whose number cannot be given away before the
/// caller waits for it). False when it was not sent.
fn signal(pid: u32, root: u32, tree: &HashSet<u32>, sig: Signal) -> bool {
    let Some(p) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    let Ok(handle) = rustix::process::pidfd_open(p, rustix::process::PidfdFlags::empty()) else {
        return false;
    };
    // Asked after the handle is open: the handle holds this process, so the answer is about the process signalled.
    let ours = pid == root || stat_of(pid).is_some_and(|s| tree.contains(&s.parent));
    ours && rustix::process::pidfd_send_signal(&handle, sig).is_ok()
}

/// Stop `root` and every process below it, and wait until each is stopped and no new one has come, for at most
/// `wait`. Returns how many processes are held. When the tree could not be held in time, what was stopped is let go
/// again ([`release`]) and the reason is returned: the caller then ends the program instead of keeping it.
pub fn hold(root: u32, wait: Duration) -> Result<usize, String> {
    let until = Instant::now() + wait;
    let mut last: Vec<u32> = Vec::new();
    loop {
        let all = all_processes();
        let mut now = tree_in(&all, root);
        if now.is_empty() {
            return Err("the program has ended".into());
        }
        let members: HashSet<u32> = now.iter().copied().collect();
        let mut running = 0;
        for pid in &now {
            if !all.get(pid).is_some_and(|s| still(s.state)) {
                running += 1;
                signal(*pid, root, &members, Signal::STOP);
            }
        }
        now.sort_unstable();
        if running == 0 && now == last {
            return Ok(now.len());
        }
        last = now;
        if Instant::now() >= until {
            release(root);
            return Err(format!(
                "{running} of the program's {} processes did not stop within {} ms",
                last.len(),
                wait.as_millis()
            ));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Let `root` and every process below it go on. Returns how many were sent the signal.
pub fn release(root: u32) -> usize {
    let now = tree(root);
    let members: HashSet<u32> = now.iter().copied().collect();
    now.iter()
        .filter(|pid| signal(**pid, root, &members, Signal::CONT))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_stat_line_is_read_after_the_last_bracket() {
        assert_eq!(
            parse_stat("12 (a) b) c) S 7 12 12 0"),
            Some(Stat {
                parent: 7,
                state: 'S'
            })
        );
        assert_eq!(
            parse_stat("3 (sh) T 1 3"),
            Some(Stat {
                parent: 1,
                state: 'T'
            })
        );
        assert_eq!(parse_stat("nothing here"), None);
    }

    #[test]
    fn a_tree_is_its_root_and_everything_below_it() {
        let s = |parent, state| Stat { parent, state };
        let all: HashMap<u32, Stat> = [
            (1, s(0, 'S')),
            (10, s(1, 'S')),
            (11, s(10, 'S')),
            (12, s(11, 'R')),
            (20, s(1, 'S')),
        ]
        .into_iter()
        .collect();
        let mut t = tree_in(&all, 10);
        t.sort_unstable();
        assert_eq!(t, [10, 11, 12]);
        assert!(tree_in(&all, 99).is_empty());
    }

    fn size(path: &std::path::Path) -> u64 {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }

    /// A program whose children write on their own, one of them in the background after its parent went on: held,
    /// nothing in its tree writes; let go, they write again. Without the hold the file would grow while it waits.
    #[test]
    fn a_held_tree_does_nothing_until_it_is_let_go() {
        let dir = std::env::temp_dir().join(format!("fence-pause-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ticks = dir.join("ticks");
        let script = format!(
            "(while :; do echo x >> '{0}'; sleep 0.02; done) & sh -c \"while :; do echo y >> '{0}'; sleep 0.02; done\" & wait",
            ticks.display()
        );
        let mut child = Command::new("/bin/sh")
            .args(["-c", &script])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let grows = |what: &str| {
            let before = size(&ticks);
            let until = Instant::now() + Duration::from_secs(5);
            while size(&ticks) == before {
                assert!(Instant::now() < until, "{what}: the file did not grow");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        grows("before the hold");
        let held = hold(child.id(), Duration::from_secs(5)).unwrap();
        assert!(held >= 3, "the shell and its two writers: {held}");
        // A write that was under way when the tree stopped may still land; after that, nothing.
        std::thread::sleep(Duration::from_millis(100));
        let before = size(&ticks);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(size(&ticks), before, "nothing in a held tree writes");
        assert!(tree(child.id())
            .iter()
            .all(|pid| stat_of(*pid).is_some_and(|s| still(s.state))));
        assert!(release(child.id()) >= 3);
        grows("after it was let go");
        // Held again and ended while held: a stopped process still ends on a kill.
        hold(child.id(), Duration::from_secs(5)).unwrap();
        let members = tree(child.id());
        for pid in &members {
            let _ =
                rustix::process::kill_process(Pid::from_raw(*pid as i32).unwrap(), Signal::KILL);
        }
        child.wait().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_that_ended_is_not_held() {
        let mut child = Command::new("/bin/true").spawn().unwrap();
        child.wait().unwrap();
        assert!(hold(child.id(), Duration::from_millis(200)).is_err());
    }
}
