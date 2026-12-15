//! The settings file, and the order in which a setting is decided: a flag on the command line, then an environment
//! variable, then the file, then the default. Every setting is also an environment variable of the same meaning,
//! so a program started with variables alone works as before.
//!
//! The file is `$WORKROOM_CONFIG`, else `$XDG_CONFIG_HOME/workroom/config.toml`, else
//! `~/.config/workroom/config.toml`. It is TOML with plain values only: strings, and a whole number for the port.
//! It holds no secrets: the page's password is kept apart (`password.rs`).
//!
//! A project can have settings of its own, which an agent working on that project runs with in place of the ones above.
//! They are in the same file, under the project's folder, and only for which agent program runs, what an agent can reach
//! and the rules:
//!
//!   [projects."/srv/work/game"]
//!   agent.egress = "api.anthropic.com:443,apis.roblox.com:443"
//!   rules.commands = "allow"
//!
//! A project whose `agent.kind` differs from the one every project gets runs that kind's program as it is found on
//! PATH, with that kind's sign-in file and network list, unless the project sets its own network list: the program,
//! sign-in and network settings above are for the kind they were set for.
//!
//! `agent.kinds` names more kinds a person may choose for one task, in place of the kind its project runs. Such a task
//! runs that kind's program as it is found on PATH, with that kind's sign-in and network list, and its project's
//! tool folders, folders shown and rules.
//!
//!   workroom config path | list | get KEY | set KEY VALUE | unset KEY
//!   workroom config project DIR list | get KEY | set KEY VALUE | unset KEY

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agent::entry::AgentEntry;
use agent::kinds::AgentKind;

use toml_edit::{value, DocumentMut, Item, Table};

/// Every setting: its key in the file, the environment variable that wins over it, and what it is.
pub const KEYS: [(&str, &str, &str); 15] = [
    (
        "home",
        "WORKROOM_HOME",
        "the data folder (default ~/.local/share/workroom)",
    ),
    (
        "host",
        "WORKROOM_HOST",
        "the address the page listens on (default 127.0.0.1); any other asks browsers for a page password",
    ),
    (
        "port",
        "WORKROOM_PORT",
        "the port of the page (default 7480)",
    ),
    (
        "agent.kind",
        "WORKROOM_AGENT_KIND",
        "which agent program runs: claude, antigravity, copilot or acp (default claude)",
    ),
    (
        "agent.kinds",
        "WORKROOM_AGENT_KINDS",
        "more agent programs a person may choose for a task, in place of agent.kind: claude, antigravity, copilot, split at commas (default none)",
    ),
    (
        "agent.program",
        "WORKROOM_AGENT_PROGRAM",
        "the agent program (default: the kind's program found on PATH: claude, agy or copilot)",
    ),
    (
        "agent.args",
        "WORKROOM_AGENT_ARGS",
        "for an ACP agent, the words that start its ACP mode, split at spaces (default: the kind's, such as `acp`)",
    ),
    (
        "agent.login_file",
        "WORKROOM_AGENT_LOGIN_FILE",
        "its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json, when it is there)",
    ),
    (
        "agent.egress",
        "WORKROOM_AGENT_EGRESS",
        "the places an agent may reach, host:port,... (default: the kind's, api.anthropic.com:443 for claude; empty: none)",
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
        "rules.read_commands",
        "WORKROOM_RULES_READ_COMMANDS",
        "a command that only lists, reads or searches files (ls, cat, grep and the like): allow, or ask as rules.commands says (default allow)",
    ),
    (
        "rules.other_tools",
        "WORKROOM_RULES_OTHER_TOOLS",
        "when an agent asks to use another tool: allow, ask or deny (default ask)",
    ),
];

/// Settings with a few words to choose from, as the page offers them. The empty word is the default.
pub const CHOICES: [(&str, &[&str]); 5] = [
    ("agent.kind", &["claude", "antigravity", "copilot", "acp"]),
    ("rules.edits", &["allow", "ask", "deny"]),
    ("rules.commands", &["allow", "ask", "deny"]),
    ("rules.read_commands", &["allow", "ask"]),
    ("rules.other_tools", &["allow", "ask", "deny"]),
];

