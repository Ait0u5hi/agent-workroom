//! `workroom config account ID key`: give a key account its key from a terminal, take it away, or ask about it.
//!
//!   workroom config account ID key            read the key from standard input and keep it
//!   workroom config account ID key remove     take it away
//!   workroom config account ID key status     say whether one is set, when, and its last four characters
//!
//! The key is read from standard input (typed without being shown, or piped in), never from the command line: a
//! command line is in the shell's history and in the list of processes. It goes to the key file (`keys.rs`) and
//! nowhere else; the record gets an entry that a key was set or removed, with what [`keys::Held`] tells.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{json, Value};

use crate::keys::{self, Bound};
use crate::settings::{self, Settings};

/// What the record's entries about a key are about.
pub const SUBJECT: &str = "settings";

/// Write that a key was set or removed to the record of the data folder, as the person.
fn append(home: &Path, action: &str, detail: Value) -> Result<(), String> {
    crate::paths::append_as_person(home, action, SUBJECT, detail)
}

/// The data folder, and the place and header the account's key is for. An account that is not a key account has
/// no key to set.
fn place_of(
    settings: &Settings,
    home: Option<String>,
    id: &str,
) -> Result<(PathBuf, Bound), String> {
    let data = settings::home_folder(home, settings).ok_or(crate::paths::NO_DATA_FOLDER)?;
    let user_home = crate::paths::user_home();
    let accounts = settings::accounts_of(settings, user_home.as_deref(), &data, &[])?;
    let account = accounts
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("there is no account {id:?} in the settings file"))?;
    let bound = account.server.as_ref().and_then(Bound::of).ok_or_else(|| {
        format!(
            "the account {id} is not a key account: it has no `api`, and no `base_url` with `key_header`, so there \
             is no place a key would be sent to"
        )
    })?;
    Ok((data, bound))
}

/// The detail of a record entry about a key: the account, the place, and what is told of the key. Never the key.
pub fn detail(id: &str, bound: &Bound, last4: &str, via: &str) -> Value {
    json!({
        "account": id, "host": bound.host, "port": bound.port, "header": bound.header, "last4": last4,
        "via": via,
    })
}

/// Keep `key` as the account's key and write that to the record with `record` (given the entry's detail). A key the
/// record could not take is not kept: the one from before is put back.
pub fn set_recorded(
    data: &Path,
    id: &str,
    key: &str,
    bound: &Bound,
    via: &str,
    record: impl FnOnce(Value) -> Result<(), String>,
) -> Result<keys::Held, String> {
    let was = keys::kept_bytes(data, id);
    let held = keys::set(data, id, key, bound, crate::engine::now())?;
    if let Err(e) = record(detail(id, bound, &held.last4, via)) {
        let back = keys::put_back(data, id, was.as_deref()).is_ok();
        return Err(format!(
            "the change could not be written to the record ({e}), so the key {}",
            if back {
                "was not kept"
            } else {
                "is kept but NOT in the record"
            }
        ));
    }
    Ok(held)
}

/// Remove the account's key and write that to the record with `record`, given the detail `detail` makes of the
/// key's last four characters. False: it had none, and nothing is written.
pub fn remove_recorded(
    data: &Path,
    id: &str,
    detail: impl FnOnce(&str) -> Value,
    record: impl FnOnce(Value) -> Result<(), String>,
) -> Result<bool, String> {
    let last4 = keys::status(data, id)
        .ok()
        .flatten()
        .map(|h| h.last4)
        .unwrap_or_default();
    if !keys::remove(data, id)? {
        return Ok(false);
    }
    record(detail(&last4)).map_err(|e| {
        format!("the key is removed, but that could not be written to the record: {e}")
    })?;
    Ok(true)
}

fn set(data: &Path, id: &str, bound: &Bound) -> Result<String, String> {
    let key = crate::password::read_secret(&format!(
        "Key for the account {id} ({}), not shown: ",
        bound.words()
    ))?;
    let key = key.trim();
    keys::acceptable(key)?;
    let held = set_recorded(data, id, key, bound, "terminal", |detail| {
        append(data, "account.key.set", detail)
    })?;
    Ok(format!(
        "key kept for the account {id}{}, in {} (readable by you alone). It is sent only to {}, by Workroom's \
         proxy; no agent's sandbox holds it. A running Workroom uses it from the next connection.",
        if held.last4.is_empty() {
            String::new()
        } else {
            format!(" (ends in {})", held.last4)
        },
        keys::dir(data).display(),
        bound.words()
    ))
}

fn remove(data: &Path, id: &str, bound: &Bound) -> Result<String, String> {
    let removed = remove_recorded(
        data,
        id,
        |last4| detail(id, bound, last4, "terminal"),
        |detail| append(data, "account.key.remove", detail),
    )?;
    if !removed {
        return Ok(format!("the account {id} had no key"));
    }
    Ok(format!(
        "key of the account {id} removed. A running Workroom sends it nowhere from the next connection on. To \
         end the key itself, revoke it where it was made."
    ))
}

fn status(data: &Path, id: &str, bound: &Bound) -> Result<String, String> {
    Ok(match keys::status(data, id)? {
        None => format!("the account {id} has no key ({})", bound.words()),
        Some(held) => format!(
            "the account {id} has a key{}, set at {} (seconds since 1970) for {}{}",
            if held.last4.is_empty() {
                String::new()
            } else {
                format!(" that ends in {}", held.last4)
            },
            held.set_at,
            held.bound.words(),
            if held.bound == *bound {
                String::new()
            } else {
                format!(
                    "; the account now names {}, so the key is not used until it is set again",
                    bound.words()
                )
            }
        ),
    })
}

/// `workroom config account ID WORDS`. None: the words are not a command.
pub fn main(settings: &Settings, id: &str, words: &[&str]) -> Option<ExitCode> {
    let (words, home) = match words {
        [rest @ .., "--home", dir] => (rest, Some(dir.to_string())),
        rest => (rest, None),
    };
    let run: fn(&Path, &str, &Bound) -> Result<String, String> = match words {
        ["key"] => set,
        ["key", "remove"] => remove,
        ["key", "status"] => status,
        _ => return None,
    };
    let done = place_of(settings, home, id).and_then(|(data, bound)| run(&data, id, &bound));
    Some(match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    })
}
