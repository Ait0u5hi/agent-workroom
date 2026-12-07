//! Emptying a folder an agent has written in: a session's own folder, when the session is discarded
//!. The standard library's remover stops at the first entry it cannot take: a folder the agent
//! left without permission bits, or a tree nested deeper than can be held open. This one takes both, and like
//! everything here it goes one step at a time through handles and follows no link ([`crate::sys`]).
//!
//! Three rules, each with a test that fails without it:
//!
//! 1. An entry that is not a folder is taken away by its name in its folder and never entered: a link is
//!    removed, what it points at is not touched.
//! 2. A folder is judged through a handle and then opened through that handle. If it is this user's and lacks
//!    one of its user permission bits (read, write, search), it is given them first: without them it cannot be listed, or
//!    nothing can be taken out of it. A folder of another user is left as it is, and what then fails is named.
//! 3. At most [`OPEN_AT_ONCE`] folders are open below the top. A folder that lies deeper is moved up to the top
//!    under a name of ours and taken apart from there, so the depth an agent chose costs time and no handles.
//!
//! It relies on nothing else writing in the folder while it runs (a session is stopped first). An entry that
//! cannot be removed ends it with an error that names the entry; it does not go on to the rest.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::OwnedFd;

use crate::sys::{self, Kind};

/// Folders held open at once below the top, at most.
pub const OPEN_AT_ONCE: usize = 32;

/// Names taken from a folder in one reading.
const NAMES_AT_ONCE: usize = 1024;

/// How often in a row an entry may turn out to be something else than it was a moment ago.
const CHANGES_IN_A_ROW: u32 = 8;

/// What a folder that is moved up to the top is called there, with a number behind it.
const MOVED_UP: &str = ".workroom-discard-";

/// What emptying a folder took.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Emptied {
    /// Entries taken away: files, links and folders.
    pub removed: u64,
    /// The most folders that were open at once below the top.
    pub open_at_once: usize,
    /// Folders moved up to the top because they lay deeper than may be held open.
    pub moved_up: u64,
    /// Folders that had to be given their user permission bits before they could be emptied.
    pub opened_up: u64,
}

struct Level {
    dir: OwnedFd,
    name: OsString,
}

enum Step {
    Removed,
    /// It was gone before it could be taken away.
    Missing,
    Enter(OwnedFd),
    MovedUp,
    /// It is not what it was a moment ago: look again.
    Again,
}

enum Next {
    Stay,
    Down(OwnedFd, OsString),
    Up,
}

/// Remove everything inside the folder open at `top` (opened for reading: [`sys::open_dir_readable`]). The
/// folder itself stays, and its own permission bits are not changed.
pub fn empty_dir(top: &OwnedFd) -> io::Result<Emptied> {
    let mut done = Emptied::default();
    let mut open: Vec<Level> = Vec::new();
    let mut number: u64 = 0;
    let mut changing: u32 = 0;
    loop {
        let next = {
            let here = open.last().map_or(top, |level| &level.dir);
            let names = sys::some_names_in(here, NAMES_AT_ONCE)
                .map_err(|e| told(&open, None, "could not be listed", &e))?;
            if names.is_empty() {
                Next::Up
            } else {
                let mut next = Next::Stay;
                for name in names {
                    match one(top, here, &name, open.len(), &mut number, &mut done) {
                        Ok(Step::Removed) => {
                            done.removed += 1;
                            changing = 0;
                        }
                        Ok(Step::Missing) => changing = 0,
                        Ok(Step::MovedUp) => {
                            done.moved_up += 1;
                            changing = 0;
                        }
                        Ok(Step::Enter(dir)) => {
                            changing = 0;
                            next = Next::Down(dir, name);
                            break;
                        }
                        Ok(Step::Again) => {
                            changing += 1;
                            if changing > CHANGES_IN_A_ROW {
                                let why = io::Error::other("something else is writing here");
                                return Err(told(&open, Some(&name), "keeps changing", &why));
                            }
                            break;
                        }
                        Err(e) => return Err(told(&open, Some(&name), "could not be removed", &e)),
                    }
                }
                next
            }
        };
        match next {
            Next::Stay => {}
            Next::Down(dir, name) => {
                open.push(Level { dir, name });
                done.open_at_once = done.open_at_once.max(open.len());
            }
            Next::Up => {
                let Some(level) = open.pop() else {
                    return Ok(done);
                };
                let parent = open.last().map_or(top, |level| &level.dir);
                match sys::rmdir_at(parent, &level.name) {
                    Ok(()) => done.removed += 1,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => {
                        return Err(told(&open, Some(&level.name), "could not be removed", &e))
                    }
                }
            }
        }
    }
}

