//! Files in and out: the one path by which a folder of the host's is handed to an agent as a work copy, and the
//! one path by which what the agent wrote comes back.
//!
//! The host folder (a git worktree, say) is never given to a fenced program. [`copy_in`] fills an empty work
//! copy from it and returns the hand-in list: what was handed over, with the size and change time of each file
//! on both sides. The list stays on the host side, where the agent cannot edit it. [`copy_out`] reads the work
//! copy back against that list. Its rules:
//!
//! - **No link is followed, on either side.** Every step is one name inside an open folder; an entry is pinned
//!   by handle, judged by its inode, and opened through the handle (`sys::pin_at`). Only plain files and folders
//!   are taken back. A link, a device, a pipe or a socket in the work copy is left out and named in the report.
//! - **No git metadata comes back**: an entry whose name, in small letters and with trailing dots and blanks
//!   removed, is `.git`, `.gitmodules`, `.gitattributes` or `.lfsconfig`, at any depth, is left out, and so is
//!   everything under it. The host's own such entries are never changed or removed. (A planted `.git` or
//!   attributes file is one way a work copy makes the host's git run a program. A rule on
//!   names does not stop the others: a host repository whose own settings point into its tracked files, or a
//!   bare repository under another name. Those are for whoever runs git on the host.) The repository's
//!   own `.git` is never handed in.
//! - **A copy that fails changes nothing**. Every file that will be written is first copied whole into a
//!   staging folder beside the host folder. Only when the whole work copy has been read without an error are the
//!   staged files moved into place, each in one step. A file that cannot be read, a folder that cannot be
//!   listed, or more files, bytes or path text than the limit, ends the copy with the host folder as it was.
//!   What this does not cover: a copy that is killed while it stages leaves the host folder as it was and its
//!   staging folder beside it; a copy that is killed, or stopped by an error, while the staged files are being
//!   moved leaves the host folder partly changed (an error says so with exit 73; a kill can say nothing).
//!   Nothing is flushed to the disk before the copy is called done, so after a power cut the host folder may
//!   hold any mix of old and new files.
//! - **Modes**: a file the host already had keeps its nine permission bits (read, write and run, for the
//!   owner, the group and the others), whatever the agent set. The file put in its place is a new file of this
//!   user's: the old one's group, its setuid, setgid and sticky bits, its access lists, its extended attributes
//!   and its other hard links are not carried over. A file the agent created is made as any new file of this
//!   user's is (the umask applies), executable if the agent made it executable; nothing else of the agent's
//!   mode is carried.
//! - **The host's own changes are not lost.** A host file that changed since it was handed in is not overwritten
//!   and not removed; a host file that was never handed in is not overwritten. Each such case is left out and
//!   named. A file is removed on the host only if it was handed in, is gone from the work copy, and the host's
//!   copy is as it was handed in. Without a list nothing is ever overwritten or removed: files are only added.
//!   Each host file is looked at once more in the moment before it is replaced or removed, so a change made on
//!   the host while the copy ran is not lost either (what stays is the instant between that look and the step).
//! - **A handed-in file is a file of its own.** [`copy_in`] asks the file system to clone a file's blocks
//!   (copy-on-write, `FICLONE`, on Btrfs, XFS and the like) and copies its bytes where it cannot. Either way the
//!   work copy gets a new file of this user's, with the mode and time set as for a copied one; a write on either
//!   side is not seen on the other. The bytes count against the limit the same way.
//! - **The two folders are apart.** A work copy inside the host folder, or the reverse, is refused: one would
//!   be read into the other.
//!
//! "Unchanged since hand-in" is read from size and change time: a file whose size and time on both sides are
//! the ones the list holds is not read again. An agent that edits a file and then puts its size and time back
//! has hidden its own edit from the copy, nothing more. (Git's index rests on the same idea and is more
//! careful: it also compares the inode and the status-change time, and distrusts a file written in the same
//! clock tick as the index. This does not. A host edit that keeps a file's size and falls in the same tick of
//! the file system's clock as the hand-in is therefore not seen, and the agent's version replaces it.)
//!
//! What this does not do: it does not take back a change of kind (a file where the host has a folder, or the
//! reverse), a link, or the executable bit on a file the host already had; each is named in the report. The
//! name rule is for a host whose file system tells names apart exactly (Linux): the further forms that a
//! case-folding or Windows file system would read as `.git` are not looked for.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use crate::sys::{self, Kind, Meta};

/// The names that never come back from a work copy, compared after [`folded`].
pub const FORBIDDEN: [&str; 4] = [".git", ".gitmodules", ".gitattributes", ".lfsconfig"];
/// A tree may be this many folders deep, the root counted as the first. Two handles are held open for each level.
pub const MAX_DEPTH: usize = 100;
const CHUNK: usize = 64 * 1024;
const LIST_HEADER: &str = "workroom hand-in list 1";

/// How much one copy may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Entries looked at in the tree that is read.
    pub max_files: u64,
    /// Bytes copied.
    pub max_bytes: u64,
    /// Bytes of path text in the tree that is read (each entry's path below the root). The paths are held in
    /// memory until the copy ends, and a tree that costs its maker almost nothing can be made of very long
    /// ones.
    pub max_name_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_files: 200_000,
            max_bytes: 4 * 1024 * 1024 * 1024,
            max_name_bytes: 64 * 1024 * 1024,
        }
    }
}

/// Why a copy did not finish.
#[derive(Debug)]
pub enum Error {
    /// Nothing on the receiving side was changed (for [`copy_in`]: the work copy is to be thrown away).
    Refused(String),
    /// The copy stopped while it was moving staged files into place: some changes were made.
    PartWay(String),
}

fn refused<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Refused(why.into()))
}

fn cannot(what: &str, rel: &str, e: io::Error) -> Error {
    Error::Refused(format!("cannot {what} {rel:?}: {e}"))
}

/// A name in small letters with trailing dots and blanks removed: the form in which git on some systems, and
/// so this rule, treats two names as one.
pub fn folded(name: &str) -> String {
    name.to_lowercase().trim_end_matches(['.', ' ']).to_string()
}

/// Is this one name git metadata that must not come back from a work copy?
pub fn is_git_metadata(name: &str) -> bool {
    FORBIDDEN.contains(&folded(name).as_str())
}

/// Is this one name the repository's own folder (or the file that stands for it)?
pub fn is_git_folder(name: &str) -> bool {
    folded(name) == ".git"
}

/// Why a name cannot be carried in either direction, or `None`: it is not text, or it has a control character
/// (the hand-in list is lines of text, and a report with such a name in it misleads whoever reads it).
pub fn name_form_refusal(name: &OsStr) -> Option<&'static str> {
    match name.to_str() {
        None => Some("a name that is not UTF-8 text"),
        Some(text) if text.chars().any(char::is_control) => Some("a name with a control character"),
        Some(_) => None,
    }
}

/// Why a whole relative path is refused, or `None`. For callers that judge a path before any file exists.
pub fn path_refusal(path: &str) -> Option<&'static str> {
    if !plain_rel(path) {
        return Some("not a plain relative path");
    }
    if path.split('/').any(is_git_metadata) {
        return Some("git metadata");
    }
    None
}

fn plain_rel(path: &str) -> bool {
    !path.is_empty()
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A file's size and the time its content last changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub mtime: (i64, u32),
}

impl Stamp {
    fn of(meta: &Meta) -> Stamp {
        Stamp {
            size: meta.size,
            mtime: meta.mtime,
        }
    }
}

/// One entry that was handed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handed {
    Dir,
    Link,
    /// A plain file, as it was on the host and in the work copy when it was handed in or last taken back.
    File {
        host: Stamp,
        work: Stamp,
    },
}

/// The hand-in list: every entry of the work copy that came from the host, by its relative path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct List {
    pub entries: BTreeMap<String, Handed>,
}

impl List {
    /// The list as text: a header line, then one line for each entry, fields parted by tabs.
    pub fn render(&self) -> String {
        let mut out = format!("{LIST_HEADER}\n");
        for (path, handed) in &self.entries {
            match handed {
                Handed::Dir => out.push_str(&format!("d\t{path}\n")),
                Handed::Link => out.push_str(&format!("l\t{path}\n")),
                Handed::File { host, work } => out.push_str(&format!(
                    "f\t{}\t{}\t{}\t{}\t{}\t{}\t{path}\n",
                    host.size, host.mtime.0, host.mtime.1, work.size, work.mtime.0, work.mtime.1
                )),
            }
        }
        out
    }

