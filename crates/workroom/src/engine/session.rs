//! A session: the answers to what its agent asks, and the fence it runs behind.

use super::*;
use crate::keys;

impl Engine {
    pub fn answer(self: &Arc<Self>, perm_id: i64, body: &Value) -> R<Value> {
        let decision = body["decision"].as_str().unwrap_or("");
        if !["allow", "allow_always", "deny"].contains(&decision) {
            return Err(no(400, "decision is allow, allow_always or deny"));
        }
        let p = self.row("permissions", perm_id)?;
        if p["state"] != "pending" {
            // The same answer again (a double tap, or the same card open in two places) is taken once, quietly.
            let was = p["state"].as_str().unwrap_or("closed");
            if (was == "allowed" && decision != "deny") || (was == "denied" && decision == "deny") {
                return Ok(json!({"ok": true, "already": true}));
            }
            return Err(no(
                409,
                format!("this request was {was} already, before this answer came"),
            ));
        }
        let (sid, task_id) = (
            p["session_id"].as_i64().unwrap_or(0),
            p["task_id"].as_i64().unwrap_or(0),
        );
        let tool = p["tool"].as_str().unwrap_or("").to_string();
        // An "always allow" holds for the rest of the task, or for every task of its project; on a command, it may
        // hold only for commands that start with the words given, which this command must itself start with.
        // A question, a plan to start work on and an ACP agent's change of mode are answered one at a time.
        let always = decision == "allow_always"
            && ![rules::QUESTION_TOOL, rules::PLAN_TOOL, rules::MODE_TOOL].contains(&tool.as_str());
        let scope = body["scope"].as_str().unwrap_or("task");
        if !["task", "project"].contains(&scope) {
            return Err(no(400, "scope is task or project"));
        }
        if always {
            let asked = p["asked_ts"].as_i64().unwrap_or(0);
            if let Some(id) = self.tool_changed_since(&tool, task_id, asked)? {
                return Err(no(
                    409,
                    format!(
                        "the tool {id} was changed since this was asked, so it is not allowed always for what it is \
                         now: allow it once, or deny it"
                    ),
                ));
            }
        }
        let prefix = body["prefix"]
            .as_str()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if always && !prefix.is_empty() {
            if !rules::runs_command(&tool) {
                return Err(no(
                    400,
                    "only a command can be allowed by the words it starts with",
                ));
            }
            if prefix.chars().count() > 200 {
                return Err(no(400, "the words to allow are at most 200 characters"));
            }
            // Words that end at a program that runs any code it is handed, or reach its code given on the line
            // (`bash -lc`, `sudo bash`, `env python3`), would let every script and every line of code through. The
            // same rule as the words offered (`rules::runs_whatever`).
            if rules::runs_whatever(&prefix) {
                return Err(no(
                    400,
                    format!(
                        "\"{prefix}\" runs any code it is given, so it would allow everything: name the script or \
                         module it runs (\"python3 -m unittest\", \"bash scripts/check.sh\"), or allow this once"
                    ),
                ));
            }
            let input = p["input"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or(Value::Null);
            let command = rules::command_of(&tool, &input).unwrap_or_default();
            // One command starts with the words; on a line of several (pipes, `;`, `&&`, `||`), one of them does.
            if !rules::starts_with(&command, &prefix) && !rules::names(&command, &prefix) {
                return Err(no(
                    400,
                    if rules::is_simple(&command) {
                        format!("this command does not start with \"{prefix}\"")
                    } else if agent::reading::parts(&command).is_some() {
                        format!("no command in this line starts with \"{prefix}\"")
                    } else {
                        "this line has something no words it starts with can cover (a variable, a command inside \
                         it, output to a file, or the like): allow it once, or every command"
                            .to_string()
                    },
                ));
            }
        }
        let (scope, prefix) = if always {
            (scope, prefix)
        } else {
            ("", String::new())
        };
        let gone = || no(409, "the agent is not waiting for this any more");
        let live = lock(&self.live).get(&sid).cloned().ok_or_else(gone)?;
        let message = body["message"].as_str().unwrap_or("").trim().to_string();
        let answers = body["answers"].as_object().cloned().unwrap_or_default();
        // What goes to the program's input; nothing for a question asked with Workroom's own tool, whose waiting call
        // is handed the answer.
        let sent = {
            let mut turn = lock(&live.turn);
            let h = turn.as_mut().ok_or_else(gone)?;
            let response = match h.pending.get(&perm_id).cloned().ok_or_else(gone)? {
                Pending::Claude {
                    request_id,
                    mut input,
                } => {
                    if decision == "deny" {
                        let text = if message.is_empty() {
                            "The person declined this.".to_string()
                        } else {
                            message.clone()
                        };
                        deny_response(&request_id, &text)
                    } else {
                        if tool == rules::QUESTION_TOOL {
                            if answers.is_empty() {
                                return Err(no(400, "a question needs an answer"));
                            }
                            input["answers"] = Value::Object(answers.clone());
                        }
                        // Before the answer goes: the agent's next request, a change to a file, may come at once.
                        if tool == rules::PLAN_TOOL {
                            live.plan_approved.store(true, Ordering::SeqCst);
                        }
                        allow_response(&request_id, input)
                    }
                }
                // ACP version 1 has no place for a message with a refusal: the agent learns only that it was refused.
                Pending::Acp { id, options } => acp::answer(&id, &options, decision != "deny"),
                Pending::Workroom { to } => {
                    let handed = if decision == "deny" {
                        json!({"declined": if message.is_empty() { "The person declined to answer." } else { message.as_str() }})
                    } else if answers.is_empty() {
                        return Err(no(400, "a question needs an answer"));
                    } else {
                        json!({"answers": answers})
                    };
                    // The call stopped waiting a moment ago: nobody is there to take it.
                    let taken = to.try_send(handed).is_ok();
                    h.pending.remove(&perm_id);
                    if !taken {
                        return Err(gone());
                    }
                    Value::Null
                }
            };
            // Taken out under the lock: a second answer to the same request finds nothing to answer.
            h.pending.remove(&perm_id);
            (!response.is_null()).then(|| (response.to_string(), h.stdin.clone()))
        };
        // ACP has no place for the person's words with a refusal (above): they go to the agent as the person's next
        // message instead, waiting in the box like one written while the turn runs, so the agent hears them. Put in
        // the box before the no goes: an agent that ends its turn on the no at once finds them waiting.
        let acp_note = decision == "deny" && !message.is_empty() && tool.starts_with("acp:");
        if acp_note {
            self.refusal_note_next(task_id, &p, &message);
        }
        if let Some((line, stdin)) = &sent {
            write_line(stdin, line).map_err(|e| {
                no(
                    500,
                    format!("the answer could not be sent to the agent: {e}"),
                )
            })?;
        }
        let line = sent.map(|(line, _)| line);
        let state = if decision == "deny" {
            "denied"
        } else {
            "allowed"
        };
        let stored =
            json!({"decision": decision, "message": message, "answers": answers}).to_string();
        self.db(|c| {
            if scope == "task" {
                db::exec(c, "INSERT INTO rules (task_id, tool, prefix, created_ts) VALUES (?1, ?2, ?3, ?4)", params![task_id, tool, prefix, now()])?;
            } else if scope == "project" {
                db::exec(
                    c,
                    "INSERT INTO project_rules (project_id, tool, prefix, created_ts) \
                     SELECT project_id, ?2, ?3, ?4 FROM tasks WHERE id = ?1 AND NOT EXISTS \
                     (SELECT 1 FROM project_rules r WHERE r.project_id = tasks.project_id AND r.tool = ?2 AND r.prefix = ?3)",
                    params![task_id, tool, prefix, now()],
                )?;
            }
            db::exec(
                c,
                "UPDATE permissions SET state = ?1, answer = ?2, answered_ts = ?3 WHERE id = ?4",
                params![state, stored, now(), perm_id],
            )?;
            match &line {
                Some(line) => db::exec(
                    c,
                    "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, ?2, ?3, 'out', ?4)",
                    params![now(), sid, p["turn_id"].as_i64().unwrap_or(0), line],
                ),
                None => Ok(0),
            }
        })?;
        self.emit(
            task_id,
            sid,
            "answer",
            json!({"permission_id": perm_id, "tool": tool, "decision": decision, "message": message, "answers": answers, "by": "person",
                "scope": scope, "prefix": prefix, "goes_next": acp_note}),
        );
        self.rec(
            "person",
            "permission.answer",
            &subject(task_id),
            json!({"permission": perm_id, "tool": tool, "decision": decision, "message": clip(&message, 1000), "answers": answers,
                "scope": scope, "prefix": prefix}),
        )
        .map_err(|e| no(500, e))?;
        if tool == rules::PLAN_TOOL && decision != "deny" {
            if self.turn_reads(p["turn_id"].as_i64().unwrap_or(0)) {
                self.plan_in_reading_turn(task_id);
            } else {
                self.leave_plan_mode(task_id)?;
            }
        }
        Ok(json!({"ok": true}))
    }

    /// The person said no to an ACP agent's request and wrote why. ACP version 1 carries no words with a refusal, so
    /// the agent would only learn that it was refused: the words go as the person's next message, after the turn,
    /// naming the request they are about. A turn that has ended meanwhile is followed at once.
    fn refusal_note_next(self: &Arc<Self>, task_id: i64, asked: &Value, message: &str) {
        let input = asked["input"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or(Value::Null);
        let tool = asked["tool"].as_str().unwrap_or("");
        // The command or path it asked for, as the agent gave it (Antigravity CLI says `CommandLine` and `Path`).
        let what = rules::command_of(tool, &input)
            .or_else(|| {
                ["CommandLine", "command", "Path", "path", "title"]
                    .iter()
                    .find_map(|k| input[*k].as_str().filter(|s| !s.trim().is_empty()))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| tool.trim_start_matches("acp:").to_string());
        let what = clip(what.trim(), 300);
        let text = format!("About the request I said no to ({what}): {message}");
        if let Err(e) = self.prompt_or_queue(task_id, &json!({ "text": text })) {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("Your words with the no could not wait for the agent: {}. Send them as a message.", e.text),
                    "error": true, "text_back": message}),
            );
        }
    }

