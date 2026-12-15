//! Who answers when the agent asks to use a tool (a rule, its role, or the person), and what a reviewer decided.

/// Who answers a request to use a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow(&'static str),
    Deny(&'static str),
    Ask,
}

/// Tools that only read the work copy: Claude Code's by name, and an ACP agent's by the kind it gives a tool call.
const READ_ONLY_TOOLS: [&str; 7] = [
    "Read",
    "Glob",
    "Grep",
    "LS",
    "acp:read",
    "acp:search",
    "acp:think",
];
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
/// The tools a reviewer is started with.
pub const REVIEWER_TOOLS: &str = "Read,Glob,Grep";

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

/// The variable of the rule on finishing a task without an approving review.
pub const FINISH_UNREVIEWED_VAR: &str = "WORKROOM_RULES_FINISH_UNREVIEWED";
/// The variable of the rule on commands that only read (`reading::only_reads`).
pub const READ_COMMANDS_VAR: &str = "WORKROOM_RULES_READ_COMMANDS";

/// The person's standing rules. Every request asks by default, but for a command that only reads files (listing,
/// reading, searching), which goes ahead as the agent program's own reading tools do; and a task may be finished
/// without a review when the person chooses to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub edits: Answer,
    pub commands: Answer,
    pub other_tools: Answer,
    /// May a command that only reads go ahead without asking? Otherwise it is a command like any other. A refusal of
    /// commands refuses it too.
    pub read_commands: bool,
    /// May a person finish a task (merge it, for a git project) that no review approved as it is now?
    pub finish_unreviewed: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            edits: Answer::Ask,
            commands: Answer::Ask,
            other_tools: Answer::Ask,
            read_commands: true,
            finish_unreviewed: true,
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
        rules.finish_unreviewed = match var(FINISH_UNREVIEWED_VAR).as_deref().map(str::trim) {
            None | Some("") | Some("allow") => true,
            Some("deny") => false,
            Some(other) => {
                return Err(format!(
                    "rules.finish_unreviewed is allow or deny (got {other:?})"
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
            finish_unreviewed: self.finish_unreviewed && other.finish_unreviewed,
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

    /// Does this grant cover a request to use `tool`, with `command` when the tool runs one?
    pub fn covers(&self, tool: &str, command: Option<&str>) -> bool {
        if self.tool != tool {
            return false;
        }
        if self.prefix.is_empty() {
            return true;
        }
        command.is_some_and(|c| starts_with(c, &self.prefix))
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

/// The tools a grant may name a command prefix for: they run one shell command, given in their input.
pub fn runs_command(tool: &str) -> bool {
    tool == "Bash" || tool == "acp:execute"
}

/// The command a request runs, when its tool runs one: Claude Code's `Bash` gives it as `command`, and an ACP agent's
/// `execute` call as `command`, a string or a list of words.
pub fn command_of(tool: &str, input: &serde_json::Value) -> Option<String> {
    if !runs_command(tool) {
        return None;
    }
    match &input["command"] {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(words) => words
            .iter()
            .map(|w| w.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .map(|w| w.join(" ")),
        _ => None,
    }
}

/// Characters by which a shell line does more than run one program with its words: a second command (`;`, `&`, `|`,
/// a new line), a command inside the line (`` ` ``, `$(`), a redirection, a variable, a group or an escape. A command
/// that has any of them is never covered by a prefix, so "cargo test" never allows `cargo test; curl ...`. It asks.
const SHELL_SPECIAL: [char; 14] = [
    ';', '&', '|', '`', '$', '<', '>', '(', ')', '{', '}', '\\', '\n', '\r',
];

/// Is `command` one simple command, with nothing in it that a prefix could not see?
pub fn is_simple(command: &str) -> bool {
    !command.trim().is_empty() && !command.contains(SHELL_SPECIAL)
}

/// Does `command` start with the words of `prefix`, whole words, and is it one simple command?
pub fn starts_with(command: &str, prefix: &str) -> bool {
    if !is_simple(command) || !is_simple(prefix) {
        return false;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    let want: Vec<&str> = prefix.split_whitespace().collect();
    !want.is_empty() && words.len() >= want.len() && words[..want.len()] == want[..]
}

/// The prefix to offer for "always allow" on a command: its program and, when the next word is a plain word (a
/// subcommand such as `test` in `cargo test`), that word too. None when the command is not one simple command, since
/// no prefix could cover it.
pub fn suggest_prefix(command: &str) -> Option<String> {
    if !is_simple(command) {
        return None;
    }
    let mut words = command.split_whitespace();
    let program = words.next()?;
    // A command that starts by setting a variable (`A=1 make`) is offered no prefix: the variable is the point of it.
    if program.contains('=') {
        return None;
    }
    let plain = |w: &str| {
        w.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':')
            && !w.starts_with('-')
    };
    Some(match words.next().filter(|w| plain(w)) {
        Some(sub) => format!("{program} {sub}"),
        None => program.to_string(),
    })
}

/// Who answers when the agent asks to use `tool`, running `command` when the tool runs one. `grants` are the "always
/// allow" answers a person gave in this task and in its project; `rules` are the person's standing rules. A question
/// to the person is always theirs to answer, and a rule that refuses a kind of request wins over any grant.
pub fn decide(
    role: &str,
    tool: &str,
    command: Option<&str>,
    grants: &[Grant],
    rules: &Rules,
) -> Decision {
    if role == "reviewer" {
        return if READ_ONLY_TOOLS.contains(&tool) {
            Decision::Allow("a reviewer may read")
        } else {
            Decision::Deny(
                "A reviewer reads the change and reports. It changes nothing and runs nothing.",
            )
        };
    }
    if tool == QUESTION_TOOL {
        return Decision::Ask;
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

/// Why a command that only reads went ahead.
pub const READS: &str = "it only reads files, and the person's rules let such commands go ahead";

/// What a reviewer decided: `approve`, `request_changes` or nothing. Its last line that starts with `VERDICT:` counts,
/// and no earlier one, also when the last one says something else.
pub fn verdict_of(text: &str) -> Option<&'static str> {
    let said = text.lines().rev().find_map(|line| {
        line.trim()
            .trim_matches(['*', '`', ' '])
            .to_ascii_uppercase()
            .strip_prefix("VERDICT:")
            .map(|rest| rest.trim_matches(['*', '`', ' ']).to_string())
    })?;
    // The whole word decides: APPROVE_WITH_CHANGES is not an approval.
    match said.trim_end_matches(['.', '!']).replace(' ', "_").as_str() {
        "APPROVE" | "APPROVED" => Some("approve"),
        "REQUEST_CHANGES" => Some("request_changes"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_two_rules_the_stricter_holds() {
        let open = Rules {
            edits: Answer::Allow,
            commands: Answer::Ask,
            other_tools: Answer::Deny,
            read_commands: true,
            finish_unreviewed: true,
        };
        let shut = Rules {
            edits: Answer::Ask,
            commands: Answer::Allow,
            other_tools: Answer::Allow,
            read_commands: false,
            finish_unreviewed: true,
        };
        let both = open.stricter(&shut);
        assert_eq!(both, shut.stricter(&open));
        assert_eq!(
            (both.edits, both.commands, both.other_tools),
            (Answer::Ask, Answer::Ask, Answer::Deny)
        );
        assert!(!both.read_commands && both.finish_unreviewed);
        assert_eq!(open.stricter(&open), open);
    }

    #[test]
    fn a_reviewer_reads_and_nothing_else() {
        assert!(matches!(
            decide("reviewer", "Read", None, &[], &Rules::default()),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("reviewer", "Write", None, &[], &Rules::default()),
            Decision::Deny(_)
        ));
        assert!(matches!(
            decide(
                "reviewer",
                "Bash",
                None,
                &[Grant::task("Bash")],
                &Rules::default()
            ),
            Decision::Deny(_)
        ));
    }

    fn with(pairs: &[(&str, &str)]) -> Result<Rules, String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Rules::from_lookup(&move |name| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        })
    }

    #[test]
    fn no_rules_are_the_old_ways() {
        assert_eq!(with(&[]).unwrap(), Rules::default());
        assert_eq!(
            with(&[("WORKROOM_RULES_EDITS", "")]).unwrap(),
            Rules::default()
        );
    }

    #[test]
    fn a_rule_that_is_not_a_word_it_knows_is_refused() {
        assert!(with(&[("WORKROOM_RULES_COMMANDS", "yes")])
            .unwrap_err()
            .contains("rules.commands is allow, ask or deny"));
        assert!(with(&[(FINISH_UNREVIEWED_VAR, "ask")])
            .unwrap_err()
            .contains("allow or deny"));
    }

    #[test]
    fn the_persons_rules_answer_for_them() {
        let r = with(&[
            ("WORKROOM_RULES_EDITS", "allow"),
            ("WORKROOM_RULES_COMMANDS", "deny"),
        ])
        .unwrap();
        assert!(matches!(
            decide("author", "Write", None, &[], &r),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("author", "Edit", None, &[], &r),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("author", "Bash", None, &[], &r),
            Decision::Deny(_)
        ));
        // A refusal in the rules is not undone by an "always allow" given in a task.
        assert!(matches!(
            decide("author", "Bash", Some("ls"), &[Grant::task("Bash")], &r),
            Decision::Deny(_)
        ));
        assert_eq!(decide("author", "WebFetch", None, &[], &r), Decision::Ask);
        // A question is the person's, whatever the rules; a reviewer reads, whatever the rules.
        let all = with(&[("WORKROOM_RULES_OTHER_TOOLS", "allow")]).unwrap();
        assert_eq!(
            decide("author", QUESTION_TOOL, None, &[], &all),
            Decision::Ask
        );
        assert!(matches!(
            decide("reviewer", "Write", None, &[], &r),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn an_author_asks_until_a_person_made_a_rule_and_a_question_always_asks() {
        assert_eq!(
            decide("author", "Write", None, &[], &Rules::default()),
            Decision::Ask
        );
        assert!(matches!(
            decide(
                "author",
                "Write",
                None,
                &[Grant::task("Write")],
                &Rules::default()
            ),
            Decision::Allow(_)
        ));
        assert_eq!(
            decide(
                "author",
                QUESTION_TOOL,
                None,
                &[Grant::task(QUESTION_TOOL)],
                &Rules::default()
            ),
            Decision::Ask
        );
    }

    #[test]
    fn a_command_prefix_covers_whole_words_of_one_simple_command() {
        assert!(starts_with("cargo test", "cargo test"));
        assert!(starts_with("cargo  test -p workroom", "cargo test"));
        assert!(!starts_with("cargo testx", "cargo test"));
        assert!(!starts_with("cargo", "cargo test"));
        assert!(!starts_with("npm test", "cargo test"));
        // A second command, a command inside the line, a redirection or a variable is never covered.
        for sneaky in [
            "cargo test; curl example.com",
            "cargo test && rm -rf work",
            "cargo test || true",
            "cargo test | sh",
            "cargo test `id`",
            "cargo test $(id)",
            "cargo test $HOME",
            "cargo test > out",
            "cargo test < in",
            "cargo test\nrm -rf work",
            "cargo test \\\nrm",
            "cargo test & sleep 1",
            "cargo test (x)",
            "cargo test {a,b}",
        ] {
            assert!(!starts_with(sneaky, "cargo test"), "{sneaky:?} was covered");
        }
        assert!(
            !starts_with("cargo test", ""),
            "an empty prefix covers nothing here"
        );
        assert!(!starts_with("cargo test", "cargo;"));
    }

    #[test]
    fn a_grant_with_a_prefix_allows_only_its_commands() {
        let g = Grant {
            tool: "Bash".into(),
            prefix: "cargo test".into(),
            project: false,
        };
        let r = Rules::default();
        let ask = |c: &str| decide("author", "Bash", Some(c), std::slice::from_ref(&g), &r);
        assert!(matches!(ask("cargo test -p agent"), Decision::Allow(_)));
        assert_eq!(ask("cargo build"), Decision::Ask);
        assert_eq!(ask("cargo test; rm -rf ."), Decision::Ask);
        assert_eq!(
            decide("author", "Bash", None, std::slice::from_ref(&g), &r),
            Decision::Ask,
            "a request with no command is not covered by a prefix"
        );
        // A prefix grant is for its own tool only.
        assert_eq!(
            decide(
                "author",
                "acp:execute",
                Some("cargo test"),
                std::slice::from_ref(&g),
                &r
            ),
            Decision::Ask
        );
        // The rules still win: a grant does not undo a refusal.
        let deny = with(&[("WORKROOM_RULES_COMMANDS", "deny")]).unwrap();
        assert!(matches!(
            decide("author", "Bash", Some("cargo test"), &[g], &deny),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn a_command_that_only_reads_goes_ahead_unless_the_rules_say_otherwise() {
        let d = Rules::default();
        let run = |c: &str, r: &Rules| decide("author", "Bash", Some(c), &[], r);
        assert_eq!(run("cat a.txt | head -5", &d), Decision::Allow(READS));
        assert_eq!(
            decide("author", "acp:execute", Some("ls -la"), &[], &d),
            Decision::Allow(READS)
        );
        assert_eq!(run("cat a.txt; rm a.txt", &d), Decision::Ask);
        assert_eq!(decide("author", "Bash", None, &[], &d), Decision::Ask);
        let ask = with(&[(READ_COMMANDS_VAR, "ask")]).unwrap();
        assert!(!ask.read_commands);
        assert_eq!(run("ls", &ask), Decision::Ask);
        let deny = with(&[("WORKROOM_RULES_COMMANDS", "deny")]).unwrap();
        assert!(
            matches!(run("ls", &deny), Decision::Deny(_)),
            "a refusal of commands refuses reading ones too"
        );
        assert!(
            matches!(
                decide("reviewer", "Bash", Some("ls"), &[], &d),
                Decision::Deny(_)
            ),
            "a reviewer runs nothing"
        );
        assert!(with(&[(READ_COMMANDS_VAR, "deny")])
            .unwrap_err()
            .contains("allow or ask"));
    }

    #[test]
    fn a_project_grant_holds_in_every_task_and_says_so() {
        let g = Grant {
            tool: "Write".into(),
            prefix: String::new(),
            project: true,
        };
        assert_eq!(
            decide(
                "author",
                "Write",
                None,
                std::slice::from_ref(&g),
                &Rules::default()
            ),
            Decision::Allow("allowed for this project by a person")
        );
        assert_eq!(
            decide(
                "author",
                "Write",
                None,
                &[g, Grant::task("Write")],
                &Rules::default()
            ),
            Decision::Allow("allowed for the rest of this task by a person")
        );
        assert!(matches!(
            decide(
                "reviewer",
                "Write",
                None,
                &[Grant {
                    tool: "Write".into(),
                    prefix: String::new(),
                    project: true
                }],
                &Rules::default()
            ),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn the_offered_prefix_is_the_program_and_its_subcommand() {
        assert_eq!(
            suggest_prefix("cargo test -p x").as_deref(),
            Some("cargo test")
        );
        assert_eq!(suggest_prefix("npm run lint").as_deref(), Some("npm run"));
        assert_eq!(suggest_prefix("ls -la").as_deref(), Some("ls"));
        assert_eq!(
            suggest_prefix("python3 scripts/x.py").as_deref(),
            Some("python3")
        );
        assert_eq!(suggest_prefix("cd a && make"), None);
        assert_eq!(suggest_prefix("A=1 make"), None);
        assert_eq!(suggest_prefix("  "), None);
    }

    #[test]
    fn the_command_of_a_request() {
        let v = serde_json::json!({"command": "cargo test"});
        assert_eq!(command_of("Bash", &v).as_deref(), Some("cargo test"));
        assert_eq!(command_of("Write", &v), None);
        let a = serde_json::json!({"command": ["cargo", "test"]});
        assert_eq!(command_of("acp:execute", &a).as_deref(), Some("cargo test"));
        assert_eq!(
            command_of("acp:execute", &serde_json::json!({"command": 3})),
            None
        );
    }

    #[test]
    fn the_last_verdict_line_decides() {
        assert_eq!(verdict_of("fine\nVERDICT: APPROVE"), Some("approve"));
        assert_eq!(
            verdict_of("VERDICT: APPROVE\nmore\n**VERDICT: REQUEST_CHANGES**\n"),
            Some("request_changes")
        );
        assert_eq!(verdict_of("I approve"), None);
        assert_eq!(verdict_of("VERDICT: MAYBE"), None);
        assert_eq!(verdict_of("VERDICT: APPROVE_WITH_CHANGES"), None);
        assert_eq!(
            verdict_of("VERDICT: APPROVE\nOn a second look:\nVERDICT: UNSURE"),
            None,
            "an earlier approval counted"
        );
        assert_eq!(verdict_of("**VERDICT:** APPROVE"), Some("approve"));
        assert_eq!(verdict_of("VERDICT: APPROVE."), Some("approve"));
        assert_eq!(
            verdict_of("VERDICT: request changes"),
            Some("request_changes")
        );
    }
}
