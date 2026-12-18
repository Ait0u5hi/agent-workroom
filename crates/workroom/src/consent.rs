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

/// Goes up when the text changes in what it says, not for a typo.
pub const VERSION: u64 = 7;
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
        "read_commands={}",
        if r.read_commands { "allow" } else { "ask" }
    ));
    out
}

/// What a project sets of its own, in words: only the settings it has, each as the agent runs with it.
fn project_line(dir: &str, keys: &[&str], agent: &AgentEntry) -> String {
    let joined = |items: Vec<String>| items.join(", ");
    let mut parts = Vec::new();
    for key in keys {
        let part = match *key {
            "agent.kind" => format!("runs {}", agent.kind.name()),
            "agent.program" => format!("program {}", agent.program_named.to_string_lossy()),
            "agent.args" => match args_given(agent) {
                Some(words) => format!("started as `{}`", words.join(" ")),
                None => format!("started as {}'s own words", agent.kind.name()),
            },
            "agent.egress" if agent.egress.is_empty() => "no network at all".to_string(),
            "agent.egress" => format!(
                "connects only to {}",
                joined(
                    agent
                        .egress
                        .iter()
                        .map(|(h, p)| format!("{h}:{p}"))
                        .collect()
                )
            ),
            "agent.tools" if agent.tools.is_empty() => "no tool folders".to_string(),
            "agent.tools" => format!(
                "tool folders, read-only: {}",
                joined(
                    agent
                        .tools
                        .iter()
                        .map(|t| t.to_string_lossy().into_owned())
                        .collect()
                )
            ),
            "agent.extra_ro" if agent.extra_ro.is_empty() => "no other folders".to_string(),
            "agent.extra_ro" => format!(
                "other folders, read-only: {}",
                joined(
                    agent
                        .extra_ro
                        .iter()
                        .map(|(s, d)| format!("{s} as {d}"))
                        .collect()
                )
            ),
            "rules.read_commands" => format!(
                "commands that only read: {}",
                if agent.rules.read_commands {
                    "allow"
                } else {
                    "ask"
                }
            ),
            other => match Kind::ALL.iter().find(|k| k.setting().0 == other) {
                Some(k) => format!("{}: {}", k.words(), agent.rules.get(*k).word()),
                None => continue,
            },
        };
        parts.push(part);
    }
    format!("{dir}: {}", parts.join("; "))
}

/// The words that start an ACP agent when the person gave them (`agent.args`) and they are not Workroom's own for
/// its kind; None for Workroom's own, and for Hermes Agent, which Workroom starts by Hermes' own start-up.
fn args_given(agent: &AgentEntry) -> Option<Vec<String>> {
    (agent.hermes.is_none()
        && agent
            .args
            .iter()
            .map(String::as_str)
            .ne(agent.kind.acp_args().iter().copied()))
    .then(|| agent.args.clone())
}

/// What another agent offered for a task is and reaches, in words: its kind, where it is offered, its program, its
/// sign-in and its network list.
fn choice_line(dir: &str, agent: &AgentEntry) -> String {
    let place = if dir.is_empty() {
        String::new()
    } else {
        format!(" in {dir}")
    };
    let sign_in = agent
        .login_file
        .as_ref()
        .filter(|f| f.exists())
        .map_or("no sign-in file".to_string(), |f| {
            format!("sign-in {}", f.to_string_lossy())
        });
    let network = if let Some(key) = agent.server.as_ref().and_then(|s| s.key.as_ref()) {
        let server = agent
            .server
            .as_ref()
            .map(|s| s.base_url())
            .unwrap_or_default();
        format!(
            "connects only to {server}, where Workroom's proxy adds your API key (header {}) outside the sandbox: \
             the agent never holds the key, and can spend what the key allows at that one place",
            key.header
        )
    } else if let Some(server) = &agent.server {
        format!(
            "connects only to your own model server {} (model {})",
            server.base_url(),
            server.model
        )
    } else if agent.egress.is_empty() {
        "no network at all".to_string()
    } else {
        let places: Vec<String> = agent
            .egress
            .iter()
            .map(|(h, p)| format!("{h}:{p}"))
            .collect();
        format!("connects only to {}", places.join(", "))
    };
    // An account is named with its program: two logins of one program are two lines.
    let account = if agent.id == agent.kind.word() {
        String::new()
    } else {
        format!(", account {}", agent.id)
    };
    // Hermes Agent's install is shown read-only by its folders (its code, its Python environment and the Python that
    // was made from), which `hermes update` can change: they are part of what is accepted.
    let shown = agent.hermes.as_ref().map_or(String::new(), |h| {
        let folders: Vec<String> = h
            .folders
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect();
        format!("; its install shown read-only: {}", folders.join(", "))
    });
    let words =
        args_given(agent).map_or(String::new(), |a| format!(" started as `{}`", a.join(" ")));
    format!(
        "{}{account}{place}: {}{words}; {sign_in}; {network}{shown}",
        agent.kind.name(),
        agent.program_named.to_string_lossy()
    )
}

/// The name an account's line (`choice_line`) gives it, without the project it is offered in. "Claude Code, account
/// qwen-local" is said as the person named the account: "Qwen on this machine (Claude Code)". The id stays in the
/// details, which are the facts as accepted.
fn choice_name(line: &str, names: &BTreeMap<String, String>) -> String {
    let who = line.split_once(": ").map_or(line, |(who, _)| who);
    let name = who.split_once(" in /").map_or(who, |(name, _)| name);
    match name.split_once(", account ") {
        // Labels need not be unique: where two accounts share one, each is told apart by its id.
        Some((program, id)) => names.get(id).map_or(name.to_string(), |label| {
            if names.values().filter(|l| *l == label).count() > 1 {
                format!("{label} ({program}, account {id})")
            } else {
                format!("{label} ({program})")
            }
        }),
        None => name.to_string(),
    }
}

/// Who a line of [`Facts::choices`] is, as one account apart from every other: its id, or the program's name for a
/// kind's own login. Two lines are the same account when these are the same, whatever their labels.
fn choice_id(line: &str) -> &str {
    let who = line.split_once(": ").map_or(line, |(who, _)| who);
    let name = who.split_once(" in /").map_or(who, |(name, _)| name);
    name.split_once(", account ").map_or(name, |(_, id)| id)
}

/// The server an account's line names, for one on a model server of the person's own or with a key: the one place
/// its agents reach (`AgentEntry::reaches`).
fn server_in(line: &str) -> Option<&str> {
    let rest = line.split_once("connects only to ")?.1;
    let rest = rest.strip_prefix("your own model server ").unwrap_or(rest);
    rest.split([' ', ',', ';']).next().filter(|s| !s.is_empty())
}

