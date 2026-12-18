//! What a person does with a project and a task: add, start, follow up, stop, update, merge, discard.

use super::*;

/// The folder a person named for a project, by its real path: as a folder is named when a project is added any other
/// way (`adding::real_folder`), so a path typed from the home folder (`~/code/app`) is taken here as it is there.
fn project_folder(body: &Value) -> R<PathBuf> {
    adding::real_folder(body["path"].as_str().unwrap_or(""))
}

/// What made a task, when a person did not make it by hand.
pub(super) struct Made<'a> {
    /// The item whose `create_items` made it; 0 for a schedule's or a hook's.
    pub parent: i64,
    /// The person or event that set the making off: `person`, `turn:N`, `schedule:...`, `hook:...`.
    pub principal: &'a str,
    /// `schedule:ORG/WORKFLOW/ID` or `hook:ID`, kept with the task; empty for an item another item made.
    pub source: &'a str,
    /// The act, for the record: `create_items`, `schedule`, `fire`, `hook`.
    pub by: &'a str,
    /// Why the task's first step does not run by itself, when it does not.
    pub hold: Option<String>,
}

impl Engine {
    /// What a folder would be like as a project, before it is one: the first-project checks. Reads, changes nothing.
    pub fn check_project(&self, body: &Value) -> R<Value> {
        let real = project_folder(body)?;
        let track = self.may_track(&real);
        let mut checks = crate::first_project::checks(&real, &track);
        // The usual tools of its kinds that this machine has and agents are not shown yet: a check has no network.
        let kinds = crate::first_project::kind_names(&real);
        if let (false, Some(home), Ok(settings)) = (
            kinds.is_empty(),
            crate::paths::user_home(),
            crate::settings::Settings::load(),
        ) {
            let agent = self.agent_for(&real.to_string_lossy());
            checks.extend(crate::doctor::sandbox_tools_checks(
                &settings,
                &agent,
                &home,
                &self.home,
                Some(&kinds),
            ));
        }
        if let Err(why) = self.login_in(&real) {
            checks.insert(
                0,
                crate::checks::check("login", crate::checks::Status::Fail, why, vec![]),
            );
        }
        let shown = real.to_string_lossy().into_owned();
        let already =
            self.db(|c| db::one(c, "SELECT id FROM projects WHERE path = ?1", params![shown]))?;
        let mut out = crate::checks::list_json(&checks);
        out["path"] = json!(shown);
        out["name"] = json!(real
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".into()));
        out["already"] = json!(already.is_some());
        // Adding it starts tracking it with git: the page says so on its button.
        out["track"] = json!(worktree::inspect(&real).is_err() && track.is_ok());
        Ok(out)
    }

    /// Add a folder as a project. A folder git does not track yet is refused, unless the request says
    /// `start_tracking`: then it is made a repository first (`git init` and a first commit of its files), and that is
    /// written to the record before the project is.
    pub fn add_project(&self, body: &Value) -> R<Value> {
        let real = project_folder(body)?;
        // Before git is started in it: a first commit would take an account's sign-in with the rest.
        self.login_in(&real)
            .map_err(|why| no(400, format!("this folder is not added as a project: {why}")))?;
        let repo = match worktree::inspect(&real) {
            Ok(r) => r,
            Err(e) if body["start_tracking"].as_bool() != Some(true) => {
                return Err(no(400, e));
            }
            Err(e) => {
                self.may_track(&real).map_err(|not| {
                    no(
                        400,
                        format!("{e}, and Workroom does not start tracking it: {not}"),
                    )
                })?;
                let r = worktree::start_tracking(&real, "Start tracking with Workroom")
                    .map_err(|e| no(500, e))?;
                self.rec(
                    "person",
                    "project.track",
                    "page",
                    json!({"path": real.to_string_lossy(), "branch": r.branch, "head": r.head}),
                )
                .map_err(|e| no(500, e))?;
                r
            }
        };
        let name = match body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(n) => n.to_string(),
            None => real
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "project".into()),
        };
        let shown = real.to_string_lossy().into_owned();
        let exists =
            self.db(|c| db::one(c, "SELECT id FROM projects WHERE path = ?1", params![shown]))?;
        if exists.is_some() {
            return Err(no(409, "that folder is already a project here"));
        }
        let id = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO projects (name, path, base_branch, created_ts) VALUES (?1, ?2, ?3, ?4)",
                params![name, shown, repo.branch, now()],
            )
        })?;
        self.rec(
            "person",
            "project.add",
            &format!("project/{id}"),
            json!({"name": name, "path": shown, "base_branch": repo.branch, "head": repo.head}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(0, 0, "state", json!({"project": id}));
        self.row("projects", id)
    }

    pub fn create_task(&self, body: &Value) -> R<Value> {
        self.create_task_by(body, "person", None)
    }

    /// A task made by a person, or (`made`) by a `create_items` action of another task's workflow, by a schedule
    /// or by a webhook. Either way it is checked as a person's is and enters the first step of its workflow,
    /// whose `enter` actions then run, unless it is held for the person (`Made::hold`).
    pub(super) fn create_task_by(&self, body: &Value, actor: &str, made: Option<Made>) -> R<Value> {
        let project_id = body["project_id"]
            .as_i64()
            .ok_or_else(|| no(400, "a task belongs to a project"))?;
        let project = self.row("projects", project_id).map_err(named_in_body)?;
        // A chat is made by create_chat, which names the chats' project itself; the page names a person's project.
        let chat = project["kind"] == chats::CHATS;
        if chat && body["chat"] != json!(true) {
            return Err(no(400, "start a quick chat without a project instead"));
        }
        // A task carried from a quick chat: the chat says where it went once the task is made.
        let from_chat = match body["from_chat"].as_i64() {
            Some(c) if chat || !self.is_chat(c) => {
                return Err(no(
                    400,
                    "a task is carried from a quick chat into a project",
                ))
            }
            other => other,
        };
        let title = body["title"].as_str().unwrap_or("").trim().to_string();
        let prompt = body["prompt"].as_str().unwrap_or("").trim().to_string();
        if title.is_empty() || prompt.is_empty() {
            return Err(no(400, "a task needs a title and what the agent should do"));
        }
        // Files and images the person attached to the prompt, checked as a message's are. They are kept with the
        // task and go with its prompt (`task_attached`). Work made by a schedule, a hook or another item has none.
        let attached = if made.is_none() {
            composer::attachments_of(body)?
        } else {
            composer::Extra::default()
        };
        // A task is made in its project's organization; a quick chat in the built-in one, unless it names another.
        // The organization must be usable as its files are now: a task is not made with half of what they say.
        let org_id = match body["org"].as_str().map(str::trim) {
            Some(named) if chat && !named.is_empty() => named.to_string(),
            _ => self.org_of_project(&project),
        };
        let org = super::orgs::usable(&org_id).map_err(|refusal| {
            no(
                400,
                if chat {
                    refusal.text
                } else {
                    format!(
                        "{}. This project is in that organization: mend its files, or put the project in another \
                         (workroom config project DIR set org ID)",
                        refusal.text
                    )
                },
            )
        })?;
        // The goal of the organization the task is put in, when it names one: active, as its file says it now. An
        // item another item made is in that item's goal, as it was given it, unless it names its own. A quick chat
        // is in none.
        let named_goal = body["goal"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let (goal_id, goal_name, goal_notes) = match named_goal {
            Some(_) if chat => return Err(no(400, "a quick chat belongs to no goal")),
            Some(id) => {
                let g = super::goals::goal_for_task(&org_id, id)?;
                (g.id, g.name, g.notes)
            }
            None => match made.as_ref().filter(|m| m.parent != 0) {
                Some(m) => self
                    .task(m.parent)
                    .ok()
                    .filter(|p| !p.goal.is_empty() && self.org_of_task(m.parent) == org_id)
                    .map(|p| (p.goal, p.goal_name, p.goal_notes))
                    .unwrap_or_default(),
                None => Default::default(),
            },
        };
        // A named agent gives the task its agent program, its instructions, and the model, thinking level and mode
        // the form leaves unchosen. It is one of the task's organization: another organization's is not found.
        let named = match body["agent"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(id) => Some(super::agents_page::named_agent(&org_id, id)?),
            None => None,
        };
        let pick = |key: &str, from_agent: Option<&str>| {
            let own = body[key].as_str().unwrap_or("").trim();
            if own.is_empty() {
                from_agent.unwrap_or("").to_string()
            } else {
                own.to_string()
            }
        };
        let model = pick("model", named.as_ref().map(|a| a.model.as_str()));
        let effort = pick("effort", named.as_ref().map(|a| a.effort.as_str()));
        if !composer::valid_choice(&model) || !composer::valid_choice(&effort) {
            return Err(no(
                400,
                "a model or thinking level is a name the agent offers: letters, digits, dots and dashes",
            ));
        }
        let mode = match pick("mode", named.as_ref().map(|a| a.mode.as_str())) {
            m if m.is_empty() => "ask".to_string(),
            m => m,
        };
        if !composer::MODES.contains(&mode.as_str()) {
            return Err(no(400, "mode is ask, accept-edits or plan"));
        }
        let dir = project["path"].as_str().unwrap_or("");
        // The agent is named by a kind's word, which is that kind's own default login, or by an account's id.
        let mut kind = body["kind"].as_str().unwrap_or("").trim().to_string();
        if let Some(a) = &named {
            // The account a named agent names must still be there, and be of its kind: its task is not made to run
            // with another login.
            a.check_here(&self.agents()).map_err(|why| {
                no(
                    400,
                    format!("the named agent {:?} cannot be used: {why}", a.name),
                )
            })?;
            if !kind.is_empty() && kind != a.kind && kind != a.runs_as() {
                return Err(no(
                    400,
                    format!(
                        "the named agent {:?} runs {}, not {kind:?}",
                        a.name,
                        a.runs_as()
                    ),
                ));
            }
            kind = a.runs_as().to_string();
        }
        // Nobody chose: the task runs as `agent.default` where the person set one (a model server of their own,
        // say), never a sign-in they did not pick. A webhook's, a schedule's and another item's new items too.
        // Where it is not offered now, the work is refused, and says why: it does not run as the project's own login.
        if kind.is_empty() {
            kind = self.agents().default_for(dir).map_err(|why| no(409, why))?;
        }
        let Some(agent) = self.agent_of_kind(dir, &kind) else {
            let offered: Vec<String> = self
                .agents_offered(dir)
                .iter()
                .map(|a| a.id.clone())
                .collect();
            return Err(no(
                400,
                format!(
                    "this project's tasks can run {} (agent.kinds names more), not {kind:?}{}",
                    offered.join(", "),
                    named
                        .as_ref()
                        .map(|a| format!(", which the named agent {:?} runs", a.name))
                        .unwrap_or_default()
                ),
            ));
        };
        // The project's own agent is kept as empty: the task runs whatever the project runs.
        let kind = if agent.id == self.agent_for(dir).id {
            String::new()
        } else {
            kind
        };
        if mode == "accept-edits" && agent.rules.edits == agent::rules::Answer::Deny {
            return Err(no(
                400,
                "your rules do not let an agent change files (rules.edits is deny), so a task cannot allow it",
            ));
        }
        let (named_id, agent_name, agent_notes) = named
            .as_ref()
            .map(|a| (a.id.clone(), a.name.clone(), a.instructions.clone()))
            .unwrap_or_default();
        // The tools (MCP servers) the task's agent is given: the named agent's, by their ids. A task with no named
        // agent has none.
        let agent_tools = named
            .as_ref()
            .map(|a| a.tools.join(","))
            .unwrap_or_default();
        // What its agent may do with messages between agents: the named agent's word. None: both.
        let agent_messages = named
            .as_ref()
            .map(|a| a.messages.clone())
            .unwrap_or_default();
        if let Some(a) = named.as_ref().filter(|a| !a.tools.is_empty()) {
            // Each must be usable by this agent now (its program found, its place allowed): a task is not made
            // to run with fewer tools than its agent names.
            self.with_tools(agent.clone(), &a.tools)
                .map_err(|refusal| {
                    no(
                        400,
                        format!(
                            "the named agent {:?} cannot be used: {}",
                            a.name, refusal.text
                        ),
                    )
                })?;
        }
        // The workflow the task is on: the one it names, else its project's, as the file is now. The task keeps
        // that version; it starts in the workflow's first step.
        let placed = self.place_new_task(
            &project,
            &org_id,
            body["workflow"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            chat,
            // The step it is made in, when its maker names one (a schedule's `step:`, or `"step"` here).
            body["step"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !chat),
        )?;
        let id = self.db(|c| {
            let tx = c.unchecked_transaction().map_err(|e| format!("database: {e}"))?;
            let id = db::insert(
                &tx,
                "INSERT INTO tasks (project_id, title, prompt, state, model, effort, mode, kind, named_agent, agent_name, agent_notes, org, org_name, org_notes, created_ts, \
                 workflow, workflow_sha, step, visits, parent_id, source, agent_tools, agent_messages, goal, goal_name, goal_notes) \
                 VALUES (?1, ?2, ?3, 'new', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
                params![project_id, title, prompt, model, effort, mode, kind, named_id, agent_name, agent_notes, org.id, org.name, org.notes, now(),
                    placed.id, placed.sha, placed.step, placed.visits, made.as_ref().map_or(0, |m| m.parent),
                    made.as_ref().map_or("", |m| m.source), agent_tools, agent_messages, goal_id, goal_name, goal_notes],
            )?;
            if attached.attached() {
                let stored = attached.stored().to_string();
                db::exec(
                    &tx,
                    "INSERT INTO task_attachments (task_id, extra) VALUES (?1, ?2)",
                    params![id, stored],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(id)
        })?;
        let mut detail = json!({"project": project_id, "title": title, "prompt": clip(&prompt, 4000), "model": model, "effort": effort, "mode": mode, "kind": agent.kind.word(), "account": agent.id});
        if attached.attached() {
            // Their names and sizes; never their contents.
            detail["attachments"] = attached.shown();
        }
        if named.is_some() {
            // The instructions in full: what the agent is told is in the record, as the file said it then.
            detail["named_agent"] =
                json!({"id": named_id, "name": agent_name, "instructions": agent_notes});
            if let Some(a) = named.as_ref().filter(|a| !a.tools.is_empty()) {
                detail["named_agent"]["tools"] = json!(a.tools);
            }
            if let Some(a) = named.as_ref().filter(|a| !a.messages.is_empty()) {
                detail["named_agent"]["messages"] = json!(a.messages);
            }
        }
        detail["org"] = json!(org.id);
        detail["workflow"] = json!({"id": placed.id, "sha": placed.sha, "step": placed.step});
        // `account` above is the item's own agent's: what runs a step that names no agent, and what takes a
        // message there. A step that names an agent runs as that agent's account, which may be another one, so
        // the record says each as the files are now: an item whose every step runs on a local model does not
        // read as one made for the default account.
        let step_agents = self.step_accounts(&placed.sha, &org.id, dir);
        if !step_agents.is_empty() {
            detail["step_agents"] = json!(step_agents);
        }
        if !org.notes.is_empty() {
            // The organization's standing notes in full, as its file said them then: its author is told them.
            detail["org_notes"] = json!({"name": org.name, "notes": org.notes});
        }
        if !goal_id.is_empty() {
            // The goal, and its notes in full as the task was given them: its agent is told them.
            detail["goal"] = json!({"id": goal_id, "name": goal_name, "notes": goal_notes});
        }
        if let Some(m) = &made {
            // Made by a workflow, a schedule or a hook: the item that made it, or the schedule or hook, and the
            // person or event that set that off.
            if m.parent != 0 {
                detail["parent"] = json!(m.parent);
            }
            if !m.source.is_empty() {
                detail["source"] = json!(m.source);
            }
            detail["principal"] = json!(m.principal);
            if m.hold.is_some() {
                detail["held"] = json!(true);
            }
        }
        if let Err(e) = self.rec(actor, "task.create", &subject(id), detail) {
            // A task that is not in the record is not made.
            let _ = self.db(|c| {
                db::exec(c, "DELETE FROM tasks WHERE id = ?1", params![id])?;
                db::exec(
                    c,
                    "DELETE FROM task_attachments WHERE task_id = ?1",
                    params![id],
                )
            });
            return Err(no(500, e));
        }
        self.emit(id, 0, "state", json!({"state": TaskState::New.as_str()}));
        let task = self.row("tasks", id)?;
        if let Some(c) = from_chat {
            self.carried_from_chat(c, &task);
        }
        // The task has come into the first step of its workflow: what that step says happens then, happens.
        let cause = match &made {
            Some(m) if m.parent != 0 => {
                actions::Cause::event(format!("item:{}", m.parent), "create_items")
            }
            Some(m) => actions::Cause::event(m.principal.to_string(), m.by),
            None => actions::Cause::person("create"),
        };
        match made.as_ref().and_then(|m| m.hold.as_deref()) {
            // Held: nothing of its first step runs until the person lets it (`release_task`). A task on the
            // built-in workflow runs nothing by itself, so there is nothing to hold.
            Some(why) if placed.id != crate::workflows::BUILTIN => self.flow_hold(id, why),
            Some(_) => {}
            None => self.flow_after(id, "enter", cause),
        }
        self.row("tasks", id)
    }

    /// Make the task's worktree and branch, and start the agent on it. A start that failed part-way (the sandbox
    /// could not be made, say) left the worktree and the session behind: pressing Start again uses them.
    pub fn start_task(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.require_consent()?;
        let task = self.row("tasks", task_id)?;
        if task["state"] != TaskState::New {
            return Err(no(
                409,
                "this task was started already; send a follow-up instead",
            ));
        }
        self.not_while_flowing(task_id)?;
        // An item that came from outside runs nothing until the person has read it and let it in: a start would
        // give its text to an agent all the same.
        if actions::Flow::of(&task).waiting_for_person() == "held" {
            return Err(no(
                409,
                "this item came from outside and waits for you to let it in: read it, then press Let it in",
            ));
        }
        let sid = self.worktree_and_session(task_id, "person")?;
        let prompt = task["prompt"].as_str().unwrap_or("");
        if let Err(e) = self.begin_turn_with(sid, prompt, "person", self.task_attached(task_id)) {
            self.note(
                task_id,
                "workroom",
                "task.start_failed",
                json!({"session": sid, "why": clip(&e.text, 1000)}),
            );
            self.set_task(
                task_id,
                TaskState::New,
                &format!(
                    "the start failed: {}. Press Start again, or discard the task.",
                    clip(&e.text, 300)
                ),
            );
            return Err(e);
        }
        self.task_view(task_id)
    }

    /// The files and images attached to the task's own prompt when it was made: they go with that prompt, at the
    /// start and whenever an agent is told the task's text in a new conversation.
    pub(super) fn task_attached(&self, task_id: i64) -> composer::Extra {
        self.db(|c| {
            db::one(
                c,
                "SELECT extra FROM task_attachments WHERE task_id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .map(|row| composer::Extra::stored_in(&row))
        .unwrap_or_default()
    }

    /// The task's worktree, branch and author session: made on the first start, by whoever started it (`actor`: the
    /// person, or the task's workflow), and found again afterwards. Returns the session.
    pub(super) fn worktree_and_session(&self, task_id: i64, actor: &str) -> R<i64> {
        let task = self.row("tasks", task_id)?;
        let made = task["worktree"]
            .as_str()
            .is_some_and(|w| !w.is_empty() && Path::new(w).is_dir());
        if made {
            return Ok(self.author_session(task_id)?["id"].as_i64().unwrap_or(0));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let repo = Path::new(project["path"].as_str().unwrap_or(""));
        let stem = format!(
            "workroom/t{task_id}-{}",
            slug(task["title"].as_str().unwrap_or(""))
        )
        .trim_end_matches('-')
        .to_string();
        // Another Workroom (another home folder) may have used the name in this repository already.
        let branch = (1..=50)
            .map(|n| {
                if n == 1 {
                    stem.clone()
                } else {
                    format!("{stem}-{n}")
                }
            })
            .find(|b| !worktree::branch_exists(repo, b))
            .ok_or_else(|| no(409, format!("no free branch name like {stem}")))?;
        let worktree = self.home.join("worktrees").join(format!("t{task_id}"));
        let base = project["base_branch"].as_str().unwrap_or("");
        // With base.check_remote = "update", the base is brought up to date with its remote branch first.
        let first = self.base_up_first(task_id, &project, base_remote::Look::Start);
        let base_sha =
            worktree::worktree_add(repo, &worktree, &branch, base).map_err(|e| no(409, e))?;
        let shown = worktree.to_string_lossy().into_owned();
        let agent_id = self.agent_id(task_id);
        let sid = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET branch = ?1, worktree = ?2, base_sha = ?3, head_sha = ?3 WHERE id = ?4",
                params![branch, shown, base_sha, task_id],
            )?;
            db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', ?2, 'idle', ?3)",
                params![task_id, agent_id, now()],
            )
        })?;
        self.rec(
            actor,
            "task.start",
            &subject(task_id),
            json!({"branch": branch, "worktree": shown, "base": base, "base_sha": base_sha, "session": sid}),
        )
        .map_err(|e| no(500, e))?;
        let made = if project["kind"] == chats::CHATS {
            "The chat has a scratch folder of its own, empty, in the sandbox.".to_string()
        } else {
            format!(
                "Worktree made on branch {branch}, from {base} at {}.",
                &base_sha[..base_sha.len().min(10)]
            )
        };
        self.emit(task_id, sid, "note", json!({ "text": made }));
        match first {
            Some(Value::Null) => {}
            Some(note) => {
                self.emit(task_id, sid, "note", note);
            }
            // Off the turn's path: a note follows when the base is behind the remote branch it follows.
            None => self.look_at_base_remote(task_id, sid, base_remote::Look::Start),
        }
        Ok(sid)
    }

    /// For each step of a workflow's version that names an agent: the step, the agent, and the account a turn
    /// of that agent would run as now (null when the agent or its account cannot be used now).
    fn step_accounts(&self, sha: &str, org: &str, dir: &str) -> Vec<Value> {
        let Ok(parsed) = self.version(sha) else {
            return Vec::new();
        };
        parsed["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|step| {
                let id = step["agent"].as_str().filter(|a| !a.is_empty())?;
                let account = super::agents_page::named_agent(org, id)
                    .ok()
                    .and_then(|a| self.agent_of_kind(dir, a.runs_as()))
                    .map(|entry| entry.id);
                Some(json!({"step": step["id"], "agent": id, "account": account}))
            })
            .collect()
    }

    pub(super) fn author_session(&self, task_id: i64) -> R<Value> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM sessions WHERE task_id = ?1 AND role = 'author' ORDER BY id LIMIT 1",
                params![task_id],
            )
        })?
        .ok_or_else(|| no(409, "this task has not been started"))
    }

    pub(super) fn running_session(&self, task_id: i64) -> R<Option<Value>> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM sessions WHERE task_id = ?1 AND state = 'running' ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        })
    }

    pub fn stop(&self, task_id: i64) -> R<Value> {
        let Some(s) = self.running_session(task_id)? else {
            // A command of the task's workflow is stopped as a turn is.
            if self.stop_command(task_id)? {
                return Ok(json!({"ok": true}));
            }
            return Err(no(409, "nothing is running for this task"));
        };
        let sid = s["id"].as_i64().unwrap_or(0);
        let live = lock(&self.live).get(&sid).cloned();
        let Some(live) = live else {
            return Err(no(409, "the session is not running in this Workroom"));
        };
        // The flag first: a turn whose program does not exist yet reads it before and after starting the program.
        live.stop_asked.store(true, Ordering::SeqCst);
        *lock(&live.steerable) = None;
        // The program is ended through its own handle. Its input is not touched here: a write to a program that
        // does not read may be holding the input's lock, and ending the program is what frees that write.
        let handle = lock(&live.turn)
            .as_ref()
            .map(|h| (h.child.clone(), h.unit.clone()));
        let had_program = handle.is_some();
        let mut units = Vec::new();
        // Where the program does not exist yet, nothing is stopped here: the turn's thread ends it as soon as it
        // has started it. Stopping a scope that is only now being made is what must not be waited on.
        if let Some((child, unit)) = handle {
            end_program(&child);
            if let Some(unit) = &unit {
                kill_unit(unit);
            }
            units = lock(&live.fence).stop();
        }
        self.rec(
            "person",
            "session.stop",
            &subject(task_id),
            json!({"session": sid, "units_stopped": units, "program_was_running": had_program}),
        )
        .map_err(|e| no(500, e))?;
        let text = if had_program {
            "Stop asked by a person. The agent's processes were ended."
        } else {
            "Stop asked by a person before the agent's program had started. It is not started."
        };
        self.emit(task_id, sid, "note", json!({"text": text}));
        Ok(json!({"ok": true}))
    }

    // ------------------------------------------------------------------ merge

    /// Merge the task into its base branch. `seen` is the commit the page showed the person: it must be said, and a
    /// merge of anything else is refused, so what is merged is always what was looked at. Nothing else stands between
    /// the person and the merge: whether a change is read by a second agent first is a step of the person's own
    /// workflow, not a rule of this program.
    pub fn merge(&self, task_id: i64, seen: Option<&str>) -> R<Value> {
        self.not_for_a_chat(task_id, "finish")?;
        let Some(seen) = seen.filter(|s| !s.trim().is_empty()) else {
            return Err(no(
                400,
                "Not merged: the request must name `head`, the commit you looked at (GET /api/tasks/N/diff gives it).",
            ));
        };
        // The same lock a turn starts under: no turn of this task starts while it is being merged.
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        let state = task["state"].as_str().unwrap_or("");
        if state != TaskState::Idle {
            return Err(no(
                409,
                format!("only finished work can be merged; this task is {state}"),
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        self.not_while_flowing(task_id)?;
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        if worktree::merge_head(wt).is_some() {
            return Err(no(
                409,
                "the update from the base branch is not concluded: send a follow-up so the agent resolves the conflicts",
            ));
        }
        let head = worktree::head(wt).map_err(|e| no(500, e))?;
        if seen != head {
            return Err(no(
                409,
                "Not merged: the change is not the one you were looking at any more. Look at it again, then merge.",
            ));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let (branch, base) = (
            task["branch"].as_str().unwrap_or(""),
            project["base_branch"].as_str().unwrap_or(""),
        );
        let message = format!(
            "Merge task T{task_id}: {} (Workroom)",
            task["title"].as_str().unwrap_or("")
        );
        let sha = worktree::merge(
            Path::new(project["path"].as_str().unwrap_or("")),
            base,
            &head,
            &message,
        )
        .map_err(|e| {
            if e.contains("conflicts with") {
                no(409, format!("{e}. Press \"Update from {base}\": Workroom merges {base} into the task's branch and the agent resolves the conflicts; then merge again."))
            } else {
                no(409, e)
            }
        })?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET merge_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![sha, head, task_id],
            )
        })?;
        self.drop_task_lives(task_id);
        // Its check copy's build output seeds the first check of the project's next tasks.
        self.keep_as_seed(task_id);
        let tidied = self.tidy_merged(
            &task,
            Path::new(project["path"].as_str().unwrap_or("")),
            base,
        );
        let recorded = self.rec(
            "person",
            "task.merge",
            &subject(task_id),
            json!({"branch": branch, "into": base, "merge_commit": sha, "head": head,
                "worktree_removed": tidied.worktree_removed, "branch_removed": tidied.branch_removed}),
        );
        // Workroom's own source with no command for after Finish: the person is told how to run the new version.
        let after = project["after_finish"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        let own_source = if after.is_empty() {
            std::env::current_exe()
                .ok()
                .and_then(|exe| {
                    own_source_words(&exe, Path::new(project["path"].as_str().unwrap_or("")))
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Merged {branch} into {base} in the project folder: {}.{}{own_source}", &sha[..sha.len().min(10)], tidied.words(branch, base))}),
        );
        self.set_task(task_id, TaskState::Merged, "merged");
        self.after_finish_start(&task, &project, &sha);
        recorded.map_err(|e| {
            no(
                500,
                format!("merged, but the record could not be written: {e}"),
            )
        })?;
        Ok(json!({"ok": true, "merge_commit": sha}))
    }

    /// Bring the base branch into the task's branch, in the task's worktree. Where both changed the same lines
    /// the author is asked to resolve it, and the commit at the end of that turn concludes the merge.
    pub fn update(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.not_for_a_chat(task_id, "update from")?;
        // Before the merge: an update with conflicts starts the author, and a refusal after the merge would leave
        // the worktree in a merge nobody concludes.
        self.require_consent()?;
        let conflicts = {
            let _one_at_a_time = lock(&self.starting);
            let task = self.row("tasks", task_id)?;
            let state = task["state"].as_str().unwrap_or("");
            // While a turn runs, the update waits for it to end and happens then, before a waiting message goes:
            // the agent is not stopped, and the person need not come back to ask again (`update_waiting`).
            if state == TaskState::Working
                || (state == TaskState::Idle && self.running_session(task_id)?.is_some())
            {
                return self.update_when_turn_ends(task_id, &task, "person");
            }
            if state != TaskState::Idle {
                return Err(no(
                    409,
                    format!("a task is updated when its work is at rest; this task is {state}"),
                ));
            }
            // Asked for now, it no longer waits.
            self.update_waits_no_more(task_id);
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let (branch, base) = (
                task["branch"].as_str().unwrap_or(""),
                project["base_branch"].as_str().unwrap_or(""),
            );
            let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
            if worktree::merge_head(wt).is_some() {
                return Err(no(
                    409,
                    "the last update is not concluded: send a follow-up so the agent resolves the conflicts",
                ));
            }
            // Anything Workroom brought back and could not commit goes onto the branch first.
            self.commit_rest(task_id, 0, wt, "work not yet committed, before an update")
                .map_err(|e| no(409, e))?;
            // With base.check_remote = "update", the base is brought up to date with its remote branch first.
            let first = self.base_up_first(task_id, &project, base_remote::Look::Update);
            let base_tip =
                worktree::head_of(Path::new(project["path"].as_str().unwrap_or("")), base)
                    .map_err(|e| no(409, e))?;
            let outcome = worktree::merge_base_in(
                wt,
                base,
                &format!("Merge {base} into {branch} (Workroom)"),
            )
            .map_err(|e| no(409, e))?;
            match first {
                Some(Value::Null) => {}
                Some(note) => {
                    self.emit(task_id, 0, "note", note);
                }
                // Off the update's path, whatever it brought: a note follows when the base is behind its remote.
                None => self.look_at_base_remote(
                    task_id,
                    0,
                    if matches!(outcome, worktree::Updated::UpToDate) {
                        base_remote::Look::UpdateUpToDate
                    } else {
                        base_remote::Look::Update
                    },
                ),
            }
            match outcome {
                worktree::Updated::UpToDate => {
                    self.emit(task_id, 0, "note", json!({"text": format!("The task's branch already has everything from this project's {base}.")}));
                    return self.task_view(task_id);
                }
                worktree::Updated::Merged(sha) => {
                    self.db(|c| {
                        db::exec(
                            c,
                            "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                            params![base_tip, sha, task_id],
                        )
                    })?;
                    // The work copies in the sandboxes are of the files before the update.
                    self.drop_task_lives(task_id);
                    self.rec(
                        "person",
                        "task.update",
                        &subject(task_id),
                        json!({"base": base, "base_sha": base_tip, "merge_commit": sha, "conflicts": []}),
                    )
                    .map_err(|e| no(500, e))?;
                    self.emit(task_id, 0, "note", json!({"text": format!("Merged {base} into the task's branch: {}. The agent's next turn starts from the updated files.", &sha[..sha.len().min(10)])}));
                    self.set_task(task_id, TaskState::Idle, &format!("updated from {base}"));
                    return self.task_view(task_id);
                }
                worktree::Updated::Conflicts(files) => {
                    self.drop_task_lives(task_id);
                    self.rec(
                        "person",
                        "task.update",
                        &subject(task_id),
                        json!({"base": base, "base_sha": base_tip, "conflicts": files}),
                    )
                    .map_err(|e| no(500, e))?;
                    self.emit(task_id, 0, "note", json!({"text": format!("{base} and the task's branch both changed: {}. The author is asked to resolve it.", files.join(", "))}));
                    (base.to_string(), files)
                }
            }
        };
        let (base, files) = conflicts;
        let text = format!(
            "Workroom merged the branch {base} into your task's branch, and these files have conflicts: {}.\n\
             In each of them both sides are marked with lines that start with <<<<<<<, ======= and >>>>>>>. Resolve every \
             conflict so that the result keeps what both sides meant, remove every marker line, and change nothing else. \
             Do not run git: Workroom concludes the merge when your turn ends.",
            files.join(", ")
        );
        let s = self.author_session(task_id)?;
        self.begin_turn(s["id"].as_i64().unwrap_or(0), &text, "workroom")?;
        self.task_view(task_id)
    }

    /// Take a finished or discarded task up again, for a message the person sends it. A finished task's branch starts
    /// again from the tip of the base branch, which holds its earlier work, so what comes now is a new change on top
    /// of it; a discarded task gets its worktree back, on its branch, with the work it had. The agent's conversation
    /// goes on where it ended. An item of a workflow of the person's own that stands in a final step goes back to the
    /// step where its work is done (`reopen_in_workflow`), so the steps after that one run on the new change.
    /// `message` is what the person wrote: a merged task's later commits are named after it, as the new work it is.
    /// Gives what the agent is told about it, or nothing when the task was not closed.
    pub(super) fn reopen(self: &Arc<Self>, task_id: i64, message: &str) -> R<Option<String>> {
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        let state = task["state"].as_str().unwrap_or("").to_string();
        if !TaskState::parse(&state).is_some_and(TaskState::closed) {
            return Ok(None);
        }
        let branch = task["branch"].as_str().unwrap_or("").to_string();
        let turns = self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM turns WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1 AND role = 'author')",
                params![task_id],
            )
        })?;
        if branch.is_empty() || turns.is_none_or(|t| t["n"].as_i64().unwrap_or(0) == 0) {
            return Err(no(
                409,
                "this task was discarded before it started; make a new task for the work",
            ));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let repo = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let base = project["base_branch"].as_str().unwrap_or("").to_string();
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if wt.as_os_str().is_empty() {
            return Err(no(409, "this task has no worktree to go back to"));
        }
        // Sandboxes made before this hold the files as they were.
        self.drop_task_lives(task_id);
        // A folder that is there but no working worktree (a removal left it half done: its `.git` is gone or points
        // nowhere) is as good as none: it is moved aside and deleted, and the worktree made again in its place.
        if wt.is_dir() && !worktree::is_worktree(&wt) {
            self.remove_worktree(&repo, &wt).map_err(|e| {
                no(
                    409,
                    format!("the task's worktree is broken and could not be moved aside: {e}"),
                )
            })?;
        }
        let brought_back = !wt.is_dir();
        if brought_back {
            worktree::worktree_readd(&repo, &wt, &branch, &base).map_err(|e| {
                no(
                    409,
                    format!("the task's worktree could not be made again: {e}"),
                )
            })?;
        }
        let short = |s: &str| s[..s.len().min(10)].to_string();
        let (note, preface, base_sha, conflicts) = if state == TaskState::Merged {
            let base_tip = worktree::head_of(&repo, &base).map_err(|e| no(409, e))?;
            let outcome = worktree::restart_from_base(
                &wt,
                &base,
                &format!("Merge {base} into {branch} (Workroom)"),
            )
            .map_err(|e| no(409, format!("the task could not be reopened: {e}")))?;
            let conflicts = match outcome {
                worktree::Updated::Conflicts(files) => files,
                _ => Vec::new(),
            };
            let mut preface = format!(
                "Your earlier work in this task was merged into {base}. The task's branch now starts again from {base} \
                 at {}, which holds that work and anything else merged since: what you change now is a new change on top \
                 of it.",
                short(&base_tip)
            );
            if !conflicts.is_empty() {
                preface.push_str(&format!(
                    " Bringing {base} in left conflicts in: {}. Resolve them first (keep what both sides meant, remove every \
                     marker line; do not commit, Workroom does).",
                    conflicts.join(", ")
                ));
            }
            (
                format!(
                    "Reopened. The branch starts again from {base} at {}, which has the earlier work; what the agent does now is a new change.",
                    short(&base_tip)
                ),
                preface,
                base_tip,
                conflicts,
            )
        } else {
            let base_sha = task["base_sha"].as_str().unwrap_or("").to_string();
            (
                format!("Reopened. The worktree is back on {branch}, with the work it had when the task was discarded."),
                "This task was discarded and is now taken up again: its working folder is back on its branch, with the \
                 work it had then."
                    .to_string(),
                base_sha,
                Vec::new(),
            )
        };
        let head = worktree::head(&wt).map_err(|e| no(500, e))?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![base_sha, head, task_id],
            )
        })?;
        self.rec(
            "person",
            "task.reopen",
            &subject(task_id),
            json!({"was": state, "branch": branch, "base": base, "base_sha": base_sha, "head": head,
                "worktree_made_again": brought_back, "conflicts": conflicts}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(task_id, 0, "note", json!({"text": note, "reopened": true}));
        if state == TaskState::Merged {
            // What comes now is new work on top of what was merged: its commits say what it is, not the old title.
            self.flow_keep(
                task_id,
                "reopened",
                &json!({"message": subject_line(
                    message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(""),
                    200,
                ), "ts": now()}),
            );
        }
        let mut preface = preface;
        // The worktree is made again and the reopen is in the record by now: a move in the workflow that cannot be
        // made does not undo that, nor leave the item closed with its worktree back, to be reopened again and again.
        // It stays in its step and says why.
        match self.reopen_in_workflow(task_id) {
            Ok(Some(step)) => preface.push_str(&format!(
                " The item is back in the step \"{step}\" of its workflow, and goes on from there as the workflow says."
            )),
            Ok(None) => {}
            Err(e) => {
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("It stays in its step: its workflow could not move it back ({}).", e.text)}),
                );
            }
        }
        self.set_task(task_id, TaskState::Idle, "reopened");
        Ok(Some(preface))
    }

    /// Give a task up: its sandboxes and its worktree go, its branch stays in the project. For a task that
    /// cannot be started, or whose work is not wanted.
    pub fn discard(&self, task_id: i64) -> R<Value> {
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        match TaskState::of(&task) {
            Some(TaskState::Merged) => {
                return Err(no(
                    409,
                    "this task is merged; it stays as the account of that merge",
                ))
            }
            Some(TaskState::Discarded) => return Err(no(409, "this task is discarded already")),
            _ => {}
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(409, "a turn is running in this task; stop it first"));
        }
        self.not_while_flowing(task_id)?;
        self.drop_task_lives(task_id);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let (branch, worktree) = (
            task["branch"].as_str().unwrap_or(""),
            task["worktree"].as_str().unwrap_or(""),
        );
        let mut removed = false;
        if !worktree.is_empty() && Path::new(worktree).exists() {
            let wt = Path::new(worktree);
            if worktree::merge_head(wt).is_none() {
                // What Workroom brought back and could not commit is kept on the branch.
                let _ = self.commit_rest(task_id, 0, wt, "work not yet committed, at discard");
            }
            self.remove_worktree(Path::new(project["path"].as_str().unwrap_or("")), wt)
                .map_err(|e| no(409, format!("the worktree could not be removed: {e}")))?;
            removed = true;
        }
        self.drop_task_copies(task_id);
        self.rec(
            "person",
            "task.discard",
            &subject(task_id),
            json!({"branch": branch, "worktree": worktree, "worktree_removed": removed, "branch_kept": !branch.is_empty()}),
        )
        .map_err(|e| no(500, e))?;
        let text = if branch.is_empty() {
            "Task discarded.".to_string()
        } else {
            format!("Task discarded. Its worktree is removed; the branch {branch} stays in the project (git branch -D {branch} removes it).")
        };
        self.emit(task_id, 0, "note", json!({"text": text}));
        self.set_task(task_id, TaskState::Discarded, "discarded");
        Ok(json!({"ok": true}))
    }

    /// End a session's sandbox in this process. With `empty` its work copy is removed too (it is of no more use,
    /// or stale); the agent's own conversation files are in another folder and stay.
    pub(super) fn drop_live(&self, sid: i64, empty: bool) {
        let live = lock(&self.live).remove(&sid);
        if let Some(live) = live {
            // A program kept ready for its next turn ends with its sandbox.
            warm::end_kept(&live);
            lock(&live.fence).stop();
        }
        if empty {
            let dir = self.home.join("sessions").join(format!("s{sid}"));
            if let Ok(top) = fence::sys::open_dir_readable(&dir) {
                let _ = fence::remove::empty_dir(&top);
            }
        }
    }

    /// End the sandboxes of every session of a task. A work copy whose last way out failed is kept.
    pub(super) fn drop_task_lives(&self, task_id: i64) {
        let sessions = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, work_pending FROM sessions WHERE task_id = ?1",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        for s in sessions {
            self.drop_live(s["id"].as_i64().unwrap_or(0), s["work_pending"] == "");
        }
    }
}

