//! "Before you start": what Workroom does, in plain words, read and accepted once before any agent starts.
//!
//! The text is built from the settings Workroom runs with (the agent program, its network list, the folders it is
//! shown, the data folder, and the person's own rules), so what a person accepts is what is true on this machine. Accepting writes one entry to
//! the record with the text's version and hash and the facts it was built from. When those facts change so that an
//! agent can do more than was accepted (a place added to the network list, a tool folder, a rule that asks less) or
//! the text's version goes up, the screen asks again, naming what changed. A change that only lets agents do less (a
//! place taken off, a rule that asks more or refuses) is covered by what was accepted, and asks nothing
//! (`covers`). Withdrawing writes an entry too. Nothing is deleted.
//!
//!   workroom consent show | accept VERSION | withdraw   [--home DIR]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agent::entry::AgentEntry;
use agent::kinds::AgentKind;
use agent::rules::{Kind, Rules};
use serde_json::{json, Value};

use crate::settings::{self, Settings};

// The parts of the module, whose items are named as the module's own.
mod text;
pub use text::*;

/// Goes up when the text changes in what it says, not for a typo.
pub const VERSION: u64 = 8;
const SUBJECT: &str = "consent";

/// What the text says about this machine. Each is named, so a change can be shown by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// Which agent program runs (`agent.kind`).
    pub kind: AgentKind,
    pub program: String,
    /// The words the person gave to start an ACP agent (`agent.args`), when they are not Workroom's own for its kind:
    /// they can take away the program's own sandbox or its questions, so they are accepted with it.
    pub args: Option<Vec<String>>,
    pub network: Vec<String>,
    pub data: String,
    pub tools: Vec<String>,
    pub extra_ro: Vec<String>,
    /// The sign-in file that is shown to the agent, when there is one.
    pub sign_in: Option<String>,
    /// The settings say `agent.login_file = none`: no sign-in file is meant to be shown. Not the same as
    /// [`Facts::sign_in`] being none because no file was found, and the text says the two apart.
    pub sign_in_none: bool,
    /// The person's rules, each `name=word`, in a fixed order.
    pub rules: Vec<String>,
    /// Each project that has settings of its own, with them, in words.
    pub projects: Vec<String>,
    /// Each other agent a person may choose for a task (`agent.kinds`), with what it can reach, in words.
    pub choices: Vec<String>,
    /// What new work runs as when nobody chooses (`agent.default`), when it is one of [`Facts::choices`]: that line.
    /// None when new work runs as the agent program's own account. It changes what the text says, not what an
    /// agent can reach (each account offered is in `choices` either way), so it is not weighed in `covers`: picking
    /// another account that is offered asks nothing again.
    pub new_work: Option<String>,
    /// Each tool (MCP server) of the settings file, which a named agent may be given, in words
    /// (`agent::mcp::McpServer::line`): the program it runs in the sandbox, or the place it adds to the network.
    pub mcp: Vec<String>,
    /// What an agent of each of those projects can reach and do, as `reach` gives it, by the project's folder. Kept
    /// with an acceptance so that a later change can be weighed against it (`covers`); not part of the text.
    pub each_project: BTreeMap<String, Value>,
    /// What starts with nobody at the page (`intake.schedules`, `intake.hooks_start`), in words. Empty: nothing
    /// does, and the text says nothing of it.
    pub intake: Vec<String>,
    /// What the person calls each account, by its id, for the sentences that name one ("Run Qwen 4 on this machine
    /// instead"). Not a fact of what agents can do: a new name asks nothing again, and it is not kept with an
    /// acceptance.
    pub names: BTreeMap<String, String>,
}

/// What the text says when the schedules of workflow files are on.
pub const SCHEDULES_ON: &str = "Schedules are on (intake.schedules): a schedule written in a workflow file makes an     item at its times and runs that item's first step, agents included, with nobody at the page";
/// What the text says when agents may message each other (`messages.reach`), by its word.
pub fn messages_line(reach: &str) -> Option<&'static str> {
    match reach {
        "project" => Some(
            "Agents message each other (messages.reach = project): an agent at work may send a message to the agent \
             of any other item of its project, and a message that asks for an answer starts that agent's turn, with \
             nobody at the page; every message is in the record, and limits hold the rest for you",
        ),
        "goal" => Some(
            "Agents message each other (messages.reach = goal): an agent at work may send a message to the agent of \
             any other item of its project, and of any item of its goal in another project of its organization, and \
             a message that asks for an answer starts that agent's turn, with nobody at the page; every message is in \
             the record, and limits hold the rest for you",
        ),
        "family" => Some(
            "Agents message each other (messages.reach = family): an agent at work may send a message to the agent \
             of an item its own item made, was made by, or was made beside, and a message that asks for an answer \
             starts that agent's turn, with nobody at the page; every message is in the record, and limits hold the \
             rest for you",
        ),
        _ => None,
    }
}

