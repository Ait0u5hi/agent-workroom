//! Who answers when the agent asks to use a tool: a rule or the person.

/// Who answers a request to use a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow(&'static str),
    Deny(&'static str),
    Ask,
}

/// How the tool of an ACP agent's request is named here: by the kind the agent gives it (`read`, `edit`, `delete`,
/// `move`, `search`, `execute`, `think`, `fetch`, `switch_mode` or `other`), not by the agent's own name for it, which
/// differs from program to program. A request with no kind, or one this program does not know, is `acp:other`.
pub fn acp_tool(kind: Option<&str>) -> String {
    const KNOWN: [&str; 10] = [
        "read",
        "edit",
        "delete",
        "move",
        "search",
        "execute",
        "think",
        "fetch",
        "switch_mode",
        "other",
    ];
    match kind.filter(|k| KNOWN.contains(k)) {
        Some(k) => format!("acp:{k}"),
        None => "acp:other".into(),
    }
}
/// The tool by which the agent asks the person a question. Only a person can answer it.
pub const QUESTION_TOOL: &str = "AskUserQuestion";
/// The tool Claude Code asks with, in plan mode, to start work on its plan. Its input carries the plan (`plan`, the
/// text of the plan file, and `planFilePath`). Like a question it is the person's to answer: no rule or grant does.
pub const PLAN_TOOL: &str = "ExitPlanMode";
/// An ACP agent's request to change its mode (`acp_tool` of the kind `switch_mode`): leaving plan mode, or going to a
/// mode that may act without asking, after which Workroom's rules no longer see what it does. No rule or grant
/// allows it: the person answers each one, unless their rules refuse other tools, which refuses it too.
pub const MODE_TOOL: &str = "acp:switch_mode";

/// What a rule of the person's says about a kind of request: let it through, ask the person, or refuse it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Ask,
    Deny,
}

impl Answer {
    pub fn word(self) -> &'static str {
        match self {
            Answer::Allow => "allow",
            Answer::Ask => "ask",
            Answer::Deny => "deny",
        }
    }

    /// How much it lets through: a refusal least, a "go ahead" most.
    pub fn reach(self) -> u8 {
        match self {
            Answer::Deny => 0,
            Answer::Ask => 1,
            Answer::Allow => 2,
        }
    }

    /// The one of two answers that lets less through.
    pub fn stricter(self, other: Answer) -> Answer {
        if other.reach() < self.reach() {
            other
        } else {
            self
        }
    }
}

/// The kinds of request an agent makes, as the person's rules name them. Reading the work copy is not one: the agent
/// program reads its own work copy without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Edits,
    Commands,
    OtherTools,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Edits, Kind::Commands, Kind::OtherTools];

    /// The tools of each kind. A tool that is not named here is one of the other tools.
    pub fn of(tool: &str) -> Kind {
        match tool {
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => Kind::Edits,
            "Bash" | "BashOutput" | "KillShell" | "KillBash" => Kind::Commands,
            "acp:edit" | "acp:delete" | "acp:move" => Kind::Edits,
            "acp:execute" => Kind::Commands,
            _ => Kind::OtherTools,
        }
    }

    /// The rule's name in the settings, and its environment variable.
    pub fn setting(self) -> (&'static str, &'static str) {
        match self {
            Kind::Edits => ("rules.edits", "WORKROOM_RULES_EDITS"),
            Kind::Commands => ("rules.commands", "WORKROOM_RULES_COMMANDS"),
            Kind::OtherTools => ("rules.other_tools", "WORKROOM_RULES_OTHER_TOOLS"),
        }
    }

    /// In words, for "Before you start" and for the agent when it is refused.
    pub fn words(self) -> &'static str {
        match self {
            Kind::Edits => "changing files",
            Kind::Commands => "running commands",
            Kind::OtherTools => "other tools (fetching a web page, and the like)",
        }
    }
}

/// The variable of the rule on commands that only read (`reading::only_reads`).
pub const READ_COMMANDS_VAR: &str = "WORKROOM_RULES_READ_COMMANDS";

/// The person's standing rules. Every request asks by default, but for a command that only reads files (listing,
/// reading, searching), which goes ahead as the agent program's own reading tools do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub edits: Answer,
    pub commands: Answer,
    pub other_tools: Answer,
    /// May a command that only reads go ahead without asking? Otherwise it is a command like any other. A refusal of
    /// commands refuses it too.
    pub read_commands: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            edits: Answer::Ask,
            commands: Answer::Ask,
            other_tools: Answer::Ask,
            read_commands: true,
        }
    }
}

