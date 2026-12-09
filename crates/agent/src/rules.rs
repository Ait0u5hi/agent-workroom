//! Who answers when the agent asks to use a tool (a rule, its role, or the person), and what a reviewer decided.

/// Who answers a request to use a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow(&'static str),
    Deny(&'static str),
    Ask,
}

/// Tools that only read the work copy.
const READ_ONLY_TOOLS: [&str; 4] = ["Read", "Glob", "Grep", "LS"];
/// The tool by which the agent asks the person a question. Only a person can answer it.
pub const QUESTION_TOOL: &str = "AskUserQuestion";
/// The tools a reviewer is started with.
pub const REVIEWER_TOOLS: &str = "Read,Glob,Grep";

/// `rules` are the tools the person allowed for the rest of this task.
pub fn decide(role: &str, tool: &str, rules: &[String]) -> Decision {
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
    if rules.iter().any(|r| r == tool) {
        return Decision::Allow("allowed for the rest of this task by a person");
    }
    Decision::Ask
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
            decide("reviewer", "Read", &[]),
            Decision::Allow(_)
        ));
        assert!(matches!(
            decide("reviewer", "Write", &[]),
            Decision::Deny(_)
        ));
        assert!(matches!(
            decide("reviewer", "Bash", &["Bash".into()]),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn an_author_asks_until_a_person_made_a_rule_and_a_question_always_asks() {
        assert_eq!(decide("author", "Write", &[]), Decision::Ask);
        assert!(matches!(
            decide("author", "Write", &["Write".into()]),
            Decision::Allow(_)
        ));
        assert_eq!(
            decide("author", QUESTION_TOOL, &[QUESTION_TOOL.into()]),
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
