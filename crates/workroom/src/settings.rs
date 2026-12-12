//! The settings file, and the order in which a setting is decided: a flag on the command line, then an environment
//! variable, then the file, then the default. Every setting is also an environment variable of the same meaning,
//! so a program started with variables alone works as before.
//!
//! The file is `$WORKROOM_CONFIG`, else `$XDG_CONFIG_HOME/workroom/config.toml`, else
//! `~/.config/workroom/config.toml`. It is TOML with plain values only: strings, and a whole number for the port.
//! It holds no secrets: the page's password is kept apart (`password.rs`).
//!
//!   workroom config path | list | get KEY | set KEY VALUE | unset KEY

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use toml_edit::{value, DocumentMut, Item, Table};

/// Every setting: its key in the file, the environment variable that wins over it, and what it is.
pub const KEYS: [(&str, &str, &str); 12] = [
    (
        "home",
        "WORKROOM_HOME",
        "the data folder (default ~/.local/share/workroom)",
    ),
    (
        "host",
        "WORKROOM_HOST",
        "the address the page listens on (default 127.0.0.1); any other needs a page password",
    ),
    (
        "port",
        "WORKROOM_PORT",
        "the port of the page (default 7480)",
    ),
    (
        "agent.program",
        "WORKROOM_AGENT_PROGRAM",
        "the agent program (default: `claude` found on PATH)",
    ),
    (
        "agent.login_file",
        "WORKROOM_AGENT_LOGIN_FILE",
        "its sign-in file, or `none` (default ~/.claude/.credentials.json when it is there)",
    ),
    (
        "agent.egress",
        "WORKROOM_AGENT_EGRESS",
        "the places an agent may reach, host:port,... (default api.anthropic.com:443; empty: none)",
    ),
    (
        "agent.tools",
        "WORKROOM_AGENT_TOOLS",
        "folders with tools every agent may use, DIR:DIR..., shown read-only",
    ),
    (
        "agent.extra_ro",
        "WORKROOM_AGENT_EXTRA_RO",
        "more read-only binds, SRC=DST,...",
    ),
    (
        "rules.edits",
        "WORKROOM_RULES_EDITS",
        "when an agent asks to change a file: allow, ask or deny (default ask)",
    ),
    (
        "rules.commands",
        "WORKROOM_RULES_COMMANDS",
        "when an agent asks to run a command: allow, ask or deny (default ask)",
    ),
    (
        "rules.other_tools",
        "WORKROOM_RULES_OTHER_TOOLS",
        "when an agent asks to use another tool: allow, ask or deny (default ask)",
    ),
    (
        "rules.finish_unreviewed",
        "WORKROOM_RULES_FINISH_UNREVIEWED",
        "finishing a task (a merge) that no review approved as it is: allow or deny (default allow)",
    ),
];

/// Settings with a few words to choose from, as the page offers them. The empty word is the default.
pub const CHOICES: [(&str, &[&str]); 4] = [
    ("rules.edits", &["allow", "ask", "deny"]),
    ("rules.commands", &["allow", "ask", "deny"]),
    ("rules.other_tools", &["allow", "ask", "deny"]),
    ("rules.finish_unreviewed", &["allow", "deny"]),
];

/// Settings that change what an agent can reach, run or do without asking. Setting one shows "Before you start"
/// again.
pub const WIDENING: [&str; 9] = [
    "agent.program",
    "agent.login_file",
    "agent.egress",
    "agent.tools",
    "agent.extra_ro",
    "rules.edits",
    "rules.commands",
    "rules.other_tools",
    "rules.finish_unreviewed",
];

/// Settings whose empty value means the default, not none.
const EMPTY_IS_DEFAULT: [&str; 8] = [
    "home",
    "host",
    "port",
    "agent.program",
    "rules.edits",
    "rules.commands",
    "rules.other_tools",
    "rules.finish_unreviewed",
];

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn key_of_env(var: &str) -> Option<&'static str> {
    KEYS.iter().find(|(_, v, _)| *v == var).map(|(k, _, _)| *k)
}

fn env_of_key(key: &str) -> Option<&'static str> {
    KEYS.iter().find(|(k, _, _)| *k == key).map(|(_, v, _)| *v)
}

/// Where the settings file is.
pub fn file_path() -> Option<PathBuf> {
    let set = |name: &str| env(name).filter(|s| !s.is_empty());
    set("WORKROOM_CONFIG")
        .map(PathBuf::from)
        .or_else(|| set("XDG_CONFIG_HOME").map(|d| PathBuf::from(d).join("workroom/config.toml")))
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".config/workroom/config.toml")))
}

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Environment,
    File,
}

