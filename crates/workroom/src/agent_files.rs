//! Named agents: one file each, in the folder `agents/` of their organization (`orgs.rs`): beside the settings file
//! for the built-in organization, as before there were organizations, and in `orgs/ID/agents/` for another. A named agent is an agent program
//! with choices made once and given a name: which program, which model and thinking level, which mode, what it is
//! for, and standing instructions in its own words. The page and a text editor change the same files; neither keeps
//! a copy of its own.
//!
//! A file is Markdown with a short header of `key: value` lines between two `---` lines; the rest of the file is the
//! instructions:
//!
//! ```text
//! ---
//! name: Careful reviewer
//! about: Reads a change for what could break
//! kind: claude
//! model: opus
//! effort: high
//! mode: ask
//! ---
//! Look for what the change breaks before what it adds.
//! ```
//!
//! Only these keys are read, each one line of plain text. A file with any other key, or a value that is not plain,
//! is shown with what is wrong and not used: a choice that is not understood is not quietly dropped. A named agent
//! holds no sign-in, no key, no machine name and no path, so the folder can be copied to another machine as it is.
//! What it may do is still set by the person's rules: a named agent cannot widen them.
//!
//! One more key, `account`, names the account of the settings file (`[accounts.ID]`) whose login a task started as
//! this agent runs with. It is the account's id only. The account must be there and be of the agent's `kind`
//! ([`NamedAgent::check_account`]): on a machine without it the file is shown with that said and not used, and its
//! task is never run with another login instead.

use std::path::{Path, PathBuf};

use agent::kinds::AgentKind;
use serde_json::{json, Value};

/// The keys a header may have, in the order they are written.
pub const KEYS: [&str; 7] = [
    "name", "about", "kind", "account", "model", "effort", "mode",
];
/// The modes a named agent may start a task in: as the reply box's mode menu.
pub const MODES: [&str; 3] = ["ask", "accept-edits", "plan"];
/// The longest name, and the longest other one-line value.
const MAX_NAME: usize = 60;
const MAX_VALUE: usize = 300;
/// The longest instructions.
pub const MAX_INSTRUCTIONS: usize = 16 << 10;
/// The most named agents read from the folder.
const MAX_FILES: usize = 200;

/// A named agent as its file says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamedAgent {
    /// The file's name without `.md`: lower-case letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub about: String,
    /// The agent program's kind (`agent.kind`), as a word.
    pub kind: String,
    /// The id of the account whose login its tasks run with. Empty: the one a task of its kind gets.
    pub account: String,
    /// Empty: the program's own default.
    pub model: String,
    pub effort: String,
    /// Empty: ask.
    pub mode: String,
    pub instructions: String,
}

pub(crate) fn plain(key: &str, v: &str, max: usize) -> Result<(), String> {
    if v.chars().count() > max {
        return Err(format!("{key} is longer than {max} characters"));
    }
    if v.chars().any(char::is_control) {
        return Err(format!("{key} is one line of plain text"));
    }
    Ok(())
}

/// A file name from a name: "Careful reviewer" is `careful-reviewer`.
pub fn id_from(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(40).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "agent".into()
    } else {
        out
    }
}

pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}

