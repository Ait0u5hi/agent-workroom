//! Every system call the fence makes that the standard library does not offer, in one place, so that the crate
//! behind them (`rustix`) can be changed here and nowhere else.
//!
//! The crate forbids `unsafe` code everywhere but in one function here, [`close_others_on_exec`], which needs to
//! name descriptors by number (`rustix` 1.1.6 has no `close_range`); its comment says why that is sound.

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use rustix::fs::{
    chmodat, fchmod, fstat, futimens, mkdirat, openat, openat2, readlinkat, renameat,
    renameat_with, statat, symlinkat, unlinkat, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags,
    ResolveFlags, Stat, Timespec, Timestamps, CWD,
};
use rustix::io::{fcntl_getfd, fcntl_setfd, Errno, FdFlags};
use rustix::pipe::{pipe_with, PipeFlags};

/// The most a data pipe may be given. A pipe's buffer holds at least a page, so a write of this size to an empty
/// pipe can never block the caller.
pub const DATA_PIPE_MAX: usize = 4096;

/// The read end of a pipe that already holds `bytes` and whose write end is closed. The read end stays open across
/// an exec, so the program started next can be told its number (bwrap's `--ro-bind-data FD DEST`).
///
/// Call this only in a process with one thread that is about to exec: a descriptor that
/// stays open across exec is inherited by every program any thread starts meanwhile.
pub fn data_pipe(bytes: &[u8]) -> io::Result<OwnedFd> {
    if bytes.len() > DATA_PIPE_MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "a data pipe takes at most {DATA_PIPE_MAX} bytes (got {})",
                bytes.len()
            ),
        ));
    }
    let (read_end, write_end) = pipe_with(PipeFlags::CLOEXEC)?;
    let mut writer = std::fs::File::from(write_end);
    writer.write_all(bytes)?;
    drop(writer);
    fcntl_setfd(&read_end, FdFlags::empty())?;
    Ok(read_end)
}

/// A handle on the folder at `path` that names it and nothing more (nothing can be read or written through it),
/// opened with no link followed in any part of the path: the kernel refuses a path that has one
/// (`openat2` with `RESOLVE_NO_SYMLINKS`, Linux 5.6 and later). `O_NOFOLLOW` is left out on purpose: with it and
/// `O_PATH` the kernel hands back a handle on a final link itself, and the refusal would come from `O_DIRECTORY`
/// under another error; without it a link in any part, the last included, is the one error [`is_link_refusal`]
/// names. Closed on exec until [`keep_across_exec`].
///
/// What the handle names stays the same folder whatever is done to the path afterwards, which is why the fence
/// binds the handle and not the path where the bubblewrap in use can (`--bind-fd`).
pub fn open_dir_no_links(path: &Path) -> io::Result<OwnedFd> {
    Ok(openat2(
        CWD,
        path,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
    )?)
}

/// The file at `path`, which must exist already, opened for appending with no link followed in any part of the
/// path. Never waits (a FIFO with no reader is an error, not a hang). Closed on exec until [`keep_across_exec`].
pub fn open_append_no_links(path: &Path) -> io::Result<OwnedFd> {
    Ok(openat2(
        CWD,
        path,
        OFlags::WRONLY | OFlags::APPEND | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
    )?)
}

/// Let `fd` stay open in the program this process is about to become. The same warning as for [`data_pipe`]: only
/// in a process with one thread that is about to exec.
pub fn keep_across_exec(fd: impl AsFd) -> io::Result<()> {
    Ok(fcntl_setfd(fd, FdFlags::empty())?)
}