    /// Whether the turn only reads the work (`access: read` on the task's step when it started).
    fn turn_reads(&self, turn_id: i64) -> bool {
        self.turn(turn_id).is_ok_and(|t| t.read_only != 0)
    }

    /// The person let an agent go on from its plan in a turn that only reads. That turn changes no file, whatever
    /// mode the task is in, so nothing is switched to let it: the agent goes on reading, and the task keeps its mode
    /// for the next step that writes. The conversation says so, not that edits now follow the rules.
    fn plan_in_reading_turn(&self, task_id: i64) {
        let kept = if self.task(task_id).is_ok_and(|t| t.mode == "plan") {
            " The task stays in plan mode for the next step that changes the work."
        } else {
            ""
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You let the agent go on. This step only reads the work, so it changes no file here: it reads and reports what it found.{kept}"),
                "config": true}),
        );
    }

    /// The person approved the agent's plan: a task in plan mode leaves it, for the mode that asks before edits, as
    /// the agent program itself does. Its next turns start out of plan mode; the turn that runs no longer refuses
    /// changes for it (`Live::plan_approved`), and each goes to the rules and grants.
    fn leave_plan_mode(&self, task_id: i64) -> R<()> {
        let task = self.task(task_id)?;
        if task.mode != "plan" {
            return Ok(());
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET mode = 'ask' WHERE id = ?1",
                params![task_id],
            )
        })?;
        self.rec(
            "person",
            "task.config",
            &subject(task_id),
            json!({"mode": {"from": "plan", "to": "ask"}, "why": "the person approved the agent's plan"}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": "You approved the plan, so the task left plan mode: the mode is now asks before edits, and each change follows your rules for edits.",
                "config": true}),
        );
        Ok(())
    }

    /// Take back an "always allow" given for a project. Requests it covered ask again from the next one on.
    pub fn remove_project_rule(&self, project_id: i64, rule_id: i64) -> R<Value> {
        let rule = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM project_rules WHERE id = ?1 AND project_id = ?2",
                    params![rule_id, project_id],
                )
            })?
            .ok_or_else(|| no(404, "this project has no such rule"))?;
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM project_rules WHERE id = ?1",
                params![rule_id],
            )
        })?;
        self.rec(
            "person",
            "project.rule_removed",
            &format!("project/{project_id}"),
            json!({"project": project_id, "tool": rule["tool"], "prefix": rule["prefix"]}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        Ok(json!({"ok": true}))
    }

    // ------------------------------------------------------------------ a session's fence

    /// The session's fence, made on first use in this process: a private folder, the work copy handed in from the
    /// worktree, the agent's own settings folder, and the proxy that is its only way to the network.
    ///
    /// With `read_only` the work copy is shown read-only inside the fence, for a turn of a step that only reads
    /// (`access: read`). Such a sandbox is made anew for each turn, from the worktree as it is then, and is never
    /// the one a turn that writes runs in: the two differ in what they are made of, so one is ended before the
    /// other is made.
    pub(super) fn live_for(&self, sid: i64, task: &Value, read_only: bool) -> R<Arc<Live>> {
        // The agent chosen for the task, with the project's own network list, tool folders and folders shown, when it
        // has them.
        let agent = self.task_agent(task["id"].as_i64().unwrap_or(0))?;
        // Workroom's own server (`messages/`): its message tools, and `ask_user` for an agent with no question tool
        // of its own (`asking.rs`). Reached through the sandbox's proxy, so the sandbox has the proxy when it is
        // given, with no place on its list if the agent has none.
        let task_id = task["id"].as_i64().unwrap_or(0);
        let messages = self.workroom_server_for(task_id);
        let (with_messages, with_ask) = (self.messaging_for(task_id), self.asks_here(task_id));
        let mut built_for = if read_only {
            format!("{} with the work read-only", fence_of(&agent))
        } else {
            fence_of(&agent)
        };
        if with_messages {
            built_for.push_str(" with messages");
        }
        if with_ask {
            built_for.push_str(" with questions");
        }
        let kept = lock(&self.live).get(&sid).cloned();
        if let Some(live) = kept {
            let at = task["worktree"]
                .as_str()
                .filter(|w| !w.is_empty())
                .and_then(|w| worktree::head(Path::new(w)).ok())
                .unwrap_or_default();
            if live.built_for == built_for && !read_only && *lock(&live.handed_from) == at {
                return Ok(live);
            }
            // The settings changed what this sandbox is made of since it was made (the program, its network, its
            // folders), or the task's branch moved to a commit its work copy does not hold (a commit by hand in the
            // worktree): it ends between turns, as a restart would end it, and the new one is made below. A turn
            // never runs here (the caller starts no turn in a session that has one), so nothing is cut off.
            let pending = self.row("sessions", sid)?["work_pending"] != "";
            self.drop_live(sid, !pending);
        }
        let task_id = task["id"].as_i64().unwrap_or(0);
        let fail = |what: &str, e: String| no(500, format!("{what}: {e}"));
        if let Some(why) = agent.program_problem() {
            return Err(no(409, why));
        }
        // A model server's address that is this page: the page answers the agent's own requests, so it is never one.
        if let Some(server) = &agent.server {
            if self.is_this_page(&server.host, server.port) {
                return Err(no(
                    409,
                    format!(
                        "the account's base_url names Workroom's own page ({}:{}): an agent must not reach the page that \
                         answers its requests. Point base_url at the model server's own port.",
                        server.host, server.port
                    ),
                ));
            }
        }
        // A place on the network list that is this page: the same, for the list the person wrote. (The proxy itself
        // joins no other listed name to this machine: `proxy::is_inner`.)
        if let Some((host, port)) = agent
            .egress
            .iter()
            .find(|(host, port)| self.is_this_page(host, *port))
        {
            return Err(no(
                409,
                format!(
                    "the network list names Workroom's own page ({host}:{port}): an agent must not reach the page \
                     that answers its requests. Take it out of agent.egress."
                ),
            ));
        }
        // A key account: its key is there and is for the place the account names now, and TLS can be checked,
        // before anything is made. The key itself is not kept here: the proxy asks for it at each connection.
        let keyed = match agent.server.as_ref().and_then(keys::Bound::of) {
            Some(bound) => {
                keys::for_place(&self.home, &agent.id, &bound).map_err(|why| no(409, why))?;
                let more = keys::extra_roots();
                let (tls, _) = proxy::tls_config(more.as_deref()).map_err(|why| {
                    no(
                        409,
                        format!("no TLS connection can be checked, so the key is not sent: {why}"),
                    )
                })?;
                let (home, id, place) = (self.home.clone(), agent.id.clone(), bound.clone());
                let header = agent.server.as_ref().and_then(|s| s.key.clone());
                Some(proxy::Keyed {
                    host: bound.host.clone(),
                    port: bound.port,
                    header: bound.header.clone(),
                    value: Arc::new(move || {
                        let key = keys::for_place(&home, &id, &place)?;
                        Ok(header.as_ref().map_or(key.clone(), |h| h.value(&key)))
                    }),
                    tls: Some(tls),
                })
            }
            None => None,
        };
        let dir = self.home.join("sessions").join(format!("s{sid}"));
        let pending = self.row("sessions", sid)?["work_pending"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if dir.exists() && !pending.is_empty() {
            // The last attempt to bring this session's work out failed, so the folder holds the only copy of it.
            // It is set aside, whole, and the session gets a new folder.
            let aside = self
                .home
                .join("sessions")
                .join(format!("s{sid}-kept-{}", now()));
            std::fs::rename(&dir, &aside).map_err(|e| {
                fail(
                    "the session folder with work still in it cannot be set aside",
                    e.to_string(),
                )
            })?;
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE sessions SET work_pending = '' WHERE id = ?1",
                    params![sid],
                )
            });
            let shown = aside.join("work").to_string_lossy().into_owned();
            self.emit(task_id, sid, "note", json!({"text": format!("Work that could not be brought out of the sandbox earlier ({pending}) is kept in {shown}. The new sandbox starts from the task's worktree."), "error": true}));
            self.note(task_id, "workroom", "work.problem", json!({"session": sid, "what": "kept aside", "folder": shown, "why": clip(&pending, 600)}));
        } else if dir.exists() {
            let top = fence::sys::open_dir_readable(&dir)
                .map_err(|e| fail("the session folder cannot be opened", e.to_string()))?;
            fence::remove::empty_dir(&top)
                .map_err(|e| fail("the old session folder cannot be emptied", e.to_string()))?;
        }
        crate::fsutil::private_dir(&dir).map_err(|e| no(500, e))?;
        let login = self.home.join("login").join(format!("s{sid}"));
        crate::fsutil::private_dir(&login).map_err(|e| no(500, e))?;
        self.keep_login_link(&login, &agent);
        let claude = agent.protocol() == Protocol::ClaudeStream;

        let mut start = Start::new(Backend::Bwrap, &agent.id, &dir, &self.cfg.fence_bin);
        start.login_dir = Some(login.clone());
        start.work_read_only = read_only;
        // A way out is needed for a place on the network list, and for a local-model account's own server. An ACP
        // agent's remote tools need one too: their places are held back from the list until the program says at
        // `initialize` that it takes remote servers (`acp.rs`), and opened on this proxy only then.
        let held = agent.held_places();
        let net =
            !agent.egress.is_empty() || agent.server.is_some() || messages || !held.is_empty();
        start.relay = net;
        start.socat_bridge = net;
        // The bridge's second port only for the message tools, which are reached on it: without them a program of
        // the agent's own may listen on 127.0.0.1:8081.
        start.workroom_port = messages;
        start.ro_binds.extend(agent.program_binds());
        // The sign-in is shown through a folder of Workroom's (`entry::SignInShown`). An agent other than Claude Code
        // has no wall of its own, so for it the file is there only until its conversation is open. Claude Code's stays
        // for the turn, behind its wall, and a renewed sign-in replaces it while the turn runs. Where a folder cannot
        // be used, the file itself is shown for the whole turn, and the sandbox's description says so.
        let mut sign_in = None;
        let mut not_taken_out = None;
        if let Some(file) = agent.login_file.as_ref().filter(|f| f.exists()) {
            let shown_dir = self.home.join("sign-in").join(format!("s{sid}"));
            match crate::fsutil::private_dir(&shown_dir)
                .and_then(|()| entry::SignInShown::try_new(file, &shown_dir))
            {
                Ok(shown) => sign_in = Some(shown),
                Err(why) => not_taken_out = Some(why),
            }
            match &sign_in {
                Some(shown) => start.ro_binds.push((
                    shown.dir().to_string_lossy().into_owned(),
                    entry::FENCED_LOGIN_DIR.to_string(),
                )),
                None => start.ro_binds.push((
                    file.to_string_lossy().into_owned(),
                    entry::FENCED_LOGIN_FILE.to_string(),
                )),
            }
        }
        // The wall, for Claude Code. Its settings go in before the operator's extra binds: of two binds at one place
        // the later wins, and the record says when that happened.
        if claude {
            start.ro_binds.push((
                self.home.join("wall").to_string_lossy().into_owned(),
                wall::FENCED_SETTINGS_DIR.to_string(),
            ));
            start.ro_binds.push((
                self.cfg.program_bin.to_string_lossy().into_owned(),
                wall::FENCED_WORKROOM.to_string(),
            ));
        }
        // A real folder only: a link there would show whatever it leads to.
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        // The system's certificate list, for an agent program that reads it (Claude Code carries its own).
        if !claude {
            start.ro_binds.extend(entry::cert_binds());
        }
        let tools = agent.tool_binds();
        start.ro_binds.extend(tools.iter().cloned());
        // The task's tools (MCP servers): a program's file where the fence does not show it already, and for
        // Claude Code the list of exactly these servers, in a folder of Workroom's that the sandbox cannot write.
        start.ro_binds.extend(agent.mcp_binds());
        if claude && (!agent.mcp.is_empty() || messages) {
            let shown = self.home.join("mcp").join(format!("s{sid}"));
            let list = agent::mcp::claude_config(&agent.mcp, messages).to_string();
            crate::fsutil::private_dir(&shown)
                .and_then(|()| {
                    std::fs::write(shown.join("servers.json"), list)
                        .map_err(|e| format!("cannot write {}: {e}", shown.display()))
                })
                .map_err(|e| fail("the list of the agent's tools could not be written", e))?;
            start.ro_binds.push((
                shown.to_string_lossy().into_owned(),
                entry::FENCED_MCP_DIR.to_string(),
            ));
        }
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        let wall_lines = if claude {
            let mut lines = wall::lines(wall::replaced_by(&agent.extra_ro));
            if sign_in.is_some() {
                lines.push("sign-in: shown from Workroom's data folder; when another Claude session renews it during a turn, the agent is shown the new one".into());
            } else if let Some(why) = &not_taken_out {
                lines.push(format!("sign-in: the file itself is shown, so a renewal by another Claude session during a turn ends the turn's sign-in, and Workroom starts the turn again once ({why})"));
            }
            lines
        } else {
            acp_wall_lines(
                agent.kind.name(),
                agent.login_file.is_some(),
                sign_in.is_some(),
                not_taken_out.as_deref(),
                wall::replaced_by_at(&agent.extra_ro, entry::FENCED_LOGIN_DIR),
                ptrace_scope().as_deref(),
            )
        };
        // Hermes Agent: its managed settings, which win over any it writes for itself, from a folder of Workroom's that
        // the sandbox cannot write (`agent::hermes`), and a folder of its own for the state of its install.
        let hermes_state = login.join(".hermes-install-state");
        if agent.hermes.is_some() {
            let managed = self.home.join("hermes").join(format!("s{sid}"));
            let base_url = match &agent.server {
                Some(server) if server.bridged() => fence::bwrap::SANDBOX_PROXY_URL.to_string(),
                Some(server) => server.base_url(),
                None => String::new(),
            };
            let text = match &agent.server {
                Some(server) => agent::hermes::managed_config(server, &base_url),
                None => {
                    return Err(no(
                        409,
                        "Hermes Agent runs only as an account with a model server of your own",
                    ))
                }
            };
            crate::fsutil::private_dir(&managed)
                .and_then(|()| {
                    std::fs::write(managed.join("config.yaml"), text)
                        .map_err(|e| format!("cannot write {}: {e}", managed.display()))
                })
                .map_err(|e| fail("Hermes Agent's settings could not be written", e))?;
            start.ro_binds.push((
                managed.to_string_lossy().into_owned(),
                agent::hermes::FENCED_MANAGED_DIR.to_string(),
            ));
            // In the folder the agent writes: made without following a link it may have left in its place.
            login_folder(&login, ".hermes-install-state", true)
                .map_err(|e| no(500, format!("cannot make {}: {e}", hermes_state.display())))?;
        }
        let mut env = BTreeMap::new();
        // The agent's own folder: Claude Code's settings folder, or another program's home folder. It is kept with
        // the session, so a conversation can be resumed in the next turn.
        let own = if claude { "CLAUDE_CONFIG_DIR" } else { "HOME" };
        env.insert(own.to_string(), login.to_string_lossy().into_owned());
        for (name, value) in agent.kind.env() {
            env.insert(name.to_string(), value.to_string());
        }
        if !claude {
            // This program's home folder is its own (above), not the sandbox's, where a read-only bind of a tool's
            // packages is put (`/tmp/home/.cargo/registry`): such a tool is told the place with its own variable.
            for (name, value) in crate::sandbox_tools::tool_homes(&agent.extra_ro) {
                env.insert(name.to_string(), value);
            }
        }
        if agent.hermes.is_some() {
            // Its own folder in the session's, its managed settings where the sandbox shows them, and the folder a
            // sandbox launcher names for its install's state: Hermes then runs on the Python it was given and
            // repairs, updates and builds nothing.
            env.insert(
                "HERMES_HOME".into(),
                login.join(".hermes").to_string_lossy().into_owned(),
            );
            env.insert(
                "HERMES_MANAGED_DIR".into(),
                agent::hermes::FENCED_MANAGED_DIR.into(),
            );
            env.insert(
                "HERMES_INSTALL_STATE_DIR".into(),
                hermes_state.to_string_lossy().into_owned(),
            );
        }
        // Not CLAUDE_CODE_SUBPROCESS_ENV_SCRUB: with it the program (2.1.339) puts empty .env, package.json and lock
        // files into every work folder and commands cannot change them. There is no
        // credential in this environment to remove.
        // The task's repository, read-only (`worktree::view`): its folder and the repository's objects are shown at
        // their own paths, and `GIT_DIR` names the view, so git in the sandbox (the agent's commands, and the
        // program's own calls) reads the repository Workroom laid out and no other. A quick chat gets none: its
        // repository holds every other chat. Where the objects cannot be found, `GIT_DIR` points nowhere, as before.
        let git_view = self.git_view_place(task_id, sid);
        match &git_view {
            Some((view, objects)) => {
                crate::fsutil::private_dir(view).map_err(|e| no(500, e))?;
                for p in [view, objects] {
                    let p = p.to_string_lossy().into_owned();
                    start.ro_binds.push((p.clone(), p));
                }
                env.insert("GIT_DIR".into(), view.to_string_lossy().into_owned());
            }
            None => {
                env.insert("GIT_DIR".into(), wall::NO_GIT_DIR.into());
            }
        }
        if let Some(path) = agent.fenced_path() {
            env.insert("PATH".into(), path);
        }
        if !agent.egress.is_empty() || !held.is_empty() {
            for name in ["HTTPS_PROXY", "https_proxy"] {
                env.insert(
                    name.to_string(),
                    fence::bwrap::SANDBOX_PROXY_URL.to_string(),
                );
            }
        }
        // A local-model account: the program is pointed at the person's own server, with a placeholder for a token.
        // These variables are set for such an account only. An account with a sign-in is never given a base
        // address, a token or a key: Claude Code would prefer them to its sign-in.
        if let Some(server) = agent.server.as_ref().filter(|_| claude) {
            for (name, value) in server.env(fence::bwrap::SANDBOX_PROXY_URL) {
                env.insert(name.to_string(), value);
            }
        }
        // Hermes is told its server in its managed settings; for one behind the bridge it speaks to the bridge itself,
        // never through a proxy, which refuses a request that names a place.
        if let Some(server) = agent
            .server
            .as_ref()
            .filter(|s| agent.hermes.is_some() && s.bridged())
        {
            for (name, value) in server.env(fence::bwrap::SANDBOX_PROXY_URL) {
                if name.contains("PROXY") || name.contains("proxy") {
                    env.insert(name.to_string(), value);
                }
            }
        }
        // The message tools are reached on the bridge's second port itself, never through a proxy: a program that
        // would send `http://` there through one is told not to, for that one address.
        if messages {
            for name in ["NO_PROXY", "no_proxy"] {
                let have = env.get(name).cloned().unwrap_or_default();
                env.insert(name.to_string(), no_proxy_with_messages(&have));
            }
        }
        start.env = env;
        let scoped = std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists();
        if scoped {
            start.scope = Some(Scope {
                unit: None,
                memory_max: "4G".to_string(),
                tasks_max: 512,
                extra_props: Vec::new(),
            });
        }
        start.now = now();
        let mut fence = Session::start(start)
            .map_err(|e| fail("the sandbox could not be made", e.to_string()))?;
        // The commit the copy is made of, read before it is made: a commit made by hand while it is made is not
        // one the agent is said to start from.
        let worktree_dir = Path::new(task["worktree"].as_str().unwrap_or(""));
        let handed_from = worktree::head(worktree_dir).unwrap_or_default();
        let handed = fence.hand_in(worktree_dir).map_err(|e| {
            fail(
                "the worktree could not be handed to the sandbox",
                e.to_string(),
            )
        })?;
        let egress = if net {
            let sock = fence
                .sock_dir()
                .ok_or_else(|| no(500, "the sandbox has no socket folder"))?
                .join("relay.sock");
            // The place with a key is reached by the proxy's own TLS, with the key's header set there. The proxy's own
            // path is answered by Workroom's message tools, as this session's agent.
            let server = match keyed {
                Some(_) => None,
                None => agent.server.as_ref().and_then(|s| s.joined()),
            };
            let local = messages.then(|| self.messages_local(sid));
            let started = Proxy::start_local(&sock, agent.egress.clone(), server, keyed, local);
            Some(started.map_err(|e| fail("the network proxy could not start", e.to_string()))?)
        } else {
            None
        };
        let mut lines = fence.describe().map(|d| d.lines).unwrap_or_default();
        lines.extend(wall_lines.iter().cloned());
        lines.push(match &git_view {
            Some((view, _)) => format!(
                "git: the task's repository, read-only at {} (GIT_DIR): its branches, history and an index of the \
                 commit the work copy holds, brought up to date before each turn; git status, diff and log work there, \
                 and nothing in it can be changed. Workroom commits the work, as before",
                view.display()
            ),
            None => "git: none in this sandbox (a quick chat, or a repository whose objects were not found)".into(),
        });
        let tools: Vec<String> = tools
            .iter()
            .map(|(src, dst)| format!("tools: {src}, read-only at {dst}"))
            .collect();
        lines.extend(tools.iter().cloned());
        let mcp: Vec<String> = agent
            .mcp
            .iter()
            .map(|m| match (&m.server.transport, &m.bind) {
                (agent::mcp::Transport::Http { url, host, port }, _)
                    if held.contains(&(host.clone(), *port)) =>
                {
                    format!(
                        "tool (MCP server) {}: the remote server {url}; {host}:{port} is opened for it only once the \
                         agent program says it takes remote tools",
                        m.server.id
                    )
                }
                (agent::mcp::Transport::Http { url, host, port }, _) => format!(
                    "tool (MCP server) {}: the remote server {url}; {host}:{port} is on this task's network list for it",
                    m.server.id
                ),
                (_, Some((src, dst))) => format!(
                    "tool (MCP server) {}: the program {src}, read-only at {dst}, run inside this sandbox",
                    m.server.id
                ),
                (_, None) => format!(
                    "tool (MCP server) {}: the program {}, run inside this sandbox",
                    m.server.id, m.command
                ),
            })
            .collect();
        lines.extend(mcp.iter().cloned());
        if with_messages {
            lines.push(format!(
                "messages: Workroom's own tools (list_peers, send_message, read_messages) at {}, answered by Workroom \
                 through this sandbox's proxy, which reaches no other place for them",
                agent::mcp::WORKROOM_URL
            ));
        }
        if with_ask {
            lines.push(format!(
                "questions: Workroom's own tool ask_user at {}, which shows the agent's question to you and gives it \
                 your answer, answered by Workroom through this sandbox's proxy",
                agent::mcp::WORKROOM_URL
            ));
        }
        let network = agent.reaches();
        match &agent.server {
            Some(server) if server.key.is_some() => lines.push(format!(
                "key: this agent reaches only {}, through Workroom's proxy, which adds your key outside the \
                 sandbox (header {}); the sandbox holds a placeholder and no sign-in",
                server.base_url(),
                server.key.as_ref().map_or("", |k| k.header.as_str())
            )),
            Some(server) => lines.push(format!(
                "model: {} on your own server {}, the only place this agent reaches; no sign-in is shown to it",
                server.model,
                server.base_url()
            )),
            None => {}
        }
        let left_out: Vec<Value> = handed
            .left_out
            .iter()
            .map(|(p, why)| json!([p, why]))
            .collect();
        self.emit(
            task_id,
            sid,
            "note",
            json!({
                "text": format!("Sandbox ready ({}). {} files handed in. Network: {}.", Backend::Bwrap.label(), handed.files,
                    if network.is_empty() { "none".to_string() } else { format!("only {}", network.join(", ")) }),
                "lines": lines,
            }),
        );
        self.note(
            task_id,
            "workroom",
            "session.sandbox",
            json!({
                "session": sid, "backend": Backend::Bwrap.label(), "scope": scoped, "network": network,
                "work": if read_only { "read-only" } else { "writable" },
                "model_server": agent.server.as_ref().map(|s| match &s.key {
                    // That a key is added, and in which header. Nothing of the key.
                    Some(key) => json!({"address": s.base_url(), "model": s.model, "key_header": key.header,
                        "key": "added by the proxy, outside the sandbox"}),
                    None => match s.context_tokens {
                        Some(tokens) => json!({"address": s.base_url(), "model": s.model, "context_tokens": tokens.get()}),
                        None => json!({"address": s.base_url(), "model": s.model}),
                    },
                }),
                "sign_in": match (&agent.login_file, &sign_in) {
                    (None, _) => "none",
                    (Some(_), Some(_)) => "the agent program's own sign-in file, shown read-only until its conversation is open",
                    (Some(_), None) => "the agent program's own sign-in file, bound read-only",
                },
                "handed_in": {"files": handed.files, "dirs": handed.dirs, "bytes": handed.bytes, "left_out": left_out},
                "fence": lines, "wall": wall_lines, "tools": tools,
                "mcp": agent.mcp.iter().map(|m| m.server.json()).collect::<Vec<_>>(),
                "messages": messages,
            }),
        );
        let live = Arc::new(Live {
            fence: Mutex::new(fence),
            egress,
            turn: Mutex::new(None),
            stop_asked: AtomicBool::new(false),
            lingered: AtomicBool::new(false),
            plan_approved: AtomicBool::new(false),
            steerable: Mutex::new(None),
            sign_in,
            built_for,
            held: agent.held_places(),
            handed_from: Mutex::new(handed_from),
            warm: Mutex::new(None),
            may_park: AtomicI64::new(0),
            park: AtomicI64::new(0),
        });
        lock(&self.live).insert(sid, live.clone());
        Ok(live)
    }

    pub(super) fn say_placeholders(&self, task_id: i64, sid: i64, gone: Vec<String>) {
        if !gone.is_empty() {
            self.emit(task_id, sid, "note", json!({"text": format!("{} empty read-only files removed from the sandbox's work folder. They are not yours and not the agent's work: claude's command sandbox puts them over names such as .bashrc while a command runs, and leaves them when it is cut short.", gone.len()), "lines": gone}));
        }
    }

    /// Settings that the account's organisation sent may have put the wall's out of force (`wall::REMOTE_SETTINGS`).
    /// Workroom sees only that the file is there and says so, in the page and in the record.
    pub(super) fn say_remote_settings(&self, task_id: i64, sid: i64) {
        let file = self
            .home
            .join("login")
            .join(format!("s{sid}"))
            .join(wall::REMOTE_SETTINGS);
        if std::fs::symlink_metadata(&file).is_ok() {
            self.emit(task_id, sid, "note", json!({"text": "This Claude account gets settings from its organisation. They can switch the wall off, so do not count on it here: the agent's tools may be able to read the sign-in.", "error": true}));
            self.note(task_id, "workroom", "wall.unsure", json!({"session": sid, "why": "the account's organisation sends settings, which outrank Workroom's"}));
        }
    }

    /// The sign-in is taken out of the sandbox's folder (`entry::SignInShown`). Nothing to take out is fine.
    pub(super) fn sign_in_out(&self, live: &Live) -> Result<(), String> {
        match &live.sign_in {
            Some(shown) => shown.take_out(),
            None => Ok(()),
        }
    }

    /// At the end of a turn, however it ended: the sign-in is taken out, and a failure to is told.
    pub(super) fn take_sign_in_out(&self, live: &Live, ctx: &TurnCtx) {
        if let Err(why) = self.sign_in_out(live) {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("{why}. Remove it by hand from Workroom's data folder (sign-in/s{}).", ctx.sid), "error": true}));
            self.note(
                ctx.task_id,
                "workroom",
                "agent.sign_in_left",
                json!({"session": ctx.sid, "why": clip(&why, 600)}),
            );
        }
    }

    /// The agent's own folder holds a link to where its sign-in file is shown inside the fence, at the place its
    /// program looks. If the agent program put a file of its own there, the file is removed unread and the link is
    /// made again. Nothing on the way there is followed: the folder is the agent's to write, and a link it made on
    /// the way (`.copilot` leading to the person's own `~/.copilot`) is removed, not walked through ([`login_place`]).
    pub(super) fn keep_login_link(&self, login: &Path, agent: &AgentEntry) {
        let Some(name) = agent.login_link().filter(|_| agent.login_file.is_some()) else {
            return;
        };
        let Ok(Some((dir, last))) = login_place(login, name, true) else {
            return;
        };
        let right = fence::sys::readlink_at(&dir, &last)
            .is_ok_and(|to| Path::new(&to) == Path::new(entry::FENCED_LOGIN_FILE));
        if !right {
            let _ = fence::sys::unlink_at(&dir, &last);
            let _ = fence::sys::symlink_at(entry::FENCED_LOGIN_FILE.as_ref(), &dir, &last);
        }
    }

    /// Settings files in the agent's own folder are removed, unused, before each turn. Workroom puts none there, so
    /// one that is there was written from inside the sandbox, and could allow tools without asking. Claude Code does
    /// not load settings files in the work copy at all (it is started with its user settings only).
    ///
    /// Each removal is written to the record. The person is warned only of a file that held something: Antigravity
    /// writes an empty `mcp_config.json` each time it starts, which allows nothing, and a red note before every turn
    /// for it would teach the person to pass over the one that matters ([`holds_nothing`]).
    ///
    /// Says whether a file that held something was removed: a program kept ready since the last turn
    /// (`warm.rs`) may have read it, so it is not kept on.
    pub(super) fn drop_agent_settings(
        &self,
        login: &Path,
        agent: &AgentEntry,
        task_id: i64,
        sid: i64,
    ) -> bool {
        let mut held = false;
        for name in agent.kind.own_settings() {
            // Found and removed without following a link on the way, as for the sign-in's link above.
            let Ok(Some((dir, last))) = login_place(login, name, false) else {
                continue;
            };
            let Ok(Some(meta)) = fence::sys::meta_at(&dir, &last) else {
                continue;
            };
            if meta.kind == fence::sys::Kind::Dir {
                continue;
            }
            // Asked before it is removed, by handle: a link or anything but a plain file is never called empty.
            let empty = holds_nothing(&dir, &last, &meta);
            if fence::sys::unlink_at(&dir, &last).is_err() {
                continue;
            }
            if !empty {
                held = true;
                self.emit(task_id, sid, "note", json!({"text": format!("A settings file the agent had written for itself ({name}) was removed before this turn."), "error": true}));
            }
            self.note(
                task_id,
                "workroom",
                "session.settings_removed",
                json!({"session": sid, "file": name, "empty": empty}),
            );
        }
        held
    }
}

