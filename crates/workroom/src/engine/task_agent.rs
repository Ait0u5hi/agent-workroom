//! Which agent a task runs as, as the settings say now, and what its rules and grants allow it.

use super::*;

impl Engine {
    /// Every agent as the settings file says now. The file is read again when it has changed since the last read,
    /// whoever changed it (this page, `workroom config`, a text editor), so a change needs no restart: a turn that
    /// starts after it runs with it. A file that cannot be used leaves the agents as they were, and says why
    /// (`agents_problem`).
    pub(crate) fn agents(&self) -> Arc<crate::settings::Agents> {
        let file: Vec<PathBuf> = crate::settings::file_path().into_iter().collect();
        let seen = Seen::of(&file);
        {
            let now = lock(&self.agents);
            if now.0 == seen {
                return now.1.clone();
            }
        }
        // Read before the agents are locked: the database has a lock of its own. When it cannot be read, the file is
        // not taken yet (the projects' rule could not be asked): the agents stay as they were, and it is read again
        // on the next call.
        let projects = match self.project_folders() {
            Ok(projects) => projects,
            Err(e) => {
                eprintln!(
                    "workroom: the settings file changed, but the projects could not be read to check it, so agents \
                     keep the settings from before for now: {}",
                    e.text
                );
                return lock(&self.agents).1.clone();
            }
        };
        let mut now = lock(&self.agents);
        if now.0 == seen {
            return now.1.clone();
        }
        let user_home = crate::paths::user_home();
        let read = crate::settings::Settings::load().and_then(|s| {
            crate::settings::check_all(&s, None)?;
            let agents = crate::settings::Agents::of(&s, user_home.as_deref(), &self.home)?;
            // The projects this Workroom knows, besides the file's own: no login folder is in one.
            crate::settings::logins_outside(&agents, &projects)?;
            Ok((agents, crate::settings::word_warnings(&s)))
        });
        now.0 = seen;
        let mut changed_tools = Vec::new();
        match read {
            Ok((agents, words)) => {
                // A tool changed or gone: what was answered "always allow" for it goes (`tools_changed_by_hand`).
                changed_tools = now
                    .1
                    .mcp
                    .iter()
                    .filter(|was| !agents.mcp.contains(was))
                    .map(|was| was.id.clone())
                    .collect();
                now.1 = Arc::new(agents);
                // A word that is none of its setting's is used as its narrowest, and said.
                now.2 = words;
            }
            Err(why) => {
                let said = format!("The settings file changed but cannot be used, so agents keep the settings from before: {why}");
                eprintln!("workroom: {said}");
                now.2 = Some(said);
            }
        }
        let agents = now.1.clone();
        // After the agents' lock: the database has a lock of its own.
        drop(now);
        self.tools_changed_by_hand(&changed_tools);
        agents
    }

    /// Whether `host:port` is this program's own page: its port, on a name or address of this machine that the page
    /// may listen on (loopback, `localhost`, every address, the host it was started with, any address of this
    /// machine when that is every address, or a name whose addresses are among these). A model server's address must never be this page, which answers an agent's requests and
    /// takes no password from this machine.
    pub(crate) fn is_this_page(&self, host: &str, port: u16) -> bool {
        let started = |key: &str| {
            self.cfg
                .settings_at_start
                .iter()
                .find(|r| r.key == key)
                .and_then(|r| r.value.clone())
                .filter(|v| !v.is_empty())
        };
        let page_port = crate::api::listening_port()
            .or_else(|| started("port").and_then(|p| p.parse::<u16>().ok()))
            .unwrap_or(crate::api::DEFAULT_PORT);
        port == page_port && names_the_page(host, port, started("host").as_deref())
    }

    /// Why the settings file as it is now is not what agents run with, when it is not: a whole sentence, which the
    /// page shows as it is.
    pub(crate) fn agents_problem(&self) -> Option<String> {
        self.agents();
        lock(&self.agents).2.clone()
    }

    /// The agent for work on the project in `dir`: with the project's own settings, when it has some, else with the
    /// settings of every project.
    pub(crate) fn agent_for(&self, dir: &str) -> AgentEntry {
        self.agents().for_dir(dir).clone()
    }

