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
//! A project may name the workflow its new tasks get (`workflows.rs`), one of its organization's:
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

use crate::budgets::{Budget, BudgetText, BUDGETS, BUDGET_KEYS};
use agent::accounts::Account;
use agent::entry::AgentEntry;
use agent::kinds::AgentKind;
use agent::mcp::McpServer;

use toml_edit::{value, Array, DocumentMut, InlineTable, Item, Table};

/// What a setting's value is, and so how it is checked ([`check_value`]) and offered on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// An absolute folder (`home`), checked when the data folder is found.
    Folder,
    /// An IP address of this machine ([`host`]).
    Address,
    /// A port number ([`port`]).
    Port,
    /// The word of an agent kind, read by [`AgentKind::parse`], which refuses another word with its own message when
    /// [`check_all`] builds the agents. The page offers the kinds that run by themselves ([`Setting::choices`]).
    Kind,
    /// One of these words. The first word with no value set is the [`Setting::default`].
    Word(&'static [&'static str]),
    /// One of these words, read by the agent's rules (`agent::rules`), which refuse another word with their own
    /// message when [`check_all`] builds the agents: the same message a start gives.
    Rule(&'static [&'static str]),
    /// A whole number from 0 to `most`, counted in `unit`; 0 means `zero`.
    Count {
        most: u64,
        unit: &'static str,
        zero: &'static str,
    },
    /// The ids of accounts, in order ([`fallback_ok`]).
    Accounts,
    /// A list, its items joined by this mark.
    List(&'static str),
    /// A word or a path, checked where it is used.
    Text,
}

/// One setting: its key in the file, the environment variable that wins over it, what its value is, the value it has
/// when nothing sets it, what it touches, its words on the page, and what it is in a sentence (`workroom config`,
/// the page's help when it has none of its own, the README's table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting {
    pub key: &'static str,
    pub var: &'static str,
    pub shape: Shape,
    /// The value it has when nothing sets it, where that is one value. Where it depends on something else (the
    /// kind's program, the data folder's usual place) it is none, and `what` says it in words.
    pub default: Option<&'static str>,
    /// It changes what an agent can reach, run or do without asking: setting it shows "Before you start" again.
    pub widening: bool,
    /// A project can have its own value of it ([`PROJECT_KEYS`]).
    pub project: bool,
    /// It is set for one kind of agent program, and not taken by a project that runs another kind.
    pub follows_kind: bool,
    /// Its empty value means the default, not none.
    pub empty_is_default: bool,
    /// It is used only when Workroom starts: the data folder it opens and the address and port it listens on.
    pub at_start: bool,
    /// The page does not change it: the data folder holds the tasks and the record the page shows, and who may
    /// reach the page is decided at the machine, not from a browser.
    pub terminal_only: bool,
    /// The page's section it is shown in ([`SECTIONS`]), its label there, and its line of help.
    pub section: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub what: &'static str,
}

impl Setting {
    const fn new(
        key: &'static str,
        var: &'static str,
        shape: Shape,
        what: &'static str,
    ) -> Setting {
        Setting {
            key,
            var,
            shape,
            default: None,
            widening: false,
            project: false,
            follows_kind: false,
            empty_is_default: false,
            at_start: false,
            terminal_only: false,
            section: "general",
            label: key,
            help: what,
            what,
        }
    }

    const fn default(self, value: &'static str) -> Setting {
        Setting {
            default: Some(value),
            ..self
        }
    }

    const fn page(self, section: &'static str, label: &'static str, help: &'static str) -> Setting {
        Setting {
            section,
            label,
            help,
            ..self
        }
    }

    const fn widening(self) -> Setting {
        Setting {
            widening: true,
            ..self
        }
    }

    const fn project(self) -> Setting {
        Setting {
            project: true,
            ..self
        }
    }

    const fn follows_kind(self) -> Setting {
        Setting {
            follows_kind: true,
            ..self
        }
    }

    const fn empty_is_default(self) -> Setting {
        Setting {
            empty_is_default: true,
            ..self
        }
    }

    const fn at_start(self) -> Setting {
        Setting {
            at_start: true,
            ..self
        }
    }

    const fn terminal_only(self) -> Setting {
        Setting {
            terminal_only: true,
            ..self
        }
    }

    /// The words the page offers for it, when it has a few to choose from. For `agent.kind` they are the kinds that
    /// run by themselves: Hermes Agent runs only as an account on a model server of the person's own, named in
    /// `agent.kinds` (docs/agents.md), so `agent.kind` takes its word but the page does not offer it.
    pub fn choices(&self) -> Option<Vec<&'static str>> {
        match self.shape {
            Shape::Word(words) | Shape::Rule(words) => Some(words.to_vec()),
            Shape::Kind => Some(
                AgentKind::ALL
                    .into_iter()
                    .filter(|k| !k.needs_model_server())
                    .map(AgentKind::word)
                    .collect(),
            ),
            _ => None,
        }
    }

    /// Each choice's label on the page and its line of help, where the word alone would say little.
    pub fn choice_labels(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        if self.shape == Shape::Kind {
            return AgentKind::ALL
                .into_iter()
                .filter(|k| !k.needs_model_server())
                .map(|k| match k {
                    AgentKind::Claude => {
                        (k.word(), k.name(), "The claude program, in its stream mode")
                    }
                    AgentKind::Antigravity => (k.word(), k.name(), "The agy program, through ACP"),
                    AgentKind::Copilot => (k.word(), k.name(), "The copilot program, through ACP"),
                    _ => (
                        k.word(),
                        "Another ACP agent",
                        "Any program that speaks the Agent Client Protocol",
                    ),
                })
                .collect();
        }
        CHOICE_LABELS
            .iter()
            .filter(|(key, _)| *key == self.key)
            .flat_map(|(_, labels)| labels.iter().copied())
            .collect()
    }

    /// A value's number, for a [`Shape::Count`]: a value that is not one, or is over the most, reads as the default.
    fn count_of(&self, value: Option<&str>) -> u64 {
        let most = match self.shape {
            Shape::Count { most, .. } => most,
            _ => 0,
        };
        let default = self.default.and_then(|d| d.parse().ok()).unwrap_or(0);
        value
            .filter(|v| !v.is_empty())
            .map(|v| {
                v.parse::<u64>()
                    .ok()
                    .filter(|n| *n <= most)
                    .unwrap_or(default)
            })
            .unwrap_or(default)
    }

    /// A value's word, for a [`Shape::Word`]: unset or empty is the default, and a word that is not one of them is
    /// none.
    fn word_of(&self, value: Option<&str>) -> Option<&'static str> {
        let words = match self.shape {
            Shape::Word(words) => words,
            _ => &[],
        };
        match value.filter(|v| !v.is_empty()) {
            None => self
                .default
                .and_then(|d| words.iter().copied().find(|w| *w == d)),
            Some(v) => words.iter().copied().find(|w| *w == v),
        }
    }
}

/// The sections of the page's Settings, in order: each one's name in [`Setting::section`] and its title.
pub const SECTIONS: [(&str, &str); 5] = [
    ("general", "General"),
    ("agent", "Agent"),
    ("network", "Network"),
    ("rules", "Rules"),
    ("advanced", "Files and projects"),
];

/// The labels and help of the words of a [`Shape::Word`] setting, as the page offers them.
type Labels = &'static [(&'static str, &'static str, &'static str)];
const CHOICE_LABELS: [(&str, Labels); 3] = [
    (
        INTAKE_SCHEDULES,
        &[
            (
                "off",
                "Off",
                "No schedule makes an item, at its time or by your hand",
            ),
            ("on", "On", "Each schedule makes its item at its time"),
        ],
    ),
    (
        MESSAGES_REACH,
        &[
            (
                "project",
                "Same project",
                "The agent of every other open item of the same project",
            ),
            (
                "family",
                "Same family",
                "Only the item that made this one, the items it made, and the items made beside it",
            ),
            ("off", "Off", "No agent is given the message tools"),
        ],
    ),
    (
        INTAKE_HOOKS_START,
        &[
            (
                "wait",
                "Wait for me",
                "Its first step runs when you let it go",
            ),
            ("run", "Run", "Its first step runs at once, agents included"),
        ],
    ),
];

const ALLOW_ASK_DENY: &[&str] = &["allow", "ask", "deny"];

/// Every setting, in the order `workroom config list`, the page and the README show them.
pub const SETTINGS: [Setting; 22] = [
    Setting::new(
        "home",
        "WORKROOM_HOME",
        Shape::Folder,
        "the data folder (default $XDG_DATA_HOME/workroom, else ~/.local/share/workroom)",
    )
    .page(
        "advanced",
        "Data folder",
        "Workroom's own data, one folder for all projects in the usual place on Linux: each task's working copy, the record of what happened, and its database.",
    )
    .empty_is_default()
    .at_start()
    .terminal_only(),
    Setting::new(
        "host",
        "WORKROOM_HOST",
        Shape::Address,
        "the address the page listens on (default 127.0.0.1); any other asks browsers for a page password",
    )
    .default("127.0.0.1")
    .page(
        "general",
        "Page address",
        "Where the page listens. Any address other than this computer's own asks other browsers for the page password.",
    )
    .empty_is_default()
    .at_start()
    .terminal_only(),
    Setting::new(
        "port",
        "WORKROOM_PORT",
        Shape::Port,
        "the port of the page (default 7480)",
    )
    .default("7480")
    .page("general", "Port", "The port of the page.")
    .empty_is_default()
    .at_start(),
    Setting::new(
        "agent.kind",
        "WORKROOM_AGENT_KIND",
        Shape::Kind,
        "the agent program of the default login, which new work runs as unless agent.default names another: claude, antigravity, copilot or acp (default claude)",
    )
    .default("claude")
    .page(
        "agent",
        "Default login's program",
        "Which agent program the default login runs, and how Workroom talks to it. New work runs as this login unless New work runs as, below, names another account.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "agent.kinds",
        "WORKROOM_AGENT_KINDS",
        Shape::List(","),
        "more agent programs a person may choose for a task, in place of agent.kind: claude, antigravity, copilot, or the id of an account ([accounts.ID]), split at commas (default none)",
    )
    .page(
        "agent",
        "More agents to choose for a task",
        "Each one a person may pick in a new task instead, with its own sign-in and network list. Its program must be installed.",
    )
    .widening(),
    Setting::new(
        AGENT_DEFAULT,
        "WORKROOM_AGENT_DEFAULT",
        Shape::Text,
        "what new work runs as when nobody chooses (a task, a quick chat, an item a webhook, a schedule or another item makes): agent.kind's program, or one agent.kinds names, by its word or account id (default: agent.kind's)",
    )
    .page(
        "agent",
        "New work runs as",
        "What a task, quick chat, webhook or schedule item runs as when nobody chooses: the default login above, or one of the more agents, by its word or account id. Empty: the default login above. Accounts has a button for it.",
    )
    .empty_is_default(),
    Setting::new(
        "agent.program",
        "WORKROOM_AGENT_PROGRAM",
        Shape::Text,
        "the agent program (default: the kind's program found on PATH: claude, agy or copilot)",
    )
    .page("agent", "Agent program", "The program each agent runs.")
    .widening()
    .follows_kind()
    .empty_is_default(),
    Setting::new(
        "agent.args",
        "WORKROOM_AGENT_ARGS",
        Shape::List(" "),
        "for an ACP agent, the words that start its ACP mode, split at spaces (default: the kind's, such as `acp`)",
    )
    .page(
        "agent",
        "Words that start its ACP mode",
        "For an agent that speaks ACP. Split at spaces.",
    )
    .widening()
    .follows_kind(),
    Setting::new(
        "agent.login_file",
        "WORKROOM_AGENT_LOGIN_FILE",
        Shape::Text,
        "its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json, when it is there)",
    )
    .page(
        "agent",
        "Sign-in file",
        "The agent program's sign-in, shown to it read-only. none: no sign-in.",
    )
    .widening()
    .follows_kind(),
    Setting::new(
        "agent.egress",
        "WORKROOM_AGENT_EGRESS",
        Shape::List(","),
        "the places an agent may reach, host:port,... (default: the kind's, api.anthropic.com:443 for claude; empty: none)",
    )
    .page(
        "network",
        "Places agents may reach",
        "Through a proxy run for each session. Everything else is refused.",
    )
    .widening()
    .project()
    .follows_kind(),
    Setting::new(
        "agent.tools",
        "WORKROOM_AGENT_TOOLS",
        Shape::List(":"),
        "folders with tools every agent may use, DIR:DIR..., shown read-only",
    )
    .page(
        "agent",
        "Tool folders",
        "Folders of tools every agent may use, read-only.",
    )
    .widening()
    .project(),
    Setting::new(
        "agent.extra_ro",
        "WORKROOM_AGENT_EXTRA_RO",
        Shape::List(","),
        "more read-only binds, SRC=DST,...",
    )
    .page(
        "agent",
        "More read-only folders",
        "Other folders an agent sees, read-only, each as SOURCE=WHERE IT SEES IT.",
    )
    .widening()
    .project(),
    Setting::new(
        FALLBACK,
        "WORKROOM_AGENT_FALLBACK",
        Shape::Accounts,
        "accounts in the order an item moves along when its account reaches its usage limit: an item on one of them goes on with the next that does not rest, in a new conversation in the same work; claude, antigravity, copilot or an account's id, split at commas (default none: an item waits for the reset)",
    )
    .page(
        "agent",
        "Accounts to go on with at a usage limit",
        "In order. An item whose account reached its usage limit goes on with the next one that is free, in a new conversation in the same work. None: it waits for the reset.",
    ),
    // Long enough by default for a build or a test run that prints nothing; a day at most.
    Setting::new(
        QUIET_MINUTES,
        "WORKROOM_AGENT_QUIET_MINUTES",
        Shape::Count {
            most: 24 * 60,
            unit: "minutes",
            zero: "never",
        },
        "how many minutes an agent's turn may go without a word from its program before Workroom ends it; time it waits for your answer does not count (default 30; 0: never)",
    )
    .default("30")
    .page(
        "agent",
        "Quiet turns end after",
        "How many minutes an agent's turn may go without a word from its program before Workroom ends it. Time it waits for your answer does not count. 0: never.",
    )
    .empty_is_default(),
    // A week by default; a year of days at most.
    Setting::new(
        BACKUP_KEEP,
        "WORKROOM_BACKUP_KEEP",
        Shape::Count {
            most: 366,
            unit: "backups",
            zero: "none",
        },
        "how many daily backups of Workroom's own data (its database, the record, the settings folder; not keys) to keep in the backups folder of the data folder (default 7; 0: none are made)",
    )
    .default("7")
    .page(
        "advanced",
        "Daily backups kept",
        "How many daily backups of Workroom's own data (its database, the record and settings; not keys) stay in the backups folder of the data folder. 0: none are made.",
    )
    .empty_is_default(),
    Setting::new(
        "rules.edits",
        "WORKROOM_RULES_EDITS",
        Shape::Rule(ALLOW_ASK_DENY),
        "when an agent asks to change a file: allow, ask or deny (default ask)",
    )
    .default("ask")
    .page(
        "rules",
        "Changing a file",
        "When an agent wants to change a file in its copy of the project.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "rules.commands",
        "WORKROOM_RULES_COMMANDS",
        Shape::Rule(ALLOW_ASK_DENY),
        "when an agent asks to run a command: allow, ask or deny (default ask)",
    )
    .default("ask")
    .page(
        "rules",
        "Running a command",
        "Tests, installs and scripts, inside the sandbox.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "rules.read_commands",
        "WORKROOM_RULES_READ_COMMANDS",
        Shape::Rule(&["allow", "ask"]),
        "a command that only lists, reads or searches files (ls, cat, grep and the like): allow, or ask as rules.commands says (default allow)",
    )
    .default("allow")
    .page(
        "rules",
        "A command that only reads",
        "Listing, reading and searching files (ls, cat, grep and the like). Ask: these follow the rule on commands.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "rules.other_tools",
        "WORKROOM_RULES_OTHER_TOOLS",
        Shape::Rule(ALLOW_ASK_DENY),
        "when an agent asks to use another tool: allow, ask or deny (default ask)",
    )
    .default("ask")
    .page(
        "rules",
        "Other tools",
        "Anything else an agent asks to use.",
    )
    .widening()
    .project()
    .empty_is_default(),
    // The two of `intake` let work start with nobody at the page, so they widen.
    Setting::new(
        INTAKE_SCHEDULES,
        "WORKROOM_INTAKE_SCHEDULES",
        Shape::Word(&["off", "on"]),
        "whether the schedules written in workflow files make items by themselves: on or off (default off)",
    )
    .default("off")
    .page(
        "general",
        "Schedules",
        "Whether the schedules written in workflow files make items by themselves on this machine.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        INTAKE_HOOKS_START,
        "WORKROOM_INTAKE_HOOKS_START",
        Shape::Word(&["wait", "run"]),
        "an item a webhook made: wait (its first step's actions wait for you) or run (default wait)",
    )
    .default("wait")
    .page(
        "general",
        "Items from webhooks",
        "Whether an item a webhook made waits for you to let it go, or runs its first step by itself.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        MESSAGES_REACH,
        "WORKROOM_MESSAGES_REACH",
        Shape::Word(&["project", "family", "off"]),
        "which other items' agents an agent may message: project (every item of its project), family (the items its item made, made it, or were made beside it) or off (default project)",
    )
    .default("project")
    .page(
        "agent",
        "Messages between agents",
        "Which other items' agents an agent at work may message. A message that asks for an answer starts that agent's turn; limits hold long chains for you. Widening it asks for your consent again.",
    )
    .widening()
    .empty_is_default(),
];

/// The setting of a key.
pub fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// What a list of [`SETTINGS`] is taken by: one of its flags.
#[derive(Clone, Copy)]
enum Flag {
    Project,
    FollowsKind,
    EmptyIsDefault,
}

/// The keys (or, with `vars`, the variables) of the settings with a flag, in the order of [`SETTINGS`]. `N` is how
/// many there are: a build with another number fails.
const fn keys_where<const N: usize>(flag: Flag, vars: bool) -> [&'static str; N] {
    let mut out = [""; N];
    let (mut i, mut n) = (0, 0);
    while i < SETTINGS.len() {
        let s = &SETTINGS[i];
        let has = match flag {
            Flag::Project => s.project,
            Flag::FollowsKind => s.follows_kind,
            Flag::EmptyIsDefault => s.empty_is_default,
        };
        if has {
            assert!(n < N, "more settings have this flag than the list holds");
            out[n] = if vars { s.var } else { s.key };
            n += 1;
        }
        i += 1;
    }
    assert!(n == N, "fewer settings have this flag than the list holds");
    out
}

