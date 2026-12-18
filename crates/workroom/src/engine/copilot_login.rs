//! Whether Copilot CLI is signed in, from the shape of its own state file.
//!
//! Copilot CLI has no command that answers "am I signed in?". `copilot login` keeps the account it signed in
//! (`lastLoggedInUser`, `loggedInUsers`) in `config.json` in its folder (`~/.copilot`, or `COPILOT_HOME`), and the token
//! in the system keyring, or, where there is none and the person agreed, in the same file under `authTokens`. The
//! file is JSON with `//` comments at its top.
//!
//! Only the file's shape is looked at: whether it names a signed-in account, and whether a token entry for that
//! account is there and not empty. A token's characters are skipped over as the file is read, never copied out or
//! kept, and both copies of the file's bytes are overwritten with zeros before they are let go. The account's name is
//! compared and dropped: what comes out is a yes or no and where the token is kept.

use std::fmt;
use std::path::Path;

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Value};

/// A state file larger than this is not read: Copilot's own is a few kilobytes.
const MAX_STATE_BYTES: u64 = 4 << 20;

/// Bytes overwritten with zeros when they are let go.
struct Wiped(Vec<u8>);

impl Drop for Wiped {
    fn drop(&mut self) {
        self.0.fill(0);
        // So the write is not left out because nothing reads the bytes again.
        std::hint::black_box(&self.0);
    }
}