    /// The agents a person may choose for a task on the project in `dir`: the one the project runs first, then the
    /// others `agent.kinds` names, each built with the project's settings.
    pub(crate) fn agents_offered(&self, dir: &str) -> Vec<AgentEntry> {
        self.agents().offered(dir).into_iter().cloned().collect()
    }

    /// The agent of the kind named by its word, as offered for a task on the project in `dir`. The empty word is the
    /// project's own.
    pub(crate) fn agent_of_kind(&self, dir: &str, kind: &str) -> Option<AgentEntry> {
        self.agents().of_kind(dir, kind).cloned()
    }

    /// The agent of a task, as who it is and what its settings say: the kind chosen for the task, with its
    /// project's settings, without its tools. A task whose project cannot be read gets no agent: a project's rules
    /// may be narrower than the others', so none are guessed. Nor does a task whose kind is no longer offered: it
    /// does not run with another's sign-in and network list instead. Whatever builds a sandbox or a turn takes
    /// [`Engine::task_agent`], which adds the tools; a tool that is gone does not change who the agent is, the
    /// record's actor, or its rules.
    pub(crate) fn agent_of_task(&self, task_id: i64) -> R<AgentEntry> {
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let kind = task["kind"].as_str().unwrap_or("");
        let agent = self
            .agent_of_kind(project["path"].as_str().unwrap_or(""), kind)
            .ok_or_else(|| {
                no(
                    409,
                    format!(
                        "this task was made to run {kind}, which the settings no longer offer, and it is not run \
                         with another agent or login instead: add it to agent.kinds in Settings (an account must \
                         also be in the settings file, as [accounts.{kind}])"
                    ),
                )
            })?;
        Ok(agent)
    }

    /// The agent a task's sandbox and turns run: [`Engine::agent_of_task`] with the task's tools (MCP servers), as
    /// [`Engine::with_tools`] gives them. A tool that is gone, or a program that is not there, refuses it.
    pub(crate) fn task_agent(&self, task_id: i64) -> R<AgentEntry> {
        let agent = self.agent_of_task(task_id)?;
        let task = self.row("tasks", task_id)?;
        let tools: Vec<String> = task["agent_tools"]
            .as_str()
            .unwrap_or("")
            .split(',')
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect();
        self.with_tools(agent, &tools)
    }

    /// An agent as a task with these tools (MCP servers, by their ids) runs it: each tool as the settings file
    /// has it now, its program where the sandbox shows it, a remote one's place added to the network list of
    /// this agent alone (`AgentEntry::with_mcp`). A tool that is gone from the settings, or whose program is not
    /// there, refuses the agent: a task is not run with fewer tools than its agent names, as it is not run with
    /// another login. With no tools the agent is as the settings give it, with no MCP server at all.
    pub(crate) fn with_tools(&self, agent: AgentEntry, tools: &[String]) -> R<AgentEntry> {
        if tools.is_empty() {
            return Ok(agent);
        }
        let here = self.agents();
        let mut servers = Vec::new();
        for id in tools {
            let server = here.mcp.iter().find(|m| m.id == *id).ok_or_else(|| {
                no(
                    409,
                    format!(
                        "this task's agent uses the tool {id}, which the settings file no longer has ([mcp.{id}]), \
                         and it is not run with fewer tools instead: put the tool back, or start a new task as an \
                         agent that does not name it"
                    ),
                )
            })?;
            servers.push(server.clone());
        }
        // A remote tool's address that is this page: the page answers the agent's own requests, so it is never one.
        if let Some((host, port)) = servers
            .iter()
            .filter_map(|s| s.place())
            .find(|(host, port)| self.is_this_page(host, *port))
        {
            return Err(no(
                409,
                format!(
                    "a tool's url names Workroom's own page ({host}:{port}): an agent must not reach the page that \
                     answers its requests"
                ),
            ));
        }
        agent.with_mcp(&servers, &self.home).map_err(|why| {
            no(
                409,
                format!("{why}. The task is not run with fewer tools than its agent names"),
            )
        })
    }