/// What the text says when an item a webhook made runs by itself.
pub const HOOKS_RUN: &str = "Items made by webhooks run by themselves (intake.hooks_start): a request signed with a     hook's key makes an item and runs its first step, agents included, and the item holds text that was written     outside this machine";

impl Facts {
    /// The facts of the settings' agents, as both `start` and `workroom setup` find them.
    pub fn of_agents(agents: &crate::settings::Agents, data: &Path) -> Facts {
        Facts::of(&agents.every, data)
            .with_sign_in_none(agents.sign_in_none)
            .with_projects(&agents.projects, &agents.own)
            .with_choices(&agents.choices)
            .with_new_work(agents)
            .with_intake(agents.schedules_on, agents.hooks_run)
            .with_messages(agents.messages_reach)
            .with_mcp(&agents.mcp)
            .with_names(&agents.accounts)
    }

    pub fn of(agent: &AgentEntry, data: &Path) -> Facts {
        Facts {
            kind: agent.kind,
            // As named, not by its real path: claude's own install keeps each version in its own file, and an
            // update must not ask again.
            program: agent.program_named.to_string_lossy().into_owned(),
            args: args_given(agent),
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
            sign_in_none: false,
            rules: rules_facts(&agent.rules),
            projects: vec![],
            choices: vec![],
            new_work: None,
            mcp: vec![],
            each_project: BTreeMap::new(),
            intake: vec![],
            names: BTreeMap::new(),
        }
    }

    /// With what the person calls each account that has a name of its own.
    pub fn with_names(mut self, accounts: &[agent::accounts::Account]) -> Facts {
        self.names = accounts
            .iter()
            .filter(|a| !a.label.trim().is_empty())
            .map(|a| (a.id.clone(), a.label.trim().to_string()))
            .collect();
        self
    }

    /// With what new work runs as (`agent.default`) where it is not the agent program's own account: the line of
    /// [`Facts::choices`] that says it.
    pub fn with_new_work(mut self, agents: &crate::settings::Agents) -> Facts {
        let word = agents.default_word("");
        self.new_work = agents
            .choices
            .get(&(String::new(), word))
            .map(|agent| choice_line("", agent));
        self
    }

    /// With what starts by itself, as the settings say.
    pub fn with_intake(mut self, schedules_on: bool, hooks_run: bool) -> Facts {
        self.intake = [(schedules_on, SCHEDULES_ON), (hooks_run, HOOKS_RUN)]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, line)| line.to_string())
            .collect();
        self
    }

    /// With what the settings say of the sign-in: `agent.login_file = none` is a person's word, not a file that
    /// went missing (`settings::Agents::sign_in_none`).
    pub fn with_sign_in_none(mut self, none: bool) -> Facts {
        self.sign_in_none = none;
        self
    }

    /// With agents that message each other, as `messages.reach` says: one more line of what starts by itself.
    pub fn with_messages(mut self, reach: &str) -> Facts {
        self.intake.extend(messages_line(reach).map(str::to_string));
        self
    }

    /// With the tools (MCP servers) of the settings file: one line each.
    pub fn with_mcp(mut self, tools: &[agent::mcp::McpServer]) -> Facts {
        self.mcp = tools.iter().map(agent::mcp::McpServer::line).collect();
        self
    }

    /// With the other agents a person may choose for a task: one line each, by kind and project.
    pub fn with_choices(mut self, choices: &crate::settings::TaskAgents) -> Facts {
        self.choices = choices
            .iter()
            .map(|((dir, _), agent)| choice_line(dir, agent))
            .collect();
        self
    }

    /// What an agent can reach and do: these facts but the data folder, the projects and the other agents a task may
    /// choose (weighed on their own in `covers`).
    fn reach(&self) -> Value {
        let mut v = self.to_json();
        if let Some(o) = v.as_object_mut() {
            for key in [
                "data",
                "projects",
                "each_project",
                "choices",
                "new_work",
                "intake",
                "mcp",
            ] {
                o.remove(key);
            }
        }
        v
    }

    /// With the projects that have settings of their own: `own` holds the keys each one sets, and `agents` the agent
    /// it runs with.
    pub fn with_projects(
        mut self,
        agents: &BTreeMap<String, AgentEntry>,
        own: &BTreeMap<String, Vec<(&'static str, String)>>,
    ) -> Facts {
        self.projects = own
            .iter()
            .filter(|(_, keys)| !keys.is_empty())
            .filter_map(|(dir, keys)| {
                let agent = agents.get(dir)?;
                let keys: Vec<&str> = keys.iter().map(|(k, _)| *k).collect();
                Some(project_line(dir, &keys, agent))
            })
            .collect();
        let data = PathBuf::from(&self.data);
        self.each_project = own
            .iter()
            .filter(|(_, keys)| !keys.is_empty())
            .filter_map(|(dir, _)| Some((dir.clone(), Facts::of(agents.get(dir)?, &data).reach())))
            .collect();
        self
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.word(), "program": self.program, "args": self.args, "network": self.network,
            "data": self.data,
            "tools": self.tools, "extra_ro": self.extra_ro, "sign_in": self.sign_in,
            "sign_in_none": self.sign_in_none, "rules": self.rules,
            "projects": self.projects, "choices": self.choices, "new_work": self.new_work,
            "each_project": self.each_project,
            "intake": self.intake,
            "mcp": self.mcp,
        })
    }
}