impl Rules {
    pub fn get(&self, kind: Kind) -> Answer {
        match kind {
            Kind::Edits => self.edits,
            Kind::Commands => self.commands,
            Kind::OtherTools => self.other_tools,
        }
    }

    /// Read the rules through `var`, as the other settings are read. Unset or empty: the default.
    pub fn from_lookup(var: &dyn Fn(&str) -> Option<String>) -> Result<Rules, String> {
        let mut rules = Rules::default();
        for kind in Kind::ALL {
            let (key, name) = kind.setting();
            let answer = match var(name).as_deref().map(str::trim) {
                None | Some("") => continue,
                Some("allow") => Answer::Allow,
                Some("ask") => Answer::Ask,
                Some("deny") => Answer::Deny,
                Some(other) => return Err(format!("{key} is allow, ask or deny (got {other:?})")),
            };
            match kind {
                Kind::Edits => rules.edits = answer,
                Kind::Commands => rules.commands = answer,
                Kind::OtherTools => rules.other_tools = answer,
            }
        }
        rules.read_commands = match var(READ_COMMANDS_VAR).as_deref().map(str::trim) {
            None | Some("") | Some("allow") => true,
            Some("ask") => false,
            Some(other) => {
                return Err(format!(
                    "rules.read_commands is allow or ask (got {other:?})"
                ))
            }
        };
        Ok(rules)
    }

    /// Each rule as the stricter of the two. A turn that runs keeps the rules it started with, and a rule the person
    /// made stricter meanwhile holds at once: a looser one waits for the next turn, after "Before you start".
    pub fn stricter(&self, other: &Rules) -> Rules {
        Rules {
            edits: self.edits.stricter(other.edits),
            commands: self.commands.stricter(other.commands),
            other_tools: self.other_tools.stricter(other.other_tools),
            read_commands: self.read_commands && other.read_commands,
        }
    }
}

/// A standing "yes" a person gave in answer to a request: to a tool, for the rest of one task or for every task of a
/// project. A grant on a command tool may hold only for commands that start with some words (`prefix`); an empty
/// prefix is the whole tool, as every grant was before there were prefixes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub tool: String,
    pub prefix: String,
    pub project: bool,
}

impl Grant {
    pub fn task(tool: &str) -> Grant {
        Grant {
            tool: tool.into(),
            prefix: String::new(),
            project: false,
        }
    }

    /// Does this grant cover a request to use `tool`, with `command` when the tool runs one? A prefix covers one
    /// command that starts with its words: a simple one, or one that `reading::parts` reads through as a single
    /// command (`cargo test 2>&1`, `make < in`, `cargo run -- '{}'`).
    pub fn covers(&self, tool: &str, command: Option<&str>) -> bool {
        if self.tool != tool {
            return false;
        }
        if self.prefix.is_empty() {
            return true;
        }
        // Words that let any code through cover nothing, even saved before they were refused (`runs_whatever`).
        if runs_whatever(&self.prefix) {
            return false;
        }
        command.is_some_and(|c| {
            (starts_with(c, &self.prefix) && self.no_option_after(c))
                || (is_simple(&self.prefix)
                    && crate::reading::parts(c)
                        .is_some_and(|parts| parts.len() == 1 && self.covers_words_of(&parts[0])))
        })
    }

    /// A program granted alone, with no subcommand (`make`, `git`, `timeout 10 make`), covers a command only when
    /// the word after it is no option (`make test`), or the command only reads (`ls -la`): an option
    /// before what the program runs can change what runs (`make -f`, `git -c alias.x=!sh`), and the program's name
    /// alone was never offered for those. A program that reads with some words and writes with others (`find`,
    /// `sort`, `sed`) is covered alone only where it reads (`find -exec`, wherever it comes, is not).
    fn no_option_after(&self, command: &str) -> bool {
        lone_program(&self.prefix).is_none_or(|(n, program)| {
            crate::reading::only_reads(command)
                || (!crate::reading::reads_with_care(program)
                    && !command.split_whitespace().nth(n).is_some_and(|w| {
                        w.starts_with('-') || w.starts_with('+') || w.contains(['*', '?', '['])
                    }))
        })
    }

    fn covers_words_of(&self, part: &crate::reading::Part) -> bool {
        part.starts_with(&self.prefix)
            && lone_program(&self.prefix).is_none_or(|(n, program)| {
                part.reads() || (!crate::reading::reads_with_care(program) && !part.option_at(n))
            })
    }

