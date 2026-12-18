//! Starting a turn's program: the waiting messages it is given, the notes it is told, its command line, and the process itself.

use super::*;

impl Engine {
    /// Give the running Claude Code turn the person's waiting messages (or only the one `only` names), in their
    /// order. It reads them in once its tool calls end, within the same turn. Returns how many went in.
    pub(in crate::engine) fn steer(&self, live: &Live, only: Option<i64>) -> usize {
        let Some(ctx) = lock(&live.steerable).clone() else {
            return 0;
        };
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM queued WHERE task_id = ?1 AND (?2 IS NULL OR id = ?2) ORDER BY now DESC, pos, id",
                    params![ctx.task_id, only],
                )
            })
            .unwrap_or_default();
        let mut sent = 0;
        for listed in rows {
            let id = listed["id"].as_i64().unwrap_or(0);
            // Taken out of the line first: a message is given to the agent once, whichever asks first. It goes as
            // it is when it leaves the line.
            let Ok(Some(row)) = self.db(|c| composer::take_queued(c, id)) else {
                continue;
            };
            let text = row["text"].as_str().unwrap_or("").to_string();
            let mut extra = composer::Extra::stored_in(&row);
            extra.mentions = composer::mentions_in(&text, &ctx.worktree);
            let mut content = vec![json!({"type": "text", "text": extra.text_after(&text)})];
            content.extend(extra.images.iter().map(|(kind, data, _)| {
                json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}})
            }));
            let message = json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null});
            if let Err(why) = self.send(live, &ctx, &message) {
                // The turn is ending: the message waits for the next one, as it would have.
                let _ = self.db(|c| composer::queued_back(c, &row));
                eprintln!("workroom: a waiting message could not go into the running turn: {why}");
                break;
            }
            sent += 1;
            let attached = extra.shown();
            self.emit(
                ctx.task_id,
                ctx.sid,
                "prompt",
                json!({"text": text, "by": "person", "role": ctx.role, "turn": ctx.turn_id, "attachments": attached,
                    "mentions": extra.mentions, "steered": true, "agent": self.speaker(ctx.task_id)}),
            );
            self.note(
                ctx.task_id,
                "person",
                "prompt.steer",
                json!({"session": ctx.sid, "turn": ctx.turn_id, "queued": id, "text": clip(&text, 2000),
                    "attachments": attached, "mentions": extra.mentions}),
            );
        }
        if sent > 0 {
            if let Ok(q) = self.queued(ctx.task_id) {
                self.emit(ctx.task_id, 0, "queue", json!({"queued": q}));
            }
        }
        sent
    }

    pub(in crate::engine) fn send(
        &self,
        live: &Live,
        ctx: &TurnCtx,
        value: &Value,
    ) -> Result<(), String> {
        let line = value.to_string();
        let stdin = lock(&live.turn)
            .as_ref()
            .map(|h| h.stdin.clone())
            .ok_or("the agent's input is closed")?;
        write_line(&stdin, &line)?;
        self.frame(ctx, "out", &line);
        Ok(())
    }

    /// Start the agent program behind the session's fence, give it the prompt, and read what it sends until it
    /// ends. This runs on the turn's own thread, which lives until the program has ended: the kernel ends the
    /// program when the thread that started it is gone, so a killed Workroom leaves nothing running.
    pub(in crate::engine) fn drive(&self, live: &Arc<Live>, ctx: &TurnCtx) -> TurnEnd {
        let mut end = TurnEnd::default();
        // The project's agent: a project can run another program than the rest.
        let agent = match self.task_agent(ctx.task_id) {
            Ok(agent) => agent,
            Err(e) => {
                end.error = Some(format!(
                    "the task's agent cannot be started as its settings say: {}",
                    e.text
                ));
                return end;
            }
        };
        let acp = agent.protocol() == Protocol::Acp;
        let argv = if acp {
            self.acp_argv(live, &agent, ctx, &mut end)
        } else {
            self.claude_argv(&agent, ctx)
        };
        self.run_agent(live, ctx, argv, acp, end)
    }

    /// Claude Code's words: its headless stream, Workroom's note and the project's instructions, and settings from
    /// nowhere but its user settings.
    pub(super) fn claude_argv(&self, agent: &AgentEntry, ctx: &TurnCtx) -> Vec<OsString> {
        let mut argv: Vec<OsString> = [
            agent.fenced_program().as_str(),
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-prompt-tool",
            "stdio",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let mut add = |words: &[&str]| argv.extend(words.iter().map(OsString::from));
        if ctx.mode == "accept-edits"
            && self
                .agent_of_task(ctx.task_id)
                .is_ok_and(|a| a.rules.edits != rules::Answer::Deny)
        {
            // A task made before the rules refused file edits does not edit without asking now: the request comes
            // to the rules, which refuse it. The rules are the project's, when it has its own.
            add(&["--permission-mode", "acceptEdits"]);
        } else if ctx.mode == "plan" {
            add(&["--permission-mode", "plan"]);
        }
        if let Some(model) = model_flag(agent.server.as_ref(), &ctx.model) {
            add(&["--model", model]);
        }
        if !ctx.effort.is_empty() {
            add(&["--effort", &ctx.effort]);
        }
        if !ctx.resume.is_empty() {
            add(&["--resume", &ctx.resume]);
        }
        // The program is started with its user settings only (below), so it does not load the project's CLAUDE.md
        // itself. Workroom hands the file's text over: the project's instructions are followed, its settings are not.
        let mut system = format!("{AUTHOR_NOTE}{}", self.chat_note(ctx.task_id));
        if ctx.read_only {
            system.push_str(READER_NOTE);
        }
        if let Some(text) = self.org_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.named_agent_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.project_notes(ctx).filter(|t| !t.trim().is_empty()) {
            system.push_str(
                "\n\nThe project's own instructions (its CLAUDE.md), which you follow:\n\n",
            );
            system.push_str(text.trim());
        }
        add(&["--append-system-prompt", &system]);
        // Settings files in the work copy (the project's, or ones an agent wrote there) are not loaded: what a
        // tool may do is decided in Workroom's page and nowhere else.
        add(&["--setting-sources", "user"]);
        // MCP servers: exactly those of the task's agent (`agent::mcp`), from a list Workroom wrote where the
        // sandbox cannot change it, and no other. `--strict-mcp-config` keeps out every list the program would
        // find itself: a `.mcp.json` in the work copy, its own `.claude.json`, a plugin's. With no tools there is
        // no list, and so no server at all.
        // `--mcp-config` takes every word up to the next flag, so the flag after it must stay where it is.
        if !agent.mcp.is_empty() || self.messaging_for(ctx.task_id) {
            add(&["--mcp-config", entry::FENCED_MCP_CONFIG]);
        }
        add(&["--strict-mcp-config"]);
        argv
    }

    /// The standing notes of the organization the task was made in, as they were when the task was made, for its
    /// author. They are the person's words for all of the organization's work, so they come before the named
    /// agent's own and the project's file.
    pub(in crate::engine) fn org_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.row("tasks", ctx.task_id).ok()?;
        let name = task["org_name"].as_str().unwrap_or("").trim();
        let notes = task["org_notes"].as_str().unwrap_or("").trim();
        (!notes.is_empty()).then(|| {
            format!("\n\nThis task belongs to the person's organization {name:?}. Its standing notes, which you follow:\n\n{notes}")
        })
    }

    /// What the agent is told before its next prompt when its last turn's files were put back for holding something
    /// shaped like a sign-in token ([`tokens_note_of`]).
    pub(super) fn tokens_note(&self, sid: i64) -> Option<String> {
        self.db(|c| tokens_note_of(c, sid)).ok().flatten()
    }

    /// The instructions of the named agent the task was started as, as they were when the task was made, for its
    /// author. They are the person's words, so they come before the project's file.
    pub(in crate::engine) fn named_agent_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.row("tasks", ctx.task_id).ok()?;
        let name = task["agent_name"].as_str().unwrap_or("").trim();
        let notes = task["agent_notes"].as_str().unwrap_or("").trim();
        (!name.is_empty() && !notes.is_empty()).then(|| {
            format!("\n\nThe person set this task up for their agent {name:?}. Their instructions for it, which you follow:\n\n{notes}")
        })
    }

    /// The project's CLAUDE.md, as the task's worktree has it. A turn that only reads the work gets the file as
    /// it was at the task's base commit, before the task's own changes: an agent that changed the work could
    /// otherwise write the instructions of the agent that reads it.
    pub(in crate::engine) fn project_notes(&self, ctx: &TurnCtx) -> Option<String> {
        if ctx.read_only {
            let task = self.row("tasks", ctx.task_id).ok()?;
            let base = task["base_sha"].as_str().filter(|b| !b.is_empty())?;
            return worktree::file_at(&ctx.worktree, base, "CLAUDE.md", MAX_PROJECT_NOTES);
        }
        let file = ctx.worktree.join("CLAUDE.md");
        std::fs::symlink_metadata(&file)
            .is_ok_and(|m| m.is_file())
            .then(|| std::fs::read(&file).ok())
            .flatten()
            .map(|b| String::from_utf8_lossy(&b[..b.len().min(MAX_PROJECT_NOTES)]).into_owned())
    }

    /// Start the program behind the fence and read what it sends until it ends.
    pub(super) fn run_agent(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        argv: Vec<OsString>,
        acp: bool,
        mut end: TurnEnd,
    ) -> TurnEnd {
        if end.error.is_some() {
            return end;
        }
        if live.stop_asked.load(Ordering::SeqCst) {
            end.error = Some("stopped before the agent's program was started".into());
            return end;
        }
        // The sign-in is shown from here: an ACP agent's until its conversation is open, Claude Code's for the turn.
        if let Some(shown) = live.sign_in.as_ref() {
            if let Err(why) = shown.show() {
                self.emit(
                    ctx.task_id,
                    ctx.sid,
                    "note",
                    json!({"text": format!("{why}. The agent starts without it."), "error": true}),
                );
            }
        }
        let mut run = match lock(&live.fence).command(&argv, now()) {
            Ok(run) => run,
            Err(e) => {
                end.error = Some(format!("the sandbox refused to start the agent: {e}"));
                self.take_sign_in_out(live, ctx);
                return end;
            }
        };
        run.command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: the closure runs in the child between fork and exec and makes one system call (prctl), which is
        // async-signal-safe; it touches no memory of the parent's.
        #[allow(unsafe_code)]
        unsafe {
            run.command.pre_exec(|| {
                rustix::process::set_parent_process_death_signal(Some(
                    rustix::process::Signal::KILL,
                ))?;
                Ok(())
            });
        }
        // Its own process group, so that a stop ends whatever it started even while the sandbox is being set up.
        run.command.process_group(0);
        let mut child = match run.command.spawn() {
            Ok(child) => child,
            Err(e) => {
                end.error = Some(format!("the sandbox program could not be started: {e}"));
                self.take_sign_in_out(live, ctx);
                return end;
            }
        };
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let child = Arc::new(Mutex::new(child));
        let unit: Option<String> = run.unit().map(|u| u.to_string());
        if let Some(unit) = &unit {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turns SET unit = ?1 WHERE id = ?2",
                    params![unit, ctx.turn_id],
                )
            });
        }
        *lock(&live.turn) = Some(TurnHandle {
            stdin: Arc::new(Mutex::new(stdin)),
            child: child.clone(),
            unit: unit.clone(),
            pending: HashMap::new(),
        });
        // A stop that came while the program was being started found nothing to end. It is ended now.
        if live.stop_asked.load(Ordering::SeqCst) {
            end_program(&child);
            if let Some(unit) = &unit {
                kill_unit(unit);
            }
        }
        let tail = Arc::new(Mutex::new(String::new()));
        let tail2 = tail.clone();
        let errors = std::thread::spawn(move || {
            let Some(stderr) = stderr else { return };
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut t = lock(&tail2);
                t.push_str(&line);
                t.push('\n');
                if t.len() > 6000 {
                    let mut cut = t.len() - 4000;
                    while !t.is_char_boundary(cut) {
                        cut += 1;
                    }
                    t.drain(..cut);
                }
            }
        });
        // While Claude Code runs, a sign-in that another Claude session renews is shown in place of the old one, whose
        // token stops working then. Looked at twice a second.
        let watching = Arc::new(AtomicBool::new(true));
        let renewed = Arc::new(AtomicUsize::new(0));
        let watcher = (!acp && live.sign_in.is_some()).then(|| {
            let (live, watching, renewed) = (live.clone(), watching.clone(), renewed.clone());
            std::thread::spawn(move || {
                let mut said = false;
                while watching.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(500));
                    match live.sign_in.as_ref().map(|s| s.refresh()) {
                        Some(Ok(true)) => {
                            renewed.fetch_add(1, Ordering::SeqCst);
                        }
                        Some(Err(why)) if !said => {
                            said = true;
                            eprintln!("workroom: {why}");
                        }
                        _ => {}
                    }
                }
            })
        });
        // A program that sends nothing for `agent.quiet_minutes`, while no request of its waits for the person, is
        // ended: a turn that hangs (a model server that stopped answering, a program stuck on its own) would otherwise
        // hold its sandbox and its item for good, and a schedule that skips while its last item runs would never
        // fire again. Looked at every few seconds.
        // Measured on a clock that only goes forward (`Instant`): a step of the wall clock (a time server's
        // correction, a clock set by hand) neither ends a turn early nor keeps a hung one. `heard` is the
        // milliseconds since `since` at the last line.
        let quiet = self.agents().quiet_secs;
        let since = std::time::Instant::now();
        let heard = Arc::new(AtomicU64::new(0));
        let quieted = Arc::new(AtomicBool::new(false));
        let quiet_watch = (quiet > 0).then(|| {
            let (live, child, watching, heard, quieted) = (
                live.clone(),
                child.clone(),
                watching.clone(),
                heard.clone(),
                quieted.clone(),
            );
            std::thread::spawn(move || {
                while watching.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(QUIET_LOOK_MS));
                    let waits_for_person = lock(&live.turn)
                        .as_ref()
                        .is_some_and(|t| !t.pending.is_empty());
                    let at = since.elapsed().as_millis() as u64;
                    if waits_for_person {
                        heard.store(at, Ordering::SeqCst);
                    } else if at.saturating_sub(heard.load(Ordering::SeqCst)) >= quiet * 1000 {
                        quieted.store(true, Ordering::SeqCst);
                        // As a stop does: the program's group, and its whole systemd scope when it has one, so that
                        // a process of the turn that left the group and holds its output does not keep the turn
                        // reading.
                        end_program(&child);
                        end_at_once(&live);
                        break;
                    }
                }
            })
        });
        let first = if acp {
            vec![self.acp_first()]
        } else {
            // What the program offers (its models and commands) comes back first; it costs no call to the model.
            let mut content =
                vec![json!({"type": "text", "text": ctx.extra.text_after(&ctx.prompt)})];
            content.extend(ctx.extra.images.iter().map(|(kind, data, _)| {
                json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}})
            }));
            vec![
                json!({"type": "control_request", "request_id": OFFER_REQUEST, "request": {"subtype": "initialize"}}),
                json!({"type": "user", "message": {"role": "user", "content": content}}),
            ]
        };
        for message in &first {
            if let Err(e) = self.send(live, ctx, message) {
                end.error = Some(e);
                break;
            }
        }
        if !acp && end.error.is_none() {
            *lock(&live.steerable) = Some(ctx.clone());
        }
        if let Some(stdout) = stdout {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                let read = (&mut reader)
                    .take(MAX_LINE as u64 + 1)
                    .read_until(b'\n', &mut buf);
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(_) if buf.len() > MAX_LINE => {
                        end.error = Some(
                            "the agent sent a line longer than 16 MiB; the turn was ended".into(),
                        );
                        end_program(&child);
                        break;
                    }
                    Ok(_) => {
                        heard.store(since.elapsed().as_millis() as u64, Ordering::SeqCst);
                        let line = String::from_utf8_lossy(&buf);
                        let line = line.trim_end_matches(['\n', '\r']);
                        if acp {
                            self.on_acp_line(live, ctx, line, &mut end);
                        } else {
                            self.on_line(live, ctx, line, &mut end);
                        }
                    }
                }
            }
        }
        let status = loop {
            match lock(&child).try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break None,
            }
        };
        let _ = errors.join();
        watching.store(false, Ordering::SeqCst);
        if let Some(watcher) = watcher {
            let _ = watcher.join();
        }
        if let Some(watch) = quiet_watch {
            let _ = watch.join();
        }
        if quieted.load(Ordering::SeqCst) {
            let minutes = quiet / 60;
            let said = format!(
                "the agent sent nothing for {} and waited for no answer of yours, so Workroom ended the turn \
                 (agent.quiet_minutes). Its work so far is kept. Send a message to go on.",
                if quiet.is_multiple_of(60) {
                    format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
                } else {
                    format!("{quiet} seconds")
                }
            );
            end.error = Some(match end.error.take() {
                Some(other) => format!("{said} ({other})"),
                None => said,
            });
        }
        let times = renewed.load(Ordering::SeqCst);
        if times > 0 {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": "Another Claude session renewed the sign-in during this turn. The agent was shown the new one."}));
            self.note(
                ctx.task_id,
                "workroom",
                "agent.sign_in_renewed",
                json!({"session": ctx.sid, "turn": ctx.turn_id, "times": times}),
            );
        }
        self.take_sign_in_out(live, ctx);
        end.stderr = redact(&lock(&tail)).into_owned();
        if let Some(status) = status {
            end.outcome = Some(lock(&live.fence).outcome(&run, status));
        }
        end
    }
}