/// Take the entry `name` out of the folder `here`, or say that it has to be entered first.
fn one(
    top: &OwnedFd,
    here: &OwnedFd,
    name: &OsStr,
    depth: usize,
    number: &mut u64,
    done: &mut Emptied,
) -> io::Result<Step> {
    let Some(meta) = sys::meta_at(here, name)? else {
        return Ok(Step::Missing);
    };
    // Rule 1: what is not a folder is taken away by its name and never entered.
    if meta.kind != Kind::Dir {
        return match sys::unlink_at(here, name) {
            Ok(()) => Ok(Step::Removed),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Step::Missing),
            Err(e) => Err(e),
        };
    }
    match sys::rmdir_at(here, name) {
        Ok(()) => return Ok(Step::Removed),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Step::Missing),
        Err(e) if sys::is_not_a_dir(&e) => return Ok(Step::Again),
        Err(e) if sys::is_not_empty(&e) => {}
        Err(e) => return Err(e),
    }
    // It holds something. Rule 2: judged through a handle, and opened through that handle.
    let pin = match sys::pin_at(here, name) {
        Ok(pin) => pin,
        Err(e) if sys::is_link_refusal(&e) || e.kind() == io::ErrorKind::NotFound => {
            return Ok(Step::Again)
        }
        Err(e) => return Err(e),
    };
    let now = sys::meta_of(&pin)?;
    if now.kind != Kind::Dir {
        return Ok(Step::Again);
    }
    if now.uid == sys::uid() && now.mode & 0o700 != 0o700 {
        sys::set_mode_pinned(&pin, 0o700)?;
        done.opened_up += 1;
    }
    // Rule 3: no deeper than may be held open. The folder moves to the top instead, and the top's turn takes it.
    if depth >= OPEN_AT_ONCE {
        loop {
            let to = OsString::from(format!("{MOVED_UP}{number}"));
            *number += 1;
            match sys::rename_new_at(here, name, top, &to) {
                Ok(()) => return Ok(Step::MovedUp),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(Step::Enter(sys::open_pinned_dir(&pin)?))
}

/// The error for the caller: which entry, by its names from the top down, and what the kernel said.
fn told(open: &[Level], name: Option<&OsStr>, what: &str, e: &io::Error) -> io::Error {
    let mut parts: Vec<&OsStr> = open.iter().map(|level| level.name.as_os_str()).collect();
    parts.extend(name);
    io::Error::new(e.kind(), format!("{} {what}: {e}", shown(&parts)))
}

/// The entry's names from the top down as one line of text. An agent chose them: what is not plain text is
/// escaped, and a long way down is cut in the middle.
fn shown(parts: &[&OsStr]) -> String {
    let text = |part: &&OsStr| part.to_string_lossy().escape_default().to_string();
    match parts.len() {
        0 => "the folder itself".to_string(),
        1..=6 => parts.iter().map(text).collect::<Vec<_>>().join("/"),
        n => format!(
            "{}/(and {} more)/{}",
            parts[..3].iter().map(text).collect::<Vec<_>>().join("/"),
            n - 5,
            parts[n - 2..]
                .iter()
                .map(text)
                .collect::<Vec<_>>()
                .join("/")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    /// `base/top` (to be emptied) and `base/outside` (must stay as it is), both new.
    fn scratch(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("fence-remove-{tag}-{}", std::process::id()));
        scrub(&base);
        std::fs::create_dir_all(base.join("top")).expect("folders");
        std::fs::create_dir_all(base.join("outside/sub")).expect("folders");
        std::fs::canonicalize(&base).expect("its real path")
    }

    /// Take a test's folder away whatever is in it, without the code under test: a planted build must not leave
    /// a tree behind that the next run trips over.
    fn scrub(base: &Path) {
        let _ = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "[ -e \"$1\" ] || exit 0; chmod -R u+rwx \"$1\" 2>/dev/null; rm -rf \"$1\"",
                "sh",
            ])
            .arg(base)
            .status();
    }

    fn mode(path: &Path, bits: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).expect("mode");
    }

    fn top(base: &Path) -> OwnedFd {
        sys::open_dir_readable(&base.join("top")).expect("opened")
    }

    #[test]
    fn folders_left_without_permission_bits_are_emptied() {
        let base = scratch("bits");
        let t = base.join("top");
        std::fs::create_dir_all(t.join("locked/inner")).expect("folders");
        std::fs::write(t.join("locked/f"), "x").expect("a file");
        std::fs::write(t.join("locked/inner/g"), "x").expect("a file");
        std::fs::create_dir(t.join("no-write")).expect("a folder");
        std::fs::write(t.join("no-write/h"), "x").expect("a file");
        std::fs::create_dir(t.join("no-list")).expect("a folder");
        std::fs::write(t.join("no-list/i"), "x").expect("a file");
        std::fs::create_dir(t.join("empty-locked")).expect("a folder");
        mode(&t.join("locked/inner"), 0);
        mode(&t.join("locked"), 0);
        mode(&t.join("no-write"), 0o500);
        mode(&t.join("no-list"), 0o300);
        mode(&t.join("empty-locked"), 0);
        let handle = top(&base);
        let done = empty_dir(&handle);
        let left = sys::is_empty_dir(&handle);
        scrub(&base);
        let done = done.expect("emptied");
        assert!(left.expect("asked"), "something is left");
        // Four folders had to be opened up (the empty one goes as it is); 4 files and 5 folders went.
        assert_eq!((done.opened_up, done.removed, done.moved_up), (4, 9, 0));
    }

    #[test]
    fn a_tree_deeper_than_can_be_held_open_is_emptied() {
        const DEEP: usize = 2000;
        let base = scratch("deep");
        let handle = top(&base);
        // 2,000 folders inside one another, a file in the last and one on the way. The path is far longer than
        // a path may be, so the tree is made as it will be removed: one step at a time.
        let name = OsStr::new("a-folder-name");
        let mut cur = top(&base);
        for level in 0..DEEP {
            sys::mkdir_at(&cur, name, 0o700).expect("a folder");
            let pin = sys::pin_at(&cur, name).expect("pinned");
            cur = sys::open_pinned_dir(&pin).expect("opened");
            if level == 40 || level == DEEP - 1 {
                sys::create_at(&cur, OsStr::new("leaf"), 0o600).expect("a file");
            }
        }
        drop(cur);
        let done = empty_dir(&handle);
        let left = sys::is_empty_dir(&handle);
        scrub(&base);
        let done = done.expect("emptied");
        assert!(left.expect("asked"), "something is left");
        assert_eq!(done.removed, DEEP as u64 + 2);
        assert_eq!(
            done.open_at_once, OPEN_AT_ONCE,
            "more folders were open than may be"
        );
        assert!(
            done.moved_up >= (DEEP / (OPEN_AT_ONCE + 1)) as u64 - 1,
            "{done:?}"
        );
    }

    #[test]
    fn a_link_is_removed_and_what_it_points_at_is_not_touched() {
        let base = scratch("link");
        let (t, outside) = (base.join("top"), base.join("outside"));
        std::fs::write(outside.join("keep"), "kept").expect("a file");
        std::fs::write(outside.join("sub/keep"), "kept").expect("a file");
        std::fs::create_dir_all(t.join("a/b")).expect("folders");
        std::os::unix::fs::symlink(&outside, t.join("to-outside")).expect("a link");
        std::os::unix::fs::symlink(&outside, t.join("a/to-outside")).expect("a link");
        std::os::unix::fs::symlink("../../../outside/sub", t.join("a/b/up")).expect("a link");
        std::os::unix::fs::symlink(outside.join("keep"), t.join("a/to-file")).expect("a link");
        std::os::unix::fs::symlink("/nowhere/at/all", t.join("dangling")).expect("a link");
        let handle = top(&base);
        let done = empty_dir(&handle);
        let left = sys::is_empty_dir(&handle);
        let kept = [outside.join("keep"), outside.join("sub/keep")]
            .map(|p| std::fs::read_to_string(p).unwrap_or_default());
        scrub(&base);
        let done = done.expect("emptied");
        assert!(left.expect("asked"), "something is left");
        assert_eq!(kept, ["kept", "kept"], "a file outside was touched");
        assert_eq!(
            (done.removed, done.opened_up),
            (7, 0),
            "5 links and 2 folders"
        );
    }

    #[test]
    fn more_entries_than_one_reading_takes_are_all_removed() {
        let base = scratch("many");
        let t = base.join("top");
        let files = NAMES_AT_ONCE * 2 + 500;
        for i in 0..files {
            std::fs::write(t.join(format!("f{i}")), "").expect("a file");
        }
        for i in 0..50 {
            std::fs::create_dir(t.join(format!("d{i}"))).expect("a folder");
            std::fs::write(t.join(format!("d{i}/inner")), "").expect("a file");
        }
        let handle = top(&base);
        let done = empty_dir(&handle);
        let left = sys::is_empty_dir(&handle);
        scrub(&base);
        assert_eq!(done.expect("emptied").removed, files as u64 + 100);
        assert!(left.expect("asked"), "something is left");
    }

    #[test]
    fn what_cannot_be_removed_is_named_and_the_top_keeps_its_bits() {
        // The top is the caller's: its bits are not changed, so with a top that cannot be written nothing goes.
        let base = scratch("named");
        let t = base.join("top");
        std::fs::write(t.join("stays \u{1b}[31m"), "x").expect("a file");
        mode(&t, 0o500);
        let handle = top(&base);
        let done = empty_dir(&handle);
        let bits = std::fs::metadata(&t).expect("asked").permissions().mode() & 0o7777;
        let still = t.join("stays \u{1b}[31m").exists();
        scrub(&base);
        let said = done
            .expect_err("nothing can be taken out of this folder")
            .to_string();
        assert!(
            said.starts_with("stays \\u{1b}[31m could not be removed: "),
            "{said}"
        );
        assert_eq!(bits, 0o500, "the top's bits were changed");
        assert!(still, "the file is gone");
    }

    #[test]
    fn a_long_way_down_is_cut_in_the_middle_of_the_message() {
        let names: Vec<OsString> = (0..9).map(|i| OsString::from(format!("n{i}"))).collect();
        let parts: Vec<&OsStr> = names.iter().map(OsString::as_os_str).collect();
        assert_eq!(shown(&parts), "n0/n1/n2/(and 4 more)/n7/n8");
        assert_eq!(shown(&parts[..6]), "n0/n1/n2/n3/n4/n5");
        assert_eq!(shown(&parts[..1]), "n0");
        assert_eq!(shown(&[]), "the folder itself");
        assert_eq!(shown(&[OsStr::new("a\nb")]), "a\\nb");
    }
}
