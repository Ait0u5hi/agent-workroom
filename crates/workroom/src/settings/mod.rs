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
//! An account is a login a person already has: an agent program with the folder that program keeps one login in
//! (`agent::accounts`). Each is a table of the same file, named by a short id:
//!
//!   [accounts.work]
//!   kind = "claude"
//!   label = "Work plan"
//!   login_dir = "~/.claude-work"
//!
//! Each kind's own default login is an account without being written, named by the kind's word. `agent.kinds` names
//! accounts by their id beside kinds, and a task chosen to run as one runs that kind's program with that account's
//! sign-in file. An account with `base_url` and `model` in place of `login_dir` is a local-model account
//! (`agent::server`): a model server of the person's own, no sign-in, and no key. An account with `api` (a
//! provider known by name, such as `anthropic`), or with `base_url` and `key_header` (a gateway of the person's
//! own), is a key account: the key itself is never in this file (`keys.rs`). The tables are made from the page
//! (`/api/accounts`) or in a text editor; `workroom config` reads and checks them, changes the keys of one that is
//! there already, one at a time, and keeps an account's key outside the file, read from standard input so that it
//! is in no command line:
//!
//!   workroom config account ID list | get KEY | set KEY VALUE | unset KEY
//!   workroom config account ID key | key remove | key status
//!
//!   workroom config path | list | get KEY | set KEY VALUE | unset KEY
//!   workroom config project DIR list | get KEY | set KEY VALUE | unset KEY
//!
//! A tool is an MCP server of this machine (`agent::mcp`), a table named by a short id: a program that runs in
//! the agent's sandbox (`command`, with `args` and `env`), or a remote server over HTTPS (`url`). A named agent's
//! file names the tools it uses by their ids; an agent that names none is given none. The tables hold no key,
//! token or password: there is no place for one, and a value that looks like one is refused.
//!
//!   [mcp.docs]
//!   command = "/opt/mcp/docs-server"
//!   args = ["--root", "/srv/docs"]
//!   env = { DOCS_LANG = "en" }
//!
//!   [mcp.search]
//!   url = "https://mcp.example.com/mcp"
//!
//! A project belongs to one organization (`orgs.rs`): `org = "ID"` in the project's table, the built-in one when
//! the key is not there. It is the one thing of an organization that is a machine setting, because a project is
//! named by its folder on this machine.
//!
//!   [projects."/srv/work/letter"]
//!   org = "newsroom"
//!
//!   workroom config project DIR get org | set org ID | unset org
//!   workroom config orgs
//!
//! A project may name the workflow its new tasks get (`workflows/`), one of its organization's:
//! `workflow = "ID"` in the same table. Without it they get the organization's `default.yaml`, or the built-in
//! workflow. Like `org`, it changes nothing an agent can reach or do.
//!
//!   workroom config project DIR get workflow | set workflow ID | unset workflow
//!   workroom config workflows
//!
//! Work that starts by itself is the machine's to allow (`engine/intake.rs`). `intake.schedules = "on"` lets the
//! schedules written in workflow files fire, and a project carries the word such a schedule names it by
//! (`intake = "WORD"` in the project's table), since a workflow file holds no folder. A webhook is a table,
//! `[hooks.ID]` with `project`, `workflow`, `org` and `title`; its key is not here but in the data folder
//! (`hooks.rs`). `intake.hooks_start = "run"` lets an item a webhook made run its first step without the person.
//!
//!   [intake]
//!   schedules = "on"
//!
//!   [hooks.inbox]
//!   project = "/srv/work/letter"
//!   workflow = "triage"
//!
//!   workroom config project DIR get intake | set intake WORD | unset intake
//!   workroom config schedules
//!   workroom config hooks

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod file;
pub use file::*;

mod table;
pub use table::*;

use crate::budgets::{Budget, BudgetText, BUDGETS, BUDGET_KEYS};
use agent::accounts::Account;
use agent::entry::AgentEntry;
use agent::kinds::AgentKind;
use agent::mcp::McpServer;

use toml_edit::{value, Array, DocumentMut, InlineTable, Item, Table};

// The parts of the module, whose items are named as the module's own.
mod agents;
pub use agents::*;
mod cli;
pub use cli::*;
mod named;
mod projects;

/// What new work runs as when nobody chooses ([`Agents::default_word`]): the agent every project runs, or one that
/// `agent.kinds` offers. It widens nothing (each one it may name is offered already, and "Before you start" lists
/// them), so it does not ask again; it only says which of them a task gets when its form, webhook or schedule names
/// none. A person with a paid sign-in and a model server of their own picks which one runs by default here.
pub const AGENT_DEFAULT: &str = "agent.default";

