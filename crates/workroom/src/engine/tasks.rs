//! What a person does with a project and a task: add, start, follow up, stop, review, send back, update, merge, discard.

use super::*;

/// The folder a person named for a project, by its real path.
fn project_folder(body: &Value) -> R<PathBuf> {
    let path = body["path"].as_str().unwrap_or("").trim();
    if !path.starts_with('/') {
        return Err(no(400, "give the project's folder as an absolute path"));
    }
    let real = std::fs::canonicalize(path)
        .map_err(|_| no(400, format!("{path} is not a folder on this machine")))?;
    if !real.is_dir() {
        return Err(no(400, format!("{path} is not a folder")));
    }
    Ok(real)
}

impl Engine {
    /// What a folder would be like as a project, before it is one: the first-project checks. Reads, changes nothing.
    pub fn check_project(&self, body: &Value) -> R<Value> {
        let real = project_folder(body)?;
        let track = self.may_track(&real);
        let checks = crate::first_project::checks(&real, &track);
        let shown = real.to_string_lossy().into_owned();
        let already =
            self.db(|c| db::one(c, "SELECT id FROM projects WHERE path = ?1", params![shown]))?;
        let mut out = crate::doctor::as_json(&checks);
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

    /// A task made by a person, or by a `create_items` action of another task's workflow (`made`: that task, and
    /// what set the action off). Either way it is checked as a person's is and enters the first step of its
    /// workflow, whose `enter` actions then run.
    pub(super) fn create_task_by(
        &self,
        body: &Value,
        actor: &str,
        made: Option<(i64, &str)>,
    ) -> R<Value> {
        let project_id = body["project_id"]
            .as_i64()
            .ok_or_else(|| no(400, "a task belongs to a project"))?;
        let project = self.row("projects", project_id)?;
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
            a.check_account(&self.agents().accounts).map_err(|why| {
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
        )?;
        let id = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, model, effort, mode, kind, named_agent, agent_name, agent_notes, org, org_name, org_notes, created_ts, \
                 workflow, workflow_sha, step, visits, parent_id) \
                 VALUES (?1, ?2, ?3, 'new', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                params![project_id, title, prompt, model, effort, mode, kind, named_id, agent_name, agent_notes, org.id, org.name, org.notes, now(),
                    placed.id, placed.sha, placed.step, placed.visits, made.map_or(0, |(parent, _)| parent)],
            )
        })?;
        let mut detail = json!({"project": project_id, "title": title, "prompt": clip(&prompt, 4000), "model": model, "effort": effort, "mode": mode, "kind": agent.kind.word(), "account": agent.id});
        if named.is_some() {
            // The instructions in full: what the agent is told is in the record, as the file said it then.
            detail["named_agent"] =
                json!({"id": named_id, "name": agent_name, "instructions": agent_notes});
        }
        detail["org"] = json!(org.id);
        detail["workflow"] = json!({"id": placed.id, "sha": placed.sha, "step": placed.step});
        if !org.notes.is_empty() {
            // The organization's standing notes in full, as its file said them then: its author is told them.
            detail["org_notes"] = json!({"name": org.name, "notes": org.notes});
        }
        if let Some((parent, principal)) = made {
            // Made by a workflow: the item that made it, and the person or event that set that off.
            detail["parent"] = json!(parent);
            detail["principal"] = json!(principal);
        }
        if let Err(e) = self.rec(actor, "task.create", &subject(id), detail) {
            // A task that is not in the record is not made.
            let _ = self.db(|c| db::exec(c, "DELETE FROM tasks WHERE id = ?1", params![id]));
            return Err(no(500, e));
        }
        self.emit(id, 0, "state", json!({"state": "new"}));
        let task = self.row("tasks", id)?;
        if let Some(c) = from_chat {
            self.carried_from_chat(c, &task);
        }
        // The task has come into the first step of its workflow: what that step says happens then, happens.
        let cause = match made {
            Some((parent, _)) => actions::Cause::event(format!("item:{parent}"), "create_items"),
            None => actions::Cause::person("create"),
        };
        self.flow_after(id, "enter", cause);
        Ok(task)
    }

    /// Make the task's worktree and branch, and start the agent on it. A start that failed part-way (the sandbox
    /// could not be made, say) left the worktree and the session behind: pressing Start again uses them.
    pub fn start_task(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.require_consent()?;
        let task = self.row("tasks", task_id)?;
        if task["state"] != "new" {
            return Err(no(
                409,
                "this task was started already; send a follow-up instead",
            ));
        }
        self.not_while_flowing(task_id)?;
        let sid = self.worktree_and_session(task_id, "person")?;
        if let Err(e) = self.begin_turn(sid, task["prompt"].as_str().unwrap_or(""), "person") {
            self.note(
                task_id,
                "workroom",
                "task.start_failed",
                json!({"session": sid, "why": clip(&e.text, 1000)}),
            );
            self.set_task(
                task_id,
                "new",
                &format!(
                    "the start failed: {}. Press Start again, or discard the task.",
                    clip(&e.text, 300)
                ),
            );
            return Err(e);
        }
        self.task_view(task_id)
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
        Ok(sid)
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

    // ------------------------------------------------------------------ review, send back, merge

    pub fn review(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.not_for_a_chat(task_id, "review")?;
        // Before the record says a review started: no review runs without consent.
        self.require_consent()?;
        let task = self.row("tasks", task_id)?;
        let state = task["state"].as_str().unwrap_or("");
        if !["idle", "reviewed"].contains(&state) {
            return Err(no(
                409,
                format!("a review needs finished work; this task is {state}"),
            ));
        }
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let base = task["base_sha"].as_str().unwrap_or("");
        let d = worktree::diff(wt, base, MAX_REVIEW_PATCH).map_err(|e| no(500, e))?;
        if d.files.is_empty() {
            return Err(no(
                409,
                "there is no change on the task's branch to review yet",
            ));
        }
        if worktree::merge_head(wt).is_some() {
            return Err(no(
                409,
                "the update from the base branch is not concluded: send a follow-up so the agent resolves the conflicts",
            ));
        }
        let head = worktree::head(wt).map_err(|e| no(500, e))?;
        let agent_id = self.agent_id(task_id);
        let sid = self.db(|c| {
            db::exec(c, "UPDATE tasks SET head_sha = ?1 WHERE id = ?2", params![head, task_id])?;
            db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, reviewed_head, created_ts) VALUES (?1, 'reviewer', ?2, 'idle', ?3, ?4)",
                params![task_id, agent_id, head, now()],
            )
        })?;
        let prompt = format!(
            "You are the reviewer of a change that another agent made. You did not write it. Review only: change nothing and run nothing.\n\n\
             Task: {}\n\nWhat the person asked of the author, in order, with the answers the person gave to the author's questions:\n{}\n\
             Your working folder holds the result. The change against the base commit ({}) is below{}.\n\n```diff\n{}```\n\n\
             Check that the change does everything the person asked, later requests included, and that nothing is broken, unsafe or missing. Read files where the diff is not enough.{}\n\
             Reply with a short list of findings (or say there are none), and end with exactly one line, alone:\n\
             VERDICT: APPROVE\nor\nVERDICT: REQUEST_CHANGES",
            task["title"].as_str().unwrap_or(""),
            self.asked_of(task_id)?,
            &base[..base.len().min(10)],
            if d.cut { " (cut for length; read the files for the rest)" } else { "" },
            d.patch,
            self.check_for_reviewer(task_id, &head),
        );
        self.rec(
            "person",
            "review.start",
            &subject(task_id),
            json!({"session": sid, "head": head, "files": d.files.len()}),
        )
        .map_err(|e| no(500, e))?;
        if let Err(e) = self.begin_turn(sid, &prompt, "workroom") {
            // No review ran: the session row made for it does not stay as one.
            let _ = self.db(|c| db::exec(c, "DELETE FROM sessions WHERE id = ?1", params![sid]));
            return Err(e);
        }
        self.task_view(task_id)
    }

    /// Everything the person told the author of a task, in order: the first request, each follow-up, each answer to
    /// a question and each refusal with its reason. A reviewer that sees only the first request calls every later
    /// request an extra.
    pub(super) fn asked_of(&self, task_id: i64) -> R<String> {
        let events = self.db(|c| {
            db::rows(
                c,
                "SELECT kind, data FROM events WHERE task_id = ?1 AND kind IN ('prompt', 'answer') ORDER BY id",
                params![task_id],
            )
        })?;
        let mut out = String::new();
        let mut n = 0;
        for e in &events {
            let d: Value = match &e["data"] {
                Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
                other => other.clone(),
            };
            let line = match e["kind"].as_str().unwrap_or("") {
                "prompt" if d["role"] == "author" && d["by"] == "person" => {
                    let what = if n == 0 {
                        "the request"
                    } else {
                        "a later request"
                    };
                    format!("({what}) {}", clip(d["text"].as_str().unwrap_or(""), 4000))
                }
                "answer" if d["by"] == "person" && d["tool"] == rules::QUESTION_TOOL => {
                    let pairs: Vec<String> = d["answers"]
                        .as_object()
                        .map(|m| {
                            m.iter()
                                .map(|(q, a)| format!("\"{q}\" -> {}", a.as_str().unwrap_or("")))
                                .collect()
                        })
                        .unwrap_or_default();
                    if pairs.is_empty() {
                        continue;
                    }
                    format!(
                        "(the author asked, the person answered) {}",
                        pairs.join("; ")
                    )
                }
                "answer" if d["by"] == "person" && d["decision"] == "deny" => {
                    let why = d["message"].as_str().unwrap_or("").trim();
                    if why.is_empty() {
                        continue;
                    }
                    format!(
                        "(the person refused a use of {} and wrote) {}",
                        d["tool"].as_str().unwrap_or("a tool"),
                        clip(why, 1000)
                    )
                }
                _ => continue,
            };
            n += 1;
            out.push_str(&format!("{n}. {line}\n"));
        }
        if out.is_empty() {
            out = format!(
                "1. (the request) {}\n",
                self.row("tasks", task_id)?["prompt"].as_str().unwrap_or("")
            );
        }
        Ok(clip(&out, 24000))
    }

    pub(super) fn last_review(&self, task_id: i64) -> R<Option<Value>> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM sessions WHERE task_id = ?1 AND role = 'reviewer' AND state = 'ended' ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        })
    }

    /// Send the last review's findings, and a note from the person, back to the author.
    pub fn send_back(self: &Arc<Self>, task_id: i64, note: &str) -> R<Value> {
        self.not_for_a_chat(task_id, "send back")?;
        self.require_consent()?;
        let task = self.row("tasks", task_id)?;
        if task["state"] == "merged" {
            return Err(no(409, "this task is merged"));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        let review = self.last_review(task_id)?;
        let findings = review
            .as_ref()
            .and_then(|r| r["summary"].as_str())
            .unwrap_or("");
        if findings.is_empty() && note.trim().is_empty() {
            return Err(no(
                400,
                "there is no review to send back and no note; write what should change",
            ));
        }
        let mut text = String::from("Your change was sent back.\n");
        if !findings.is_empty() {
            text.push_str(&format!(
                "\nA reviewer (another agent) wrote:\n{findings}\n"
            ));
        }
        if !note.trim().is_empty() {
            text.push_str(&format!("\nThe person adds:\n{}\n", note.trim()));
        }
        text.push_str("\nAddress this in the same working folder.");
        let s = self.author_session(task_id)?;
        self.rec(
            "person",
            "task.sendback",
            &subject(task_id),
            json!({"review_session": review.map(|r| r["id"].clone()), "note": clip(note.trim(), 2000)}),
        )
        .map_err(|e| no(500, e))?;
        self.begin_turn(s["id"].as_i64().unwrap_or(0), &text, "person")?;
        self.task_view(task_id)
    }

    /// Merge the task into its base branch. `seen` is the commit the page showed the person, when it says one: a merge of
    /// anything else is refused.
    pub fn merge(&self, task_id: i64, anyway: bool, seen: Option<&str>) -> R<Value> {
        self.not_for_a_chat(task_id, "finish")?;
        // The same lock a turn starts under: no turn of this task starts while it is being merged.
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        let state = task["state"].as_str().unwrap_or("");
        if !["idle", "reviewed"].contains(&state) {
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
        if seen.is_some_and(|s| s != head) {
            return Err(no(
                409,
                "Not merged: the change is not the one you were looking at any more. Look at it again, then merge.",
            ));
        }
        let review = self.last_review(task_id)?;
        let field = |name: &str| {
            review
                .as_ref()
                .and_then(|r| r[name].as_str())
                .unwrap_or("")
                .to_string()
        };
        let (verdict, reviewed) = (field("verdict"), field("reviewed_head"));
        // A review is of one commit. Work that came after it was never seen by the reviewer.
        let current = !reviewed.is_empty() && reviewed == head;
        let approved = verdict == "approve" && current;
        if !approved && !anyway {
            let why = match verdict.as_str() {
                "" => "no second agent has reviewed this change".to_string(),
                "approve" => format!(
                    "the change was approved at {} and has changed since; the approval does not cover what came after",
                    &reviewed[..reviewed.len().min(10)]
                ),
                "request_changes" => "the last review asked for changes".to_string(),
                _ => "the last review gave no verdict".to_string(),
            };
            return Err(Refusal {
                status: 409,
                text: format!("Not merged: {why}. Start a review, send it back, or merge anyway."),
            });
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
        let recorded = self.rec(
            "person",
            "task.merge",
            &subject(task_id),
            json!({"branch": branch, "into": base, "merge_commit": sha, "head": head, "review": verdict, "reviewed_head": reviewed,
                "review_covers_head": current, "merged_anyway": !approved}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Merged {branch} into {base} in the project folder: {}.", &sha[..sha.len().min(10)])}),
        );
        self.set_task(task_id, "merged", "merged");
        self.drop_task_lives(task_id);
        self.drop_check_copy(&format!("t{task_id}"));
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
            if !["idle", "reviewed"].contains(&state) {
                return Err(no(
                    409,
                    format!("a task is updated when its work is at rest; this task is {state}"),
                ));
            }
            if self.running_session(task_id)?.is_some() {
                return Err(no(
                    409,
                    "a turn is running in this task; wait for it or stop it first",
                ));
            }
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
            let base_tip =
                worktree::head_of(Path::new(project["path"].as_str().unwrap_or("")), base)
                    .map_err(|e| no(409, e))?;
            let outcome = worktree::merge_base_in(
                wt,
                base,
                &format!("Merge {base} into {branch} (Workroom)"),
            )
            .map_err(|e| no(409, e))?;
            match outcome {
                worktree::Updated::UpToDate => {
                    self.emit(task_id, 0, "note", json!({"text": format!("The task's branch already has everything from {base}.")}));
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
                    self.set_task(task_id, "idle", &format!("updated from {base}"));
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
    /// goes on where it ended. Gives what the agent is told about it, or nothing when the task was not closed.
    pub(super) fn reopen(self: &Arc<Self>, task_id: i64) -> R<Option<String>> {
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        let state = task["state"].as_str().unwrap_or("").to_string();
        if !["merged", "discarded"].contains(&state.as_str()) {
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
        let (note, preface, base_sha, conflicts) = if state == "merged" {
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
                     marker line, do not run git).",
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
        self.set_task(task_id, "idle", "reopened");
        Ok(Some(preface))
    }

    /// Give a task up: its sandboxes and its worktree go, its branch stays in the project. For a task that
    /// cannot be started, or whose work is not wanted.
    pub fn discard(&self, task_id: i64) -> R<Value> {
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        match task["state"].as_str().unwrap_or("") {
            "merged" => {
                return Err(no(
                    409,
                    "this task is merged; it stays as the account of that merge",
                ))
            }
            "discarded" => return Err(no(409, "this task is discarded already")),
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
            worktree::worktree_remove(Path::new(project["path"].as_str().unwrap_or("")), wt)
                .map_err(|e| no(409, format!("the worktree could not be removed: {e}")))?;
            removed = true;
        }
        self.drop_check_copy(&format!("t{task_id}"));
        self.drop_check_copy(&actions::command_copy(task_id));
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
        self.set_task(task_id, "discarded", "discarded");
        Ok(json!({"ok": true}))
    }

    /// End a session's sandbox in this process. With `empty` its work copy is removed too (it is of no more use,
    /// or stale); the agent's own conversation files are in another folder and stay.
    pub(super) fn drop_live(&self, sid: i64, empty: bool) {
        let live = lock(&self.live).remove(&sid);
        if let Some(live) = live {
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
