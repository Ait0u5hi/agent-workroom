//! The keys of key accounts: for each account that reaches a provider or a gateway with an API key, one file in
//! `keys/` of the data folder. The data folder is outside every agent's sandbox, and no tool folder may meet it.
//!
//! - A key is in no other place: not in the settings file, not in the record, not in an answer of the API, not in a
//!   log, and not in the environment or the files of a fenced program. It leaves this file only as the value of one
//!   header that the proxy writes, outside the fence, into requests for the place the key is bound to
//!   ([`for_place`]).
//! - **Bound to one place and one header.** The file says the host, the port and the header the key was set for. A
//!   key is given out only for exactly those: an account whose address or header is changed afterwards has no key
//!   until the person sets it again, so a change of the settings file cannot send a key somewhere else.
//! - **Readable by its owner alone.** The folder is made with mode 0700 and each file with 0600. Before a key is
//!   read, the folder and the file are looked at: a link in place of either, another owner, or a mode that lets a
//!   group or others in, and the key is not used ([`for_place`] says why, without the key).
//! - What is told of a key ([`Held`]): that one is set, when, for which place and header, and its last four
//!   characters when it is long enough that they give nothing away ([`LAST_SHOWN_FROM`]).
//! - What this is not: a keyring. The file is plain text on this machine's disk, as a program's own sign-in file
//!   is; whoever can read this user's files can read it. The system's keyring is for later.

use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// The shortest and the longest key taken.
pub const MIN_LEN: usize = 8;
pub const MAX_LEN: usize = 512;
/// A key at least this long has its last four characters shown; of a shorter one nothing is.
pub const LAST_SHOWN_FROM: usize = 20;
/// The most a key file can hold.
const MAX_FILE: u64 = 4096;

/// The place and the header a key is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub host: String,
    pub port: u16,
    /// The header's name, in lower case.
    pub header: String,
}

impl Bound {
    /// The binding of a key account's server. None for a server that wants no key.
    pub fn of(server: &agent::server::ModelServer) -> Option<Bound> {
        server.key.as_ref().map(|key| Bound {
            host: server.host.clone(),
            port: server.port,
            header: key.header.clone(),
        })
    }

    pub fn words(&self) -> String {
        format!("{}:{}, header {}", self.host, self.port, self.header)
    }
}

/// What is told of a key that is kept. Never the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub bound: Bound,
    /// When it was set, in seconds since 1970.
    pub set_at: i64,
    /// Its last four characters, or empty for a short key.
    pub last4: String,
}

impl Held {
    pub fn to_json(&self) -> Value {
        json!({
            "set": true, "set_at": self.set_at, "last4": self.last4,
            "host": self.bound.host, "port": self.bound.port, "header": self.bound.header,
        })
    }
}

/// The folder of the keys.
pub fn dir(home: &Path) -> PathBuf {
    home.join("keys")
}

fn file(home: &Path, id: &str) -> Result<PathBuf, String> {
    // The id becomes a file's name: only an account's id is one.
    agent::accounts::id_ok(id).map(|()| dir(home).join(format!("{id}.json")))
}

/// Can this be a key? One word of printable ASCII: it is written as a header's value, where a space or a line end
/// would be read as something else.
pub fn acceptable(key: &str) -> Result<(), String> {
    if key.len() < MIN_LEN || key.len() > MAX_LEN {
        return Err(format!(
            "a key has {MIN_LEN} to {MAX_LEN} characters (got {})",
            key.len()
        ));
    }
    if !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(
            "a key is one word of letters, digits and signs, with no space and no line end".into(),
        );
    }
    Ok(())
}

/// The last four characters of a key that is long enough to show them.
pub fn last4(key: &str) -> String {
    if key.len() >= LAST_SHOWN_FROM {
        key[key.len() - 4..].to_string()
    } else {
        String::new()
    }
}

