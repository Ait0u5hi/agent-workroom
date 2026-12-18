//! The page's password. Without one the page answers only its own user on this machine; with one it may also answer
//! a browser elsewhere, once that browser has signed in.
//!
//! It is chosen either here, or in the browser: a start on another address with no password set prints a one-time
//! setup link, and the browser that opens it chooses the password (`api::Gate`).
//!
//! The password is kept as an Argon2id hash in `page-password`, beside the settings file and with the same reach: it
//! is outside every agent's sandbox. The file holds nothing else and only its owner may read it.
//!
//!   workroom password set | clear | status

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use argon2::password_hash::{PasswordHasher, PasswordVerifier}; // leak-gate: allow argon2 trait import
use argon2::Argon2;
use sha2::{Digest, Sha256};

use crate::settings::{self, Settings};

/// The shortest password taken. The page may face a network, where a short one is guessed.
pub const MIN_LEN: usize = 12;

/// Where the password is kept for these settings: beside the settings file.
pub fn file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-password"))
}

/// Where the page's sign-ins are kept for these settings: `page-sessions`, beside the password and with its reach,
/// so that a restart (an update, a deploy) does not sign every browser out (`api::Gate`). Each line is one session:
/// the SHA-256 of its token (never the token, so the file cannot be used to sign in), when it ends, and the
/// fingerprint of the password hash it was made under. Only its owner may read it. Setting or clearing the password
/// removes it.
pub fn sessions_file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-sessions"))
}

/// End every kept sign-in. They would not hold under a new password anyway; this leaves nothing of them behind.
fn forget_sessions(settings_file: Option<&Path>) {
    if let Some(f) = sessions_file_for(settings_file) {
        let _ = std::fs::remove_file(f);
    }
}

/// The stored hash, as read now. None when there is no password (no file, or an empty one).
pub fn stored(settings_file: Option<&Path>) -> Option<String> {
    let text = std::fs::read_to_string(file_for(settings_file)?).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Is a password set for these settings?
pub fn is_set(settings_file: Option<&Path>) -> bool {
    stored(settings_file).is_some()
}

/// A short fingerprint of a stored hash. A session remembers the one it was made under, so a changed or cleared
/// password ends every session at once.
pub fn fingerprint(hash: &str) -> [u8; 32] {
    Sha256::digest(hash.as_bytes()).into()
}

/// Bytes from the kernel's random source.
pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut buf = [0u8; N];
    let mut filled = 0;
    while filled < N {
        let n = rustix::rand::getrandom(&mut buf[filled..], rustix::rand::GetRandomFlags::empty())
            .map_err(|e| format!("no random bytes from the kernel: {e}"))?;
        filled += n;
    }
    Ok(buf)
}

/// `N` random bytes from the kernel in hexadecimal: a mark or a name no one can guess ahead.
pub fn random_hex<const N: usize>() -> Result<String, String> {
    random::<N>().map(|bytes| ledger::hex::hex(&bytes))
}

/// Hash a password for keeping: Argon2id with its recommended settings and a fresh salt.
pub fn hash(password: &str) -> Result<String, String> {
    let salt = random::<16>()?;
    Argon2::default()
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("cannot hash the password: {e}"))
}

/// Does this password match the stored hash? A hash that cannot be read matches nothing.
pub fn verify(password: &str, stored: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), stored)
        .is_ok()
}

/// Is this password long enough, and one line?
pub fn acceptable(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_LEN {
        return Err(format!(
            "a page password needs at least {MIN_LEN} characters"
        ));
    }
    if password.chars().any(char::is_control) {
        return Err("a page password is one line of printable characters".into());
    }
    Ok(())
}

/// Check, hash and keep a new password for these settings, in place of any other. Returns the stored hash.
pub fn choose(settings_file: Option<&Path>, password: &str) -> Result<String, String> {
    acceptable(password)?;
    let path =
        file_for(settings_file).ok_or("no place for the password: set HOME or WORKROOM_CONFIG")?;
    let hashed = hash(password)?;
    save(&path, &hashed)?;
    Ok(hashed)
}