/// A header's keys with their values, in the file's order.
pub type Header = Vec<(&'static str, String)>;

/// A file's header and what follows it: `key: value` lines between two `---` lines, each key one of `keys` and
/// there once, then the body without the blank lines around it. `what` is the thing the file holds, for the words
/// of a refusal. An organization's `org.md` is read the same way (`orgs.rs`).
pub fn header(text: &str, keys: &[&'static str], what: &str) -> Result<(Header, String), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or("");
    if first.trim_end() != "---" {
        return Err("the file does not start with a --- line".into());
    }
    let mut seen: Vec<(&'static str, String)> = Vec::new();
    let mut closed = false;
    let mut used = first.len();
    for line in lines.by_ref() {
        used += line.len();
        let l = line.trim_end_matches(['\n', '\r']);
        if l.trim_end() == "---" {
            closed = true;
            break;
        }
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        let (k, v) = l
            .split_once(':')
            .ok_or_else(|| format!("{l:?} is not a key: value line"))?;
        let k = k.trim();
        let Some(key) = keys.iter().find(|x| **x == k) else {
            return Err(format!(
                "{k:?} is not a key {what} has (it has {})",
                keys.join(", ")
            ));
        };
        if seen.iter().any(|(have, _)| have == key) {
            return Err(format!("{k} is there twice"));
        }
        let mut v = v.trim();
        for q in ['"', '\''] {
            if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
                v = &v[1..v.len() - 1];
            }
        }
        seen.push((key, v.to_string()));
    }
    if !closed {
        return Err("the header has no closing --- line".into());
    }
    let body = text.get(used.min(text.len())..).unwrap_or("");
    Ok((
        seen,
        body.trim_start_matches(['\n', '\r']).trim_end().to_string(),
    ))
}

impl NamedAgent {
    /// Every value as the rules above want it. The kind must be one Workroom knows.
    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a file name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return Err("a named agent needs a name".into());
        }
        plain("name", &self.name, MAX_NAME)?;
        for (k, v) in [
            ("about", &self.about),
            ("model", &self.model),
            ("effort", &self.effort),
        ] {
            plain(k, v, MAX_VALUE)?;
        }
        if self.kind.trim().is_empty() {
            return Err("a named agent needs its agent program (kind)".into());
        }
        AgentKind::parse(Some(&self.kind))?;
        if !self.account.is_empty() {
            agent::accounts::id_ok(&self.account).map_err(|why| format!("account: {why}"))?;
        }
        if !self.mode.is_empty() && !MODES.contains(&self.mode.as_str()) {
            return Err(format!(
                "mode is one of {} (got {:?})",
                MODES.join(", "),
                self.mode
            ));
        }
        if self.instructions.len() > MAX_INSTRUCTIONS {
            return Err(format!(
                "the instructions are longer than {} KB",
                MAX_INSTRUCTIONS >> 10
            ));
        }
        Ok(())
    }

    /// The account it names is one of the settings file's, and of its kind. An agent that names none passes.
    pub fn check_account(&self, accounts: &[agent::accounts::Account]) -> Result<(), String> {
        if self.account.is_empty() {
            return Ok(());
        }
        let Some(account) = accounts.iter().find(|a| a.id == self.account) else {
            return Err(format!(
                "its account {:?} is not in the settings file ([accounts.{}])",
                self.account, self.account
            ));
        };
        if account.kind.word() != self.kind.trim() {
            return Err(format!(
                "its account {:?} is a login of {}, not of its kind {}",
                self.account,
                account.kind.word(),
                self.kind
            ));
        }
        Ok(())
    }

    /// What a task started as this agent names as its agent: the account, else the kind.
    pub fn runs_as(&self) -> &str {
        if self.account.is_empty() {
            &self.kind
        } else {
            &self.account
        }
    }

    /// Read a file's text. `id` is the file's name without `.md`.
    pub fn parse(id: &str, text: &str) -> Result<NamedAgent, String> {
        let (head, body) = header(text, &KEYS, "a named agent")?;
        let mut a = NamedAgent {
            id: id.to_string(),
            instructions: body,
            ..NamedAgent::default()
        };
        for (key, v) in head {
            match key {
                "name" => a.name = v,
                "about" => a.about = v,
                "kind" => a.kind = v,
                "account" => a.account = v,
                "model" => a.model = v,
                "effort" => a.effort = v,
                _ => a.mode = v,
            }
        }
        a.check()?;
        Ok(a)
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let mut out = String::from("---\n");
        for (k, v) in [
            ("name", &self.name),
            ("about", &self.about),
            ("kind", &self.kind),
            ("account", &self.account),
            ("model", &self.model),
            ("effort", &self.effort),
            ("mode", &self.mode),
        ] {
            if !v.is_empty() || k == "name" || k == "kind" {
                out.push_str(&format!("{k}: {v}\n"));
            }
        }
        out.push_str("---\n");
        if !self.instructions.is_empty() {
            out.push('\n');
            out.push_str(&self.instructions);
            out.push('\n');
        }
        out
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "about": self.about,
            "kind": self.kind,
            "account": self.account,
            "model": self.model,
            "effort": self.effort,
            "mode": self.mode,
            "instructions": self.instructions,
        })
    }

    /// From the page's JSON, with the given id.
    pub fn from_json(id: &str, v: &Value) -> NamedAgent {
        let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        NamedAgent {
            id: id.to_string(),
            name: s("name"),
            about: s("about"),
            kind: s("kind"),
            account: s("account"),
            model: s("model"),
            effort: s("effort"),
            mode: s("mode"),
            instructions: v["instructions"]
                .as_str()
                .unwrap_or("")
                .replace("\r\n", "\n")
                .trim()
                .to_string(),
        }
    }
}