/// Mark every descriptor of this process from 3 up, except those in `keep`, to be closed when the process execs.
/// Returns how many were open across exec before.
///
/// A program started inside the fence inherits every descriptor that is still open across exec and that
/// bubblewrap was not told about. A handle on a folder of this machine, left open by whoever started
/// the launcher, would let the fenced program walk that folder. So the
/// command does not trust its caller: before it becomes the launcher, only 0, 1, 2 and the descriptors it hands
/// to bubblewrap by number stay open.
///
/// Call it only in a process with one thread that is about to exec. Fails (and the fence is then refused) when
/// the list of open descriptors cannot be read.
#[allow(unsafe_code)]
pub fn close_others_on_exec(keep: &[RawFd]) -> io::Result<usize> {
    let listing = format!("/proc/{}/fd", std::process::id());
    let mut numbers: Vec<RawFd> = Vec::new();
    for entry in std::fs::read_dir("/proc/self/fd")? {
        let entry = entry?;
        // The handle this listing itself reads through is closed when the loop ends; it is not a descriptor to
        // mark, and it must not be named afterwards.
        if std::fs::read_link(entry.path()).is_ok_and(|to| to.as_os_str() == listing.as_str()) {
            continue;
        }
        match entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<RawFd>().ok())
        {
            Some(n) => numbers.push(n),
            None => {
                return Err(io::Error::other(format!(
                    "an entry of /proc/self/fd is not a number: {:?}",
                    entry.file_name()
                )))
            }
        }
    }
    let mut marked = 0;
    for n in numbers {
        if n < 3 || keep.contains(&n) {
            continue;
        }
        // SAFETY: `borrow_raw` needs `n` to be an open descriptor for as long as the borrow lives. The kernel
        // has just listed `n` as open in this process, the one handle that was closed since (the listing's own)
        // was left out above, and this process has one thread, so nothing can close `n` before the two calls
        // below return. The borrow is used only to read and set the close-on-exec flag: nothing is read from,
        // written to or closed through it, so whatever in this process owns `n` is not disturbed.
        let fd = unsafe { BorrowedFd::borrow_raw(n) };
        let flags = match fcntl_getfd(fd) {
            Ok(flags) => flags,
            Err(Errno::BADF) => continue,
            Err(e) => return Err(e.into()),
        };
        if !flags.contains(FdFlags::CLOEXEC) {
            fcntl_setfd(fd, flags | FdFlags::CLOEXEC)?;
            marked += 1;
        }
    }
    Ok(marked)
}

// ---- one step at a time through a folder tree, never following a link (files in and out: `copy.rs`)

/// What an entry is, by its inode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Link,
    /// A device, a pipe or a socket.
    Other,
}

/// What the kernel says about one inode, as far as the copy reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    pub kind: Kind,
    /// The permission bits (the low twelve).
    pub mode: u32,
    pub uid: u32,
    pub size: u64,
    /// Seconds and nanoseconds of the last change to the content.
    pub mtime: (i64, u32),
    pub dev: u64,
    pub ino: u64,
}

// The field types of the kernel's record differ between architectures; the casts are no-ops on some.
#[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
fn meta(st: &Stat) -> Meta {
    let kind = match FileType::from_raw_mode(st.st_mode) {
        FileType::RegularFile => Kind::File,
        FileType::Directory => Kind::Dir,
        FileType::Symlink => Kind::Link,
        _ => Kind::Other,
    };
    Meta {
        kind,
        mode: (st.st_mode as u32) & 0o7777,
        uid: st.st_uid as u32,
        size: u64::try_from(st.st_size as i64).unwrap_or(0),
        mtime: (st.st_mtime as i64, st.st_mtime_nsec as u32),
        dev: st.st_dev as u64,
        ino: st.st_ino as u64,
    }
}

/// One name, not a path: a step never crosses more than one level.
fn one_name(name: &OsStr) -> io::Result<()> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes == b"." || bytes == b".." || bytes.contains(&b'/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a single name: {name:?}"),
        ));
    }
    Ok(())
}

const ONE_STEP: ResolveFlags = ResolveFlags::NO_SYMLINKS
    .union(ResolveFlags::NO_MAGICLINKS)
    .union(ResolveFlags::BENEATH);

/// The folder at `path` opened for reading, with no link followed in any part of the path.
pub fn open_dir_readable(path: &Path) -> io::Result<OwnedFd> {
    Ok(openat2(
        CWD,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
    )?)
}

