//! "Before you start": what Workroom does, in plain words, read and accepted once before any agent starts.
//!
//! The text is built from the settings Workroom runs with (the agent program, its network list, the folders it is
//! shown, the data folder, and the person's own rules), so what a person accepts is what is true on this machine. Accepting writes one entry to
//! the record with the text's version and hash and the facts it was built from. When those facts change (a place on
//! the network list, a tool folder) or the text's version goes up, the hash changes and the screen asks again,
//! naming what changed. Withdrawing writes an entry too. Nothing is deleted.
//!
//!   workroom consent show | accept VERSION | withdraw   [--home DIR]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agent::entry::AgentEntry;
use agent::rules::{Kind, Rules};
use ledger::json::{Map as LMap, Value as LValue};
use ledger::{NewEntry, Record};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use store::Store;

use crate::settings::{self, Settings};

/// Goes up when the text changes in what it says, not for a typo.
pub const VERSION: u64 = 2;
const SUBJECT: &str = "consent";

/// What the text says about this machine. Each is named, so a change can be shown by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub program: String,
    pub network: Vec<String>,
    pub data: String,
    pub tools: Vec<String>,
    pub extra_ro: Vec<String>,
    /// The sign-in file that is shown to the agent, when there is one.
    pub sign_in: Option<String>,
    /// The person's rules, each `name=word`, in a fixed order.
    pub rules: Vec<String>,
}

impl Facts {
    pub fn of(agent: &AgentEntry, data: &Path) -> Facts {
        Facts {
            // As named, not by its real path: claude's own install keeps each version in its own file, and an
            // update must not ask again.
            program: agent.program_named.to_string_lossy().into_owned(),
            network: agent
                .egress
                .iter()
                .map(|(h, p)| format!("{h}:{p}"))
                .collect(),
            data: data.to_string_lossy().into_owned(),
            tools: agent
                .tools
                .iter()
                .map(|t| t.to_string_lossy().into_owned())
                .collect(),
            extra_ro: agent
                .extra_ro
                .iter()
                .map(|(s, d)| format!("{s} as {d}"))
                .collect(),
            // Bound into the sandbox only when it is there, as the engine does.
            sign_in: agent
                .login_file
                .as_ref()
                .filter(|f| f.exists())
                .map(|f| f.to_string_lossy().into_owned()),
            rules: rules_facts(&agent.rules),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "program": self.program, "network": self.network, "data": self.data,
            "tools": self.tools, "extra_ro": self.extra_ro, "sign_in": self.sign_in, "rules": self.rules,
        })
    }
}

fn rules_facts(r: &Rules) -> Vec<String> {
    let mut out: Vec<String> = Kind::ALL
        .iter()
        .map(|k| {
            format!(
                "{}={}",
                k.setting().0.trim_start_matches("rules."),
                r.get(*k).word()
            )
        })
        .collect();
    out.push(format!(
        "finish_unreviewed={}",
        if r.finish_unreviewed { "allow" } else { "deny" }
    ));
    out
}

/// The person's rules, in words.
fn rules_text(rules: &[String]) -> String {
    let word = |name: &str| {
        rules
            .iter()
            .find_map(|r| r.strip_prefix(&format!("{name}=")))
            .unwrap_or("")
    };
    let of = |answer: &str| -> Vec<&str> {
        Kind::ALL
            .iter()
            .filter(|k| word(k.setting().0.trim_start_matches("rules.")) == answer)
            .map(|k| k.words())
            .collect()
    };
    let mut parts = Vec::new();
    for (answer, lead) in [
        ("allow", "An agent goes ahead without asking you for:"),
        ("ask", "It asks you first for:"),
        ("deny", "It is refused, without asking you, for:"),
    ] {
        let kinds = of(answer);
        if !kinds.is_empty() {
            parts.push(format!("{lead} {}.", kinds.join(", ")));
        }
    }
    if word("edits") == "ask" {
        parts.push("When you make a task, you can let it change files without asking.".into());
    }
    parts.push(
        "A question an agent puts to you is always yours to answer, and a second agent that reviews a change may only \
         read."
            .into(),
    );
    parts.push(if word("finish_unreviewed") == "deny" {
        "A task is finished (merged, for a git project) only when you press it and a review approved the change as \
         it is."
            .into()
    } else {
        "A task is finished (merged, for a git project) only when you press it, with or without a review.".into()
    });
    parts.push(
        "These are your rules: change them in Settings or with `workroom config set rules.…`. An agent cannot \
         change them, since the settings file is outside its sandbox."
            .into(),
    );
    parts.join(" ")
}