    /// Does this grant's prefix cover one command of a line of several (`reading::parts`), of a request to use
    /// `tool`? Never when its words let any code through (`runs_whatever`).
    pub fn covers_part(&self, tool: &str, part: &crate::reading::Part) -> bool {
        self.tool == tool
            && is_simple(&self.prefix)
            && !runs_whatever(&self.prefix)
            && self.covers_words_of(part)
    }

    /// In words, for the task's header and the project's list.
    pub fn words(&self) -> String {
        if self.prefix.is_empty() {
            self.tool.clone()
        } else {
            format!("commands that start with \"{}\"", self.prefix)
        }
    }
}

// The parts of the module, whose items are named as the module's own.
mod command;
pub use command::*;
/// How Claude Code names Workroom's own message tools (`mcp::WORKROOM`).
pub const WORKROOM_TOOLS: &str = "mcp__workroom__";
/// Why they are allowed.
pub const WORKROOM_TOOLS_ALLOWED: &str =
    "Workroom's own message tools: their limits are Workroom's, and messages.reach turns them off";

/// Who answers when the agent asks to use `tool`, running `command` when the tool runs one. `grants` are the "always
/// allow" answers a person gave in this task and in its project; `rules` are the person's standing rules. A question
/// to the person, and a plan to approve, are always theirs to answer, and a rule that refuses a kind of request wins
/// over any grant.
pub fn decide(tool: &str, command: Option<&str>, grants: &[Grant], rules: &Rules) -> Decision {
    if tool == QUESTION_TOOL || tool == PLAN_TOOL {
        return Decision::Ask;
    }
    if tool == MODE_TOOL {
        return match rules.get(Kind::OtherTools) {
            Answer::Deny => Decision::Deny("The person's rules do not let an agent use this tool."),
            _ => Decision::Ask,
        };
    }
    // Workroom's own message tools are not asked about one call at a time: what a message may do is held by
    // Workroom where it answers them (who the agent may reach, how many, how far a chain of them goes), and is
    // turned off as a whole with `messages.reach = off`, which gives the tools to no agent.
    if tool.starts_with(WORKROOM_TOOLS) {
        return Decision::Allow(WORKROOM_TOOLS_ALLOWED);
    }
    let kind = Kind::of(tool);
    let granted = |project: bool| {
        grants
            .iter()
            .any(|g| g.project == project && g.covers(tool, command))
    };
    match rules.get(kind) {
        Answer::Deny => Decision::Deny(match kind {
            Kind::Edits => "The person's rules do not let an agent change files.",
            Kind::Commands => "The person's rules do not let an agent run commands.",
            Kind::OtherTools => "The person's rules do not let an agent use this tool.",
        }),
        _ if granted(false) => Decision::Allow("allowed for the rest of this task by a person"),
        _ if granted(true) => Decision::Allow("allowed for this project by a person"),
        Answer::Allow => Decision::Allow("allowed by the person's rules"),
        // A line of several commands: each one granted by its words, or only reading where the rules let that go.
        Answer::Ask
            if kind == Kind::Commands
                && command.is_some_and(|c| {
                    let by_grant = |part: &crate::reading::Part| {
                        grants.iter().any(|g| g.covers_part(tool, part))
                    };
                    each_part_covered(c, &by_grant, rules.read_commands)
                }) =>
        {
            Decision::Allow(EACH_PART)
        }
        Answer::Ask
            if kind == Kind::Commands
                && rules.read_commands
                && command.is_some_and(crate::reading::only_reads) =>
        {
            Decision::Allow(READS)
        }
        Answer::Ask => Decision::Ask,
    }
}

/// What a turn that may only read the work refuses, before the person's rules and grants are asked: every tool that
/// changes files, and every command but one that only reads (`reading::only_reads`). Such a command, and every
/// other tool, is then decided by the rules as in any turn. A refusal here is not undone by a rule or a grant.
/// This is the polite half of a read-only turn: the half that holds is the sandbox, which shows the work read-only
/// and brings nothing back.
pub fn read_only_refuses(tool: &str, command: Option<&str>) -> Option<&'static str> {
    match Kind::of(tool) {
        Kind::Edits => Some(
            "This step only reads the work: no file is changed in it. Say what should change in your reply instead.",
        ),
        Kind::Commands if !command.is_some_and(crate::reading::only_reads) => Some(
            "This step only reads the work: a command runs in it only when it does nothing but read files (listing, reading, searching).",
        ),
        _ => None,
    }
}

/// Why a line of several commands went ahead.
pub const EACH_PART: &str =
    "each command in the line is one a person allowed by its words, or one that only reads";

/// Why a command that only reads went ahead.
pub const READS: &str = "it only reads files, and the person's rules let such commands go ahead";

#[cfg(test)]
mod tests;