/// Is the open folder `inner` the folder `outer` names, or somewhere below it? Decided by going up from `inner`
/// one parent at a time and comparing inodes, so no path text is trusted and a link in a path cannot mislead.
pub fn lies_within(inner: &OwnedFd, outer: &Meta) -> io::Result<bool> {
    let up_flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut here = meta_of(inner)?;
    let mut cur = openat(inner, ".", up_flags, Mode::empty())?;
    // A path cannot be deeper than its length allows; the bound only stops a loop that should not exist.
    for _ in 0..4096 {
        if (here.dev, here.ino) == (outer.dev, outer.ino) {
            return Ok(true);
        }
        let up = openat(&cur, "..", up_flags, Mode::empty())?;
        let above = meta_of(&up)?;
        if (above.dev, above.ino) == (here.dev, here.ino) {
            return Ok(false); // the top: it is its own parent
        }
        (cur, here) = (up, above);
    }
    Ok(false)
}

/// A handle that names the entry `name` of the folder `dir` and nothing more: nothing is opened, read or
/// started by it, whatever the entry is. A link is refused ([`is_link_refusal`]). What the handle names stays
/// the same inode whatever is done to the name afterwards, so the entry is judged ([`meta_of`]) and then opened
/// ([`open_pinned_dir`], [`open_pinned_file`]) through the handle, never through the name again.
pub fn pin_at(dir: impl AsFd, name: &OsStr) -> io::Result<OwnedFd> {
    one_name(name)?;
    Ok(openat2(
        dir,
        name,
        OFlags::PATH | OFlags::CLOEXEC,
        Mode::empty(),
        ONE_STEP,
    )?)
}

/// What the open handle `fd` names.
pub fn meta_of(fd: impl AsFd) -> io::Result<Meta> {
    Ok(meta(&fstat(fd)?))
}

/// What is at `name` in the folder `dir`, a link read as a link; `None` when nothing is there.
pub fn meta_at(dir: impl AsFd, name: &OsStr) -> io::Result<Option<Meta>> {
    one_name(name)?;
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(st) => Ok(Some(meta(&st))),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The pinned folder, opened for reading its names and as the base of further steps.
pub fn open_pinned_dir(pin: &OwnedFd) -> io::Result<OwnedFd> {
    Ok(openat(
        pin,
        ".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?)
}

/// The pinned plain file, opened for reading. The kernel offers no "open what this handle names" call that
/// takes a handle alone, so the handle's own entry under `/proc/self/fd` is opened: that entry is the inode
/// itself, not a path that could be swapped. Call it only for a handle [`meta_of`] calls a plain file.
pub fn open_pinned_file(pin: &OwnedFd) -> io::Result<std::fs::File> {
    let through = format!("/proc/self/fd/{}", pin.as_raw_fd());
    let fd = openat(
        CWD,
        through.as_str(),
        OFlags::RDONLY | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    Ok(std::fs::File::from(fd))
}

/// The names in the folder open at `dir`, without `.` and `..`, sorted by their bytes.
pub fn names_in(dir: &OwnedFd, at_most: u64) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            // The folder may be an agent's, with as many entries as it cared to make: stop before holding them.
            if names.len() as u64 >= at_most {
                return Err(io::Error::other(format!(
                    "this folder has more entries than the copy may still take ({at_most})"
                )));
            }
            names.push(OsString::from_vec(name.to_vec()));
        }
    }
    names.sort();
    Ok(names)
}

/// Up to `at_most` names in the folder open at `dir`, without `.` and `..`, in the order the kernel gives them.
/// For a caller that takes the entries away and asks again until none is left ([`crate::remove`]): it never
/// holds more names than it asked for, however many the folder has.
pub fn some_names_in(dir: &OwnedFd, at_most: usize) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            if names.len() >= at_most {
                break;
            }
            names.push(OsString::from_vec(name.to_vec()));
        }
    }
    Ok(names)
}

/// Is standard stream `n` (0, 1 or 2) of this process open on a folder? Asked of the descriptor itself, so the
/// answer does not hang on /proc being there. An error means it could not be asked, and the caller refuses.
pub fn stream_is_dir(n: u8) -> io::Result<bool> {
    let meta = match n {
        0 => meta_of(io::stdin()),
        1 => meta_of(io::stdout()),
        _ => meta_of(io::stderr()),
    }?;
    Ok(matches!(meta.kind, Kind::Dir))
}