/// The names of the facts, as the page shows a change.
const FACT_NAMES: [(&str, &str); 7] = [
    ("program", "the agent program"),
    ("network", "where an agent can connect"),
    ("data", "the data folder"),
    ("tools", "the tool folders an agent is shown"),
    ("extra_ro", "other folders an agent is shown"),
    ("sign_in", "the agent's sign-in"),
    ("rules", "your rules"),
];

fn list(items: &[String], none: &str) -> String {
    if items.is_empty() {
        none.to_string()
    } else {
        items.join(", ")
    }
}

/// The text, as titled paragraphs.
pub fn sections(f: &Facts) -> Vec<(&'static str, String)> {
    let network = if f.network.is_empty() {
        "Nowhere: agents have no network at all, so they cannot reach their model either."
            .to_string()
    } else {
        format!(
            "Only {}. Its commands have no network at all.",
            f.network.join(", ")
        )
    };
    let mut shown = "A copy of the project you give it, the system's /usr, and nothing else of this machine: not your \
                     home folder, your keys or your other projects."
        .to_string();
    if !f.tools.is_empty() {
        shown.push_str(&format!(
            " Also these tool folders, read-only: {}.",
            list(&f.tools, "")
        ));
    }
    if !f.extra_ro.is_empty() {
        shown.push_str(&format!(
            " Also these, read-only: {}.",
            list(&f.extra_ro, "")
        ));
    }
    let sign_in = match &f.sign_in {
        Some(file) => format!(
            "The agent's sign-in file ({file}) is inside its sandbox, read-only, because the program needs it. \
             Settings keep the agent's tools away from it, and no one has yet tried to get past them."
        ),
        None => "No sign-in file of the agent program was found, so none is shown to the agent.".to_string(),
    };
    vec![
        (
            "What runs",
            format!(
                "The agent program at {}, unmodified, signed in as you. What it does counts against your Claude plan \
                 or API account, under Anthropic's terms.",
                f.program
            ),
        ),
        ("What an agent can see", shown),
        ("Where it can connect", network),
        (
            "What leaves this machine",
            "What the agent reads and writes goes to its model's provider, as with any session of the agent program. \
             Workroom itself sends nothing anywhere: no account, no telemetry."
                .to_string(),
        ),
        (
            "What changes on your machine",
            format!(
                "A data folder at {}. In each project you add: a branch and a worktree for each task. Your own files \
                 change only when you finish a task. Nothing is pushed.",
                f.data
            ),
        ),
        ("Your rules", rules_text(&f.rules)),
        (
            "What is not proven yet",
            format!(
                "{sign_in} The sandbox shares your kernel; it is not a virtual machine. Any program running as you can \
                 use the page, which has no password yet."
            ),
        ),
    ]
}