/// One file of the folder: the agent it holds, or why it cannot be used.
pub struct Listed {
    pub id: String,
    pub file: PathBuf,
    pub agent: Result<NamedAgent, String>,
}

/// Every `.md` file of the folder, by name. A folder that is not there is an empty one.
pub fn list(dir: &Path) -> Vec<Listed> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    files.truncate(MAX_FILES);
    files
        .into_iter()
        .map(|file| {
            let id = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let agent = if !id_ok(&id) {
                Err("its file name is not lower-case letters, digits and dashes".into())
            } else {
                match std::fs::metadata(&file) {
                    Ok(m) if m.len() > (MAX_INSTRUCTIONS as u64) + 4096 => {
                        Err("the file is too long to be a named agent".into())
                    }
                    _ => std::fs::read_to_string(&file)
                        .map_err(|e| format!("it cannot be read: {e}"))
                        .and_then(|t| NamedAgent::parse(&id, &t)),
                }
            };
            Listed { id, file, agent }
        })
        .collect()
}

/// One named agent by its id, as its file says it now; or why it cannot be used.
pub fn load(dir: &Path, id: &str) -> Result<NamedAgent, String> {
    if !id_ok(id) {
        return Err(format!("there is no named agent {id:?}"));
    }
    list(dir)
        .into_iter()
        .find(|l| l.id == id)
        .ok_or_else(|| format!("there is no named agent {id:?}"))?
        .agent
        .map_err(|why| format!("the named agent {id:?} cannot be used: {why}"))
}