/// Did a removal fail because the folder still holds something?
pub fn is_not_empty(e: &io::Error) -> bool {
    e.raw_os_error() == Some(Errno::NOTEMPTY.raw_os_error())
}

/// Did a call that wants a folder find something else under the name?
pub fn is_not_a_dir(e: &io::Error) -> bool {
    e.raw_os_error() == Some(Errno::NOTDIR.raw_os_error())
}

/// Does the open folder `dir` hold nothing? Reads no further than its first entry.
pub fn is_empty_dir(dir: &OwnedFd) -> io::Result<bool> {
    for entry in Dir::read_from(dir)? {
        let name = entry?.file_name().to_bytes().to_vec();
        if name != b"." && name != b".." {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A new file `name` in `dir`, opened for writing. Fails if anything is there already. The mode asked for is
/// cut by the process's umask, as for any file this user makes.
pub fn create_at(dir: impl AsFd, name: &OsStr, mode: u32) -> io::Result<std::fs::File> {
    one_name(name)?;
    let fd = openat2(
        dir,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(mode),
        ONE_STEP,
    )?;
    Ok(std::fs::File::from(fd))
}

/// Make the file `to` share the blocks of `from`, copy-on-write (`FICLONE`): its content becomes `from`'s whole, in
/// one step, without the bytes being read or written, and a later write to either is not seen in the other. Only
/// some file systems can (Btrfs, XFS, bcachefs, OCFS2), and only within one file system; the others say so with an
/// error and leave `to` as it was.
pub fn clone_file(to: &std::fs::File, from: &std::fs::File) -> io::Result<()> {
    Ok(rustix::fs::ioctl_ficlone(to, from)?)
}

/// Does this error from [`clone_file`] say that the file system (or the pair of them) cannot clone at all, rather
/// than that this one file could not be?
pub fn is_clone_unsupported(e: &io::Error) -> bool {
    [
        Errno::OPNOTSUPP,
        Errno::XDEV,
        Errno::INVAL,
        Errno::NOTTY,
        Errno::NOSYS,
    ]
    .iter()
    .any(|n| e.raw_os_error() == Some(n.raw_os_error()))
}

/// A new folder `name` in `dir` (the mode is cut by the umask).
pub fn mkdir_at(dir: impl AsFd, name: &OsStr, mode: u32) -> io::Result<()> {
    one_name(name)?;
    Ok(mkdirat(dir, name, Mode::from_raw_mode(mode))?)
}

/// Move `from` in `from_dir` to `to` in `to_dir`, replacing a file that is there (in one step: a reader sees
/// the old file or the new one, never half of either).
pub fn rename_at(
    from_dir: impl AsFd,
    from: &OsStr,
    to_dir: impl AsFd,
    to: &OsStr,
) -> io::Result<()> {
    one_name(from)?;
    one_name(to)?;
    Ok(renameat(from_dir, from, to_dir, to)?)
}

/// The same, but fails (`AlreadyExists`) if anything is at `to`.
pub fn rename_new_at(
    from_dir: impl AsFd,
    from: &OsStr,
    to_dir: impl AsFd,
    to: &OsStr,
) -> io::Result<()> {
    one_name(from)?;
    one_name(to)?;
    Ok(renameat_with(
        from_dir,
        from,
        to_dir,
        to,
        RenameFlags::NOREPLACE,
    )?)
}

/// Remove the file or link `name` from `dir` (never a folder).
pub fn unlink_at(dir: impl AsFd, name: &OsStr) -> io::Result<()> {
    one_name(name)?;
    Ok(unlinkat(dir, name, AtFlags::empty())?)
}

/// Remove the empty folder `name` from `dir`.
pub fn rmdir_at(dir: impl AsFd, name: &OsStr) -> io::Result<()> {
    one_name(name)?;
    Ok(unlinkat(dir, name, AtFlags::REMOVEDIR)?)
}

/// The text of the link `name` in `dir`.
pub fn readlink_at(dir: impl AsFd, name: &OsStr) -> io::Result<OsString> {
    one_name(name)?;
    let text = readlinkat(dir, name, Vec::new())?;
    Ok(OsString::from_vec(text.into_bytes()))
}

/// A new link `name` in `dir` with the text `target`.
pub fn symlink_at(target: &OsStr, dir: impl AsFd, name: &OsStr) -> io::Result<()> {
    one_name(name)?;
    Ok(symlinkat(target, dir, name)?)
}

/// Set the permission bits of the open file exactly (no umask).
pub fn set_mode(fd: impl AsFd, mode: u32) -> io::Result<()> {
    Ok(fchmod(fd, Mode::from_raw_mode(mode & 0o7777))?)
}

/// Set the permission bits of what the handle `pin` names (a handle from [`pin_at`]). Such a handle is not
/// taken by `fchmod` (open(2), `O_PATH`: with it "other file operations (e.g., read(2), write(2), fchmod(2) ...)
/// fail with the error EBADF"), so the handle's own entry under `/proc/self/fd` is named, as
/// [`open_pinned_file`] does: that entry is the inode itself, not a path that could be swapped.
pub fn set_mode_pinned(pin: &OwnedFd, mode: u32) -> io::Result<()> {
    let through = format!("/proc/self/fd/{}", pin.as_raw_fd());
    Ok(chmodat(
        CWD,
        through.as_str(),
        Mode::from_raw_mode(mode & 0o7777),
        AtFlags::empty(),
    )?)
}

/// Set the content-change time of the open file (and its access time to the same).
pub fn set_mtime(fd: impl AsFd, mtime: (i64, u32)) -> io::Result<()> {
    let at = Timespec {
        tv_sec: mtime.0,
        tv_nsec: mtime.1.into(),
    };
    Ok(futimens(
        fd,
        &Timestamps {
            last_access: at,
            last_modification: at,
        },
    )?)
}

/// Was this the kernel refusing to follow a link (`ELOOP`)?
pub fn is_link_refusal(e: &io::Error) -> bool {
    e.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error())
}

/// The real user id of this process.
pub fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// The real group id of this process.
pub fn gid() -> u32 {
    rustix::process::getgid().as_raw()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn a_folder_listing_stops_at_its_limit() {
        let base = std::env::temp_dir().join(format!("fence-sys-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("a folder");
        let dir =
            open_dir_readable(&std::fs::canonicalize(&base).expect("real path")).expect("opened");
        assert!(is_empty_dir(&dir).expect("asked"));
        for name in ["b", "a", "c"] {
            std::fs::write(base.join(name), "").expect("a file");
        }
        assert!(!is_empty_dir(&dir).expect("asked"));
        assert_eq!(names_in(&dir, 3).expect("three fit"), ["a", "b", "c"]);
        let over = names_in(&dir, 2).expect_err("one too many");
        assert!(
            over.to_string()
                .contains("more entries than the copy may still take (2)"),
            "{over}"
        );
        assert!(names_in(&dir, 0).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn some_names_are_never_more_than_asked_for() {
        let base = std::env::temp_dir().join(format!("fence-sys-some-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("a folder");
        let dir =
            open_dir_readable(&std::fs::canonicalize(&base).expect("real path")).expect("opened");
        assert!(some_names_in(&dir, 4).expect("listed").is_empty());
        for name in ["b", "a", "c"] {
            std::fs::write(base.join(name), "").expect("a file");
        }
        assert_eq!(some_names_in(&dir, 2).expect("listed").len(), 2);
        let mut all = some_names_in(&dir, 4).expect("listed");
        all.sort();
        assert_eq!(all, ["a", "b", "c"]);
        assert!(some_names_in(&dir, 0).expect("listed").is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_bits_of_a_pinned_folder_are_set_through_its_handle() {
        let base = std::env::temp_dir().join(format!("fence-sys-pinmode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("locked")).expect("folders");
        let base = std::fs::canonicalize(&base).expect("real path");
        let dir = open_dir_readable(&base).expect("opened");
        let pin = pin_at(&dir, OsStr::new("locked")).expect("pinned");
        set_mode_pinned(&pin, 0).expect("locked");
        assert_eq!(meta_of(&pin).expect("asked").mode, 0);
        assert!(
            open_pinned_dir(&pin).is_err(),
            "a folder with no bits cannot be opened for reading"
        );
        // The name now leads elsewhere; the handle still names the folder that was pinned.
        std::fs::rename(base.join("locked"), base.join("moved")).expect("moved");
        std::fs::create_dir(base.join("locked")).expect("another folder under the old name");
        set_mode_pinned(&pin, 0o700).expect("opened up");
        assert_eq!(
            meta_at(&dir, OsStr::new("moved"))
                .expect("asked")
                .expect("there")
                .mode,
            0o700
        );
        assert!(open_pinned_dir(&pin).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_data_pipe_holds_its_bytes_and_then_ends() {
        let fd = data_pipe(b"agent:x:1000:1000::/tmp/home:/bin/sh\n").expect("a pipe");
        let mut text = String::new();
        std::fs::File::from(fd)
            .read_to_string(&mut text)
            .expect("read to the end");
        assert_eq!(text, "agent:x:1000:1000::/tmp/home:/bin/sh\n");
    }

    #[test]
    fn a_folder_reached_through_a_link_is_not_opened() {
        let base = std::env::temp_dir().join(format!("fence-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real/inner")).expect("folders");
        let base = std::fs::canonicalize(&base).expect("the real path");
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).expect("a link");
        assert!(open_dir_no_links(&base.join("real/inner")).is_ok());
        let last = open_dir_no_links(&base.join("link")).expect_err("the last part is a link");
        assert!(is_link_refusal(&last), "got: {last}");
        let middle =
            open_dir_no_links(&base.join("link/inner")).expect_err("a middle part is a link");
        assert!(is_link_refusal(&middle), "got: {middle}");
        std::fs::write(base.join("file"), b"x").expect("a file");
        assert!(
            open_dir_no_links(&base.join("file")).is_err(),
            "a file is not a folder"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn appending_needs_a_file_that_is_there_and_is_not_a_link() {
        let base = std::env::temp_dir().join(format!("fence-sys-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("a folder");
        let base = std::fs::canonicalize(&base).expect("the real path");
        assert!(
            open_append_no_links(&base.join("missing")).is_err(),
            "it is not made"
        );
        std::fs::write(base.join("status"), b"first\n").expect("a file");
        let fd = open_append_no_links(&base.join("status")).expect("opens");
        std::fs::File::from(fd)
            .write_all(b"second\n")
            .expect("appends");
        assert_eq!(
            std::fs::read_to_string(base.join("status")).expect("reads"),
            "first\nsecond\n"
        );
        std::os::unix::fs::symlink(base.join("status"), base.join("link")).expect("a link");
        let err = open_append_no_links(&base.join("link")).expect_err("a link is refused");
        assert!(is_link_refusal(&err), "got: {err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_data_pipe_refuses_more_than_it_can_take_without_blocking() {
        let err = data_pipe(&vec![b'x'; DATA_PIPE_MAX + 1]).expect_err("too much");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    /// This machine's file system either clones a file or says that it cannot, as [`is_clone_unsupported`] reads
    /// it, so a hand-in here falls back to copying for the whole copy rather than asking for each file.
    #[test]
    fn a_file_system_clones_or_says_it_cannot() {
        let base = std::env::temp_dir().join(format!("fence-sys-clone-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("a folder");
        std::fs::write(base.join("from"), b"bytes").expect("a file");
        let from = std::fs::File::open(base.join("from")).expect("opens");
        let to = std::fs::File::create(base.join("to")).expect("made");
        match clone_file(&to, &from) {
            Ok(()) => assert_eq!(std::fs::read(base.join("to")).expect("reads"), b"bytes"),
            Err(e) => assert!(is_clone_unsupported(&e), "{e:?}"),
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