    /// Read a list back. Anything that [`List::render`] would not have written is an error.
    pub fn parse(text: &str) -> Result<List, String> {
        let mut lines = text.split('\n');
        if lines.next() != Some(LIST_HEADER) {
            return Err(format!("the first line is not {LIST_HEADER:?}"));
        }
        let mut entries = BTreeMap::new();
        for (n, line) in lines.enumerate() {
            if line.is_empty() {
                continue;
            }
            let bad = || format!("line {} is not an entry: {line:?}", n + 2);
            let fields: Vec<&str> = line.split('\t').collect();
            let (handed, path) = match fields.as_slice() {
                ["d", path] => (Handed::Dir, *path),
                ["l", path] => (Handed::Link, *path),
                ["f", hs, h0, h1, ws, w0, w1, path] => {
                    let stamp = |size: &str, sec: &str, nsec: &str| -> Option<Stamp> {
                        Some(Stamp {
                            size: size.parse().ok()?,
                            mtime: (sec.parse().ok()?, nsec.parse().ok()?),
                        })
                    };
                    let host = stamp(hs, h0, h1).ok_or_else(bad)?;
                    let work = stamp(ws, w0, w1).ok_or_else(bad)?;
                    (Handed::File { host, work }, *path)
                }
                _ => return Err(bad()),
            };
            if !plain_rel(path) || entries.insert(path.to_string(), handed).is_some() {
                return Err(bad());
            }
        }
        Ok(List { entries })
    }
}

/// One folder of the tree being read, and the folder at the same place on the other side where there is one.
struct Frame {
    src: OwnedFd,
    other: Option<OwnedFd>,
    rel: String,
    names: Vec<OsString>,
    next: usize,
}

fn join(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.to_string()
    } else {
        format!("{rel}/{name}")
    }
}

fn split(rel: &str) -> (&str, &OsStr) {
    match rel.rsplit_once('/') {
        Some((dir, name)) => (dir, OsStr::new(name)),
        None => ("", OsStr::new(rel)),
    }
}

/// Refuse a work copy and a host folder that are one folder, or that lie inside one another.
fn apart(work: &OwnedFd, host: &OwnedFd) -> Result<(Meta, Meta), Error> {
    let (work_meta, host_meta) = (
        sys::meta_of(work).map_err(|e| cannot("look at", "the work copy", e))?,
        sys::meta_of(host).map_err(|e| cannot("look at", "the host folder", e))?,
    );
    if (work_meta.dev, work_meta.ino) == (host_meta.dev, host_meta.ino) {
        return refused("the work copy and the host folder are the same folder");
    }
    let nested = sys::lies_within(work, &host_meta)
        .and_then(|inside| Ok(inside || sys::lies_within(host, &work_meta)?))
        .map_err(|e| cannot("place", "the work copy and the host folder", e))?;
    if nested {
        return refused("the work copy and the host folder lie inside one another");
    }
    Ok((work_meta, host_meta))
}

fn open_root(path: &Path, what: &str) -> Result<OwnedFd, Error> {
    sys::open_dir_readable(path).or_else(|e| {
        let why = if sys::is_link_refusal(&e) {
            "there is a link in its path; give the real path".to_string()
        } else {
            e.to_string()
        };
        refused(format!(
            "{what} {} cannot be opened as a folder: {why}",
            path.display()
        ))
    })
}