/// Write a named agent's file, in place of any with its id. Written whole, then moved into place.
pub fn save(dir: &Path, a: &NamedAgent) -> Result<PathBuf, String> {
    a.check()?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let path = dir.join(format!("{}.md", a.id));
    let new = dir.join(format!(".{}.md.{}.new", a.id, std::process::id()));
    std::fs::write(&new, a.render())
        .and_then(|_| std::fs::rename(&new, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&new);
            format!("cannot write {}: {e}", path.display())
        })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> NamedAgent {
        NamedAgent {
            id: "careful-reviewer".into(),
            name: "Careful reviewer".into(),
            about: "Reads a change for what could break".into(),
            kind: "claude".into(),
            account: String::new(),
            model: "opus".into(),
            effort: "high".into(),
            mode: "ask".into(),
            instructions: "Look for what breaks.\n\n- first\n- second".into(),
        }
    }

    #[test]
    fn a_file_reads_back_as_it_was_written() {
        let a = sample();
        assert_eq!(NamedAgent::parse(&a.id, &a.render()), Ok(a.clone()));
        let bare = NamedAgent {
            about: String::new(),
            model: String::new(),
            effort: String::new(),
            mode: String::new(),
            instructions: String::new(),
            ..a
        };
        let text = bare.render();
        assert!(!text.contains("model:"), "{text}");
        assert_eq!(NamedAgent::parse(&bare.id, &text), Ok(bare));
    }

    #[test]
    fn a_hand_written_file_with_quotes_comments_and_a_body_with_dashes_is_read() {
        let text = "---\n# a note\nname: \"Docs writer\"\nkind: copilot\n\nmode: plan\n---\nWrite plainly.\n---\nThis line stays.\n";
        let a = NamedAgent::parse("docs", text).unwrap();
        assert_eq!(a.name, "Docs writer");
        assert_eq!(a.kind, "copilot");
        assert_eq!(a.mode, "plan");
        assert_eq!(a.instructions, "Write plainly.\n---\nThis line stays.");
    }

    #[test]
    fn a_key_it_does_not_know_or_a_bad_value_refuses_the_file() {
        let refused = [
            ("name: a\nkind: claude\ntools: all\n", "not a key"),
            ("name: a\nkind: gemini\n", "agent.kind is one of"),
            ("name: a\nkind: claude\nmode: yolo\n", "mode is one of"),
            ("kind: claude\n", "needs a name"),
            ("name: a\n", "needs its agent program"),
            ("name: a\nname: b\nkind: claude\n", "twice"),
            ("name a\nkind: claude\n", "key: value"),
        ];
        for (head, why) in refused {
            let said = NamedAgent::parse("x", &format!("---\n{head}---\n")).unwrap_err();
            assert!(said.contains(why), "{head:?}: {said}");
        }
        assert!(NamedAgent::parse("x", "name: a\n")
            .unwrap_err()
            .contains("---"));
        assert!(NamedAgent::parse("x", "---\nname: a\nkind: claude\n")
            .unwrap_err()
            .contains("closing"));
        let long = NamedAgent {
            instructions: "x".repeat(MAX_INSTRUCTIONS + 1),
            ..sample()
        };
        assert!(long.check().unwrap_err().contains("longer"));
        let two_lines = NamedAgent {
            about: "a\nb".into(),
            ..sample()
        };
        assert!(two_lines.check().is_err());
    }

    #[test]
    fn an_account_it_names_must_be_there_and_of_its_kind() {
        use agent::accounts::Account;
        let accounts = [
            Account {
                id: "work".into(),
                kind: AgentKind::Claude,
                label: String::new(),
                login_dir: Some("/srv/person/.claude-work".into()),
                program: None,
                server: None,
            },
            Account {
                id: "team".into(),
                kind: AgentKind::Copilot,
                label: String::new(),
                login_dir: None,
                program: None,
                server: None,
            },
        ];
        let with = |account: &str| NamedAgent {
            account: account.into(),
            ..sample()
        };
        assert_eq!(sample().check_account(&accounts), Ok(()));
        assert_eq!(sample().runs_as(), "claude");
        let work = with("work");
        assert_eq!(work.check_account(&accounts), Ok(()));
        assert_eq!(work.runs_as(), "work");
        let text = work.render();
        assert!(text.contains("kind: claude\naccount: work\n"), "{text}");
        assert_eq!(NamedAgent::parse(&work.id, &text), Ok(work));
        let gone = with("gone").check_account(&accounts).unwrap_err();
        assert!(gone.contains("not in the settings file"), "{gone}");
        let other = with("team").check_account(&accounts).unwrap_err();
        assert!(other.contains("a login of copilot"), "{other}");
        // A name no account can have is refused with the file, before the settings are asked.
        for bad in ["Work", "a b", "claude"] {
            assert!(
                with(bad).check().unwrap_err().starts_with("account:"),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_name_becomes_a_file_name() {
        assert_eq!(id_from("Careful reviewer"), "careful-reviewer");
        assert_eq!(id_from("  Docs / Writer (v2) "), "docs-writer-v2");
        assert_eq!(id_from("!!!"), "agent");
        assert!(id_ok(&id_from(&"long name ".repeat(20))));
        for bad in ["", "A", "a b", "../x", "-a", "a.md"] {
            assert!(!id_ok(bad), "{bad}");
        }
    }

    #[test]
    fn the_folder_lists_good_files_and_says_what_is_wrong_with_the_rest() {
        let dir =
            std::env::temp_dir().join(format!("workroom-named-agents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save(&dir, &sample()).unwrap();
        std::fs::write(
            dir.join("broken.md"),
            "---\nname: b\nkind: claude\nsecret: x\n---\n",
        )
        .unwrap();
        std::fs::write(dir.join("Not Ok.md"), "---\nname: b\nkind: claude\n---\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "not an agent").unwrap();
        let got = list(&dir);
        let ids: Vec<&str> = got.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["Not Ok", "broken", "careful-reviewer"]);
        assert!(got[0].agent.is_err() && got[1].agent.is_err());
        assert_eq!(got[2].agent.as_ref().unwrap(), &sample());
        assert_eq!(load(&dir, "careful-reviewer").unwrap(), sample());
        assert!(load(&dir, "broken").unwrap_err().contains("cannot be used"));
        assert!(load(&dir, "nobody").unwrap_err().contains("no named agent"));
        assert!(load(&dir, "../broken").is_err());
        // No half-written file is left behind.
        assert!(std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".new")));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(list(&dir).is_empty());
    }
}
