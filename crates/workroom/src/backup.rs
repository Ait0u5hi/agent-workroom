//! Daily backups of what Workroom could not make again: its database, the record and the settings folder (the
//! settings file, organizations, workflows, named agents and prompts). Not the projects, which are the person's own
//! repositories and hold every task's branch, nor what a task works in (worktrees, sandbox copies, check copies),
//! which Workroom makes again. Nor the keys (`keys/`, and the hooks' in `hooks/`): each is promised to be in one file
//! and no other place (`keys.rs`, `hooks.rs`), so after going back to a backup they are set again.
//!
//! A backup is a folder `backups/YYYYMMDD-HHMMSS` (UTC) in the data folder, readable by its owner only. The record is
//! copied while the record's lock keeps every append out, and where its anchor copy stood is read then; the database
//! is copied after, without the lock, with SQLite's `VACUUM INTO` (a consistent copy of a database in use), and the
//! anchor rows of entries appended meanwhile are taken out of the copy. So the two agree: the backup folder is a data
//! folder of its own, and `workroom record verify --home` that folder checks it. It is written as `.partial-NAME` and renamed when whole, so
//! a backup that is there is whole. The newest `backup.keep` are kept (7 by default; 0 makes none). What is left out
//! (a link, a file too large, a settings entry that cannot be read) is said in what `make` gives, for the record.
//!
//! What it does not do: keep a copy anywhere else. A backup on the same disk guards against a mistake, a bad upgrade
//! or a damaged file, not against losing the disk; copy the backups folder elsewhere for that, or make it a link to
//! another disk.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::fsutil::private_dir;

/// The folder of the data folder the backups are in.
pub const FOLDER: &str = "backups";
/// How often one is made.
pub const EVERY_SECS: i64 = 24 * 3600;
/// After a backup that failed, how long before the next try.
pub const AGAIN_SECS: i64 = 3600;
/// A file of the settings folder larger than this is left out: that folder holds words, and something this large
/// was put there for another reason.
const MOST_FILE: u64 = 16 << 20;
const NAME: &str = "%Y%m%d-%H%M%S";

/// A backup made.
pub struct Made {
    pub name: String,
    pub bytes: u64,
    /// The older backups removed to keep `keep`.
    pub removed: Vec<String>,
    /// What was left out of it, and why (a link, a file too large, an entry of the settings folder that could not be
    /// copied).
    pub left_out: Vec<String>,
}

/// The name of a backup made at `ts`.
pub fn name_of(ts: i64) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| t.strftime(NAME).to_string())
        .unwrap_or_default()
}

/// When a backup of this name was made; none for a name that is not one.
pub fn time_of(name: &str) -> Option<i64> {
    if name.len() != 15 {
        return None;
    }
    jiff::civil::DateTime::strptime(NAME, name)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp().as_second())
}

/// The backups there are, oldest first.
pub fn list(home: &Path) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = fs::read_dir(home.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            time_of(&name).map(|t| (t, name))
        })
        .collect();
    out.sort();
    out
}

/// When the newest backup made at `now` or before was made. One dated later was made while the clock was wrong (ahead
/// then, or behind now): counted, it would stop backups until that time and show as recent with an age below zero.
pub fn newest_by(home: &Path, now: i64) -> Option<i64> {
    list(home)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| *t <= now)
        .max()
}

/// How a folder is copied into a backup: its folders and plain files, readable by their owner only; no link is
/// followed or copied, nothing under any of `skip` is copied, and a file larger than `most` is left out. What is left
/// out is said in `left_out`, by its path from `base` after `label`. With `go_on`, an entry that cannot be read or
/// copied is left out and said too (the settings folder: one bad entry does not cost the whole backup); without it,
/// it fails the copy (the record).
struct Copier {
    label: &'static str,
    base: PathBuf,
    skip: Vec<PathBuf>,
    most: u64,
    go_on: bool,
    left_out: Vec<String>,
}

/// At most this many entries left out are named, so that one folder of many does not make the entry large.
const MOST_NAMED: usize = 20;