/// Write the hash in one step, readable by its owner alone.
fn save(path: &Path, hash: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    }
    crate::fsutil::write_atomic(
        path,
        format!("{hash}\n").as_bytes(),
        crate::fsutil::WriteOpts::PRIVATE,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Read one line from the terminal without showing it, or from standard input when that is not a terminal.
pub(crate) fn read_secret(prompt: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.is_terminal() {
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        let was = rustix::termios::tcgetattr(&stdin)
            .map_err(|e| format!("cannot read the terminal: {e}"))?;
        let mut quiet = was.clone();
        quiet.local_modes.remove(rustix::termios::LocalModes::ECHO);
        rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &quiet)
            .map_err(|e| format!("cannot hide what is typed: {e}"))?;
        let read = stdin.lock().read_line(&mut line);
        let _ = rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &was);
        eprintln!();
        read.map_err(|e| format!("cannot read what was typed: {e}"))?;
    } else {
        stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("cannot read standard input: {e}"))?;
    }
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

fn set(settings: &Settings) -> Result<String, String> {
    let path = file_for(settings.path.as_deref())
        .ok_or("no place for the password: set HOME or WORKROOM_CONFIG")?;
    let first = read_secret("New page password: ")?;
    acceptable(&first)?;
    if std::io::stdin().is_terminal() && read_secret("Again: ")? != first {
        return Err("the two passwords differ; nothing was saved".into());
    }
    save(&path, &hash(&first)?)?;
    forget_sessions(settings.path.as_deref());
    Ok(format!(
        "page password saved in {}. Every browser that was signed in must sign in again.\n\
         To let other machines reach the page: `workroom start --host 0.0.0.0`, or `workroom config set host 0.0.0.0` \
         and start Workroom again.",
        path.display()
    ))
}

fn clear(settings: &Settings) -> Result<String, String> {
    let path = file_for(settings.path.as_deref())
        .ok_or("no place for the password: set HOME or WORKROOM_CONFIG")?;
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok("no page password was set".into())
        }
        Err(e) => return Err(format!("cannot remove {}: {e}", path.display())),
    }
    forget_sessions(settings.path.as_deref());
    let mut out = "page password removed. Every browser that was signed in is signed out, and the page answers only \
                   this machine's own user."
        .to_string();
    if let Ok(addr) = settings::host(None, settings) {
        if !addr.is_loopback() {
            out.push_str(&format!(
                "\nThe setting host is {addr}: the next start prints a one-time link to choose a new password, or \
                 `workroom config unset host` keeps the page to this machine."
            ));
        }
    }
    Ok(out)
}

/// `workroom password`.
pub fn main(args: &[String]) -> ExitCode {
    let settings = match Settings::load() {
        Ok(s) => s,
        Err(why) => return crate::cmdline::failed("password", why),
    };
    let done = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["set"] => set(&settings),
        ["clear"] => clear(&settings),
        ["status"] => {
            let at = file_for(settings.path.as_deref());
            Ok(match (is_set(settings.path.as_deref()), at) {
                (true, Some(p)) => format!("a page password is set ({})", p.display()),
                _ => {
                    "no page password is set: the page answers only this machine's own user".into()
                }
            })
        }
        _ => return crate::cmdline::usage("usage: workroom password set | clear | status"),
    };
    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(why) => crate::cmdline::failed("password", why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_matches_its_own_password_and_no_other() {
        let h = hash("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"), "{h}");
        assert!(verify("correct horse battery", &h));
        assert!(!verify("correct horse batterY", &h));
        assert!(!verify("correct horse battery", "not a hash"));
        // a fresh salt each time
        assert_ne!(h, hash("correct horse battery").unwrap());
    }

    #[test]
    fn a_short_or_multi_line_password_is_refused() {
        assert!(acceptable("short").is_err());
        assert!(acceptable("twelve chars").is_ok());
        assert!(acceptable("twelve chars\nand more").is_err());
    }

    #[test]
    fn the_password_is_kept_beside_the_settings_file_and_read_by_its_owner_alone() {
        let dir = std::env::temp_dir().join(format!("workroom-password-{}", std::process::id()));
        let cfg = dir.join("config.toml");
        assert!(!is_set(Some(&cfg)));
        let path = file_for(Some(&cfg)).unwrap();
        assert_eq!(path, dir.join("page-password"));
        save(&path, &hash("a long enough one").unwrap()).unwrap();
        assert!(is_set(Some(&cfg)));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(verify("a long enough one", &stored(Some(&cfg)).unwrap()));
        std::fs::write(&path, "\n").unwrap();
        assert!(!is_set(Some(&cfg)), "an empty file is no password");
        let _ = std::fs::remove_dir_all(dir);
    }
}