/// Read `file` until `buf` is full or the file ends.
fn fill(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut have = 0;
    while have < buf.len() {
        match file.read(&mut buf[have..]) {
            Ok(0) => break,
            Ok(n) => have += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(have)
}

/// Copy `from` to its end into `to`, taking the bytes off `budget`.
fn pour(from: &mut File, to: &mut File, budget: &mut u64) -> io::Result<u64> {
    let mut buf = vec![0u8; CHUNK];
    let mut total = 0u64;
    loop {
        let n = fill(from, &mut buf)?;
        if n == 0 {
            return Ok(total);
        }
        if n as u64 > *budget {
            return Err(io::Error::other("more bytes than this copy may carry"));
        }
        *budget -= n as u64;
        to.write_all(&buf[..n])?;
        total += n as u64;
    }
}

/// How a file's bytes are cloned (`sys::clone_file`); a test names a stand-in.
type CloneFn = fn(&File, &File) -> io::Result<()>;

/// Copy `from`, just opened, whole into `to`, new and empty, taking the bytes off `budget` as [`pour`] does. Where
/// `*clone` is set, the file system is first asked to clone the blocks (copy-on-write, `FICLONE`): no byte is read
/// or written, and `to` is still a file of its own, which a later write on either side does not reach. Where it
/// cannot, `to` is emptied again and the bytes are poured. An answer that the file system cannot clone at all turns
/// `*clone` off for the rest of the copy. Neither way changes what is made: the same bytes, in a new file of this
/// user's, whose mode and time are set after.
fn copy_whole(
    from: &mut File,
    to: &mut File,
    budget: &mut u64,
    clone: &mut bool,
    clone_fn: CloneFn,
) -> io::Result<u64> {
    if *clone && from.metadata()?.len() <= *budget {
        match clone_fn(to, from) {
            Ok(()) => {
                // The size cloned, which may have grown since it was looked at.
                let n = to.metadata()?.len();
                if n > *budget {
                    return Err(io::Error::other("more bytes than this copy may carry"));
                }
                *budget -= n;
                return Ok(n);
            }
            Err(e) => {
                if sys::is_clone_unsupported(&e) {
                    *clone = false;
                }
                // A clone that failed may still have changed `to`: it is emptied before the bytes are poured.
                to.set_len(0)?;
                to.seek(io::SeekFrom::Start(0))?;
                from.seek(io::SeekFrom::Start(0))?;
            }
        }
    }
    pour(from, to, budget)
}

fn same_content(a: &mut File, b: &mut File) -> io::Result<bool> {
    let (mut x, mut y) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
    loop {
        let (n, m) = (fill(a, &mut x)?, fill(b, &mut y)?);
        if n != m || x[..n] != y[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

// ---------------------------------------------------------------------------------------------------- in

/// What [`copy_in`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct InReport {
    pub files: u64,
    pub dirs: u64,
    pub links: u64,
    pub bytes: u64,
    /// What was not handed in, and why.
    pub left_out: Vec<(String, String)>,
}

struct InState {
    list: List,
    report: InReport,
    budget: u64,
    count: u64,
    max_files: u64,
    name_bytes: u64,
    max_name_bytes: u64,
    me: u32,
    /// Files are cloned (copy-on-write) until the file system says it cannot ([`copy_whole`]).
    clone: bool,
}

/// Fill the empty folder `work` from the folder `host` and return the hand-in list.
///
/// Handed in: folders, this user's plain files (with their permission bits and change times) and links (as
/// links, with their text unchanged: on the host side nothing ever follows one). Not handed in, and named in
/// the report: the repository's own `.git`, a file that belongs to another user (it may be readable here only
/// through a group this user is in, which is no reason to give it to an agent), a file that cannot be
/// read, a device, pipe or socket, and a name that is not plain text.
pub fn copy_in(host: &Path, work: &Path, limits: &Limits) -> Result<(List, InReport), Error> {
    copy_in_as(host, work, limits, sys::uid())
}

/// [`copy_in`] for the user id `me`: only that user's files are handed in. (Its own function so that the rule
/// can be tested without a second user on the machine.)
pub fn copy_in_as(
    host: &Path,
    work: &Path,
    limits: &Limits,
    me: u32,
) -> Result<(List, InReport), Error> {
    let host_fd = open_root(host, "the host folder")?;
    let work_fd = open_root(work, "the work copy")?;
    apart(&work_fd, &host_fd)?;
    let names = sys::names_in(&host_fd, limits.max_files)
        .map_err(|e| cannot("list", "the host folder", e))?;
    if !sys::is_empty_dir(&work_fd).map_err(|e| cannot("list", "the work copy", e))? {
        return refused(
            "the work copy must be an empty folder: files are handed in once, into a fresh one",
        );
    }
    let mut state = InState {
        list: List::default(),
        report: InReport::default(),
        budget: limits.max_bytes,
        count: 0,
        max_files: limits.max_files,
        name_bytes: 0,
        max_name_bytes: limits.max_name_bytes,
        me,
        clone: true,
    };
    let mut stack = vec![Frame {
        src: host_fd,
        other: Some(work_fd),
        rel: String::new(),
        names,
        next: 0,
    }];
    while let Some(top) = stack.last_mut() {
        let Some(name) = top.names.get(top.next).cloned() else {
            stack.pop();
            continue;
        };
        top.next += 1;
        let depth = stack.len();
        let top = &stack[depth - 1];
        if let Some(child) = in_step(top, &name, depth, &mut state)? {
            stack.push(child);
        }
    }
    Ok((state.list, state.report))
}

fn in_step(
    top: &Frame,
    name: &OsStr,
    depth: usize,
    st: &mut InState,
) -> Result<Option<Frame>, Error> {
    let Some(work) = top.other.as_ref() else {
        return refused("no folder to fill");
    };
    if let Some(why) = name_form_refusal(name) {
        let shown = join(&top.rel, &name.to_string_lossy());
        st.report.left_out.push((shown, why.to_string()));
        return Ok(None);
    }
    let text = name.to_string_lossy();
    let rel = join(&top.rel, &text);
    if is_git_folder(&text) {
        let why = "the repository's own data: never handed in";
        st.report.left_out.push((rel, why.to_string()));
        return Ok(None);
    }
    st.count += 1;
    if st.count > st.max_files {
        return refused(format!(
            "more than {} entries in the host folder",
            st.max_files
        ));
    }
    st.name_bytes += rel.len() as u64;
    if st.name_bytes > st.max_name_bytes {
        return refused(format!(
            "more than {} bytes of path text in the host folder",
            st.max_name_bytes
        ));
    }
    let pin = match sys::pin_at(&top.src, name) {
        Ok(pin) => pin,
        Err(e) if sys::is_link_refusal(&e) => {
            // A link is judged by its own owner, as a file is: it is looked at without being
            // followed, and one of another owner is not made in the work copy.
            let link = sys::meta_at(&top.src, name).map_err(|e| cannot("look at", &rel, e))?;
            if link.is_none_or(|m| m.uid != st.me) {
                let why = "not this user's link";
                st.report.left_out.push((rel, why.to_string()));
                return Ok(None);
            }
            let target =
                sys::readlink_at(&top.src, name).map_err(|e| cannot("read the link", &rel, e))?;
            sys::symlink_at(&target, work, name).map_err(|e| cannot("make the link", &rel, e))?;
            st.list.entries.insert(rel, Handed::Link);
            st.report.links += 1;
            return Ok(None);
        }
        Err(e) => return Err(cannot("look at", &rel, e)),
    };
    let meta = sys::meta_of(&pin).map_err(|e| cannot("look at", &rel, e))?;
    match meta.kind {
        Kind::Link | Kind::Other => {
            let why = "a device, pipe or socket";
            st.report.left_out.push((rel, why.to_string()));
            Ok(None)
        }
        Kind::File => {
            if meta.uid != st.me {
                let why = "not this user's file";
                st.report.left_out.push((rel, why.to_string()));
                return Ok(None);
            }
            let mut from = match sys::open_pinned_file(&pin) {
                Ok(from) => from,
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    let why = "a file that cannot be read";
                    st.report.left_out.push((rel, why.to_string()));
                    return Ok(None);
                }
                Err(e) => return Err(cannot("open", &rel, e)),
            };
            let mut to = sys::create_at(work, name, 0o600).map_err(|e| cannot("make", &rel, e))?;
            let bytes = copy_whole(
                &mut from,
                &mut to,
                &mut st.budget,
                &mut st.clone,
                sys::clone_file,
            )
            .map_err(|e| cannot("copy", &rel, e))?;
            sys::set_mode(&to, meta.mode & 0o777)
                .map_err(|e| cannot("set the mode of", &rel, e))?;
            sys::set_mtime(&to, meta.mtime).map_err(|e| cannot("set the time of", &rel, e))?;
            let made = sys::meta_of(&to).map_err(|e| cannot("look at", &rel, e))?;
            let handed = Handed::File {
                host: Stamp::of(&meta),
                work: Stamp::of(&made),
            };
            st.list.entries.insert(rel, handed);
            st.report.files += 1;
            st.report.bytes += bytes;
            Ok(None)
        }
        Kind::Dir => {
            if depth >= MAX_DEPTH {
                return refused(format!(
                    "folders nested more than {MAX_DEPTH} deep at {rel:?}"
                ));
            }
            // A folder of another owner is not entered: what is under it is not this user's to hand over,
            // whoever each entry belongs to.
            if meta.uid != st.me {
                let why = "not this user's folder";
                st.report.left_out.push((rel, why.to_string()));
                return Ok(None);
            }
            let src = match sys::open_pinned_dir(&pin) {
                Ok(src) => src,
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    let why = "a folder that cannot be read";
                    st.report.left_out.push((rel, why.to_string()));
                    return Ok(None);
                }
                Err(e) => return Err(cannot("open the folder", &rel, e)),
            };
            let left = st.max_files.saturating_sub(st.count);
            let names = sys::names_in(&src, left).map_err(|e| cannot("list", &rel, e))?;
            sys::mkdir_at(work, name, 0o777).map_err(|e| cannot("make the folder", &rel, e))?;
            let made = sys::pin_at(work, name).map_err(|e| cannot("open the folder", &rel, e))?;
            let other =
                sys::open_pinned_dir(&made).map_err(|e| cannot("open the folder", &rel, e))?;
            st.list.entries.insert(rel.clone(), Handed::Dir);
            st.report.dirs += 1;
            Ok(Some(Frame {
                src,
                other: Some(other),
                rel,
                names,
                next: 0,
            }))
        }
    }
}

// --------------------------------------------------------------------------------------------------- out

/// What [`copy_out`] did. Every list holds relative paths.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OutReport {
    /// Files written on the host: new ones and replaced ones.
    pub written: Vec<String>,
    /// Files removed on the host.
    pub removed: Vec<String>,
    pub made_dirs: Vec<String>,
    pub removed_dirs: Vec<String>,
    /// Files that are the same on both sides.
    pub unchanged: u64,
    /// Files the host changed or removed since hand-in and the agent did not touch: the host's state stands.
    pub kept_host: Vec<String>,
    /// What did not come back, and why.
    pub left_out: Vec<(String, String)>,
    /// Bytes written on the host.
    pub bytes: u64,
}

impl OutReport {
    /// Did the host folder change at all?
    pub fn changed(&self) -> bool {
        !(self.written.is_empty()
            && self.removed.is_empty()
            && self.made_dirs.is_empty()
            && self.removed_dirs.is_empty())
    }
}

/// The staging folder: beside the host folder, on the same filesystem, outside the host folder and the work
/// copy. It is removed when the copy ends, with an error or without. A copy that is killed cannot remove it:
/// it then stays beside the host folder, holding what was staged. Staged files are named by number.
struct Staging {
    parent: OwnedFd,
    name: OsString,
    fd: OwnedFd,
    made: u64,
}

impl Staging {
    fn clear(&mut self) {
        for n in 0..self.made {
            let _ = sys::unlink_at(&self.fd, OsStr::new(&n.to_string()));
        }
        self.made = 0;
        let _ = sys::rmdir_at(&self.parent, &self.name);
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        self.clear();
    }
}

/// How a staged file gets its permission bits.
enum Bits {
    /// A file the agent created: as any new file of this user's, executable or not.
    New { exec: bool },
    /// A file the host already had: its nine permission bits.
    Keep(u32),
}

struct Planned {
    rel: String,
    staged: u64,
    /// The host's file this one replaces, as it was seen; `None` for a file the host does not have.
    over: Option<Stamp>,
    work: Stamp,
}

struct OutState<'a> {
    list: Option<&'a List>,
    budget: u64,
    count: u64,
    max_files: u64,
    name_bytes: u64,
    max_name_bytes: u64,
    /// Every path that exists in the work copy, in whatever form.
    seen: BTreeSet<String>,
    /// Paths that exist in the work copy but were not gone into: nothing under them is removed on the host.
    not_entered: BTreeSet<String>,
    mkdirs: Vec<String>,
    writes: Vec<Planned>,
    /// Files that are the same on both sides although a stamp differs: the list is brought up to date.
    refresh: Vec<(String, Stamp, Stamp)>,
    report: OutReport,
}

/// Take what the agent wrote in `work` back into `host`, against the hand-in `list` (see the module text for
/// the rules). Returns the report and the list as it stands after the copy. `staging_parent` is the folder the
/// staging folder is made in: by default the host folder's parent; it must be on the host folder's filesystem.
pub fn copy_out(
    work: &Path,
    host: &Path,
    list: Option<&List>,
    limits: &Limits,
    staging_parent: Option<&Path>,
) -> Result<(OutReport, Option<List>), Error> {
    copy_out_then(work, host, list, limits, staging_parent, &mut || {})
}