/// For a merge into the project Workroom itself was built from (the program running now lies in its folder, as
/// `target/release/workroom` does): the merge changes the source, not the program that runs, and the page is part of
/// that program. Workroom does not build it for the person: a build runs the merged code on this machine, and how
/// it is built (release or debug, which features, installed where) is theirs. None for any other project.
pub(super) fn own_source_words(exe: &Path, project: &Path) -> Option<String> {
    let (exe, project) = (exe.canonicalize().ok()?, project.canonicalize().ok()?);
    if project.as_os_str().is_empty() || !exe.starts_with(&project) {
        return None;
    }
    Some(format!(
        " This project is Workroom's own source, and the Workroom running now was built from it ({}): the merge does \
         not change it. Build it again in the project folder the way you built it (cargo build --release, say), then \
         press Restart Workroom in Settings to run the new one; until then the page and the program are the old ones.",
        exe.strip_prefix(&project).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_into_workroom_s_own_source_says_the_running_program_is_not_changed() {
        let dir = std::env::temp_dir().join(format!("workroom-own-source-{}", std::process::id()));
        let exe = dir.join("target/release/workroom");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        let other = dir.join("elsewhere");
        std::fs::create_dir_all(&other).unwrap();
        let said = own_source_words(&exe, &dir).expect("the program lies in the project");
        assert!(
            said.contains("Workroom's own source")
                && said.contains("(target/release/workroom)")
                && said.contains("Restart Workroom"),
            "{said}"
        );
        assert_eq!(own_source_words(&exe, &other), None);
        assert_eq!(own_source_words(&exe, &dir.join("gone")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