/// Settings a project can have of its own. Each takes the place of the setting of the same name for an agent that works
/// on that project. The rest (the data folder, the port, the agent program and its sign-in) are the same for every
/// project; a project that runs another kind of agent gets that kind's program and sign-in as they are found.
pub const PROJECT_KEYS: [&str; 8] = keys_where(Flag::Project, false);

/// What is set for one kind of agent program, and not taken by a project that runs another kind, by its variable.
const FOLLOW_THE_KIND: [&str; 4] = keys_where(Flag::FollowsKind, true);

/// Settings whose empty value means the default, not none.
const EMPTY_IS_DEFAULT: [&str; 15] = keys_where(Flag::EmptyIsDefault, false);

/// "a, b or c".
fn or_list(words: &[&str]) -> String {
    match words.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// Is `v` a value the setting can have? Only what can be told from the value alone: a folder, a kind, a rule, a
/// list of places is checked where it is used, in [`check_all`].
fn check_value(s: &Setting, v: &str) -> Result<(), String> {
    let key = s.key;
    match s.shape {
        Shape::Address => parse_host(v)
            .map(|_| ())
            .map_err(|why| format!("{key}: {why}")),
        Shape::Port => v
            .parse::<u16>()
            .map(|_| ())
            .map_err(|_| format!("{key} is not a port number: {v}")),
        Shape::Accounts => fallback_ok(v).map_err(|why| format!("{key}: {why}")),
        Shape::Count { most, unit, zero } => v
            .parse::<u64>()
            .ok()
            .filter(|n| *n <= most)
            .map(|_| ())
            .ok_or(format!(
                "{key} is a whole number of {unit} from 0 ({zero}) to {most}, not {v:?}"
            )),
        Shape::Word(words) if !words.contains(&v) => {
            Err(format!("{key} is {}, not {v:?}", or_list(words)))
        }
        _ => Ok(()),
    }
}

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

/// How many daily backups of Workroom's own data are kept ([`Settings::backup_keep`], `backup.rs`); 0 makes none.
pub const BACKUP_KEEP: &str = "backup.keep";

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
/// workflow of the project's organization (`workflows.rs`). Like `org` it is not one of `PROJECT_KEYS`. Without it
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
pub const ACCOUNT_KEYS: [&str; 9] = [
    "kind",
    "label",
    "login_dir",
    "program",
    "base_url",
    "model",
    "api",
    "key_header",
    CONTEXT_TOKENS,
];

/// The words of [`FALLBACK`]: each account's id or kind word, blanks around it dropped.
fn fallback_words(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// A list of [`FALLBACK`] is two or more names of accounts, none twice. Whether each is an account of the file is
/// looked at when an item moves: one that is not, or that `agent.kinds` does not offer, is passed over.
fn fallback_ok(v: &str) -> Result<(), String> {
    let words = fallback_words(v);
    if words.len() < 2 {
        return Err("name two accounts or more, in the order an item moves along them".into());
    }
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

/// Settings that earlier versions had and this one no longer has. A file that still holds one is read, and the line
/// does nothing: what it set is gone from the program, so no default is quietly taken in its place. Setting one again
/// is refused like any key this program does not know.
pub const RETIRED: [&str; 1] = ["rules.finish_unreviewed"];

/// A file with a key this program does not know, or a value that is not plain, is refused as a whole: a typo
/// must not quietly leave a setting at its default.
fn check_doc(doc: &DocumentMut, path: &Path) -> Result<(), String> {
    let known = |k: &str| setting(k).is_some() || RETIRED.contains(&k);
    for (name, item) in doc.iter() {
        if name == PROJECTS {
            check_projects(item, path)?;
        } else if name == ACCOUNTS {
            check_accounts(item, path)?;
        } else if name == BUDGETS {
            check_budgets(item, path)?;
        } else if name == HOOKS {
            check_hooks(item, path)?;
        } else if name == MCP {
            check_mcp(item, path)?;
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
            if group == PROJECT_ORG {
                match item.as_str() {
                    Some(id) if crate::orgs::id_ok(id) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_ORG} in [{PROJECTS}.\"{dir}\"] must be an organization's id: lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
            if group == PROJECT_WORKFLOW {
                match item.as_str() {
                    Some(id) if crate::workflows::word_ok(id) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_WORKFLOW} in [{PROJECTS}.\"{dir}\"] must be a workflow's id: a lower-case letter, then lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
            if group == PROJECT_INTAKE {
                match item.as_str() {
                    Some(word) if crate::workflows::word_ok(word) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_INTAKE} in [{PROJECTS}.\"{dir}\"] must be the word schedules name this project by: a lower-case letter, then lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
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

/// `[accounts.ID]` tables: each named by a short id, each with only the keys an account has, as strings. What the
/// values mean (the kind, where the login folder lies) is checked with the rest of the settings ([`accounts_of`]).
fn check_accounts(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let accounts = item.as_table_like().ok_or(format!(
        "{at}: {ACCOUNTS} is a table of accounts, as [{ACCOUNTS}.work]"
    ))?;
    for (id, item) in accounts.iter() {
        agent::accounts::id_ok(id).map_err(|why| format!("{at}: [{ACCOUNTS}.{id}]: {why}"))?;
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{ACCOUNTS}.{id}] must be a table with {}",
            ACCOUNT_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            if NOT_IN_THE_FILE.contains(&key.to_ascii_lowercase().as_str()) {
                return Err(format!(
                    "{at}: {key} in [{ACCOUNTS}.{id}]: a key is never written in the settings file. Take the \
                     line out, and give the key to `workroom config account {id} key`, which keeps it outside \
                     every sandbox"
                ));
            }
            if !ACCOUNT_KEYS.contains(&key) {
                return Err(format!(
                    "{at}: {key} in [{ACCOUNTS}.{id}] is not something an account has ({})",
                    ACCOUNT_KEYS.join(", ")
                ));
            }
            if key == CONTEXT_TOKENS {
                if item.as_str().is_none() && item.as_integer().is_none() {
                    return Err(format!(
                        "{at}: {key} in [{ACCOUNTS}.{id}] must be a whole number, such as 131072"
                    ));
                }
            } else if item.as_str().is_none() {
                return Err(format!(
                    "{at}: {key} in [{ACCOUNTS}.{id}] must be a string in quotes"
                ));
            }
        }
    }
    Ok(())
}

/// A value of a budget's table as text: a string, or a number (`limit = 50`, `limit = 2.5`, `warn_at = 80`).
fn budget_value(item: &Item) -> Option<String> {
    match item.as_value()? {
        toml_edit::Value::String(s) => Some(s.value().trim().to_string()),
        toml_edit::Value::Integer(i) => Some(i.value().to_string()),
        toml_edit::Value::Float(f) => Some(f.value().to_string()),
        _ => None,
    }
}

fn budget_text_of(table: &dyn toml_edit::TableLike) -> BudgetText {
    let s = |key: &str| table.get(key).and_then(budget_value).unwrap_or_default();
    BudgetText {
        scope: s("scope"),
        measure: s("measure"),
        limit: s("limit"),
        period: s("period"),
        tz: s("tz"),
        warn_at: s("warn_at"),
    }
}

/// `[budgets.ID]` tables: each named by a short id, with only the keys a budget has, and each a budget that can be
/// read (`budgets::Budget::parse`): a limit that is mistyped must not quietly be no limit.
fn check_budgets(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let budgets = item.as_table_like().ok_or(format!(
        "{at}: {BUDGETS} is a table of budgets, as [{BUDGETS}.month]"
    ))?;
    for (id, item) in budgets.iter() {
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{BUDGETS}.{id}] must be a table with {}",
            BUDGET_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            if !BUDGET_KEYS.contains(&key) {
                return Err(format!(
                    "{at}: {key} in [{BUDGETS}.{id}] is not something a budget has ({})",
                    BUDGET_KEYS.join(", ")
                ));
            }
            if budget_value(item).is_none() {
                return Err(format!(
                    "{at}: {key} in [{BUDGETS}.{id}] must be a string in quotes or a number"
                ));
            }
        }
        Budget::parse(id, &budget_text_of(table))
            .map_err(|why| format!("{at}: [{BUDGETS}.{id}]: {why}"))?;
    }
    Ok(())
}

/// `[hooks.ID]` tables: each named by a short id, each with only the keys a hook has, as strings, each of the
/// form it must have. Whether the project and the workflow are there is asked when a request comes.
fn check_hooks(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let hooks = item.as_table_like().ok_or(format!(
        "{at}: {HOOKS} is a table of webhooks, as [{HOOKS}.inbox]"
    ))?;
    for (id, item) in hooks.iter() {
        if !crate::hooks::id_ok(id) {
            return Err(format!(
                "{at}: [{HOOKS}.{id}]: a hook's id is a lower-case letter, then lower-case letters, digits and dashes"
            ));
        }
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{HOOKS}.{id}] must be a table with {}",
            HOOK_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            let ok = match (key, item.as_str()) {
                (_, None) => {
                    return Err(format!(
                        "{at}: {key} in [{HOOKS}.{id}] must be a string in quotes"
                    ))
                }
                ("project", Some(v)) => v.starts_with('/'),
                ("workflow", Some(v)) => crate::workflows::word_ok(v),
                ("org", Some(v)) => crate::orgs::id_ok(v),
                ("title", Some(v)) => crate::hooks::pointer_ok(v),
                _ => {
                    return Err(format!(
                        "{at}: {key} in [{HOOKS}.{id}] is not something a hook has ({})",
                        HOOK_KEYS.join(", ")
                    ))
                }
            };
            if !ok {
                return Err(format!(
                    "{at}: {key} in [{HOOKS}.{id}] must be {}",
                    match key {
                        "project" => "a project's absolute folder",
                        "workflow" => "a workflow's id",
                        "org" => "an organization's id",
                        _ => "a JSON pointer, such as /issue/title",
                    }
                ));
            }
        }
        if table.get("project").is_none() {
            return Err(format!(
                "{at}: [{HOOKS}.{id}] names no project (project = \"/path/to/project\")"
            ));
        }
    }
    Ok(())
}

/// A hook as its table says it, each value a string. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookText {
    pub project: String,
    pub workflow: String,
    pub org: String,
    pub title: String,
}

impl HookText {
    fn pairs(&self) -> [(&'static str, &str); 4] {
        [
            ("project", &self.project),
            ("workflow", &self.workflow),
            ("org", &self.org),
            ("title", &self.title),
        ]
    }
}

/// `[mcp.ID]` tables: each named by a short id, each with only the keys a tool has: `command` and `url` strings,
/// `args` a list of strings, `env` a table of strings. What the values mean is checked with the rest of the
/// settings ([`mcp_of`]).
fn check_mcp(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let tools = item.as_table_like().ok_or(format!(
        "{at}: {MCP} is a table of tools (MCP servers), as [{MCP}.docs]"
    ))?;
    for (id, item) in tools.iter() {
        agent::mcp::id_ok(id).map_err(|why| format!("{at}: [{MCP}.{id}]: {why}"))?;
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{MCP}.{id}] must be a table with {}",
            MCP_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            let ok = match key {
                "command" | "url" => item.as_str().is_some(),
                "args" => item
                    .as_array()
                    .is_some_and(|a| a.iter().all(|v| v.as_str().is_some())),
                "env" => item
                    .as_table_like()
                    .is_some_and(|t| t.iter().all(|(_, v)| v.as_str().is_some())),
                _ => {
                    return Err(format!(
                        "{at}: {key} in [{MCP}.{id}] is not something a tool has ({}); there is no place for a key or a header",
                        MCP_KEYS.join(", ")
                    ))
                }
            };
            if !ok {
                return Err(format!(
                    "{at}: {key} in [{MCP}.{id}] must be {}",
                    match key {
                        "args" => "a list of strings in quotes, as [\"--root\", \"/srv/docs\"]",
                        "env" => "a table of strings in quotes, as { NAME = \"value\" }",
                        _ => "a string in quotes",
                    }
                ));
            }
        }
    }
    Ok(())
}

/// A tool as its table says it. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpText {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub url: String,
}

/// An account as its table says it, each value a string. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountText {
    pub kind: String,
    pub label: String,
    pub login_dir: String,
    pub program: String,
    pub base_url: String,
    pub model: String,
    pub api: String,
    pub key_header: String,
    /// The digits of the number, whether the file has it as a number or in quotes.
    pub context_tokens: String,
}

impl AccountText {
    fn pairs(&self) -> [(&'static str, &str); 9] {
        [
            ("kind", &self.kind),
            ("label", &self.label),
            ("login_dir", &self.login_dir),
            ("program", &self.program),
            ("base_url", &self.base_url),
            ("model", &self.model),
            ("api", &self.api),
            ("key_header", &self.key_header),
            (CONTEXT_TOKENS, &self.context_tokens),
        ]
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

    /// The ids of the accounts in the file, in the file's order.
    pub fn account_ids(&self) -> Vec<String> {
        self.doc
            .get(ACCOUNTS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// An account's table, as written.
    pub fn account_text(&self, id: &str) -> Option<AccountText> {
        let table = self
            .doc
            .get(ACCOUNTS)?
            .as_table_like()?
            .get(id)?
            .as_table_like()?;
        let s = |key: &str| {
            table
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        Some(AccountText {
            kind: s("kind"),
            label: s("label"),
            login_dir: s("login_dir"),
            program: s("program"),
            base_url: s("base_url"),
            model: s("model"),
            api: s("api"),
            key_header: s("key_header"),
            context_tokens: match table.get(CONTEXT_TOKENS).and_then(Item::as_integer) {
                Some(n) => n.to_string(),
                None => s(CONTEXT_TOKENS),
            },
        })
    }

    /// Write an account's table, or take it out. Values that are empty are left out; the last account takes the
    /// table of accounts with it.
    pub(crate) fn put_account(&mut self, id: &str, new: Option<&AccountText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(ACCOUNTS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(ACCOUNTS, Item::Table(t));
        }
        let Some(accounts) = root.get_mut(ACCOUNTS).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !accounts.contains_key(id) {
                    accounts.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = accounts.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in text.pairs() {
                        // The context size is written as a number when it is one; what is not is refused when
                        // the accounts are checked, before the file is saved.
                        let number = (key == CONTEXT_TOKENS)
                            .then(|| v.parse::<i64>().ok())
                            .flatten();
                        if v.is_empty() {
                            table.remove(key);
                        } else if let Some(n) = number {
                            table.insert(key, value(n));
                        } else {
                            table.insert(key, value(v));
                        }
                    }
                }
            }
            None => {
                accounts.remove(id);
            }
        }
        if accounts.is_empty() {
            root.remove(ACCOUNTS);
        }
    }

    /// The ids of the budgets in the file, in the file's order.
    pub fn budget_ids(&self) -> Vec<String> {
        self.doc
            .get(BUDGETS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A budget's table, as written.
    pub fn budget_text(&self, id: &str) -> Option<BudgetText> {
        self.doc
            .get(BUDGETS)?
            .as_table_like()?
            .get(id)?
            .as_table_like()
            .map(budget_text_of)
    }

    /// Every budget of the file, read and checked.
    pub fn budgets(&self) -> Result<Vec<Budget>, String> {
        self.budget_ids()
            .iter()
            .map(|id| {
                Budget::parse(id, &self.budget_text(id).unwrap_or_default())
                    .map_err(|why| format!("[{BUDGETS}.{id}]: {why}"))
            })
            .collect()
    }

    /// Write a budget's table, or take it out. Values that are empty are left out, numbers are written as
    /// numbers, and the last budget takes the table of budgets with it.
    pub(crate) fn put_budget(&mut self, id: &str, new: Option<&BudgetText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(BUDGETS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(BUDGETS, Item::Table(t));
        }
        let Some(budgets) = root.get_mut(BUDGETS).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !budgets.contains_key(id) {
                    budgets.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = budgets.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in text.pairs() {
                        let number = ["limit", "warn_at"].contains(&key);
                        match (v.is_empty(), number, v.parse::<i64>(), v.parse::<f64>()) {
                            (true, ..) => {
                                table.remove(key);
                            }
                            (false, true, Ok(n), _) => {
                                table.insert(key, value(n));
                            }
                            (false, true, _, Ok(n)) => {
                                table.insert(key, value(n));
                            }
                            _ => {
                                table.insert(key, value(v));
                            }
                        }
                    }
                }
            }
            None => {
                budgets.remove(id);
            }
        }
        if budgets.is_empty() {
            root.remove(BUDGETS);
        }
    }

    /// The ids of the hooks in the file, in the file's order.
    pub fn hook_ids(&self) -> Vec<String> {
        self.doc
            .get(HOOKS)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A hook's table, as written.
    pub fn hook_text(&self, id: &str) -> Option<HookText> {
        let table = self
            .doc
            .get(HOOKS)?
            .as_table_like()?
            .get(id)?
            .as_table_like()?;
        let s = |key: &str| {
            table
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        Some(HookText {
            project: s("project"),
            workflow: s("workflow"),
            org: s("org"),
            title: s("title"),
        })
    }

    /// Every hook of the file, by its id.
    pub fn hooks(&self) -> BTreeMap<String, HookText> {
        self.hook_ids()
            .into_iter()
            .filter_map(|id| Some((id.clone(), self.hook_text(&id)?)))
            .collect()
    }

    /// Write a hook's table, or take it out. Values that are empty are left out; the last hook takes the table of
    /// hooks with it.
    pub(crate) fn put_hook(&mut self, id: &str, new: Option<&HookText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(HOOKS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(HOOKS, Item::Table(t));
        }
        let Some(hooks) = root.get_mut(HOOKS).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !hooks.contains_key(id) {
                    hooks.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = hooks.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in text.pairs() {
                        if v.is_empty() {
                            table.remove(key);
                        } else {
                            table.insert(key, value(v));
                        }
                    }
                }
            }
            None => {
                hooks.remove(id);
            }
        }
        if hooks.is_empty() {
            root.remove(HOOKS);
        }
    }

    /// Are the schedules of workflow files on, on this machine?
    pub fn schedules_on(&self) -> bool {
        self.word(INTAKE_SCHEDULES) == Some("on")
    }

    /// The accounts of [`FALLBACK`], in order. A list the file check would refuse reads as none.
    pub fn fallback(&self) -> Vec<String> {
        match self.get(FALLBACK).map(|(v, _)| v) {
            Some(v) if fallback_ok(&v).is_ok() => fallback_words(&v),
            _ => Vec::new(),
        }
    }

    /// How many seconds a turn may go without a line from its agent program before it is ended, 0 for never
    /// ([`QUIET_MINUTES`]). A value the file check would refuse reads as the default.
    pub fn quiet_secs(&self) -> u64 {
        self.count(QUIET_MINUTES) * 60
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

    /// Which agents an agent may message: `project`, `family` or `off` ([`MESSAGES_REACH`]). A word that is not one
    /// of them is refused where the file is checked ([`check_all`]); one written into the file by hand reads as
    /// `off`, the narrowest.
    pub fn messages_reach(&self) -> &'static str {
        self.word(MESSAGES_REACH).unwrap_or("off")
    }

    /// Does an item a webhook made run its first step's actions by itself?
    pub fn hooks_run(&self) -> bool {
        self.word(INTAKE_HOOKS_START) == Some("run")
    }

    /// The word schedules name each project by, by the project's folder.
    pub fn project_intakes(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let word = project_table(&self.doc, &dir)?
                    .get(PROJECT_INTAKE)?
                    .as_str()
                    .filter(|w| !w.is_empty())?
                    .to_string();
                Some((dir, word))
            })
            .collect()
    }

    /// Give the project the word schedules name it by, or (none) take it away.
    pub(crate) fn put_project_intake(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_INTAKE, new)
    }

    /// The ids of the tools (MCP servers) in the file, in the file's order.
    pub fn mcp_ids(&self) -> Vec<String> {
        self.doc
            .get(MCP)
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// A tool's table, as written.
    pub fn mcp_text(&self, id: &str) -> Option<McpText> {
        let table = self
            .doc
            .get(MCP)?
            .as_table_like()?
            .get(id)?
            .as_table_like()?;
        let s = |key: &str| {
            table
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        Some(McpText {
            command: s("command"),
            url: s("url"),
            args: table
                .get("args")
                .and_then(Item::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            env: table
                .get("env")
                .and_then(Item::as_table_like)
                .map(|t| {
                    t.iter()
                        .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// Write a tool's table, or take it out. What is empty is left out; the last tool takes the table of tools
    /// with it.
    pub(crate) fn put_mcp(&mut self, id: &str, new: Option<&McpText>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(MCP) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(MCP, Item::Table(t));
        }
        let Some(tools) = root.get_mut(MCP).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(text) => {
                if !tools.contains_key(id) {
                    tools.insert(id, Item::Table(Table::new()));
                }
                if let Some(table) = tools.get_mut(id).and_then(Item::as_table_like_mut) {
                    for (key, v) in [("command", &text.command), ("url", &text.url)] {
                        if v.is_empty() {
                            table.remove(key);
                        } else {
                            table.insert(key, value(v.as_str()));
                        }
                    }
                    if text.args.is_empty() {
                        table.remove("args");
                    } else {
                        let args: Array = text.args.iter().map(String::as_str).collect();
                        table.insert("args", value(args));
                    }
                    if text.env.is_empty() {
                        table.remove("env");
                    } else {
                        let mut env = InlineTable::new();
                        for (name, v) in &text.env {
                            env.insert(name, v.as_str().into());
                        }
                        table.insert("env", value(env));
                    }
                }
            }
            None => {
                tools.remove(id);
            }
        }
        if tools.is_empty() {
            root.remove(MCP);
        }
    }

    /// The project folders that have settings of their own, in the file's order. A project whose table only says
    /// which organization it is in, or which workflow its tasks get, has none: its agents run with what every
    /// project's run with.
    pub fn project_dirs(&self) -> Vec<String> {
        self.project_tables()
            .into_iter()
            .filter(|(_, only_org)| !only_org)
            .map(|(dir, _)| dir)
            .collect()
    }

    /// Every project folder with a table in the file, and whether the table holds nothing but its organization
    /// and its workflow.
    fn project_tables(&self) -> Vec<(String, bool)> {
        self.doc
            .get(PROJECTS)
            .and_then(Item::as_table_like)
            .map(|t| {
                t.iter()
                    .map(|(dir, item)| {
                        let only_org = item.as_table_like().is_some_and(|p| {
                            !p.is_empty()
                                && p.iter().all(|(k, _)| {
                                    [PROJECT_ORG, PROJECT_WORKFLOW, PROJECT_INTAKE].contains(&k)
                                })
                        });
                        (dir.to_string(), only_org)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The organization of each project that is not in the built-in one, by the project's folder.
    pub fn project_orgs(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .map(|(dir, _)| {
                let org = self.project_org(&dir);
                (dir, org)
            })
            .filter(|(_, org)| org != crate::orgs::DEFAULT)
            .collect()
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

    /// The organization the project in `dir` belongs to: what its table says, else the built-in one.
    pub fn project_org(&self, dir: &str) -> String {
        project_table(&self.doc, dir)
            .and_then(|t| t.get(PROJECT_ORG))
            .and_then(Item::as_str)
            .filter(|id| !id.is_empty())
            .unwrap_or(crate::orgs::DEFAULT)
            .to_string()
    }

    /// The workflow the project in `dir` names for its new tasks, when it names one.
    pub fn project_workflow(&self, dir: &str) -> Option<String> {
        project_table(&self.doc, dir)
            .and_then(|t| t.get(PROJECT_WORKFLOW))
            .and_then(Item::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
    }

    /// The workflow each project names, by the project's folder.
    pub fn project_workflows(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let workflow = self.project_workflow(&dir)?;
                Some((dir, workflow))
            })
            .collect()
    }

    /// Name the workflow the project's new tasks get, or (none) leave it to its organization.
    pub(crate) fn put_project_workflow(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_WORKFLOW, new)
    }

    /// Put the project in `dir` in an organization, or (none) back in the built-in one.
    pub(crate) fn put_project_org(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_ORG, new)
    }

    /// One of the keys of a project's table that are a word of their own and no setting of its agents.
    fn put_project_word(&mut self, dir: &str, key: &str, new: Option<&str>) {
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
        match new {
            Some(id) => {
                project.insert(key, value(id));
            }
            None => {
                project.remove(key);
            }
        }
        if project.is_empty() {
            projects.remove(dir);
        }
        if projects.is_empty() {
            root.remove(PROJECTS);
        }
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
    // What can be told from each value alone, in the order of the table. The data folder, the agent's kind and
    // rules, and the lists of places are checked below, where they are used.
    for s in &SETTINGS {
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

/// `agent.default` names what every project runs, or one that `agent.kinds` offers: a word that is neither is
/// refused, not skipped, since a task would quietly run as something else.
pub fn default_ok(
    every: &dyn Fn(&str) -> Option<String>,
    accounts: &[Account],
) -> Result<(), String> {
    let Some(word) = every("WORKROOM_AGENT_DEFAULT").filter(|w| !w.trim().is_empty()) else {
        return Ok(());
    };
    let word = word.trim();
    let own = AgentKind::parse(every("WORKROOM_AGENT_KIND").as_deref())?;
    let offered: Vec<String> = std::iter::once(own.word().to_string())
        .chain(chosen(every, accounts)?.into_iter().map(|c| match c {
            Chosen::Kind(k) => k.word().to_string(),
            Chosen::Account(a) => a.id,
        }))
        .collect();
    if offered.iter().any(|w| w == word) {
        return Ok(());
    }
    Err(format!(
        "{AGENT_DEFAULT} is one of what tasks are offered ({}), not {word:?}: offer it first (agent.kinds)",
        offered.join(", ")
    ))
}

/// The accounts of the file, each checked: its kind is one Workroom knows, its login folder is one an account may
/// have (`agent::accounts::login_dir`), an open ACP agent names its program, and no two accounts of a kind share a
/// login. `projects` are more project folders a login folder must not meet, besides those with settings of their own
/// in the file: a running Workroom gives the projects it knows.
pub fn accounts_of(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<Vec<Account>, String> {
    let mut all: Vec<PathBuf> = settings
        .project_dirs()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    all.extend(projects.iter().cloned());
    let mut out: Vec<Account> = Vec::new();
    for id in settings.account_ids() {
        let at = |why: String| format!("[{ACCOUNTS}.{id}]: {why}");
        agent::accounts::id_ok(&id).map_err(at)?;
        let text = settings.account_text(&id).unwrap_or_default();
        if text.kind.is_empty() {
            return Err(at(
                "an account needs its kind: claude, copilot, antigravity, hermes or acp".into(),
            ));
        }
        let kind = AgentKind::parse(Some(&text.kind))
            .map_err(|why| at(why.replacen("agent.kind", "kind", 1)))?;
        for (key, v) in text.pairs() {
            let max = if key == "label" {
                agent::accounts::MAX_LABEL
            } else {
                1024
            };
            if v.chars().count() > max || v.chars().any(char::is_control) {
                return Err(at(format!(
                    "{key} is one line of plain text, of at most {max} characters"
                )));
            }
        }
        let login_dir = match text.login_dir.as_str() {
            "" => None,
            dir => Some(agent::accounts::login_dir(kind, dir, user_home, data, &all).map_err(at)?),
        };
        let program = Some(text.program.clone()).filter(|p| !p.is_empty());
        if kind == AgentKind::Acp && program.is_none() {
            return Err(at(
                "an account of an open ACP agent needs its program".into()
            ));
        }
        let server = account_server(kind, &text).map_err(at)?;
        if kind.needs_model_server() && server.is_none() {
            return Err(at(format!(
                "an account of {} needs base_url and model: it runs on a model server of your own",
                kind.name()
            )));
        }
        // An account is a program and the place of one login: a second name for the same login is a mistake. Two
        // key accounts of one place are not: each has a key of its own.
        let keyed = server.as_ref().is_some_and(|s| s.key.is_some());
        // The same server and model under two context sizes is the same login too.
        let place = |s: &Option<agent::server::ModelServer>| {
            s.clone().map(|s| agent::server::ModelServer {
                context_tokens: None,
                ..s
            })
        };
        if let Some(twin) = out.iter().filter(|_| !keyed).find(|a| {
            a.kind == kind
                && a.login_dir == login_dir
                && a.program == program
                && place(&a.server) == place(&server)
        }) {
            return Err(at(format!(
                "is the same login as the account {}: the same program and login folder",
                twin.id
            )));
        }
        out.push(Account {
            id,
            kind,
            label: text.label,
            login_dir,
            program,
            server,
        });
    }
    Ok(out)
}

/// Refuses an account whose login folder meets one of `projects`, the project folders a running Workroom knows
/// (its database's), besides those of the file that [`accounts_of`] looks at: a login is kept outside every project,
/// where git would take the sign-in into a commit and a task's work copy would show it to the agent.
pub fn logins_outside(accounts: &[Account], projects: &[PathBuf]) -> Result<(), String> {
    for account in accounts {
        let Some(login) = &account.login_dir else {
            continue;
        };
        if let Some(project) = projects
            .iter()
            .find(|p| agent::accounts::folders_meet(login, p))
        {
            return Err(format!(
                "[{ACCOUNTS}.{}]: its login folder {} meets the project {}; a login is kept outside every project",
                account.id,
                login.display(),
                project.display()
            ));
        }
    }
    Ok(())
}

/// A local-model account's server, from `base_url` and `model` of its table: none when neither is written.
///
/// Only an account of Claude Code or Hermes Agent can have one for now. It has no sign-in, so a `login_dir` beside it
/// is refused: a program given both a sign-in and a server of the person's own would send one to the other. `model`
/// is needed with it, and means nothing without it. `context_tokens` is for such an account only: how many tokens its model takes.
fn account_server(
    kind: AgentKind,
    text: &AccountText,
) -> Result<Option<agent::server::ModelServer>, String> {
    if !text.api.is_empty() || !text.key_header.is_empty() {
        let server = key_account_server(kind, text)?;
        if !text.context_tokens.is_empty() {
            return Err(
                "context_tokens is for a local-model account (base_url and model, with no key): an account with \
                 an API key is not given one"
                    .into(),
            );
        }
        return Ok(Some(server));
    }
    if text.base_url.is_empty() {
        return if !text.model.is_empty() {
            Err("model is the model of a local-model account, which also needs base_url (the server's address)".into())
        } else if !text.context_tokens.is_empty() {
            Err(
                "context_tokens is how many tokens the model of a local-model account takes, which also needs \
                 base_url (the server's address) and model: an account with a sign-in runs its maker's models, \
                 whose size the program knows"
                    .into(),
            )
        } else {
            Ok(None)
        };
    }
    if !kind.takes("server") {
        let served: Vec<String> = AgentKind::ALL
            .into_iter()
            .filter(|k| k.takes("server"))
            .map(|k| format!("{} (kind = \"{}\")", k.name(), k.word()))
            .collect();
        return Err(format!(
            "base_url is for an account of {}, the programs Workroom points at a model server of your own for now; \
             {} is not",
            served.join(" or "),
            kind.name()
        ));
    }
    if !text.login_dir.is_empty() {
        return Err(
            "an account has login_dir (a sign-in) or base_url (a model server of your own with no sign-in), not \
             both: a sign-in is never sent to another server"
                .into(),
        );
    }
    if text.model.is_empty() {
        return Err(
            "a local-model account needs model: the model's name as its server knows it".into(),
        );
    }
    let mut server = agent::server::ModelServer::parse(&text.base_url, &text.model)?;
    if !text.context_tokens.is_empty() {
        server.context_tokens = Some(agent::server::context_tokens_ok(&text.context_tokens)?);
    }
    Ok(Some(server))
}

/// The tools (MCP servers) of the file, each checked (`agent::mcp::McpServer::parse`): one of a program and a
/// remote server, nothing in it that looks like a key, and a program given by its path lying where an agent may be
/// shown a file (`agent::entry::mcp_program_place`): not among private files, and not at any account's sign-in
/// (`kept`). Whether the program is there is looked at when a task that uses the tool starts: a tool that is not
/// installed yet does not stop the settings.
pub fn mcp_of(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    kept: &[PathBuf],
) -> Result<Vec<McpServer>, String> {
    let mut out = Vec::new();
    for id in settings.mcp_ids() {
        let at = |why: String| format!("[{MCP}.{id}]: {why}");
        let text = settings.mcp_text(&id).unwrap_or_default();
        let server =
            McpServer::parse(&id, &text.command, &text.args, &text.env, &text.url).map_err(at)?;
        if text.command.starts_with('/') {
            let login_file = settings
                .var("WORKROOM_AGENT_LOGIN_FILE")
                .filter(|f| !f.is_empty() && f != "none")
                .map(PathBuf::from);
            agent::entry::mcp_program_place(
                &text.command,
                user_home,
                data,
                login_file.as_deref(),
                kept,
            )
            .map_err(at)?;
        }
        out.push(server);
    }
    Ok(out)
}

/// A key account's place, from `api`, or `base_url` with `key_header`, of its table.
///
/// The program that speaks the provider's API runs it: for now every row of the table of providers, and every
/// gateway, is Claude Code's. It has no sign-in beside the key: a program given both would send one where the
/// other belongs.
fn key_account_server(
    kind: AgentKind,
    text: &AccountText,
) -> Result<agent::server::ModelServer, String> {
    let server = agent::server::ModelServer::keyed(
        &text.api,
        &text.base_url,
        &text.key_header,
        &text.model,
    )?;
    let wanted = agent::server::APIS
        .iter()
        .find(|a| Some(a.word) == server.key.as_ref().and_then(|k| k.api))
        .map_or(AgentKind::Claude, |a| a.kind);
    if kind != wanted {
        return Err(format!(
            "an account with a key for {} is an account of {} (kind = \"{}\"), the program that speaks its \
             API; {} is not",
            server.place(),
            wanted.name(),
            wanted.word(),
            kind.name()
        ));
    }
    if !text.login_dir.is_empty() {
        return Err(
            "an account has login_dir (a sign-in) or a key (api, or base_url with key_header), not both: a \
             sign-in is never sent beside a key"
                .into(),
        );
    }
    Ok(server)
}

/// What no agent is shown as a tool folder, whichever login it runs with: every account's login folder and sign-in
/// file, and the sign-in file set for every project (`agent.login_file`).
pub fn kept_places(accounts: &[Account], every: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = accounts.iter().flat_map(Account::kept).collect();
    if let Some(file) = every("WORKROOM_AGENT_LOGIN_FILE").filter(|f| !f.is_empty() && f != "none")
    {
        out.push(PathBuf::from(file));
    }
    out
}

/// Every agent as the settings say: the one every project has, each project's own, and what each project sets of its
/// own. Workroom reads them when it starts and again whenever the settings file changes, so a change is used from the
/// next turn of an agent without a restart.
#[derive(Debug, Clone)]
pub struct Agents {
    pub every: AgentEntry,
    pub projects: BTreeMap<String, AgentEntry>,
    pub own: BTreeMap<String, Vec<(&'static str, String)>>,
    /// The agents a person may choose for a task in place of the one its project runs (`agent.kinds`): kinds, and
    /// accounts by their id.
    pub choices: TaskAgents,
    /// The accounts of the settings file, whether or not `agent.kinds` offers them for a task.
    pub accounts: Vec<Account>,
    /// What `agent.kinds` names that is left out because its program is not found, in words for the person.
    pub left_out: Vec<String>,
    /// The organization of each project that is not in the built-in one, by the project's folder.
    pub orgs: BTreeMap<String, String>,
    /// The workflow each project names for its new tasks, by the project's folder.
    pub workflows: BTreeMap<String, String>,
    /// The budgets of the settings file (`budgets.rs`).
    pub budgets: Vec<Budget>,
    /// The word schedules name each project by, by the project's folder.
    pub intakes: BTreeMap<String, String>,
    /// The webhooks, by their id.
    pub hooks: BTreeMap<String, HookText>,
    /// `intake.schedules` is on; `intake.hooks_start` is run.
    pub schedules_on: bool,
    pub hooks_run: bool,
    /// `messages.reach`: `project`, `family` or `off`.
    pub messages_reach: &'static str,
    /// `agent.quiet_minutes`, in seconds: how long a turn may go without a line from its agent; 0 for never.
    pub quiet_secs: u64,
    /// `backup.keep`: how many daily backups are kept; 0 makes none.
    pub backup_keep: usize,
    /// The accounts an item moves along when its account reaches its usage limit ([`FALLBACK`]).
    pub fallback: Vec<String>,
    /// The tools (MCP servers) of the settings file, which a named agent names by their ids.
    pub mcp: Vec<McpServer>,
    /// The settings say the agent's sign-in file is none (`agent.login_file`, or WORKROOM_AGENT_LOGIN_FILE): a
    /// person who set it meant it (an agent on a model server of their own, or with an API key, needs none). This
    /// is not the same as no sign-in file being found, which "Before you start" says apart.
    pub sign_in_none: bool,
    /// `agent.default`: what new work runs as when nobody chooses; empty for what each project runs.
    pub default: String,
}

impl Agents {
    pub fn of(
        settings: &Settings,
        user_home: Option<&Path>,
        data: &Path,
    ) -> Result<Agents, String> {
        let accounts = accounts_of(settings, user_home, data, &[])?;
        let kept = kept_places(&accounts, &|name| settings.var(name));
        let every =
            agent::entry::agent_from_lookup(user_home, data, &|name| settings.var(name), &kept)?;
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
        let orgs = settings.project_orgs();
        let mcp = mcp_of(settings, user_home, data, &kept)?;
        // As `agent::entry` reads it: the word `none`, and an empty word, both leave the agent with no sign-in file.
        let sign_in_none = settings
            .var("WORKROOM_AGENT_LOGIN_FILE")
            .is_some_and(|s| s == "none" || s.is_empty());
        let default = settings
            .var("WORKROOM_AGENT_DEFAULT")
            .map(|w| w.trim().to_string())
            .unwrap_or_default();
        Ok(Agents {
            default,
            sign_in_none,
            budgets: settings.budgets()?,
            mcp,
            workflows: settings.project_workflows(),
            intakes: settings.project_intakes(),
            hooks: settings.hooks(),
            schedules_on: settings.schedules_on(),
            hooks_run: settings.hooks_run(),
            messages_reach: settings.messages_reach(),
            quiet_secs: settings.quiet_secs(),
            backup_keep: settings.backup_keep(),
            fallback: settings.fallback(),
            orgs,
            every,
            projects,
            own,
            choices,
            accounts,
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

    /// The agent named by a kind's word or by an account's id, as offered for a task on the project in `dir`. The
    /// empty word is the project's own. A name that is not offered gives none: never another login of the same kind.
    pub fn of_kind(&self, dir: &str, kind: &str) -> Option<&AgentEntry> {
        if kind.is_empty() {
            return Some(self.for_dir(dir));
        }
        self.offered(dir).into_iter().find(|a| a.id == kind)
    }

    /// The word a task on the project in `dir` runs as when nobody chooses: `agent.default` where the project is
    /// offered it, else the empty word, the project's own. A project whose own agent is set apart (its own
    /// `agent.kind`) keeps it when the default is not offered there.
    pub fn default_word(&self, dir: &str) -> String {
        if self.default.is_empty() {
            return String::new();
        }
        let offered = self.offered(dir);
        if offered.first().is_some_and(|a| a.id == self.default) {
            return String::new();
        }
        if offered.iter().any(|a| a.id == self.default) {
            return self.default.clone();
        }
        String::new()
    }

    /// The account an agent runs as, when it is one of the file's.
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// An offered agent's name for a person: the account's, or the program's.
    pub fn name_of(&self, agent: &AgentEntry) -> String {
        self.account(&agent.id)
            .map(Account::name)
            .unwrap_or_else(|| agent.kind.name().to_string())
    }

    /// The organization the project in `dir` belongs to.
    pub fn org_of(&self, dir: &str) -> &str {
        self.orgs
            .get(dir)
            .map_or(crate::orgs::DEFAULT, String::as_str)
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
    let accounts = accounts_of(settings, user_home, data, &[])?;
    let kept = kept_places(&accounts, &|name| settings.var(name));
    let mut out = BTreeMap::new();
    for dir in settings.project_dirs() {
        let agent = agent::entry::agent_from_lookup(
            user_home,
            data,
            &|name| settings.project_var(&dir, name),
            &kept,
        )
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
        out.insert(dir, agent);
    }
    Ok(out)
}

/// One name of `agent.kinds`: a kind, which is that kind's own default login, or an account of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    Kind(AgentKind),
    Account(Account),
}

/// What a person may choose for a task besides the agent its project runs (`agent.kinds`), each once: kinds by their
/// word and accounts by their id. `acp` is not one: it needs a program of its own, which is set for `agent.kind` or
/// in an account. A word that is neither is refused, not skipped: a task must not quietly lose an agent to a typo.
pub fn chosen(
    every: &dyn Fn(&str) -> Option<String>,
    accounts: &[Account],
) -> Result<Vec<Chosen>, String> {
    let mut out = Vec::new();
    for word in every("WORKROOM_AGENT_KINDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        let one = match accounts.iter().find(|a| a.id == word) {
            Some(account) => Chosen::Account(account.clone()),
            None => {
                let kind = AgentKind::parse(Some(word)).map_err(|why| {
                    format!(
                        "agent.kinds: {}, or the id of an account in [{ACCOUNTS}]",
                        why.trim_start_matches("agent.kind ")
                    )
                })?;
                if kind == AgentKind::Acp {
                    return Err(
                        "agent.kinds: acp needs a program of its own, so it can only be agent.kind or an account"
                            .into(),
                    );
                }
                if kind.needs_model_server() {
                    return Err(format!(
                        "agent.kinds: {} runs on a model server of your own, so it is named by an account \
                         (kind = \"{}\", with base_url and model)",
                        kind.name(),
                        kind.word()
                    ));
                }
                Chosen::Kind(kind)
            }
        };
        if !out.contains(&one) {
            out.push(one);
        }
    }
    Ok(out)
}

/// The value of a setting for an agent that runs as `account`, chosen for a task: the account's own program and
/// sign-in file where it names them, and for the rest what an agent of its kind gets ([`value_for_kind`]): the
/// kind's network list and words, and the project's tool folders, folders shown and rules. An account of an open ACP
/// agent (`acp`) is another program than the one `agent.kind = "acp"` sets these for, and gets no sign-in file, no
/// words and no network list. An account with a login
/// folder is given that folder's sign-in file and no other, whether or not the file is there.
pub fn value_for_account(
    account: &Account,
    name: &str,
    base: &dyn Fn(&str) -> Option<String>,
    every: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    match name {
        // A local-model account has no sign-in and its own network list, whatever is set for its kind
        // (`AgentEntry::with_server` holds the same for the entry that is built).
        "WORKROOM_AGENT_LOGIN_FILE" if account.server.is_some() => Some("none".into()),
        agent::entry::MODEL_SERVER_VAR
            if account.server.as_ref().is_some_and(|s| s.key.is_none()) =>
        {
            Some("1".into())
        }
        "WORKROOM_AGENT_EGRESS" if account.server.is_some() => Some(
            account
                .server
                .iter()
                .flat_map(|s| s.tunnels())
                .map(|(h, p)| format!("{h}:{p}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
        // An open ACP agent's account is a program of its own. The words, sign-in file and network list set for
        // `agent.kind = "acp"` are another program's, so it is given none of them: no sign-in, no words after its
        // program and no network, until an account can name its own.
        "WORKROOM_AGENT_LOGIN_FILE" if account.kind == AgentKind::Acp => Some("none".into()),
        "WORKROOM_AGENT_ARGS" | "WORKROOM_AGENT_EGRESS" if account.kind == AgentKind::Acp => {
            Some(String::new())
        }
        "WORKROOM_AGENT_PROGRAM" if account.program.is_some() => account.program.clone(),
        "WORKROOM_AGENT_LOGIN_FILE" if account.login_dir.is_some() => account
            .login_file()
            .map(|f| f.to_string_lossy().into_owned()),
        _ => value_for_kind(account.kind, name, base, every),
    }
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
/// the projects with no settings of their own), then the kind's word or the account's id, which is the entry's `id`.
/// A kind the project runs anyway is not in it.
pub type TaskAgents = BTreeMap<(String, String), AgentEntry>;

/// The agents a person may choose for a task, and what `agent.kinds` names that is left out: a kind whose program is not
/// found (`found` says whether one is), with words for the person. A missing program does not stop the start: its kind
/// is simply not offered, nor named in "Before you start", until it is installed and Workroom starts again. Any other
/// fault in the settings of a kind still does.
fn agents_to_choose(
    user_home: Option<&Path>,
    data: &Path,
    every: &dyn Fn(&str) -> Option<String>,
    settings: &Settings,
    accounts: &[Account],
    found: &dyn Fn(&str) -> bool,
) -> Result<(TaskAgents, Vec<String>), String> {
    let kinds = chosen(every, accounts)?;
    let kept = kept_places(accounts, every);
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
        for one in &kinds {
            let (kind, id, name) = match one {
                // The project's own kind is its own agent already.
                Chosen::Kind(kind) if *kind == own => continue,
                Chosen::Kind(kind) => (*kind, kind.word().to_string(), kind.name().to_string()),
                Chosen::Account(a) => (a.kind, a.id.clone(), a.name()),
            };
            let lookup = |name: &str| match one {
                Chosen::Kind(kind) => value_for_kind(*kind, name, &base, every),
                Chosen::Account(a) => value_for_account(a, name, &base, every),
            };
            let program = lookup("WORKROOM_AGENT_PROGRAM")
                .filter(|p| !p.is_empty())
                .or_else(|| kind.program().map(str::to_string))
                .unwrap_or_default();
            if !found(&program) {
                let why = format!(
                    "agent.kinds names {id}, but its program `{program}` was not found: tasks are not offered {name} \
                     until it is installed and Workroom starts again"
                );
                if !left_out.contains(&why) {
                    left_out.push(why);
                }
                continue;
            }
            let found = agent::entry::agent_from_lookup(user_home, data, &lookup, &kept);
            // An install of Hermes Agent that cannot be used (gone, half updated, or with a key file among what would
            // be shown) is left out with why, as a program that is not found is: it is not the settings' fault, and
            // it does not stop every other agent.
            if let Err(why) = &found {
                if let Some(problem) = why.strip_prefix(agent::entry::HERMES_INSTALL_PROBLEM) {
                    let why = format!(
                        "agent.kinds names {id}, but Hermes Agent's install cannot be used: {problem}. Tasks are not \
                         offered {name} until it is put right and Workroom starts again or its settings change"
                    );
                    if !left_out.contains(&why) {
                        left_out.push(why);
                    }
                    continue;
                }
            }
            let mut agent = found.map_err(|why| {
                let place = if dir.is_empty() {
                    String::new()
                } else {
                    format!(" in the settings of the project {dir}")
                };
                format!("agent.kinds names {id}{place}: {why}")
            })?;
            // An account's agent is named by the account: its sessions, its record entries and its task.
            agent.id = id.clone();
            if let Chosen::Account(Account {
                server: Some(server),
                ..
            }) = one
            {
                agent = agent.with_server(server.clone());
            }
            out.insert((dir.clone(), id), agent);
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
    let accounts = accounts_of(settings, user_home, data, &[])?;
    agents_to_choose(
        user_home,
        data,
        &|name| settings.var(name),
        settings,
        &accounts,
        &|program| agent::entry::find_program(program).is_some(),
    )
}

fn usage() -> ExitCode {
    eprintln!("usage: workroom config path | list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR get org | set org ID | unset org");
    eprintln!("       workroom config orgs");
    eprintln!("       workroom config project DIR get workflow | set workflow ID | unset workflow");
    eprintln!("       workroom config workflows");
    eprintln!("       workroom config project DIR get intake | set intake WORD | unset intake");
    eprintln!("       workroom config schedules");
    eprintln!("       workroom config hooks");
    eprintln!("settings:");
    for Setting { key, var, what, .. } in SETTINGS {
        eprintln!("  {key:<18} {what}\n  {:<18} (environment: {var})", "");
    }
    eprintln!(
        "a project's own settings, used in place of these for its agents: {}",
        PROJECT_KEYS.join(", ")
    );
    eprintln!("       workroom config account ID list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config account ID key | key remove | key status   [--home DIR]");
    eprintln!(
        "accounts are tables of the file, [accounts.ID] with {}: change one that is there with \
         `workroom config account ID set KEY VALUE`; make a new one from the page or in a text editor",
        ACCOUNT_KEYS.join(", ")
    );
    eprintln!(
        "webhooks are tables of the file, [hooks.ID] with {}: make them from the page's API (POST /api/hooks), which also makes each one's key",
        HOOK_KEYS.join(", ")
    );
    eprintln!(
        "a key account's key is never in the file: `workroom config account ID key` reads it from standard input"
    );
    eprintln!(
        "organizations are folders of files beside the settings file (orgs/ID/org.md, orgs/ID/agents/): `workroom config orgs` reads and checks them"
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
            for Setting { key, var, .. } in SETTINGS {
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
        ["orgs"] => orgs_main(&settings),
        ["workflows"] => workflows_main(),
        ["schedules"] => schedules_main(&settings),
        ["hooks"] => hooks_main(&settings),
        ["project", dir, rest @ ..] => project_main(&mut settings, dir, rest),
        ["account", id, rest @ ..] => match account_field(&mut settings, id, rest) {
            Some(code) => code,
            None => match crate::keys_cli::main(&settings, id, rest) {
                Some(code) => code,
                None => usage(),
            },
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
        ["get", PROJECT_ORG] => {
            println!("{}", settings.project_org(&dir));
            ExitCode::SUCCESS
        }
        ["set", PROJECT_ORG, id] => change_project_org(settings, &dir, Some(id)),
        ["unset", PROJECT_ORG] => change_project_org(settings, &dir, None),
        ["get", PROJECT_WORKFLOW] => match settings.project_workflow(&dir) {
            Some(id) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_WORKFLOW, id] => change_project_workflow(settings, &dir, Some(id)),
        ["unset", PROJECT_WORKFLOW] => change_project_workflow(settings, &dir, None),
        ["get", PROJECT_INTAKE] => match settings.project_intakes().get(&dir) {
            Some(word) => {
                println!("{word}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_INTAKE, word] => change_project_intake(settings, &dir, Some(word)),
        ["unset", PROJECT_INTAKE] => change_project_intake(settings, &dir, None),
        ["list"] => {
            println!("{PROJECT_ORG} = {}", settings.project_org(&dir));
            match settings.project_intakes().get(&dir) {
                Some(word) => println!("{PROJECT_INTAKE} = {word}"),
                None => println!("{PROJECT_INTAKE}   (not set: no schedule names this project)"),
            }
            match settings.project_workflow(&dir) {
                Some(id) => println!("{PROJECT_WORKFLOW} = {id}"),
                None => println!("{PROJECT_WORKFLOW}   (not set: its organization's default)"),
            }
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

/// `workroom config project DIR set org ID`: the organization must be one whose files can be used, so a typing
/// mistake does not leave the project with no agents to offer.
fn change_project_org(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    if let Some(id) = new {
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for organizations: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| crate::orgs::load(&root, id));
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    // The workflow the project names for its new tasks must be one of the organization it goes to, or no task
    // of it could be made.
    let to = new.unwrap_or(crate::orgs::DEFAULT);
    if let Err(why) = workflow_goes_with(settings, dir, to) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    // The built-in organization is the one a project is in without the key.
    settings.put_project_org(dir, new.filter(|id| *id != crate::orgs::DEFAULT));
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            println!(
                "the project {dir} is in the organization {}, in {}",
                settings.project_org(dir),
                path.display()
            );
            println!("A running Workroom uses it for the next task made on the project. Tasks made before keep the organization they were made in.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Whether the workflow the project in `dir` names for its new tasks, when it names one, is one the organization
/// `org` has and can use: a project is not put in an organization where no task of it could be made.
pub(crate) fn workflow_goes_with(settings: &Settings, dir: &str, org: &str) -> Result<(), String> {
    let Some(id) = settings.project_workflow(dir) else {
        return Ok(());
    };
    let Some(root) = crate::orgs::root() else {
        return Ok(());
    };
    crate::workflows::named_usable(&root, org, &id).map_err(|why| {
        format!(
            "the project names the workflow {id:?} for its new tasks, and {why}. Name one of that organization's workflows first (workroom config project DIR set workflow ID), or none (unset workflow)"
        )
    })
}

/// `workroom config project DIR set workflow ID`: the workflow must be one of the project's organization that
/// can be used, so a typing mistake does not leave the project with no task that can be made.
fn change_project_workflow(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    if let Some(id) = new {
        let org = settings.project_org(dir);
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for workflows: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| {
                crate::orgs::load(&root, &org)?;
                match crate::workflows::load(&root, &org, id) {
                    None => Err(format!(
                        "the organization {org:?} has no workflow {id:?} ({} has no {id}.yaml)",
                        crate::workflows::folder_of(&root, &org).display()
                    )),
                    Some(l) => l
                        .usable()
                        .map(|_| ())
                        .map_err(|why| format!("the workflow {id:?} cannot be used: {why}")),
                }
            });
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    settings.put_project_workflow(dir, new);
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            match settings.project_workflow(dir) {
                Some(id) => println!(
                    "new tasks of the project {dir} get the workflow {id}, in {}",
                    path.display()
                ),
                None => println!(
                    "new tasks of the project {dir} get their organization's default workflow, in {}",
                    path.display()
                ),
            }
            println!("A running Workroom uses it for the next task made on the project. Tasks made before keep the workflow they were made with.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config project DIR set intake WORD`: the word a workflow's schedule names this project by.
fn change_project_intake(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    if let Some(word) = new.filter(|w| !crate::workflows::word_ok(w)) {
        eprintln!("workroom config: not saved: {word:?} is not a word: a lower-case letter, then lower-case letters, digits and dashes");
        return ExitCode::FAILURE;
    }
    settings.put_project_intake(dir, new);
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            match new {
                Some(word) => println!(
                    "a schedule of this project's organization that says `project: {word}` makes its items in {dir}, in {}",
                    path.display()
                ),
                None => println!("no schedule names the project {dir}, in {}", path.display()),
            }
            println!("Schedules fire only while intake.schedules is on. A running Workroom uses this at once.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config schedules`: every schedule of every workflow as the files are now, with when it fires next
/// and the project it makes its items in on this machine. Ends with 1 when one would make nothing.
fn schedules_main(settings: &Settings) -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for workflows: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let on = settings.schedules_on();
    println!(
        "intake.schedules is {}",
        if on {
            "on: schedules fire while Workroom runs"
        } else {
            "off: no schedule fires (workroom config set intake.schedules on)"
        }
    );
    let now = ledger::record::now_ts() as i64;
    let intakes = settings.project_intakes();
    let mut wrong = 0;
    for org in crate::orgs::list(&root) {
        if org.org.is_err() {
            continue;
        }
        for l in crate::workflows::list(&root, &org.id) {
            let Ok(w) = l.usable() else {
                continue;
            };
            for s in &w.schedules {
                let dirs: Vec<&String> = intakes
                    .iter()
                    .filter(|(dir, word)| {
                        **word == s.project && settings.project_org(dir) == org.id
                    })
                    .map(|(dir, _)| dir)
                    .collect();
                let next = crate::cron::zone(&s.tz).and_then(|tz| {
                    crate::cron::Cron::parse(&s.cron)?
                        .next_after(now, &tz)
                        .map(crate::cron::utc_text)
                        .ok_or_else(|| "its cron line names no time".to_string())
                });
                let place = match dirs.as_slice() {
                    [dir] => Ok(dir.to_string()),
                    [] => Err(format!(
                        "no project of {} carries the word {:?} (workroom config project DIR set intake {})",
                        org.id, s.project, s.project
                    )),
                    more => Err(format!(
                        "{} projects carry the word {:?}: only one may",
                        more.len(),
                        s.project
                    )),
                };
                let tz = if s.tz.is_empty() { "UTC" } else { &s.tz };
                match (next, place) {
                    (Ok(next), Ok(dir)) => println!(
                        "{}/{}/{}   {} ({tz})   next {next}   in {dir}   overlap: {}",
                        org.id, l.id, s.id, s.cron, s.overlap
                    ),
                    (next, place) => {
                        wrong += 1;
                        println!(
                            "{}/{}/{}   {} ({tz})   MAKES NOTHING: {}",
                            org.id,
                            l.id,
                            s.id,
                            s.cron,
                            next.err().or(place.err()).unwrap_or_default()
                        );
                    }
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config hooks`: every webhook of the settings file, and whether it has a key. Never the key.
fn hooks_main(settings: &Settings) -> ExitCode {
    let home = home_folder(None, settings);
    println!(
        "intake.hooks_start is {}",
        if settings.hooks_run() {
            "run: an item a hook makes runs its first step by itself"
        } else {
            "wait: an item a hook makes waits for you"
        }
    );
    let mut wrong = 0;
    for (id, hook) in settings.hooks() {
        let has_key = home
            .as_deref()
            .is_some_and(|home| crate::hooks::read_key(home, &id).is_some());
        if !has_key {
            wrong += 1;
        }
        println!(
            "{id}   POST /hooks/{id}   in {}{}{}   {}",
            hook.project,
            if hook.workflow.is_empty() {
                String::new()
            } else {
                format!("   workflow {}", hook.workflow)
            },
            if hook.title.is_empty() {
                String::new()
            } else {
                format!("   title {}", hook.title)
            },
            if has_key {
                "key: kept"
            } else {
                "TAKES NOTHING: no key yet (POST /api/hooks/ID/secret makes one)"
            }
        );
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config workflows`: every workflow of every organization as its files are now, with what is wrong
/// with any file. Ends with 1 when a file cannot be used, so a person who edits the files by hand can check them.
fn workflows_main() -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for workflows: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let mut wrong = 0;
    for org in crate::orgs::list(&root) {
        // `orgs/default` is not the built-in organization, and has no workflows of its own.
        if org.id == crate::orgs::DEFAULT && org.folder != root {
            continue;
        }
        let default = crate::workflows::default_of(&root, &org.id);
        println!(
            "{}   {}",
            org.id,
            crate::workflows::folder_of(&root, &org.id).display()
        );
        for l in crate::workflows::list(&root, &org.id) {
            let marks = format!(
                "{}{}",
                if l.builtin() { "   (built in)" } else { "" },
                if l.id == default && (l.builtin() || l.read.is_ok()) {
                    "   (new tasks get this one)"
                } else {
                    ""
                }
            );
            match &l.read {
                Ok(p) => {
                    println!(
                        "  workflow {}   {} ({} steps){marks}",
                        l.id,
                        p.workflow.name,
                        p.workflow.steps.len()
                    );
                    for w in &p.warnings {
                        println!("    note: {}", w.line_text());
                    }
                }
                Err(said) => {
                    wrong += 1;
                    println!("  workflow {}   NOT USED{marks}", l.id);
                    for s in said {
                        println!("    {}", s.line_text());
                    }
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config orgs`: every organization as its files are now, with its named agents and what is wrong with
/// any file. Ends with 1 when a file cannot be used, so a person who edits the files by hand can check them.
fn orgs_main(settings: &Settings) -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for organizations: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let user_home = crate::paths::user_home();
    let accounts = home_folder(None, settings)
        .ok_or_else(|| "no data folder: set home".to_string())
        .and_then(|data| {
            let accounts = accounts_of(settings, user_home.as_deref(), &data, &[])?;
            let kept = kept_places(&accounts, &|name| settings.var(name));
            let tools = mcp_of(settings, user_home.as_deref(), &data, &kept)?;
            Ok((accounts, tools))
        });
    let (accounts, tools) = match accounts {
        Ok(a) => a,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::FAILURE;
        }
    };
    let mut wrong = 0;
    for l in crate::orgs::list(&root) {
        match &l.org {
            Ok(org) => println!("{}   {}   {}", l.id, org.name, l.folder.display()),
            Err(why) => {
                wrong += 1;
                println!("{}   NOT USED: {why}   {}", l.id, l.folder.display());
            }
        }
        for a in &l.agents {
            let read = a
                .agent
                .clone()
                .and_then(|x| x.check_account(&accounts).map(|()| x))
                .and_then(|x| x.check_tools(&tools).map(|()| x));
            match read {
                Ok(x) => println!("  agent {}   {} ({})", a.id, x.name, x.runs_as()),
                Err(why) => {
                    wrong += 1;
                    println!("  agent {}   NOT USED: {why}", a.id);
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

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
            if setting(key).is_some_and(|s| s.at_start) {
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

/// Why a key is refused in an account's table: it is not one of an account's, or it is a key, which is never
/// written in the file. None: it is one of the account's keys.
fn account_key_refused(id: &str, key: &str) -> Option<String> {
    if NOT_IN_THE_FILE.contains(&key.to_ascii_lowercase().as_str()) {
        return Some(format!(
            "{key} in [{ACCOUNTS}.{id}]: a key is never written in the settings file. Give it to \
             `workroom config account {id} key`, which keeps it outside every sandbox"
        ));
    }
    if !ACCOUNT_KEYS.contains(&key) {
        return Some(format!(
            "{key} in [{ACCOUNTS}.{id}] is not something an account has ({})",
            ACCOUNT_KEYS.join(", ")
        ));
    }
    None
}

/// `workroom config account ID list | get KEY | set KEY VALUE | unset KEY`: the keys of an account's table in the
/// file, read and changed one at a time. The account must be in the file already (the page and the API make new
/// ones), and a change is saved only when the whole file passes the checks it is read with, as [`change`] does for
/// a setting: a value they refuse leaves the file as it was. None: the words are not one of these, and a `key`
/// command is [`crate::keys_cli`]'s. These touch the settings file only, so they take no `--home`.
fn account_field(settings: &mut Settings, id: &str, words: &[&str]) -> Option<ExitCode> {
    let text = || {
        let found = settings.account_text(id);
        if found.is_none() {
            eprintln!("workroom config: there is no account {id} in the settings file");
        }
        found
    };
    match words {
        ["list"] => {
            let Some(text) = text() else {
                return Some(ExitCode::FAILURE);
            };
            let set: Vec<_> = text
                .pairs()
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .collect();
            if set.is_empty() {
                println!("the account {id} has nothing set");
            }
            for (key, v) in set {
                println!("{key} = {v}");
            }
            Some(ExitCode::SUCCESS)
        }
        ["get", key] => {
            if let Some(why) = account_key_refused(id, key) {
                eprintln!("workroom config: {why}");
                return Some(ExitCode::FAILURE);
            }
            let Some(text) = text() else {
                return Some(ExitCode::FAILURE);
            };
            // Not set: nothing said, and it ends with 1, as `workroom config get` does.
            let found = text
                .pairs()
                .into_iter()
                .find(|(k, v)| k == key && !v.is_empty())
                .map(|(_, v)| v.to_string());
            match found {
                Some(v) => {
                    println!("{v}");
                    Some(ExitCode::SUCCESS)
                }
                None => Some(ExitCode::from(1)),
            }
        }
        ["set", key, v] => Some(change_account(settings, id, key, Some(v))),
        ["unset", key] => Some(change_account(settings, id, key, None)),
        _ => None,
    }
}

/// `workroom config account ID set KEY VALUE` and `unset KEY`: one key of an account's table changed, the rest of
/// the account kept as it is, and the file written only when the checks pass. An empty value takes the key out, as
/// [`Settings::put_account`] reads it.
fn change_account(settings: &mut Settings, id: &str, key: &str, value: Option<&str>) -> ExitCode {
    if let Some(why) = account_key_refused(id, key) {
        eprintln!("workroom config: {why}");
        return ExitCode::FAILURE;
    }
    let Some(mut text) = settings.account_text(id) else {
        eprintln!("workroom config: there is no account {id} in the settings file");
        return ExitCode::FAILURE;
    };
    let v = value.unwrap_or("").to_string();
    match key {
        "kind" => text.kind = v,
        "label" => text.label = v,
        "login_dir" => text.login_dir = v,
        "program" => text.program = v,
        "base_url" => text.base_url = v,
        "model" => text.model = v,
        "api" => text.api = v,
        "key_header" => text.key_header = v,
        CONTEXT_TOKENS => text.context_tokens = v,
        _ => {
            eprintln!("workroom config: {key} cannot be changed here");
            return ExitCode::FAILURE;
        }
    }
    settings.put_account(id, Some(&text));
    // Checked as `start` would check the file, before anything is written: a value the checks refuse leaves the
    // file as it was.
    if let Err(why) = check_all(settings, None) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match value {
                Some(v) => println!(
                    "[{ACCOUNTS}.{id}] {key} = {} in {}",
                    shown(v),
                    path.display()
                ),
                None => println!("[{ACCOUNTS}.{id}] {key} removed from {}", path.display()),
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

    /// Setup's side panel shows the file's lines as the file has them: a number with no quotes, a string in them.
    #[test]
    fn a_value_is_shown_as_the_file_writes_it() {
        let s =
            from("port = 7595 # the page\n[agent]\negress = \"\"\ndefault = \"local\"\n").unwrap();
        assert_eq!(s.file_text("port").as_deref(), Some("7595"));
        assert_eq!(s.file_text("agent.egress").as_deref(), Some("\"\""));
        assert_eq!(s.file_text("agent.default").as_deref(), Some("\"local\""));
        assert_eq!(s.file_text("agent.program"), None);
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
        assert!(!SETTINGS.iter().any(|s| RETIRED.contains(&s.key)));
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
    fn hooks_are_tables_of_the_file_with_no_key_in_them() {
        let s = from(
            "[hooks.inbox]\nproject = \"/srv/work/letter\"\nworkflow = \"triage\"\norg = \"newsroom\"\ntitle = \"/issue/title\"\n\n\
             [hooks.plain]\nproject = \"/srv/work/game\"\n",
        )
        .unwrap();
        assert_eq!(s.hook_ids(), ["inbox", "plain"]);
        let inbox = s.hook_text("inbox").unwrap();
        assert_eq!(
            (
                inbox.project.as_str(),
                inbox.workflow.as_str(),
                inbox.org.as_str(),
                inbox.title.as_str()
            ),
            ("/srv/work/letter", "triage", "newsroom", "/issue/title")
        );
        assert_eq!(
            s.hooks()["plain"],
            HookText {
                project: "/srv/work/game".into(),
                ..HookText::default()
            }
        );
        // A key, or any other thing a hook does not have, refuses the file: a hook's key is never a setting.
        for (text, said) in [
            (
                "[hooks.a]\nproject = \"/p\"\nsecret = \"whsec_abc\"\n",
                "secret in [hooks.a] is not something a hook has",
            ),
            (
                "[hooks.a]\nproject = \"/p\"\nkey = \"x\"\n",
                "is not something a hook has",
            ),
            ("[hooks.a]\nworkflow = \"w\"\n", "names no project"),
            (
                "[hooks.a]\nproject = \"relative\"\n",
                "a project's absolute folder",
            ),
            (
                "[hooks.a]\nproject = \"/p\"\nworkflow = \"Not A Word\"\n",
                "a workflow's id",
            ),
            (
                "[hooks.a]\nproject = \"/p\"\ntitle = \"issue.title\"\n",
                "a JSON pointer",
            ),
            (
                "[hooks.a]\nproject = \"/p\"\norg = \"../x\"\n",
                "an organization's id",
            ),
            ("[hooks.a]\nproject = 7\n", "must be a string"),
            ("[hooks.\"../x\"]\nproject = \"/p\"\n", "a hook's id is"),
            ("[hooks.UPPER]\nproject = \"/p\"\n", "a hook's id is"),
            ("hooks = \"x\"\n", "a table of webhooks"),
        ] {
            let e = from(text).expect_err(text);
            assert!(e.contains(said), "{text}: {e}");
        }
        // Written as its own table, changed in place, and taken out with the rest kept.
        let mut s = from("# mine\nport = 7500\n").unwrap();
        s.put_hook(
            "inbox",
            Some(&HookText {
                project: "/srv/p".into(),
                title: "/t".into(),
                ..HookText::default()
            }),
        );
        assert_eq!(
            s.doc.to_string(),
            "# mine\nport = 7500\n\n[hooks.inbox]\nproject = \"/srv/p\"\ntitle = \"/t\"\n"
        );
        s.put_hook(
            "inbox",
            Some(&HookText {
                project: "/srv/p".into(),
                workflow: "w".into(),
                ..HookText::default()
            }),
        );
        assert_eq!(s.hook_text("inbox").unwrap().title, "");
        assert_eq!(s.hook_text("inbox").unwrap().workflow, "w");
        check_doc(&s.doc, Path::new("x")).unwrap();
        s.put_hook("inbox", None);
        assert_eq!(s.doc.to_string(), "# mine\nport = 7500\n");
    }

    #[test]
    fn nothing_starts_by_itself_unless_the_machines_settings_say_so() {
        if std::env::var_os("WORKROOM_INTAKE_SCHEDULES").is_some()
            || std::env::var_os("WORKROOM_INTAKE_HOOKS_START").is_some()
        {
            return;
        }
        let none = from("").unwrap();
        assert!(!none.schedules_on() && !none.hooks_run());
        let on = from("[intake]\nschedules = \"on\"\nhooks_start = \"run\"\n").unwrap();
        assert!(on.schedules_on() && on.hooks_run());
        let off = from("[intake]\nschedules = \"off\"\nhooks_start = \"wait\"\n").unwrap();
        assert!(!off.schedules_on() && !off.hooks_run());
        // Any other word is not "on": it is refused when it is saved, and starts nothing if it is in the file.
        let odd = from("[intake]\nschedules = \"yes\"\nhooks_start = \"go\"\n").unwrap();
        assert!(!odd.schedules_on() && !odd.hooks_run());
        for key in [INTAKE_SCHEDULES, INTAKE_HOOKS_START] {
            assert!(
                setting(key).is_some_and(|s| s.widening),
                "{key} shows Before you start again"
            );
            assert!(
                !PROJECT_KEYS.contains(&key),
                "{key} is the machine's, not a project's"
            );
        }
        // The word a schedule names a project by is a word of the project's table, and no setting of its agents.
        let mut s = from("[projects.\"/srv/work/letter\"]\norg = \"newsroom\"\n").unwrap();
        s.put_project_intake("/srv/work/letter", Some("letters"));
        s.put_project_intake("/srv/work/game", Some("game"));
        assert_eq!(
            s.project_intakes().into_iter().collect::<Vec<_>>(),
            [
                ("/srv/work/game".to_string(), "game".to_string()),
                ("/srv/work/letter".to_string(), "letters".to_string())
            ]
        );
        assert!(
            s.project_dirs().is_empty(),
            "it gives a project no settings of its own"
        );
        check_doc(&s.doc, Path::new("x")).unwrap();
        s.put_project_intake("/srv/work/game", None);
        assert_eq!(s.project_intakes().len(), 1);
        let e = from("[projects.\"/srv/p\"]\nintake = \"/srv/other\"\n").unwrap_err();
        assert!(e.contains("the word schedules name this project by"), "{e}");
    }

    #[test]
    fn a_flag_wins_and_every_setting_says_what_decided_it() {
        let s = from("port = 7500\n[agent]\ntools = \"/opt/node\"\n").unwrap();
        let r = s.resolve(&[("home", "/srv/w".into())]);
        assert_eq!(r.len(), SETTINGS.len());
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
    fn a_project_is_in_one_organization_which_is_no_setting_of_its_own() {
        let s = from(
            "[projects.\"/srv/letter\"]\norg = \"newsroom\"\n[projects.\"/srv/game\"]\norg = \"studio\"\nrules.commands = \"ask\"\n",
        )
        .unwrap();
        assert_eq!(s.project_org("/srv/letter"), "newsroom");
        assert_eq!(s.project_org("/srv/elsewhere"), crate::orgs::DEFAULT);
        // The organization changes nothing an agent runs with: a project with only that has no settings of its own.
        assert_eq!(s.project_dirs(), vec!["/srv/game".to_string()]);
        assert!(s.project_values("/srv/letter").is_empty());
        assert_eq!(
            s.project_orgs().into_iter().collect::<Vec<_>>(),
            [
                ("/srv/game".to_string(), "studio".to_string()),
                ("/srv/letter".to_string(), "newsroom".to_string())
            ]
        );
        for bad in [
            "org = \"News Room\"",
            "org = \"../x\"",
            "org = \"\"",
            "org = 3",
            "org.id = \"x\"",
        ] {
            let said = from(&format!("[projects.\"/srv/letter\"]\n{bad}\n")).unwrap_err();
            assert!(said.contains("org"), "{bad}: {said}");
        }
        let mut s = from("").unwrap();
        s.put_project_org("/srv/letter", Some("newsroom"));
        assert_eq!(
            s.doc.to_string(),
            "[projects.\"/srv/letter\"]\norg = \"newsroom\"\n"
        );
        s.put_project("/srv/letter", "rules.commands", Some("ask"));
        s.put_project_org("/srv/letter", None);
        assert_eq!(s.project_org("/srv/letter"), crate::orgs::DEFAULT);
        // The workflow a project names is a second such word, beside its organization.
        assert_eq!(s.project_workflow("/srv/notes"), None);
        s.put_project_workflow("/srv/notes", Some("draft-and-check"));
        s.put_project_org("/srv/notes", Some("newsroom"));
        assert_eq!(
            s.project_workflow("/srv/notes").as_deref(),
            Some("draft-and-check")
        );
        assert_eq!(
            s.project_workflows().into_iter().collect::<Vec<_>>(),
            [("/srv/notes".to_string(), "draft-and-check".to_string())]
        );
        assert!(
            !s.project_dirs().contains(&"/srv/notes".to_string()),
            "neither is a setting of the project's agents"
        );
        s.put_project_workflow("/srv/notes", None);
        assert_eq!(s.project_workflow("/srv/notes"), None);
        assert_eq!(s.project_org("/srv/notes"), "newsroom");
        s.put_project_org("/srv/notes", None);
        for bad in [
            "workflow = \"Draft\"",
            "workflow = \"../x\"",
            "workflow = \"\"",
            "workflow = 3",
            "workflow.id = \"x\"",
        ] {
            let said = from(&format!("[projects.\"/srv/letter\"]\n{bad}\n")).unwrap_err();
            assert!(said.contains("workflow"), "{bad}: {said}");
        }
        assert_eq!(
            s.project_value("/srv/letter", "rules.commands").as_deref(),
            Some("ask")
        );
        s.put_project("/srv/letter", "rules.commands", None);
        assert_eq!(s.doc.to_string(), "");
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
            chosen(&every, &[]).unwrap(),
            vec![
                Chosen::Kind(AgentKind::Copilot),
                Chosen::Kind(AgentKind::Antigravity)
            ],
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
            assert!(chosen(&only, &[]).is_err(), "{bad} is refused");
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
        let (agents, left_out) =
            agents_to_choose(None, Path::new("/srv/data"), &every, &s, &[], &|p| {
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
            agents_to_choose(None, Path::new("/srv/data"), &wrong, &s, &[], &|_| false).is_err(),
            "a fault in the settings themselves still stops the start"
        );
    }

    /// A home folder with a data folder, a project, a stand-in agent program and two login folders with a sign-in
    /// file each, by its real path.
    fn accounts_home(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "workroom-settings-accounts-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        for d in [
            "data",
            "site",
            "bin",
            ".claude",
            "logins/work",
            "logins/team",
        ] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        for f in [
            "bin/agent",
            ".claude/.credentials.json",
            "logins/work/.credentials.json",
            "logins/team/config.json",
        ] {
            std::fs::write(base.join(f), "").unwrap();
        }
        std::fs::canonicalize(base).unwrap()
    }

    #[test]
    fn accounts_are_tables_of_the_file_each_checked() {
        let me = accounts_home("read");
        let data = me.join("data");
        let read = |text: &str| {
            from(text).and_then(|s| accounts_of(&s, Some(&me), &data, &[me.join("site")]))
        };
        let got = read(
            "[accounts.work]\nkind = \"claude\"\nlabel = \"Work plan\"\nlogin_dir = \"~/logins/work\"\n\n\
             [accounts.team]\nkind = \"copilot\"\nlogin_dir = \"~/logins/team\"\nprogram = \"/opt/copilot\"\n\n\
             [accounts.agy-main]\nkind = \"antigravity\"\n",
        )
        .unwrap();
        assert_eq!(
            got.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["work", "team", "agy-main"]
        );
        assert_eq!(
            (got[0].kind, got[0].name(), got[0].login_file()),
            (
                AgentKind::Claude,
                "Work plan".to_string(),
                Some(me.join("logins/work/.credentials.json"))
            )
        );
        assert_eq!(got[1].program.as_deref(), Some("/opt/copilot"));
        assert_eq!(
            got[1].login_file(),
            Some(me.join("logins/team/config.json"))
        );
        assert_eq!(
            (got[2].login_dir.clone(), got[2].login_file()),
            (None, None)
        );
        assert_eq!(read("port = 7500\n").unwrap(), vec![]);
        let full = me.join("logins/work");
        let full = full.to_str().unwrap();
        for (text, why) in [
            ("accounts = \"work\"\n".to_string(), "a table of accounts"),
            ("[accounts]\nwork = \"claude\"\n".into(), "must be a table"),
            ("[accounts.Work]\nkind = \"claude\"\n".into(), "lower-case"),
            ("[accounts.claude]\nkind = \"claude\"\n".into(), "default login"),
            ("[accounts.work]\nkind = \"claude\"\nreach = \"x\"\n".into(), "not something an account has"),
            ("[accounts.work]\nkind = \"claude\"\ntoken = \"x\"\n".into(), "never written in the settings file"),
            ("[accounts.work]\nkind = \"claude\"\nlogin_dir = 7\n".into(), "string in quotes"),
            ("[accounts.work]\nlabel = \"x\"\n".into(), "needs its kind"),
            ("[accounts.work]\nkind = \"gemini\"\n".into(), "kind is one of"),
            (
                "[accounts.agy]\nkind = \"antigravity\"\nlogin_dir = \"~/logins/agy\"\n".into(),
                "one login of this machine",
            ),
            ("[accounts.other]\nkind = \"acp\"\n".into(), "needs its program"),
            (
                "[accounts.other]\nkind = \"acp\"\nprogram = \"/opt/a\"\nlogin_dir = \"~/logins/a\"\n".into(),
                "has no login_dir",
            ),
            ("[accounts.work]\nkind = \"claude\"\nlogin_dir = \"/etc/claude\"\n".into(), "inside your home"),
            ("[accounts.work]\nkind = \"claude\"\nlogin_dir = \"logins/work\"\n".into(), "absolute path"),
            ("[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/data/logins\"\n".into(), "data folder"),
            ("[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/site/.login\"\n".into(), "the project"),
            ("[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/.claude\"\n".into(), "default folder"),
            (
                format!(
                    "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n\n\
                     [accounts.again]\nkind = \"claude\"\nlogin_dir = \"{full}\"\n"
                ),
                "the same login as the account work",
            ),
            (
                format!("[accounts.work]\nkind = \"claude\"\nlabel = \"{}\"\n", "x".repeat(61)),
                "at most 60",
            ),
        ] {
            let said = read(&text).unwrap_err();
            assert!(said.contains(why), "{text:?}: {said}");
        }
        // A project with settings of its own in the file counts as a project, with none handed in.
        let s = from(&format!(
            "[projects.\"{}\"]\nrules.commands = \"allow\"\n\n[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/site/x\"\n",
            me.join("site").display()
        ))
        .unwrap();
        assert!(accounts_of(&s, Some(&me), &data, &[])
            .unwrap_err()
            .contains("the project"));
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn budgets_are_tables_of_the_file_each_checked_and_written_with_numbers_as_numbers() {
        let s = from(
            "[budgets.month]\nscope = \"account:claude\"\nmeasure = \"usd\"\nlimit = 12.5\nperiod = \"month\"\n\n\
             [budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = \"30\"\nperiod = \"total\"\nwarn_at = 90\n",
        )
        .unwrap();
        let all = s.budgets().unwrap();
        assert_eq!(s.budget_ids(), ["month", "each"]);
        assert_eq!(
            (all[0].limit, all[0].warn_at, all[1].limit, all[1].warn_at),
            (12.5, 80, 30.0, 90)
        );
        // A budget that cannot be read refuses the whole file: a mistyped limit is not no limit.
        for (text, why) in [
            ("budgets = \"month\"\n", "a table of budgets"),
            ("[budgets]\nmonth = 5\n", "must be a table"),
            ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\ncap = 3\n", "not something a budget has"),
            ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = true\nperiod = \"day\"\n", "a string in quotes or a number"),
            ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = \"plenty\"\nperiod = \"day\"\n", "above 0"),
            ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nperiod = \"day\"\n", "needs its limit"),
            ("[budgets.m]\nscope = \"everything\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\n", "scope is"),
            ("[budgets.M]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\n", "lower-case"),
        ] {
            let got = from(text).unwrap_err();
            assert!(got.contains(why), "{text}: {got}");
        }
        // Written, changed and taken out, with the rest of the file kept.
        let mut s = from("# mine\nport = 7500\n").unwrap();
        let text = |limit: &str, warn: &str| BudgetText {
            scope: "org:default".into(),
            measure: "usd".into(),
            limit: limit.into(),
            period: "week".into(),
            tz: "UTC".into(),
            warn_at: warn.into(),
        };
        s.put_budget("week", Some(&text("5", "")));
        assert_eq!(
            s.doc.to_string(),
            "# mine\nport = 7500\n\n[budgets.week]\nscope = \"org:default\"\nmeasure = \"usd\"\nlimit = 5\nperiod = \"week\"\ntz = \"UTC\"\n"
        );
        s.put_budget("week", Some(&text("7.5", "90")));
        let written = s.doc.to_string();
        assert!(
            written.contains("limit = 7.5\n") && written.contains("warn_at = 90\n"),
            "{written}"
        );
        assert_eq!(s.budget_text("week"), Some(text("7.5", "90")));
        assert!(check_doc(&s.doc, Path::new("x")).is_ok());
        s.put_budget("week", None);
        assert_eq!(s.doc.to_string(), "# mine\nport = 7500\n");
    }

    #[test]
    fn tools_are_tables_of_the_file_each_checked() {
        let home = accounts_home("mcp");
        let data = home.join("data");
        let kept = vec![home.join("logins/work")];
        let read = |text: &str| from(text).and_then(|s| mcp_of(&s, Some(&home), &data, &kept));
        let both = read(
            "[mcp.docs]\ncommand = \"/opt/mcp/docs-server\"\nargs = [\"--root\", \"/srv/docs\"]\nenv = { DOCS_LANG = \"en\" }\n\n\
             [mcp.search]\nurl = \"https://mcp.example.com/mcp\"\n",
        )
        .unwrap();
        assert_eq!(
            both.iter()
                .map(|m| (m.id.as_str(), m.kind()))
                .collect::<Vec<_>>(),
            [("docs", "stdio"), ("search", "http")]
        );
        assert_eq!(both[1].place(), Some(("mcp.example.com".to_string(), 443)));
        assert_eq!(
            read("port = 7500\n").unwrap(),
            vec![],
            "no table is no tools"
        );
        // The shape of a table: the file is refused whole, as for any key this program does not know.
        for (text, why) in [
            ("mcp = \"docs\"\n", "is a table of tools"),
            (
                "[mcp]\ndocs = \"x\"\n",
                "must be a table with command, args, env, url",
            ),
            ("[mcp.Docs]\ncommand = \"/opt/x\"\n", "not a tool's id"),
            (
                "[mcp.workspace]\ncommand = \"/opt/x\"\n",
                "keeps for a server of its own",
            ),
            // A tool of this name from before Workroom took it: the refusal says how to rename it.
            (
                "[mcp.workroom]\ncommand = \"/opt/x\"\n",
                "[mcp.workroom]: \"workroom\" is the name of Workroom's own server now",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nheaders = { Authorization = \"x\" }\n",
                "no place for a key or a header",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\ntoken = \"x\"\n",
                "is not something a tool has",
            ),
            ("[mcp.docs]\ncommand = 7\n", "must be a string in quotes"),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nargs = \"--root /srv\"\n",
                "a list of strings",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nargs = [1]\n",
                "a list of strings",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nenv = [\"A\"]\n",
                "a table of strings",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nenv = { A = 1 }\n",
                "a table of strings",
            ),
        ] {
            let err = from(text).map(|_| ()).unwrap_err();
            assert!(err.contains(why), "{text}: {err}");
        }
        // What the values mean: refused with the table named.
        let made_up = format!("sk-{}", "Zz9x".repeat(6));
        for (text, why) in [
            ("[mcp.docs]\n".to_string(), "needs command"),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nurl = \"https://a.example\"\n".to_string(),
                "not both",
            ),
            (
                "[mcp.docs]\ncommand = \"bin/x\"\n".to_string(),
                "absolute path",
            ),
            (
                "[mcp.docs]\nurl = \"http://mcp.example.com/mcp\"\n".to_string(),
                "HTTPS only",
            ),
            (
                "[mcp.docs]\nurl = \"https://mcp.example.com/mcp?key=1\"\n".to_string(),
                "no question mark",
            ),
            (
                "[mcp.docs]\nurl = \"https://a:b@mcp.example.com/mcp\"\n".to_string(),
                "name or password",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nenv = { API_KEY = \"x\" }\n".to_string(),
                "looks like a credential by its name",
            ),
            (
                format!("[mcp.docs]\ncommand = \"/opt/x\"\nenv = {{ SETTING = \"{made_up}\" }}\n"),
                "looks like a key",
            ),
            (
                format!("[mcp.docs]\ncommand = \"/opt/x\"\nargs = [\"{made_up}\"]\n"),
                "looks like it holds a key",
            ),
            (
                "[mcp.docs]\ncommand = \"/opt/x\"\nargs = [\"--token\", \"x\"]\n".to_string(),
                "looks like it holds a key",
            ),
            (
                format!("[mcp.docs]\ncommand = \"{}/.claude/x\"\n", home.display()),
                "~/.claude",
            ),
            (
                format!(
                    "[mcp.docs]\ncommand = \"{}/logins/work/x\"\n",
                    home.display()
                ),
                "one of your accounts",
            ),
            (
                format!("[mcp.docs]\ncommand = \"{}/data/x\"\n", home.display()),
                "data folder",
            ),
        ] {
            let err = read(&text).unwrap_err();
            assert!(
                err.starts_with("[mcp.docs]: ") && err.contains(why),
                "{text}: {err}"
            );
        }
        // A program that is not installed yet does not stop the settings: it is said when a task would use it.
        assert!(read("[mcp.docs]\ncommand = \"/opt/not-there-yet\"\n").is_ok());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_tool_is_written_as_its_own_table_and_taken_out_with_the_rest_kept() {
        let mut s = from("# mine\nport = 7500\n\n[agent]\nkinds = \"copilot\"  # more\n").unwrap();
        let docs = McpText {
            command: "/opt/mcp/docs-server".into(),
            args: vec!["--root".into(), "/srv/docs".into()],
            env: vec![("DOCS_LANG".into(), "en".into())],
            url: String::new(),
        };
        s.put_mcp("docs", Some(&docs));
        let text = s.doc.to_string();
        assert!(
            text.contains(
                "[mcp.docs]\ncommand = \"/opt/mcp/docs-server\"\nargs = [\"--root\", \"/srv/docs\"]\nenv = { DOCS_LANG = \"en\" }\n"
            ) && !text.contains("url")
                && !text.contains("[mcp]\n"),
            "{text}"
        );
        assert!(text.starts_with("# mine\nport = 7500\n") && text.contains("# more"));
        check_doc(&s.doc, Path::new("x")).unwrap();
        assert_eq!(s.mcp_ids(), ["docs"]);
        assert_eq!(s.mcp_text("docs"), Some(docs));
        let search = McpText {
            url: "https://mcp.example.com/mcp".into(),
            ..McpText::default()
        };
        // A change in place: what is emptied is taken out.
        s.put_mcp("docs", Some(&search));
        let text = s.doc.to_string();
        assert!(
            text.contains("[mcp.docs]\nurl = \"https://mcp.example.com/mcp\"\n")
                && !text.contains("command")
                && !text.contains("args")
                && !text.contains("env"),
            "{text}"
        );
        s.put_mcp("docs", None);
        let text = s.doc.to_string();
        assert!(
            !text.contains("mcp") && text.contains("kinds = \"copilot\""),
            "{text}"
        );
        s.put_mcp("gone", None);
        assert_eq!(s.mcp_text("docs"), None);
    }

    #[test]
    fn an_account_is_written_as_its_own_table_and_taken_out_with_the_rest_kept() {
        let mut s = from("# mine\nport = 7500\n\n[agent]\nkinds = \"copilot\"  # more\n").unwrap();
        let work = AccountText {
            kind: "claude".into(),
            label: "Work plan".into(),
            login_dir: "~/.claude-work".into(),
            ..AccountText::default()
        };
        s.put_account("work", Some(&work));
        let text = s.doc.to_string();
        assert!(
            text.contains(
                "[accounts.work]\nkind = \"claude\"\nlabel = \"Work plan\"\nlogin_dir = \"~/.claude-work\"\n"
            ) && !text.contains("program")
                && !text.contains("[accounts]\n"),
            "{text}"
        );
        assert!(text.starts_with("# mine\nport = 7500\n") && text.contains("# more"));
        check_doc(&s.doc, Path::new("x")).unwrap();
        assert_eq!(s.account_ids(), ["work"]);
        assert_eq!(s.account_text("work"), Some(work.clone()));
        // A change in place: an emptied value is taken out, the rest stays.
        s.put_account(
            "work",
            Some(&AccountText {
                label: String::new(),
                ..work
            }),
        );
        assert!(!s.doc.to_string().contains("label"));
        s.put_account("work", None);
        let text = s.doc.to_string();
        assert!(
            !text.contains("accounts") && text.contains("kinds = \"copilot\""),
            "{text}"
        );
        s.put_account("gone", None);
        assert_eq!(s.account_text("work"), None);
    }

    #[test]
    fn an_account_named_hermes_of_another_kind_is_read_as_before() {
        let me = accounts_home("named-hermes");
        let data = me.join("data");
        let program = me.join("bin/agent");
        std::fs::write(&program, "\x7fELF").unwrap();
        // A file written before Workroom knew Hermes Agent: `hermes` was a free name, and is one still, since
        // Hermes Agent has no default login of its own that the name would stand for.
        let s = from(&format!(
            "[agent]\nkinds = \"hermes\"\n\n[accounts.hermes]\nkind = \"acp\"\nprogram = \"{}\"\n",
            program.display()
        ))
        .unwrap();
        let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
        assert_eq!(
            accounts
                .iter()
                .map(|a| (a.id.as_str(), a.kind))
                .collect::<Vec<_>>(),
            [("hermes", AgentKind::Acp)]
        );
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let (choices, _) =
            agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
        assert_eq!(
            choices[&(String::new(), "hermes".to_string())].kind,
            AgentKind::Acp
        );
        // The words of the programs that have a default login are no account's still.
        assert!(
            from("[accounts.claude]\nkind = \"acp\"\nprogram = \"/x\"\n")
                .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
                .unwrap_err()
                .contains("default login")
        );
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn a_hermes_install_that_cannot_be_used_leaves_out_its_account_and_no_other() {
        let me = accounts_home("hermes-broken");
        let data = me.join("data");
        // Not a launcher of Hermes Agent 1.0 or later: a broken or half-updated install, as `hermes::find` sees it.
        let launcher = me.join("bin/hermes");
        std::fs::write(&launcher, "#!/bin/sh\necho old\n").unwrap();
        // Claude Code named by its path, so the check does not hang on what this machine's PATH holds.
        let claude = me.join("bin/claude");
        std::fs::write(&claude, "\x7fELF").unwrap();
        let s = from(&format!(
            "[agent]\nkinds = \"work, local\"\n\n\
             [accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\nprogram = \"{}\"\n\n\
             [accounts.local]\nkind = \"hermes\"\nbase_url = \"http://127.0.0.1:8080\"\nmodel = \"m\"\nprogram = \"{}\"\n",
            claude.display(),
            launcher.display(),
        ))
        .unwrap();
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
        let (choices, left_out) =
            agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
        assert!(
            choices.contains_key(&(String::new(), "work".to_string()))
                && !choices.contains_key(&(String::new(), "local".to_string())),
            "{:?}",
            choices.keys().collect::<Vec<_>>()
        );
        assert!(
            left_out.len() == 1
                && left_out[0].contains("agent.kinds names local")
                && left_out[0].contains("is not the launcher of Hermes Agent"),
            "{left_out:?}"
        );
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn an_open_acp_account_gets_nothing_of_the_acp_agent_of_the_settings() {
        let me = accounts_home("acp");
        let data = me.join("data");
        let (base, other) = (me.join("bin/agent"), me.join("bin/other"));
        std::fs::write(&other, "\x7fELF").unwrap();
        let login = me.join(".claude/.credentials.json");
        let s = from(&format!(
            "[agent]\nkind = \"acp\"\nprogram = \"{}\"\nargs = \"--acp --profile work\"\nlogin_file = \"{}\"\n\
             egress = \"llm.example.com:443\"\nkinds = \"other\"\n\n\
             [accounts.other]\nkind = \"acp\"\nprogram = \"{}\"\n",
            base.display(),
            login.display(),
            other.display(),
        ))
        .unwrap();
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
        let (choices, _) =
            agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
        let account = &choices[&(String::new(), "other".to_string())];
        assert_eq!(account.program, std::fs::canonicalize(&other).unwrap());
        assert!(account.args.is_empty(), "{:?}", account.args);
        assert_eq!(account.login_file, None, "not the ACP agent's sign-in");
        assert!(account.egress.is_empty(), "{:?}", account.egress);
    }

    #[test]
    fn a_task_on_an_account_gets_that_accounts_sign_in_and_never_another() {
        let me = accounts_home("entries");
        let data = me.join("data");
        let program = me.join("bin/agent");
        let default_login = me.join(".claude/.credentials.json");
        let s = from(&format!(
            "[agent]\nprogram = \"{}\"\nlogin_file = \"{}\"\negress = \"api.anthropic.com:443\"\n\
             kinds = \"work, team, work\"\n\n\
             [projects.\"/srv/game\"]\nrules.commands = \"allow\"\n\n\
             [accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n\n\
             [accounts.team]\nkind = \"copilot\"\nlabel = \"Team\"\nlogin_dir = \"~/logins/team\"\nprogram = \"{}\"\n\n\
             [accounts.spare]\nkind = \"claude\"\nlogin_dir = \"~/logins/spare\"\n",
            program.display(),
            default_login.display(),
            program.display(),
        ))
        .unwrap();
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
        assert_eq!(
            chosen(&every, &accounts)
                .unwrap()
                .iter()
                .map(|c| match c {
                    Chosen::Account(a) => a.id.clone(),
                    Chosen::Kind(k) => k.word().to_string(),
                })
                .collect::<Vec<_>>(),
            ["work", "team"],
            "each account once, in the order given"
        );
        let (choices, left_out) =
            agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        let work = &choices[&(String::new(), "work".to_string())];
        assert_eq!((work.id.as_str(), work.kind), ("work", AgentKind::Claude));
        assert_eq!(
            work.login_file,
            Some(me.join("logins/work/.credentials.json")),
            "the account's own sign-in file, not the one set for every project"
        );
        assert_eq!(
            work.egress,
            vec![("api.anthropic.com".to_string(), 443)],
            "its kind's network list"
        );
        let team = &choices[&(String::new(), "team".to_string())];
        assert_eq!((team.id.as_str(), team.kind), ("team", AgentKind::Copilot));
        assert_eq!(team.login_file, Some(me.join("logins/team/config.json")));
        assert_eq!(team.login_link(), Some(".copilot/config.json"));
        assert!(team
            .egress
            .contains(&("api.githubcopilot.com".to_string(), 443)));
        // In a project with rules of its own the account runs with those rules.
        let in_game = &choices[&("/srv/game".to_string(), "work".to_string())];
        assert_eq!(in_game.rules.commands, agent::rules::Answer::Allow);
        assert_eq!(work.rules.commands, agent::rules::Answer::Ask);
        // Every entry, whichever login it runs with, keeps every account's sign-in out of its tool folders.
        for place in [
            me.join("logins/work"),
            me.join("logins/team/config.json"),
            me.join("logins/spare/.credentials.json"),
            default_login.clone(),
        ] {
            assert!(
                work.kept.contains(&place) && team.kept.contains(&place),
                "{place:?}"
            );
        }
        // An account whose sign-in file is not there yet is still given its own file's place, and so no sign-in:
        // never the default login in its stead.
        let spare = accounts.iter().find(|a| a.id == "spare").unwrap();
        let as_spare = |n: &str| value_for_account(spare, n, &every, &every);
        assert_eq!(
            as_spare("WORKROOM_AGENT_LOGIN_FILE"),
            Some(
                me.join("logins/spare/.credentials.json")
                    .to_string_lossy()
                    .into_owned()
            )
        );
        assert_eq!(
            as_spare("WORKROOM_AGENT_EGRESS").as_deref(),
            Some("api.anthropic.com:443")
        );
        // Choosing: by the account's id, or by the kind's word for the default login; a name that is not offered
        // gives no agent, never another login of the same kind.
        let agents = Agents {
            every: agent::entry::agent_from_lookup(Some(&me), &data, &every, &[]).unwrap(),
            projects: BTreeMap::new(),
            own: BTreeMap::new(),
            choices,
            accounts: accounts.clone(),
            left_out: vec![],
            orgs: BTreeMap::new(),
            workflows: BTreeMap::new(),
            budgets: vec![],
            intakes: BTreeMap::new(),
            hooks: BTreeMap::new(),
            schedules_on: false,
            hooks_run: false,
            messages_reach: "project",
            quiet_secs: 30 * 60,
            backup_keep: 7,
            fallback: Vec::new(),
            mcp: vec![],
            sign_in_none: false,
            default: String::new(),
        };
        assert_eq!(agents.of_kind("/srv/x", "work").unwrap().id, "work");
        assert_eq!(
            agents.of_kind("/srv/x", "claude").unwrap().login_file,
            Some(default_login.clone())
        );
        assert_eq!(agents.of_kind("/srv/x", "").unwrap().id, "claude");
        assert!(
            agents.of_kind("/srv/x", "spare").is_none(),
            "not named in agent.kinds"
        );
        assert!(agents.of_kind("/srv/x", "gone").is_none());
        assert_eq!(
            agents
                .offered("/srv/x")
                .iter()
                .map(|a| agents.name_of(a))
                .collect::<Vec<_>>(),
            ["Claude Code", "Team", "Claude Code (work)"]
        );
        // What new work runs as when nobody chooses: the project's own (the empty word) until agent.default names
        // an offered one; one that is not offered there is not used, and the project's own is never named by it.
        assert_eq!(agents.default_word("/srv/x"), "");
        let mut agents = agents;
        agents.default = "work".into();
        assert_eq!(agents.default_word("/srv/x"), "work");
        assert_eq!(
            agents
                .of_kind("/srv/x", &agents.default_word("/srv/x"))
                .unwrap()
                .id,
            "work"
        );
        agents.default = "claude".into();
        assert_eq!(
            agents.default_word("/srv/x"),
            "",
            "the project's own is the empty word"
        );
        agents.default = "spare".into();
        assert_eq!(agents.default_word("/srv/x"), "", "spare is not offered");
        // The setting names what is offered, or the start is refused: a task must not quietly run as another.
        let with = |word: &'static str| {
            move |n: &str| {
                if n == "WORKROOM_AGENT_DEFAULT" {
                    Some(word.to_string())
                } else {
                    every(n)
                }
            }
        };
        assert!(default_ok(&with("work"), &accounts).is_ok());
        assert!(default_ok(&with("team"), &accounts).is_ok());
        assert!(default_ok(&with("claude"), &accounts).is_ok());
        assert!(default_ok(&with(""), &accounts).is_ok());
        let said = default_ok(&with("spare"), &accounts).unwrap_err();
        assert!(
            said.contains("agent.default") && said.contains("\"spare\"") && said.contains("work"),
            "{said}"
        );
        assert!(default_ok(&with("gone"), &accounts).is_err());
        // A name in agent.kinds that is neither a kind nor an account stops the start: so does an account taken out
        // of the file while agent.kinds still names it.
        let fewer: Vec<Account> = accounts
            .iter()
            .filter(|a| a.id != "team")
            .cloned()
            .collect();
        let said = agents_to_choose(Some(&me), &data, &every, &s, &fewer, &|_| true).unwrap_err();
        assert!(
            said.contains("\"team\"") && said.contains("the id of an account"),
            "{said}"
        );
        // An account whose program is not found is left out with words, as a kind is.
        let (none, left_out) =
            agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| false).unwrap();
        assert!(
            none.is_empty()
                && left_out
                    .iter()
                    .any(|w| w.contains("agent.kinds names team"))
        );
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn a_key_account_names_where_its_key_goes_and_never_the_key() {
        let me = accounts_home("keyed");
        let data = me.join("data");
        let read = |table: &str| {
            from(&format!("[accounts.api]\n{table}"))
                .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
        };
        let api = read("kind = \"claude\"\napi = \"anthropic\"\n")
            .unwrap()
            .remove(0);
        let server = api.server.clone().unwrap();
        assert_eq!(
            (
                server.base_url().as_str(),
                server.key.as_ref().map(|k| k.header.as_str())
            ),
            ("https://api.anthropic.com:443", Some("x-api-key"))
        );
        assert_eq!((api.login_file(), api.sign_in_command()), (None, None));
        let gate = read(
            "kind = \"claude\"\nbase_url = \"https://llm.example.org:8443\"\nkey_header = \"Authorization\"\nmodel = \"m1\"\n",
        )
        .unwrap()
        .remove(0);
        let server = gate.server.clone().unwrap();
        assert_eq!(
            (
                server.place().as_str(),
                server.model.as_str(),
                server.key.unwrap().header.as_str()
            ),
            ("llm.example.org:8443", "m1", "authorization")
        );
        // Without key_header the same address is a server that wants no key, reached by a tunnel as before.
        let plain = read(
            "kind = \"claude\"\nbase_url = \"https://llm.example.org:8443\"\nmodel = \"m1\"\n",
        )
        .unwrap()
        .remove(0);
        assert_eq!(plain.server.unwrap().key, None);
        for (table, why) in [
            // The key itself, under any name a person might try, is refused with where it goes instead.
            ("kind = \"claude\"\napi = \"anthropic\"\nkey = \"made-up\"\n", "never written in the settings file"),
            ("kind = \"claude\"\napi = \"anthropic\"\napi_key = \"made-up\"\n", "never written in the settings file"),
            ("kind = \"claude\"\napi = \"anthropic\"\nToken = \"made-up\"\n", "never written in the settings file"),
            ("kind = \"claude\"\napi = \"openai\"\n", "known by name"),
            ("kind = \"copilot\"\napi = \"anthropic\"\n", "an account of Claude Code"),
            ("kind = \"claude\"\napi = \"anthropic\"\nlogin_dir = \"~/logins/x\"\n", "not both"),
            ("kind = \"claude\"\napi = \"anthropic\"\nbase_url = \"https://llm.example.org\"\n", "in place of api"),
            ("kind = \"claude\"\napi = \"anthropic\"\nkey_header = \"x-api-key\"\n", "in place of api"),
            ("kind = \"claude\"\nkey_header = \"x-api-key\"\n", "also needs base_url"),
            ("kind = \"claude\"\nbase_url = \"http://llm.example.org\"\nkey_header = \"x-api-key\"\n", "HTTPS only"),
            ("kind = \"claude\"\nbase_url = \"https://k@llm.example.org\"\nkey_header = \"x-api-key\"\n", "name or password"),
            ("kind = \"claude\"\nbase_url = \"https://llm.example.org\"\nkey_header = \"host\"\n", "cannot take a key"),
            ("kind = \"claude\"\nbase_url = \"https://llm.example.org\"\nkey_header = \"x key\"\n", "a header is named"),
        ] {
            let said = read(table).unwrap_err();
            assert!(said.contains(why), "{table}: {said}");
            assert!(!said.contains("made-up"), "what was written as a key is not said back: {said}");
        }
        // Two keys for one provider are two accounts.
        let two = read("kind = \"claude\"\napi = \"anthropic\"\n\n[accounts.second]\nkind = \"claude\"\napi = \"anthropic\"\n");
        assert_eq!(two.unwrap().len(), 2);
        // Its agent: no sign-in, no tunnel at all, and the place behind the bridge.
        let lookup = |name: &str| value_for_account(&api, name, &|_| None, &|_| None);
        assert_eq!(lookup("WORKROOM_AGENT_LOGIN_FILE").as_deref(), Some("none"));
        assert_eq!(lookup("WORKROOM_AGENT_EGRESS").as_deref(), Some(""));
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn a_local_model_account_can_say_how_many_tokens_its_model_takes() {
        let me = accounts_home("context");
        let data = me.join("data");
        let read = |table: &str| {
            from(&format!("[accounts.local]\n{table}"))
                .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
        };
        const LOCAL: &str =
            "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\n";
        let tokens = |table: &str| {
            read(table).map(|mut a| a.remove(0).server.unwrap().context_tokens.map(|n| n.get()))
        };
        assert_eq!(tokens(LOCAL), Ok(None));
        // A number, as a person writes it, and the same in quotes.
        for line in [
            "context_tokens = 131072",
            "context_tokens = \"131072\"",
            "context_tokens = 131_072",
        ] {
            assert_eq!(
                tokens(&format!("{LOCAL}{line}\n")),
                Ok(Some(131_072)),
                "{line}"
            );
        }
        assert_eq!(
            tokens(&format!("{LOCAL}context_tokens = 1024\n")),
            Ok(Some(1024))
        );
        assert_eq!(
            tokens(&format!("{LOCAL}context_tokens = 10000000\n")),
            Ok(Some(10_000_000))
        );
        for (table, why) in [
            (format!("{LOCAL}context_tokens = 1023\n"), "a whole number from 1024 to 10000000"),
            (format!("{LOCAL}context_tokens = 0\n"), "a whole number from 1024 to 10000000"),
            (format!("{LOCAL}context_tokens = -131072\n"), "a whole number from 1024 to 10000000"),
            (format!("{LOCAL}context_tokens = 10000001\n"), "a whole number from 1024 to 10000000"),
            (format!("{LOCAL}context_tokens = \"131k\"\n"), "a whole number from 1024 to 10000000"),
            (format!("{LOCAL}context_tokens = 131072.0\n"), "must be a whole number"),
            (format!("{LOCAL}context_tokens = true\n"), "must be a whole number"),
            (format!("{LOCAL}context_tokens = [131072]\n"), "must be a whole number"),
            // Only a local-model account has one: not an account with a sign-in, of any program, and not one
            // with an API key.
            ("kind = \"claude\"\ncontext_tokens = 131072\n".to_string(), "also needs base_url"),
            (
                "kind = \"claude\"\nlogin_dir = \"~/logins/x\"\ncontext_tokens = 131072\n".to_string(),
                "also needs base_url",
            ),
            ("kind = \"copilot\"\ncontext_tokens = 131072\n".to_string(), "also needs base_url"),
            (
                "kind = \"copilot\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\ncontext_tokens = 131072\n"
                    .to_string(),
                "account of Claude Code",
            ),
            (
                "kind = \"claude\"\napi = \"anthropic\"\ncontext_tokens = 131072\n".to_string(),
                "an API key is not given one",
            ),
            (
                "kind = \"claude\"\nbase_url = \"https://llm.example.org\"\nkey_header = \"x-api-key\"\n\
                 context_tokens = 131072\n"
                    .to_string(),
                "an API key is not given one",
            ),
        ] {
            let said = read(&table).unwrap_err();
            assert!(said.contains(why), "{table}: {said}");
        }
        // The same server and model under another size is still the same login twice.
        let twin = read(&format!(
            "{LOCAL}\n[accounts.other]\n{LOCAL}context_tokens = 65536\n"
        ));
        assert!(twin.unwrap_err().contains("the same login"));
        // Written by the program it is a number in the file, read back as it was given, and taken out when empty.
        let mut s = from(&format!("[accounts.local]\n{LOCAL}")).unwrap();
        let mut text = s.account_text("local").unwrap();
        assert_eq!(text.context_tokens, "");
        text.context_tokens = "65536".into();
        s.put_account("local", Some(&text));
        assert!(
            s.doc.to_string().contains("\ncontext_tokens = 65536\n"),
            "{}",
            s.doc
        );
        assert_eq!(s.account_text("local").unwrap().context_tokens, "65536");
        text.context_tokens.clear();
        s.put_account("local", Some(&text));
        assert!(!s.doc.to_string().contains("context_tokens"));
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn a_local_model_account_names_a_server_and_a_model_and_no_sign_in() {
        let me = accounts_home("server");
        let data = me.join("data");
        let read = |table: &str| {
            from(&format!("[accounts.local]\n{table}"))
                .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
        };
        let local = read(
            "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen3-coder\"\n",
        )
        .unwrap()
        .remove(0);
        let server = local.server.clone().unwrap();
        assert_eq!(
            (server.base_url().as_str(), server.model.as_str()),
            ("http://127.0.0.1:8010", "qwen3-coder")
        );
        assert_eq!(
            (local.login_file(), local.sign_in_command(), local.env()),
            (None, None, None),
            "nothing to sign in to"
        );
        for (table, why) in [
            (
                "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\nlogin_dir = \"~/logins/x\"\n",
                "not both",
            ),
            ("kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\n", "needs model"),
            ("kind = \"claude\"\nmodel = \"m\"\n", "also needs base_url"),
            (
                "kind = \"copilot\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\n",
                "account of Claude Code",
            ),
            (
                "kind = \"claude\"\nbase_url = \"http://key@127.0.0.1:8010\"\nmodel = \"m\"\n",
                "name or password",
            ),
            (
                "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010/v1\"\nmodel = \"m\"\n",
                "no path",
            ),
            (
                "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"two words\"\n",
                "a model is named",
            ),
            (
                "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\nreach = \"x\"\n",
                "not something an account has",
            ),
        ] {
            let said = read(table).unwrap_err();
            assert!(said.contains(why), "{table}: {said}");
        }
        // Two accounts on one server with two models are two accounts; the same server and model twice is one.
        let two = "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"a\"\n\n[accounts.other]\n\
                   kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = ";
        assert_eq!(read(&format!("{two}\"b\"\n")).unwrap().len(), 2);
        assert!(read(&format!("{two}\"a\"\n"))
            .unwrap_err()
            .contains("the same login"));

        // Its agent: no sign-in file and its own network list, whatever is set for its kind and though the default
        // login's file is there.
        let default_login = me.join(".claude/.credentials.json");
        std::fs::create_dir_all(default_login.parent().unwrap()).unwrap();
        std::fs::write(&default_login, "x").unwrap();
        let s = from(&format!(
            "[agent]\nprogram = \"{0}\"\nlogin_file = \"{1}\"\negress = \"api.anthropic.com:443,example.com:443\"\n\
             kinds = \"local, tls, work\"\n\n\
             [accounts.local]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n\n\
             [accounts.tls]\nkind = \"claude\"\nbase_url = \"https://llm.example.org\"\nmodel = \"qwen\"\n\n\
             [accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n",
            me.join("bin/agent").display(),
            default_login.display(),
        ))
        .unwrap();
        let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
        let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
        let (choices, _) =
            agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
        let of = |id: &str| &choices[&(String::new(), id.to_string())];
        let local = of("local");
        assert_eq!(
            local.login_file, None,
            "no sign-in, the default login's neither"
        );
        assert!(local.egress.is_empty(), "no tunnel to any place");
        assert_eq!(local.reaches(), ["127.0.0.1:8010"]);
        assert_eq!(
            local.server.as_ref().and_then(|s| s.joined()),
            Some(("127.0.0.1".to_string(), 8010))
        );
        let tls = of("tls");
        assert_eq!(tls.login_file, None);
        assert_eq!(tls.egress, vec![("llm.example.org".to_string(), 443)]);
        assert_eq!(tls.server.as_ref().and_then(|s| s.joined()), None);
        // An account with a sign-in beside them is as before: its sign-in, its kind's list, and no server.
        let work = of("work");
        assert_eq!(work.server, None);
        assert_eq!(work.egress.len(), 2);
        assert_eq!(
            work.login_file,
            Some(me.join("logins/work/.credentials.json"))
        );
        std::fs::remove_dir_all(me).unwrap();
    }

    #[test]
    fn a_tool_folder_that_holds_a_second_accounts_sign_in_stops_the_settings() {
        let me = accounts_home("tools");
        let data = me.join("data");
        std::fs::create_dir_all(me.join("logins/work/tools")).unwrap();
        std::fs::create_dir_all(me.join("tools")).unwrap();
        let text = |tools: &Path, account: bool| {
            format!(
                "[agent]\nprogram = \"{}\"\nlogin_file = \"none\"\ntools = \"{}\"\n{}",
                me.join("bin/agent").display(),
                tools.display(),
                if account {
                    "\n[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n"
                } else {
                    ""
                }
            )
        };
        let agents = |tools: &Path, account: bool| {
            Agents::of(&from(&text(tools, account)).unwrap(), Some(&me), &data)
        };
        // The default login's agent is refused a tool folder that holds, or lies in, the second account's login.
        for tools in [
            me.join("logins"),
            me.join("logins/work"),
            me.join("logins/work/tools"),
        ] {
            assert!(
                agents(&tools, false).is_ok(),
                "{tools:?} without the account"
            );
            let said = agents(&tools, true).unwrap_err();
            assert!(
                said.contains("the sign-in of one of your accounts"),
                "{tools:?}: {said}"
            );
        }
        assert!(agents(&me.join("tools"), true).is_ok());
        std::fs::remove_dir_all(me).unwrap();
    }

    /// The settings that say `login_file = "none"` are a person's word, not a sign-in file that went missing;
    /// "Before you start" says the two apart (`consent.rs`).
    #[test]
    fn a_sign_in_the_settings_say_none_is_not_read_as_one_that_is_missing() {
        let me = accounts_home("sign-in-none");
        let data = me.join("data");
        let said = |setting: &str| {
            let text = format!(
                "[agent]\nprogram = \"{}\"\n{setting}\n",
                me.join("bin/agent").display()
            );
            Agents::of(&from(&text).unwrap(), Some(&me), &data)
                .unwrap()
                .sign_in_none
        };
        assert!(said("login_file = \"none\""), "the settings say none");
        // An empty word is none too, as `agent::entry` reads it.
        assert!(
            said("login_file = \"\""),
            "an empty login_file leaves the agent with no sign-in"
        );
        assert!(
            !said(""),
            "no login_file is set (the account's own file is there)"
        );
        assert!(
            !said(&format!(
                "login_file = \"{}\"",
                me.join(".claude/.credentials.json").display()
            )),
            "a file is named"
        );
        std::fs::remove_dir_all(me).unwrap();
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
        for Setting { key, var, .. } in SETTINGS {
            assert_eq!(env_of_key(key), Some(var));
            assert_eq!(key_of_env(var), Some(key));
        }
        for k in PROJECT_KEYS {
            assert!(
                setting(k).is_some_and(|s| s.widening),
                "a project's own setting widens: {k}"
            );
        }
        for (key, _) in CHOICE_LABELS {
            assert!(
                setting(key).is_some_and(|s| matches!(s.shape, Shape::Word(_))),
                "{key}"
            );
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

    #[test]
    fn the_lists_the_table_makes_are_the_ones_it_replaced() {
        let keys = |f: fn(&Setting) -> bool| -> Vec<&str> {
            SETTINGS.iter().filter(|s| f(s)).map(|s| s.key).collect()
        };
        assert_eq!(
            keys(|s| s.widening),
            [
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
                INTAKE_SCHEDULES,
                INTAKE_HOOKS_START,
                MESSAGES_REACH,
            ]
        );
        assert_eq!(
            PROJECT_KEYS.join(", "),
            "agent.kind, agent.egress, agent.tools, agent.extra_ro, rules.edits, rules.commands, \
             rules.read_commands, rules.other_tools"
        );
        assert_eq!(
            FOLLOW_THE_KIND,
            [
                "WORKROOM_AGENT_PROGRAM",
                "WORKROOM_AGENT_ARGS",
                "WORKROOM_AGENT_LOGIN_FILE",
                "WORKROOM_AGENT_EGRESS"
            ]
        );
        let mut empty = EMPTY_IS_DEFAULT.to_vec();
        empty.sort();
        assert_eq!(
            empty,
            [
                "agent.default",
                "agent.kind",
                "agent.program",
                "agent.quiet_minutes",
                "backup.keep",
                "home",
                "host",
                "intake.hooks_start",
                "intake.schedules",
                "messages.reach",
                "port",
                "rules.commands",
                "rules.edits",
                "rules.other_tools",
                "rules.read_commands",
            ]
        );
        assert_eq!(keys(|s| s.at_start), ["home", "host", "port"]);
        assert_eq!(keys(|s| s.terminal_only), ["home", "host"]);
        let choices: Vec<(&str, Vec<&str>)> = SETTINGS
            .iter()
            .filter_map(|s| s.choices().map(|c| (s.key, c)))
            .collect();
        assert_eq!(
            choices,
            [
                (
                    "agent.kind",
                    vec!["claude", "antigravity", "copilot", "acp"]
                ),
                ("rules.edits", vec!["allow", "ask", "deny"]),
                ("rules.commands", vec!["allow", "ask", "deny"]),
                ("rules.read_commands", vec!["allow", "ask"]),
                ("rules.other_tools", vec!["allow", "ask", "deny"]),
                (INTAKE_SCHEDULES, vec!["off", "on"]),
                (INTAKE_HOOKS_START, vec!["wait", "run"]),
                (MESSAGES_REACH, vec!["project", "family", "off"]),
            ]
        );
        // Hermes Agent is a kind agent.kind takes, but runs only as an account: the page does not offer it.
        assert!(AgentKind::parse(Some("hermes")).is_ok());
        assert_eq!(
            check_value(setting("agent.kind").unwrap(), "hermes"),
            Ok(())
        );
    }

    #[test]
    fn every_default_is_a_value_its_setting_takes_and_its_sentence_says_it() {
        for s in &SETTINGS {
            let Some(d) = s.default else { continue };
            check_value(s, d).unwrap_or_else(|why| panic!("{}: {why}", s.key));
            if let Some(words) = s.choices() {
                assert!(words.contains(&d), "{}: {d}", s.key);
            }
            assert!(
                s.what.contains(&format!("(default {d}")),
                "{}: its sentence says another default than {d}: {}",
                s.key,
                s.what
            );
            assert!(SECTIONS.iter().any(|(k, _)| *k == s.section), "{}", s.key);
        }
        assert_eq!(
            setting("port").unwrap().default,
            Some(crate::api::DEFAULT_PORT.to_string().as_str())
        );
        // The data folder's default is where `home_folder` looks: $XDG_DATA_HOME first.
        assert!(setting("home")
            .unwrap()
            .what
            .contains("$XDG_DATA_HOME/workroom, else ~/.local/share/workroom"));
        // What the accessors read when nothing is set is the table's default.
        let none = from("").unwrap();
        if std::env::var_os("WORKROOM_AGENT_QUIET_MINUTES").is_none() {
            assert_eq!(none.quiet_secs(), 30 * 60);
        }
        if std::env::var_os("WORKROOM_BACKUP_KEEP").is_none() {
            assert_eq!(none.backup_keep(), 7);
        }
        // A number over the most reads as the default too, as the file check would refuse it.
        let over = from("[agent]\nquiet_minutes = \"1441\"\n[backup]\nkeep = \"367\"\n").unwrap();
        if std::env::var_os("WORKROOM_AGENT_QUIET_MINUTES").is_none() {
            assert_eq!(over.quiet_secs(), 30 * 60);
        }
        if std::env::var_os("WORKROOM_BACKUP_KEEP").is_none() {
            assert_eq!(over.backup_keep(), 7);
        }
    }

    #[test]
    fn messages_reach_is_one_of_its_words_and_another_is_refused() {
        if std::env::var_os("WORKROOM_MESSAGES_REACH").is_some() {
            return;
        }
        let t = AccountCli::new();
        assert_eq!(t.settings().messages_reach(), "project");
        // `workroom config set` refuses a word that is not one of them, and writes nothing.
        let before = t.text();
        let mut s = t.settings();
        assert_eq!(
            change(&mut s, MESSAGES_REACH, Some("everyone")),
            ExitCode::FAILURE
        );
        assert_eq!(t.text(), before);
        let mut s = t.settings();
        s.put(MESSAGES_REACH, Some("everyone"));
        assert_eq!(
            check_all(&s, Some(MESSAGES_REACH)).unwrap_err(),
            "messages.reach is project, family or off, not \"everyone\""
        );
        for word in ["project", "family", "off", ""] {
            let mut s = t.settings();
            s.put(MESSAGES_REACH, Some(word));
            check_all(&s, Some(MESSAGES_REACH)).unwrap();
        }
        // One written into the file by hand is read as the narrowest.
        let mut s = t.settings();
        s.put(MESSAGES_REACH, Some("everyone"));
        assert_eq!(s.messages_reach(), "off");
        s.put(MESSAGES_REACH, Some("family"));
        assert_eq!(s.messages_reach(), "family");
        s.put(MESSAGES_REACH, Some(""));
        assert_eq!(s.messages_reach(), "project");
    }

    #[test]
    fn every_setting_with_words_to_choose_refuses_another_when_saved() {
        let t = AccountCli::new();
        for one in SETTINGS.iter().filter(|s| s.choices().is_some()) {
            if std::env::var_os(one.var).is_some() {
                continue;
            }
            let mut s = t.settings();
            s.put(one.key, Some("sometimes"));
            let why = check_all(&s, Some(one.key)).unwrap_err();
            assert!(why.contains(one.key), "{}: {why}", one.key);
        }
        for one in SETTINGS
            .iter()
            .filter(|s| matches!(s.shape, Shape::Count { .. }))
        {
            let mut s = t.settings();
            s.put(one.key, Some("many"));
            let why = check_all(&s, Some(one.key)).unwrap_err();
            assert!(why.contains("whole number"), "{}: {why}", one.key);
        }
    }

    /// The README's table of settings, made from [`SETTINGS`].
    fn readme_table() -> String {
        let mut out = String::from(
            "| Setting | Variable | What it is | A project may set it |\n|---|---|---|---|\n",
        );
        for s in &SETTINGS {
            let mut what = s.what.chars();
            let first = what.next().map(|c| c.to_uppercase().to_string());
            out.push_str(&format!(
                "| `{}` | `{}` | {}{} |{}|\n",
                s.key,
                s.var,
                first.unwrap_or_default(),
                what.as_str(),
                if s.project { " yes " } else { " " }
            ));
        }
        out
    }

    /// The README's table of settings is the one [`SETTINGS`] makes. `WORKROOM_WRITE_README=1 cargo test -p workroom
    /// readme_says` writes it there.
    #[test]
    fn readme_says_every_setting_as_the_table_does() {
        const START: &str = "<!-- settings: made from SETTINGS in crates/workroom/src/settings.rs; WORKROOM_WRITE_README=1 cargo test -p workroom readme_says writes it -->\n";
        const END: &str = "<!-- end of settings -->";
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
        let text = std::fs::read_to_string(&path).unwrap();
        let (Some(a), Some(b)) = (text.find(START), text.find(END)) else {
            panic!("README.md has no settings table between {START:?} and {END:?}");
        };
        // Blank lines around it, so the comments are blocks of their own beside the table.
        let made = format!("\n{}\n", readme_table());
        let now = &text[a + START.len()..b];
        if now != made && std::env::var_os("WORKROOM_WRITE_README").is_some() {
            let new = format!("{}{START}{made}{}", &text[..a], &text[b..]);
            std::fs::write(&path, new).unwrap();
            return;
        }
        assert_eq!(
            now, made,
            "README.md's settings table is not the one SETTINGS makes: WORKROOM_WRITE_README=1 cargo test -p workroom \
             readme_says writes it"
        );
    }

    /// A settings file of its own that `check_all` passes wherever the tests run: an ACP agent whose program is this
    /// test binary, a data folder of its own, and one local-model account. Both stay until [`AccountCli`] is dropped.
    struct AccountCli {
        path: PathBuf,
        data: PathBuf,
    }

    impl AccountCli {
        fn new() -> AccountCli {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let at = |what: &str| {
                std::env::temp_dir().join(format!(
                    "workroom-account-cli-{what}-{}-{n}",
                    std::process::id()
                ))
            };
            let (path, data) = (at("file.toml"), at("data"));
            std::fs::write(
                &path,
                format!(
                    "agent.kind = \"acp\"\nagent.program = {:?}\nhome = {:?}\n\n\
                     [accounts.local]\n\
                     kind = \"claude\"\n\
                     base_url = \"http://127.0.0.1:8010\"\n\
                     model = \"m\"\n",
                    std::env::current_exe().unwrap(),
                    data
                ),
            )
            .unwrap();
            AccountCli { path, data }
        }

        fn settings(&self) -> Settings {
            Settings::load_from(Some(self.path.clone())).unwrap()
        }

        fn text(&self) -> String {
            std::fs::read_to_string(&self.path).unwrap()
        }
    }

    impl Drop for AccountCli {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }

    #[test]
    fn account_set_writes_a_key_and_unset_takes_it_out() {
        let t = AccountCli::new();
        let mut s = t.settings();
        let code = account_field(&mut s, "local", &["set", "context_tokens", "131072"]).unwrap();
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(t.text().contains("context_tokens = 131072"), "{}", t.text());
        let again = t.settings().account_text("local").unwrap();
        assert_eq!(again.context_tokens, "131072");
        // The rest of the account is kept as it is.
        assert_eq!(again.model, "m");
        let code = account_field(&mut s, "local", &["unset", "context_tokens"]).unwrap();
        assert_eq!(code, ExitCode::SUCCESS);
        assert_eq!(
            t.settings().account_text("local").unwrap().context_tokens,
            ""
        );
        assert!(!t.text().contains("context_tokens"));
    }

    #[test]
    fn account_list_and_get_say_what_the_file_has() {
        let t = AccountCli::new();
        let mut s = t.settings();
        assert_eq!(
            account_field(&mut s, "local", &["list"]).unwrap(),
            ExitCode::SUCCESS
        );
        assert_eq!(
            account_field(&mut s, "local", &["get", "model"]).unwrap(),
            ExitCode::SUCCESS
        );
        // A key that is not set: nothing said, and it ends with 1, as `workroom config get` does.
        assert_eq!(
            account_field(&mut s, "local", &["get", "label"]).unwrap(),
            ExitCode::from(1)
        );
        // An account that is not in the file: no command works for it.
        for words in [
            vec!["list"],
            vec!["get", "model"],
            vec!["set", "label", "x"],
            vec!["unset", "label"],
        ] {
            assert_eq!(
                account_field(&mut s, "nope", &words).unwrap(),
                ExitCode::FAILURE,
                "{words:?}"
            );
        }
        // The key's own commands are left to `keys_cli`.
        assert!(account_field(&mut s, "local", &["key"]).is_none());
        assert!(account_field(&mut s, "local", &["key", "status"]).is_none());
    }

    #[test]
    fn a_value_the_checks_refuse_leaves_the_file_as_it_was() {
        let t = AccountCli::new();
        let before = t.text();
        // A context size under the least, an address with a path in it, a sign-in beside a model server: each is
        // refused with the checks the file is read with, and the file is not written.
        for (key, value) in [
            ("context_tokens", "10"),
            ("base_url", "http://127.0.0.1:8010/v1"),
            ("login_dir", "/srv/logins/x"),
        ] {
            let mut s = t.settings();
            let code = account_field(&mut s, "local", &["set", key, value]).unwrap();
            assert_eq!(code, ExitCode::FAILURE, "{key} = {value}");
            assert_eq!(t.text(), before, "{key} = {value} was written anyway");
        }
    }

    #[test]
    fn an_unknown_key_and_a_key_are_refused() {
        let t = AccountCli::new();
        let mut s = t.settings();
        let before = t.text();
        for words in [
            vec!["set", "colour", "red"],
            vec!["get", "colour"],
            vec!["unset", "colour"],
        ] {
            assert_eq!(
                account_field(&mut s, "local", &words).unwrap(),
                ExitCode::FAILURE,
                "{words:?}"
            );
        }
        // A key, under any name a person might try: refused, pointing at where a key is kept instead.
        for key in [
            "key", "api_key", "apikey", "token", "secret", "password", "API_KEY",
        ] {
            assert_eq!(
                account_field(&mut s, "local", &["set", key, "made-up"]).unwrap(),
                ExitCode::FAILURE,
                "{key}"
            );
            assert!(account_key_refused("local", key)
                .unwrap()
                .contains("workroom config account local key"));
        }
        assert_eq!(t.text(), before);
    }
}
