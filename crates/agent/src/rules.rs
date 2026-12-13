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

/// The person's standing rules. The default of each is what Workroom did before there were rules: every request asks,
/// and a task may be finished without a review when the person chooses to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub edits: Answer,
    pub commands: Answer,
    pub other_tools: Answer,
    /// May a person finish a task (merge it, for a git project) that no review approved as it is now?
    pub finish_unreviewed: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            edits: Answer::Ask,
            commands: Answer::Ask,
            other_tools: Answer::Ask,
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
}

/// Who answers when the agent asks to use `tool`. `task_rules` are the tools the person allowed for the rest of this
/// task; `rules` are the person's standing rules. A question to the person is always theirs to answer, and a rule
/// that refuses a kind of request wins over an "always allow" given in a task.
pub fn decide(role: &str, tool: &str, task_rules: &[String], rules: &Rules) -> Decision {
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
    match rules.get(kind) {
        Answer::Deny => Decision::Deny(match kind {
            Kind::Edits => "The person's rules do not let an agent change files.",
            Kind::Commands => "The person's rules do not let an agent run commands.",
            Kind::OtherTools => "The person's rules do not let an agent use this tool.",
        }),
        _ if task_rules.iter().any(|r| r == tool) => {
            Decision::Allow("allowed for the rest of this task by a person")
        }
        Answer::Allow => Decision::Allow("allowed by the person's rules"),
        Answer::Ask => Decision::Ask,
    }
}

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
    fn a_reviewer_reads_and_nothing_else() {
        assert!(matches!(
            decide("reviewer", "Read", &[], &Rules::default()),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("reviewer", "Write", &[], &Rules::default()),
            Decision::Deny(_)
        ));
        assert!(matches!(
            decide("reviewer", "Bash", &["Bash".into()], &Rules::default()),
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
            decide("author", "Write", &[], &r),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("author", "Edit", &[], &r),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("author", "Bash", &[], &r),
            Decision::Deny(_)
        ));
        // A refusal in the rules is not undone by an "always allow" given in a task.
        assert!(matches!(
            decide("author", "Bash", &["Bash".into()], &r),
            Decision::Deny(_)
        ));
        assert_eq!(decide("author", "WebFetch", &[], &r), Decision::Ask);
        // A question is the person's, whatever the rules; a reviewer reads, whatever the rules.
        let all = with(&[("WORKROOM_RULES_OTHER_TOOLS", "allow")]).unwrap();
        assert_eq!(decide("author", QUESTION_TOOL, &[], &all), Decision::Ask);
        assert!(matches!(
            decide("reviewer", "Write", &[], &r),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn an_author_asks_until_a_person_made_a_rule_and_a_question_always_asks() {
        assert_eq!(
            decide("author", "Write", &[], &Rules::default()),
            Decision::Ask
        );
        assert!(matches!(
            decide("author", "Write", &["Write".into()], &Rules::default()),
            Decision::Allow(_)
        ));
        assert_eq!(
            decide(
                "author",
                QUESTION_TOOL,
                &[QUESTION_TOOL.into()],
                &Rules::default()
            ),
            Decision::Ask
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
