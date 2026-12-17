//! Writing files and making folders the way every part of Workroom does: a file is written whole, beside where it
//! goes, then moved into place, so a reader never sees half of it; a private file is private from the moment it
//! exists; a private folder is for this user alone, even one that was there already.

use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// How [`write_atomic`] writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct WriteOpts<'a> {
    /// Readable by its owner alone (mode 0600) from the moment the new file is made.
    pub private: bool,
    /// Written to the disk before it is moved into place.
    pub fsync: bool,
    /// The folder the new file is written in before it is moved; the file's own folder when `None`. It must be on
    /// the same file system.
    pub temp_in: Option<&'a Path>,
}

impl WriteOpts<'_> {
    /// Readable as the folder allows, not waited for.
    pub const PLAIN: WriteOpts<'static> = WriteOpts {
        private: false,
        fsync: false,
        temp_in: None,
    };
    /// For its owner alone, and on the disk before it is in place.
    pub const PRIVATE: WriteOpts<'static> = WriteOpts {
        private: true,
        fsync: true,
        temp_in: None,
    };
}

/// Write `bytes` to `path` whole: to a new file named with this process's id (made fresh, never one that was
/// there), then moved into place. The new file is removed when anything fails. The folder must exist.
pub fn write_atomic(path: &Path, bytes: &[u8], opts: WriteOpts) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = opts
        .temp_in
        .or_else(|| path.parent().filter(|d| !d.as_os_str().is_empty()))
        .unwrap_or(Path::new("."));
    let new = dir.join(format!(".{name}.{}.new", std::process::id()));
    // One left by an earlier process with this id is no use to anyone; a link put there is removed, not followed.
    let _ = std::fs::remove_file(&new);
    let written = create_new(&new, opts.private)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            if opts.fsync {
                f.sync_all()?;
            }
            Ok(())
        })
        .and_then(|_| std::fs::rename(&new, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// Make a file that was not there, for writing; for its owner alone from the start when `private`.
fn create_new(path: &Path, private: bool) -> std::io::Result<std::fs::File> {
    let mut open = OpenOptions::new();
    open.write(true).create_new(true);
    if private {
        open.mode(0o600);
    }
    open.open(path)
}

/// Make a folder, and those above it, for this user alone (0700). One that was there already is closed to others
/// too.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    std::fs::set_permissions(dir, Permissions::from_mode(0o700))
        .map_err(|e| format!("cannot set {} to this user alone: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wr-fsutil-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".new"))
            .collect()
    }

    #[test]
    fn a_private_file_is_made_private_and_replaces_the_old_one() {
        let dir = temp("private");
        let file = dir.join("secret.json");
        std::fs::write(&file, "old").unwrap();
        std::fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
        write_atomic(&file, b"new", WriteOpts::PRIVATE).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        assert!(leftovers(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_file_is_private_from_the_moment_it_is_made() {
        let dir = temp("made");
        let new = dir.join(".x.new");
        // One already there with the name is replaced by one made fresh: it does not keep its mode.
        std::fs::write(&new, "stale").unwrap();
        std::fs::set_permissions(&new, Permissions::from_mode(0o644)).unwrap();
        let _ = std::fs::remove_file(&new);
        let f = create_new(&new, true).unwrap();
        // Nothing has been written or set yet: the mode is the one it was made with.
        assert_eq!(f.metadata().unwrap().mode() & 0o777, 0o600);
        drop(f);
        // A file there already is not opened: what is written is never added to one made by someone else.
        assert!(create_new(&new, true).is_err());
        // When the move fails, the new file is removed.
        let gone = dir.join("no-such-folder").join("x");
        let opts = WriteOpts {
            temp_in: Some(&dir),
            ..WriteOpts::PRIVATE
        };
        std::fs::remove_file(&new).unwrap();
        assert!(write_atomic(&gone, b"secret", opts).is_err());
        assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_file_can_be_written_in_another_folder() {
        let dir = temp("plain");
        let aside = temp("plain-aside");
        let file = dir.join("only.json");
        let opts = WriteOpts {
            temp_in: Some(&aside),
            ..WriteOpts::PLAIN
        };
        write_atomic(&file, b"{}", opts).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        // Nothing but the file itself ever was in its folder.
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("only.json")]);
        assert!(leftovers(&aside).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&aside);
    }

    #[test]
    fn a_private_folder_is_closed_again() {
        let dir = temp("dir");
        let inner = dir.join("a").join("b");
        private_dir(&inner).unwrap();
        assert_eq!(std::fs::metadata(&inner).unwrap().mode() & 0o777, 0o700);
        std::fs::set_permissions(&inner, Permissions::from_mode(0o755)).unwrap();
        private_dir(&inner).unwrap();
        assert_eq!(std::fs::metadata(&inner).unwrap().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