/// What a setting is, and what decided it: a flag given to the program, its environment variable, the file, or
/// nothing (the default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub key: &'static str,
    pub value: Option<String>,
    pub by: &'static str,
}

/// The settings file as read, and the environment in front of it.
#[derive(Debug, Clone)]
pub struct Settings {
    pub path: Option<PathBuf>,
    doc: DocumentMut,
}

/// Read a value of the file: a string, or a whole number. Anything else is refused by `check_doc`.
fn plain(item: &Item) -> Option<String> {
    match item.as_value()? {
        toml_edit::Value::String(s) => Some(s.value().clone()),
        toml_edit::Value::Integer(i) => Some(i.value().to_string()),
        _ => None,
    }
}

fn item_at<'a>(doc: &'a DocumentMut, key: &str) -> Option<&'a Item> {
    match key.split_once('.') {
        Some((table, name)) => doc.get(table)?.as_table_like()?.get(name),
        None => doc.get(key),
    }
}

/// A file with a key this program does not know, or a value that is not plain, is refused as a whole: a typo
/// must not quietly leave a setting at its default.
fn check_doc(doc: &DocumentMut, path: &Path) -> Result<(), String> {
    let known = |k: &str| KEYS.iter().any(|(key, _, _)| *key == k);
    for (name, item) in doc.iter() {
        if let Some(table) = item.as_table_like() {
            for (inner, item) in table.iter() {
                let key = format!("{name}.{inner}");
                if !known(&key) {
                    return Err(format!("{}: there is no setting {key}", path.display()));
                }
                if plain(item).is_none() {
                    return Err(format!(
                        "{}: {key} must be a string in quotes",
                        path.display()
                    ));
                }
            }
        } else if !known(name) {
            return Err(format!("{}: there is no setting {name}", path.display()));
        } else if plain(item).is_none() {
            return Err(format!(
                "{}: {name} must be a string in quotes{}",
                path.display(),
                if name == "port" { " or a number" } else { "" }
            ));
        }
    }
    Ok(())
}

impl Settings {
    /// Read the file at its usual place. A missing file is an empty one.
    pub fn load() -> Result<Settings, String> {
        Settings::load_from(file_path())
    }

    pub fn load_from(path: Option<PathBuf>) -> Result<Settings, String> {
        let text = match &path {
            Some(p) => match std::fs::read_to_string(p) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(e) => return Err(format!("cannot read {}: {e}", p.display())),
            },
            None => String::new(),
        };
        let shown = path.clone().unwrap_or_default();
        let doc: DocumentMut = text
            .parse()
            .map_err(|e| format!("{} is not TOML: {e}", shown.display()))?;
        check_doc(&doc, &shown)?;
        Ok(Settings { path, doc })
    }

    /// A value from the file alone.
    pub fn file_value(&self, key: &str) -> Option<String> {
        item_at(&self.doc, key).and_then(plain)
    }

    /// A value and where it came from: the environment first, then the file. An environment variable that is
    /// set and empty counts as set where empty means none (no network, no sign-in file, no folders), and as unset
    /// where empty would only mean the default (`home`, `port`, `agent.program`), so the file's value is used.
    pub fn get(&self, key: &str) -> Option<(String, Source)> {
        if let Some(v) = env_of_key(key)
            .and_then(env)
            .filter(|v| !v.is_empty() || !EMPTY_IS_DEFAULT.contains(&key))
        {
            return Some((v, Source::Environment));
        }
        self.file_value(key).map(|v| (v, Source::File))
    }

    /// Every setting in the order of `KEYS`, with what decided it. `flags` are the settings given on the command line
    /// (`--home`, `--port`), which win over everything else.
    pub fn resolve(&self, flags: &[(&'static str, String)]) -> Vec<Resolved> {
        KEYS.iter()
            .map(|(key, _, _)| {
                let (value, by) = match flags.iter().find(|(k, _)| k == key) {
                    Some((_, v)) => (Some(v.clone()), "flag"),
                    None => match self.get(key) {
                        Some((v, Source::Environment)) => (Some(v), "environment"),
                        Some((v, Source::File)) => (Some(v), "file"),
                        None => (None, "default"),
                    },
                };
                Resolved { key, value, by }
            })
            .collect()
    }

    /// Look a setting up by its environment variable's name, as the agent's rules do.
    pub fn var(&self, name: &str) -> Option<String> {
        match key_of_env(name) {
            Some(key) => self.get(key).map(|(v, _)| v),
            None => env(name),
        }
    }

    /// Change the file: a value for `key`, or none.
    pub(crate) fn put(&mut self, key: &str, new: Option<&str>) {
        let (table, name) = match key.split_once('.') {
            Some((t, n)) => (Some(t), n),
            None => (None, key),
        };
        let item = || match (key, new) {
            ("port", Some(v)) => v.parse::<i64>().map(value).unwrap_or_else(|_| value(v)),
            (_, Some(v)) => value(v),
            (_, None) => Item::None,
        };
        match table {
            None => {
                self.doc[name] = item();
            }
            Some(t) => {
                // `[agent]` and `agent = { ... }` are both a table of settings; either is changed in place.
                match self.doc.get_mut(t).and_then(Item::as_table_like_mut) {
                    Some(table) => match new {
                        Some(_) => {
                            table.insert(name, item());
                        }
                        None => {
                            table.remove(name);
                        }
                    },
                    None if new.is_none() => {}
                    None => {
                        let mut table = Table::new();
                        table.insert(name, item());
                        self.doc[t] = Item::Table(table);
                    }
                }
            }
        }
    }

    /// Write the file in one step: a new file beside it, then a rename.
    pub(crate) fn save(&self) -> Result<PathBuf, String> {
        let path = self
            .path
            .clone()
            .ok_or("no place for the settings file: set HOME or WORKROOM_CONFIG")?;
        // A settings file that is a link (into a folder of dotfiles) stays one: the file it leads to is written.
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        let new = path.with_extension(format!("toml.{}.new", std::process::id()));
        std::fs::write(&new, self.doc.to_string())
            .and_then(|_| std::fs::rename(&new, &path))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(path)
    }
}

/// The data folder: the folder named with `--home`, else the setting `home`, else `$XDG_DATA_HOME/workroom`, else
/// `~/.local/share/workroom`.
pub fn home_folder(given: Option<String>, settings: &Settings) -> Option<PathBuf> {
    let set = |name: &str| env(name).filter(|s| !s.is_empty());
    given
        .or_else(|| {
            settings
                .get("home")
                .map(|(v, _)| v)
                .filter(|s| !s.is_empty())
        })
        .map(PathBuf::from)
        .or_else(|| set("XDG_DATA_HOME").map(|d| PathBuf::from(d).join("workroom")))
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".local/share/workroom")))
}