/// The most of a settings file read to see whether it holds anything but white space. One larger holds something.
const BLANK_READ: u64 = 4096;

/// Does the entry `name` of `dir`, which `meta` describes, hold nothing: a plain file of no bytes, or of white space
/// alone? Opened through a handle that follows no link ([`fence::sys::pin_at`]), and only if that handle names the
/// same file `meta` does; at most [`BLANK_READ`] bytes are read. Anything that cannot be read so holds something.
fn holds_nothing(
    dir: &std::os::fd::OwnedFd,
    name: &std::ffi::OsStr,
    meta: &fence::sys::Meta,
) -> bool {
    use std::io::Read;
    if meta.kind != fence::sys::Kind::File || meta.size > BLANK_READ {
        return false;
    }
    let Ok(pin) = fence::sys::pin_at(dir, name) else {
        return false;
    };
    let same = fence::sys::meta_of(&pin)
        .is_ok_and(|m| m.kind == fence::sys::Kind::File && (m.dev, m.ino) == (meta.dev, meta.ino));
    if !same {
        return false;
    }
    let Ok(file) = fence::sys::open_pinned_file(&pin) else {
        return false;
    };
    let mut held = Vec::new();
    if file.take(BLANK_READ + 1).read_to_end(&mut held).is_err() {
        return false;
    }
    held.len() as u64 <= BLANK_READ && held.iter().all(u8::is_ascii_whitespace)
}

