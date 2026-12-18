//! The table of settings: each key, its shape, default, labels and where it applies, and how a value is checked.

use super::*;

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
    pub(super) fn count_of(&self, value: Option<&str>) -> u64 {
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
    pub(super) fn word_of(&self, value: Option<&str>) -> Option<&'static str> {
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
pub(super) type Labels = &'static [(&'static str, &'static str, &'static str)];
pub(super) const CHOICE_LABELS: [(&str, Labels); 4] = [
    (
        BASE_CHECK_REMOTE,
        &[
            (
                "on",
                "Tell me",
                "Fetch the base's remote branch when a task starts, and say if the base is behind it, with a button that brings it up to date",
            ),
            (
                "update",
                "Bring it up to date",
                "Before a task starts, move the base forward to its remote branch by itself, where that loses nothing; else say why",
            ),
            ("off", "Off", "Fetch nothing; say nothing"),
        ],
    ),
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
                "goal",
                "Same project and goal",
                "Those, and the agent of every open item of the same goal in your other projects",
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

pub(super) const ALLOW_ASK_DENY: &[&str] = &["allow", "ask", "deny"];

/// Every setting, in the order `workroom config list`, the page and the README show them.
pub const SETTINGS: [Setting; 28] = [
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
        "https.serve",
        "WORKROOM_HTTPS",
        Shape::Word(&["auto", "on", "off"]),
        "serve the page over HTTPS on its own port: auto (when it listens beyond this machine), on or off (default auto)",
    )
    .default("auto")
    .page(
        "general",
        "HTTPS",
        "Browsers give the microphone and the clipboard only to a secure page: an HTTPS one, or one at this computer's own address. Auto serves HTTPS when the page listens beyond this computer.",
    )
    .empty_is_default()
    .at_start()
    .terminal_only(),
    Setting::new(
        "https.cert",
        "WORKROOM_HTTPS_CERT",
        Shape::Text,
        "a certificate of your own for HTTPS, a PEM file with its chain (with https.key); empty: one signed by Workroom's local authority",
    )
    .page(
        "general",
        "HTTPS certificate",
        "A certificate of your own, such as one your company's authority signed, as a PEM file with its chain. Empty: Workroom signs one with a local authority of its own, which each device trusts once (open /https on it).",
    )
    .at_start()
    .terminal_only(),
    Setting::new(
        "https.key",
        "WORKROOM_HTTPS_KEY",
        Shape::Text,
        "the private key of https.cert, a PEM file",
    )
    .page("general", "HTTPS certificate's key", "The private key of the certificate above, as a PEM file.")
    .at_start()
    .terminal_only(),
    Setting::new(
        "https.names",
        "WORKROOM_HTTPS_NAMES",
        Shape::List(","),
        "more names the local authority's certificate for this machine covers, split at commas, such as a name your router gives it (default: localhost, the host name and .local, its addresses)",
    )
    .page(
        "general",
        "More names for HTTPS",
        "Names other devices reach this computer by, besides its addresses and host name: a name your router or DNS gives it. Split at commas.",
    )
    .at_start()
    .terminal_only(),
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
    .project()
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
    .project()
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
        "Other folders an agent sees, read-only. Add a folder by looking, and the agent sees it at the same path; or type SOURCE=WHERE IT SEES IT.",
    )
    .widening()
    .project(),
    Setting::new(
        FALLBACK,
        "WORKROOM_AGENT_FALLBACK",
        Shape::Accounts,
        "accounts in the order an item moves along when its account reaches its usage limit: an item on one of them goes on with the next that does not rest, in a new conversation in the same work; claude, antigravity, copilot or an account's id, split at commas. With none, or one alone, an item waits for the reset (default none)",
    )
    .page(
        "agent",
        "Accounts to go on with at a usage limit",
        "In order. An item whose account reached its usage limit goes on with the next one that is free, in a new conversation in the same work. None, or one alone: it waits for the reset.",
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
    // Off by default: between turns nothing of an agent runs, which is what a person expects who never asked. An
    // hour at most: a held program keeps its memory.
    Setting::new(
        WARM_MINUTES,
        "WORKROOM_AGENT_WARM_MINUTES",
        Shape::Count {
            most: 60,
            unit: "minutes",
            zero: "off",
        },
        "how many minutes an agent's program is kept ready after its turn, held still in its sandbox, so that the next message in the same task goes on in it instead of starting it again; it is ended sooner when the task's settings, account, model or base change, or the task is finished (default 0: off)",
    )
    .default("0")
    .page(
        "agent",
        "Keep agents ready between turns for",
        "Minutes an agent's program is kept after its turn, held still in its sandbox (nothing in it runs), so that your next message in the task is answered without starting it again. It ends sooner when the task's settings, account, model or base change, or the task is finished. 0: off, every turn starts the program afresh.",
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
        BASE_CHECK_REMOTE,
        "WORKROOM_BASE_CHECK_REMOTE",
        Shape::Word(&["on", "update", "off"]),
        "whether a task's first turn and Update from the base fetch the one remote branch the project's base branch follows (origin's main for main, say) and say in the task when the base is behind it, with a button that moves it forward (on, the default); update moves the base forward by itself first, only as a fast-forward (never when the base has commits of its own, or a change not committed would be overwritten); off fetches nothing: on, update or off (default on)",
    )
    .default("on")
    .page(
        "advanced",
        "Look at the base's remote",
        "When a task starts, Workroom fetches the remote branch its project's base follows (origin's main, say). Tell me: the task says if the base is behind it, with a button to bring it up to date. Bring it up to date: done by itself before the task starts, only where nothing of yours is lost (a fast-forward, as git pull --ff-only). Off: nothing is fetched.",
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
        Shape::Word(&["project", "goal", "family", "off"]),
        "which other items' agents an agent may message: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project)",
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
pub(super) enum Flag {
    Project,
    FollowsKind,
    EmptyIsDefault,
}

/// The keys (or, with `vars`, the variables) of the settings with a flag, in the order of [`SETTINGS`]. `N` is how
/// many there are: a build with another number fails.
pub(super) const fn keys_where<const N: usize>(flag: Flag, vars: bool) -> [&'static str; N] {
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
pub const PROJECT_KEYS: [&str; 10] = keys_where(Flag::Project, false);

/// What is set for one kind of agent program, and not taken by a project that runs another kind, by its variable.
pub(super) const FOLLOW_THE_KIND: [&str; 4] = keys_where(Flag::FollowsKind, true);

/// Settings whose empty value means the default, not none.
pub(super) const EMPTY_IS_DEFAULT: [&str; 18] = keys_where(Flag::EmptyIsDefault, false);

/// Is `v` a value the setting can have? Only what can be told from the value alone: a folder, a kind, a rule, a
/// list of places is checked where it is used, in [`check_all`].
pub(super) fn check_value(s: &Setting, v: &str) -> Result<(), String> {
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
        Shape::Word(words) if !words.contains(&v) => Err(format!(
            "{key} is {}, not {v:?}",
            crate::words::or_list(words)
        )),
        _ => Ok(()),
    }
}