/// The port: `--port`, else the setting, else the default.
pub fn port(given: Option<u16>, settings: &Settings) -> Result<u16, String> {
    match given {
        Some(p) => Ok(p),
        None => match settings.get("port").filter(|(v, _)| !v.is_empty()) {
            Some((v, src)) => v.parse().map_err(|_| {
                format!(
                    "{} is not a port number: {v}",
                    if src == Source::Environment {
                        "WORKROOM_PORT"
                    } else {
                        "the setting port"
                    }
                )
            }),
            None => Ok(crate::api::DEFAULT_PORT),
        },
    }
}

/// The address the page listens on: `--host`, else the setting, else 127.0.0.1. It is an IP address of this machine
/// (`0.0.0.0` for all of them); a name is not looked up.
pub fn host(given: Option<String>, settings: &Settings) -> Result<IpAddr, String> {
    let (text, from) = match given {
        Some(h) => (h, "--host"),
        None => match settings.get("host").filter(|(v, _)| !v.is_empty()) {
            Some((v, Source::Environment)) => (v, "WORKROOM_HOST"),
            Some((v, Source::File)) => (v, "the setting host"),
            None => return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        },
    };
    parse_host(&text).map_err(|why| format!("{from}: {why}"))
}

fn parse_host(text: &str) -> Result<IpAddr, String> {
    let bare = text.trim_start_matches('[').trim_end_matches(']');
    match bare {
        "localhost" => Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        _ => bare.parse().map_err(|_| {
            format!("{text} is not an IP address of this machine (such as 127.0.0.1, 0.0.0.0 or 192.0.2.20)")
        }),
    }
}

/// An address other than this machine's own loopback needs a page password: without one, anyone who reaches the
/// address could drive the agents.
pub fn host_allowed(addr: IpAddr, settings: &Settings) -> Result<(), String> {
    if addr.is_loopback() || crate::password::is_set(settings.path.as_deref()) {
        return Ok(());
    }
    Err(format!(
        "listening on {addr} lets other machines reach the page, so it needs a page password first: \
         run `workroom password set`, then start again"
    ))
}