/// How much a rule's word lets through, from a refusal to a "go ahead".
fn reach_of(word: &str) -> Option<u8> {
    match word {
        "deny" => Some(0),
        "ask" => Some(1),
        "allow" => Some(2),
        _ => None,
    }
}

/// Every item of `now` is in `then`.
fn within(then: &Value, now: &Value) -> bool {
    match (then.as_array(), now.as_array()) {
        (Some(t), Some(n)) => n.iter().all(|x| t.contains(x)),
        _ => false,
    }
}

/// Each rule of `now` lets through no more than the same rule of `then`.
fn rules_within(then: &Value, now: &Value) -> bool {
    let (Some(t), Some(n)) = (then.as_array(), now.as_array()) else {
        return false;
    };
    let word = |list: &[Value], name: &str| {
        list.iter()
            .filter_map(Value::as_str)
            .find_map(|r| r.strip_prefix(name)?.strip_prefix('=').and_then(reach_of))
    };
    n.iter().filter_map(Value::as_str).all(|r| {
        let name = r.split('=').next().unwrap_or("");
        matches!((word(t, name), word(n, name)), (Some(was), Some(is)) if is <= was)
    })
}

/// What an agent can reach and do now (`Facts::reach`) is no more than it could then: the same program, no place,
/// folder or sign-in it was not shown then, and no rule that asks less.
fn reach_within(then: &Value, now: &Value) -> bool {
    let same = |k: &str| then.get(k).is_some() && then[k] == now[k];
    same("kind")
        && same("program")
        // Words of the person's own to start it are the ones accepted; Workroom's own (null) need nothing. An
        // acceptance from before they were kept had Workroom's own.
        && (now["args"].is_null() || then.get("args") == Some(&now["args"]))
        && (now["sign_in"].is_null() || same("sign_in"))
        && ["network", "tools", "extra_ro"]
            .iter()
            .all(|k| within(&then[*k], &now[*k]))
        && rules_within(&then["rules"], &now["rules"])
}