impl Copier {
    fn new(label: &'static str, base: &Path, skip: Vec<PathBuf>, most: u64, go_on: bool) -> Copier {
        Copier {
            label,
            base: base.to_path_buf(),
            skip,
            most,
            go_on,
            left_out: Vec::new(),
        }
    }

    fn leave_out(&mut self, path: &Path, why: &str) {
        if self.left_out.len() < MOST_NAMED {
            let rel = path.strip_prefix(&self.base).unwrap_or(path);
            let named = format!("{}/{}: {why}", self.label, rel.display());
            self.left_out.push(crate::engine::clip(&named, 300));
        } else if self.left_out.len() == MOST_NAMED {
            self.left_out.push("and more".into());
        }
    }

    /// An error of one entry: left out and said with `go_on`, else the copy's error.
    fn failed(&mut self, path: &Path, e: String) -> Result<u64, String> {
        if self.go_on {
            self.leave_out(path, &e);
            Ok(0)
        } else {
            Err(e)
        }
    }

    /// Copy the folder `from` to `to`. Gives the bytes copied.
    fn tree(&mut self, from: &Path, to: &Path) -> Result<u64, String> {
        if let Err(e) = private_dir(to) {
            return self.failed(from, e);
        }
        let entries = match fs::read_dir(from) {
            Ok(entries) => entries,
            Err(e) => return self.failed(from, format!("could not be read: {e}")),
        };
        let mut bytes = 0;
        for e in entries {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    bytes += self.failed(from, format!("could not be read: {e}"))?;
                    continue;
                }
            };
            let path = e.path();
            if self.skip.iter().any(|s| path.starts_with(s)) {
                continue;
            }
            bytes += self.entry(&path, &to.join(e.file_name()))?;
        }
        Ok(bytes)
    }

    /// Copy one folder or plain file to `target`; anything else, or a file larger than `most`, is left out and said.
    fn entry(&mut self, path: &Path, target: &Path) -> Result<u64, String> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return self.failed(path, format!("could not be read: {e}")),
        };
        if meta.is_dir() {
            return self.tree(path, target);
        }
        if meta.is_symlink() {
            self.leave_out(path, "a link, which is not followed");
            return Ok(0);
        }
        if !meta.is_file() {
            self.leave_out(path, "not a file or a folder");
            return Ok(0);
        }
        if meta.len() > self.most {
            self.leave_out(path, &format!("larger than {} MiB", self.most >> 20));
            return Ok(0);
        }
        let copied = fs::copy(path, target)
            .map_err(|e| format!("could not be copied: {e}"))
            .and_then(|_| {
                fs::set_permissions(target, fs::Permissions::from_mode(0o600))
                    .map_err(|e| format!("could not be made private: {e}"))
            });
        match copied {
            Ok(()) => Ok(meta.len()),
            Err(e) => self.failed(path, e),
        }
    }
}

/// Refuse to copy the database `db` into `dir` when the disk has not room for it: a copy that fills the disk stops
/// Workroom's own writes (the database's and the record's) as well as the backup's.
fn room_for_copy(db: &Path, dir: &Path) -> Result<(), String> {
    let size = |p: PathBuf| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let mut wal = db.as_os_str().to_os_string();
    wal.push("-wal");
    let needed = size(db.to_path_buf()) + size(PathBuf::from(wal));
    room_for(needed, crate::doctor::free_bytes(dir))
}

/// Whether `needed` bytes and a margin (a tenth, and 64 MiB at least) fit in `free`; an unknown free space does not
/// stop the copy.
fn room_for(needed: u64, free: Option<u64>) -> Result<(), String> {
    let want = needed.saturating_add((needed / 10).max(64 << 20));
    match free {
        Some(free) if free < want => Err(format!(
            "there is not room on the disk for a copy of the database: {} MiB needed, {} MiB free",
            want >> 20,
            free >> 20
        )),
        _ => Ok(()),
    }
}

/// The anchor copy's last entry number, and the entry being written (number, hash, line) if any.
type Anchored = (i64, Option<(i64, String, String)>);