    /// The record's actor for the agent that works on a task: `agent:ID`, and `agent:ORG/ID` for a task of an
    /// organization other than the built-in one.
    pub(crate) fn agent_actor(&self, task_id: i64) -> String {
        crate::orgs::agent_actor(&self.org_of_task(task_id), &self.agent_id(task_id))
    }

    /// The name of the agent that works on a task, as sessions, the record and commits name it.
    pub(crate) fn agent_id(&self, task_id: i64) -> String {
        self.agent_of_task(task_id)
            .map(|a| a.id.clone())
            .unwrap_or_else(|_| self.agents().every.id.clone())
    }

    /// An account or an agent program by the word a task or the record names it with, as a person reads it: the
    /// account's label, else the program's name. The word itself only when it is neither.
    pub(crate) fn account_name(&self, id: &str) -> String {
        let agents = self.agents();
        if let Some(a) = agents.account(id) {
            return a.name();
        }
        if agents.every.id == id {
            return agents.name_of(&agents.every);
        }
        match AgentKind::ALL.iter().find(|k| k.word() == id) {
            Some(k) => k.name().to_string(),
            None => id.to_string(),
        }
    }

    /// Who speaks in a task, as a person reads it: the named agent on it now, else what it runs as (its account's
    /// label or its program's name). Never a name of Workroom's choosing: a turn on a local model is not "Claude".
    pub(crate) fn speaker(&self, task_id: i64) -> String {
        let named = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| t["agent_name"].as_str().map(|n| n.trim().to_string()))
            .unwrap_or_default();
        if named.is_empty() {
            self.account_name(&self.agent_id(task_id))
        } else {
            named
        }
    }

    /// What a person allowed for every task of a project, in answer to a request.
    pub(crate) fn project_allowed(&self, project_id: i64) -> R<Value> {
        Ok(allowed_rows(self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM project_rules WHERE project_id = ?1 ORDER BY id",
                params![project_id],
            )
        })?))
    }

    /// The "always allow" answers that hold in a task: those given in it, and those given for its project.
    pub(crate) fn grants(&self, task_id: i64) -> Vec<rules::Grant> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT tool, prefix, 0 AS project FROM rules WHERE task_id = ?1 \
                 UNION ALL SELECT tool, prefix, 1 AS project FROM project_rules \
                 WHERE project_id = (SELECT project_id FROM tasks WHERE id = ?1)",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            Some(rules::Grant {
                tool: r["tool"].as_str()?.to_string(),
                prefix: r["prefix"].as_str().unwrap_or("").to_string(),
                project: r["project"] == 1,
            })
        })
        // Words that let any code through are no grant (`drop_open_grants`); they would cover nothing anyway.
        .filter(|g| g.prefix.is_empty() || !rules::runs_whatever(&g.prefix))
        .collect()
    }

    /// Take out the "always allow" answers an earlier version took whose words let any code through
    /// (`rules::runs_whatever`): `python3`, `bash -lc`, `sudo bash` and the like. They cover nothing now; at the start
    /// each is taken out, with an entry in the record (`permission.rule_dropped`), and one given in a task says so in
    /// it, so the person knows to allow the script or module the agent runs instead.
    pub(super) fn drop_open_grants(&self) {
        for (table, scope) in [("rules", "task"), ("project_rules", "project")] {
            let rows = self
                .db(|c| {
                    db::rows(
                        c,
                        &format!("SELECT * FROM {table} WHERE prefix != '' ORDER BY id"),
                        [],
                    )
                })
                .unwrap_or_default();
            for r in rows {
                let prefix = r["prefix"].as_str().unwrap_or("");
                if !rules::runs_whatever(prefix) {
                    continue;
                }
                let id = r["id"].as_i64().unwrap_or(0);
                if self
                    .db(|c| {
                        db::exec(
                            c,
                            &format!("DELETE FROM {table} WHERE id = ?1"),
                            params![id],
                        )
                    })
                    .is_err()
                {
                    continue;
                }
                let why = "its words let any code through: a program that runs the code it is handed, without the \
                           script or module it runs";
                let tool = r["tool"].as_str().unwrap_or("");
                let (owner, subject_of) = if scope == "task" {
                    let task = r["task_id"].as_i64().unwrap_or(0);
                    self.emit(
                        task,
                        0,
                        "note",
                        json!({"text": format!(
                            "The \"always allow\" for commands that start with \"{prefix}\" was taken out: those words let \
                             any code through. Allow the script or module the agent runs instead (\"python3 -m unittest\", \
                             \"bash scripts/check.sh\"), or answer each request."), "error": true}),
                    );
                    (json!({"task": task}), subject(task))
                } else {
                    let project = r["project_id"].as_i64().unwrap_or(0);
                    self.emit(0, 0, "state", json!({"project": project}));
                    (json!({"project": project}), format!("project/{project}"))
                };
                let mut detail =
                    json!({"tool": tool, "prefix": prefix, "scope": scope, "why": why});
                if let (Some(d), Some(o)) = (detail.as_object_mut(), owner.as_object()) {
                    d.extend(o.clone());
                }
                if let Err(e) = self.rec("workroom", "permission.rule_dropped", &subject_of, detail)
                {
                    eprintln!("workroom: NOT RECORDED (permission.rule_dropped): {e}");
                }
            }
        }
    }

    /// What a task allows now: its grants and those of its project, and its agent's rules (the defaults when the
    /// settings cannot be read, as then the task's requests are refused anyway).
    pub(super) fn allowed_now(&self, task_id: i64) -> (Vec<rules::Grant>, rules::Rules) {
        let rules = self
            .agent_of_task(task_id)
            .map(|a| a.rules)
            .unwrap_or_default();
        (self.grants(task_id), rules)
    }
}

