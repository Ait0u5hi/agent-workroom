//! The text itself: the lines built from the facts, as the page shows it (`text`) and as a terminal does (`render`).

use super::*;

pub(super) fn rules_facts(r: &Rules) -> Vec<String> {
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
pub(super) fn project_line(dir: &str, keys: &[&str], agent: &AgentEntry) -> String {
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
pub(super) fn args_given(agent: &AgentEntry) -> Option<Vec<String>> {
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
pub(super) fn choice_line(dir: &str, agent: &AgentEntry) -> String {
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
pub(super) const FACT_NAMES: [(&str, &str); 12] = [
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
    can.push(
        "Read that project's git history, branches and tags, read-only: git status, diff and log work, and nothing \
         there can be changed"
            .to_string(),
    );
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