/// What the Sandbox tab and the record say about the wall of an agent other than Claude Code.
fn acp_wall_lines(
    name: &str,
    has_sign_in: bool,
    taken_out: bool,
    not_taken_out: Option<&str>,
    replaced: bool,
    ptrace_scope: Option<&str>,
) -> Vec<String> {
    if !has_sign_in {
        return vec![format!("wall: {name} is shown no sign-in file")];
    }
    if !taken_out {
        let why = not_taken_out.unwrap_or("Workroom's data folder cannot hold a second name of it");
        return vec![format!(
            "wall: none for {name}; its sign-in file is inside the sandbox read-only for the whole turn, and its own tools can read it ({why}; a sign-in file on the same file system as Workroom's data folder can be taken out before the prompt)"
        )];
    }
    let mut lines = vec![
        format!("wall: {name} is shown its sign-in file only until its conversation is open; the file is taken out of the sandbox before the prompt is sent, so the agent's tools and commands do not find it"),
        "wall: not yet proven with the real program; a program that reads its sign-in again later in the turn says that it is not signed in".to_string(),
    ];
    if replaced {
        lines.push(format!(
            "wall: changed by whoever started this program (an extra bind at {})",
            entry::FENCED_LOGIN_DIR
        ));
    }
    match ptrace_scope.map(str::trim) {
        Some(scope) if scope != "0" => {}
        found => lines.push(format!(
            "wall: this machine may let a program read the memory of another of the same user (kernel.yama.ptrace_scope is {}), so a command could look for the sign-in in the agent program's memory",
            found.unwrap_or("not known")
        )),
    }
    lines
}