/// Would the program start with these settings? The same checks `start` makes, without starting anything. The
/// value of `file_key`, when given, is taken from the file even where the environment has one: it is the value
/// being saved.
pub(crate) fn check_all(settings: &Settings, file_key: Option<&str>) -> Result<(), String> {
    let pick = |key: &str| -> Option<String> {
        if Some(key) == file_key {
            settings.file_value(key)
        } else {
            settings.get(key).map(|(v, _)| v)
        }
    };
    if let Some(h) = pick("host").filter(|h| !h.is_empty()) {
        host_allowed(
            parse_host(&h).map_err(|why| format!("host: {why}"))?,
            settings,
        )?;
    }
    if let Some(p) = pick("port").filter(|p| !p.is_empty()) {
        p.parse::<u16>()
            .map_err(|_| format!("port is not a port number: {p}"))?;
    }
    let home = pick("home")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_folder(None, settings))
        .ok_or("no data folder: set home")?;
    if !home.is_absolute() {
        return Err(format!(
            "home must be an absolute path (got {})",
            home.display()
        ));
    }
    let user_home = env("HOME").filter(|s| !s.is_empty()).map(PathBuf::from);
    agent::entry::agent_from_lookup(
        user_home.as_deref(),
        &home,
        &|name| match key_of_env(name) {
            Some(key) => pick(key),
            None => env(name),
        },
    )
    .map(|_| ())
}