/// The hash of the text as shown: its version and every paragraph.
pub fn hash(f: &Facts) -> String {
    let text = json!({"version": VERSION, "sections": sections(f)}).to_string();
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The text for a terminal.
pub fn render(f: &Facts) -> String {
    let mut out = format!("Before you start (version {VERSION})\n\n");
    out.push_str("Agent Workroom runs a coding agent for you, in a sandbox, on copies of your projects. Please read this once.\n");
    for (title, body) in sections(f) {
        out.push_str(&format!("\n{title}.\n"));
        out.push_str(&wrap(&body, 100));
    }
    out
}

fn wrap(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            out.push_str(&format!("  {line}\n"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push_str(&format!("  {line}\n"));
    }
    out
}

/// The last word in the record about consent.
#[derive(Debug, Clone)]
pub struct Last {
    pub action: String,
    pub ts: i64,
    pub hash: String,
    pub version: u64,
    pub facts: Value,
}

/// Read the record for the last acceptance or withdrawal. Lines that cannot be about consent are not parsed.
pub fn last_word(record_file: &Path) -> Result<Option<Last>, String> {
    let _lock = ledger::record::read_lock(record_file);
    let text = match std::fs::read_to_string(record_file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("the record cannot be read: {e}")),
    };
    Ok(text
        .lines()
        .rev()
        .filter(|l| l.contains("\"consent."))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|e| {
            e["subject"] == SUBJECT
                && (e["action"] == "consent.accept" || e["action"] == "consent.withdraw")
        })
        .map(|e| Last {
            action: e["action"].as_str().unwrap_or("").to_string(),
            ts: e["ts"].as_i64().unwrap_or(0),
            hash: e["detail"]["hash"].as_str().unwrap_or("").to_string(),
            version: e["detail"]["version"].as_u64().unwrap_or(0),
            facts: e["detail"]["facts"].clone(),
        }))
}

/// Where this person stands: accepted the text as it is now, or not, and if they had accepted an earlier one, what
/// changed since.
pub fn status(record_file: &Path, f: &Facts) -> Result<Value, String> {
    Ok(status_of(last_word(record_file)?.as_ref(), f))
}

/// `status`, from the last word already read.
pub fn status_of(last: Option<&Last>, f: &Facts) -> Value {
    let now = hash(f);
    let accepted = last.is_some_and(|l| l.action == "consent.accept" && l.hash == now);
    let mut changed = Vec::new();
    if let Some(l) = last.filter(|l| l.action == "consent.accept" && !accepted) {
        if l.version != VERSION {
            changed.push("the text itself".to_string());
        }
        let current = f.to_json();
        for (key, name) in FACT_NAMES {
            if l.facts.get(key).is_some() && l.facts[key] != current[key] {
                changed.push(name.to_string());
            }
        }
        if changed.is_empty() {
            changed.push("the text itself".to_string());
        }
    }
    json!({
        "accepted": accepted,
        "version": VERSION,
        "hash": now,
        "intro": "Agent Workroom runs a coding agent for you, in a sandbox, on copies of your projects. Please read this once.",
        "sections": sections(f).into_iter().map(|(t, b)| json!({"title": t, "text": b})).collect::<Vec<_>>(),
        "changed": changed,
        "withdrawn": last.is_some_and(|l| l.action == "consent.withdraw"),
        "accepted_at": last.filter(|_| accepted).map(|l| l.ts),
    })
}

pub fn is_accepted(record_file: &Path, f: &Facts) -> Result<bool, String> {
    Ok(accepts(last_word(record_file)?.as_ref(), f))
}

/// Does this last word accept the text as it reads with these facts?
pub fn accepts(last: Option<&Last>, f: &Facts) -> bool {
    last.is_some_and(|l| l.action == "consent.accept" && l.hash == hash(f))
}

/// The detail of an acceptance entry.
pub fn accept_detail(f: &Facts, via: &str) -> Value {
    json!({"version": VERSION, "hash": hash(f), "via": via, "facts": f.to_json()})
}

pub const REFUSAL: &str =
    "Read \"Before you start\" first: it says what an agent can reach on this machine. It is on \
                           this page, or run `workroom setup` in a terminal.";

/// Append one entry, as the program does when it runs: under the record's lock, with its anchor copy.
fn append(home: &Path, action: &str, detail: Value) -> Result<(), String> {
    for sub in ["", "record"] {
        crate::engine::make_private_dir(&home.join(sub))?;
    }
    let detail: LMap = match crate::engine::to_ledger(&detail) {
        LValue::Object(m) => m,
        _ => LMap::new(),
    };
    let mut store = Store::open(&home.join("workroom.db"))?;
    Record::new(home.join("record").join("ledger.ndjson"))
        .append(
            NewEntry {
                org: "local",
                actor: "person",
                action,
                subject: SUBJECT,
                detail,
            },
            &mut store,
        )
        .map(|_| ())
}