/// The kernel's rule on one program reading another's memory: `0` lets any program of the same user do it, `1` only
/// a program's own parents and their parents. Commands an agent runs are below the agent program, not above it.
fn ptrace_scope() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope").ok()
}

/// A `NO_PROXY` list with Workroom's own address in it (`proxy::LOCAL_AUTHORITY`, the bridge's second port), so the
/// message tools are reached on their own connection. Only that address: a bare `127.0.0.1` or `localhost` would send
/// a program straight to every place of this machine on the network list (a model server on `localhost:11434`),
/// where nothing listens inside the sandbox, instead of through the proxy that reaches it.
pub(super) fn no_proxy_with_messages(have: &str) -> String {
    let own = proxy::LOCAL_AUTHORITY;
    if have.split(',').any(|h| h == own || h == "127.0.0.1") {
        have.to_string()
    } else if have.is_empty() {
        own.to_string()
    } else {
        format!("{have},{own}")
    }
}

/// What a session's sandbox is made of, from the agent's settings: everything but its rules, which are asked at each
/// request and need no new sandbox.
pub(super) fn fence_of(agent: &AgentEntry) -> String {
    let mut a = agent.clone();
    a.rules = agent::rules::Rules::default();
    format!("{a:?}")
}

/// The folder `rel` inside a session's login folder, opened by handle with no link followed below `login`. The sandbox
/// shows that folder writable (it is the agent's home folder or `CLAUDE_CONFIG_DIR`), so whatever is there may have
/// been put there by the agent, a link to any folder of the person's included; a path joined onto it and handed to
/// `std::fs` would follow such a link, and a removal, a new link or a change of mode meant for the agent's folder
/// would land in the person's (`.copilot` made a link to their own `~/.copilot`, `.hermes` to their `~/.hermes`).
///
/// A link where a folder of `rel` should be is removed. With `make`, a missing folder is made for this user alone and
/// each one on the way is set to 0700; without it, `None` when one is missing or was a link. A file where a folder
/// should be is an error either way.
pub(crate) fn login_folder(
    login: &Path,
    rel: &str,
    make: bool,
) -> std::io::Result<Option<std::os::fd::OwnedFd>> {
    use fence::sys::{self as sys, Kind};
    let mut dir = sys::open_dir_readable(login)?;
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        let part = std::ffi::OsStr::new(part);
        match sys::meta_at(&dir, part)?.map(|m| m.kind) {
            Some(Kind::Dir) => {}
            Some(Kind::Link) => {
                sys::unlink_at(&dir, part)?;
                if !make {
                    return Ok(None);
                }
                sys::mkdir_at(&dir, part, 0o700)?;
            }
            Some(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!("{} is not a folder", part.to_string_lossy()),
                ))
            }
            None if make => sys::mkdir_at(&dir, part, 0o700)?,
            None => return Ok(None),
        }
        // A link put there since it was looked at is refused here, not followed.
        dir = sys::open_pinned_dir(&sys::pin_at(&dir, part)?)?;
        if make {
            sys::set_mode(&dir, 0o700)?;
        }
    }
    Ok(Some(dir))
}