/// Settings that change what an agent can reach, run or do without asking. Setting one shows "Before you start"
/// again.
pub const WIDENING: [&str; 12] = [
    "agent.kind",
    "agent.kinds",
    "agent.program",
    "agent.args",
    "agent.login_file",
    "agent.egress",
    "agent.tools",
    "agent.extra_ro",
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
];

/// Settings a project can have of its own. Each takes the place of the setting of the same name for an agent that works
/// on that project. The rest (the data folder, the port, the agent program and its sign-in) are the same for every
/// project; a project that runs another kind of agent gets that kind's program and sign-in as they are found.
pub const PROJECT_KEYS: [&str; 8] = [
    "agent.kind",
    "agent.egress",
    "agent.tools",
    "agent.extra_ro",
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
];

/// What is set for one kind of agent program, and not taken by a project that runs another kind.
const FOLLOW_THE_KIND: [&str; 4] = [
    "WORKROOM_AGENT_PROGRAM",
    "WORKROOM_AGENT_ARGS",
    "WORKROOM_AGENT_LOGIN_FILE",
    "WORKROOM_AGENT_EGRESS",
];

/// The table of the file that holds the projects' own settings, one table per project folder.
const PROJECTS: &str = "projects";

/// Settings whose empty value means the default, not none.
const EMPTY_IS_DEFAULT: [&str; 9] = [
    "agent.kind",
    "home",
    "host",
    "port",
    "agent.program",
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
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

/// Settings that earlier versions had and this one no longer has. A file that still holds one is read, and the line
/// does nothing: what it set is gone from the program, so no default is quietly taken in its place. Setting one again
/// is refused like any key this program does not know.
pub const RETIRED: [&str; 1] = ["rules.finish_unreviewed"];

/// A file with a key this program does not know, or a value that is not plain, is refused as a whole: a typo
/// must not quietly leave a setting at its default.
fn check_doc(doc: &DocumentMut, path: &Path) -> Result<(), String> {
    let known = |k: &str| KEYS.iter().any(|(key, _, _)| *key == k) || RETIRED.contains(&k);
    for (name, item) in doc.iter() {
        if name == PROJECTS {
            check_projects(item, path)?;
        } else if let Some(table) = item.as_table_like() {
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

/// `[projects."DIR"]` tables: each named by an absolute folder, each with only the settings a project can have.
fn check_projects(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let projects = item.as_table_like().ok_or(format!(
        "{at}: {PROJECTS} is a table of project folders, as [{PROJECTS}.\"/path/to/project\"]"
    ))?;
    for (dir, item) in projects.iter() {
        if !dir.starts_with('/') {
            return Err(format!(
                "{at}: [{PROJECTS}.\"{dir}\"] must name a project by its absolute folder"
            ));
        }
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{PROJECTS}.\"{dir}\"] must be a table of settings"
        ))?;
        for (group, item) in table.iter() {
            let inner = item.as_table_like().ok_or(format!(
                "{at}: {group} in [{PROJECTS}.\"{dir}\"] is not a setting a project can have ({})",
                PROJECT_KEYS.join(", ")
            ))?;
            for (name, item) in inner.iter() {
                let key = format!("{group}.{name}");
                if RETIRED.contains(&key.as_str()) {
                    continue;
                }
                if !PROJECT_KEYS.contains(&key.as_str()) {
                    return Err(format!(
                        "{at}: {key} in [{PROJECTS}.\"{dir}\"] is not a setting a project can have ({})",
                        PROJECT_KEYS.join(", ")
                    ));
                }
                if item.as_str().is_none() {
                    return Err(format!(
                        "{at}: {key} in [{PROJECTS}.\"{dir}\"] must be a string in quotes"
                    ));
                }
            }
        }
    }
    Ok(())
}

fn project_table<'a>(doc: &'a DocumentMut, dir: &str) -> Option<&'a dyn toml_edit::TableLike> {
    doc.get(PROJECTS)?
        .as_table_like()?
        .get(dir)?
        .as_table_like()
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

    /// The project folders that have settings of their own, in the file's order.
    pub fn project_dirs(&self) -> Vec<String> {
        self.doc
            .get(PROJECTS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A project's own value of a setting, from the file. Empty, for a setting whose empty value means the default,
    /// is no value of its own.
    pub fn project_value(&self, dir: &str, key: &str) -> Option<String> {
        let (group, name) = key.split_once('.')?;
        project_table(&self.doc, dir)?
            .get(group)?
            .as_table_like()?
            .get(name)
            .and_then(plain)
            .filter(|v| !v.is_empty() || !EMPTY_IS_DEFAULT.contains(&key))
    }

    /// The settings a project has of its own, `(key, value)` in the order of `PROJECT_KEYS`.
    pub fn project_values(&self, dir: &str) -> Vec<(&'static str, String)> {
        PROJECT_KEYS
            .iter()
            .filter_map(|k| self.project_value(dir, k).map(|v| (*k, v)))
            .collect()
    }

    /// Look a setting up by its variable's name for an agent that works on the project in `dir`: the project's own
    /// value, else what `fallback` finds (the environment, then the file, for [`Settings::var`]).
    pub fn project_var_with(
        &self,
        dir: &str,
        name: &str,
        fallback: &dyn Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let own = key_of_env(name)
            .filter(|k| PROJECT_KEYS.contains(k))
            .and_then(|k| self.project_value(dir, k));
        if own.is_some() {
            return own;
        }
        // The program, its words, its sign-in and its network list are set for one kind of agent. A project that runs
        // another kind gets that kind's own, unless it sets them itself.
        if FOLLOW_THE_KIND.contains(&name) {
            let kind =
                |v: Option<String>| v.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
            let mine = kind(self.project_value(dir, "agent.kind"));
            let every = kind(fallback("WORKROOM_AGENT_KIND")).unwrap_or_else(|| "claude".into());
            if mine.is_some_and(|m| m != every) {
                return None;
            }
        }
        fallback(name)
    }

    /// [`Settings::project_var_with`], behind the environment and the file.
    pub fn project_var(&self, dir: &str, name: &str) -> Option<String> {
        self.project_var_with(dir, name, &|n| self.var(n))
    }

    /// Change a project's own value of a setting, or take it out. A project left with no settings of its own is taken
    /// out of the file.
    pub(crate) fn put_project(&mut self, dir: &str, key: &str, new: Option<&str>) {
        let Some((group, name)) = key.split_once('.') else {
            return;
        };
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(PROJECTS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(PROJECTS, Item::Table(t));
        }
        let Some(projects) = root.get_mut(PROJECTS).and_then(Item::as_table_like_mut) else {
            return;
        };
        if new.is_some() && !projects.contains_key(dir) {
            projects.insert(dir, Item::Table(Table::new()));
        }
        let Some(project) = projects.get_mut(dir).and_then(Item::as_table_like_mut) else {
            return;
        };
        if new.is_some() && !project.contains_key(group) {
            // Written as `agent.egress = ...` under the project's header, as the same key reads at the top.
            let mut t = Table::new();
            t.set_dotted(true);
            project.insert(group, Item::Table(t));
        }
        if let Some(inner) = project.get_mut(group).and_then(Item::as_table_like_mut) {
            match new {
                Some(v) => {
                    inner.insert(name, value(v));
                }
                None => {
                    inner.remove(name);
                }
            }
            if inner.is_empty() {
                project.remove(group);
            }
        }
        if project.is_empty() {
            projects.remove(dir);
        }
        if projects.is_empty() {
            root.remove(PROJECTS);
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
        parse_host(&h).map_err(|why| format!("host: {why}"))?;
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
    let global = |name: &str| match key_of_env(name) {
        Some(key) => pick(key),
        None => env(name),
    };
    agent::entry::agent_from_lookup(user_home.as_deref(), &home, &global)?;
    for dir in settings.project_dirs() {
        agent::entry::agent_from_lookup(user_home.as_deref(), &home, &|name| {
            settings.project_var_with(&dir, name, &global)
        })
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
    }
    agents_to_choose(user_home.as_deref(), &home, &global, settings, &|program| {
        agent::entry::find_program(program).is_some()
    })?;
    Ok(())
}

/// Every agent as the settings say: the one every project has, each project's own, and what each project sets of its
/// own. Workroom reads them when it starts and again whenever the settings file changes, so a change is used from the
/// next turn of an agent without a restart.
#[derive(Debug, Clone)]
pub struct Agents {
    pub every: AgentEntry,
    pub projects: BTreeMap<String, AgentEntry>,
    pub own: BTreeMap<String, Vec<(&'static str, String)>>,
    /// The agents a person may choose for a task in place of the one its project runs (`agent.kinds`).
    pub choices: TaskAgents,
    /// What `agent.kinds` names that is left out because its program is not found, in words for the person.
    pub left_out: Vec<String>,
}

impl Agents {
    pub fn of(
        settings: &Settings,
        user_home: Option<&Path>,
        data: &Path,
    ) -> Result<Agents, String> {
        let every = agent::entry::agent_from_lookup(user_home, data, &|name| settings.var(name))?;
        let projects = project_agents(settings, user_home, data)?;
        let own = settings
            .project_dirs()
            .into_iter()
            .map(|dir| {
                let values = settings.project_values(&dir);
                (dir, values)
            })
            .collect();
        let (choices, left_out) = task_agents(settings, user_home, data)?;
        Ok(Agents {
            every,
            projects,
            own,
            choices,
            left_out,
        })
    }

    /// The agents a person may choose for a task on the project in `dir`: the one the project runs first, then the
    /// others `agent.kinds` names, each built with the project's settings.
    pub fn offered(&self, dir: &str) -> Vec<&AgentEntry> {
        let key = if self.projects.contains_key(dir) {
            dir
        } else {
            ""
        };
        let mut out = vec![self.for_dir(dir)];
        out.extend(
            self.choices
                .iter()
                .filter(|((d, _), _)| d == key)
                .map(|(_, a)| a),
        );
        out
    }

    /// The agent of the kind named by its word, as offered for a task on the project in `dir`. The empty word is the
    /// project's own.
    pub fn of_kind(&self, dir: &str, kind: &str) -> Option<&AgentEntry> {
        if kind.is_empty() {
            return Some(self.for_dir(dir));
        }
        self.offered(dir)
            .into_iter()
            .find(|a| a.kind.word() == kind)
    }

    /// The agent for work on the project in `dir`: with the project's own settings, when it has some.
    pub fn for_dir(&self, dir: &str) -> &AgentEntry {
        self.projects.get(dir).unwrap_or(&self.every)
    }
}

/// The agent for each project that has settings of its own, as `start` runs it: the project's values in place of the
/// ones every other project gets.
pub fn project_agents(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Result<BTreeMap<String, AgentEntry>, String> {
    let mut out = BTreeMap::new();
    for dir in settings.project_dirs() {
        let agent = agent::entry::agent_from_lookup(user_home, data, &|name| {
            settings.project_var(&dir, name)
        })
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
        out.insert(dir, agent);
    }
    Ok(out)
}

/// The kinds a person may choose for a task besides the one its project runs (`agent.kinds`), each once. `acp` is not
/// one: it needs a program of its own, which is set for `agent.kind` only.
pub fn other_kinds(every: &dyn Fn(&str) -> Option<String>) -> Result<Vec<AgentKind>, String> {
    let mut out = Vec::new();
    for word in every("WORKROOM_AGENT_KINDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        let kind = AgentKind::parse(Some(word)).map_err(|why| format!("agent.kinds: {why}"))?;
        if kind == AgentKind::Acp {
            return Err(
                "agent.kinds: acp needs a program of its own, so it can only be agent.kind".into(),
            );
        }
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    Ok(out)
}

/// The value of a setting for an agent of `kind` chosen for a task, where `base` gives the values of the agent its
/// project runs and `every` those of every project. The program, its words, its sign-in and its network list are set
/// for one kind of agent: another kind takes none of them, so it gets that kind's own, unless the settings of every
/// project are for that kind. The rest (tool folders, folders shown, rules) are the project's, whichever kind runs.
pub fn value_for_kind(
    kind: AgentKind,
    name: &str,
    base: &dyn Fn(&str) -> Option<String>,
    every: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    if name == "WORKROOM_AGENT_KIND" {
        return Some(kind.word().into());
    }
    if FOLLOW_THE_KIND.contains(&name) {
        let of = |var: &dyn Fn(&str) -> Option<String>| {
            AgentKind::parse(var("WORKROOM_AGENT_KIND").as_deref()).ok()
        };
        return if of(base) == Some(kind) {
            base(name)
        } else if of(every) == Some(kind) {
            every(name)
        } else {
            None
        };
    }
    base(name)
}

/// The agents a person may choose for a task in place of the one its project runs: by the project's folder (`""` for
/// the projects with no settings of their own), then the kind's word. A kind the project runs anyway is not in it.
pub type TaskAgents = BTreeMap<(String, &'static str), AgentEntry>;

/// The agents a person may choose for a task, and what `agent.kinds` names that is left out: a kind whose program is not
/// found (`found` says whether one is), with words for the person. A missing program does not stop the start: its kind
/// is simply not offered, nor named in "Before you start", until it is installed and Workroom starts again. Any other
/// fault in the settings of a kind still does.
fn agents_to_choose(
    user_home: Option<&Path>,
    data: &Path,
    every: &dyn Fn(&str) -> Option<String>,
    settings: &Settings,
    found: &dyn Fn(&str) -> bool,
) -> Result<(TaskAgents, Vec<String>), String> {
    let kinds = other_kinds(every)?;
    let mut out = BTreeMap::new();
    let mut left_out: Vec<String> = Vec::new();
    if kinds.is_empty() {
        return Ok((out, left_out));
    }
    let mut dirs = vec![String::new()];
    dirs.extend(settings.project_dirs());
    for dir in dirs {
        let base = |name: &str| {
            if dir.is_empty() {
                every(name)
            } else {
                settings.project_var_with(&dir, name, every)
            }
        };
        let own = AgentKind::parse(base("WORKROOM_AGENT_KIND").as_deref())?;
        for kind in kinds.iter().copied().filter(|k| *k != own) {
            let lookup = |name: &str| value_for_kind(kind, name, &base, every);
            let program = lookup("WORKROOM_AGENT_PROGRAM")
                .filter(|p| !p.is_empty())
                .or_else(|| kind.program().map(str::to_string))
                .unwrap_or_default();
            if !found(&program) {
                let why = format!(
                    "agent.kinds names {}, but its program `{program}` was not found: tasks are not offered {} until \
                     it is installed and Workroom starts again",
                    kind.word(),
                    kind.name()
                );
                if !left_out.contains(&why) {
                    left_out.push(why);
                }
                continue;
            }
            let agent =
                agent::entry::agent_from_lookup(user_home, data, &lookup).map_err(|why| {
                    let place = if dir.is_empty() {
                        String::new()
                    } else {
                        format!(" in the settings of the project {dir}")
                    };
                    format!("agent.kinds names {}{place}: {why}", kind.word())
                })?;
            out.insert((dir.clone(), kind.word()), agent);
        }
    }
    Ok((out, left_out))
}

/// The agents a person may choose for a task, as `start` runs them, and the words for each kind left out because its
/// program is not found.
pub fn task_agents(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Result<(TaskAgents, Vec<String>), String> {
    agents_to_choose(
        user_home,
        data,
        &|name| settings.var(name),
        settings,
        &|program| agent::entry::find_program(program).is_some(),
    )
}

fn usage() -> ExitCode {
    eprintln!("usage: workroom config path | list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("settings:");
    for (key, var, what) in KEYS {
        eprintln!("  {key:<18} {what}\n  {:<18} (environment: {var})", "");
    }
    eprintln!(
        "a project's own settings, used in place of these for its agents: {}",
        PROJECT_KEYS.join(", ")
    );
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
        ["project", dir, rest @ ..] => project_main(&mut settings, dir, rest),
        ["set", key, v] if known(key) => change(&mut settings, key, Some(v)),
        ["unset", key] if known(key) => change(&mut settings, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!("workroom config: there is no setting {key}");
            usage()
        }
        _ => usage(),
    }
}

/// A project folder as the program keeps it: its real path, when it is there.
pub fn project_dir(dir: &str) -> Result<String, String> {
    let path = Path::new(dir);
    if !path.is_absolute() {
        return Err(format!(
            "a project is named by its absolute folder (got {dir})"
        ));
    }
    Ok(std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned())
}

/// `workroom config project DIR ...`.
fn project_main(settings: &mut Settings, dir: &str, words: &[&str]) -> ExitCode {
    let dir = match project_dir(dir) {
        Ok(d) => d,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::from(2);
        }
    };
    let known = |key: &str| PROJECT_KEYS.contains(&key);
    match words {
        ["list"] => {
            for key in PROJECT_KEYS {
                match settings.project_value(&dir, key) {
                    Some(v) => println!("{key} = {}", shown(&v)),
                    None => {
                        let every = settings.get(key).map(|(v, _)| shown(&v));
                        println!(
                            "{key}   (not set: as every project, {})",
                            every.unwrap_or_else(|| "the default".into())
                        )
                    }
                }
            }
            ExitCode::SUCCESS
        }
        ["get", key] if known(key) => match settings.project_value(&dir, key) {
            Some(v) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", key, v] if known(key) => change_project(settings, &dir, key, Some(v)),
        ["unset", key] if known(key) => change_project(settings, &dir, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!(
                "workroom config: {key} is not a setting a project can have ({})",
                PROJECT_KEYS.join(", ")
            );
            usage()
        }
        _ => usage(),
    }
}

/// What a running Workroom does with a saved change of what agents run with.
const LIVE_NOTE: &str = "A running Workroom uses it from the next turn of an agent, with no restart. If it lets agents \
                         do more than you accepted, \"Before you start\" will ask you again first.";

fn change_project(settings: &mut Settings, dir: &str, key: &str, new: Option<&str>) -> ExitCode {
    settings.put_project(dir, key, new);
    if let Err(why) = check_all(settings, None) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match new {
                Some(v) => println!(
                    "{key} = {} for the project {dir}, in {}",
                    shown(v),
                    path.display()
                ),
                None => println!("{key} of the project {dir} removed from {}", path.display()),
            }
            println!("{LIVE_NOTE}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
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
            if ["home", "host", "port"].contains(&key) {
                println!("A running Workroom uses it from its next start.");
            } else {
                println!("{LIVE_NOTE}");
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
    fn a_retired_setting_is_read_past_and_does_nothing() {
        let s = from(
            "[rules]\nfinish_unreviewed = \"deny\"\n\n[projects.\"/srv/p\"]\nrules.finish_unreviewed = \"deny\"\n",
        )
        .unwrap();
        assert_eq!(s.file_value("rules.edits"), None);
        assert!(!KEYS.iter().any(|(k, _, _)| RETIRED.contains(k)));
        assert!(!PROJECT_KEYS.iter().any(|k| RETIRED.contains(k)));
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
    fn host_is_an_address() {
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
    }

    #[test]
    fn a_project_has_settings_of_its_own_in_place_of_the_others() {
        let s = from(
            "[rules]\ncommands = \"deny\"\n[agent]\ntools = \"/opt/node\"\n\n\
             [projects.\"/srv/game\"]\nagent.egress = \"api.anthropic.com:443,apis.roblox.com:443\"\n\
             rules.commands = \"allow\"\nrules.edits = \"\"\n",
        )
        .unwrap();
        assert_eq!(s.project_dirs(), vec!["/srv/game".to_string()]);
        assert_eq!(
            s.project_values("/srv/game"),
            vec![
                (
                    "agent.egress",
                    "api.anthropic.com:443,apis.roblox.com:443".to_string()
                ),
                ("rules.commands", "allow".to_string()),
            ],
            "an empty rule is no rule of its own"
        );
        let file = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let var = |dir: &str, n: &str| s.project_var_with(dir, n, &file);
        assert_eq!(
            var("/srv/game", "WORKROOM_RULES_COMMANDS").as_deref(),
            Some("allow")
        );
        assert_eq!(
            var("/srv/other", "WORKROOM_RULES_COMMANDS").as_deref(),
            Some("deny")
        );
        assert_eq!(
            var("/srv/game", "WORKROOM_AGENT_TOOLS").as_deref(),
            Some("/opt/node"),
            "what a project does not set is as every project has it"
        );
        assert_eq!(var("/srv/game", "WORKROOM_RULES_EDITS"), None);
    }

    #[test]
    fn a_project_that_runs_another_kind_of_agent_gets_that_kinds_program_and_places() {
        let s = from(
            "[agent]\nprogram = \"/opt/claude/bin/claude\"\negress = \"api.anthropic.com:443\"\n\
             login_file = \"/srv/me/.claude/.credentials.json\"\n\n\
             [projects.\"/srv/game\"]\nagent.kind = \"copilot\"\n\n\
             [projects.\"/srv/web\"]\nagent.kind = \"antigravity\"\nagent.egress = \"daily-cloudcode-pa.googleapis.com:443\"\n\n\
             [projects.\"/srv/same\"]\nagent.kind = \"claude\"\n",
        )
        .unwrap();
        let file = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let var = |dir: &str, n: &str| s.project_var_with(dir, n, &file);
        for name in [
            "WORKROOM_AGENT_PROGRAM",
            "WORKROOM_AGENT_LOGIN_FILE",
            "WORKROOM_AGENT_EGRESS",
        ] {
            assert_eq!(
                var("/srv/game", name),
                None,
                "{name} is set for Claude Code"
            );
            assert!(var("/srv/same", name).is_some(), "{name} for the same kind");
        }
        assert_eq!(
            var("/srv/game", "WORKROOM_AGENT_KIND").as_deref(),
            Some("copilot")
        );
        assert_eq!(
            var("/srv/web", "WORKROOM_AGENT_EGRESS").as_deref(),
            Some("daily-cloudcode-pa.googleapis.com:443"),
            "a project's own network list is its own, whatever its kind"
        );
        assert_eq!(
            var("/srv/other", "WORKROOM_AGENT_PROGRAM").as_deref(),
            Some("/opt/claude/bin/claude")
        );
    }

    #[test]
    fn another_kind_chosen_for_a_task_gets_that_kinds_places_and_the_projects_rules() {
        let s = from(
            "[agent]\nprogram = \"/opt/claude/bin/claude\"\negress = \"api.anthropic.com:443\"\n\
             login_file = \"/srv/me/sign-in.json\"\ntools = \"/opt/node\"\n\
             kinds = \"copilot, antigravity,copilot\"\n\n\
             [projects.\"/srv/game\"]\nagent.egress = \"api.anthropic.com:443,apis.roblox.com:443\"\n\
             rules.commands = \"allow\"\n\n\
             [projects.\"/srv/web\"]\nagent.kind = \"copilot\"\nagent.egress = \"api.githubcopilot.com:443\"\n",
        )
        .unwrap();
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        assert_eq!(
            other_kinds(&every).unwrap(),
            vec![AgentKind::Copilot, AgentKind::Antigravity],
            "each kind once, in the order given"
        );
        let game = |n: &str| s.project_var_with("/srv/game", n, &every);
        let as_copilot = |n: &str| value_for_kind(AgentKind::Copilot, n, &game, &every);
        assert_eq!(
            as_copilot("WORKROOM_AGENT_KIND").as_deref(),
            Some("copilot")
        );
        for name in [
            "WORKROOM_AGENT_PROGRAM",
            "WORKROOM_AGENT_LOGIN_FILE",
            "WORKROOM_AGENT_EGRESS",
            "WORKROOM_AGENT_ARGS",
        ] {
            assert_eq!(
                as_copilot(name),
                None,
                "{name} is set for Claude Code: Copilot gets its own, not Claude's sign-in or places"
            );
        }
        assert_eq!(
            as_copilot("WORKROOM_RULES_COMMANDS").as_deref(),
            Some("allow"),
            "the project's rules hold whichever kind runs"
        );
        assert_eq!(
            as_copilot("WORKROOM_AGENT_TOOLS").as_deref(),
            Some("/opt/node")
        );
        // A project that runs Copilot, with a task that chooses Claude Code: Claude's settings of every project are
        // for it, the project's network list (set for Copilot) is not.
        let web = |n: &str| s.project_var_with("/srv/web", n, &every);
        let as_claude = |n: &str| value_for_kind(AgentKind::Claude, n, &web, &every);
        assert_eq!(
            as_claude("WORKROOM_AGENT_EGRESS").as_deref(),
            Some("api.anthropic.com:443")
        );
        assert_eq!(
            as_claude("WORKROOM_AGENT_LOGIN_FILE").as_deref(),
            Some("/srv/me/sign-in.json")
        );
        // The kind a project runs anyway is its own, as before.
        let same = |n: &str| value_for_kind(AgentKind::Copilot, n, &web, &every);
        assert_eq!(
            same("WORKROOM_AGENT_EGRESS").as_deref(),
            Some("api.githubcopilot.com:443")
        );
        for bad in ["acp", "gemini"] {
            let only = |n: &str| (n == "WORKROOM_AGENT_KINDS").then(|| bad.to_string());
            assert!(other_kinds(&only).is_err(), "{bad} is refused");
        }
    }

    #[test]
    fn a_kind_whose_program_is_not_found_is_left_out_with_words_not_a_failure() {
        let s = from(
            "[agent]\nkinds = \"copilot\"\n\n[projects.\"/srv/game\"]\nrules.commands = \"allow\"\n",
        )
        .unwrap();
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let asked = std::cell::RefCell::new(Vec::new());
        let (agents, left_out) = agents_to_choose(None, Path::new("/srv/data"), &every, &s, &|p| {
            asked.borrow_mut().push(p.to_string());
            false
        })
        .unwrap();
        assert!(agents.is_empty(), "nothing is offered without its program");
        assert_eq!(
            asked.borrow().as_slice(),
            ["copilot", "copilot"],
            "the kind's program is looked for, for every project and for each with settings of its own"
        );
        assert_eq!(
            left_out.len(),
            1,
            "said once, not for each project: {left_out:?}"
        );
        assert!(
            left_out[0].contains("copilot") && left_out[0].contains("not found"),
            "{left_out:?}"
        );
        let wrong = |n: &str| (n == "WORKROOM_AGENT_KINDS").then(|| "acp".to_string());
        assert!(
            agents_to_choose(None, Path::new("/srv/data"), &wrong, &s, &|_| false).is_err(),
            "a fault in the settings themselves still stops the start"
        );
    }

    #[test]
    fn a_project_setting_is_written_under_the_project_and_taken_out_with_it() {
        let mut s = from("# mine\nport = 7500\n").unwrap();
        s.put_project("/srv/game", "agent.egress", Some("apis.roblox.com:443"));
        s.put_project("/srv/game", "rules.commands", Some("allow"));
        let text = s.doc.to_string();
        assert!(
            text.contains(
                "[projects.\"/srv/game\"]\nagent.egress = \"apis.roblox.com:443\"\nrules.commands = \"allow\"\n"
            ) && !text.contains("[projects]\n")
                && text.contains("# mine"),
            "{text}"
        );
        let again = from(&text).unwrap();
        assert_eq!(
            again
                .project_value("/srv/game", "rules.commands")
                .as_deref(),
            Some("allow")
        );
        s.put_project("/srv/game", "agent.egress", None);
        s.put_project("/srv/game", "rules.commands", None);
        let text = s.doc.to_string();
        assert!(
            !text.contains("projects") && text.contains("port = 7500"),
            "{text}"
        );
        s.put_project("/srv/none", "rules.edits", None);
        assert!(!s.doc.to_string().contains("projects"));
    }

    #[test]
    fn a_project_table_with_a_setting_it_cannot_have_refuses_the_whole_file() {
        for (text, says) in [
            (
                "[projects.\"/srv/g\"]\nagent.program = \"/bin/sh\"\n",
                "agent.program in",
            ),
            ("[projects.\"/srv/g\"]\nhome = \"/x\"\n", "home in"),
            (
                "[projects.\"/srv/g\"]\nrules.comands = \"allow\"\n",
                "rules.comands in",
            ),
            (
                "[projects.\"srv/g\"]\nrules.edits = \"allow\"\n",
                "absolute folder",
            ),
            (
                "[projects.\"/srv/g\"]\nrules.edits = 1\n",
                "must be a string",
            ),
            ("projects = \"/srv/g\"\n", "table of project folders"),
        ] {
            let e = from(text).unwrap_err();
            assert!(e.contains(says), "{text}: {e}");
        }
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
        for k in PROJECT_KEYS {
            assert!(WIDENING.contains(&k), "a project's own setting widens: {k}");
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
            env_of_key("rules.read_commands"),
            Some(agent::rules::READ_COMMANDS_VAR)
        );
    }
}
