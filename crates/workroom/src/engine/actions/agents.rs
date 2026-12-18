//! The agent a step names: put on the task, started on its turn, and what its turn's end sets off.

use super::*;

impl Engine {
    /// Put on the item the agent of the step it is in: the step's `agent`, one of the organization's named agents
    /// as its file is now, or, for a step that names none, the agent the item was made to run as. It is asked
    /// before every turn that starts in the step, whoever starts it (the step's `start_agent`, or a person's
    /// message): the agent of a step the item has left never takes a turn in the next one. Says whether another
    /// agent than the one that ran last is on the item now.
    pub(in crate::engine) fn put_step_agent(
        &self,
        task: &Value,
        step: &Value,
    ) -> Result<AgentPut, String> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .map_err(|r| r.text)?;
        let dir = project["path"].as_str().unwrap_or("");
        let org = self.org_of_task(task_id);
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let was = (text("kind"), text("named_agent"));
        let step_agent = step["agent"].as_str().unwrap_or("");
        let mut now_is: BTreeMap<&str, String> = AGENT_KEYS.iter().map(|k| (*k, text(k))).collect();
        if !step_agent.is_empty() {
            let unusable =
                |why: String| format!("the step's agent {step_agent:?} cannot be used: {why}");
            let a = agents_page::named_agent(&org, step_agent).map_err(|r| unusable(r.text))?;
            a.check_here(&self.agents()).map_err(unusable)?;
            let Some(entry) = self.agent_of_kind(dir, a.runs_as()) else {
                return Err(unusable(format!(
                    "it runs {}, which this project's tasks cannot run (agent.kinds names what they can)",
                    a.runs_as()
                )));
            };
            if a.mode == "accept-edits" && entry.rules.edits == agent::rules::Answer::Deny {
                return Err(unusable(
                    "it allows file edits, and your rules do not let an agent change files (rules.edits is deny)".into(),
                ));
            }
            let kind = if entry.id == self.agent_for(dir).id {
                String::new()
            } else {
                a.runs_as().to_string()
            };
            // What the task was made to run as is kept the first time a step names another.
            if text("own_agent").is_empty() {
                let own: Value = AGENT_KEYS
                    .iter()
                    .map(|k| (k.to_string(), json!(text(k))))
                    .collect::<serde_json::Map<_, _>>()
                    .into();
                self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET own_agent = ?1 WHERE id = ?2",
                        params![own.to_string(), task_id],
                    )
                })
                .map_err(|r| r.text)?;
            }
            let own_mode = serde_json::from_str::<Value>(&text("own_agent"))
                .ok()
                .and_then(|v| v["mode"].as_str().map(str::to_string))
                .unwrap_or_else(|| text("mode"));
            now_is = BTreeMap::from([
                ("kind", kind),
                ("named_agent", a.id.clone()),
                ("agent_name", a.name.clone()),
                ("agent_notes", a.instructions.clone()),
                ("agent_tools", a.tools.join(",")),
                ("agent_messages", a.messages.clone()),
                ("model", a.model.clone()),
                ("effort", a.effort.clone()),
                (
                    "mode",
                    if a.mode.is_empty() {
                        own_mode
                    } else {
                        a.mode.clone()
                    },
                ),
            ]);
        } else if let Ok(own) = serde_json::from_str::<Value>(&text("own_agent")) {
            for k in AGENT_KEYS {
                now_is.insert(k, own[k].as_str().unwrap_or("").to_string());
            }
        }
        // The same agent on the account `agent.fallback` moved the item to, when the one it runs as reached its
        // usage limit, is not another agent: the item stays on that account afterwards, in its conversation
        // (docs/agents.md), and is not put back on the resting account before every turn only to be moved again.
        if now_is.get("named_agent") == Some(&was.1)
            && self.moved_by_fallback(dir, &was.0, now_is.get("kind").map_or("", |k| k.as_str()))
        {
            now_is.insert("kind", was.0.clone());
        }
        let get = |k: &str| now_is.get(k).cloned().unwrap_or_default();
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET kind = ?1, named_agent = ?2, agent_name = ?3, agent_notes = ?4, model = ?5, effort = ?6, mode = ?7, agent_tools = ?9, agent_messages = ?10 WHERE id = ?8",
                params![get("kind"), get("named_agent"), get("agent_name"), get("agent_notes"), get("model"), get("effort"), get("mode"), task_id, get("agent_tools"), get("agent_messages")],
            )
        })
        .map_err(|r| r.text)?;
        // Whoever runs must be offered still: the task does not run with another agent or login instead.
        self.agent_of_task(task_id).map_err(|r| r.text)?;
        Ok(AgentPut {
            switched: was != (get("kind"), get("named_agent")),
            now_is,
        })
    }

    /// Whether an item that runs as `now` (a kind or an account) where its agent runs as `kind` got there by
    /// `agent.fallback`: two accounts, both of the list. Only the fallback moves an item between them.
    fn moved_by_fallback(&self, dir: &str, now: &str, kind: &str) -> bool {
        if now == kind {
            return false;
        }
        let list = self.agents().fallback.clone();
        let account = |k: &str| self.agent_of_kind(dir, k).map(|a| a.id);
        match (account(now), account(kind)) {
            (Some(now), Some(kind)) => now != kind && list.contains(&now) && list.contains(&kind),
            _ => false,
        }
    }

    /// Before a turn that no step's action starts (a person's message, a start by hand, Workroom's own request
    /// to resolve a merge): the agent of the step the item is in takes it, never the one a step before left on
    /// the item. Gives what the agent is told first when it is another one than ran last, since its conversation
    /// is new and it knows nothing of the item. An item on the built-in workflow has one agent, and nothing
    /// changes for it. What it puts on the item is said (`agent_switch_said`) only once the turn has begun: the
    /// caller gives the item back as it was (`agent_back`) when no turn starts.
    pub(in crate::engine) fn agent_for_turn(
        &self,
        task: &Value,
        sid: i64,
        message: &str,
    ) -> R<Option<AgentSwitch>> {
        if !Self::on_own_workflow(task) {
            return Ok(None);
        }
        let parsed = self.version(task["workflow_sha"].as_str().unwrap_or(""))?;
        let Some(step) = step_of(&parsed, task["step"].as_str().unwrap_or("")) else {
            return Ok(None);
        };
        let task_id = task["id"].as_i64().unwrap_or(0);
        let put = self
            .put_step_agent(task, step)
            .map_err(|why| no(409, format!("the message was not sent: {why}")))?;
        if !put.switched {
            return Ok(None);
        }
        self.fresh_conversation(task_id, sid)
            .map_err(|e| no(500, e))?;
        let name = put.now_is.get("agent_name").cloned().unwrap_or_default();
        let earlier = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM turns u JOIN sessions s ON s.id = u.session_id WHERE s.task_id = ?1",
                    params![task_id],
                )
            })?
            .and_then(|r| r["n"].as_i64())
            .unwrap_or(0)
            > 0;
        let told = switch_told(
            task["title"].as_str().unwrap_or(""),
            task["prompt"].as_str().unwrap_or(""),
            message,
            earlier,
        );
        let recorded = json!({"session": sid, "step": step["id"], "agent": put.now_is.get("named_agent"), "name": name,
            "runs": self.agent_id(task_id), "of": if step["agent"].as_str().is_some_and(|a| !a.is_empty()) { "step" } else { "item" },
            // What it is told before the message, in full: its conversation is new.
            "new_conversation": true, "told": clip(&told, 6000)});
        let who = if name.is_empty() {
            "The item's agent".to_string()
        } else {
            name
        };
        let shown = if earlier {
            format!("{who} takes this turn, in a conversation of its own: the agent that worked last was another step's.")
        } else {
            format!("{who} takes this turn, as the agent of the step the item is in.")
        };
        Ok(Some(AgentSwitch {
            told,
            recorded,
            shown,
            earlier,
        }))
    }

    /// Say, once its turn has begun, that another agent took the item over: in the record and on the item.
    pub(in crate::engine) fn agent_switch_said(
        &self,
        task_id: i64,
        sid: i64,
        switch: &AgentSwitch,
    ) {
        self.note(task_id, "workroom", "task.agent", switch.recorded.clone());
        self.emit(task_id, sid, "note", json!({"text": switch.shown}));
    }

    /// Who a message a person writes to the item now would go to, for the item's view: the agent (`agent` is a
    /// named agent's id, empty for the project's own), the account it runs with, whether it is the step's agent
    /// or the item's own (`of`), and whether its turn may change the work (`access`). The same rule as
    /// `put_step_agent`, asked without changing anything.
    pub(in crate::engine) fn reply_to(&self, task: &Value) -> Value {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let dir = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()
            .and_then(|p| p["path"].as_str().map(str::to_string))
            .unwrap_or_default();
        let account = |kind: &str| {
            self.agent_of_kind(&dir, kind)
                .map_or(Value::Null, |a| json!(a.id))
        };
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let own = own_agent_of(task);
        let item = |access: &str, step: Value| {
            json!({"agent": own["named_agent"], "name": own["agent_name"], "account": account(own["kind"].as_str().unwrap_or("")),
                "of": "item", "access": access, "step": step, "by": "message"})
        };
        if !Self::on_own_workflow(task) {
            return item("write", Value::Null);
        }
        let step = self
            .version(&text("workflow_sha"))
            .ok()
            .and_then(|p| step_of(&p, &text("step")).cloned());
        let Some(step) = step else {
            return item("write", Value::Null);
        };
        let access = if step["access"] == crate::workflows::ACCESS_READ {
            "read"
        } else {
            "write"
        };
        // A step that says what a message sets off: its list is what happens with the message.
        let open = !TaskState::parse(&text("state")).is_some_and(TaskState::closed);
        let listed = step["on"]["comment"]
            .as_array()
            .filter(|a| !a.is_empty() && open && step["final"] != json!(true));
        let by = if listed.is_some() {
            "comment"
        } else {
            "message"
        };
        if listed.is_some_and(|a| !a.iter().any(|x| x == "start_agent")) {
            return json!({"agent": null, "name": null, "account": null, "of": "workflow", "access": access,
                "step": step["id"], "by": by});
        }
        let mut to = match step["agent"].as_str().filter(|a| !a.is_empty()) {
            None => item(access, step["id"].clone()),
            Some(id) => match agents_page::named_agent(&self.org_of_task(task_id), id) {
                Ok(a) => {
                    json!({"agent": a.id, "name": a.name, "account": account(a.runs_as()), "of": "step",
                    "access": access, "step": step["id"]})
                }
                Err(r) => {
                    json!({"agent": id, "name": id, "account": null, "of": "step", "access": access,
                    "step": step["id"], "problem": r.text})
                }
            },
        };
        to["by"] = json!(by);
        to
    }

    /// Another agent than the one that ran last does not go on in that one's conversation: the session's next
    /// turn starts a new one, as the account that agent runs with.
    pub(in crate::engine) fn fresh_conversation(
        &self,
        task_id: i64,
        sid: i64,
    ) -> Result<(), String> {
        let agent_id = self.agent_id(task_id);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET agent_session = '', agent_cost = '', agent = ?1 WHERE id = ?2",
                params![agent_id, sid],
            )
        })
        .map(|_| ())
        .map_err(|r| r.text)
    }

    /// Put the step's agent on the task and begin a turn, as a person's start or follow-up does. Whoever the step
    /// names is one of the organization's named agents as its file is now; a step that names none runs as the
    /// agent the task was made to run as. When no turn starts (its prompt file cannot be read, "Before you start"
    /// is not accepted, the turn is refused), the item's agent and its conversation are given back as they were:
    /// nothing of an agent that never ran stays on the item.
    pub(super) fn act_start_agent(
        self: &Arc<Self>,
        at: &At,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task = self.row("tasks", at.task_id).map_err(|r| r.text)?;
        let session = self.author_session(at.task_id).ok();
        let started = self.start_step_agent(at, chain);
        if started.is_err() {
            self.agent_back(&task, session.as_ref());
        }
        started
    }

    /// Give an item back the agent its row named, and its conversation, as they were before a start that failed.
    pub(in crate::engine) fn agent_back(&self, task: &Value, session: Option<&Value>) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let _ = self.db(|c| {
            for k in AGENT_KEYS.iter().chain(&["own_agent"]) {
                db::exec(
                    c,
                    &format!("UPDATE tasks SET {k} = ?1 WHERE id = ?2"),
                    params![text(task, k), task_id],
                )?;
            }
            if let Some(s) = session {
                db::exec(
                    c,
                    "UPDATE sessions SET agent_session = ?1, agent_cost = ?2, agent = ?3 WHERE id = ?4",
                    params![
                        text(s, "agent_session"),
                        text(s, "agent_cost"),
                        text(s, "agent"),
                        s["id"].as_i64().unwrap_or(0)
                    ],
                )?;
            }
            Ok(())
        });
    }

    pub(super) fn start_step_agent(
        self: &Arc<Self>,
        at: &At,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task_id = at.task_id;
        let task = self.row("tasks", task_id).map_err(|r| r.text)?;
        if self.running_session(task_id).map_err(|r| r.text)?.is_some() {
            return Err(
                "a turn is running in this item already, so the step's agent was not started: a turn is never started over another"
                    .into(),
            );
        }
        let org = self.org_of_task(task_id);
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let put = self.put_step_agent(&task, &at.step)?;
        let get = |k: &str| put.now_is.get(k).cloned().unwrap_or_default();

        // What the agent is told: the step's prompt file as it is now, kept under its hash.
        let mut parts: Vec<String> = Vec::new();
        let mut prompt = Value::Null;
        if let Some(path) = at.step["prompt"].as_str() {
            let root = crate::orgs::root()
                .ok_or("there is no settings folder, so the step's prompt cannot be read")?;
            let file =
                crate::workflows::prompt_in(&crate::orgs::folder_of(&root, &org), &org, path)?;
            let said = std::fs::read_to_string(&file)
                .map_err(|e| format!("prompt {path:?} cannot be read: {e}"))?;
            let sha = ledger::hex::sha256_hex(&said);
            let new = self
                .db(|c| {
                    db::exec(
                        c,
                        "INSERT OR IGNORE INTO workflow_prompts (sha, org, path, text, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![sha, org, path, said, now()],
                    )
                })
                .map_err(|r| r.text)?;
            if new > 0 {
                // The record gets each text once, in full: what an agent was told is there to read.
                self.rec(
                    &at.actor,
                    "workflow.prompt",
                    &format!("workflow/{org}/{}", at.workflow),
                    json!({"org": org, "path": path, "sha": sha, "text": said}),
                )
                .map_err(|e| {
                    let _ = self.db(|c| db::exec(c, "DELETE FROM workflow_prompts WHERE sha = ?1", params![sha]));
                    format!("the step's prompt could not be written to the record ({e}), so the agent was not started")
                })?;
            }
            prompt = json!({"path": path, "sha": sha});
            if !said.trim().is_empty() {
                parts.push(said.trim().to_string());
            }
        }
        // A step that only reads says so to its agent each time, whichever conversation this turn goes on in.
        let reads = at.step["access"] == crate::workflows::ACCESS_READ;
        if reads {
            parts.push(
                "This step only reads the work: your working folder is read-only in this turn, nothing you write is kept, and nothing is committed. Say what you found in your last message."
                    .to_string(),
            );
        }
        let sid = self
            .worktree_and_session(task_id, &at.actor)
            .map_err(|r| r.text)?;
        // Another agent than the one that ran last does not go on in that one's conversation.
        if put.switched {
            self.fresh_conversation(task_id, sid)?;
        }
        let session = self.row("sessions", sid).map_err(|r| r.text)?;
        let told_item = session["agent_session"].as_str().unwrap_or("").is_empty();
        if told_item {
            parts.push(format!("The item: {}\n\n{}", text("title"), text("prompt")));
        }
        if let Some(came) = chain.came.take() {
            parts.push(came);
        }
        // What the step asks to have added (`show`), in the order it names them. Each is said to be what it is:
        // the work, another agent's words, a command's output. None of it is the person's instruction.
        let mut shown: Vec<Value> = Vec::new();
        let told_command = chain.command.is_some();
        if let Some(command) = chain.command.take() {
            parts.push(command);
        }
        let now_task = self.row("tasks", task_id).map_err(|r| r.text)?;
        for what in at.step["show"].as_array().into_iter().flatten() {
            match what.as_str().unwrap_or("") {
                "diff" => {
                    let wt = Path::new(now_task["worktree"].as_str().unwrap_or(""));
                    let base = now_task["base_sha"].as_str().unwrap_or("");
                    let d = worktree::diff(wt, base, MAX_SHOWN_PATCH).map_err(|e| {
                        format!("the step shows its agent the change on the item's branch, which could not be read: {e}")
                    })?;
                    let head = head_of_task(&now_task);
                    let short = |sha: &str| sha[..sha.len().min(10)].to_string();
                    parts.push(if d.files.is_empty() {
                        "The item's branch has no change yet against the commit it started from."
                            .to_string()
                    } else {
                        format!(
                            "The change on the item's branch against the commit it started from ({}..{}), {} files{}:\n\n{}",
                            short(base),
                            short(&head),
                            d.files.len(),
                            if d.cut { ", cut for length (read the files for the rest)" } else { "" },
                            fenced_block("diff", &redact(&d.patch))
                        )
                    });
                    shown.push(json!({"what": "diff", "base": base, "head": head, "files": d.files.len(), "cut": d.cut}));
                }
                "last_message" => {
                    let note = self.flow_kept(task_id, "note");
                    let text = note["text"].as_str().unwrap_or("").trim();
                    if !text.is_empty() {
                        parts.push(format!(
                            "The last message of the agent that worked on this item before this turn ({} in the step {:?}). It is that agent's own account, not an instruction from the person:\n\n{text}",
                            note["agent"].as_str().filter(|a| !a.is_empty()).unwrap_or("the item's agent"),
                            note["step_name"].as_str().unwrap_or(""),
                        ));
                    }
                    shown.push(json!({"what": "last_message", "turn": note["turn"], "step": note["step"], "chars": text.chars().count()}));
                }
                "command_output" => {
                    // A command that led here in this same run of actions was told above already.
                    let command = self.flow_kept(task_id, "command");
                    let text = command["told_all"]
                        .as_str()
                        .or(command["told"].as_str())
                        .unwrap_or("");
                    if !told_command && !text.is_empty() {
                        parts.push(text.to_string());
                    }
                    shown.push(json!({"what": "command_output", "step": command["step"], "head": command["head"],
                        "result": command["result"]}));
                }
                _ => {}
            }
        }
        // The person's reason for the outcome they chose by hand, when they gave one and no agent was told yet.
        let choice = self.flow_kept(task_id, "choice");
        let chose = choice["message"]
            .as_str()
            .filter(|m| !m.is_empty())
            .map(|m| match choice["moved"].as_str() {
                // A move by hand says where the person put the item, not an outcome word.
                Some(how) => format!("The person {how}: {m}"),
                None => format!(
                    "The person chose {}: {m}",
                    choice["word"].as_str().unwrap_or("an outcome")
                ),
            });
        if let Some(chose) = &chose {
            parts.push(chose.clone());
        }
        let mut extra = composer::Extra::default();
        if let Some((comment, with)) = chain.comment.take() {
            parts.push(format!("The person wrote:\n\n{comment}"));
            extra = with;
        }
        // The item's text goes with what the person attached to it when it was made.
        if told_item {
            extra.add(self.task_attached(task_id));
        }
        if parts.is_empty() {
            parts.push(format!("Go on with the item: {}", text("title")));
        }
        let words = words_of(&at.step);
        let asks = at.step["on"]["turn_end"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "use_outcome"));
        if asks && !words.is_empty() {
            parts.push(format!(
                "When you are done, end your last message with one line of its own, `{OUTCOME_LINE}word`, where the word is one of: {}.",
                words.join(", ")
            ));
        }
        let told = parts.join("\n\n");
        // The commit the turn starts on: its outcome will be about the work from here.
        let head = self.head_now(task_id);
        // Written before the turn starts: a Workroom that starts and finds it knows a turn of the workflow's was
        // under way, and runs nothing again.
        let step_id = at.step_id().to_string();
        self.flow_put(task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] =
                json!({"action": "start_agent", "step": step_id, "since": now(), "head": head});
        });
        match self.begin_turn_with(sid, &told, &at.actor, extra) {
            Ok(turn) => {
                if chose.is_some() {
                    // Told once: the next agent is not told it again.
                    self.flow_keep(task_id, "choice", &json!({}));
                    shown.push(json!({"what": "choice", "word": choice["word"],
                        "chars": choice["message"].as_str().unwrap_or("").chars().count()}));
                }
                self.flow_log(
                    at,
                    chain,
                    "start_agent",
                    "started",
                    &format!(
                        "started {}",
                        if get("agent_name").is_empty() { "the task's agent".to_string() } else { get("agent_name") }
                    ),
                    json!({"turn": turn, "session": sid, "agent": get("named_agent"), "runs": self.agent_id(task_id),
                        "new_conversation": session["agent_session"].as_str().unwrap_or("").is_empty(),
                        "prompt": prompt, "told_sha256": ledger::hex::sha256_hex(&told), "head": head, "shown": shown,
                        "access": if reads { "read" } else { "write" }}),
                );
                Ok(())
            }
            Err(refused) => {
                self.flow_put(task_id, |f| f["running"] = Value::Null);
                Err(format!(
                    "the step's agent could not be started: {}",
                    refused.text
                ))
            }
        }
    }

    /// The end of an author's turn in a task: where its step says what follows a turn, that is carried out with the
    /// outcome the agent's last message reports. A turn that did not finish (it failed, or was stopped) sets
    /// nothing off: the task waits for the person.
    pub(in crate::engine) fn flow_turn_end(
        self: &Arc<Self>,
        task_id: i64,
        turn_id: i64,
        said: &str,
    ) {
        let own = self
            .row("tasks", task_id)
            .is_ok_and(|t| Self::on_own_workflow(&t));
        if !own {
            return;
        }
        let Some(claim) = self.flow_claim_wait(task_id) else {
            self.flow_stuck(
                task_id,
                "the agent's turn ended while the workflow was still acting on the item, so what follows the turn was not carried out",
            );
            return;
        };
        self.flow_put(task_id, |f| {
            if f["running"]["action"] == "start_agent" {
                f["running"] = Value::Null;
            }
        });
        // A finished item stays finished: a turn that changed nothing after a reopening ends it merged, back in its
        // final step, and nothing that follows a turn runs on it.
        let listens = self.task(task_id).ok().is_some_and(|t| {
            t.state != "merged"
                && self
                    .version(&t.workflow_sha)
                    .ok()
                    .and_then(|p| step_of(&p, &t.step).cloned())
                    .is_some_and(|s| {
                        s["on"]["turn_end"]
                            .as_array()
                            .is_some_and(|a| !a.is_empty())
                    })
        });
        let turn = self.turn(turn_id).ok();
        let state = turn.as_ref().map_or("", |t| t.state.as_str());
        if let Some(turn) = turn.as_ref().filter(|t| t.state == "done") {
            self.flow_keep_note(task_id, turn, said);
        }
        if listens && state != "done" {
            self.flow_stuck(
                task_id,
                &format!(
                    "the agent's turn did not finish ({}), so what the step says follows a turn was not carried out",
                    clip_ends(turn.as_ref().map(|t| t.outcome.as_str()).filter(|o| !o.is_empty()).unwrap_or(state), 300)
                ),
            );
        } else if listens {
            let mut chain = Chain::new(Cause::event(format!("turn:{turn_id}"), "turn_end"));
            chain.reported = Some(outcome_of_message(said));
            // The commit the outcome is about: where the turn left the task's branch. It is followed only
            // while the branch is still there when the outcome is read.
            let (head_start, head_end, commit_sha) = match &turn {
                Some(t) => (
                    t.head_start.as_str(),
                    t.head_end.as_str(),
                    t.commit_sha.as_str(),
                ),
                None => ("", "", ""),
            };
            let wt = self
                .task(task_id)
                .ok()
                .map(|t| PathBuf::from(t.worktree))
                .unwrap_or_default();
            match commit_of_turn(
                head_start,
                head_end,
                commit_sha,
                worktree::parent(&wt, head_end).as_deref(),
            ) {
                Ok(head) => chain.about = Some((head, "the agent")),
                Err(why) => {
                    chain.stale = Some(format!(
                        "the work changed after the agent looked at it: {why}"
                    ))
                }
            }
            self.flow_chain(task_id, "turn_end", chain);
        }
        self.flow_done(claim);
    }

    /// What the agent said at the end of a turn, without its outcome line, is kept as the item's note: the step
    /// it was said in, who said it, the turn and the commit the turn ended on. It is shown with the item and
    /// given to the agent of a step that says `show: [last_message]`, so one agent's findings reach the next
    /// with no file in the work to carry them. The record has that it was kept, and its hash.
    pub(super) fn flow_keep_note(&self, task_id: i64, turn: &rows::Turn, said: &str) {
        let Ok(task) = self.task(task_id) else {
            return;
        };
        let text = clip(&message_without_outcome(said), MAX_NOTE);
        let step_id = task.step.clone();
        let step_name = self
            .version(&task.workflow_sha)
            .ok()
            .and_then(|p| {
                step_of(&p, &step_id).and_then(|s| s["name"].as_str().map(str::to_string))
            })
            .unwrap_or_else(|| step_id.clone());
        let note = json!({
            "step": step_id, "step_name": step_name, "agent": task.agent_name, "turn": turn.id,
            "head": turn.head_end, "text": text, "ts": now(),
        });
        self.note(
            task_id,
            &actor_of(&self.org_of_task(task_id), &task.workflow),
            "workflow.note",
            json!({"step": note["step"], "turn": note["turn"], "head": note["head"], "agent": note["agent"],
                "chars": text.chars().count(), "text_sha256": ledger::hex::sha256_hex(&text),
                "principal": format!("turn:{}", note["turn"])}),
        );
        self.flow_keep(task_id, "note", &note);
    }
}