/// The facts for this machine, from the settings, as `start` would find them.
pub fn facts_here(home: Option<String>) -> Result<(PathBuf, Facts), String> {
    let settings = Settings::load()?;
    let home = settings::home_folder(home, &settings).ok_or(
        "no data folder: give --home DIR, set WORKROOM_HOME, or set home in the settings file",
    )?;
    std::fs::create_dir_all(&home).map_err(|e| format!("cannot make {}: {e}", home.display()))?;
    let home =
        std::fs::canonicalize(&home).map_err(|e| format!("cannot use {}: {e}", home.display()))?;
    let user_home = std::env::var_os("HOME").map(PathBuf::from);
    let agent =
        agent::entry::agent_from_lookup(user_home.as_deref(), &home, &|name| settings.var(name))?;
    let facts = Facts::of(&agent, &home);
    Ok((home, facts))
}

pub fn record_file(home: &Path) -> PathBuf {
    home.join("record").join("ledger.ndjson")
}

/// Accept from a terminal or a script: only the version that is current, so nobody accepts a text they were not
/// shown.
pub fn accept_here(home: &Path, f: &Facts, version: &str, via: &str) -> Result<(), String> {
    if version.trim() != VERSION.to_string() {
        return Err(format!(
            "the text of \"Before you start\" is version {VERSION}, not {version}: read it with `workroom consent show`"
        ));
    }
    append(home, "consent.accept", accept_detail(f, via))
}

