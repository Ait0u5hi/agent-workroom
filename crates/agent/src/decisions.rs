//! Decisions an agent reports as it works: one line each in its reply, read by Workroom and kept in the record as a
//! decision entry (`ledger::decision`, tier 2: made and reported), so a person can read a few of them instead of every
//! step. What an area is belongs to the person: a project names its own areas, and none are built in.

use serde_json::Value;

/// The word that starts a decision line.
pub const MARK: &str = "DECISION:";

/// The longest area, choice and reason kept, in characters. A longer one is cut.
const MAX_AREA: usize = 60;
const MAX_CHOICE: usize = 500;
const MAX_REASON: usize = 1000;

/// The most options kept from one decision.
const MAX_OPTIONS: usize = 10;

/// One decision, as the agent reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// One word the person can sort by: one of the project's areas, or the agent's own word when the project names
    /// none. Kept in lower case, with a dash where the agent put a space.
    pub area: String,
    /// The options weighed, the one picked among them.
    pub options: Vec<String>,
    pub choice: String,
    pub reason: String,
    /// Can it be undone easily? Not said is taken as no, so it is shown with the ones that cannot.
    pub reversible: bool,
}

/// An area as one word: lower case, a dash for each run of spaces.
pub fn area_word(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

/// What the agent is told about decision lines, added to what it is told about where it runs. `areas` are the
/// project's own; with none, the agent picks a short word of its own.
pub fn instructions(areas: &[String]) -> String {
    let areas = if areas.is_empty() {
        "a word or two of your own for the part of the work it is about".to_string()
    } else {
        format!(
            "one of this project's areas: {} (or \"other\")",
            areas.join(", ")
        )
    };
    format!(
        "When you make a decision the person may want to know about or undo (a choice between options, an assumption, a \
trade-off), write it in your reply on a line of its own: {MARK} followed by one JSON object, such as \
{MARK} {{\"area\": \"…\", \"options\": [\"what you chose\", \"what you chose it over\"], \"choice\": \"what you chose\", \
\"reason\": \"why, in one sentence\", \"reversible\": true}}. Name at least two options, the choice being one of them. \
The area is {areas}. Set reversible to false when it cannot be undone easily: it deletes, sends, publishes, pays or \
reaches beyond the working folder. Report decisions, not every step."
    )
}

/// The decision lines in `text`, in order: each a decision, or why the line could not be read. A line counts when it
/// starts with the mark, after any list dash, quote mark, asterisks or backticks.
pub fn in_text(text: &str) -> Vec<Result<Decision, String>> {
    text.lines()
        .filter_map(|line| {
            let line = line
                .trim()
                .trim_start_matches(['-', '>', ' '])
                .trim_matches(['*', '`', ' ']);
            let rest = line.strip_prefix(MARK)?;
            Some(read(rest.trim().trim_matches(['*', '`', ' '])))
        })
        .collect()
}

fn read(json: &str) -> Result<Decision, String> {
    let v: Value = serde_json::from_str(json)
        .map_err(|_| "a decision line is not one JSON object".to_string())?;
    let text = |key: &str, max: usize, needed: bool| -> Result<String, String> {
        match &v[key] {
            Value::String(s) if !s.trim().is_empty() => Ok(s
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(max)
                .collect()),
            Value::Null | Value::String(_) if !needed => Ok(String::new()),
            _ => Err(format!("a decision needs \"{key}\", in words")),
        }
    };
    if !v.is_object() {
        return Err("a decision line is not one JSON object".into());
    }
    let reversible = v["reversible"].as_bool().unwrap_or(false);
    let one = |s: &str| -> String {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_CHOICE)
            .collect()
    };
    let mut options: Vec<String> = Vec::new();
    for o in v["options"].as_array().into_iter().flatten() {
        let o = o
            .as_str()
            .map(one)
            .filter(|o| !o.is_empty())
            .ok_or("a decision's options are words")?;
        if !options.contains(&o) && options.len() < MAX_OPTIONS {
            options.push(o);
        }
    }
    let choice = text("choice", MAX_CHOICE, true)?;
    if options.len() < 2 {
        return Err(
            "a decision names at least two \"options\": the one picked and what it was picked over"
                .into(),
        );
    }
    if !options.contains(&choice) {
        return Err("a decision's \"choice\" is one of its \"options\"".into());
    }
    Ok(Decision {
        area: area_word(&text("area", MAX_AREA, true)?),
        options,
        choice,
        reason: text("reason", MAX_REASON, true)?,
        reversible,
    })
}