/// Which agents an agent at work may send a message to (`engine::messages`): those of every other item of its
/// project (`project`, the default), of its item's family only (`family`), or none (`off`). A message from one agent
/// can start another's turn, so this is one of the settings that ask "Before you start" again.
pub const MESSAGES_REACH: &str = "messages.reach";

/// The accounts an item moves along, in order, when its account reaches its usage limit ([`Settings::fallback`],
/// `engine::rest`). None by default: an item waits for its own account's reset.
pub const FALLBACK: &str = "agent.fallback";

/// How long a turn may go without a line from its agent program before it is ended ([`Settings::quiet_secs`]).
pub const QUIET_MINUTES: &str = "agent.quiet_minutes";

/// How long an agent's program is kept, held still, after its turn, so that the next turn in the same task goes on in
/// it instead of starting the sandbox's program again ([`Settings::warm_secs`], `engine::warm`). 0, the default: off.
pub const WARM_MINUTES: &str = "agent.warm_minutes";

/// How many daily backups of Workroom's own data are kept ([`Settings::backup_keep`], `backup.rs`); 0 makes none.
pub const BACKUP_KEEP: &str = "backup.keep";

/// Whether a task's first turn, and Update from the base, fetch the remote branch a project's base follows and say
/// when the base is behind it, with a button that brings it up to date (`engine::base_remote`): `on`, the default;
/// `update`, which brings the base up to date by itself first where that loses nothing (a fast-forward); or `off`. It reaches nothing an agent can
/// use, so it is not one a project has of its own (those are about its agents) and it asks nothing again.
pub const BASE_CHECK_REMOTE: &str = "base.check_remote";

/// Whether the schedules of workflow files fire. Off unless the person turns it on, on this machine: an
/// organization's folder that was copied here starts nothing by being here.
pub const INTAKE_SCHEDULES: &str = "intake.schedules";
/// Whether an item a webhook made runs its first step's actions by itself (`run`) or waits for the person
/// (`wait`, the default): what such an item holds was written outside.
pub const INTAKE_HOOKS_START: &str = "intake.hooks_start";

/// The table of the file that holds the projects' own settings, one table per project folder.
const PROJECTS: &str = "projects";

/// The organization a project belongs to: one more key of a project's table, `org = "ID"`. It is not one of
/// `PROJECT_KEYS`: it changes nothing an agent can reach or do, only which named agents and standing notes its
/// tasks are offered (`orgs.rs`). Without it a project is in the built-in organization.
pub const PROJECT_ORG: &str = "org";

/// The workflow a project's new tasks get: one more key of a project's table, `workflow = "ID"`, naming a
/// workflow of the project's organization (`workflows/`). Like `org` it is not one of `PROJECT_KEYS`. Without it
/// they get the organization's default.
pub const PROJECT_WORKFLOW: &str = "workflow";

/// The word a workflow's schedule names a project by: one more key of a project's table, `intake = "WORD"`. A
/// workflow file holds nothing of the machine, so it cannot name a folder: it names this word, and the settings
/// of each machine say which project carries it. Like `org` it is not one of `PROJECT_KEYS`.
pub const PROJECT_INTAKE: &str = "intake";

/// The table of the file that holds the webhooks, one table per hook id.
const HOOKS: &str = "hooks";

/// What a hook's table may hold: the project its items are made in (by its folder), the workflow they are put on
/// (else the one any new task of the project gets), the organization the person means (checked against the
/// project's, never used to choose), and a JSON pointer to an item's title in a request's body. No key is among
/// them: a hook's key is kept apart (`hooks.rs`).
pub const HOOK_KEYS: [&str; 4] = ["project", "workflow", "org", "title"];

/// The table of the file that holds the accounts, one table per account id.
const ACCOUNTS: &str = "accounts";

/// What an account's table may hold. `login_dir` is for a kind whose folder can be moved (claude, copilot).
/// `base_url` and `model` make a local-model account (`agent::server`), of Claude Code only. `api`, or `base_url`
/// with `key_header`, make a key account: where its key goes and in which header. The key itself is not among
/// them and is refused here ([`NOT_IN_THE_FILE`]). `context_tokens` is how many tokens a local-model account's
/// model takes: the one key that is written as a number.
pub const ACCOUNT_KEYS: [&str; 12] = [
    "kind",
    "label",
    "login_dir",
    "program",
    "base_url",
    "model",
    "api",
    "key_header",
    CONTEXT_TOKENS,
    "args",
    "egress",
    "login_file",
];

