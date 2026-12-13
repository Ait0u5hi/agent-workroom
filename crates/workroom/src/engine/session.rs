//! A session: the answers to what its agent asks, and the fence it runs behind.

use super::*;

impl Engine {
    pub fn answer(&self, perm_id: i64, body: &Value) -> R<Value> {
        let decision = body["decision"].as_str().unwrap_or("");
        if !["allow", "allow_always", "deny"].contains(&decision) {
            return Err(no(400, "decision is allow, allow_always or deny"));
        }
        let p = self.row("permissions", perm_id)?;
        if p["state"] != "pending" {
            return Err(no(
                409,
                format!(
                    "this request is {} already",
                    p["state"].as_str().unwrap_or("closed")
                ),
            ));
        }
        let (sid, task_id) = (
            p["session_id"].as_i64().unwrap_or(0),
            p["task_id"].as_i64().unwrap_or(0),
        );
        let tool = p["tool"].as_str().unwrap_or("").to_string();
        let gone = || no(409, "the agent is not waiting for this any more");
        let live = lock(&self.live).get(&sid).cloned().ok_or_else(gone)?;
        let message = body["message"].as_str().unwrap_or("").trim().to_string();
        let answers = body["answers"].as_object().cloned().unwrap_or_default();
        let (line, stdin) = {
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
                        allow_response(&request_id, input)
                    }
                }
                // ACP version 1 has no place for a message with a refusal: the agent learns only that it was refused.
                Pending::Acp { id, options } => acp::answer(&id, &options, decision != "deny"),
            };
            // Taken out under the lock: a second answer to the same request finds nothing to answer.
            h.pending.remove(&perm_id);
            (response.to_string(), h.stdin.clone())
        };
        write_line(&stdin, &line).map_err(|e| {
            no(
                500,
                format!("the answer could not be sent to the agent: {e}"),
            )
        })?;
        let always = decision == "allow_always" && tool != rules::QUESTION_TOOL;
        let state = if decision == "deny" {
            "denied"
        } else {
            "allowed"
        };
        let stored =
            json!({"decision": decision, "message": message, "answers": answers}).to_string();
        self.db(|c| {
            if always {
                db::exec(c, "INSERT INTO rules (task_id, tool, created_ts) VALUES (?1, ?2, ?3)", params![task_id, tool, now()])?;
            }
            db::exec(
                c,
                "UPDATE permissions SET state = ?1, answer = ?2, answered_ts = ?3 WHERE id = ?4",
                params![state, stored, now(), perm_id],
            )?;
            db::exec(
                c,
                "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, ?2, ?3, 'out', ?4)",
                params![now(), sid, p["turn_id"].as_i64().unwrap_or(0), line],
            )
        })?;
        self.emit(
            task_id,
            sid,
            "answer",
            json!({"permission_id": perm_id, "tool": tool, "decision": decision, "message": message, "answers": answers, "by": "person"}),
        );
        self.rec(
            "person",
            "permission.answer",
            &subject(task_id),
            json!({"permission": perm_id, "tool": tool, "decision": decision, "message": clip(&message, 1000), "answers": answers}),
        )
        .map_err(|e| no(500, e))?;
        Ok(json!({"ok": true}))
    }

    // ------------------------------------------------------------------ a session's fence

    /// The session's fence, made on first use in this process: a private folder, the work copy handed in from the
    /// worktree, the agent's own settings folder, and the proxy that is its only way to the network.
    pub(super) fn live_for(&self, sid: i64, task: &Value) -> R<Arc<Live>> {
        if let Some(live) = lock(&self.live).get(&sid) {
            return Ok(live.clone());
        }
        // The project's own network list, tool folders and folders shown, when it has them.
        let agent = self.agent_of_project(task["project_id"].as_i64().unwrap_or(0))?;
        let task_id = task["id"].as_i64().unwrap_or(0);
        let fail = |what: &str, e: String| no(500, format!("{what}: {e}"));
        if let Some(why) = agent.program_problem() {
            return Err(no(409, why));
        }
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
        make_private_dir(&dir).map_err(|e| no(500, e))?;
        let login = self.home.join("login").join(format!("s{sid}"));
        make_private_dir(&login).map_err(|e| no(500, e))?;
        self.keep_login_link(&login, agent);
        let claude = agent.protocol() == Protocol::ClaudeStream;

        let mut start = Start::new(Backend::Bwrap, &agent.id, &dir, &self.cfg.fence_bin);
        start.login_dir = Some(login.clone());
        let net = !agent.egress.is_empty();
        start.relay = net;
        start.socat_bridge = net;
        start.ro_binds.push((
            agent.program.to_string_lossy().into_owned(),
            agent.fenced_program(),
        ));
        if let Some(file) = agent.login_file.as_ref().filter(|f| f.exists()) {
            start.ro_binds.push((
                file.to_string_lossy().into_owned(),
                entry::FENCED_LOGIN_FILE.to_string(),
            ));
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
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        let wall_lines = if claude {
            wall::lines(wall::replaced_by(&agent.extra_ro))
        } else {
            vec![format!(
                "wall: none for {}; its own tools can read its sign-in file, which is inside the sandbox read-only",
                agent.kind.name()
            )]
        };
        let mut env = BTreeMap::new();
        // The agent's own folder: Claude Code's settings folder, or another program's home folder. It is kept with
        // the session, so a conversation can be resumed in the next turn.
        let own = if claude { "CLAUDE_CONFIG_DIR" } else { "HOME" };
        env.insert(own.to_string(), login.to_string_lossy().into_owned());
        for (name, value) in agent.kind.env() {
            env.insert(name.to_string(), value.to_string());
        }
        // Not CLAUDE_CODE_SUBPROCESS_ENV_SCRUB: with it the program (2.1.339) puts empty .env, package.json and lock
        // files into every work folder and commands cannot change them. There is no
        // credential in this environment to remove.
        env.insert("GIT_DIR".into(), wall::NO_GIT_DIR.into());
        if let Some(path) = agent.fenced_path() {
            env.insert("PATH".into(), path);
        }
        if net {
            for name in ["HTTPS_PROXY", "https_proxy"] {
                env.insert(
                    name.to_string(),
                    fence::bwrap::SANDBOX_PROXY_URL.to_string(),
                );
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
        let handed = fence
            .hand_in(Path::new(task["worktree"].as_str().unwrap_or("")))
            .map_err(|e| {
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
            Some(
                Proxy::start(&sock, agent.egress.clone())
                    .map_err(|e| fail("the network proxy could not start", e.to_string()))?,
            )
        } else {
            None
        };
        let mut lines = fence.describe().map(|d| d.lines).unwrap_or_default();
        lines.extend(wall_lines.iter().cloned());
        let tools: Vec<String> = tools
            .iter()
            .map(|(src, dst)| format!("tools: {src}, read-only at {dst}"))
            .collect();
        lines.extend(tools.iter().cloned());
        let network: Vec<String> = agent
            .egress
            .iter()
            .map(|(h, p)| format!("{h}:{p}"))
            .collect();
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
                "sign_in": if agent.login_file.is_some() { "the agent program's own sign-in file, bound read-only" } else { "none" },
                "handed_in": {"files": handed.files, "dirs": handed.dirs, "bytes": handed.bytes, "left_out": left_out},
                "fence": lines, "wall": wall_lines, "tools": tools,
            }),
        );
        let live = Arc::new(Live {
            fence: Mutex::new(fence),
            egress,
            turn: Mutex::new(None),
            stop_asked: AtomicBool::new(false),
            lingered: AtomicBool::new(false),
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

    /// The agent's own folder holds a link to where its sign-in file is shown inside the fence, at the place its
    /// program looks. If the agent program put a file of its own there, the file is removed unread and the link is
    /// made again.
    pub(super) fn keep_login_link(&self, login: &Path, agent: &AgentEntry) {
        let Some(name) = agent.login_link().filter(|_| agent.login_file.is_some()) else {
            return;
        };
        let link = login.join(name);
        let right =
            std::fs::read_link(&link).is_ok_and(|to| to == Path::new(entry::FENCED_LOGIN_FILE));
        if !right {
            if let Some(up) = link.parent() {
                let _ = std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(up);
            }
            let _ = std::fs::remove_file(&link);
            let _ = std::os::unix::fs::symlink(entry::FENCED_LOGIN_FILE, &link);
        }
    }

    /// Settings files in the agent's own folder are removed, unread, before each turn. Workroom puts none there, so
    /// one that is there was written from inside the sandbox, and could allow tools without asking. Claude Code does
    /// not load settings files in the work copy at all (it is started with its user settings only).
    pub(super) fn drop_agent_settings(
        &self,
        login: &Path,
        agent: &AgentEntry,
        task_id: i64,
        sid: i64,
    ) {
        for name in agent.kind.own_settings() {
            let file = login.join(name);
            if std::fs::symlink_metadata(&file).is_ok() && std::fs::remove_file(&file).is_ok() {
                self.emit(task_id, sid, "note", json!({"text": format!("A settings file the agent had written for itself ({name}) was removed before this turn."), "error": true}));
                self.note(
                    task_id,
                    "workroom",
                    "session.settings_removed",
                    json!({"session": sid, "file": name}),
                );
            }
        }
    }
}