/// A project's areas, as the person wrote them: separated by commas or new lines, each kept in lower case, once.
pub fn areas_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in text.split([',', '\n']) {
        let a = area_word(a);
        if !a.is_empty() && a.chars().count() <= MAX_AREA && !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decision_line_is_read_and_the_rest_is_not() {
        let text = "I looked at both.\n\
            DECISION: {\"area\": \"Data Storage\", \"options\": [\"keep SQLite\", \"Postgres\"], \"choice\": \"keep SQLite\", \"reason\": \"one file,  no server\", \"reversible\": true}\n\
            - **DECISION:** {\"area\": \"data\", \"options\": [\"drop the old table\", \"keep it\"], \"choice\": \"drop the old table\", \"reason\": \"unused\", \"reversible\": false}\n\
            `DECISION: {\"area\": \"docs\", \"options\": [\"no change\", \"rewrite\", \"no change\"], \"choice\": \"no change\", \"reason\": \"fine\"}`\n\
            A decision: none here.";
        let got: Vec<Decision> = in_text(text).into_iter().map(Result::unwrap).collect();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].area, "data-storage");
        assert_eq!(got[0].reason, "one file, no server");
        assert!(got[0].reversible);
        assert_eq!(got[1].choice, "drop the old table");
        assert!(!got[1].reversible);
        assert!(!got[2].reversible, "not said is taken as not reversible");
        assert_eq!(
            got[2].options,
            vec!["no change", "rewrite"],
            "an option named twice counts once"
        );
    }

    #[test]
    fn a_line_that_cannot_be_read_says_why() {
        let got = in_text(
            "DECISION: keep it simple\n\
             DECISION: {\"choice\": \"x\", \"options\": [\"x\", \"y\"], \"reason\": \"r\"}\n\
             DECISION: [1]\n\
             DECISION: {\"area\": \"a\", \"choice\": \"x\", \"reason\": \"r\"}\n\
             DECISION: {\"area\": \"a\", \"options\": [\"y\", \"z\"], \"choice\": \"x\", \"reason\": \"r\"}\n\
             DECISION: {\"area\": \"a\", \"options\": [\"x\", \"z\"], \"choice\": \"x\"}",
        );
        let why: Vec<String> = got.into_iter().map(|r| r.unwrap_err()).collect();
        assert!(why[0].contains("JSON"));
        assert!(why[1].contains("area"));
        assert!(why[2].contains("JSON"));
        assert!(why[3].contains("two"));
        assert!(why[4].contains("one of its"));
        assert!(why[5].contains("reason"));
    }

    #[test]
    fn long_words_are_cut() {
        let long = "x".repeat(5000);
        let d = in_text(&format!(
            "DECISION: {{\"area\": \"a\", \"options\": [\"{long}\", \"b\"], \"choice\": \"{long}\", \"reason\": \"{long}\"}}"
        ))
        .remove(0)
        .unwrap();
        assert_eq!(d.choice.chars().count(), MAX_CHOICE);
        assert_eq!(d.options[0], d.choice);
        assert_eq!(d.reason.chars().count(), MAX_REASON);
    }

    #[test]
    fn areas_are_the_persons_words_once_each() {
        assert_eq!(
            areas_of("Gameplay, art\nart,  Sound  design ,,"),
            vec!["gameplay", "art", "sound-design"]
        );
        assert!(areas_of(" , ").is_empty());
        assert!(instructions(&[]).contains("of your own"));
        assert!(instructions(&["art".into()]).contains("areas: art"));
        // Its example is not itself a decision line, so an agent that quotes it reports nothing.
        assert!(in_text(&instructions(&[])).is_empty());
    }
}