/// The places an account's line (`choice_line`) says its agents reach, as host:port: its server, for one on a model
/// server of the person's own or with a key, else its network list; none for one with no network at all.
fn places_in(line: &str) -> Vec<String> {
    if matches!(Way::of(line), Way::OwnServer | Way::ApiKey) {
        return server_in(line)
            .map(|s| {
                let hp = s.split_once("://").map_or(s, |(_, rest)| rest);
                vec![hp.trim_end_matches('/').to_string()]
            })
            .unwrap_or_default();
    }
    line.split_once("connects only to ")
        .map(|(_, rest)| rest.split(';').next().unwrap_or(""))
        .map(|list| {
            list.split(", ")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// What the text's picture draws: the account new work runs as, with the places it reaches, and each other account a
/// task can run, with its own. The program's own account is named by the program and reaches the network list.
fn picture(f: &Facts, new_work: Option<&(String, &str)>) -> Value {
    let own = json!({"name": f.kind.name(), "places": f.network});
    let (first, mut others) = match new_work {
        Some((who, line)) => (json!({"name": who, "places": places_in(line)}), vec![own]),
        None => (own, vec![]),
    };
    let mut named = vec![first["name"].clone()];
    for line in &f.choices {
        let name = json!(choice_name(line, &f.names));
        if !named.contains(&name) {
            named.push(name.clone());
            others.push(json!({"name": name, "places": places_in(line)}));
        }
    }
    json!({"new_work": first, "others": others})
}

/// What the text says of the account new work runs as (`agent.default`), when it is not the program's own: what a task
/// that names no other runs as, the way it gets to its model, and, for a server, the one place it reaches.
fn new_work_line(who: &str, line: &str) -> String {
    let start = format!(
        "Run {who} for new work, which is any task, quick chat or item that names no other agent"
    );
    match (Way::of(line), server_in(line)) {
        (Way::OwnServer, Some(server)) => format!(
            "{start}: on a model server of your own, with no sign-in and no key, connecting to {server} and \
             nowhere else. What they read and write goes to that server, and nothing is billed to a plan of yours"
        ),
        (Way::ApiKey, Some(server)) => format!(
            "{start}: with an API key you stored, connecting to {server} and nowhere else; their work is billed \
             to that key's account. They never hold the key"
        ),
        (Way::NoSignIn, _) => format!(
            "{start}: no sign-in file was found for it, so none is shown to it; it reaches that program's own \
             places, as the details list them"
        ),
        _ => format!(
            "{start}: with your sign-in, reaching that program's own places, as the details list them"
        ),
    }
}

/// How an account offered for a task gets to its model, read from its line (`choice_line`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    /// A sign-in file of the person's is shown to it.
    SignIn,
    /// Its program signs in by a file, and none was found.
    NoSignIn,
    /// A model server of the person's own: no sign-in and no key.
    OwnServer,
    /// A key the person stored, which the proxy adds outside the sandbox.
    ApiKey,
}

impl Way {
    fn of(line: &str) -> Way {
        if line.contains("where Workroom's proxy adds your API key") {
            Way::ApiKey
        } else if line.contains("connects only to your own model server ") {
            Way::OwnServer
        } else if line.contains("; no sign-in file; ") {
            Way::NoSignIn
        } else {
            Way::SignIn
        }
    }
}

/// The names of the facts, as the page shows a change.
const FACT_NAMES: [(&str, &str); 12] = [
    ("kind", "which agent program runs"),
    ("program", "the agent program"),
    ("network", "where an agent can connect"),
    ("data", "the data folder"),
    ("tools", "the tool folders an agent is shown"),
    ("extra_ro", "other folders an agent is shown"),
    ("sign_in", "the agent's sign-in"),
    ("rules", "your rules"),
    ("projects", "the settings of a project"),
    ("choices", "the other agents a task can run"),
    ("mcp", "the tools (MCP servers) an agent can be given"),
    (
        "intake",
        "what starts work with nobody at the page (schedules, webhooks, messages between agents)",
    ),
];

/// The line under the title, in the terminal and on the page.
pub const INTRO: &str =
    "Workroom runs an AI agent for you, in a sandbox, on a copy of your project. Here is what \
                         that means on this machine. You only need to read this once.";

/// What one of the person's rules says, as the screen shows it: what an agent wants to do, the answer, and the
/// answer's tone (`ok`, `ask` or `no`).
fn rule_row(label: &str, value: &str, tone: &str) -> Value {
    json!({"label": label, "value": value, "tone": tone})
}

/// The person's rules, one row each, and a note under them.
fn rules_rows(rules: &[String]) -> (Vec<Value>, Vec<String>) {
    let word = |name: &str| {
        rules
            .iter()
            .find_map(|r| r.strip_prefix(&format!("{name}=")))
            .unwrap_or("")
            .to_string()
    };
    let mut rows: Vec<Value> = Kind::ALL
        .iter()
        .map(|k| {
            let label = match k {
                Kind::Edits => "Change files",
                Kind::Commands => "Run commands",
                Kind::OtherTools => "Use other tools, such as fetching a web page",
            };
            match word(k.setting().0.trim_start_matches("rules.")).as_str() {
                "allow" => rule_row(label, "Goes ahead", "ok"),
                "deny" => rule_row(label, "Refused", "no"),
                _ => rule_row(label, "Asks you first", "ask"),
            }
        })
        .collect();
    // Commands that only read follow the rule on commands unless that lets them through or refuses them all.
    if word("commands") == "ask" || word("commands").is_empty() {
        rows.insert(
            2,
            if word("read_commands") == "ask" {
                rule_row(
                    "Run commands that only read files, such as ls, cat or grep",
                    "Asks you first",
                    "ask",
                )
            } else {
                rule_row(
                    "Run commands that only read files, such as ls, cat or grep",
                    "Goes ahead",
                    "ok",
                )
            },
        );
    }
    rows.push(rule_row(
        "Finish a task",
        "Only when you press Finish",
        "ask",
    ));
    let mut notes = Vec::new();
    if word("edits") == "ask" {
        notes.push("When you make a task, you can let it change files without asking.".to_string());
    }
    notes.push("You can change these in Settings at any time. Agents can't.".to_string());
    (rows, notes)
}

/// A place on the network list as a person reads it: the port only when it is not the usual one.
fn place(hp: &str) -> String {
    hp.strip_suffix(":443").unwrap_or(hp).to_string()
}

/// "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn or_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The last part of a folder's path, to name a project in a sentence.
fn folder_name(dir: &str) -> String {
    Path::new(dir)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string())
}

/// The text: a short summary that a person reads (what agents can and can't do, their rules, what is good to know),
/// and the details it rests on (paths, the network list with ports, each project's own settings), which the page
/// keeps folded. All of it is hashed, so a change in the details asks again too.
pub fn text(f: &Facts) -> Value {
    let claude = f.kind == AgentKind::Claude;
    let mut can = vec!["Work on a copy of a project you add, never on the original".to_string()];
    let mut cannot = vec!["See your home folder, your keys or your other projects".to_string()];
    // New work runs as another account than the program's own (`agent.default`): it is said first, with the place it
    // reaches, and what the program's own account does is said as what a task gets when it is chosen for it.
    let new_work = f
        .new_work
        .as_deref()
        .map(|line| (choice_name(line, &f.names), line));
    if let Some((who, line)) = &new_work {
        can.push(new_work_line(who, line));
    }
    let chosen = if new_work.is_some() {
        format!(
            " when a task runs as {}'s default account, which you choose for it",
            f.kind.name()
        )
    } else {
        String::new()
    };
    // What an agent bills its work to follows the accounts that are there: a sign-in only where one is shown.
    match (&f.sign_in, claude) {
        (Some(_), true) => can.push(format!(
            "Use your Claude sign-in{chosen}: their work counts against your Claude plan or API account"
        )),
        (Some(_), false) => can.push(format!(
            "Run {} with your sign-in{chosen}: their work counts against {}",
            f.kind.name(),
            f.kind.account()
        )),
        (None, _) => cannot.push(format!(
            "Use a sign-in of yours on {}'s default account: none is shown to them, so a task that runs as that \
             account is not signed in",
            f.kind.name()
        )),
    }
    if f.network.is_empty() && f.choices.is_empty() {
        cannot.push(
            "Use the network: they have no network at all, so they can't reach their model either"
                .into(),
        );
    } else if f.network.is_empty() {
        // The default account reaches nothing, and another account is offered: what that one reaches is said
        // with it, below.
        cannot.push(format!(
            "Use the network on {}'s default account: it has none. Each other account a task can run reaches only \
             what is listed for it",
            f.kind.name()
        ));
    } else {
        let places: Vec<String> = f.network.iter().map(|p| place(p)).collect();
        can.push(format!(
            "Connect to {}, and nowhere else{chosen}",
            and_list(&places)
        ));
        // Only Claude Code's own command sandbox, switched on by the wall, takes the network from its commands.
        if claude {
            cannot.push("Reach the network from a command they run".into());
        } else {
            can.push("Reach the same places from a command they run".into());
        }
    }
    // The other accounts a task can run, each said as what it is: a sign-in, a model server of the person's
    // own, or an API key. One sentence for each way, naming the accounts of that way.
    for way in [Way::SignIn, Way::NoSignIn, Way::OwnServer, Way::ApiKey] {
        let mut names: Vec<String> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for line in f.choices.iter().filter(|line| Way::of(line) == way) {
            let id = choice_id(line);
            // Each account once, by its id; what new work runs as is said above, once (the same account, not one
            // with the same label).
            if !seen.contains(&id) && new_work.as_ref().is_none_or(|(_, l)| choice_id(l) != id) {
                seen.push(id);
                names.push(choice_name(line, &f.names));
            }
        }
        if names.is_empty() {
            continue;
        }
        let who = or_list(&names);
        can.push(match way {
            Way::SignIn => format!(
                "Run {who} instead, in a task you choose it for: with your sign-in, reaching that program's own \
                 places, as the details list them"
            ),
            Way::NoSignIn => format!(
                "Run {who} instead, in a task you choose it for: no sign-in file was found for it, so none is \
                 shown to it; it reaches that program's own places, as the details list them"
            ),
            Way::OwnServer => format!(
                "Run {who} instead, in a task you choose it for, on a model server of your own: with no sign-in \
                 and no key, connecting only to that server, as the details name it. What they read and write \
                 goes to that server, and nothing is billed to a plan of yours"
            ),
            Way::ApiKey => format!(
                "Run {who} instead, in a task you choose it for, with an API key you stored: their work is \
                 billed to that key's account. They never hold the key, and connect only to the key's place, as \
                 the details name it"
            ),
        });
    }
    if !f.tools.is_empty() || !f.extra_ro.is_empty() {
        can.push("Read the tool and other folders you added, without changing them".into());
    }
    let tool_ids: Vec<String> = f
        .mcp
        .iter()
        .map(|line| {
            line.split_once(": ")
                .map_or(line.as_str(), |(id, _)| id)
                .to_string()
        })
        .collect();
    if !tool_ids.is_empty() {
        can.push(format!(
            "Use the tools (MCP servers) you set up, {}, in a task of a named agent whose file lists them. Each call \
             of a tool comes to your rules for other tools first",
            and_list(&tool_ids)
        ));
    }
    cannot.push("Change your project's own files: that happens only when you finish a task".into());
    cannot.push("Push or send your work anywhere".into());
    cannot.push("Change your rules, or answer a question for you".into());

    let (rules, rules_note) = rules_rows(&f.rules);

    let projects = if f.projects.is_empty() {
        Value::Null
    } else {
        let names: Vec<String> = f
            .projects
            .iter()
            .map(|line| folder_name(line.split_once(": ").map_or(line.as_str(), |(dir, _)| dir)))
            .collect();
        json!(format!(
            "{} {} settings of {} own, in place of the ones above. The details list them.",
            and_list(&names),
            if names.len() == 1 { "has" } else { "have" },
            if names.len() == 1 { "its" } else { "their" },
        ))
    };

    let mut good = vec![
        "The sandbox shares this machine's kernel. It is a strong fence, not a virtual machine."
            .to_string(),
    ];
    good.push(match &f.sign_in {
        Some(_) if !claude => format!(
            "The agent program reads your {} sign-in file when it starts. Workroom takes the file out of the \
             sandbox before the agent gets your prompt, so its tools and commands should not find it, but nobody \
             has yet tested that with the real program. Where your sign-in and Workroom's data folder are on two \
             different disks, the file stays for the whole turn, and the Sandbox tab says so.",
            f.kind.name()
        ),
        // The settings say none: that is what the person asked for, not a sign-in that is missing.
        None if f.sign_in_none => {
            let name = if claude { "Claude" } else { f.kind.name() };
            format!(
                "No {name} sign-in file is shown to agents, because your settings say none \
                 (agent.login_file): none is meant to be shown, and nothing is missing."
            )
        }
        None if !claude => "No sign-in file of the agent program was found, so none is shown to agents.".to_string(),
        Some(_) => "Agents can read your Claude sign-in file, which the agent program needs. Their tools are kept \
                    away from it, but nobody has yet tested that by trying to get past it."
            .to_string(),
        None => "No Claude sign-in file is shown to agents: none was found, or your settings say none."
            .to_string(),
    });
    if f.mcp.iter().any(|line| line.contains(": the program ")) {
        good.push(
            "A tool that is a program runs inside the agent's sandbox. It sees what the agent program sees there, \
             the sign-in file included while that is shown, and does what the agent asks of it. Add only a \
             program you would run yourself."
                .to_string(),
        );
    }
    if f.mcp
        .iter()
        .any(|line| line.contains(": the remote server "))
    {
        good.push(
            "A remote tool is sent whatever the agent passes to it, and its address joins the network list of a \
             task that uses it: the agent's commands and other tools can reach that address too. Workroom adds no \
             key or header for it."
                .to_string(),
        );
    }
    good.push(
        "What an agent reads and writes goes to its model's provider, as in any session of the agent program. \
         Workroom itself sends nothing: no account, no telemetry."
            .to_string(),
    );
    good.push(
        "Any program running as you on this machine can use the Workroom page. Other devices need the page \
         password."
            .to_string(),
    );

    // Each line of the details: what it is, its values, and whether they are written as code (paths, places).
    let row = |label: &str, items: Vec<String>, code: bool| json!({"label": label, "items": items, "code": code});
    let mut details = vec![
        {
            let signed = if f.sign_in.is_some() {
                "signed in as you"
            } else {
                "with no sign-in shown to it"
            };
            let label = if claude {
                format!("Agent program, unmodified, {signed}")
            } else {
                format!(
                    "Agent program ({}, over the Agent Client Protocol), unmodified, {signed}",
                    f.kind.name()
                )
            };
            let program = match &f.args {
                Some(words) => format!(
                    "{} {} (words of your own, agent.args)",
                    f.program,
                    words.join(" ")
                ),
                None => f.program.clone(),
            };
            row(&label, vec![program], true)
        },
        match &f.sign_in {
            Some(file) => row(
                "Sign-in file shown to agents, read-only",
                vec![file.clone()],
                true,
            ),
            None if f.sign_in_none => row(
                "Sign-in file shown to agents",
                vec!["none: your settings say none (agent.login_file)".into()],
                false,
            ),
            None => row(
                "Sign-in file shown to agents",
                vec!["none found".into()],
                false,
            ),
        },
        if f.network.is_empty() {
            row("Network", vec!["none".into()], false)
        } else {
            row("Network", f.network.clone(), true)
        },
        row("Data folder", vec![f.data.clone()], true),
        row(
            "In each project you add",
            vec![
                "A branch and a worktree for each task. Finishing a task merges its branch.".into(),
            ],
            false,
        ),
        if claude {
            row("Also shown to agents, read-only", vec!["/usr".into()], true)
        } else {
            // The system's trusted certificates too, where they are: without them the agent can't renew its sign-in.
            let mut seen = vec!["/usr".to_string()];
            seen.extend(agent::entry::SYSTEM_CERTS.iter().map(|p| p.to_string()));
            row(
                "Also shown to agents, read-only (the certificates where there are some)",
                seen,
                true,
            )
        },
    ];
    if !f.tools.is_empty() {
        details.push(row("Tool folders, read-only", f.tools.clone(), true));
    }
    if !f.extra_ro.is_empty() {
        details.push(row("Other folders, read-only", f.extra_ro.clone(), true));
    }
    for line in &f.choices {
        let (who, rest) = line.split_once(": ").unwrap_or((line.as_str(), ""));
        let label = if f.new_work.as_deref() == Some(line.as_str()) {
            format!("New work runs as: {who}")
        } else {
            format!("Also offered for a task: {who}")
        };
        details.push(row(
            &label,
            rest.split("; ").map(str::to_string).collect(),
            true,
        ));
    }
    for line in &f.mcp {
        let (id, rest) = line.split_once(": ").unwrap_or((line.as_str(), ""));
        details.push(row(
            &format!("Tool (MCP server) {id}, for a named agent that lists it"),
            rest.split("; ").map(str::to_string).collect(),
            true,
        ));
    }
    for line in &f.projects {
        let (dir, rest) = line.split_once(": ").unwrap_or((line.as_str(), ""));
        let mut items = vec![dir.to_string()];
        items.extend(rest.split("; ").map(str::to_string));
        details.push(row(&format!("Project {}", folder_name(dir)), items, true));
    }

    if !f.intake.is_empty() {
        details.push(row("Starts by itself", f.intake.clone(), true));
    }

    json!({
        "intro": INTRO,
        // What the page draws above the text: where new work's agents connect, and where the other accounts' do.
        "picture": picture(f, new_work.as_ref()),
        "can": can,
        "cannot": cannot,
        "rules": rules,
        "rules_note": rules_note,
        "projects": projects,
        "good_to_know": good,
        "details": details,
    })
}

/// The hash of the text as shown: its version and all of it, the details too. The picture is drawn from what the
/// details already say (each account and the places it reaches), so it is left out: drawing it differently asks
/// nobody again.
pub fn hash(f: &Facts) -> String {
    let mut shown = text(f);
    if let Some(t) = shown.as_object_mut() {
        t.remove("picture");
    }
    let text = json!({"version": VERSION, "text": shown}).to_string();
    ledger::hex::sha256_hex(text)
}

/// The text for a terminal: all of it, the details too.
pub fn render(f: &Facts) -> String {
    let t = text(f);
    let strs = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = format!("Before you start (version {VERSION})\n\n");
    out.push_str(&wrap(INTRO, 100));
    let block = |out: &mut String, title: &str, lines: &[String], mark: &str| {
        out.push_str(&format!("\n{title}\n"));
        for l in lines {
            out.push_str(&wrap_marked(mark, l, 100));
        }
    };
    block(&mut out, "Agents can", &strs(&t["can"]), "+");
    block(&mut out, "Agents can't", &strs(&t["cannot"]), "-");
    let rules: Vec<String> = t["rules"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    format!(
                        "{}: {}",
                        r["label"].as_str().unwrap_or(""),
                        r["value"].as_str().unwrap_or("")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    block(&mut out, "Your rules", &rules, "*");
    for note in strs(&t["rules_note"]) {
        out.push_str(&wrap(&note, 100));
    }
    if let Some(p) = t["projects"].as_str() {
        block(
            &mut out,
            "Projects with their own settings",
            &[p.to_string()],
            "*",
        );
    }
    block(&mut out, "Good to know", &strs(&t["good_to_know"]), "*");
    out.push_str("\nDetails\n");
    for d in t["details"].as_array().into_iter().flatten() {
        out.push_str(&wrap(
            &format!(
                "{}: {}.",
                d["label"].as_str().unwrap_or(""),
                strs(&d["items"]).join("; ")
            ),
            100,
        ));
    }
    out
}

/// One line of a list, its mark in front and the lines after it under the text.
fn wrap_marked(mark: &str, text: &str, width: usize) -> String {
    let wrapped = wrap(text, width.saturating_sub(2));
    let mut out = String::new();
    for (i, line) in wrapped.lines().enumerate() {
        let line = line.trim_start();
        out.push_str(&if i == 0 {
            format!("  {mark} {line}\n")
        } else {
            format!("    {line}\n")
        });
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
        Err(why) => {
            eprintln!("workroom consent: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hash of `facts()`'s text. A change to it asks everyone again, so it changes only with VERSION.
    const TEXT_OF_THIS_VERSION: &str =
        "5aa41e5fdfdfa3df655963b1ea3e80bb66c90d0b5e4d3442ed7b30be3bd74fee";

    fn facts() -> Facts {
        Facts {
            kind: AgentKind::Claude,
            program: "/usr/local/bin/claude".into(),
            args: None,
            network: vec!["api.anthropic.com:443".into()],
            data: "/srv/workroom".into(),
            tools: vec![],
            extra_ro: vec![],
            sign_in: Some("/srv/me/.claude/.credentials.json".into()),
            sign_in_none: false,
            rules: rules_facts(&Rules::default()),
            projects: vec![],
            choices: vec![],
            new_work: None,
            mcp: vec![],
            each_project: BTreeMap::new(),
            intake: vec![],
            names: BTreeMap::new(),
        }
    }

    fn scratch(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("workroom-consent", name)
    }

    #[test]
    fn the_text_names_what_is_true_here() {
        let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
        let text = one_line(&facts());
        assert!(text.contains("/usr/local/bin/claude"), "{text}");
        assert!(
            text.contains("Connect to api.anthropic.com, and nowhere else"),
            "{text}"
        );
        assert!(
            text.contains("Network: api.anthropic.com:443."),
            "the port is in the details: {text}"
        );
        assert!(text.contains("nobody has yet tested that"), "{text}");
        assert!(text.contains("/srv/me/.claude/.credentials.json"), "{text}");
        assert!(text.contains("not a virtual machine"), "{text}");
        assert!(
            !text.contains("no password yet"),
            "the page has a password now: {text}"
        );
        let mut f = facts();
        f.network.clear();
        assert!(one_line(&f).contains("no network at all"));
        f.tools.push("/opt/node".into());
        assert!(render(&f).contains("/opt/node"));
        // The page reads the same text: a summary, and the details it rests on.
        let t = super::text(&facts());
        for key in [
            "intro",
            "can",
            "cannot",
            "rules",
            "rules_note",
            "good_to_know",
            "details",
        ] {
            assert!(!t[key].is_null(), "{key} is in the text");
        }
        assert!(
            t["projects"].is_null(),
            "no project has settings of its own"
        );
        let summary = [&t["can"], &t["cannot"], &t["good_to_know"]]
            .map(|v| v.to_string())
            .join(" ");
        assert!(
            !summary.contains("/srv/"),
            "paths stay in the details: {summary}"
        );
    }

    /// No sign-in file is shown: either the settings say none, which is what a person asked for, or none was found,
    /// which reads as something being wrong. The text says the two apart.
    #[test]
    fn no_sign_in_says_which_of_the_two_it_is() {
        let said = |sign_in_none: bool| {
            let mut f = facts();
            f.sign_in = None;
            f.sign_in_none = sign_in_none;
            let t = text(&f);
            let row = t["details"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["label"] == "Sign-in file shown to agents")
                .unwrap_or_else(|| panic!("no sign-in row in {}", t["details"]));
            (
                row["items"][0].as_str().unwrap().to_string(),
                t["good_to_know"].to_string(),
            )
        };
        let (row, good) = said(true);
        assert_eq!(row, "none: your settings say none (agent.login_file)");
        assert!(
            good.contains("because your settings say none (agent.login_file)"),
            "{good}"
        );
        let (row, good) = said(false);
        assert_eq!(row, "none found");
        assert!(
            good.contains("none was found, or your settings say none"),
            "{good}"
        );
        // A file that is there names it, whichever the settings say.
        let mut f = facts();
        f.sign_in_none = true;
        let t = text(&f);
        assert!(t["details"]
            .to_string()
            .contains("/srv/me/.claude/.credentials.json"));
    }

    #[test]
    fn another_agent_is_named_with_its_account_and_what_its_commands_can_reach() {
        let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
        let mut f = facts();
        f.kind = AgentKind::Copilot;
        f.program = "/usr/local/bin/copilot".into();
        f.sign_in = Some("/srv/me/.copilot/config.json".into());
        let text = one_line(&f);
        assert!(
            text.contains("Run GitHub Copilot CLI with your sign-in"),
            "{text}"
        );
        assert!(text.contains("your GitHub Copilot plan"), "{text}");
        assert!(
            text.contains("Reach the same places from a command they run"),
            "{text}"
        );
        assert!(!text.contains("Reach the network from a command"), "{text}");
        assert!(
            text.contains("takes the file out of the sandbox before the agent gets your prompt"),
            "{text}"
        );
        assert!(text.contains("over the Agent Client Protocol"), "{text}");
        assert!(text.contains("/etc/ssl/certs"), "{text}");
        assert!(!text.contains("Claude"), "{text}");
        assert_ne!(hash(&f), hash(&facts()), "another agent is another text");
    }

    #[test]
    fn the_program_is_named_as_found_and_the_sign_in_only_when_it_is_there() {
        let dir = scratch("facts");
        let login = dir.join("credentials.json");
        let mut agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/opt/claude/versions/2.1.300".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: Some(login.clone()),
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: agent::rules::Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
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
        for rule in [
            "Change files: Asks you first",
            "Run commands: Asks you first",
            "Use other tools, such as fetching a web page: Asks you first",
            "Run commands that only read files, such as ls, cat or grep: Goes ahead",
            "Finish a task: Only when you press Finish",
        ] {
            assert!(text.contains(rule), "{rule}: {text}");
        }
        assert_eq!(text.matches("Goes ahead").count(), 1, "{text}");
        let mut asks = facts();
        asks.rules = rules_facts(&Rules {
            read_commands: false,
            ..Rules::default()
        });
        assert!(
            one_line(&asks).contains("such as ls, cat or grep: Asks you first"),
            "{}",
            one_line(&asks)
        );
        assert_ne!(hash(&asks), hash(&facts()));
        assert!(
            text.contains("you can let it change files without asking"),
            "{text}"
        );
        let mut f = facts();
        f.rules = rules_facts(&Rules {
            edits: agent::rules::Answer::Allow,
            commands: agent::rules::Answer::Deny,
            ..Rules::default()
        });
        let text = one_line(&f);
        assert!(text.contains("Change files: Goes ahead"), "{text}");
        assert!(text.contains("Run commands: Refused"), "{text}");
        assert!(
            !text.contains("only read files"),
            "refused commands are refused, reading or not: {text}"
        );
        assert!(
            text.contains("Finish a task: Only when you press Finish"),
            "{text}"
        );
        assert!(
            !text.contains("you can let it change files without asking"),
            "{text}"
        );
        let rows = &super::text(&f)["rules"];
        assert_eq!(rows[0]["tone"], "ok");
        assert_eq!(rows[1]["tone"], "no");
        assert_ne!(hash(&f), hash(&facts()));
    }

    #[test]
    fn a_project_with_settings_of_its_own_is_named_with_them_and_none_reads_as_before() {
        // A text with no such project does not mention them, and its hash moves only with VERSION.
        assert_eq!(hash(&facts()), TEXT_OF_THIS_VERSION);
        assert!(!render(&facts()).contains("own settings"));
        let mut game = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![
                ("api.anthropic.com".into(), 443),
                ("apis.roblox.com".into(), 443),
            ],
            extra_ro: vec![],
            tools: vec!["/opt/rokit".into()],
            user_home: None,
            rules: Rules {
                commands: agent::rules::Answer::Allow,
                ..Rules::default()
            },
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let own = || {
            BTreeMap::from([(
                "/srv/game".to_string(),
                ["agent.egress", "agent.tools", "rules.commands"]
                    .iter()
                    .map(|k| (*k, String::new()))
                    .collect::<Vec<_>>(),
            )])
        };
        let agents = BTreeMap::from([("/srv/game".to_string(), game.clone())]);
        let f = facts().with_projects(&agents, &own());
        let text = render(&f).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            text.contains("Projects with their own settings * game has settings of its own, in place of the ones above.")
                && text.contains(
                    "Project game: /srv/game; connects only to api.anthropic.com:443, apis.roblox.com:443; tool folders, \
                     read-only: /opt/rokit; running commands: allow."
                ),
            "{text}"
        );
        assert!(
            !text.contains("changing files: ask"),
            "only what the project sets is named: {text}"
        );
        assert_ne!(hash(&f), hash(&facts()));
        game.egress.pop();
        let narrower =
            facts().with_projects(&BTreeMap::from([("/srv/game".to_string(), game)]), &own());
        assert_ne!(
            hash(&narrower),
            hash(&f),
            "a change of a project's settings asks again"
        );
        let last = Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(&facts()),
            version: VERSION,
            facts: {
                // As an acceptance from before projects had settings wrote its facts.
                let mut v = facts().to_json();
                v.as_object_mut().unwrap().remove("projects");
                v
            },
        };
        let s = status_of(Some(&last), &f);
        assert_eq!(s["accepted"], false);
        assert_eq!(s["changed"], json!(["the settings of a project"]));
        assert_eq!(status_of(Some(&last), &facts())["accepted"], true);
    }

    #[test]
    fn words_given_to_start_an_acp_agent_are_accepted_with_it() {
        let agent = |args: &[&str]| AgentEntry {
            id: "antigravity".into(),
            kind: AgentKind::Antigravity,
            args: args.iter().map(|a| a.to_string()).collect(),
            program: "/usr/local/bin/agy".into(),
            program_named: "/usr/local/bin/agy".into(),
            login_file: None,
            egress: vec![("aicode.googleapis.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let usual: Vec<&str> = AgentKind::Antigravity.acp_args().to_vec();
        let mut changed = usual.clone();
        changed.retain(|w| *w != "--sandbox");
        changed.push("--yolo");
        let data = Path::new("/srv/workroom");
        let (plain, given) = (
            Facts::of(&agent(&usual), data),
            Facts::of(&agent(&changed), data),
        );
        // Words of the person's own (`agent.args`) can take away the program's own sandbox or its questions: they are
        // part of what is accepted, and said.
        assert!(
            !covers(&plain.to_json(), &given),
            "words given since ask again"
        );
        assert_ne!(hash(&plain), hash(&given));
        let text = render(&given)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("--yolo"), "{text}");
        let mut other = changed.clone();
        other.push("--more");
        assert!(
            !covers(&given.to_json(), &Facts::of(&agent(&other), data)),
            "other words ask again"
        );
        assert!(covers(&given.to_json(), &given));
        // Going back to Workroom's own words asks nothing, and an acceptance from before the words were kept holds
        // for them, not for words of the person's.
        assert!(covers(&given.to_json(), &plain));
        let mut older = plain.to_json();
        older.as_object_mut().unwrap().remove("args");
        assert!(covers(&older, &plain) && !covers(&older, &given));
        // A task's other agent too.
        let choices = |args: &[&str]| {
            BTreeMap::from([(("".to_string(), "antigravity".to_string()), agent(args))])
        };
        let (a, b) = (
            facts().with_choices(&choices(&usual)),
            facts().with_choices(&choices(&changed)),
        );
        assert!(!covers(&a.to_json(), &b));
    }

    #[test]
    fn another_agent_offered_for_a_task_is_named_with_its_reach_and_asks_again() {
        let copilot = AgentEntry {
            id: "copilot".into(),
            kind: AgentKind::Copilot,
            args: AgentKind::Copilot
                .acp_args()
                .iter()
                .map(|s| s.to_string())
                .collect(),
            program: "/usr/local/bin/copilot".into(),
            program_named: "/usr/local/bin/copilot".into(),
            login_file: None,
            egress: vec![("api.githubcopilot.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let choices = BTreeMap::from([
            (("".to_string(), "copilot".to_string()), copilot.clone()),
            (
                ("/srv/game".to_string(), "copilot".to_string()),
                copilot.clone(),
            ),
        ]);
        let f = facts().with_choices(&choices);
        // A second login of the same program is a line of its own, named by its account, so offering it asks again.
        let mut with_account = choices.clone();
        with_account.insert(
            ("".to_string(), "team".to_string()),
            AgentEntry {
                id: "team".into(),
                ..copilot
            },
        );
        let g = facts().with_choices(&with_account);
        assert!(
            g.choices
                .iter()
                .any(|l| l.starts_with("GitHub Copilot CLI, account team: ")),
            "{:?}",
            g.choices
        );
        assert!(covers(&f.to_json(), &f) && !covers(&f.to_json(), &g));
        let text = render(&f).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            text.contains("Run GitHub Copilot CLI instead, in a task you choose it for")
                && text.contains(
                    "Also offered for a task: GitHub Copilot CLI: /usr/local/bin/copilot; no sign-in file; connects \
                     only to api.githubcopilot.com:443"
                )
                && text.contains("Also offered for a task: GitHub Copilot CLI in /srv/game:"),
            "{text}"
        );
        assert_ne!(
            hash(&f),
            hash(&facts()),
            "a task that can run another program, with its own places, asks again"
        );
        let last = Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(&facts()),
            version: VERSION,
            facts: {
                // As an acceptance from before tasks could choose their agent wrote its facts.
                let mut v = facts().to_json();
                v.as_object_mut().unwrap().remove("choices");
                v
            },
        };
        let s = status_of(Some(&last), &f);
        assert_eq!(s["accepted"], false);
        assert_eq!(s["changed"], json!(["the other agents a task can run"]));
        assert_eq!(
            status_of(Some(&last), &facts())["accepted"],
            true,
            "with none offered, an earlier acceptance still holds"
        );
        // Settings are read again while Workroom runs: a change that only takes away needs no new acceptance, one that
        // adds an agent a task may choose does.
        assert!(
            !covers(&facts().to_json(), &f),
            "a new agent a task may choose asks again"
        );
        assert!(
            covers(&f.to_json(), &facts()),
            "taking one away needs nothing"
        );
        assert!(covers(&f.to_json(), &f));
    }

    /// The setup of a real run: the default account has no sign-in and no network, and the one account a task
    /// runs as is a model server of the person's own. The text follows the accounts that are there.
    #[test]
    fn a_hermes_install_shown_from_other_folders_asks_again() {
        let install = |env: &str| agent::hermes::Install {
            root: "/srv/me/.hermes/hermes-agent".into(),
            python: format!("{env}/bin/python").into(),
            folders: vec![
                "/srv/me/.hermes/hermes-agent".into(),
                env.into(),
                "/srv/me/.hermes/tools/python-3.14".into(),
            ],
            home: "/srv/me".into(),
            private: vec![],
        };
        let hermes = |env: &str| AgentEntry {
            id: "local".into(),
            kind: AgentKind::Hermes,
            args: vec![],
            program: "/srv/me/.local/bin/hermes".into(),
            program_named: "/srv/me/.local/bin/hermes".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: Some(install(env)),
        };
        let with = |env: &str| {
            facts().with_choices(&BTreeMap::from([(
                (String::new(), "local".to_string()),
                hermes(env),
            )]))
        };
        let before = with("/srv/me/.hermes/installs/k/environments/e1/venv");
        let last = Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(&before),
            version: VERSION,
            facts: before.to_json(),
        };
        assert!(before.choices[0].contains("its install shown read-only: /srv/me/.hermes/hermes-agent, /srv/me/.hermes/installs/k/environments/e1/venv"));
        assert!(accepts(
            Some(&last),
            &with("/srv/me/.hermes/installs/k/environments/e1/venv")
        ));
        // After `hermes update` made another environment: another folder is shown, and it is asked again.
        assert!(!accepts(
            Some(&last),
            &with("/srv/me/.hermes/installs/k/environments/e2/venv")
        ));
    }

    #[test]
    fn the_text_follows_the_accounts_offered_and_names_no_sign_in_that_is_not_there() {
        let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
        let entry = |id: &str,
                     login: Option<PathBuf>,
                     server: Option<agent::server::ModelServer>| AgentEntry {
            id: id.into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: login,
            egress: vec![("api.anthropic.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server,
            mcp: vec![],
            hermes: None,
        };
        let server = |key: Option<&str>| agent::server::ModelServer {
            scheme: if key.is_some() {
                agent::server::Scheme::Https
            } else {
                agent::server::Scheme::Http
            },
            host: if key.is_some() {
                "gateway.example".into()
            } else {
                "127.0.0.1".into()
            },
            port: if key.is_some() { 443 } else { 8080 },
            model: "qwen".into(),
            key: key.map(|h| agent::server::KeyHeader {
                api: None,
                header: h.into(),
            }),
            context_tokens: None,
        };
        let local = entry("local", None, Some(server(None)));
        let mut f = facts();
        f.sign_in = None;
        f.network.clear();
        let none = one_line(&f);
        assert!(
            none.contains("Use the network: they have no network at all, so they can't reach their model either")
                && none.contains("Use a sign-in of yours on Claude Code's default account: none is shown to them")
                && none.contains("with no sign-in shown to it"),
            "with no other account the text says there is no way to a model: {none}"
        );
        let f = f.with_choices(&BTreeMap::from([(
            ("".to_string(), "local".to_string()),
            local.clone(),
        )]));
        let text = one_line(&f);
        for wrong in [
            "Use your Claude sign-in",
            "your Claude plan",
            "can't reach their model",
            "with your sign-in",
            "signed in as you",
        ] {
            assert!(!text.contains(wrong), "{wrong:?} is not true here: {text}");
        }
        assert!(
            text.contains("Run Claude Code, account local instead, in a task you choose it for, on a model server of your own: with no sign-in and no key")
                && text.contains("Use the network on Claude Code's default account: it has none.")
                && text.contains("connects only to your own model server http://127.0.0.1:8080 (model qwen)"),
            "{text}"
        );
        // Each way to a model is said as what it is: a sign-in, a key, a server of the person's own.
        let dir = scratch("ways");
        let login = dir.join("credentials.json");
        std::fs::write(&login, "{}").unwrap();
        let all = facts().with_choices(&BTreeMap::from([
            (("".to_string(), "local".to_string()), local),
            (
                ("".to_string(), "gate".to_string()),
                entry("gate", None, Some(server(Some("x-api-key")))),
            ),
            (
                ("".to_string(), "work".to_string()),
                entry("work", Some(login), None),
            ),
            (
                ("".to_string(), "lost".to_string()),
                entry("lost", Some(dir.join("gone.json")), None),
            ),
        ]));
        let text = one_line(&all);
        assert!(
            text.contains("Use your Claude sign-in: their work counts against your Claude plan or API account")
                && text.contains("Run Claude Code, account work instead, in a task you choose it for: with your sign-in")
                && text.contains("Run Claude Code, account lost instead, in a task you choose it for: no sign-in file was found for it")
                && text.contains("Run Claude Code, account local instead, in a task you choose it for, on a model server of your own")
                && text.contains("Run Claude Code, account gate instead, in a task you choose it for, with an API key you stored: their work is billed to that key's account"),
            "{text}"
        );
        // An account the person named is said by its name, with its program; the details keep its id, and the name
        // is no fact of what agents can do: an acceptance of the text without it still holds.
        let named = all.clone().with_names(&[agent::accounts::Account {
            id: "local".into(),
            kind: AgentKind::Claude,
            label: "Qwen 4 on this machine".into(),
            login_dir: None,
            program: None,
            server: None,
            acp: Default::default(),
        }]);
        let text = one_line(&named);
        assert!(
            text.contains("Run Qwen 4 on this machine (Claude Code) instead, in a task you choose it for, on a model server of your own")
                && !text.contains("Run Claude Code, account local instead")
                && text.contains("Claude Code, account local: "),
            "{text}"
        );
        let last = Last {
            action: "consent.accept".into(),
            version: VERSION,
            hash: hash(&all),
            facts: all.to_json(),
            ts: 1,
        };
        assert!(
            accepts(Some(&last), &named),
            "a new name for an account asks nothing again"
        );
        // Labels need not be unique: accounts of one label are each said, told apart by their ids, and one with the
        // label of the account new work runs as is still said, as what it is (a key's billing too).
        let work = |id: &str| agent::accounts::Account {
            id: id.into(),
            kind: AgentKind::Claude,
            label: "Work".into(),
            login_dir: None,
            program: None,
            server: None,
            acp: Default::default(),
        };
        let mut same =
            all.clone()
                .with_names(&[work("local"), work("gate"), work("work"), work("lost")]);
        same.new_work = same
            .choices
            .iter()
            .find(|l| l.contains("account local:"))
            .cloned();
        let text = one_line(&same);
        assert!(
            text.contains("Run Work (Claude Code, account local) for new work")
                && text.contains("Run Work (Claude Code, account gate) instead, in a task you choose it for, with an API key you stored: their work is billed to that key's account")
                && text.contains("Run Work (Claude Code, account work) instead, in a task you choose it for: with your sign-in")
                && text.contains("Run Work (Claude Code, account lost) instead, in a task you choose it for: no sign-in file was found for it"),
            "{text}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// New work that runs as a model server of the person's own (`agent.default`) is said as that, first, with the one
    /// place it reaches: not as an account "you choose for a task", and the program's own network list is said as
    /// that account's. It is what the text says, not what agents can reach, so picking it asks nothing again.
    #[test]
    fn new_work_on_another_account_is_said_first_with_its_place_and_asks_nothing_again() {
        let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
        let mut local = AgentEntry {
            id: "local".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        local = local.with_server(
            agent::server::ModelServer::parse("http://127.0.0.1:8010", "qwen").unwrap(),
        );
        assert_eq!(local.reaches(), ["127.0.0.1:8010"]);
        let offered = facts().with_choices(&BTreeMap::from([(
            ("".to_string(), "local".to_string()),
            local.clone(),
        )]));
        let mut runs_local = offered.clone();
        runs_local.new_work = Some(choice_line("", &local));
        let before = one_line(&offered);
        let text = one_line(&runs_local);
        assert!(
            before.contains("account local instead, in a task you choose it for")
                && !before.contains("for new work")
                && !before.contains("when a task runs as"),
            "{before}"
        );
        assert!(
            text.contains(
                "Run Claude Code, account local for new work, which is any task, quick chat or item that names no \
                 other agent: on a model server of your own, with no sign-in and no key, connecting to \
                 http://127.0.0.1:8010 and nowhere else"
            ) && text.contains(
                "Connect to api.anthropic.com, and nowhere else when a task runs as Claude Code's default account, \
                 which you choose for it"
            ) && text.contains(
                "Use your Claude sign-in when a task runs as Claude Code's default account, which you choose for it"
            ) && text.contains("New work runs as: Claude Code, account local:"),
            "{text}"
        );
        assert!(
            !text.contains("account local instead")
                && !text.contains("Also offered for a task: Claude Code, account local"),
            "what new work runs as is not said as a choice for a task: {text}"
        );
        // The first line after the copy is what new work runs as.
        let can = super::text(&runs_local)["can"].clone();
        assert!(
            can[1]
                .as_str()
                .unwrap()
                .starts_with("Run Claude Code, account local for new work"),
            "{can}"
        );
        // The picture draws the same: new work reaches the server alone, and the program's own account its list.
        let drawn = super::text(&runs_local)["picture"].clone();
        assert_eq!(
            drawn,
            json!({"new_work": {"name": "Claude Code, account local", "places": ["127.0.0.1:8010"]},
                "others": [{"name": "Claude Code", "places": ["api.anthropic.com:443"]}]}),
            "{drawn}"
        );
        assert_eq!(
            super::text(&offered)["picture"],
            json!({"new_work": {"name": "Claude Code", "places": ["api.anthropic.com:443"]},
                "others": [{"name": "Claude Code, account local", "places": ["127.0.0.1:8010"]}]})
        );
        // The text is another, and an acceptance of the one before covers it: no agent reaches more.
        assert_ne!(hash(&offered), hash(&runs_local));
        let accepted = Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(&offered),
            version: VERSION,
            facts: offered.to_json(),
        };
        assert!(accepts(Some(&accepted), &runs_local));
        assert_eq!(
            status_of(Some(&accepted), &runs_local)["covered"],
            json!(true)
        );
        // With no other account for new work, the text is the one of this version.
        assert_eq!(hash(&facts()), TEXT_OF_THIS_VERSION);
    }

    #[test]
    fn schedules_turned_on_are_named_as_what_changed() {
        let accepted = |f: &Facts, drop_intake: bool| Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(f),
            version: VERSION,
            facts: {
                let mut v = f.to_json();
                if drop_intake {
                    v.as_object_mut().unwrap().remove("intake");
                }
                v
            },
        };
        let on = facts().with_intake(true, false);
        for last in [accepted(&facts(), false), accepted(&facts(), true)] {
            let s = status_of(Some(&last), &on);
            assert_eq!(s["accepted"], false);
            assert_eq!(
                s["changed"],
                json!(["what starts work with nobody at the page (schedules, webhooks, messages between agents)"]),
                "schedules turned on are named, not \"the text itself\""
            );
        }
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
    fn what_starts_by_itself_is_named_and_turning_it_on_asks_again() {
        let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
        let off = facts();
        assert!(!one_line(&off).contains("Starts by itself"));
        assert_eq!(
            off.clone().with_intake(false, false),
            off,
            "off says nothing, and reads as before there was intake"
        );
        let schedules = facts().with_intake(true, false);
        let both = facts().with_intake(true, true);
        assert!(
            one_line(&schedules).contains("Starts by itself: Schedules are on (intake.schedules)")
        );
        assert!(!one_line(&schedules).contains("intake.hooks_start"));
        assert!(one_line(&both)
            .contains("Items made by webhooks run by themselves (intake.hooks_start)"));
        assert_ne!(hash(&schedules), hash(&off));
        assert_ne!(hash(&both), hash(&schedules));
        // An acceptance from before covers neither; one given with both on covers turning either off again.
        assert!(!covers(&off.to_json(), &schedules));
        assert!(!covers(&schedules.to_json(), &both));
        assert!(!covers(
            &schedules.to_json(),
            &facts().with_intake(false, true)
        ));
        assert!(covers(&both.to_json(), &schedules) && covers(&both.to_json(), &off));
        let mut older = off.to_json();
        older.as_object_mut().unwrap().remove("intake");
        assert!(
            covers(&older, &off) && !covers(&older, &schedules),
            "an acceptance from before there was intake"
        );
    }

    #[test]
    fn the_text_names_each_tool_and_a_new_or_changed_one_asks_again() {
        use agent::mcp::McpServer;
        let accepted = |f: &Facts| Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(f),
            version: VERSION,
            facts: f.to_json(),
        };
        let docs = |root: &str| {
            McpServer::parse(
                "docs",
                "/opt/mcp/docs-server",
                &["--root".to_string(), root.to_string()],
                &[("DOCS_LANG".to_string(), "en".to_string())],
                "",
            )
            .unwrap()
        };
        let search =
            McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp").unwrap();
        let none = facts();
        let one = facts().with_mcp(&[docs("/srv/docs")]);
        let two = facts().with_mcp(&[docs("/srv/docs"), search.clone()]);
        // The text: each tool by its id, what it runs or reaches, and what that means.
        let shown = text(&two).to_string();
        for part in [
            "Use the tools (MCP servers) you set up, docs and search",
            "Tool (MCP server) docs, for a named agent that lists it",
            "the program /opt/mcp/docs-server --root /srv/docs in the sandbox",
            "with DOCS_LANG=en",
            "the remote server https://mcp.example.com/mcp",
            "adds mcp.example.com:443 to the network of a task whose agent uses it",
            "A tool that is a program runs inside the agent's sandbox",
            "A remote tool is sent whatever the agent passes to it",
        ] {
            assert!(shown.contains(part), "{part}: {shown}");
        }
        let plain = text(&none).to_string();
        assert!(
            !plain.contains("MCP") && !plain.contains("remote tool"),
            "{plain}"
        );
        assert!(render(&two).contains("Tool (MCP server) search"));
        // With no tools the text is what it was before there were any: an acceptance from then still holds.
        let mut before = none.to_json();
        before.as_object_mut().unwrap().remove("mcp");
        let old = Last {
            facts: before,
            ..accepted(&none)
        };
        assert!(accepts(Some(&old), &none));
        // A first tool, a second one, and a changed one each ask again, and the change is named.
        assert!(
            !accepts(Some(&old), &one),
            "an acceptance from before tools covers none"
        );
        assert!(!accepts(Some(&accepted(&none)), &one));
        assert!(!accepts(Some(&accepted(&one)), &two));
        let moved = facts().with_mcp(&[docs("/srv/other")]);
        assert!(
            !accepts(Some(&accepted(&one)), &moved),
            "other words for the program"
        );
        for last in [old, accepted(&one)] {
            let s = status_of(Some(&last), &two);
            assert_eq!(s["accepted"], false);
            assert_eq!(
                s["changed"],
                json!(["the tools (MCP servers) an agent can be given"])
            );
        }
        // One taken away is covered, and asks nothing.
        assert!(accepts(Some(&accepted(&two)), &one));
        assert!(accepts(Some(&accepted(&two)), &none));
        let s = status_of(Some(&accepted(&two)), &one);
        assert_eq!(
            (&s["accepted"], &s["covered"]),
            (&json!(true), &json!(true))
        );
        // The tools are no part of what a project's own agent reaches: they are weighed on their own.
        assert!(two.reach().get("mcp").is_none());
    }

    #[test]
    fn an_acceptance_covers_a_change_that_only_takes_away() {
        let accepted = |f: &Facts| Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(f),
            version: VERSION,
            facts: f.to_json(),
        };
        let with_rules = |r: Rules| Facts {
            rules: rules_facts(&r),
            ..facts()
        };
        let open = with_rules(Rules {
            edits: agent::rules::Answer::Allow,
            ..Rules::default()
        });
        let last = accepted(&open);
        // Stricter rules, fewer places, no sign-in: covered, and nothing asks again.
        for narrower in [
            facts(),
            with_rules(Rules {
                edits: agent::rules::Answer::Deny,
                commands: agent::rules::Answer::Deny,
                read_commands: false,
                ..Rules::default()
            }),
            Facts {
                network: vec![],
                sign_in: None,
                ..open.clone()
            },
        ] {
            assert!(accepts(Some(&last), &narrower), "{:?}", narrower.to_json());
            let s = status_of(Some(&last), &narrower);
            assert_eq!(s["accepted"], true);
            assert_eq!(s["covered"], hash(&narrower) != hash(&open));
        }
        // Back to what was accepted: covered too.
        assert!(!accepts(Some(&accepted(&facts())), &open));
        assert!(accepts(Some(&last), &open));
        // Anything that lets an agent do more asks again.
        for wider in [
            with_rules(Rules {
                edits: agent::rules::Answer::Allow,
                commands: agent::rules::Answer::Allow,
                ..Rules::default()
            }),
            Facts {
                network: vec!["api.anthropic.com:443".into(), "example.com:443".into()],
                ..open.clone()
            },
            Facts {
                tools: vec!["/opt/node".into()],
                ..open.clone()
            },
            Facts {
                sign_in: Some("/srv/me/.ssh/id_ed25519".into()),
                ..open.clone()
            },
            Facts {
                program: "/usr/local/bin/other".into(),
                ..open.clone()
            },
            Facts {
                data: "/srv/elsewhere".into(),
                ..open.clone()
            },
        ] {
            assert!(!accepts(Some(&last), &wider), "{:?}", wider.to_json());
        }
        // Another version of the text is never covered, nor is a withdrawal.
        let old = Last {
            version: VERSION - 1,
            ..accepted(&open)
        };
        assert!(!accepts(Some(&old), &facts()));
        let gone = Last {
            action: "consent.withdraw".into(),
            ..accepted(&open)
        };
        assert!(!accepts(Some(&gone), &facts()));
    }

    #[test]
    fn a_project_may_take_away_but_not_add_without_asking() {
        // No sign-in file here, so a project's agent is shown none either.
        let base = || Facts {
            sign_in: None,
            ..facts()
        };
        let agent = |egress: Vec<(&str, u16)>, commands| AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: egress
                .into_iter()
                .map(|(h, p)| (h.to_string(), p))
                .collect(),
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules {
                commands,
                ..Rules::default()
            },
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let own = |keys: &[&'static str]| {
            BTreeMap::from([(
                "/srv/game".to_string(),
                keys.iter().map(|k| (*k, String::new())).collect::<Vec<_>>(),
            )])
        };
        let with = |a: AgentEntry, keys: &[&'static str]| {
            base().with_projects(&BTreeMap::from([("/srv/game".to_string(), a)]), &own(keys))
        };
        let accepted = |f: &Facts| Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash(f),
            version: VERSION,
            facts: f.to_json(),
        };
        let api = ("api.anthropic.com", 443);
        let roblox = ("apis.roblox.com", 443);
        let game = with(
            agent(vec![api, roblox], agent::rules::Answer::Allow),
            &["agent.egress", "rules.commands"],
        );
        let last = accepted(&game);
        // The project asks before commands now, and reaches one place fewer: covered.
        let narrower = with(
            agent(vec![api], agent::rules::Answer::Ask),
            &["agent.egress", "rules.commands"],
        );
        assert!(accepts(Some(&last), &narrower));
        // Its own settings taken out: it is as every project, which was accepted, and reaches less than it did.
        assert!(accepts(Some(&last), &base()));
        // A place added for it asks again.
        let wider = with(
            agent(
                vec![api, roblox, ("example.com", 443)],
                agent::rules::Answer::Allow,
            ),
            &["agent.egress", "rules.commands"],
        );
        assert!(!accepts(Some(&last), &wider));
        // A project that had none of its own and now refuses commands: covered. One that now allows them: not.
        let plain = accepted(&base());
        assert!(accepts(
            Some(&plain),
            &with(
                agent(vec![api], agent::rules::Answer::Deny),
                &["rules.commands"]
            )
        ));
        assert!(!accepts(
            Some(&plain),
            &with(
                agent(vec![api], agent::rules::Answer::Allow),
                &["rules.commands"]
            )
        ));
        // An acceptance from before each project's reach was kept covers no change of the projects.
        let mut older = base().to_json();
        older.as_object_mut().unwrap().remove("each_project");
        let older = Last {
            facts: older,
            ..accepted(&base())
        };
        assert!(accepts(Some(&older), &base()));
        assert!(!accepts(
            Some(&older),
            &with(
                agent(vec![api], agent::rules::Answer::Deny),
                &["rules.commands"]
            )
        ));
    }

    #[test]
    fn accepting_withdrawing_and_a_change_are_read_back_from_the_record() {
        let home = scratch("record");
        let f = facts();
        let file = crate::paths::record_file(&home);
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
        let anchors = store::Store::open_read_only(&crate::paths::db_file(&home))
            .unwrap()
            .anchors()
            .unwrap();
        let r = ledger::report::verify(&file, Some(&anchors)).unwrap();
        assert!(r.ok && r.entries == 2, "{:?}", r.problems);
        let _ = std::fs::remove_dir_all(home);
    }
}