fn me() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Is this folder or file this user's alone? `what` names it in the refusal.
fn private(meta: &std::fs::Metadata, what: &str, at: &Path) -> Result<(), String> {
    if meta.uid() != me() {
        return Err(format!(
            "{what} {} belongs to another user, so the key in it is not used",
            at.display()
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(format!(
            "{what} {} can be reached by others (mode {:o}), so the key in it is not used: chmod {} it, or set \
             the key again",
            at.display(),
            meta.mode() & 0o777,
            if meta.is_dir() { "700" } else { "600" }
        ));
    }
    Ok(())
}

/// The folder as it must be to hold keys: a real folder, this user's alone.
fn check_dir(home: &Path) -> Result<PathBuf, String> {
    let dir = dir(home);
    let meta = std::fs::symlink_metadata(&dir)
        .map_err(|e| format!("cannot look at {}: {e}", dir.display()))?;
    if !meta.is_dir() {
        return Err(format!(
            "{} is not a folder, so no key in it is used",
            dir.display()
        ));
    }
    private(&meta, "the folder", &dir)?;
    Ok(dir)
}

/// Read an account's key file whole, checked. None when the account has no key.
fn read(home: &Path, id: &str) -> Result<Option<(Held, String)>, String> {
    let path = file(home, id)?;
    if std::fs::symlink_metadata(dir(home)).is_err() {
        return Ok(None);
    }
    check_dir(home)?;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(&path);
    let f = match opened {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "the key file {} cannot be opened: {e}",
                path.display()
            ))
        }
    };
    // Of the file that was opened, not of the name: nothing can be put in its place between the two.
    let meta = f
        .metadata()
        .map_err(|e| format!("cannot look at {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("the key file {} is not a file", path.display()));
    }
    private(&meta, "the key file", &path)?;
    let unreadable = || {
        format!(
            "the key file {} is not one Workroom wrote; set the key again",
            path.display()
        )
    };
    let mut text = String::new();
    f.take(MAX_FILE + 1)
        .read_to_string(&mut text)
        .map_err(|_| unreadable())?;
    if text.len() as u64 > MAX_FILE {
        return Err(unreadable());
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| unreadable())?;
    let (Some(key), Some(host), Some(port), Some(header), Some(set_at)) = (
        v["key"].as_str(),
        v["host"].as_str(),
        v["port"].as_u64().and_then(|p| u16::try_from(p).ok()),
        v["header"].as_str(),
        v["set_at"].as_i64(),
    ) else {
        return Err(unreadable());
    };
    if v["schema_version"] != 1 || acceptable(key).is_err() {
        return Err(unreadable());
    }
    let held = Held {
        bound: Bound {
            host: host.to_string(),
            port,
            header: header.to_string(),
        },
        set_at,
        last4: last4(key),
    };
    Ok(Some((held, key.to_string())))
}

/// What is told of an account's key: none, or when and for which place it was set. An error says why a key that
/// is there cannot be used.
pub fn status(home: &Path, id: &str) -> Result<Option<Held>, String> {
    Ok(read(home, id)?.map(|(held, _)| held))
}

/// The account's key, for the one place and header it is bound to. This is the only way a key leaves its file.
///
/// What it says when there is none never holds a key: the proxy shows it to the fenced program.
pub fn for_place(home: &Path, id: &str, want: &Bound) -> Result<String, String> {
    let Some((held, key)) = read(home, id)? else {
        return Err(format!(
            "the account {id} has no key: set it with `workroom config account {id} key`"
        ));
    };
    if held.bound != *want {
        return Err(format!(
            "the key of the account {id} was set for {}, and the account now names {}: set the key again",
            held.bound.words(),
            want.words()
        ));
    }
    Ok(key)
}

/// Write a file in the keys' folder in one step, for its owner alone.
fn write(home: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::engine::make_private_dir(home)?;
    let dir = dir(home);
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| !m.is_dir()) {
        return Err(format!(
            "{} is not a folder, so no key is kept in it",
            dir.display()
        ));
    }
    // A folder of ours that was opened up is closed again; one of another user's is refused below.
    crate::engine::make_private_dir(&dir)?;
    check_dir(home)?;
    let new = path.with_extension(format!("{}.new", std::process::id()));
    let _ = std::fs::remove_file(&new);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&new, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&new);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    Ok(())
}

/// Keep `key` as the account's key for `bound`, in place of any other. `now` is the time, in seconds since 1970.
pub fn set(home: &Path, id: &str, key: &str, bound: &Bound, now: i64) -> Result<Held, String> {
    acceptable(key)?;
    let path = file(home, id)?;
    let text = json!({
        "schema_version": 1, "key": key, "host": bound.host, "port": bound.port, "header": bound.header,
        "set_at": now,
    });
    write(home, &path, format!("{text:#}\n").as_bytes())?;
    Ok(Held {
        bound: bound.clone(),
        set_at: now,
        last4: last4(key),
    })
}

/// Take the account's key away. Says whether there was one. A file that could not be used as a key is removed
/// all the same: removing is how a person mends it.
pub fn remove(home: &Path, id: &str) -> Result<bool, String> {
    let path = file(home, id)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
    }
}