fn usage() -> ExitCode {
    eprintln!("usage: workroom config path | list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("settings:");
    for (key, var, what) in KEYS {
        eprintln!("  {key:<18} {what}\n  {:<18} (environment: {var})", "");
    }
    ExitCode::from(2)
}

fn shown(v: &str) -> String {
    if v.is_empty() {
        "(empty)".into()
    } else {
        v.to_string()
    }
}

/// `workroom config`.
pub fn main(args: &[String]) -> ExitCode {
    let mut settings = match Settings::load() {
        Ok(s) => s,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::FAILURE;
        }
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let known = |key: &str| env_of_key(key).is_some();
    match words.as_slice() {
        ["path"] => {
            match &settings.path {
                Some(p) => {
                    println!("{}", p.display());
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("workroom config: no place for the settings file: set HOME or WORKROOM_CONFIG");
                    ExitCode::FAILURE
                }
            }
        }
        ["list"] => {
            for (key, var, _) in KEYS {
                match settings.get(key) {
                    Some((v, Source::Environment)) => {
                        println!("{key} = {}   (from {var})", shown(&v))
                    }
                    Some((v, Source::File)) => println!("{key} = {}", shown(&v)),
                    None => println!("{key}   (not set: the default)"),
                }
            }
            ExitCode::SUCCESS
        }
        ["get", key] if known(key) => match settings.get(key) {
            Some((v, _)) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", key, v] if known(key) => change(&mut settings, key, Some(v)),
        ["unset", key] if known(key) => change(&mut settings, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!("workroom config: there is no setting {key}");
            usage()
        }
        _ => usage(),
    }
}

fn change(settings: &mut Settings, key: &str, new: Option<&str>) -> ExitCode {
    settings.put(key, new);
    // Checked as `start` would check it, before anything is written: a typo is caught now, not at the next start.
    if let Err(why) = check_all(settings, Some(key)) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match new {
                Some(v) => println!("{key} = {} in {}", shown(v), path.display()),
                None => println!("{key} removed from {}", path.display()),
            }
            if let Some(var) = env_of_key(key)
                .filter(|_| matches!(settings.get(key), Some((_, Source::Environment))))
            {
                println!("note: {var} is set in this environment, and it wins over the file");
            }
            if WIDENING.contains(&key) {
                println!(
                    "This changes what an agent can reach or run. \"Before you start\" will ask you again."
                );
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(text: &str) -> Result<Settings, String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("workroom-settings-{}-{n}.toml", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let s = Settings::load_from(Some(path.clone()));
        let _ = std::fs::remove_file(path);
        s
    }

    #[test]
    fn a_file_is_read_with_its_tables() {
        let s = from("port = 7500\n[agent]\negress = \"\"\ntools = \"/opt/node\"\n").unwrap();
        assert_eq!(s.file_value("port").as_deref(), Some("7500"));
        assert_eq!(s.file_value("agent.egress").as_deref(), Some(""));
        assert_eq!(s.file_value("agent.tools").as_deref(), Some("/opt/node"));
        assert_eq!(s.file_value("agent.program"), None);
    }

    #[test]
    fn an_unknown_key_or_a_value_that_is_not_plain_refuses_the_whole_file() {
        assert!(from("prot = 7500\n")
            .unwrap_err()
            .contains("no setting prot"));
        assert!(from("[agent]\negres = \"x\"\n")
            .unwrap_err()
            .contains("no setting agent.egres"));
        assert!(from("[agent]\ntools = [\"/a\"]\n")
            .unwrap_err()
            .contains("must be a string"));
        assert!(from("port = \n").unwrap_err().contains("is not TOML"));
    }

    #[test]
    fn a_missing_file_is_an_empty_one() {
        let s =
            Settings::load_from(Some(PathBuf::from("/nonexistent/workroom/config.toml"))).unwrap();
        assert_eq!(s.file_value("home"), None);
    }

    #[test]
    fn a_change_keeps_the_rest_of_the_file_and_its_comments() {
        let mut s = from("# mine\nport = 7500\n").unwrap();
        s.put("agent.egress", Some("api.anthropic.com:443"));
        s.put("port", Some("7600"));
        let text = s.doc.to_string();
        assert!(text.contains("# mine"), "{text}");
        assert!(text.contains("port = 7600"), "{text}");
        assert!(
            text.contains("[agent]\negress = \"api.anthropic.com:443\""),
            "{text}"
        );
        s.put("agent.egress", None);
        assert_eq!(s.file_value("agent.egress"), None);
        s.put("agent.tools", None);
        assert_eq!(s.file_value("agent.tools"), None);
    }

    #[test]
    fn a_table_written_inline_is_changed_in_place() {
        let mut s = from("agent = { egress = \"\", tools = \"/opt/node\" }\n").unwrap();
        s.put("agent.program", Some("/usr/bin/claude"));
        assert_eq!(
            s.file_value("agent.egress").as_deref(),
            Some(""),
            "{}",
            s.doc
        );
        assert_eq!(
            s.file_value("agent.program").as_deref(),
            Some("/usr/bin/claude")
        );
        s.put("agent.egress", None);
        assert_eq!(s.file_value("agent.egress"), None, "{}", s.doc);
        assert_eq!(s.file_value("agent.tools").as_deref(), Some("/opt/node"));
    }

    #[test]
    fn a_flag_wins_and_every_setting_says_what_decided_it() {
        let s = from("port = 7500\n[agent]\ntools = \"/opt/node\"\n").unwrap();
        let r = s.resolve(&[("home", "/srv/w".into())]);
        assert_eq!(r.len(), KEYS.len());
        let at = |k: &str| r.iter().find(|x| x.key == k).unwrap().clone();
        assert_eq!(
            (at("home").value.as_deref(), at("home").by),
            (Some("/srv/w"), "flag")
        );
        // WORKROOM_PORT and WORKROOM_AGENT_TOOLS are not set by the test runner.
        if std::env::var_os("WORKROOM_PORT").is_none() {
            assert_eq!(
                (at("port").value.as_deref(), at("port").by),
                (Some("7500"), "file")
            );
        }
        if std::env::var_os("WORKROOM_AGENT_EXTRA_RO").is_none() {
            assert_eq!(
                (at("agent.extra_ro").value, at("agent.extra_ro").by),
                (None, "default")
            );
        }
    }

    #[test]
    fn host_is_an_address_and_a_non_local_one_needs_a_password() {
        let s = from("").unwrap();
        assert_eq!(parse_host("0.0.0.0").unwrap().to_string(), "0.0.0.0");
        assert_eq!(parse_host("[::]").unwrap().to_string(), "::");
        assert_eq!(parse_host("localhost").unwrap().to_string(), "127.0.0.1");
        assert!(parse_host("example.org").is_err());
        assert_eq!(
            host(Some("192.0.2.20".into()), &s).unwrap().to_string(),
            "192.0.2.20"
        );
        if std::env::var_os("WORKROOM_HOST").is_none() {
            assert!(host(None, &s).unwrap().is_loopback());
        }
        // `from` keeps no file beside it, so no password is set for these settings.
        assert!(host_allowed("127.0.0.1".parse().unwrap(), &s).is_ok());
        assert!(host_allowed("::1".parse().unwrap(), &s).is_ok());
        let why = host_allowed("0.0.0.0".parse().unwrap(), &s).unwrap_err();
        assert!(why.contains("workroom password set"), "{why}");
    }

    #[test]
    fn every_key_has_one_variable() {
        for (key, var, _) in KEYS {
            assert_eq!(env_of_key(key), Some(var));
            assert_eq!(key_of_env(var), Some(key));
        }
        for w in WIDENING {
            assert!(env_of_key(w).is_some(), "{w}");
        }
        for (key, _) in CHOICES {
            assert!(env_of_key(key).is_some(), "{key}");
        }
        // The agent's rules are read by these names.
        for kind in agent::rules::Kind::ALL {
            let (key, var) = kind.setting();
            assert_eq!(env_of_key(key), Some(var));
        }
        assert_eq!(
            env_of_key("rules.finish_unreviewed"),
            Some(agent::rules::FINISH_UNREVIEWED_VAR)
        );
    }
}