/// [`copy_out`], with `before_apply` called once the whole work copy has been read and staged and before the
/// first change to the host folder. (Its own function so that a host change in that moment can be tested.)
fn copy_out_then(
    work: &Path,
    host: &Path,
    list: Option<&List>,
    limits: &Limits,
    staging_parent: Option<&Path>,
    before_apply: &mut dyn FnMut(),
) -> Result<(OutReport, Option<List>), Error> {
    let work_fd = open_root(work, "the work copy")?;
    let host_fd = open_root(host, "the host folder")?;
    let (work_meta, host_meta) = apart(&work_fd, &host_fd)?;
    let names = sys::names_in(&work_fd, limits.max_files)
        .map_err(|e| cannot("list", "the work copy", e))?;
    let mut staging = make_staging(host, staging_parent, &host_meta, &work_meta)?;
    let mut st = OutState {
        list,
        budget: limits.max_bytes,
        count: 0,
        max_files: limits.max_files,
        name_bytes: 0,
        max_name_bytes: limits.max_name_bytes,
        seen: BTreeSet::new(),
        not_entered: BTreeSet::new(),
        mkdirs: Vec::new(),
        writes: Vec::new(),
        refresh: Vec::new(),
        report: OutReport::default(),
    };

    // 1. Read the whole work copy and stage every file that will be written. Nothing on the host changes.
    let host_root =
        sys::open_pinned_dir(&host_fd).map_err(|e| cannot("open", "the host folder", e))?;
    let mut stack = vec![Frame {
        src: work_fd,
        other: Some(host_root),
        rel: String::new(),
        names,
        next: 0,
    }];
    while let Some(top) = stack.last_mut() {
        let Some(name) = top.names.get(top.next).cloned() else {
            stack.pop();
            continue;
        };
        top.next += 1;
        let depth = stack.len();
        let top = &stack[depth - 1];
        if let Some(child) = out_step(top, &name, depth, &mut st, &mut staging)? {
            stack.push(child);
        }
    }

    // 2. What was handed in and is gone from the work copy. Still nothing on the host changes.
    let (mut removes, mut rmdirs) = (Vec::new(), Vec::new());
    for (rel, handed) in list.map(|l| &l.entries).into_iter().flatten() {
        if st.seen.contains(rel) || under_any(rel, &st.not_entered) {
            continue;
        }
        if rel.split('/').any(is_git_metadata) {
            if !matches!(handed, Handed::Dir) {
                let why = "git metadata: not removed on the host";
                st.report.left_out.push((rel.clone(), why.to_string()));
            }
            continue;
        }
        match handed {
            Handed::Dir => rmdirs.push(rel.clone()),
            Handed::Link => {
                let why = "a link was removed in the work copy: links are not changed on the host";
                st.report.left_out.push((rel.clone(), why.to_string()));
            }
            Handed::File { host, .. } => {
                let (dir, name) = split(rel);
                let now = match dir_for(&host_fd, dir).map_err(|e| cannot("look at", rel, e))? {
                    Some(d) => sys::meta_at(&d, name).map_err(|e| cannot("look at", rel, e))?,
                    None => None,
                };
                match now {
                    None => {}
                    Some(m) if m.kind == Kind::File && Stamp::of(&m) == *host => {
                        removes.push((rel.clone(), *host));
                    }
                    Some(m) if m.kind == Kind::File => {
                        let why = "changed on the host since it was handed in: not removed";
                        st.report.left_out.push((rel.clone(), why.to_string()));
                    }
                    Some(_) => {
                        let why = "the host has something else at this name: not removed";
                        st.report.left_out.push((rel.clone(), why.to_string()));
                    }
                }
            }
        }
    }

    // 3. The whole work copy was read. From here on the host folder changes.
    before_apply();
    let mut new_list = list.cloned();
    let mut update = |rel: &str, entry: Option<Handed>| {
        if let Some(l) = new_list.as_mut() {
            match entry {
                Some(handed) => l.entries.insert(rel.to_string(), handed),
                None => l.entries.remove(rel),
            };
        }
    };
    let part_way = |what: &str, rel: &str, e: io::Error, report: &OutReport| {
        Error::PartWay(format!(
            "cannot {what} {rel:?}: {e} (already done: {} written, {} removed)",
            report.written.len(),
            report.removed.len()
        ))
    };
    for (rel, host_stamp, work_stamp) in &st.refresh {
        let handed = Handed::File {
            host: *host_stamp,
            work: *work_stamp,
        };
        update(rel, Some(handed));
    }
    for (rel, then) in &removes {
        let (dir, name) = split(rel);
        let done = dir_for(&host_fd, dir).and_then(|d| match d {
            Some(d) if still_as_seen(&d, name, *then)? => sys::unlink_at(&d, name).map(|()| true),
            _ => Ok(false),
        });
        if done.map_err(|e| part_way("remove", rel, e, &st.report))? {
            st.report.removed.push(rel.clone());
            update(rel, None);
        } else {
            let why = "changed on the host while the copy ran: not removed";
            st.report.left_out.push((rel.clone(), why.to_string()));
        }
    }
    for rel in &st.mkdirs {
        let (dir, name) = split(rel);
        let made = ensure_dirs(&host_fd, dir).and_then(|d| sys::mkdir_at(&d, name, 0o777));
        match made {
            Ok(()) => {
                st.report.made_dirs.push(rel.clone());
                update(rel, Some(Handed::Dir));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(part_way("make the folder", rel, e, &st.report)),
        }
    }
    for w in &st.writes {
        let (dir, name) = split(&w.rel);
        let staged = OsString::from(w.staged.to_string());
        let d = ensure_dirs(&host_fd, dir).map_err(|e| part_way("reach", &w.rel, e, &st.report))?;
        let moved = match w.over {
            None => sys::rename_new_at(&staging.fd, &staged, &d, name),
            Some(then) => match still_as_seen(&d, name, then) {
                Ok(true) => sys::rename_at(&staging.fd, &staged, &d, name),
                Ok(false) => {
                    let why = "changed on the host while the copy ran";
                    st.report.left_out.push((w.rel.clone(), why.to_string()));
                    continue;
                }
                Err(e) => Err(e),
            },
        };
        match moved {
            Ok(()) => {
                let now = sys::meta_at(&d, name)
                    .ok()
                    .flatten()
                    .map(|m| Stamp::of(&m))
                    .unwrap_or(w.work);
                st.report.bytes += now.size;
                st.report.written.push(w.rel.clone());
                let handed = Handed::File {
                    host: now,
                    work: w.work,
                };
                update(&w.rel, Some(handed));
            }
            Err(e) if w.over.is_none() && e.kind() == io::ErrorKind::AlreadyExists => {
                let why = "appeared on the host while the copy ran";
                st.report.left_out.push((w.rel.clone(), why.to_string()));
            }
            Err(e) => return Err(part_way("write", &w.rel, e, &st.report)),
        }
    }
    for rel in rmdirs.iter().rev() {
        let (dir, name) = split(rel);
        if let Ok(Some(d)) = dir_for(&host_fd, dir) {
            match sys::rmdir_at(&d, name) {
                Ok(()) => {
                    st.report.removed_dirs.push(rel.clone());
                    update(rel, None);
                }
                Err(e) if sys::meta_at(&d, name).is_ok_and(|m| m.is_some()) => {
                    // The agent removed the folder; on the host something still stands at that name. Mostly it
                    // still holds a file that was kept; any other reason is given in the system's words.
                    let why = if sys::is_not_empty(&e) {
                        "folder not removed on the host: it is not empty there".to_string()
                    } else {
                        format!("folder not removed on the host: {e}")
                    };
                    st.report.left_out.push((rel.clone(), why));
                }
                Err(_) => {}
            }
        }
    }
    staging.clear();
    Ok((st.report, new_list))
}

/// Is the host's `name` in `dir` still the plain file with the size and change time seen when the copy was read?
fn still_as_seen(dir: &OwnedFd, name: &OsStr, then: Stamp) -> io::Result<bool> {
    let now = sys::meta_at(dir, name)?;
    Ok(now.is_some_and(|m| m.kind == Kind::File && Stamp::of(&m) == then))
}

fn under_any(rel: &str, set: &BTreeSet<String>) -> bool {
    let mut end = 0;
    while let Some(at) = rel[end..].find('/') {
        end += at;
        if set.contains(&rel[..end]) {
            return true;
        }
        end += 1;
    }
    false
}

fn make_staging(
    host: &Path,
    parent: Option<&Path>,
    host_meta: &Meta,
    work_meta: &Meta,
) -> Result<Staging, Error> {
    let parent_path = match parent {
        Some(p) => p.to_path_buf(),
        None => match host.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            Some(_) => Path::new(".").to_path_buf(),
            None => return refused("the host folder has no parent to stage beside"),
        },
    };
    let parent = open_root(&parent_path, "the staging place")?;
    // The staged files are named again when they are moved into place, so the staging folder must be where the
    // agent cannot put a name of its own; and a copy that is cut must leave nothing inside the host folder.
    // Decided by inodes: the default place comes from the host folder's path text, which can end in `..`.
    let inside = sys::lies_within(&parent, host_meta)
        .and_then(|in_host| Ok(in_host || sys::lies_within(&parent, work_meta)?))
        .map_err(|e| cannot("place", "the staging place", e))?;
    if inside {
        return refused(format!(
            "the staging place {} lies inside the host folder or the work copy; name one outside both with --staging",
            parent_path.display()
        ));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let name = OsString::from(format!(".workroom-incoming-{}-{nanos}", std::process::id()));
    sys::mkdir_at(&parent, &name, 0o700).map_err(|e| {
        Error::Refused(format!(
            "cannot make a staging folder in {}: {e}",
            parent_path.display()
        ))
    })?;
    let opened = sys::pin_at(&parent, &name).and_then(|pin| {
        let fd = sys::open_pinned_dir(&pin)?;
        let meta = sys::meta_of(&fd)?;
        Ok((fd, meta))
    });
    let (fd, meta) = match opened {
        Ok(pair) => pair,
        Err(e) => {
            let _ = sys::rmdir_at(&parent, &name);
            return refused(format!("cannot open the staging folder: {e}"));
        }
    };
    let staging = Staging {
        parent,
        name,
        fd,
        made: 0,
    };
    if meta.dev != host_meta.dev {
        // Dropping `staging` removes the folder again.
        return refused(format!(
            "the staging place {} is not on the host folder's filesystem: a staged file could not be moved into place in one step",
            parent_path.display()
        ));
    }
    Ok(staging)
}

/// The folder `rel_dir` below `root`, or `None` when a part of it is missing or is not a folder.
fn dir_for(root: &OwnedFd, rel_dir: &str) -> io::Result<Option<OwnedFd>> {
    let mut cur = sys::open_pinned_dir(root)?;
    for part in rel_dir.split('/').filter(|p| !p.is_empty()) {
        let pin = match sys::pin_at(&cur, OsStr::new(part)) {
            Ok(pin) => pin,
            Err(e) if e.kind() == io::ErrorKind::NotFound || sys::is_link_refusal(&e) => {
                return Ok(None)
            }
            Err(e) => return Err(e),
        };
        if sys::meta_of(&pin)?.kind != Kind::Dir {
            return Ok(None);
        }
        cur = sys::open_pinned_dir(&pin)?;
    }
    Ok(Some(cur))
}

/// The folder `rel_dir` below `root`, made where it is missing.
fn ensure_dirs(root: &OwnedFd, rel_dir: &str) -> io::Result<OwnedFd> {
    let mut cur = sys::open_pinned_dir(root)?;
    for part in rel_dir.split('/').filter(|p| !p.is_empty()) {
        let name = OsStr::new(part);
        match sys::mkdir_at(&cur, name, 0o777) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let pin = sys::pin_at(&cur, name)?;
        if sys::meta_of(&pin)?.kind != Kind::Dir {
            return Err(io::Error::other(format!(
                "{part:?} is not a folder on the host"
            )));
        }
        cur = sys::open_pinned_dir(&pin)?;
    }
    Ok(cur)
}

fn stage(staging: &mut Staging, pin: &OwnedFd, bits: Bits, budget: &mut u64) -> io::Result<u64> {
    let mut from = sys::open_pinned_file(pin)?;
    let number = staging.made;
    let name = OsString::from(number.to_string());
    let asked = match bits {
        Bits::New { exec: true } => 0o777,
        Bits::New { exec: false } => 0o666,
        Bits::Keep(_) => 0o600,
    };
    let mut to = sys::create_at(&staging.fd, &name, asked)?;
    staging.made += 1;
    pour(&mut from, &mut to, budget)?;
    if let Bits::Keep(mode) = bits {
        sys::set_mode(&to, mode)?;
    }
    Ok(number)
}

/// Is the pinned work-copy file the same, byte for byte, as the host's file `name` in `host_dir`?
fn same_as_host(
    pin: &OwnedFd,
    meta: &Meta,
    host_dir: &OwnedFd,
    name: &OsStr,
    host: &Meta,
) -> io::Result<bool> {
    if meta.size != host.size {
        return Ok(false);
    }
    let host_pin = sys::pin_at(host_dir, name)?;
    if sys::meta_of(&host_pin)?.kind != Kind::File {
        return Ok(false);
    }
    same_content(
        &mut sys::open_pinned_file(pin)?,
        &mut sys::open_pinned_file(&host_pin)?,
    )
}

fn out_step(
    top: &Frame,
    name: &OsStr,
    depth: usize,
    st: &mut OutState,
    staging: &mut Staging,
) -> Result<Option<Frame>, Error> {
    if let Some(why) = name_form_refusal(name) {
        let shown = join(&top.rel, &name.to_string_lossy());
        st.report.left_out.push((shown, why.to_string()));
        return Ok(None);
    }
    let text = name.to_string_lossy();
    let rel = join(&top.rel, &text);
    st.count += 1;
    if st.count > st.max_files {
        return refused(format!(
            "more than {} entries in the work copy",
            st.max_files
        ));
    }
    // The path is kept (below, and for each file that is planned) until the copy ends: it is counted first.
    st.name_bytes += rel.len() as u64;
    if st.name_bytes > st.max_name_bytes {
        return refused(format!(
            "more than {} bytes of path text in the work copy",
            st.max_name_bytes
        ));
    }
    st.seen.insert(rel.clone());
    let handed = st.list.and_then(|l| l.entries.get(&rel)).copied();
    let host_meta = match &top.other {
        Some(dir) => sys::meta_at(dir, name).map_err(|e| cannot("look at the host's", &rel, e))?,
        None => None,
    };
    let leave = |st: &mut OutState, rel: String, why: &str| {
        st.not_entered.insert(rel.clone());
        st.report.left_out.push((rel, why.to_string()));
    };
    let pin = match sys::pin_at(&top.src, name) {
        Ok(pin) => pin,
        Err(e) if sys::is_link_refusal(&e) => {
            // A link. One that was handed in and still reads as the host's own says nothing new.
            let as_handed = matches!(handed, Some(Handed::Link))
                && host_meta.is_some_and(|m| m.kind == Kind::Link)
                && top.other.as_ref().is_some_and(|dir| {
                    let (ours, theirs) = (
                        sys::readlink_at(dir, name),
                        sys::readlink_at(&top.src, name),
                    );
                    matches!((ours, theirs), (Ok(a), Ok(b)) if a == b)
                });
            if as_handed {
                st.not_entered.insert(rel);
            } else {
                leave(st, rel, "a link: links are not taken back");
            }
            return Ok(None);
        }
        Err(e) => return Err(cannot("look at", &rel, e)),
    };
    let meta = sys::meta_of(&pin).map_err(|e| cannot("look at", &rel, e))?;
    let stamp = Stamp::of(&meta);
    if is_git_metadata(&text) {
        // A metadata file that was handed in for reading and was not touched says nothing new.
        let untouched = meta.kind == Kind::File
            && matches!(handed, Some(Handed::File { work, .. }) if work == stamp);
        if untouched {
            st.not_entered.insert(rel);
        } else {
            leave(st, rel, "git metadata");
        }
        return Ok(None);
    }
    match meta.kind {
        Kind::Link | Kind::Other => {
            leave(st, rel, "a device, pipe or socket");
            Ok(None)
        }
        Kind::Dir => {
            if depth >= MAX_DEPTH {
                return refused(format!(
                    "folders nested more than {MAX_DEPTH} deep at {rel:?}"
                ));
            }
            let other = match (host_meta.map(|m| m.kind), &top.other) {
                (None, _) => {
                    if handed.is_none() {
                        st.mkdirs.push(rel.clone());
                    }
                    None
                }
                (Some(Kind::Dir), Some(dir)) => {
                    let opened = sys::pin_at(dir, name).and_then(|p| sys::open_pinned_dir(&p));
                    Some(opened.map_err(|e| cannot("open the host's folder", &rel, e))?)
                }
                (Some(_), _) => {
                    leave(st, rel, "the host has something else at this name");
                    return Ok(None);
                }
            };
            let src = sys::open_pinned_dir(&pin).map_err(|e| cannot("read the folder", &rel, e))?;
            let left = st.max_files.saturating_sub(st.count);
            let names = sys::names_in(&src, left).map_err(|e| cannot("list", &rel, e))?;
            Ok(Some(Frame {
                src,
                other,
                rel,
                names,
                next: 0,
            }))
        }
        Kind::File => {
            st.not_entered.insert(rel.clone());
            let exec = meta.mode & 0o100 != 0;
            let mut write = |st: &mut OutState, rel: String, bits: Bits, over: Option<Stamp>| {
                let staged = stage(staging, &pin, bits, &mut st.budget)
                    .map_err(|e| cannot("read", &rel, e))?;
                st.writes.push(Planned {
                    rel,
                    staged,
                    over,
                    work: stamp,
                });
                Ok::<(), Error>(())
            };
            let same = |host: &Meta| match &top.other {
                Some(dir) => same_as_host(&pin, &meta, dir, name, host)
                    .map_err(|e| cannot("compare", &rel, e)),
                None => Ok(false),
            };
            let out = |st: &mut OutState, rel: String, why: &str| {
                st.report.left_out.push((rel, why.to_string()));
            };
            match (host_meta, handed) {
                (None, None) => write(st, rel, Bits::New { exec }, None)?,
                (None, Some(Handed::File { work, .. })) if work == stamp => {
                    st.report.kept_host.push(rel);
                }
                (None, Some(Handed::File { .. })) => {
                    out(st, rel, "removed on the host since it was handed in");
                }
                (None, Some(_)) => out(st, rel, "changed on the host since it was handed in"),
                (Some(host), _) if host.kind != Kind::File => {
                    out(st, rel, "the host has something else at this name");
                }
                (Some(host), Some(Handed::File { host: then, work })) => {
                    let host_changed = Stamp::of(&host) != then;
                    if stamp == work {
                        if host_changed {
                            st.report.kept_host.push(rel);
                        } else {
                            st.report.unchanged += 1;
                        }
                    } else if same(&host)? {
                        st.report.unchanged += 1;
                        st.refresh.push((rel, Stamp::of(&host), stamp));
                    } else if host_changed {
                        out(st, rel, "changed on the host since it was handed in");
                    } else {
                        let over = Some(Stamp::of(&host));
                        write(st, rel, Bits::Keep(host.mode & 0o777), over)?;
                    }
                }
                (Some(host), _) => {
                    if same(&host)? {
                        st.report.unchanged += 1;
                    } else {
                        out(st, rel, "the host has a file there that was not handed in");
                    }
                }
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("fence-copy-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("a scratch folder");
        std::fs::canonicalize(&base).expect("its real path")
    }

    #[test]
    fn the_name_rule_folds_case_and_trailing_dots_and_blanks() {
        for name in [
            ".git",
            ".GIT",
            ".Git. .",
            ".gitmodules ",
            ".GitAttributes.",
            ".lfsconfig",
        ] {
            assert!(is_git_metadata(name), "{name:?}");
        }
        for name in [
            ".gitignore",
            ".github",
            ".gitkeep",
            "gitattributes",
            "about.git.md",
            "git",
            ".git2",
        ] {
            assert!(!is_git_metadata(name), "{name:?}");
        }
        assert_eq!(
            path_refusal("a/b/.GIT /hooks/pre-commit"),
            Some("git metadata")
        );
        assert_eq!(path_refusal("a/../b"), Some("not a plain relative path"));
        assert_eq!(path_refusal("/a"), Some("not a plain relative path"));
        assert_eq!(path_refusal("src/main.rs"), None);
        assert!(name_form_refusal(OsStr::new("a\nb")).is_some());
        assert!(name_form_refusal(OsStr::new("résumé.txt")).is_none());
    }

    #[test]
    fn a_list_reads_back_as_it_was_written_and_nothing_else_reads() {
        let mut list = List::default();
        let stamp = |n| Stamp {
            size: n,
            mtime: (1_700_000_000 + n as i64, 123_456_789),
        };
        list.entries.insert("a".into(), Handed::Dir);
        list.entries.insert("a/l".into(), Handed::Link);
        list.entries.insert(
            "a/with blank.txt".into(),
            Handed::File {
                host: stamp(5),
                work: stamp(6),
            },
        );
        assert_eq!(List::parse(&list.render()), Ok(list.clone()));
        let text = list.render();
        assert!(List::parse(&text.replacen("workroom", "Workroom", 1)).is_err());
        assert!(List::parse(&format!("{text}d\t../up\n")).is_err());
        assert!(
            List::parse(&format!("{text}d\ta\n")).is_err(),
            "a path twice"
        );
        assert!(List::parse(&format!("{text}f\t1\t2\tx\n")).is_err());
    }

    #[test]
    fn a_round_trip_takes_back_an_edit_a_new_file_and_a_removal_and_nothing_else() {
        let base = scratch("round");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("src")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("src/a.txt"), "one\n").expect("a file");
        std::fs::write(host.join("src/gone.txt"), "old\n").expect("a file");
        std::fs::write(host.join("secret"), "s\n").expect("a file");
        std::fs::set_permissions(host.join("secret"), std::fs::Permissions::from_mode(0o600))
            .expect("mode");
        std::fs::create_dir_all(host.join(".git")).expect("folders");
        std::fs::write(host.join(".git/config"), "[core]\n").expect("a file");

        let limits = Limits::default();
        let (list, report) = copy_in(&host, &work, &limits).expect("handed in");
        assert_eq!((report.files, report.dirs), (3, 1));
        assert!(
            !work.join(".git").exists(),
            "the repository's own folder is not handed in"
        );
        assert_eq!(list.entries.len(), 4);

        std::fs::write(work.join("src/a.txt"), "one and more\n").expect("edit");
        std::fs::write(work.join("secret"), "changed\n").expect("edit");
        std::fs::set_permissions(work.join("secret"), std::fs::Permissions::from_mode(0o777))
            .expect("mode");
        std::fs::remove_file(work.join("src/gone.txt")).expect("remove");
        std::fs::create_dir_all(work.join("new/.git")).expect("folders");
        std::fs::write(work.join("new/.git/config"), "[core]\n\tfsmonitor = x\n").expect("a file");
        std::fs::write(work.join("new/tool.sh"), "#!/bin/sh\n").expect("a file");
        std::fs::set_permissions(
            work.join("new/tool.sh"),
            std::fs::Permissions::from_mode(0o4755),
        )
        .expect("mode");
        std::os::unix::fs::symlink("/etc/hostname", work.join("link.txt")).expect("a link");

        let (out, new_list) =
            copy_out(&work, &host, Some(&list), &limits, None).expect("taken back");
        assert_eq!(out.written, ["new/tool.sh", "secret", "src/a.txt"]);
        assert_eq!(out.removed, ["src/gone.txt"]);
        assert_eq!(out.made_dirs, ["new"]);
        let left: Vec<&str> = out.left_out.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(left, ["link.txt", "new/.git"]);
        assert_eq!(
            std::fs::read_to_string(host.join("src/a.txt")).expect("reads"),
            "one and more\n"
        );
        let mode = |p: &str| {
            std::fs::symlink_metadata(host.join(p))
                .expect("there")
                .permissions()
                .mode()
                & 0o7777
        };
        assert_eq!(mode("secret"), 0o600, "a file the host had keeps its bits");
        assert_eq!(
            mode("new/tool.sh") & 0o7111,
            0o111,
            "a new file may be executable and nothing more"
        );
        assert!(!host.join("new/.git").exists() && !host.join("link.txt").exists());
        assert!(
            host.join(".git/config").exists(),
            "the host's own is untouched"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&base)
            .expect("lists")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(
            leftovers.len(),
            2,
            "no staging folder is left: {leftovers:?}"
        );

        let again = copy_out(&work, &host, new_list.as_ref(), &limits, None).expect("again");
        assert!(
            !again.0.changed(),
            "a second copy finds nothing to do: {:?}",
            again.0
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_file_of_another_user_is_not_handed_in() {
        let base = scratch("owner");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(&host).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("theirs.txt"), "not for the agent\n").expect("a file");
        // Every file here is this user's, so the copy is run as if for another user: all of them are "theirs".
        // (The host folder itself is the caller's choice and is not judged by owner; what is in it is.)
        let (list, report) =
            copy_in_as(&host, &work, &Limits::default(), sys::uid() + 1).expect("runs");
        assert_eq!(
            report.left_out,
            [("theirs.txt".to_string(), "not this user's file".to_string())]
        );
        assert_eq!(report.files, 0);
        assert!(!work.join("theirs.txt").exists());
        assert!(list.entries.is_empty(), "nothing is on the list");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_and_a_link_of_another_user_are_not_handed_in() {
        // Folders and links are judged by owner as plain files are. A folder of another owner is not
        // entered, so nothing under it is handed in; a link of another owner is not made in the work copy.
        let base = scratch("owner-dir-link");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("d/e")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("d/e/inside.txt"), "under their folder\n").expect("a file");
        std::os::unix::fs::symlink("d/e/inside.txt", host.join("l")).expect("a link");
        let (list, report) =
            copy_in_as(&host, &work, &Limits::default(), sys::uid() + 1).expect("runs");
        let mut left = report.left_out.clone();
        left.sort();
        assert_eq!(
            left,
            [
                ("d".to_string(), "not this user's folder".to_string()),
                ("l".to_string(), "not this user's link".to_string()),
            ]
        );
        assert_eq!((report.files, report.dirs, report.links), (0, 0, 0));
        assert!(!work.join("d").exists() && std::fs::symlink_metadata(work.join("l")).is_err());
        assert!(list.entries.is_empty(), "nothing is on the list");
        // Control: for this user the same folder is entered and the same link is made.
        let work2 = base.join("work2");
        std::fs::create_dir_all(&work2).expect("folders");
        let (_, mine) = copy_in(&host, &work2, &Limits::default()).expect("runs");
        assert_eq!((mine.files, mine.dirs, mine.links), (1, 2, 1));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_host_change_while_the_copy_runs_is_not_lost() {
        let base = scratch("race");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(&host).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        for name in ["edit.txt", "remove.txt", "other.txt"] {
            std::fs::write(host.join(name), "as handed in\n").expect("a file");
        }
        let (list, _) = copy_in(&host, &work, &Limits::default()).expect("handed in");
        std::fs::write(work.join("edit.txt"), "the agent's edit\n").expect("edit");
        std::fs::write(work.join("other.txt"), "the agent's other edit\n").expect("edit");
        std::fs::write(work.join("new.txt"), "the agent's new file\n").expect("new");
        std::fs::remove_file(work.join("remove.txt")).expect("removal");
        // The host's owner saves two files and makes a third after the work copy was read, before it is applied.
        let mut host_acts = || {
            std::fs::write(host.join("edit.txt"), "saved on the host meanwhile\n")
                .expect("host edit");
            std::fs::write(host.join("remove.txt"), "saved on the host meanwhile\n")
                .expect("host edit");
            std::fs::write(host.join("new.txt"), "made on the host meanwhile\n")
                .expect("host file");
        };
        let (report, _) = copy_out_then(
            &work,
            &host,
            Some(&list),
            &Limits::default(),
            None,
            &mut host_acts,
        )
        .expect("the copy runs");
        let read = |name: &str| std::fs::read_to_string(host.join(name)).expect("still there");
        assert_eq!(read("edit.txt"), "saved on the host meanwhile\n");
        assert_eq!(read("remove.txt"), "saved on the host meanwhile\n");
        assert_eq!(read("new.txt"), "made on the host meanwhile\n");
        assert_eq!(
            read("other.txt"),
            "the agent's other edit\n",
            "the untouched one is written"
        );
        let mut left = report.left_out.clone();
        left.sort();
        let want = [
            ("edit.txt", "changed on the host while the copy ran"),
            ("new.txt", "appeared on the host while the copy ran"),
            (
                "remove.txt",
                "changed on the host while the copy ran: not removed",
            ),
        ];
        assert_eq!(
            left,
            want.map(|(path, why)| (path.to_string(), why.to_string()))
        );
        assert_eq!(report.written, ["other.txt"]);
        assert!(report.removed.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn folders_inside_one_another_are_refused() {
        let base = scratch("nested");
        let host = base.join("host");
        std::fs::create_dir_all(host.join("deep/inner")).expect("folders");
        std::fs::write(host.join("a.txt"), "host\n").expect("a file");
        let inside = host.join("deep/inner");
        let nested = |r: Result<(), Error>| matches!(r, Err(Error::Refused(why)) if why.contains("inside one another"));
        let limits = Limits::default();
        assert!(nested(copy_in(&host, &inside, &limits).map(|_| ())));
        assert!(nested(copy_in(&inside, &host, &limits).map(|_| ())));
        assert!(nested(
            copy_out(&inside, &host, None, &limits, None).map(|_| ())
        ));
        assert!(nested(
            copy_out(&host, &inside, None, &limits, None).map(|_| ())
        ));
        assert!(matches!(
            copy_out(&host, &host, None, &limits, None),
            Err(Error::Refused(why)) if why.contains("the same folder")
        ));
        assert_eq!(
            std::fs::read_dir(&inside).expect("listed").count(),
            0,
            "nothing was written"
        );
        // Control: the same two calls with the folders side by side are taken.
        let work = base.join("work");
        std::fs::create_dir_all(&work).expect("a folder");
        let (list, _) = copy_in(&host, &work, &limits).expect("side by side is fine");
        copy_out(&work, &host, Some(&list), &limits, None).expect("and back");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn path_text_has_a_limit_of_its_own_in_both_directions() {
        let base = scratch("names");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("aaaaaaaaaa/bbbbbbbbbb")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("aaaaaaaaaa/bbbbbbbbbb/c.txt"), "x\n").expect("a file");
        // The three entries' paths are 10 + 21 + 27 = 58 bytes of text.
        let fits = Limits {
            max_name_bytes: 58,
            ..Limits::default()
        };
        let short = Limits {
            max_name_bytes: 57,
            ..Limits::default()
        };
        let said = match copy_in(&host, &work, &short) {
            Err(Error::Refused(why)) => why,
            other => panic!("wanted a refusal, got {other:?}"),
        };
        assert!(
            said.contains("more than 57 bytes of path text in the host folder"),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).expect("a fresh folder");
        let (list, _) = copy_in(&host, &work, &fits).expect("58 bytes fit");
        std::fs::write(work.join("aaaaaaaaaa/bbbbbbbbbb/c.txt"), "agent\n").expect("an edit");
        let said = match copy_out(&work, &host, Some(&list), &short, None) {
            Err(Error::Refused(why)) => why,
            other => panic!("wanted a refusal, got {other:?}"),
        };
        assert!(
            said.contains("more than 57 bytes of path text in the work copy"),
            "{said}"
        );
        assert_eq!(
            std::fs::read_to_string(host.join("aaaaaaaaaa/bbbbbbbbbb/c.txt")).expect("read"),
            "x\n",
            "a refused copy changed nothing"
        );
        let (report, _) = copy_out(&work, &host, Some(&list), &fits, None).expect("58 bytes fit");
        assert_eq!(report.written, ["aaaaaaaaaa/bbbbbbbbbb/c.txt"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_tree_deeper_than_the_limit_is_refused_in_both_directions() {
        let base = scratch("deep");
        let (host, work, back) = (base.join("host"), base.join("work"), base.join("back"));
        for dir in [&host, &work, &back] {
            std::fs::create_dir_all(dir).expect("folders");
        }
        let chain = |levels: usize| vec!["d"; levels].join("/");
        // The root and MAX_DEPTH - 1 folders below it are MAX_DEPTH levels: taken. One more is not.
        std::fs::create_dir_all(host.join(chain(MAX_DEPTH - 1))).expect("a deep tree");
        let limits = Limits::default();
        let (list, report) = copy_in(&host, &work, &limits).expect("the limit itself is taken");
        assert_eq!(report.dirs, MAX_DEPTH as u64 - 1);
        std::fs::create_dir_all(host.join(chain(MAX_DEPTH))).expect("one deeper");
        let fresh = base.join("fresh");
        std::fs::create_dir_all(&fresh).expect("a folder");
        let said = match copy_in(&host, &fresh, &limits) {
            Err(Error::Refused(why)) => why,
            other => panic!("wanted a refusal, got {other:?}"),
        };
        assert!(said.contains("folders nested more than 100 deep"), "{said}");
        std::fs::create_dir_all(work.join(chain(MAX_DEPTH))).expect("one deeper, by the agent");
        let said = match copy_out(&work, &back, Some(&list), &limits, None) {
            Err(Error::Refused(why)) => why,
            other => panic!("wanted a refusal, got {other:?}"),
        };
        assert!(said.contains("folders nested more than 100 deep"), "{said}");
        assert_eq!(
            std::fs::read_dir(&back).expect("listed").count(),
            0,
            "nothing came back"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_staging_place_is_outside_the_host_folder_and_the_work_copy() {
        let base = scratch("staging");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("deep")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("a.txt"), "host\n").expect("a file");
        let limits = Limits::default();
        let (list, _) = copy_in(&host, &work, &limits).expect("handed in");
        std::fs::write(work.join("a.txt"), "agent\n").expect("an edit");
        std::fs::create_dir_all(work.join("st")).expect("a folder of the agent's");
        let inside = |r: Result<(OutReport, Option<List>), Error>| match r {
            Err(Error::Refused(why)) => {
                why.contains("lies inside the host folder or the work copy")
            }
            _ => false,
        };
        for place in [
            work.clone(),
            work.join("st"),
            host.clone(),
            host.join("deep"),
        ] {
            assert!(
                inside(copy_out(&work, &host, Some(&list), &limits, Some(&place))),
                "{}",
                place.display()
            );
        }
        // The default place is read from the host folder's path: `host/deep/..` is the host folder, and the
        // folder its text is "in" is inside it.
        assert!(inside(copy_out(
            &work,
            &host.join("deep/.."),
            Some(&list),
            &limits,
            None
        )));
        assert_eq!(
            std::fs::read_to_string(host.join("a.txt")).expect("read"),
            "host\n"
        );
        for dir in [&work, &work.join("st"), &host, &host.join("deep")] {
            let left = std::fs::read_dir(dir)
                .expect("listed")
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".workroom-incoming-")
                })
                .count();
            assert_eq!(left, 0, "no staging folder was made in {}", dir.display());
        }
        // Control: a place outside both is taken.
        let (report, _) =
            copy_out(&work, &host, Some(&list), &limits, Some(&base)).expect("outside both");
        assert_eq!(report.written, ["a.txt"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_the_agent_removed_that_the_host_still_fills_is_named() {
        let base = scratch("rmdir");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("d")).expect("folders");
        std::fs::create_dir_all(host.join("gone")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("d/a.txt"), "host\n").expect("a file");
        std::fs::write(host.join("gone/b.txt"), "host\n").expect("a file");
        let limits = Limits::default();
        let (list, _) = copy_in(&host, &work, &limits).expect("handed in");
        std::fs::write(host.join("d/host-new.txt"), "made on the host later\n").expect("a file");
        std::fs::remove_dir_all(work.join("d")).expect("the agent removes it");
        std::fs::remove_dir_all(work.join("gone")).expect("and this one");
        let (report, _) = copy_out(&work, &host, Some(&list), &limits, None).expect("taken back");
        assert_eq!(report.removed, ["d/a.txt", "gone/b.txt"]);
        assert_eq!(report.removed_dirs, ["gone"], "the empty one is removed");
        assert!(
            host.join("d/host-new.txt").exists(),
            "the host's own file stays"
        );
        assert!(
            report.left_out.contains(&(
                "d".to_string(),
                "folder not removed on the host: it is not empty there".to_string()
            )),
            "{:?}",
            report.left_out
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn what_was_handed_in_under_a_folder_that_is_not_entered_is_not_removed() {
        // The agent puts a plain file where a handed-in folder was. The copy does not enter `d` (it is not a folder
        // any more) and does not replace the host's folder with a file; the files handed in under it are not "gone
        // from the work copy" either, so none of them is removed on the host (`under_any`).
        let base = scratch("under-any");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("d/e")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("d/a.txt"), "host\n").expect("a file");
        std::fs::write(host.join("d/e/b.txt"), "host\n").expect("a file");
        let limits = Limits::default();
        let (list, _) = copy_in(&host, &work, &limits).expect("handed in");
        std::fs::remove_dir_all(work.join("d")).expect("the agent removes the folder");
        std::fs::write(work.join("d"), "a file now\n").expect("and puts a file there");
        let (report, _) = copy_out(&work, &host, Some(&list), &limits, None).expect("taken back");
        assert!(
            report.removed.is_empty() && report.removed_dirs.is_empty(),
            "nothing under d is removed: {:?} {:?}",
            report.removed,
            report.removed_dirs
        );
        assert!(host.join("d/a.txt").is_file() && host.join("d/e/b.txt").is_file());
        assert!(
            report.left_out.iter().any(|(rel, _)| rel == "d"),
            "{:?}",
            report.left_out
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_that_cannot_be_removed_for_another_reason_is_named_with_that_reason() {
        // The agent removed `p/gone`. On the host the folder can be emptied, but `p` no longer lets anything be
        // taken out of it, so the folder itself stays: that is not "it is not empty there".
        let base = scratch("rmdir-why");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("p/gone")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("p/gone/b.txt"), "host\n").expect("a file");
        let limits = Limits::default();
        let (list, _) = copy_in(&host, &work, &limits).expect("handed in");
        std::fs::remove_dir_all(work.join("p/gone")).expect("the agent removes it");
        let closed = std::os::unix::fs::PermissionsExt::from_mode(0o555);
        std::fs::set_permissions(host.join("p"), closed).expect("mode");
        let result = copy_out(&work, &host, Some(&list), &limits, None);
        let open = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(host.join("p"), open).expect("mode");
        let (report, _) = result.expect("taken back");
        assert_eq!(report.removed, ["p/gone/b.txt"]);
        assert!(report.removed_dirs.is_empty(), "{:?}", report.removed_dirs);
        let why = report
            .left_out
            .iter()
            .find(|(name, _)| name == "p/gone")
            .map(|(_, why)| why.clone())
            .expect("the folder that stayed is named");
        assert!(
            why.starts_with("folder not removed on the host: ") && !why.contains("not empty"),
            "{why}"
        );
        assert!(host.join("p/gone").is_dir());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_file_that_cannot_be_read_ends_the_copy_with_the_host_as_it_was() {
        let base = scratch("cut");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(&host).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        std::fs::write(host.join("keep.txt"), "host\n").expect("a file");
        let (list, _) = copy_in(&host, &work, &Limits::default()).expect("handed in");
        std::fs::write(work.join("keep.txt"), "agent\n").expect("edit");
        std::fs::write(work.join("a-new.txt"), "new\n").expect("a file");
        std::fs::write(work.join("z-locked.txt"), "x\n").expect("a file");
        std::fs::set_permissions(
            work.join("z-locked.txt"),
            std::fs::Permissions::from_mode(0o000),
        )
        .expect("mode");
        let err =
            copy_out(&work, &host, Some(&list), &Limits::default(), None).expect_err("refused");
        assert!(
            matches!(&err, Error::Refused(why) if why.contains("z-locked.txt")),
            "{err:?}"
        );
        assert_eq!(
            std::fs::read_to_string(host.join("keep.txt")).expect("reads"),
            "host\n"
        );
        assert!(!host.join("a-new.txt").exists());
        let small = Limits {
            max_bytes: 3,
            ..Limits::default()
        };
        std::fs::set_permissions(
            work.join("z-locked.txt"),
            std::fs::Permissions::from_mode(0o644),
        )
        .expect("mode");
        assert!(matches!(
            copy_out(&work, &host, Some(&list), &small, None),
            Err(Error::Refused(_))
        ));
        assert_eq!(
            std::fs::read_to_string(host.join("keep.txt")).expect("reads"),
            "host\n"
        );
        let leftovers = std::fs::read_dir(&base).expect("lists").count();
        assert_eq!(leftovers, 2, "no staging folder is left");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Two files in a scratch folder: `from`, holding `text` and opened to read, and `to`, new and empty.
    fn pair(base: &Path, text: &[u8]) -> (File, File, PathBuf) {
        std::fs::write(base.join("from"), text).expect("a file");
        let from = File::open(base.join("from")).expect("opens");
        let to = File::create(base.join("to")).expect("made");
        (from, to, base.join("to"))
    }

    /// A clone that writes something else into the new file and then fails as a file system that cannot clone does.
    fn unsupported(to: &File, _from: &File) -> io::Result<()> {
        (&*to).write_all(b"half a clone")?;
        Err(io::Error::from_raw_os_error(
            Errno::OPNOTSUPP.raw_os_error(),
        ))
    }

    /// The same, failing for this one file only.
    fn failed_once(to: &File, _from: &File) -> io::Result<()> {
        (&*to).write_all(b"half a clone")?;
        Err(io::Error::from_raw_os_error(Errno::IO.raw_os_error()))
    }

    /// A clone that works: the new file gets the other's bytes, read through a handle of its own.
    fn cloned(to: &File, from: &File) -> io::Result<()> {
        let mut text = Vec::new();
        from.try_clone()?.read_to_end(&mut text)?;
        (&*to).write_all(&text)?;
        // As a clone does, the source is read from no place of its own: the caller's offset is left at the start.
        from.try_clone()?.seek(io::SeekFrom::Start(0))?;
        Ok(())
    }

    fn never(_to: &File, _from: &File) -> io::Result<()> {
        panic!("no clone was to be tried")
    }

    use rustix::io::Errno;

    #[test]
    fn a_clone_the_file_system_cannot_make_is_poured_instead_and_not_tried_again() {
        let base = scratch("clone-no");
        let (mut from, mut to, at) = pair(&base, b"the host's bytes\n");
        let (mut budget, mut clone) = (1000, true);
        let n =
            copy_whole(&mut from, &mut to, &mut budget, &mut clone, unsupported).expect("copied");
        assert_eq!(n, 17);
        assert_eq!(budget, 1000 - 17);
        assert!(!clone, "a file system that cannot clone is not asked again");
        assert_eq!(std::fs::read(&at).expect("reads"), b"the host's bytes\n");
        // Asked no more for the rest of the copy.
        let (mut from, mut to, at) = pair(&base, b"two\n");
        copy_whole(&mut from, &mut to, &mut budget, &mut clone, never).expect("copied");
        assert_eq!(std::fs::read(&at).expect("reads"), b"two\n");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_clone_that_fails_for_one_file_leaves_nothing_of_it_and_is_tried_for_the_next() {
        let base = scratch("clone-once");
        let (mut from, mut to, at) = pair(&base, b"abc");
        let (mut budget, mut clone) = (1000, true);
        copy_whole(&mut from, &mut to, &mut budget, &mut clone, failed_once).expect("copied");
        assert!(clone);
        assert_eq!(std::fs::read(&at).expect("reads"), b"abc");
        assert_eq!(budget, 997);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_cloned_file_counts_against_the_byte_limit_as_a_poured_one() {
        let base = scratch("clone-limit");
        let (mut from, mut to, at) = pair(&base, b"0123456789");
        let (mut budget, mut clone) = (100, true);
        assert_eq!(
            copy_whole(&mut from, &mut to, &mut budget, &mut clone, cloned).expect("cloned"),
            10
        );
        assert_eq!(budget, 90);
        assert_eq!(std::fs::read(&at).expect("reads"), b"0123456789");
        // A file larger than what is left is not cloned, and the copy is refused as a poured one is.
        let (mut from, mut to, _) = pair(&base, b"0123456789");
        let mut small = 5;
        let err = copy_whole(&mut from, &mut to, &mut small, &mut clone, never).expect_err("over");
        assert!(err.to_string().contains("more bytes"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// What is handed in is a file of its own, this user's, with the host file's bytes, permission bits and time,
    /// whether this machine's file system clones (copy-on-write) or not; an edit in the work copy does not reach the
    /// host. (This machine's file system decides which way is taken: the stand-ins above test each.)
    #[test]
    fn a_handed_in_file_is_its_own_whether_cloned_or_poured() {
        use std::os::unix::fs::MetadataExt;
        let base = scratch("clone-real");
        let (host, work) = (base.join("host"), base.join("work"));
        std::fs::create_dir_all(host.join("d")).expect("folders");
        std::fs::create_dir_all(&work).expect("folders");
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(host.join("d/big.bin"), &big).expect("a file");
        std::fs::set_permissions(
            host.join("d/big.bin"),
            std::fs::Permissions::from_mode(0o751),
        )
        .expect("mode");
        std::fs::write(host.join("small.txt"), "x\n").expect("a file");
        std::os::unix::fs::symlink("d/big.bin", host.join("link")).expect("a link");
        let (_, report) = copy_in(&host, &work, &Limits::default()).expect("handed in");
        assert_eq!((report.files, report.links, report.bytes), (2, 1, 300_002));
        let (h, w) = (
            std::fs::metadata(host.join("d/big.bin")).expect("host"),
            std::fs::metadata(work.join("d/big.bin")).expect("work"),
        );
        assert_ne!(h.ino(), w.ino());
        assert_eq!(w.uid(), sys::uid());
        assert_eq!(w.mode() & 0o7777, 0o751);
        assert_eq!((w.mtime(), w.mtime_nsec()), (h.mtime(), h.mtime_nsec()));
        assert_eq!(std::fs::read(work.join("d/big.bin")).expect("reads"), big);
        assert_eq!(
            std::fs::read_link(work.join("link")).expect("a link"),
            Path::new("d/big.bin")
        );
        let mut edit = std::fs::OpenOptions::new()
            .write(true)
            .open(work.join("d/big.bin"))
            .expect("opens");
        edit.write_all(b"agent").expect("writes");
        drop(edit);
        assert_eq!(std::fs::read(host.join("d/big.bin")).expect("reads"), big);
        let _ = std::fs::remove_dir_all(&base);
    }
}