/// The key file as it is, to put back when a change could not be written to the record.
pub fn kept_bytes(home: &Path, id: &str) -> Option<Vec<u8>> {
    read(home, id).ok()??;
    std::fs::read(file(home, id).ok()?).ok()
}

/// Put back what [`kept_bytes`] gave, or take the key away when there was none.
pub fn put_back(home: &Path, id: &str, was: Option<&[u8]>) -> Result<(), String> {
    match was {
        Some(bytes) => write(home, &file(home, id)?, bytes),
        None => remove(home, id).map(|_| ()),
    }
}

/// More certificate authorities to trust when a key account's place is reached: a PEM file named by
/// `WORKROOM_EXTRA_ROOTS`. It only adds to the machine's own, for a gateway whose authority the machine does not
/// know and for the tests; it switches no check off, and `workroom doctor` says when it is set.
pub fn extra_roots() -> Option<PathBuf> {
    std::env::var_os(EXTRA_ROOTS)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub const EXTRA_ROOTS: &str = "WORKROOM_EXTRA_ROOTS";

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const KEY: &str = "made-up-key-0123456789-wxyz";

    fn home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("workroom-keys-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn bound() -> Bound {
        Bound {
            host: "api.anthropic.com".into(),
            port: 443,
            header: "x-api-key".into(),
        }
    }

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().mode() & 0o777
    }

    #[test]
    fn a_key_is_kept_for_its_owner_alone_and_told_by_its_last_four_characters() {
        let home = home("set");
        assert_eq!(status(&home, "work"), Ok(None));
        assert!(for_place(&home, "work", &bound())
            .unwrap_err()
            .contains("has no key"));
        let held = set(&home, "work", KEY, &bound(), 1_700_000_000).unwrap();
        assert_eq!((held.last4.as_str(), held.set_at), ("wxyz", 1_700_000_000));
        assert_eq!(mode(&dir(&home)), 0o700);
        assert_eq!(mode(&dir(&home).join("work.json")), 0o600);
        assert_eq!(status(&home, "work"), Ok(Some(held.clone())));
        assert_eq!(for_place(&home, "work", &bound()).as_deref(), Ok(KEY));
        // What is told of it holds the last four characters and no more.
        let told = held.to_json().to_string();
        assert!(told.contains("wxyz") && !told.contains("9-wxyz"), "{told}");
        // A second key replaces the first; another account's key is its own.
        let again = "another-made-up-key-000000-abcd";
        set(&home, "work", again, &bound(), 1_700_000_001).unwrap();
        assert_eq!(for_place(&home, "work", &bound()).as_deref(), Ok(again));
        assert_eq!(status(&home, "other"), Ok(None));
        assert_eq!(remove(&home, "work"), Ok(true));
        assert_eq!(remove(&home, "work"), Ok(false));
        assert_eq!(status(&home, "work"), Ok(None));
        assert_eq!(
            std::fs::read_dir(dir(&home)).unwrap().count(),
            0,
            "nothing of a key is left"
        );
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_key_is_given_out_only_for_the_place_and_header_it_was_set_for() {
        let home = home("bound");
        set(&home, "work", KEY, &bound(), 1).unwrap();
        for other in [
            Bound {
                host: "other.example".into(),
                ..bound()
            },
            Bound {
                port: 8443,
                ..bound()
            },
            Bound {
                header: "authorization".into(),
                ..bound()
            },
        ] {
            let said = for_place(&home, "work", &other).unwrap_err();
            assert!(
                said.contains("set the key again") && !said.contains(KEY),
                "{said}"
            );
        }
        assert_eq!(for_place(&home, "work", &bound()).as_deref(), Ok(KEY));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_key_file_or_folder_that_others_can_reach_is_not_used() {
        let home = home("modes");
        set(&home, "work", KEY, &bound(), 1).unwrap();
        let (folder, path) = (dir(&home), dir(&home).join("work.json"));
        let chmod =
            |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m));
        for wide in [0o640, 0o604, 0o660, 0o644, 0o601] {
            chmod(&path, wide).unwrap();
            let said = for_place(&home, "work", &bound()).unwrap_err();
            assert!(
                said.contains("can be reached by others") && !said.contains(KEY),
                "{wide:o}: {said}"
            );
            assert!(status(&home, "work").is_err(), "{wide:o}");
        }
        chmod(&path, 0o600).unwrap();
        for wide in [0o750, 0o705, 0o755] {
            chmod(&folder, wide).unwrap();
            let said = for_place(&home, "work", &bound()).unwrap_err();
            assert!(said.contains("the folder"), "{wide:o}: {said}");
        }
        chmod(&folder, 0o700).unwrap();
        assert_eq!(for_place(&home, "work", &bound()).as_deref(), Ok(KEY));
        // Setting a key closes a folder of this user's that was opened up.
        chmod(&folder, 0o755).unwrap();
        set(&home, "work", KEY, &bound(), 2).unwrap();
        assert_eq!((mode(&folder), mode(&path)), (0o700, 0o600));

        // A link in place of the file, or of the folder, is not followed.
        let elsewhere = home.join("elsewhere.json");
        std::fs::rename(&path, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(for_place(&home, "work", &bound())
            .unwrap_err()
            .contains("cannot be opened"));
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&elsewhere, &path).unwrap();
        let moved = home.join("keys-moved");
        std::fs::rename(&folder, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &folder).unwrap();
        assert!(for_place(&home, "work", &bound())
            .unwrap_err()
            .contains("is not a folder"));
        assert!(set(&home, "work", KEY, &bound(), 3)
            .unwrap_err()
            .contains("is not a folder"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_file_or_folder_of_another_user_is_refused() {
        // Only the rule is checked here: a test cannot make a file another user owns.
        let home = home("owner");
        set(&home, "work", KEY, &bound(), 1).unwrap();
        let meta = std::fs::metadata(dir(&home).join("work.json")).unwrap();
        assert_eq!(private(&meta, "the key file", Path::new("x")), Ok(()));
        // The root folder of the machine belongs to root: to anyone else it is another user's, and to root it is
        // open to others. Either way it is not private.
        let root = std::fs::metadata("/").unwrap();
        assert!(private(&root, "the folder", Path::new("/")).is_err());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_key_is_one_word_and_a_file_that_is_not_a_key_file_is_said() {
        let long = "k".repeat(MAX_LEN + 1);
        for bad in [
            "",
            "short",
            "two words in a key",
            "a-key-with-a\nline-end",
            "a-key-with-a\r\nInjected: header",
            "kéy-with-a-letter-beyond-ascii",
            long.as_str(),
        ] {
            assert!(acceptable(bad).is_err(), "{bad:?}");
        }
        assert_eq!(acceptable(KEY), Ok(()));
        // Of a short key nothing is shown.
        assert_eq!(last4("short-key-12345"), "");
        assert_eq!(last4(KEY), "wxyz");

        let home = home("damaged");
        assert!(set(&home, "work", "two words", &bound(), 1).is_err());
        assert!(
            set(&home, "../work", KEY, &bound(), 1).is_err(),
            "an id is no path"
        );
        set(&home, "work", KEY, &bound(), 1).unwrap();
        let path = dir(&home).join("work.json");
        for damaged in [
            "not json".to_string(),
            "{}".to_string(),
            format!("{{\"schema_version\":2,\"key\":\"{KEY}\",\"host\":\"h\",\"port\":1,\"header\":\"x\",\"set_at\":1}}"),
            "{\"schema_version\":1,\"key\":\"a b\",\"host\":\"h\",\"port\":1,\"header\":\"x\",\"set_at\":1}".to_string(),
            format!("{{\"schema_version\":1,\"key\":\"{KEY}\",\"host\":\"h\",\"port\":70000,\"header\":\"x\",\"set_at\":1}}"),
            "x".repeat(5000),
        ] {
            std::fs::write(&path, &damaged).unwrap();
            let said = for_place(&home, "work", &bound()).unwrap_err();
            assert!(said.contains("not one Workroom wrote") && !said.contains(KEY), "{said}");
        }
        // Removing mends it.
        assert_eq!(remove(&home, "work"), Ok(true));
        assert_eq!(status(&home, "work"), Ok(None));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_change_that_the_record_could_not_take_is_put_back() {
        let home = home("back");
        assert_eq!(kept_bytes(&home, "work"), None);
        set(&home, "work", KEY, &bound(), 1).unwrap();
        put_back(&home, "work", None).unwrap();
        assert_eq!(status(&home, "work"), Ok(None));
        set(&home, "work", KEY, &bound(), 1).unwrap();
        let was = kept_bytes(&home, "work");
        set(&home, "work", "a-newer-made-up-key-0000-1111", &bound(), 2).unwrap();
        put_back(&home, "work", was.as_deref()).unwrap();
        assert_eq!(for_place(&home, "work", &bound()).as_deref(), Ok(KEY));
        assert_eq!(mode(&dir(&home).join("work.json")), 0o600);
        std::fs::remove_dir_all(home).unwrap();
    }
}