/// The folder that holds the file `rel` inside a session's login folder ([`login_folder`]), with the file's own name.
pub(crate) fn login_place(
    login: &Path,
    rel: &str,
    make: bool,
) -> std::io::Result<Option<(std::os::fd::OwnedFd, std::ffi::OsString)>> {
    let (up, last) = rel.rsplit_once('/').unwrap_or(("", rel));
    Ok(login_folder(login, up, make)?.map(|dir| (dir, last.into())))
}

#[cfg(test)]
mod tests {
    use super::{
        acp_wall_lines, fence_of, holds_nothing, login_folder, login_place, no_proxy_with_messages,
    };
    use agent::kinds::AgentKind;
    use agent::rules::{Answer, Rules};
    use std::os::unix::fs::PermissionsExt;

    /// The message tools' address goes past the proxy, and nothing else of this machine does: a place on the network
    /// list at `localhost` or `127.0.0.1` is reached through the proxy, as it was before messages.
    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wr-login-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("login")).unwrap();
        std::fs::create_dir_all(dir.join("theirs")).unwrap();
        std::fs::write(dir.join("theirs/config.json"), "the person's own").unwrap();
        std::fs::set_permissions(dir.join("theirs"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        dir
    }

    fn untouched(dir: &std::path::Path) -> bool {
        std::fs::read_to_string(dir.join("theirs/config.json"))
            .is_ok_and(|t| t == "the person's own")
            && std::fs::metadata(dir.join("theirs"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
                == 0o755
    }

    /// A link the agent left in its own folder where Workroom makes a folder (`.copilot` leading to the person's
    /// `~/.copilot`) is removed and a folder of the session's made in its place: nothing where it led is changed.
    #[test]
    fn a_link_on_the_way_in_the_login_folder_is_removed_not_followed() {
        let dir = temp("make");
        let login = dir.join("login");
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".copilot")).unwrap();
        let (at, name) = login_place(&login, ".copilot/config.json", true)
            .unwrap()
            .unwrap();
        assert_eq!(name, "config.json");
        fence::sys::unlink_at(&at, &name).unwrap_err();
        fence::sys::symlink_at("/run/x".as_ref(), &at, &name).unwrap();
        assert!(untouched(&dir));
        let made = std::fs::symlink_metadata(login.join(".copilot")).unwrap();
        assert!(made.is_dir() && made.permissions().mode() & 0o777 == 0o700);
        assert!(login.join(".copilot/config.json").is_symlink());

        // The same for a folder made whole (Hermes' state folder), and when only looking (settings to remove).
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".hermes-install-state"))
            .unwrap();
        login_folder(&login, ".hermes-install-state", true)
            .unwrap()
            .unwrap();
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".hermes")).unwrap();
        assert!(login_place(&login, ".hermes/.env", false)
            .unwrap()
            .is_none());
        assert!(!login.join(".hermes").exists() && login.join(".hermes-install-state").is_dir());
        assert!(untouched(&dir));
        // A link deeper down is met the same way, and a file where a folder should be is refused.
        std::fs::create_dir_all(login.join(".gemini")).unwrap();
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".gemini/config")).unwrap();
        assert!(login_place(&login, ".gemini/config/hooks.json", false)
            .unwrap()
            .is_none());
        std::fs::write(login.join(".gemini/antigravity-cli"), "").unwrap();
        assert!(login_place(&login, ".gemini/antigravity-cli/settings.json", true).is_err());
        assert!(untouched(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_message_address_goes_past_the_proxy() {
        assert_eq!(no_proxy_with_messages(""), "127.0.0.1:8081");
        assert_eq!(
            no_proxy_with_messages("models.example"),
            "models.example,127.0.0.1:8081"
        );
        // A model server behind the bridge already names the bridge's address: nothing is added.
        assert_eq!(
            no_proxy_with_messages("127.0.0.1,localhost"),
            "127.0.0.1,localhost"
        );
        assert_eq!(no_proxy_with_messages("127.0.0.1:8081"), "127.0.0.1:8081");
        assert_eq!(proxy::LOCAL_AUTHORITY, "127.0.0.1:8081");
    }

    #[test]
    fn a_rule_needs_no_new_sandbox_and_a_place_on_the_network_does() {
        let a = agent::entry::AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![("api.anthropic.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let mut ruled = a.clone();
        ruled.rules.edits = Answer::Allow;
        assert_eq!(fence_of(&ruled), fence_of(&a));
        let mut wider = a.clone();
        wider.egress.push(("example.com".into(), 443));
        assert_ne!(fence_of(&wider), fence_of(&a));
        let mut tools = a.clone();
        tools.tools.push("/opt/node".into());
        assert_ne!(fence_of(&tools), fence_of(&a));
    }

    #[test]
    fn the_wall_of_another_agent_says_what_holds_and_what_does_not() {
        let taken = acp_wall_lines("Copilot", true, true, None, false, Some("1\n"));
        assert!(
            taken[0].contains("only until its conversation is open"),
            "{taken:?}"
        );
        assert!(taken.iter().any(|l| l.contains("not yet proven")));
        assert!(!taken.iter().any(|l| l.contains("ptrace_scope")));
        let open = acp_wall_lines("Copilot", true, true, None, false, Some("0\n"));
        assert!(
            open.iter().any(|l| l.contains("ptrace_scope is 0")),
            "{open:?}"
        );
        let unknown = acp_wall_lines("Copilot", true, true, None, false, None);
        assert!(unknown
            .iter()
            .any(|l| l.contains("ptrace_scope is not known")));
        let replaced = acp_wall_lines("Copilot", true, true, None, true, Some("1"));
        assert!(replaced
            .iter()
            .any(|l| l.contains("changed by whoever started")));
        let whole = acp_wall_lines(
            "Copilot",
            true,
            false,
            Some("Invalid cross-device link"),
            false,
            Some("1"),
        );
        assert!(
            whole.len() == 1
                && whole[0].starts_with("wall: none for Copilot")
                && whole[0].contains("cross-device"),
            "{whole:?}"
        );
        assert_eq!(
            acp_wall_lines("Copilot", false, false, None, false, Some("1")),
            vec!["wall: Copilot is shown no sign-in file".to_string()]
        );
    }

    /// Only a plain file of nothing or of white space holds nothing (Antigravity's empty `mcp_config.json`); a file
    /// with anything in it, a large one, a link to an empty file and a folder all hold something.
    #[test]
    fn an_empty_settings_file_holds_nothing() {
        let dir = temp("blank");
        let login = dir.join("login");
        std::fs::write(login.join("empty.json"), "").unwrap();
        std::fs::write(login.join("blank.json"), " \n\t\r\n").unwrap();
        std::fs::write(login.join("full.json"), "{}").unwrap();
        std::fs::write(login.join("big.json"), " ".repeat(5000)).unwrap();
        std::os::unix::fs::symlink(login.join("empty.json"), login.join("link.json")).unwrap();
        std::fs::create_dir(login.join("folder.json")).unwrap();
        let fd = fence::sys::open_dir_readable(&login).unwrap();
        let ask = |name: &str| {
            let name = std::ffi::OsStr::new(name);
            let meta = fence::sys::meta_at(&fd, name).unwrap().unwrap();
            holds_nothing(&fd, name, &meta)
        };
        assert!(ask("empty.json"));
        assert!(ask("blank.json"));
        assert!(!ask("full.json"));
        assert!(!ask("big.json"));
        assert!(!ask("link.json"));
        assert!(!ask("folder.json"));
        // A file put in the place of the one that was looked at is not taken for it.
        let name = std::ffi::OsStr::new("full.json");
        let seen = fence::sys::meta_at(&fd, std::ffi::OsStr::new("empty.json"))
            .unwrap()
            .unwrap();
        assert!(!holds_nothing(&fd, name, &seen));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