/// Where the anchor copy stands now; none when the database has no anchor copy.
fn anchored_now(conn: &rusqlite::Connection) -> Result<Option<Anchored>, String> {
    use rusqlite::OptionalExtension;
    let err = |e: rusqlite::Error| format!("the database could not be read: {e}");
    let has: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('ledger_index', 'ledger_intent')",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    if has < 2 {
        return Ok(None);
    }
    let upto: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) FROM ledger_index", [], |r| {
            r.get(0)
        })
        .map_err(err)?;
    let intent = conn
        .query_row(
            "SELECT seq, hash, line FROM ledger_intent WHERE one = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(err)?;
    Ok(Some((upto, intent)))
}

/// What the settings folder holds beside its settings file: the default organization's `org.md`, the other
/// organizations, named agents, workflows and prompts. When the settings folder is the data folder itself, only these
/// and the settings file are copied.
const SETTINGS_ENTRIES: &[&str] = &["org.md", "orgs", "agents", "workflows", "prompts"];

/// Copy the settings folder of the settings file `file` into `to`, without the data folder `home` (a real path). Both
/// are compared by their real paths, so a settings folder named another way (a relative `WORKROOM_CONFIG`, a link,
/// `..`) is still known as holding the data folder or being in it. An entry that cannot be copied is left out and
/// said in `left_out`, with what else was left out.
fn copy_settings(
    file: &Path,
    home: &Path,
    to: &Path,
    left_out: &mut Vec<String>,
) -> Result<u64, String> {
    let dir = match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let Ok(dir) = fs::canonicalize(dir) else {
        return Ok(0);
    };
    if !dir.is_dir() {
        return Ok(0);
    }
    let bytes = if dir == home {
        let mut c = Copier::new("settings", &dir, Vec::new(), MOST_FILE, true);
        private_dir(to)?;
        let mut bytes = 0;
        let names = file
            .file_name()
            .into_iter()
            .chain(SETTINGS_ENTRIES.iter().map(std::ffi::OsStr::new));
        for name in names {
            bytes += c.entry(&dir.join(name), &to.join(name))?;
        }
        left_out.append(&mut c.left_out);
        bytes
    } else {
        // A folder in the data folder holds none of the data folder's own, unless it is one of them; one that holds
        // the data folder leaves it out.
        let skip = if dir.starts_with(home) {
            vec![home.join(FOLDER), home.join("keys"), home.join("hooks")]
        } else {
            vec![home.to_path_buf()]
        };
        let mut c = Copier::new("settings", &dir, skip, MOST_FILE, true);
        let bytes = c.tree(&dir, to)?;
        left_out.append(&mut c.left_out);
        bytes
    };
    Ok(bytes)
}

const README: &str = "A backup of Workroom's own data, made by Workroom.\n\n\
This folder is a data folder of its own: `workroom record verify --home THIS-FOLDER` checks its record against its\n\
database. To go back to it, stop Workroom, move the data folder's workroom.db (and any workroom.db-wal and\n\
workroom.db-shm beside it) and record aside, copy those of this folder in their place, copy settings/ over the\n\
settings folder (~/.config/workroom), and start Workroom again. Keys are not in a backup (each is kept in one file\n\
only): if they were lost too, set the accounts' keys and the webhooks' keys again.\n";

/// Make a backup of the data folder `home`, with the folder of the settings file `settings` when there is one, and
/// keep the newest `keep`.
pub fn make(home: &Path, settings: Option<&Path>, keep: usize, now: i64) -> Result<Made, String> {
    make_with(home, settings, keep, now, &mut || {})
}