/// Does an acceptance of the facts `then` (as `to_json` wrote them) cover the facts `now`? It does when no agent, of
/// any project, can do more now than it could then: a change that only takes away needs no new acceptance.
pub fn covers(then: &Value, now: &Facts) -> bool {
    let now_json = now.to_json();
    if then.get("data") != Some(&now_json["data"]) || !reach_within(then, &now.reach()) {
        return false;
    }
    // Each agent a task may choose now (`agent.kinds`), with what it reaches, was offered as it is when accepted: a new
    // one, or one that reaches more, asks again. One taken away needs nothing.
    let chosen_then: Vec<&Value> = then
        .get("choices")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    if !now
        .choices
        .iter()
        .all(|line| chosen_then.iter().any(|c| c.as_str() == Some(line)))
    {
        return false;
    }
    // Nothing starts by itself now that did not when accepted. An acceptance from before there was intake had none.
    let started_then = then.get("intake").cloned().unwrap_or_else(|| json!([]));
    if !within(&started_then, &now_json["intake"]) {
        return false;
    }
    // Each tool (MCP server) an agent may be given now was there, as it is, when accepted: a new one, or one whose
    // program, words or address changed, asks again. One taken away needs nothing. An acceptance from before there
    // were tools was of none.
    let tools_then: Vec<&str> = then
        .get("mcp")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if !now
        .mcp
        .iter()
        .all(|line| tools_then.contains(&line.as_str()))
    {
        return false;
    }
    if then.get("projects").unwrap_or(&json!([])) == &now_json["projects"] {
        return true;
    }
    // An acceptance from before each project's reach was kept says nothing a change can be weighed against.
    let Some(was) = then.get("each_project").and_then(Value::as_object) else {
        return false;
    };
    let every_then = {
        let mut v = then.clone();
        if let Some(o) = v.as_object_mut() {
            for key in [
                "data",
                "projects",
                "each_project",
                "choices",
                "new_work",
                "intake",
                "mcp",
            ] {
                o.remove(key);
            }
        }
        v
    };
    let every_now = now.reach();
    let dirs: std::collections::BTreeSet<&String> =
        was.keys().chain(now.each_project.keys()).collect();
    dirs.into_iter().all(|dir| {
        reach_within(
            was.get(dir).unwrap_or(&every_then),
            now.each_project.get(dir).unwrap_or(&every_now),
        )
    })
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
    let accepted = accepts(last, f);
    let mut changed = Vec::new();
    if let Some(l) = last.filter(|l| l.action == "consent.accept" && !accepted) {
        if l.version != VERSION {
            changed.push("the text itself".to_string());
        }
        let current = f.to_json();
        for (key, name) in FACT_NAMES {
            // An acceptance from before projects had settings of their own was of none.
            let then = match l.facts.get(key) {
                None if ["projects", "choices", "mcp", "intake"].contains(&key) => Some(json!([])),
                then => then.cloned(),
            };
            if then.is_some_and(|then| then != current[key]) {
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
        "text": text(f),
        "changed": changed,
        "withdrawn": last.is_some_and(|l| l.action == "consent.withdraw"),
        "accepted_at": last.filter(|_| accepted).map(|l| l.ts),
        // Accepted as it read then, which let agents do more than this text does now.
        "covered": accepted && last.is_some_and(|l| l.hash != now),
    })
}

pub fn is_accepted(record_file: &Path, f: &Facts) -> Result<bool, String> {
    Ok(accepts(last_word(record_file)?.as_ref(), f))
}

/// Does this last word accept the text as it reads with these facts?
/// It does when it accepted this text, or a text of this version whose facts let agents do at least as much.
pub fn accepts(last: Option<&Last>, f: &Facts) -> bool {
    last.is_some_and(|l| {
        l.action == "consent.accept"
            && (l.hash == hash(f) || (l.version == VERSION && covers(&l.facts, f)))
    })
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
    crate::paths::append_as_person(home, action, SUBJECT, detail)
}

/// The facts for this machine, from the settings, as `start` would find them.
pub fn facts_here(home: Option<String>) -> Result<(PathBuf, Facts), String> {
    let settings = Settings::load()?;
    let home = crate::paths::data_folder(home, &settings)?;
    // The person's home folder as the server reads it: an empty HOME is none, in both.
    let agents = settings::Agents::of(&settings, crate::paths::user_home().as_deref(), &home)?;
    let facts = Facts::of_agents(&agents, &home);
    Ok((home, facts))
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
    let mut it = crate::cmdline::Words::new(args);
    while let Some(w) = it.next() {
        match w {
            // Without its folder, the default one.
            "--home" => home = it.value(w).ok(),
            other => words.push(other.to_string()),
        }
    }
    let usage = || {
        crate::cmdline::usage(
            "usage: workroom consent show | accept VERSION | withdraw   [--home DIR]",
        )
    };
    let (home, facts) = match facts_here(home) {
        Ok(x) => x,
        Err(why) => return crate::cmdline::failed("consent", why),
    };
    let file = crate::paths::record_file(&home);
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
        Err(why) => crate::cmdline::failed("consent", why),
    }
}

#[cfg(test)]
mod tests;
