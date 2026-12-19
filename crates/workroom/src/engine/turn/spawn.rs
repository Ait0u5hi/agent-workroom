//! Starting a turn's program: the waiting messages it is given, the notes it is told, its command line, and the process itself.

use super::super::warm::{self, Program};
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
            self.save_attached(ctx.task_id, ctx.sid, live, &mut extra);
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
        let key = self.warm_key(ctx, &argv);
        self.run_agent(live, ctx, argv, acp, end, key)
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
        // itself. Workroom hands the text over, with the project's AGENTS.md: the project's instructions are
        // followed, its settings are not.
        let mut system = format!("{AUTHOR_NOTE}{}", self.chat_note(ctx.task_id));
        if ctx.read_only {
            system.push_str(READER_NOTE);
        }
        if let Some(text) = self.org_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.goal_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.named_agent_note(ctx) {
            system.push_str(&text);
        }
        system.push_str(&self.project_notes(ctx));
        add(&["--append-system-prompt", &system]);
        // Settings files in the work copy (the project's, or ones an agent wrote there) are not loaded: what a
        // tool may do is decided in Workroom's page and nowhere else.
        add(&["--setting-sources", "user"]);
        // MCP servers: exactly those of the task's agent (`agent::mcp`), from a list Workroom wrote where the
        // sandbox cannot change it, and no other. `--strict-mcp-config` keeps out every list the program would
        // find itself: a `.mcp.json` in the work copy, its own `.claude.json`, a plugin's. With no tools there is
        // no list, and so no server at all.
        // `--mcp-config` takes every word up to the next flag, so the flag after it must stay where it is.
        if !agent.mcp.is_empty() || self.workroom_server_for(ctx.task_id) {
            add(&["--mcp-config", entry::FENCED_MCP_CONFIG]);
        }
        add(&["--strict-mcp-config"]);
        argv
    }

    /// The standing notes of the organization the task was made in, as they were when the task was made, for its
    /// author. They are the person's words for all of the organization's work, so they come before the named
    /// agent's own and the project's file.
    pub(in crate::engine) fn org_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let name = task.org_name.as_str().trim();
        let notes = task.org_notes.as_str().trim();
        (!notes.is_empty()).then(|| {
            format!("\n\nThis task belongs to the person's organization {name:?}. Its standing notes, which you follow:\n\n{notes}")
        })
    }

    /// The goal the task is in, and its notes as the task was given them, for its author. A goal is what the work
    /// is for across projects, so it comes after the organization's notes and before the named agent's own.
    pub(in crate::engine) fn goal_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        if task.goal.is_empty() {
            return None;
        }
        let name = task.goal_name.as_str().trim();
        let notes = task.goal_notes.as_str().trim();
        let mut out = format!(
            "\n\nThis task is part of the person's goal {name:?}, which other tasks, in this project and others, work toward too."
        );
        if !notes.is_empty() {
            out.push_str(&format!(" The goal's notes, which you follow:\n\n{notes}"));
        }
        Some(out)
    }

    /// What the agent is told before its next prompt when its last turn's files were put back for holding something
    /// shaped like a sign-in token ([`tokens_note_of`]).
    pub(super) fn tokens_note(&self, sid: i64) -> Option<String> {
        self.db(|c| tokens_note_of(c, sid)).ok().flatten()
    }

    /// The instructions of the named agent the task was started as, as they were when the task was made, for its
    /// author. They are the person's words, so they come before the project's file.
    pub(in crate::engine) fn named_agent_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let name = task.agent_name.as_str().trim();
        let notes = task.agent_notes.as_str().trim();
        (!name.is_empty() && !notes.is_empty()).then(|| {
            format!("\n\nThe person set this task up for their agent {name:?}. Their instructions for it, which you follow:\n\n{notes}")
        })
    }

    /// The project's own instructions for its agent, each of [`PROJECT_NOTE_FILES`] the project has, in that order, each
    /// said with its file's name, together no longer than [`MAX_PROJECT_NOTES`]; empty when it has none. Claude Code
    /// is given them in its system prompt, an ACP agent ahead of its conversation's first prompt.
    ///
    /// Each file is read as the task's worktree has it, a plain file and not a link. A turn that only reads the work
    /// gets them as they were at the task's base commit, before the task's own changes: an agent that changed the
    /// work could otherwise write the instructions of the agent that reads it.
    pub(in crate::engine) fn project_notes(&self, ctx: &TurnCtx) -> String {
        let base = if ctx.read_only {
            let Some(base) = self
                .task(ctx.task_id)
                .ok()
                .map(|t| t.base_sha)
                .filter(|b| !b.is_empty())
            else {
                return String::new();
            };
            Some(base)
        } else {
            None
        };
        let mut left = MAX_PROJECT_NOTES;
        let mut out = String::new();
        for name in PROJECT_NOTE_FILES {
            if left == 0 {
                break;
            }
            let text = match &base {
                Some(base) => worktree::file_at(&ctx.worktree, base, name, left),
                None => plain_file_text(&ctx.worktree.join(name), left),
            };
            let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
                continue;
            };
            left = left.saturating_sub(text.len());
            out.push_str(&format!(
                "\n\nThe project's own instructions (its {name}), which you follow:\n\n{}",
                text.trim()
            ));
        }
        out
    }

    /// Start the program behind the fence and read what it sends until it ends. With `key` (`agent.warm_minutes`),
    /// the program kept ready after the session's last turn takes this one when it was started with the same, and
    /// this turn's program is kept after its answer when the turn went well (`warm.rs`).
    pub(super) fn run_agent(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        argv: Vec<OsString>,
        acp: bool,
        mut end: TurnEnd,
        key: Option<String>,
    ) -> TurnEnd {
        live.may_park.store(0, Ordering::SeqCst);
        if end.error.is_some() {
            return end;
        }
        if live.stop_asked.load(Ordering::SeqCst) {
            end.error = Some("stopped before the agent's program was started".into());
            return end;
        }
        // A program kept from the last turn, started with what this one would be. One that was not is ended.
        let kept = match &key {
            Some(key) => warm::take(live, key, &ctx.resume, acp),
            None => {
                warm::end_kept(live);
                None
            }
        };
        let again = kept.is_some();
        let (program, acp_kept) = match kept {
            Some(kept) => (kept.program, kept.acp),
            None => match self.start_agent(live, ctx, &argv) {
                Ok(program) => (program, None),
                Err(why) => {
                    end.error = Some(why);
                    return end;
                }
            },
        };
        // The sign-in is shown from here: an ACP agent's until its conversation is open, Claude Code's for the turn.
        // An ACP agent kept ready has its conversation open: it is not shown its sign-in again.
        if again && !acp {
            if let Some(shown) = live.sign_in.as_ref() {
                if let Err(why) = shown.show() {
                    self.emit(
                        ctx.task_id,
                        ctx.sid,
                        "note",
                        json!({"text": format!("{why}. The agent goes on without it."), "error": true}),
                    );
                }
            }
        }
        let Program {
            stdin,
            child,
            unit,
            lines,
            tail,
            errors,
            run,
        } = program;
        if let Some(unit) = &unit {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turns SET unit = ?1 WHERE id = ?2",
                    params![unit, ctx.turn_id],
                )
            });
        }
        lock(&tail).clear();
        *lock(&live.turn) = Some(TurnHandle {
            stdin: stdin.clone(),
            child: child.clone(),
            unit: unit.clone(),
            pending: HashMap::new(),
        });
        if key.is_some() {
            live.may_park.store(ctx.turn_id, Ordering::SeqCst);
        }
        // A stop that came while the program was being started found nothing to end. It is ended now.
        if live.stop_asked.load(Ordering::SeqCst) {
            end_program(&child);
            if let Some(unit) = &unit {
                kill_unit(unit);
            }
        }
        if again {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": "The agent was kept ready from the last turn: it goes on without starting again.", "kept_ready": true}),
            );
            self.note(
                ctx.task_id,
                "workroom",
                "agent.kept_ready",
                json!({"session": ctx.sid, "turn": ctx.turn_id, "resumes": ctx.resume}),
            );
        }
        // While Claude Code runs, a sign-in that another Claude session renews is shown in place of the old one, whose
        // token stops working then. Looked at twice a second.
        let watching = Arc::new(Watching::default());
        let renewed = Arc::new(AtomicUsize::new(0));
        let watcher = (!acp && live.sign_in.is_some()).then(|| {
            let (live, watching, renewed) = (live.clone(), watching.clone(), renewed.clone());
            std::thread::spawn(move || {
                let mut said = false;
                while watching.pause(Duration::from_millis(500)) {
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
                while watching.pause(Duration::from_millis(QUIET_LOOK_MS)) {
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
        let user_message = || {
            let mut content =
                vec![json!({"type": "text", "text": ctx.extra.text_after(&ctx.prompt)})];
            content.extend(ctx.extra.images.iter().map(|(kind, data, _)| {
                json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}})
            }));
            json!({"type": "user", "message": {"role": "user", "content": content}})
        };
        let first = match (acp, again) {
            (true, false) => vec![self.acp_first()],
            // A kept ACP agent's conversation is open: its prompt goes below.
            (true, true) => Vec::new(),
            // A kept Claude Code said what it offers when it started.
            (false, true) => vec![user_message()],
            // What the program offers (its models and commands) comes back first; it costs no call to the model.
            (false, false) => vec![
                json!({"type": "control_request", "request_id": OFFER_REQUEST, "request": {"subtype": "initialize"}}),
                user_message(),
            ],
        };
        for message in &first {
            if let Err(e) = self.send(live, ctx, message) {
                end.error = Some(e);
                break;
            }
        }
        if let Some(kept) = acp_kept {
            self.acp_again(live, ctx, &mut end, kept);
        }
        if !acp && end.error.is_none() {
            *lock(&live.steerable) = Some(ctx.clone());
        }
        // Read until the output ends; or, for a program that may be kept, until its answer asks for that and the
        // turn went well enough to keep it.
        let mut asked_to_keep = false;
        let mut parked = false;
        loop {
            match lines.recv_timeout(Duration::from_millis(100)) {
                Ok(warm::Out::Line(buf)) => {
                    heard.store(since.elapsed().as_millis() as u64, Ordering::SeqCst);
                    let line = String::from_utf8_lossy(&buf);
                    let line = line.trim_end_matches(['\n', '\r']);
                    if acp {
                        self.on_acp_line(live, ctx, line, &mut end);
                    } else {
                        self.on_line(live, ctx, line, &mut end);
                    }
                }
                Ok(warm::Out::TooLong) => {
                    end.error =
                        Some("the agent sent a line longer than 16 MiB; the turn was ended".into());
                    end_program(&child);
                    break;
                }
                Ok(warm::Out::End) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if !asked_to_keep && live.park.load(Ordering::SeqCst) >= ctx.turn_id {
                asked_to_keep = true;
                if self.keeps_after(live, &end) {
                    lock(&live.turn).take();
                    parked = true;
                    break;
                }
                // Not kept: the turn ends as any other, its program with it.
                close_input(live);
            }
        }
        watching.end();
        if let Some(watcher) = watcher {
            let _ = watcher.join();
        }
        if let Some(watch) = quiet_watch {
            let _ = watch.join();
        }
        if parked {
            self.take_sign_in_out(live, ctx);
            end.stderr = redact(&lock(&tail)).into_owned();
            let program = Program {
                stdin,
                child,
                unit,
                lines,
                tail,
                errors,
                run,
            };
            let conversation = self
                .row("sessions", ctx.sid)
                .ok()
                .and_then(|s| s["agent_session"].as_str().map(str::to_string))
                .unwrap_or_default();
            let acp_kept = acp.then(|| end.acp.kept());
            let secs = self.agents().warm_secs;
            match warm::keep(
                live,
                program,
                key.unwrap_or_default(),
                conversation,
                acp_kept,
                secs,
            ) {
                Ok(_) => {
                    end.parked = true;
                    self.warm_cap();
                    return end;
                }
                Err(not_kept) => {
                    let (program, why) = *not_kept;
                    // It could not be held still: it is not kept, and ends as any other turn's program.
                    eprintln!("workroom: the agent program was not kept ready: {why}");
                    *lock(&live.turn) = Some(TurnHandle {
                        stdin: program.stdin.clone(),
                        child: program.child.clone(),
                        unit: program.unit.clone(),
                        pending: HashMap::new(),
                    });
                    close_input(live);
                    return self.program_ended(live, ctx, program, end, None);
                }
            }
        }
        let program = Program {
            stdin,
            child,
            unit,
            lines,
            tail,
            errors,
            run,
        };
        self.program_ended(live, ctx, program, end, Some((quieted, quiet, renewed)))
    }

    /// Start the turn's program behind the session's fence.
    fn start_agent(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        argv: &[OsString],
    ) -> Result<Program, String> {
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
        let mut run = match lock(&live.fence).command(argv, now()) {
            Ok(run) => run,
            Err(e) => {
                self.take_sign_in_out(live, ctx);
                return Err(format!("the sandbox refused to start the agent: {e}"));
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
        warm::start(run).map_err(|e| {
            self.take_sign_in_out(live, ctx);
            format!("the sandbox program could not be started: {e}")
        })
    }

    /// Whether the turn's program is kept ready now that its answer asked for that: only after a turn that went as a
    /// finished one does (an answer that is no error, nothing stopped, refused or cut by a limit, no request waiting
    /// for the person, no person's message still to be answered in it).
    fn keeps_after(&self, live: &Live, end: &TurnEnd) -> bool {
        let answered = end
            .result
            .as_ref()
            .is_some_and(|r| !r["is_error"].as_bool().unwrap_or(false));
        let waits = lock(&live.turn)
            .as_ref()
            .is_some_and(|t| !t.pending.is_empty());
        answered
            && end.error.is_none()
            && end.limit.is_none()
            && !waits
            && lock(&live.steerable).is_none()
            && !live.stop_asked.load(Ordering::SeqCst)
            && !live.lingered.load(Ordering::SeqCst)
    }

    /// The turn's program has been told to end (or ended): wait for it, and say how the turn went from the program's
    /// side. `watched`: what the turn's watchers saw, when they ran.
    fn program_ended(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        program: Program,
        mut end: TurnEnd,
        watched: Option<(Arc<AtomicBool>, u64, Arc<AtomicUsize>)>,
    ) -> TurnEnd {
        // The rest of its output, which no turn reads any more.
        while let Ok(out) = program.lines.recv() {
            if matches!(out, warm::Out::End) {
                break;
            }
        }
        let status = loop {
            match lock(&program.child).try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break None,
            }
        };
        if let Some(errors) = program.errors {
            let _ = errors.join();
        }
        if let Some((quieted, quiet, renewed)) = watched {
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
        }
        self.take_sign_in_out(live, ctx);
        end.stderr = redact(&lock(&program.tail)).into_owned();
        if let Some(status) = status {
            end.outcome = Some(lock(&live.fence).outcome(&program.run, status));
        }
        end
    }
}

/// The text of the plain file at `path`, at most `max` bytes of it. A link there is not followed, and anything else
/// than a plain file (a pipe the agent left, that would hold the read) is not read.
fn plain_file_text(path: &Path, max: usize) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .ok()?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max as u64).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::plain_file_text;

    /// A project's instruction file is read as a plain file, up to the bytes left for it; a link or a pipe in its
    /// place is not read.
    #[test]
    fn an_instruction_file_is_read_plain_and_capped() {
        let dir = std::env::temp_dir().join(format!("wr-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "abcdef").unwrap();
        std::os::unix::fs::symlink(dir.join("AGENTS.md"), dir.join("CLAUDE.md")).unwrap();
        let fifo = dir.join("pipe.md");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        assert_eq!(
            plain_file_text(&dir.join("AGENTS.md"), 100).as_deref(),
            Some("abcdef")
        );
        assert_eq!(
            plain_file_text(&dir.join("AGENTS.md"), 3).as_deref(),
            Some("abc")
        );
        assert_eq!(plain_file_text(&dir.join("CLAUDE.md"), 100), None);
        assert_eq!(plain_file_text(&fifo, 100), None);
        assert_eq!(plain_file_text(&dir.join("none.md"), 100), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