/// The words of [`FALLBACK`]: each account's id or kind word, blanks around it dropped.
fn fallback_words(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// A list of [`FALLBACK`] is names of accounts, none twice. One name alone is kept, so a list can be written one
/// name at a time (the page adds one with each Add), but moves nothing until a second is named: [`Settings::fallback`]
/// reads it as none. Whether each is an account of the file is looked at when an item moves: one that is not, or that
/// `agent.kinds` does not offer, is passed over.
fn fallback_ok(v: &str) -> Result<(), String> {
    let words = fallback_words(v);
    for (i, w) in words.iter().enumerate() {
        let slug = w.len() <= 64
            && w.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !slug {
            return Err(format!(
                "{w:?} is not the name of an account (lower-case letters, digits and dashes)"
            ));
        }
        if words[..i].contains(w) {
            return Err(format!("{w} is named twice"));
        }
    }
    Ok(())
}

/// The account key that says how many tokens the model takes. In the file it is a number; one in quotes is read too.
const CONTEXT_TOKENS: &str = "context_tokens";

/// Names a person might give a key in an account's table. Each is refused with where a key is kept instead.
const NOT_IN_THE_FILE: [&str; 6] = ["key", "api_key", "apikey", "token", "secret", "password"];

/// The table of the file that holds the tools (MCP servers), one table per id.
const MCP: &str = "mcp";

/// What a tool's table may hold: `command` with `args` (a list of words) and `env` (a table of plain values) for a
/// program in the sandbox, or `url` for a remote server. None of them is for a key or a header.
pub const MCP_KEYS: [&str; 4] = ["command", "args", "env", "url"];

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn key_of_env(var: &str) -> Option<&'static str> {
    SETTINGS.iter().find(|s| s.var == var).map(|s| s.key)
}