/// The file with its comments (`// ...` to the end of the line, `/* ... */`) turned into spaces, outside strings, so
/// that a JSON reader takes it. Every byte keeps its place, so an error names the same line and column.
fn without_comments(text: &[u8]) -> Wiped {
    let mut out = Wiped(text.to_vec());
    let b = &mut out.0;
    let (mut i, mut in_string) = (0, false);
    while i < b.len() {
        if in_string {
            match b[i] {
                b'\\' => i += 1,
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match (b[i], b.get(i + 1)) {
            (b'"', _) => {
                in_string = true;
                i += 1;
            }
            (b'/', Some(b'/')) => {
                while i < b.len() && b[i] != b'\n' {
                    b[i] = b' ';
                    i += 1;
                }
            }
            (b'/', Some(b'*')) => {
                let start = i;
                i += 2;
                while i < b.len() && !(b[i - 1] == b'*' && b[i] == b'/' && i > start + 2) {
                    i += 1;
                }
                let end = (i + 1).min(b.len());
                for x in &mut b[start..end] {
                    if *x != b'\n' {
                        *x = b' ';
                    }
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

/// Whether a value is there and not empty, without keeping it: a string's characters are looked at where they lie
/// in the file, and the parts of an object or list are skipped over.
struct Present(bool);

impl<'de> de::Deserialize<'de> for Present {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Present;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a token entry")
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Present, E> {
                Ok(Present(!s.trim().is_empty()))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Present, A::Error> {
                let mut any = false;
                while m.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {
                    any = true;
                }
                Ok(Present(any))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<Present, A::Error> {
                let mut any = false;
                while s.next_element::<IgnoredAny>()?.is_some() {
                    any = true;
                }
                Ok(Present(any))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Present, E> {
                Ok(Present(false))
            }
            fn visit_none<E: de::Error>(self) -> Result<Present, E> {
                Ok(Present(false))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Present, E> {
                Ok(Present(false))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Present, E> {
                Ok(Present(false))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Present, E> {
                Ok(Present(false))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Present, E> {
                Ok(Present(false))
            }
        }
        d.deserialize_any(V)
    }
}

/// The account a login names: its host and its name on that host.
#[derive(Default)]
struct User {
    host: String,
    login: String,
}

impl<'de> de::Deserialize<'de> for User {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = User;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an account")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<User, A::Error> {
                let mut u = User::default();
                while let Some(k) = m.next_key::<String>()? {
                    match k.as_str() {
                        "host" => u.host = m.next_value::<Option<String>>()?.unwrap_or_default(),
                        "login" => u.login = m.next_value::<Option<String>>()?.unwrap_or_default(),
                        _ => {
                            m.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(u)
            }
            fn visit_unit<E: de::Error>(self) -> Result<User, E> {
                Ok(User::default())
            }
        }
        d.deserialize_any(V)
    }
}

/// What the state file says, by shape only.
#[derive(Default)]
struct Shape {
    last: Option<User>,
    users: usize,
    /// The token entries' names (`host:login`, or the host alone) whose value is there and not empty.
    tokens: Vec<String>,
}

impl<'de> de::Deserialize<'de> for Shape {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Shape;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("Copilot CLI's state, an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Shape, A::Error> {
                let mut s = Shape::default();
                while let Some(k) = m.next_key::<String>()? {
                    match k.as_str() {
                        // Older versions wrote the same in snake case.
                        "lastLoggedInUser" | "last_logged_in_user" => s.last = m.next_value()?,
                        "loggedInUsers" | "logged_in_users" => {
                            s.users = m
                                .next_value::<Option<Vec<IgnoredAny>>>()?
                                .map_or(0, |u| u.len())
                        }
                        "authTokens" | "copilotTokens" | "copilot_tokens" => {
                            let found = m.next_value::<Option<Tokens>>()?.unwrap_or_default();
                            s.tokens.extend(found.0);
                        }
                        _ => {
                            m.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(s)
            }
        }
        d.deserialize_map(V)
    }
}

/// The names of the token entries that hold something; the values are not kept.
#[derive(Default)]
struct Tokens(Vec<String>);

impl<'de> de::Deserialize<'de> for Tokens {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Tokens;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("token entries, an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Tokens, A::Error> {
                let mut out = Vec::new();
                while let Some((name, Present(there))) = m.next_entry::<String, Present>()? {
                    if there {
                        out.push(name);
                    }
                }
                Ok(Tokens(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// Where the sign-in a state file names keeps its token, as the pages say it.
pub(super) const IN_FILE: &str = "token in Copilot's own config file (no system keyring)";
pub(super) const IN_KEYRING: &str = "token in the system keyring";

/// What the state file says of the sign-in, in the shape every program's answer has (`known`, `signed_in`,
/// `method`, `why`). `config` is the file: `config.json` in the login's folder.
pub(super) fn sign_in(config: &Path) -> Value {
    let meta = match std::fs::metadata(config) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return json!({"known": true, "signed_in": false, "method": null, "why": "Copilot CLI has not been signed in here: its config file is not there"});
        }
        Err(e) => {
            return json!({"known": false, "why": format!("its config file could not be looked at: {e}")})
        }
    };
    if !meta.is_file() || meta.len() > MAX_STATE_BYTES {
        return json!({"known": false, "why": "its config file is not a file of the size Copilot CLI writes"});
    }
    let raw = match std::fs::read(config) {
        Ok(b) => Wiped(b),
        Err(e) => {
            return json!({"known": false, "why": format!("its config file could not be read: {e}")})
        }
    };
    let clean = without_comments(&raw.0);
    drop(raw);
    let shape: Shape = match serde_json::from_slice(&clean.0) {
        Ok(s) => s,
        // The reader's own words name only a place in the file (line and column), never what is there.
        Err(e) => {
            return json!({"known": false, "why": format!("its config file is not in the form Copilot CLI writes (line {}, column {})", e.line(), e.column())});
        }
    };
    drop(clean);
    judge(&shape)
}

fn judge(s: &Shape) -> Value {
    let named = s
        .last
        .as_ref()
        .filter(|u| !u.host.is_empty() && !u.login.is_empty());
    let token_for_it = match named {
        Some(u) => {
            let full = format!("{}:{}", u.host, u.login);
            s.tokens.iter().any(|t| *t == full || *t == u.host)
        }
        None => !s.tokens.is_empty(),
    };
    if token_for_it {
        json!({"known": true, "signed_in": true, "method": IN_FILE})
    } else if named.is_some() || s.users > 0 {
        // It names a signed-in account and keeps no token for it here: the token is in the keyring, which is not
        // looked into.
        json!({"known": true, "signed_in": true, "method": IN_KEYRING,
               "why": "its token is in the system keyring, which a task's sandbox cannot reach: a task may not be signed in"})
    } else {
        json!({"known": true, "signed_in": false, "method": null, "why": "Copilot CLI names no signed-in account here"})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, text: &str) -> (testdir::TestDir, std::path::PathBuf) {
        let dir = testdir::TestDir::new("workroom-copilot-login", name);
        let f = dir.join("config.json");
        std::fs::write(&f, text).unwrap();
        (dir, f)
    }

    fn sign_in_of(name: &str, text: &str) -> Value {
        let (_dir, f) = file(name, text);
        sign_in(&f)
    }

    /// The shape Copilot CLI 1.0.128 writes when it keeps the token in its file: two comment lines, the account,
    /// and two token entries whose values are objects.
    const SIGNED_IN_FILE: &str = r#"// User settings belong in settings.json.
// This file is managed automatically.
{
  "firstLaunchAt": "2026-12-01T00:00:00.000Z",
  "lastLoggedInUser": {"host": "https://github.com", "login": "someone"},
  "loggedInUsers": [{"host": "https://github.com", "kind": "githubDotCom", "login": "someone"}],
  "authTokens": {
    "https://github.com:someone": {"token": "gho_SECRETVALUE1234", "kind": "oauth"},
    "https://github.com": {"token": "gho_SECRETVALUE1234"}
  },
  "trustedFolders": ["/srv/a // not a comment", "/srv/b /* nor this */"]
}
"#;

    #[test]
    fn a_token_kept_in_the_file_is_signed_in_and_nothing_of_it_comes_out() {
        let v = sign_in_of("copilot-file", SIGNED_IN_FILE);
        assert_eq!(v["known"], true, "{v}");
        assert_eq!(v["signed_in"], true, "{v}");
        assert_eq!(v["method"], IN_FILE);
        let text = v.to_string();
        assert!(!text.contains("SECRET") && !text.contains("gho_"), "{text}");
        assert!(
            !text.contains("someone"),
            "the account's name is dropped: {text}"
        );
    }

    #[test]
    fn a_string_token_and_the_older_names_count_too() {
        let v = sign_in_of(
            "copilot-old",
            r#"{"last_logged_in_user": {"host": "https://github.com", "login": "x"},
                "copilot_tokens": {"https://github.com:x": "gho_abc"}}"#,
        );
        assert_eq!(v["signed_in"], true, "{v}");
        assert_eq!(v["method"], IN_FILE);
    }

    #[test]
    fn an_account_without_a_token_here_keeps_it_in_the_keyring() {
        let v = sign_in_of(
            "copilot-keyring",
            r#"// managed
{"lastLoggedInUser": {"host": "https://github.com", "login": "x"},
 "loggedInUsers": [{"host": "https://github.com", "login": "x"}]}"#,
        );
        assert_eq!(v["signed_in"], true, "{v}");
        assert_eq!(v["method"], IN_KEYRING);
        assert!(v["why"].as_str().unwrap().contains("sandbox"));
    }

    #[test]
    fn a_file_of_state_with_no_account_is_signed_out() {
        // What the file holds before any sign-in, and after `copilot logout`: state, but no account and no token.
        for (name, text) in [
            (
                "copilot-none",
                r#"{"firstLaunchAt": "x", "trustedFolders": ["/srv/a"]}"#,
            ),
            (
                "copilot-out",
                r#"// c
{"loggedInUsers": [], "authTokens": {}, "lastLoggedInUser": null}"#,
            ),
            (
                "copilot-empty",
                r#"{"lastLoggedInUser": {"host": "https://github.com", "login": "x"}, "loggedInUsers": [],
               "authTokens": {"https://github.com:x": ""}}"#,
            ),
        ] {
            let v = sign_in_of(name, text);
            assert_eq!(v["known"], true, "{name}: {v}");
            if name == "copilot-empty" {
                // The account is named, its token entry is empty: the token is not here, so the keyring is said.
                assert_eq!(v["method"], IN_KEYRING, "{name}: {v}");
            } else {
                assert_eq!(v["signed_in"], false, "{name}: {v}");
            }
        }
    }

    #[test]
    fn a_token_for_another_account_does_not_count_for_the_one_named() {
        let v = sign_in_of(
            "copilot-other",
            r#"{"lastLoggedInUser": {"host": "https://github.com", "login": "x"},
                "authTokens": {"https://ghe.example:y": {"token": "t"}}}"#,
        );
        assert_eq!(v["method"], IN_KEYRING, "{v}");
    }

    #[test]
    fn no_file_is_signed_out_and_a_broken_one_is_not_known_without_its_words() {
        let dir = testdir::TestDir::new("workroom-copilot-login", "missing");
        let v = sign_in(&dir.join("config.json"));
        assert_eq!(
            (v["known"].clone(), v["signed_in"].clone()),
            (json!(true), json!(false)),
            "{v}"
        );
        let v = sign_in_of("copilot-broken", r#"{"authTokens": {"h:x": "gho_SECRET" "#);
        assert_eq!(v["known"], false, "{v}");
        assert!(!v.to_string().contains("SECRET"), "{v}");
    }

    #[test]
    fn comments_become_spaces_and_strings_are_left_alone() {
        let text = br#"// a
{"a": "x // y", /* b */ "c": "/* d */"} // e"#;
        let out = without_comments(text);
        let v: Value = serde_json::from_slice(&out.0).unwrap();
        assert_eq!(v, json!({"a": "x // y", "c": "/* d */"}));
        assert_eq!(out.0.len(), text.len());
    }
}