/// What a task on the project in `dir` can run, for a form: what it runs when nobody chooses first (`default`,
/// `agent.default` where it is offered there, else the project's own), then the others. `word` is what a task names
/// (a kind's word or an account's id); `own` marks the project's own agent and `server` an account on a model server
/// of the person's own, which has no sign-in.
pub(crate) fn kinds_offered(agents: &crate::settings::Agents, dir: &str) -> Vec<Value> {
    let default = agents.default_word(dir);
    let mut all: Vec<Value> = agents
        .offered(dir)
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let first = if default.is_empty() { i == 0 } else { o.id == default };
            // How it reaches its model, for the words of a choice: a model server of the person's own (no sign-in),
            // an API key, or the program's own sign-in.
            let way = match o.server.as_ref() {
                Some(s) if s.key.is_some() => "key",
                Some(_) => "server",
                None => "signin",
            };
            // Where its tasks reach, and the one model of an account that fixes it (a model server, or a key with
            // a model named): a menu of other models would change nothing.
            json!({"word": o.id, "name": agents.name_of(o), "kind": o.kind.word(), "default": first, "own": i == 0,
                "server": o.server.is_some(), "way": way, "network": o.reaches(), "model": composer::fixed_model(o)})
        })
        .collect();
    all.sort_by_key(|k| k["default"] != json!(true));
    all
}

/// Whether `host`, on the page's port, is the page: `localhost` or a name under it, a loopback address or "every
/// address", the host the page was started with (`started`, read as the start reads it), or a name whose addresses,
/// looked up as the proxy looks them up, include one of these. A page started on every address (`0.0.0.0`, `[::]`)
/// is reached on each address of this machine's interfaces as well, its address on the network among them. A name is
/// looked up only here, when the port is the page's.
pub(super) fn names_the_page(host: &str, port: u16, started: Option<&str>) -> bool {
    use std::net::{IpAddr, ToSocketAddrs};
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let started_ip = started
        .and_then(|h| crate::settings::parse_host(h).ok())
        .map(|ip| ip.to_canonical());
    let every = started_ip.is_some_and(|ip| ip.is_unspecified());
    let page = |ip: IpAddr| {
        let ip = ip.to_canonical();
        ip.is_loopback()
            || ip.is_unspecified()
            || Some(ip) == started_ip
            || (every && proxy::is_this_machine(ip))
    };
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return page(ip);
    }
    if started.is_some_and(|h| h.eq_ignore_ascii_case(&host)) {
        return true;
    }
    (host.as_str(), port)
        .to_socket_addrs()
        .is_ok_and(|mut addrs| addrs.any(|a| page(a.ip())))
}