fn env_of_key(key: &str) -> Option<&'static str> {
    setting(key).map(|s| s.var)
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

    /// A value of the file as it is written there: a number plain (`7595`), a string in its quotes (`"none"`), and
    /// without the spaces and comment around it. None when the file does not set it.
    pub fn file_text(&self, key: &str) -> Option<String> {
        item_at(&self.doc, key).and_then(plain)?;
        let mut value = item_at(&self.doc, key)?.as_value()?.clone();
        value.decor_mut().clear();
        Some(value.to_string())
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

    /// Every setting in the order of `SETTINGS`, with what decided it. `flags` are the settings given on the command line
    /// (`--home`, `--port`), which win over everything else.
    pub fn resolve(&self, flags: &[(&'static str, String)]) -> Vec<Resolved> {
        SETTINGS
            .iter()
            .map(|Setting { key, .. }| {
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

    /// What new work runs as when nobody chooses (`agent.default`), trimmed; None when it names nothing.
    pub fn agent_default(&self) -> Option<String> {
        self.var("WORKROOM_AGENT_DEFAULT")
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
    }

    /// Are the schedules of workflow files on, on this machine?
    pub fn schedules_on(&self) -> bool {
        self.word(INTAKE_SCHEDULES) == Some("on")
    }

    /// The accounts of [`FALLBACK`], in order. A list the file check would refuse reads as none, and so does one
    /// name alone: there is no other account to go on with.
    pub fn fallback(&self) -> Vec<String> {
        match self.get(FALLBACK).map(|(v, _)| v) {
            Some(v) if fallback_ok(&v).is_ok() && fallback_words(&v).len() >= 2 => {
                fallback_words(&v)
            }
            _ => Vec::new(),
        }
    }

    /// Whether [`FALLBACK`] names one account alone: kept, but it moves nothing until a second is named.
    pub fn fallback_alone(&self) -> bool {
        self.get(FALLBACK)
            .is_some_and(|(v, _)| fallback_ok(&v).is_ok() && fallback_words(&v).len() == 1)
    }

    /// How many seconds a turn may go without a line from its agent program before it is ended, 0 for never
    /// ([`QUIET_MINUTES`]). A value the file check would refuse reads as the default.
    pub fn quiet_secs(&self) -> u64 {
        self.count(QUIET_MINUTES) * 60
    }

    /// How many seconds an agent's program is kept ready after its turn, 0 for not at all ([`WARM_MINUTES`]). A
    /// value the file check would refuse reads as the default.
    pub fn warm_secs(&self) -> u64 {
        self.count(WARM_MINUTES) * 60
    }

    /// How many daily backups to keep, 0 for none ([`BACKUP_KEEP`]). A value the file check would refuse reads as
    /// the default.
    pub fn backup_keep(&self) -> usize {
        self.count(BACKUP_KEEP) as usize
    }

    /// The number a [`Shape::Count`] setting is: a value the file check would refuse reads as its default.
    fn count(&self, key: &str) -> u64 {
        let v = self.get(key).map(|(v, _)| v);
        setting(key).map_or(0, |s| s.count_of(v.as_deref()))
    }

    /// The word a [`Shape::Word`] setting is, its default when it is not set; none for a word the file check would
    /// refuse.
    fn word(&self, key: &str) -> Option<&'static str> {
        let v = self.get(key).map(|(v, _)| v);
        setting(key).and_then(|s| s.word_of(v.as_deref()))
    }

    /// Which agents an agent may message: `project`, `goal`, `family` or `off` ([`MESSAGES_REACH`]). A word that is not one
    /// of them is refused where the file is checked ([`check_all`]); one written into the file by hand reads as
    /// `off`, the narrowest.
    pub fn messages_reach(&self) -> &'static str {
        self.word(MESSAGES_REACH).unwrap_or("off")
    }

    /// Does a task look at the remote branch its project's base follows ([`BASE_CHECK_REMOTE`])? A word the file
    /// check would refuse reads as on, the default.
    pub fn base_check_remote(&self) -> bool {
        self.word(BASE_CHECK_REMOTE) != Some("off")
    }

    /// Is the base brought up to date with its remote branch by itself, before a task starts and at Update from the
    /// base ([`BASE_CHECK_REMOTE`] `update`)? Only the person's own word turns it on.
    pub fn base_updates_itself(&self) -> bool {
        self.word(BASE_CHECK_REMOTE) == Some("update")
    }

    /// Does an item a webhook made run its first step's actions by itself?
    pub fn hooks_run(&self) -> bool {
        self.word(INTAKE_HOOKS_START) == Some("run")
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
        crate::fsutil::write_atomic(
            &path,
            self.doc.to_string().as_bytes(),
            crate::fsutil::WriteOpts::PLAIN,
        )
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

pub(crate) fn parse_host(text: &str) -> Result<IpAddr, String> {
    let bare = text.trim_start_matches('[').trim_end_matches(']');
    match bare {
        "localhost" => Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        _ => bare.parse().map_err(|_| {
            format!("{text} is not an IP address of this machine (such as 127.0.0.1, 0.0.0.0 or 192.0.2.20)")
        }),
    }
}

/// The words of the settings that are none of their setting's words, each with what it reads as (its narrowest:
/// `off`, `wait`), in words for the person; none when every word is one. [`check_all`] refuses such a word only
/// where it is being set.
pub(crate) fn word_warnings(settings: &Settings) -> Option<String> {
    let said: Vec<String> = SETTINGS
        .iter()
        .filter_map(|s| {
            let Shape::Word(words) = s.shape else {
                return None;
            };
            let (v, _) = settings.get(s.key)?;
            if v.is_empty() || words.contains(&v.as_str()) {
                return None;
            }
            Some(format!(
                "{} is {}, not {v:?}, so it reads as {}",
                s.key,
                crate::words::or_list(words),
                narrowest(s.key)
            ))
        })
        .collect();
    (!said.is_empty()).then(|| {
        format!(
            "A setting holds a word it does not take: {}.",
            said.join("; ")
        )
    })
}

/// What a word setting holding none of its words reads as: the word that lets the least run by itself, as its
/// reader ([`Settings::messages_reach`], [`Settings::schedules_on`], [`Settings::hooks_run`]) takes it.
fn narrowest(key: &str) -> &'static str {
    match key {
        INTAKE_HOOKS_START => "wait",
        _ => "off",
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
    // What can be told from each value alone, in the order of the table. The data folder, the agent's kind and
    // rules, and the lists of places are checked below, where they are used.
    // A word (`messages.reach`, `intake.schedules`...) is checked strictly only where it is being set: elsewhere a
    // word that is not one of the setting's reads as its narrowest ([`Setting::word_of`]), and [`word_warnings`]
    // says so. Else an old word written by hand, or in the environment, would refuse every save of any other
    // setting, and a reload would leave agents with the wider value from before.
    for s in &SETTINGS {
        if matches!(s.shape, Shape::Word(_)) && Some(s.key) != file_key {
            continue;
        }
        if let Some(v) = pick(s.key).filter(|v| !v.is_empty()) {
            check_value(s, &v)?;
        }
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
    let user_home = crate::paths::user_home();
    let global = |name: &str| match key_of_env(name) {
        Some(key) => pick(key),
        None => env(name),
    };
    let accounts = accounts_of(settings, user_home.as_deref(), &home, &[])?;
    let kept = kept_places(&accounts, &global);
    mcp_of(settings, user_home.as_deref(), &home, &kept)?;
    agent::entry::agent_from_lookup(user_home.as_deref(), &home, &global, &kept)?;
    for dir in settings.project_dirs() {
        agent::entry::agent_from_lookup(
            user_home.as_deref(),
            &home,
            &|name| settings.project_var_with(&dir, name, &global),
            &kept,
        )
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
    }
    agents_to_choose(
        user_home.as_deref(),
        &home,
        &global,
        settings,
        &accounts,
        &|program| agent::entry::find_program(program).is_some(),
    )?;
    default_ok(&global, &accounts)?;
    Ok(())
}

#[cfg(test)]
mod tests;