/// `make`, calling `between` once the record is copied (for a test of what is held meanwhile).
fn make_with(
    home: &Path,
    settings: Option<&Path>,
    keep: usize,
    now: i64,
    between: &mut dyn FnMut(),
) -> Result<Made, String> {
    let home = &fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let root = home.join(FOLDER);
    private_dir(&root)?;
    let name = name_of(now);
    if name.is_empty() {
        return Err(format!("no name for a backup at {now}"));
    }
    // A backup is made one at a time: any half-made one is left from a stop in the middle of one, whatever its name.
    for e in fs::read_dir(&root).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(".partial-") {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let partial = root.join(format!(".partial-{name}"));
    private_dir(&partial)?;
    let mut left_out = Vec::new();
    let made = (|| -> Result<u64, String> {
        let record = home.join("record");
        let db = crate::paths::db_file(home);
        let into = crate::paths::db_file(&partial);
        let conn = rusqlite::Connection::open_with_flags(
            &db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("the database could not be opened: {e}"))?;
        conn.busy_timeout(std::time::Duration::from_secs(30))
            .map_err(|e| e.to_string())?;
        // Under the record's lock, so that no append is half done: the record's bytes, and where its anchor copy
        // stands (its last entry and the entry being written, if a stop left one). The lock is held for a file copy
        // and two reads that never wait for a writer (WAL), not for the database's copy, so appends are not held up.
        let (mut bytes, anchored) = {
            let _held = ledger::record::read_lock(&crate::paths::record_file(home));
            let anchored = anchored_now(&conn)?;
            let mut bytes = 0;
            if record.is_dir() {
                let mut c = Copier::new("record", &record, vec![root.clone()], u64::MAX, false);
                bytes += c.tree(&record, &partial.join("record"))?;
                left_out.append(&mut c.left_out);
            }
            (bytes, anchored)
        };
        between();
        room_for_copy(&db, &root)?;
        conn.execute("VACUUM INTO ?1", [into.to_string_lossy()])
            .map_err(|e| format!("the database could not be copied: {e}"))?;
        drop(conn);
        // The copy is of a later moment than the record's. Its anchor rows up to the record's last are the same as
        // they were then: rows are only ever added, each for the next number, never changed or taken away. Rows past
        // it are of entries appended since, which the copied record does not hold, so they go; and the entry being
        // written is put back as it was.
        if let Some((upto, intent)) = anchored {
            let c = rusqlite::Connection::open(&into)
                .map_err(|e| format!("the database's copy could not be opened: {e}"))?;
            c.execute("DELETE FROM ledger_index WHERE seq > ?1", [upto])
                .and_then(|_| c.execute("DELETE FROM ledger_intent", []))
                .and_then(|_| match &intent {
                    Some((seq, hash, line)) => c.execute(
                        "INSERT INTO ledger_intent (one, seq, hash, line) VALUES (1, ?1, ?2, ?3)",
                        (seq, hash, line),
                    ),
                    None => Ok(0),
                })
                .map_err(|e| {
                    format!("the database's copy could not be made to match the record: {e}")
                })?;
        }
        fs::set_permissions(&into, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        bytes += fs::metadata(&into).map(|m| m.len()).unwrap_or(0);
        if let Some(s) = settings {
            bytes += copy_settings(s, home, &partial.join("settings"), &mut left_out)?;
        }
        fs::write(partial.join("README.txt"), README).map_err(|e| e.to_string())?;
        Ok(bytes)
    })();
    let bytes = match made {
        Ok(b) => b,
        Err(e) => {
            let _ = fs::remove_dir_all(&partial);
            return Err(e);
        }
    };
    let done = root.join(&name);
    let _ = fs::remove_dir_all(&done);
    fs::rename(&partial, &done)
        .map_err(|e| format!("the backup could not be put in place: {e}"))?;
    // The one just made is kept whatever its name says: with the clock behind, it is named before older ones.
    let mut removed = Vec::new();
    let others: Vec<_> = list(home).into_iter().filter(|(_, n)| *n != name).collect();
    for (_, old) in others
        .iter()
        .take(others.len().saturating_sub(keep.max(1) - 1))
    {
        if fs::remove_dir_all(root.join(old)).is_ok() {
            removed.push(old.clone());
        }
    }
    Ok(Made {
        name,
        bytes,
        removed,
        left_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder with a database, a record, keys, a webhook's key and an earlier backup, under `base/home`.
    fn data_folder(base: &Path) -> std::path::PathBuf {
        let home = base.join("home");
        fs::create_dir_all(home.join("record")).unwrap();
        fs::write(home.join("record/ledger.ndjson"), "").unwrap();
        rusqlite::Connection::open(crate::paths::db_file(&home))
            .unwrap()
            .execute_batch("CREATE TABLE t (x INTEGER)")
            .unwrap();
        for (f, text) in [
            ("keys/a.key", "secret"),
            ("hooks/h.secret", "secret"),
            ("backups/20200101-000000/workroom.db", "old"),
        ] {
            fs::create_dir_all(home.join(f).parent().unwrap()).unwrap();
            fs::write(home.join(f), text).unwrap();
        }
        fs::canonicalize(home).unwrap()
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                if e.file_type().unwrap().is_dir() {
                    todo.push(e.path());
                } else {
                    let rel = e
                        .path()
                        .strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    out.push(rel);
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn appends_go_on_while_the_database_is_copied_and_the_backup_still_agrees() {
        let t = testdir::TestDir::new("wr-backup", "lock-order");
        let home = data_folder(t.path());
        let file = crate::paths::record_file(&home);
        let mut s = store::Store::open(&crate::paths::db_file(&home)).unwrap();
        let r = ledger::Record::new(&file);
        let entry = |action| ledger::NewEntry {
            org: "local",
            actor: "test",
            action,
            subject: "s",
            detail: ledger::json::Map::new(),
        };
        for a in ["one", "two"] {
            r.append(entry(a), &mut s).unwrap();
        }
        let mut free = false;
        let made = make_with(
            &home,
            None,
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
            &mut || {
                // The record is copied: an append is not kept waiting for the database's copy.
                let lock = fs::File::open(home.join("record/ledger.ndjson.lock")).unwrap();
                free =
                    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
                        .is_ok();
                drop(lock);
                if free {
                    r.append(entry("three"), &mut s).unwrap();
                }
            },
        )
        .unwrap();
        assert!(
            free,
            "the record's lock was held after the record was copied"
        );
        // The backup's anchor copy holds the entries its record holds, and not the one appended after.
        let b = home.join(FOLDER).join(&made.name);
        let anchors = store::Store::open_read_only(&crate::paths::db_file(&b))
            .unwrap()
            .anchors()
            .unwrap();
        let report =
            ledger::report::verify(&crate::paths::record_file(&b), Some(&anchors)).unwrap();
        assert!(report.ok, "{:?}", report.problems);
        assert_eq!(anchors.len(), 2);
    }

    #[test]
    fn the_backup_just_made_is_never_the_one_removed() {
        // A backup made while the clock was ahead is named later than the one made now; keeping the newest by name
        // removed the one just made.
        let t = testdir::TestDir::new("wr-backup", "keep-the-new-one");
        let home = data_folder(t.path());
        fs::create_dir_all(home.join(FOLDER).join("20991231-000000")).unwrap();
        let made = make(&home, None, 1, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        assert!(home.join(FOLDER).join(&made.name).is_dir());
        assert_eq!(
            list(&home).into_iter().map(|(_, n)| n).collect::<Vec<_>>(),
            std::slice::from_ref(&made.name)
        );
        assert_eq!(made.removed, ["20200101-000000", "20991231-000000"]);
    }

    #[test]
    fn a_settings_entry_that_cannot_be_copied_is_left_out_and_the_backup_is_made() {
        // A folder nested so deep that its path in the backup is longer than a path can be: that one entry cannot be
        // copied (as an unreadable one cannot), and the rest of the backup is still made.
        let t = testdir::TestDir::new("wr-backup", "settings-cannot-copy");
        let home = data_folder(t.path());
        let settings = t.path().join("settings");
        let mut deep = settings.join("deep");
        while deep.as_os_str().len() < 4000 {
            deep = deep.join("d".repeat(100));
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(settings.join("config.toml"), "# mine\n").unwrap();
        let made = make(
            &home,
            Some(&settings.join("config.toml")),
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
        )
        .unwrap();
        let folder = home.join(FOLDER).join(&made.name);
        assert_eq!(
            fs::read_to_string(folder.join("settings/config.toml")).unwrap(),
            "# mine\n"
        );
        assert!(
            made.left_out.len() == 1 && made.left_out[0].starts_with("settings/deep"),
            "{:?}",
            made.left_out
        );
    }

    #[test]
    fn what_is_left_out_of_a_backup_is_said() {
        let t = testdir::TestDir::new("wr-backup", "left-out");
        let home = data_folder(t.path());
        let settings = t.path().join("settings");
        fs::create_dir_all(&settings).unwrap();
        fs::write(t.path().join("mine.toml"), "# mine\n").unwrap();
        std::os::unix::fs::symlink(t.path().join("mine.toml"), settings.join("config.toml"))
            .unwrap();
        fs::File::create(settings.join("big.bin"))
            .unwrap()
            .set_len(MOST_FILE + 1)
            .unwrap();
        let made = make(
            &home,
            Some(&settings.join("config.toml")),
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
        )
        .unwrap();
        let mut said = made.left_out.clone();
        said.sort();
        assert_eq!(
            said,
            [
                "settings/big.bin: larger than 16 MiB",
                "settings/config.toml: a link, which is not followed"
            ]
        );
    }

    #[test]
    fn a_database_copy_that_would_fill_the_disk_is_refused() {
        assert!(room_for(1 << 30, Some(2 << 30)).is_ok());
        assert!(room_for(1 << 30, None).is_ok());
        let e = room_for(1 << 30, Some((1 << 30) + (1 << 20))).unwrap_err();
        assert!(e.contains("not room on the disk"), "{e}");
        assert!(room_for(0, Some(1 << 20)).is_err());
    }

    #[test]
    fn a_backup_left_half_made_is_removed_by_the_next() {
        let t = testdir::TestDir::new("wr-backup", "stale-partial");
        let home = data_folder(t.path());
        let stale = home.join(FOLDER).join(".partial-20261201-000000");
        fs::create_dir_all(&stale).unwrap();
        make(&home, None, 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        assert!(!stale.exists());
    }

    #[test]
    fn a_settings_folder_named_another_way_still_leaves_the_data_folder_out() {
        // The settings folder holds the data folder, and is named by a path that is not its real one (a relative
        // `WORKROOM_CONFIG`, a link, `..`): the data folder's keys and earlier backups are still left out.
        let t = testdir::TestDir::new("wr-backup", "settings-other-name");
        let home = data_folder(t.path());
        fs::write(t.path().join("config.toml"), "# mine\n").unwrap();
        fs::create_dir_all(t.path().join("sub")).unwrap();
        let settings = t.path().join("sub").join("..").join("config.toml");
        let made = make(
            &home,
            Some(&settings),
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
        )
        .unwrap();
        let got = files_in(&home.join(FOLDER).join(&made.name).join("settings"));
        assert_eq!(got, ["config.toml"]);
    }

    #[test]
    fn a_settings_file_in_the_data_folder_is_backed_up() {
        let t = testdir::TestDir::new("wr-backup", "settings-in-data");
        let home = data_folder(t.path());
        fs::write(home.join("config.toml"), "# mine\n").unwrap();
        fs::create_dir_all(home.join("prompts")).unwrap();
        fs::write(home.join("prompts/build.md"), "build it").unwrap();
        let file = home.join("config.toml");
        let made = make(&home, Some(&file), 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        let got = files_in(&home.join(FOLDER).join(&made.name).join("settings"));
        assert_eq!(got, ["config.toml", "prompts/build.md"]);
    }

    #[test]
    fn a_backups_name_is_its_time() {
        let t = crate::cron::utc(2026, 12, 17, 9, 5);
        assert_eq!(name_of(t), "20261217-090500");
        assert_eq!(time_of("20261217-090500"), Some(t));
        assert_eq!(time_of(".partial-20261217-090500"), None);
        assert_eq!(time_of("notes"), None);
    }
}