/// `workroom consent`.
pub fn main(args: &[String]) -> ExitCode {
    let mut words = Vec::new();
    let mut home = None;
    let mut it = args.iter();
    while let Some(w) = it.next() {
        match w.as_str() {
            "--home" => home = it.next().cloned(),
            other => words.push(other.to_string()),
        }
    }
    let usage = || {
        eprintln!("usage: workroom consent show | accept VERSION | withdraw   [--home DIR]");
        ExitCode::from(2)
    };
    let (home, facts) = match facts_here(home) {
        Ok(x) => x,
        Err(why) => {
            eprintln!("workroom consent: {why}");
            return ExitCode::FAILURE;
        }
    };
    let file = record_file(&home);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["show"] => status(&file, &facts).map(|s| {
            print!("{}", render(&facts));
            println!();
            if s["accepted"] == true {
                println!("Accepted in the record.");
            } else if s["withdrawn"] == true {
                println!("Not accepted: it was withdrawn. Agents do not start until it is accepted again.");
            } else if let Some(c) = s["changed"].as_array().filter(|c| !c.is_empty()) {
                let names: Vec<&str> = c.iter().filter_map(Value::as_str).collect();
                println!("Accepted before, but this changed since: {}. Agents do not start until it is accepted again.", names.join(", "));
            } else {
                println!("Not accepted yet. Agents do not start until it is.");
            }
            println!("To accept: workroom consent accept {VERSION}");
        }),
        ["accept", version] => accept_here(&home, &facts, version, "terminal").map(|_| {
            println!("Accepted \"Before you start\", version {VERSION}. It is in the record.");
        }),
        ["withdraw"] => append(&home, "consent.withdraw", json!({"version": VERSION, "via": "terminal"})).map(|_| {
            println!("Withdrawn. No agent starts until \"Before you start\" is accepted again. Nothing was deleted.");
        }),
        _ => return usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("workroom consent: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            program: "/usr/local/bin/claude".into(),
            network: vec!["api.anthropic.com:443".into()],
            data: "/srv/workroom".into(),
            tools: vec![],
            extra_ro: vec![],
            sign_in: Some("/srv/me/.claude/.credentials.json".into()),
            rules: rules_facts(&Rules::default()),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("workroom-consent-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_text_names_what_is_true_here() {
        let text = render(&facts());
        assert!(text.contains("/usr/local/bin/claude"), "{text}");
        assert!(text.contains("Only api.anthropic.com:443"), "{text}");
        let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            one_line.contains("no one has yet tried to get past them"),
            "{text}"
        );
        assert!(
            one_line.contains("(/srv/me/.claude/.credentials.json)"),
            "{text}"
        );
        let mut f = facts();
        f.network.clear();
        assert!(render(&f).contains("no network at all"));
        f.tools.push("/opt/node".into());
        assert!(render(&f).contains("/opt/node"));
    }

    #[test]
    fn the_program_is_named_as_found_and_the_sign_in_only_when_it_is_there() {
        let dir = scratch("facts");
        let login = dir.join("credentials.json");
        let mut agent = AgentEntry {
            id: "claude".into(),
            program: "/opt/claude/versions/2.1.300".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: Some(login.clone()),
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: agent::rules::Rules::default(),
        };
        let before = Facts::of(&agent, &dir);
        assert_eq!(before.program, "/usr/local/bin/claude");
        assert_eq!(
            before.sign_in, None,
            "a sign-in file that is not there is not shown"
        );
        agent.program = "/opt/claude/versions/2.1.301".into();
        assert_eq!(
            hash(&Facts::of(&agent, &dir)),
            hash(&before),
            "an update does not ask again"
        );
        std::fs::write(&login, "{}").unwrap();
        let now = Facts::of(&agent, &dir);
        assert_eq!(now.sign_in.as_deref(), login.to_str());
        assert_ne!(hash(&now), hash(&before));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_text_says_the_persons_rules_and_a_change_of_them_asks_again() {
        let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
        let text = one_line(&facts());
        assert!(
            text.contains("It asks you first for: changing files, running commands, other tools"),
            "{text}"
        );
        assert!(text.contains("with or without a review"), "{text}");
        assert!(!text.contains("goes ahead"), "{text}");
        let mut f = facts();
        f.rules = rules_facts(&Rules {
            edits: agent::rules::Answer::Allow,
            commands: agent::rules::Answer::Deny,
            finish_unreviewed: false,
            ..Rules::default()
        });
        let text = one_line(&f);
        assert!(
            text.contains("An agent goes ahead without asking you for: changing files."),
            "{text}"
        );
        assert!(
            text.contains("It is refused, without asking you, for: running commands."),
            "{text}"
        );
        assert!(
            text.contains("a review approved the change as it is"),
            "{text}"
        );
        assert_ne!(hash(&f), hash(&facts()));
    }

    #[test]
    fn a_wider_reach_is_a_different_text() {
        let mut f = facts();
        let before = hash(&f);
        f.network.push("example.com:443".into());
        assert_ne!(hash(&f), before);
        let mut g = facts();
        g.tools.push("/opt/node".into());
        assert_ne!(hash(&g), before);
        let mut k = facts();
        k.sign_in = Some("/srv/me/.ssh/id_ed25519".into());
        assert_ne!(
            hash(&k),
            before,
            "another file shown as the sign-in asks again"
        );
        assert_eq!(hash(&facts()), before, "the same facts give the same hash");
    }

    #[test]
    fn accepting_withdrawing_and_a_change_are_read_back_from_the_record() {
        let home = scratch("record");
        let f = facts();
        let file = record_file(&home);
        assert!(
            !is_accepted(&file, &f).unwrap(),
            "nothing accepted on a new record"
        );
        assert!(
            accept_here(&home, &f, "0", "terminal").is_err(),
            "only the current version"
        );
        accept_here(&home, &f, &VERSION.to_string(), "terminal").unwrap();
        assert!(is_accepted(&file, &f).unwrap());
        let mut wider = f.clone();
        wider.network.push("example.com:443".into());
        assert!(
            !is_accepted(&file, &wider).unwrap(),
            "a wider network asks again"
        );
        let s = status(&file, &wider).unwrap();
        assert_eq!(s["changed"], json!(["where an agent can connect"]));
        append(&home, "consent.withdraw", json!({"version": VERSION})).unwrap();
        assert!(!is_accepted(&file, &f).unwrap(), "withdrawn");
        assert_eq!(status(&file, &f).unwrap()["withdrawn"], true);
        // The record still checks out after both, and holds both.
        let anchors = Store::open_read_only(&home.join("workroom.db"))
            .unwrap()
            .anchors()
            .unwrap();
        let r = ledger::report::verify(&file, Some(&anchors)).unwrap();
        assert!(r.ok && r.entries == 2, "{:?}", r.problems);
        let _ = std::fs::remove_dir_all(home);
    }
}
