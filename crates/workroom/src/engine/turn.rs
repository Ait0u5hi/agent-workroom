//! A turn: one run of the agent program, from the prompt to the commit of what it wrote.

use super::*;
use std::sync::atomic::AtomicU64;

/// In plan mode the author changes no file, whatever the rules and grants say: the request is refused before them.
/// Once the person approved the agent's plan in this turn (`Live::plan_approved`), the task has left plan mode and
/// its requests go to the rules and grants as in the mode it is in now.
pub(super) fn plan_refuses(ctx: &TurnCtx, live: &Live, tool: &str) -> Option<&'static str> {
    (ctx.mode == "plan"
        && !live.plan_approved.load(Ordering::SeqCst)
        && rules::Kind::of(tool) == rules::Kind::Edits)
        .then_some(
        "The task is in plan mode: no file is changed until the person switches the mode. Propose the change instead.",
    )
}

/// In a turn that may only read the work (`access: read` on the task's step) a request to change a file, or to run
/// a command that does more than read, is refused before the rules and grants, whatever they say.
/// How often a running turn is looked at for `agent.quiet_minutes`.
const QUIET_LOOK_MS: u64 = 2000;

pub(super) fn reading_refuses(
    ctx: &TurnCtx,
    tool: &str,
    command: Option<&str>,
) -> Option<&'static str> {
    ctx.read_only
        .then(|| rules::read_only_refuses(tool, command))
        .flatten()
}

/// The id of Workroom's `initialize` control request to Claude Code, which it answers with its models and commands.
/// How a turn's outcome names the files that were put back for holding something shaped like a sign-in token.
const TOKENS_NOT_KEPT: &str = "these files hold what looks like a sign-in token and were not kept";

const OFFER_REQUEST: &str = "workroom-offer";
/// How much of a plan the person is shown with the request to start work on it.
const PLAN_SHOWN: usize = 60_000;
/// After its answer Claude Code is asked how full the conversation is, measured as it measures it itself: against
/// the point where it compacts the conversation, which on a model with a 1M window is well before 1M.
const CONTEXT_REQUEST: &str = "workroom-context";
/// How long the turn waits for that answer before it closes the program's input anyway (an older program may not
/// answer at all).
const CONTEXT_WAIT_MS: u64 = 3000;

/// What a turn's start writes to the database.
pub(super) struct TurnRow<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub prompt: &'a str,
    pub head: &'a str,
    pub read_only: bool,
    /// The waiting message the turn sends, which leaves the line as the turn is written.
    pub queued: Option<i64>,
}

/// A turn that was written: its id, its number in its session, the turns allowed past a budget that it used, and
/// the waiting message it sends as it was when it left the line.
pub(super) struct Begun {
    pub turn_id: i64,
    pub turn_no: i64,
    pub allowed: Vec<i64>,
    pub taken: Option<Value>,
}

/// Write a turn's start: the waiting message it sends taken out of the line, the turns it uses of those allowed past
/// a budget, the turn, its session running and the task working. One SQL transaction: a step that fails part-way
/// writes none of it, so no session is left running, and no task working, with no turn's thread behind it (every
/// later message would be refused as if a turn ran). `None` when the waiting message is not there any more.
pub(super) fn begin_in_db(
    c: &Connection,
    row: &TurnRow,
    take_allowed: impl FnOnce(&Connection) -> Result<Vec<i64>, String>,
) -> Result<Option<Begun>, String> {
    let tx = c
        .unchecked_transaction()
        .map_err(|e| format!("database: {e}"))?;
    // The waiting message is sent with its words and attachments as they are when it leaves the line: an edit made
    // after it was picked to go is what goes, not lost.
    let taken = match row.queued {
        Some(q) => match composer::take_queued(&tx, q)? {
            None => return Ok(None),
            taken => taken,
        },
        None => None,
    };
    let prompt = taken
        .as_ref()
        .and_then(|t| t["text"].as_str())
        .unwrap_or(row.prompt);
    let allowed = take_allowed(&tx)?;
    let turn_id = db::insert(
        &tx,
        "INSERT INTO turns (session_id, prompt, state, started_ts, head_start, read_only) VALUES (?1, ?2, 'running', ?3, ?4, ?5)",
        params![row.sid, prompt, now(), row.head, row.read_only],
    )?;
    db::exec(
        &tx,
        "UPDATE sessions SET state = 'running' WHERE id = ?1",
        params![row.sid],
    )?;
    super::task_state(&tx, row.task_id, TaskState::Working, "")?;
    let n = db::one(
        &tx,
        "SELECT COUNT(*) AS n FROM turns WHERE session_id = ?1",
        params![row.sid],
    )?;
    tx.commit().map_err(|e| format!("database: {e}"))?;
    Ok(Some(Begun {
        turn_id,
        turn_no: n.map_or(1, |n| n["n"].as_i64().unwrap_or(1)),
        allowed,
        taken,
    }))
}

impl Engine {
    pub(super) fn begin_turn(self: &Arc<Self>, sid: i64, text: &str, by: &str) -> R<i64> {
        self.begin_turn_with(sid, text, by, composer::Extra::default())
    }

    /// A turn whose prompt has files or images with it, or points at files of the work copy.
    pub(super) fn begin_turn_with(
        self: &Arc<Self>,
        sid: i64,
        text: &str,
        by: &str,
        mut extra: composer::Extra,
    ) -> R<i64> {
        // Every run of an agent comes through here: a follow-up, a workflow's step, an update and a retry as well as a start.
        self.require_consent()?;
        let _one_at_a_time = lock(&self.starting);
        let s = self.row("sessions", sid)?;
        let task_id = s["task_id"].as_i64().unwrap_or(0);
        let task = self.row("tasks", task_id)?;
        // Decided here, under the lock: two requests that arrive together cannot both start a turn in one task,
        // and no turn starts in a task that was merged or discarded meanwhile.
        if TaskState::is_closed(&task) {
            return Err(no(
                409,
                format!(
                    "this task is {}",
                    task["state"].as_str().unwrap_or("closed")
                ),
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        // Every session is its task's own. One an earlier version made for its built-in review (role `reviewer`)
        // is kept as history and takes no turn.
        let role = s["role"].as_str().unwrap_or("author").to_string();
        if role != "author" {
            return Err(no(
                409,
                "this session is a review that an earlier version of Workroom ran; it is kept to read and is not continued",
            ));
        }
        // A waiting message this turn is to send must wait still: one the person took back meanwhile starts nothing,
        // and nothing is changed for it. Asked here, before anything is put on the item; the message leaves the line
        // with the turn's own step, below.
        if let Some(q) = extra.queued {
            let waits = self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM queued WHERE id = ?1 AND task_id = ?2",
                    params![q, task_id],
                )
            })?;
            if waits.is_none() {
                return Err(no(404, "that message is not waiting any more"));
            }
        }
        // Whose turn it is, when no step's action starts it (a person's message, Workroom's own request): the
        // agent of the step the item is in, or the item's own where the step names none. The agent a step
        // before put on the item does not take it, and does not go on in its conversation.
        let decides = by == "person" || by == "workroom";
        // What that puts on the item, and the conversation it clears, are given back as they were when no turn
        // starts after all (a budget or a resting account refuses it, say): the next turn that does start finds the
        // switch still to make, and its agent is told what it takes over. That the agent took the turn is said only
        // once the turn is there.
        let before = (decides && Self::on_own_workflow(&task)).then(|| (task.clone(), s.clone()));
        let give_back = |e: Refusal| {
            if let Some((task, session)) = &before {
                self.agent_back(task, Some(session));
            }
            e
        };
        let mut switch = None;
        let (s, task) = if decides {
            switch = self.agent_for_turn(&task, sid, text).map_err(give_back)?;
            if let Some(sw) = &switch {
                if extra.preface.is_empty() {
                    extra.preface = sw.told.clone();
                }
            }
            (
                self.row("sessions", sid).map_err(give_back)?,
                self.row("tasks", task_id).map_err(give_back)?,
            )
        } else {
            (s, task)
        };
        // The item's account rests after its usage limit: where the person listed accounts to go on with
        // (`agent.fallback`), the item moves to the next one free, in a new conversation.
        let (s, task) = match self.fall_back(task_id, sid)? {
            Some(told) => {
                extra.preface = if extra.preface.is_empty() {
                    told
                } else {
                    format!("{told}\n\n{}", extra.preface)
                };
                (self.row("sessions", sid)?, self.row("tasks", task_id)?)
            }
            None => (s, task),
        };
        // The agent's last turn had files put back for a token: it is told first, whoever starts this turn.
        if let Some(note) = self.tokens_note(sid) {
            extra.preface = if extra.preface.is_empty() {
                note
            } else {
                format!("{note}\n\n{}", extra.preface)
            };
        }
        // Decided once, here, for the whole turn: a step whose `access` is `read` gives its agent the work to read
        // and nothing to change. It holds for every turn that starts while the task is in the step, whoever starts
        // it (the workflow, or a person's message).
        let read_only = self.step_reads(&task).map_err(give_back)?;
        // Before every turn: the settings' folder is bound by its path each time the program starts.
        write_wall(&self.home)
            .map_err(|e| no(500, e))
            .map_err(give_back)?;
        let agent = self.task_agent(task_id).map_err(give_back)?;
        agent
            .check_tools(&self.home)
            .map_err(|e| no(409, e))
            .map_err(give_back)?;
        // The person's budgets, before anything is made for the turn: one that is used up refuses it here. What
        // lets it through is used and said only once the turn is there, below.
        let budget = self.budget_gate(&task, &agent, by).map_err(give_back)?;
        // An account resting after its usage limit refuses the turn too, saying until when.
        self.rest_gate(task_id, &agent.id).map_err(give_back)?;
        let live = self.live_for(sid, &task, read_only).map_err(give_back)?;
        live.stop_asked.store(false, Ordering::SeqCst);
        live.lingered.store(false, Ordering::SeqCst);
        live.plan_approved.store(false, Ordering::SeqCst);
        let login = self.home.join("login").join(format!("s{sid}"));
        self.keep_login_link(&login, &agent);
        self.drop_agent_settings(&login, &agent, task_id, sid);
        // The commit the turn starts on: the one its work copy holds, which is what the agent sees. What the turn
        // says at its end is about the work from here on.
        let head = lock(&live.handed_from).clone();
        // The turn, its session running, the task working and the waiting message it sends out of the line: one step,
        // so that nothing reading the task between them sees a turn running in an idle task, or the message nowhere.
        let row = TurnRow {
            sid,
            task_id,
            prompt: text,
            head: &head,
            read_only,
            queued: extra.queued,
        };
        let begun = self
            .db(|c| begin_in_db(c, &row, |c| budget.take_allowed(c)))
            .map_err(give_back)?;
        let Some(Begun {
            turn_id,
            turn_no,
            allowed,
            taken,
        }) = begun
        else {
            return Err(give_back(no(404, "that message is not waiting any more")));
        };
        // The turn is there. It takes over from one its account's limit cut, which then does not start again.
        self.drop_resume(task_id);
        // And the agent that takes it over from another is said, on the item and in the record.
        if let Some(sw) = &switch {
            self.agent_switch_said(task_id, sid, sw);
        }
        // A waiting message goes as it was when it left the line, with what the person changed in it until then.
        let text = match &taken {
            Some(row) => {
                let stored = composer::Extra::stored_in(row);
                extra.images = stored.images;
                extra.files = stored.files;
                row["text"].as_str().unwrap_or(text).to_string()
            }
            None => text.to_string(),
        };
        let text = text.as_str();
        self.budget_passed(&budget);
        self.meter_begin(turn_id, &task, &agent, by);
        // Messages from other agents: those a wake took for this turn, and those that wait for the item, told before
        // what started the turn. They are the turn's, with their chain, before it can run; that they were given is
        // recorded once it has started, and they wait again if it does not.
        let handed = self.messages_for_turn(task_id, turn_id, &mut extra);
        extra.mentions =
            composer::mentions_in(text, Path::new(task["worktree"].as_str().unwrap_or("")));
        let ctx = TurnCtx {
            rules: agent.rules.clone(),
            sid,
            task_id,
            turn_id,
            turn_no,
            role: role.clone(),
            prompt: text.to_string(),
            resume: s["agent_session"].as_str().unwrap_or("").to_string(),
            cost_before: if s["agent_session"].as_str().unwrap_or("").is_empty() {
                0.0
            } else {
                s["agent_cost"]
                    .as_str()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(0.0)
            },
            kind: agent.kind,
            own_server: agent.server.is_some(),
            server_url: agent
                .server
                .as_ref()
                .map(|s| s.base_url())
                .unwrap_or_default(),
            model: task["model"].as_str().unwrap_or("").to_string(),
            effort: task["effort"].as_str().unwrap_or("").to_string(),
            // A turn that only reads accepts no edit without asking: it accepts none at all.
            mode: match task["mode"].as_str().unwrap_or("ask") {
                "accept-edits" if read_only => "ask".to_string(),
                mode => mode.to_string(),
            },
            read_only,
            head: head.clone(),
            worktree: PathBuf::from(task["worktree"].as_str().unwrap_or("")),
            extra,
            allowed,
            switch_told: switch.map(|sw| sw.told).unwrap_or_default(),
        };
        let attached = ctx.extra.shown();
        self.emit(
            task_id,
            sid,
            "prompt",
            // Who answers it, as the person reads it: the conversation names the turn's words after it.
            json!({"text": text, "by": by, "role": role, "turn": turn_id, "attachments": attached, "mentions": ctx.extra.mentions,
                "agent": self.speaker(task_id)}),
        );
        self.note(
            task_id,
            by,
            "prompt.send",
            json!({"session": sid, "turn": turn_id, "role": role, "resumes": ctx.resume, "text": clip(text, 2000), "head": head,
                "attachments": attached, "mentions": ctx.extra.mentions, "model": ctx.model, "effort": ctx.effort, "mode": ctx.mode}),
        );
        // The task was set working with the turn, above; pages hear it here, after the prompt.
        self.emit(
            task_id,
            0,
            "state",
            json!({"state": TaskState::Working.as_str(), "note": ""}),
        );
        let me = self.clone();
        let (live2, ctx2) = (live.clone(), ctx.clone());
        let started = std::thread::Builder::new()
            .name(format!("turn-{turn_id}"))
            .spawn(move || {
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let end = me.drive(&live, &ctx);
                    // What the agent said last, for the task's workflow: an outcome is read from it.
                    let said = end
                        .result
                        .as_ref()
                        .and_then(|r| r["result"].as_str())
                        .unwrap_or(&end.said)
                        .to_string();
                    if let Some(again) = me.finish(&live, &ctx, end) {
                        // An agent that took this turn over from another, and never got as far as a conversation
                        // to go on in, is told again what it takes over: the retry starts a new one.
                        let mut extra = composer::Extra::default();
                        let new_conversation = me
                            .row("sessions", ctx.sid)
                            .is_ok_and(|s| s["agent_session"].as_str().unwrap_or("").is_empty());
                        if new_conversation {
                            extra.preface = ctx.switch_told.clone();
                        }
                        if let Err(e) = me.begin_turn_with(ctx.sid, &again, "workroom", extra) {
                            me.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("The turn could not be started again: {}", e.text), "error": true}));
                            me.set_task(ctx.task_id, TaskState::Idle, &e.text);
                        }
                    } else if me.waits_for_reset(ctx.sid) {
                        // Cut by the account's usage limit: the turn starts again once the limit resets, and what
                        // follows a turn (the check, the workflow, waiting messages) follows that one.
                        return;
                    } else {
                        // The project's check, on what this turn committed.
                        me.check_after_turn(ctx.task_id);
                        // The task's workflow, when its step says what follows a turn.
                        me.flow_turn_end(ctx.task_id, ctx.turn_id, &said);
                        // A team chat's agent: its answer goes into the room, and the next one speaks.
                        me.room_turn_end(ctx.task_id, ctx.turn_id, &said);
                    }
                    // A message the person wrote while this turn ran goes now.
                    me.send_queued(ctx.task_id);
                    // Else a message from another agent that waits and asks for an answer starts the next turn.
                    me.messages_after_turn(ctx.task_id);
                    // When nothing more runs on the item now, the bell says it waits for the person (or failed).
                    me.notice_after_turn(ctx.task_id, ctx.turn_id, &said);
                }));
                if ran.is_err() {
                    me.abandon_turn(&live, &ctx, "Workroom hit a fault of its own in this turn");
                }
            });
        if let Err(e) = started {
            self.messages_back(turn_id, &handed);
            // The waiting message it was to send is put back in the line, where what sent it finds it and gives it
            // back to the person: it is not lost with a turn that never ran.
            if let Some(row) = &taken {
                if let Err(why) = self.db(|c| composer::queued_back(c, row)) {
                    eprintln!(
                        "workroom: a waiting message could not be put back: {}",
                        why.text
                    );
                }
            }
            self.abandon_turn(&live2, &ctx2, "the turn's thread could not be started");
            return Err(no(500, format!("the turn could not be started: {e}")));
        }
        self.messages_told(task_id, turn_id, &handed);
        Ok(turn_id)
    }

    /// A turn that cannot go on for a reason of Workroom's own: its program is ended and the session is left in a
    /// state the person can go on from.
    pub(super) fn abandon_turn(&self, live: &Arc<Live>, ctx: &TurnCtx, why: &str) {
        self.take_sign_in_out(live, ctx);
        if let Some(h) = lock(&live.turn).take() {
            end_program(&h.child);
            if let Some(unit) = &h.unit {
                kill_unit(unit);
            }
        }
        lock(&live.fence).stop();
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE turns SET state = 'failed', outcome = ?1, ended_ts = ?2 WHERE id = ?3 AND state = 'running'",
                params![why, now(), ctx.turn_id],
            )?;
            db::exec(
                c,
                "UPDATE sessions SET state = 'idle' WHERE id = ?1",
                params![ctx.sid],
            )?;
            db::exec(
                c,
                "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE turn_id = ?2 AND state = 'pending'",
                params![now(), ctx.turn_id],
            )
        });
        self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("The turn failed: {why}. The agent's processes were ended; send a follow-up to go on."), "error": true}));
        let reported = crate::budgets::Reported {
            no_cost: crate::budgets::NEVER_ENDED.into(),
            no_tokens: crate::budgets::NEVER_ENDED.into(),
            ..Default::default()
        };
        self.meter_finish(ctx.turn_id, "failed", &reported);
        self.note(
            ctx.task_id,
            "workroom",
            "turn.end",
            json!({"session": ctx.sid, "turn": ctx.turn_id, "role": ctx.role, "state": "failed", "outcome": why,
                "usage": reported.json()}),
        );
        self.set_task(ctx.task_id, TaskState::Idle, why);
    }

    /// Give the running Claude Code turn the person's waiting messages (or only the one `only` names), in their
    /// order. It reads them in once its tool calls end, within the same turn. Returns how many went in.
    pub(super) fn steer(&self, live: &Live, only: Option<i64>) -> usize {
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

    pub(super) fn send(&self, live: &Live, ctx: &TurnCtx, value: &Value) -> Result<(), String> {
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
    pub(super) fn drive(&self, live: &Arc<Live>, ctx: &TurnCtx) -> TurnEnd {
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
    fn claude_argv(&self, agent: &AgentEntry, ctx: &TurnCtx) -> Vec<OsString> {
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
    pub(super) fn org_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.row("tasks", ctx.task_id).ok()?;
        let name = task["org_name"].as_str().unwrap_or("").trim();
        let notes = task["org_notes"].as_str().unwrap_or("").trim();
        (!notes.is_empty()).then(|| {
            format!("\n\nThis task belongs to the person's organization {name:?}. Its standing notes, which you follow:\n\n{notes}")
        })
    }

    /// What the agent is told before its next prompt when its last turn's files were put back for holding something
    /// shaped like a sign-in token ([`tokens_note_of`]).
    fn tokens_note(&self, sid: i64) -> Option<String> {
        self.db(|c| tokens_note_of(c, sid)).ok().flatten()
    }

    /// The instructions of the named agent the task was started as, as they were when the task was made, for its
    /// author. They are the person's words, so they come before the project's file.
    pub(super) fn named_agent_note(&self, ctx: &TurnCtx) -> Option<String> {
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
    pub(super) fn project_notes(&self, ctx: &TurnCtx) -> Option<String> {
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
    fn run_agent(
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
        let quiet = self.agents().quiet_secs;
        let heard = Arc::new(AtomicU64::new(ledger::record::now_ts()));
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
                    let at = ledger::record::now_ts();
                    if waits_for_person {
                        heard.store(at, Ordering::SeqCst);
                    } else if at.saturating_sub(heard.load(Ordering::SeqCst)) >= quiet {
                        quieted.store(true, Ordering::SeqCst);
                        end_program(&child);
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
                        heard.store(ledger::record::now_ts(), Ordering::SeqCst);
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

    pub(super) fn on_line(&self, live: &Arc<Live>, ctx: &TurnCtx, line: &str, end: &mut TurnEnd) {
        if line.trim().is_empty() {
            return;
        }
        // Before anything is stored or shown: a sign-in token an agent printed goes no further than this line.
        let line = &*redact(line);
        self.frame(ctx, "in", line);
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "raw",
                json!({"text": clip(line, 2000)}),
            );
            return;
        };
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        match v["type"].as_str().unwrap_or("") {
            "system" if v["subtype"] == "init" && !end.init_seen => {
                end.init_seen = true;
                self.report(
                    task_id,
                    json!({"model_now": v["model"], "mode_now": v["permissionMode"]}),
                );
                let id = v["session_id"].as_str().unwrap_or("");
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE sessions SET agent_session = ?1 WHERE id = ?2",
                        params![id, sid],
                    )
                });
                let how = if ctx.resume.is_empty() {
                    "a new conversation"
                } else {
                    "its conversation resumed"
                };
                // Named as the person named it ("Qwen 4 on this machine"), with the program that runs it.
                let who = self.account_name(&self.agent_id(task_id));
                let program = format!(
                    "{} {}",
                    AgentKind::Claude.name(),
                    v["claude_code_version"].as_str().unwrap_or("")
                );
                let program = program.trim_end();
                let who = if who == AgentKind::Claude.name() {
                    program.to_string()
                } else {
                    format!("{who} ({program})")
                };
                self.emit(
                    task_id,
                    sid,
                    "note",
                    // The program has started and asks its model next: until a word of the model's comes, the turn
                    // waits for the model (on a server of the person's own, that server), which is all Workroom knows.
                    json!({"text": format!("Agent started: {who}, model {}, {how}.", v["model"].as_str().unwrap_or("?")),
                        "waiting": if self.agent_of_task(task_id).is_ok_and(|a| a.server.as_ref().is_some_and(|s| s.key.is_none())) { "server" } else { "model" }}),
                );
            }
            "rate_limit_event" => {
                if let Some(limit) = super::rest::limit_of(&v) {
                    end.limit = Some(limit);
                }
            }
            "assistant" => {
                // A subagent's answers have a context of their own.
                if v["parent_tool_use_id"].is_null() {
                    if let Some(used) = composer::context_used(&v["message"]["usage"]) {
                        let model = v["message"]["model"].as_str().unwrap_or("").to_string();
                        end.model.clone_from(&model);
                        end.context = Some((used, model));
                    }
                }
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str().unwrap_or("") {
                        "text" => {
                            let text = block["text"].as_str().unwrap_or("");
                            if !text.trim().is_empty() {
                                end.said = text.to_string();
                                self.emit(task_id, sid, "say", json!({"text": clip(text, 20000)}));
                            }
                        }
                        "thinking" => {
                            let text = block["thinking"].as_str().unwrap_or("");
                            if !text.trim().is_empty() {
                                self.emit(task_id, sid, "think", json!({"text": clip(text, 4000)}));
                            }
                        }
                        "tool_use" => {
                            self.emit(
                                task_id,
                                sid,
                                "tool",
                                json!({"id": block["id"], "name": block["name"], "input": clip_value(&block["input"], 3000)}),
                            );
                        }
                        _ => {}
                    }
                }
            }
            "user" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let text = match &block["content"] {
                        Value::String(s) => s.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .filter_map(|p| p["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                        _ => String::new(),
                    };
                    self.emit(
                        task_id,
                        sid,
                        "tool_result",
                        json!({"id": block["tool_use_id"], "text": clip(&text, 3000), "is_error": block["is_error"].as_bool().unwrap_or(false)}),
                    );
                }
                // A tool call has ended: what the person wrote meanwhile goes in now, as Claude Code passes a
                // message typed while it works to the model once its tool calls end, within the same turn.
                if v["parent_tool_use_id"].is_null() {
                    self.steer(live, None);
                    self.steer_messages(live);
                }
            }
            "control_request" => self.on_control(live, ctx, &v),
            "control_response" if v["response"]["request_id"] == OFFER_REQUEST => {
                // The program's models and commands. Its account is not kept.
                let r = &v["response"]["response"];
                if v["response"]["subtype"] == "success" {
                    let offer = composer::claude_offer(r);
                    // A newer list than the one asked for at start (the program may have updated itself) is what
                    // a new task's menu shows from now on.
                    self.refresh_offer(task_id, &offer);
                    self.report(task_id, offer);
                }
            }
            "control_response" if v["response"]["request_id"] == CONTEXT_REQUEST => {
                if v["response"]["subtype"] == "success" {
                    if let Some(context) = composer::claude_context(&v["response"]["response"]) {
                        self.report(task_id, json!({"context": context}));
                    }
                }
                self.close_after_result(live);
            }
            "result" => {
                // Claude Code has more of the person's messages to answer, each its own answer in this turn.
                let more = v["queued_turn_count"].as_i64().unwrap_or(0) > 0;
                if !more {
                    *lock(&live.steerable) = None;
                }
                // What the last answer read and wrote, of the model's whole window: shown until the program says
                // how it counts.
                if let Some((used, model)) = end.context.take() {
                    let size = composer::context_size(&v["modelUsage"], &model);
                    self.report(task_id, json!({"context": {"used": used, "size": size}}));
                }
                self.emit(
                    task_id,
                    sid,
                    "result",
                    json!({
                        "subtype": v["subtype"], "is_error": v["is_error"], "text": clip(v["result"].as_str().unwrap_or(""), 20000),
                        // On a model server of the person's own the program's cost is an estimate from another
                        // company's price list: it is not shown, and `no_cost` says why.
                        "cost_usd": v["total_cost_usd"].as_f64().filter(|_| !ctx.own_server).map(|t| turn_cost(t, end.result.as_ref()
                            .and_then(|r| r["total_cost_usd"].as_f64()).unwrap_or(ctx.cost_before))),
                        "no_cost": if ctx.own_server { super::budgets::SERVER_NO_COST } else { "" },
                        "num_turns": v["num_turns"], "duration_ms": v["duration_ms"],
                    }),
                );
                // What this answer used: a result's `usage` is of the one answer, so a turn with several adds up.
                super::budgets::add_claude_usage(end, &v);
                end.result = Some(v);
                if more {
                    return;
                }
                let ask = json!({"type": "control_request", "request_id": CONTEXT_REQUEST,
                    "request": {"subtype": "get_context_usage", "detail": "summary"}});
                if self.send(live, ctx, &ask).is_err() {
                    self.close_after_result(live);
                } else {
                    let (live, input) = (live.clone(), turn_input(live));
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(CONTEXT_WAIT_MS));
                        if let Some(input) = input {
                            close_turn_input(&live, input);
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// The turn is over: closing the program's input lets it end. One that stays anyway is ended after a grace
    /// period, so a turn always ends.
    pub(super) fn close_after_result(&self, live: &Arc<Live>) {
        close_input(live);
    }

    /// The agent asks to use a tool. A rule or the role answers at once; otherwise a person is asked in the page.
    pub(super) fn on_control(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value) {
        let request_id = v["request_id"].as_str().unwrap_or("").to_string();
        let req = &v["request"];
        if req["subtype"] != "can_use_tool" {
            let refuse = json!({"type": "control_response", "response": {"subtype": "error", "request_id": request_id,
                "error": "Workroom does not handle this request"}});
            let _ = self.send(live, ctx, &refuse);
            return;
        }
        let tool = req["tool_name"].as_str().unwrap_or("?").to_string();
        let input = req["input"].clone();
        // The tool call this request is for, as the conversation showed it: the page puts the answer on that step.
        let call = req["tool_use_id"].clone();
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let auto = |allowed: bool, why: &str| {
            let response = if allowed {
                allow_response(&request_id, input.clone())
            } else {
                deny_response(&request_id, why)
            };
            let _ = self.send(live, ctx, &response);
            let decision = if allowed { "allow" } else { "deny" };
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"tool": tool, "decision": decision, "by": "rule", "message": why, "input": clip_value(&input, 600), "call": call}),
            );
            self.note(
                task_id,
                "workroom",
                "permission.rule",
                json!({"session": sid, "tool": tool, "decision": decision, "why": why, "what": summarize(&tool, &input)}),
            );
        };
        if names_sign_in(&input) {
            return auto(false, "This request names the agent's sign-in file. Tools do not read, copy or change it.");
        }
        let agent = match self.agent_of_task(task_id) {
            Ok(agent) => agent,
            Err(e) => {
                return auto(
                    false,
                    &format!(
                        "The project's settings could not be read ({}), so nothing is allowed.",
                        e.text
                    ),
                )
            }
        };
        if let Some(why) = plan_refuses(ctx, live, &tool) {
            return auto(false, why);
        }
        let command = rules::command_of(&tool, &input);
        if let Some(why) = reading_refuses(ctx, &tool, command.as_deref()) {
            return auto(false, why);
        }
        match rules::decide(
            &tool,
            command.as_deref(),
            &self.grants(task_id),
            &agent.rules.stricter(&ctx.rules),
        ) {
            Decision::Allow(why) => auto(true, why),
            Decision::Deny(why) => auto(false, why),
            Decision::Ask => {
                // A plan is read whole before it is approved; other input shows its start.
                let shown = clip_value(
                    &input,
                    if tool == rules::PLAN_TOOL {
                        PLAN_SHOWN
                    } else {
                        6000
                    },
                );
                let stored = shown.to_string();
                let Ok(perm_id) = self.db(|c| {
                    db::insert(
                        c,
                        "INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, asked_ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
                        params![sid, task_id, ctx.turn_id, request_id, tool, stored, now()],
                    )
                }) else {
                    return auto(false, "Workroom could not store the request, so it was refused.");
                };
                if let Some(h) = lock(&live.turn).as_mut() {
                    h.pending.insert(
                        perm_id,
                        Pending::Claude {
                            request_id: request_id.clone(),
                            input: input.clone(),
                        },
                    );
                }
                self.emit(
                    task_id,
                    sid,
                    "ask",
                    json!({"permission_id": perm_id, "tool": tool, "input": shown, "description": req["description"],
                        "question": tool == rules::QUESTION_TOOL, "call": call}),
                );
                self.note(
                    task_id,
                    &self.agent_actor(task_id),
                    "permission.ask",
                    json!({"session": sid, "permission": perm_id, "tool": tool, "what": summarize(&tool, &input)}),
                );
                self.notice_ask(task_id, perm_id, &tool, &summarize(&tool, &input));
            }
        }
    }

    /// The turn's program has ended: bring the work back, commit it, and say how it went.
    /// The turn's program has ended. Returns a prompt when the turn is to be started again by Workroom itself.
    pub(super) fn finish(&self, live: &Arc<Live>, ctx: &TurnCtx, end: TurnEnd) -> Option<String> {
        *lock(&live.steerable) = None;
        let unit = lock(&live.turn).as_ref().and_then(|h| h.unit.clone());
        let again = self.finish_turn(live, ctx, end);
        if let Some(unit) = unit {
            forget_unit(&unit);
        }
        again
    }

    /// Returns a prompt when the turn is to be started again by Workroom itself (the sign-in was lost in it).
    pub(super) fn finish_turn(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        end: TurnEnd,
    ) -> Option<String> {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        self.say_remote_settings(task_id, sid);
        lock(&live.turn).take();
        let stopped = live.stop_asked.load(Ordering::SeqCst);
        let lingered = live.lingered.load(Ordering::SeqCst);
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE turn_id = ?2 AND state = 'pending'",
                params![now(), ctx.turn_id],
            )
        });
        let result = end.result.as_ref();
        let is_error = result.is_some_and(|r| r["is_error"].as_bool().unwrap_or(false));
        let ok =
            result.is_some() && !is_error && (end.outcome == Some(Outcome::Program(0)) || lingered);
        // The sandbox refused the program or ended before it started (its socket was gone, say): the agent did
        // nothing and used nothing, and the meter says so, so that no budget counts it as a turn.
        let never_started = !stopped
            && result.is_none()
            && end.tokens.is_none()
            && matches!(end.outcome, Some(Outcome::Fence(_)));
        let (mut state, mut outcome) = if stopped {
            ("stopped", "stopped by a person".to_string())
        } else if ok && lingered {
            (
                "done",
                "finished (the program kept running after its result and was ended)".to_string(),
            )
        } else if ok {
            ("done", "finished".to_string())
        } else {
            let mut why = match (&end.error, &end.outcome) {
                (Some(e), _) => e.clone(),
                (_, Some(Outcome::Fence(why))) => {
                    format!("the sandbox did not start the agent: {why}")
                }
                (_, Some(Outcome::Program(code))) => {
                    format!("the agent program ended with code {code}")
                }
                (_, Some(Outcome::Killed(signal))) => {
                    format!("the agent program was ended by signal {signal}")
                }
                (_, Some(Outcome::Unrecorded(code))) => {
                    format!("the sandbox ended with code {code} and no record of the program")
                }
                (_, None) => "the agent program could not be waited for".to_string(),
            };
            if let Some(r) = result.filter(|_| is_error) {
                why.push_str(&format!(
                    "; it reported: {}",
                    clip_ends(
                        r["result"]
                            .as_str()
                            .unwrap_or(r["subtype"].as_str().unwrap_or("an error")),
                        600
                    )
                ));
            }
            if !end.stderr.trim().is_empty() {
                why.push_str(&format!(
                    "; it wrote: {}",
                    clip_ends(end.stderr.trim(), 1200)
                ));
            }
            if let Some(said) = bridge_named(&why, &ctx.server_url) {
                why.push_str(&said);
            }
            ("failed", why)
        };
        // Claude Code counts a resumed conversation's cost from its start, so the turn's own is what was added.
        let total = result.and_then(|r| r["total_cost_usd"].as_f64());
        // What the program reported and nothing else, for the meter, the turn's row, the record and the page alike.
        // No cost reported is unknown, not 0; so is Claude Code's estimate on a model server of the person's own.
        let reported =
            super::budgets::reported_of(ctx, &end, total.map(|t| turn_cost(t, ctx.cost_before)));
        let cost = reported.cost_usd;
        // The sign-in was lost in this turn: once, Workroom starts the turn again by itself.
        let sign_in_lost = state == "failed" && SIGN_IN_LOST.iter().any(|w| outcome.contains(w));
        let retry = sign_in_lost && lock(&self.retried).insert(sid);
        // The account's usage limit refused the turn: said by an event, else in the program's last words.
        let limit = if state == "failed" && !stopped && !sign_in_lost {
            end.limit.clone().or_else(|| {
                super::rest::limit_in_words(&outcome).then(|| super::rest::Limit {
                    kind: String::new(),
                    until: None,
                })
            })
        } else {
            None
        };
        if !retry {
            lock(&self.retried).remove(&sid);
        }

        let mut commit = String::new();
        // What went wrong with the work itself. It fails the turn: "finished" is never said over work that did
        // not come back or was not committed.
        let mut problem: Option<String> = None;
        if ctx.read_only {
            // A turn that only reads leaves nothing to bring back: its work copy was read-only where the agent
            // saw it. Nothing is copied out and nothing is committed, so nothing the program did, by whatever
            // way, reaches the task's worktree or its branch. The sandbox and its copy end with the turn.
            self.note(
                task_id,
                "workroom",
                "work.read_only",
                json!({"session": sid, "turn": ctx.turn_id, "head": worktree::head(&ctx.worktree).unwrap_or_default()}),
            );
            self.drop_live(sid, true);
        } else {
            let mut brought = Vec::new();
            // Files the take-back left out, and whether a file was put back for holding a token (below).
            let mut left_out_n = 0;
            let mut tokens_put_back = false;
            let mut fence = lock(&live.fence);
            let gone = wall::drop_placeholders(fence.work_copy(), &ctx.worktree);
            let taken = fence.take_back();
            drop(fence);
            self.say_placeholders(task_id, sid, gone);
            match taken {
                Ok(receipt) => {
                    let rep = receipt.report();
                    let left_out: Vec<Value> = rep
                        .left_out
                        .iter()
                        .map(|(p, why)| json!([p, why]))
                        .collect();
                    if rep.changed() || !left_out.is_empty() {
                        self.emit(
                            task_id,
                            sid,
                            "note",
                            json!({"text": format!("Out of the sandbox: {} files written, {} removed, {} left out.",
                                rep.written.len(), rep.removed.len(), left_out.len()),
                                "lines": takeback_lines(&ctx.worktree, &rep.written, &rep.removed, &rep.left_out)}),
                        );
                    }
                    self.note(
                        task_id,
                        "workroom",
                        "work.takeback",
                        json!({"session": sid, "turn": ctx.turn_id, "written": rep.written.len(), "removed": rep.removed.len(),
                            "kept_host": rep.kept_host.len(), "left_out": left_out, "bytes": rep.bytes}),
                    );
                    let _ = self.db(|c| db::exec(c, "UPDATE sessions SET work_pending = '' WHERE id = ?1 AND work_pending != ''", params![sid]));
                    brought = rep.written.clone();
                    left_out_n = rep.left_out.len();
                    let kind = self
                        .agent_of_task(task_id)
                        .map(|a| a.kind)
                        .unwrap_or(AgentKind::Claude);
                    let settings: Vec<&String> = rep
                        .written
                        .iter()
                        .filter(|p| kind.project_settings().iter().any(|s| p.starts_with(s)))
                        .collect();
                    if !settings.is_empty() {
                        let text = if kind == AgentKind::Claude {
                            format!("The agent wrote Claude settings files into the work ({}). Workroom's sessions do not load them, but your own claude in this repository would. Look at them in the diff.",
                                settings.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", "))
                        } else {
                            format!("The agent wrote settings files of {} into the work ({}). The program reads such files from its working folder, so they can change what it does in this task's next turns, and in your own runs of it in this repository. Look at them in the diff.",
                                kind.name(), settings.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", "))
                        };
                        self.emit(task_id, sid, "note", json!({"text": text, "error": true}));
                    }
                }
                Err(e) => {
                    let work = self
                        .home
                        .join("sessions")
                        .join(format!("s{sid}"))
                        .join("work");
                    let text = format!("the work could not be brought out of the sandbox: {e}. It is still in the sandbox's work copy ({}); ask the agent to make it smaller, or copy it out by hand", work.display());
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": format!("Not brought back: {text}."), "error": true}),
                    );
                    self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "take-back", "why": clip(&e.to_string(), 1000), "work_copy": work.to_string_lossy()}));
                    let _ = self.db(|c| {
                        db::exec(
                            c,
                            "UPDATE sessions SET work_pending = ?1 WHERE id = ?2",
                            params![clip(&e.to_string(), 600), sid],
                        )
                    });
                    problem = Some(text);
                }
            }
            // A file that holds something shaped like a sign-in token is not kept and not committed.
            let mut unchecked = None;
            match self.drop_tokens(task_id, sid, &ctx.worktree, &brought) {
                Ok(None) => {}
                Ok(Some(text)) => {
                    problem = Some(text);
                    tokens_put_back = true;
                }
                Err(e) => unchecked = Some(e),
            }
            // A merge of the base branch that is in progress here (an update with conflicts) is concluded by this
            // commit, unless a file still has both sides marked.
            let merging = worktree::merge_head(&ctx.worktree);
            let marked = still_marked(&ctx.worktree).unwrap_or_else(|e| {
                unchecked.get_or_insert(e);
                Vec::new()
            });
            if let Some(why) = unchecked {
                let text = format!("the work is in the worktree and was not committed, because it could not be checked: {why}");
                self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": format!("Not committed: {text}."), "error": true}),
                );
                self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "check", "why": clip(&why, 1000)}));
                problem.get_or_insert(text);
            } else if !marked.is_empty() {
                let text = format!("these files still have conflict markers, so the update is not concluded: {}. Send a follow-up asking the agent to resolve them", marked.join(", "));
                self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": format!("Not committed: {text}."), "error": true}),
                );
                self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "conflict markers", "files": marked}));
                problem.get_or_insert(text);
            } else {
                // Named after the item, and the step of its workflow the turn ran in: not after the first line
                // of what the agent was told, which is the same for every item that passes a step.
                let message = {
                    let task = self.row("tasks", task_id).unwrap_or(Value::Null);
                    let step = Some(&task)
                        .filter(|t| Self::on_own_workflow(t))
                        .and_then(|t| {
                            let parsed = self
                                .version(t["workflow_sha"].as_str().unwrap_or(""))
                                .ok()?;
                            let id = t["step"].as_str().unwrap_or("");
                            let step = super::workflows::step_of(&parsed, id)?;
                            Some(step["name"].as_str().unwrap_or(id).to_string())
                        });
                    // A merged item that a message reopened does new work: named after that message.
                    let again = self.flow_kept(task_id, "reopened");
                    commit_message(
                        task_id,
                        task["title"].as_str().unwrap_or(""),
                        again["message"].as_str(),
                        step.as_deref(),
                        ctx.turn_no,
                    )
                };
                let done = worktree::commit_work(&ctx.worktree, &message, &self.agent_id(task_id));
                if let Ok(c) = &done {
                    self.left_out_build_output(task_id, sid, ctx.turn_id, &c.left_out, &brought);
                }
                match done.map(|c| c.commit) {
                    Ok(Some(sha)) => {
                        self.emit(task_id, sid, "note", json!({"text": if self.is_chat(task_id) { format!("Kept the chat's files: {}.", &sha[..sha.len().min(10)]) } else { format!("Committed on the task's branch: {}.", &sha[..sha.len().min(10)]) }}));
                        self.note(
                            task_id,
                            "workroom",
                            "work.commit",
                            json!({"session": sid, "turn": ctx.turn_id, "commit": sha, "concludes_update": merging.is_some()}),
                        );
                        if let Some(base_tip) = &merging {
                            let _ = self.db(|c| {
                                db::exec(
                                    c,
                                    "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                                    params![base_tip, task_id],
                                )
                            });
                            self.emit(task_id, sid, "note", json!({"text": "The update from the base branch is concluded: the conflicts are resolved and committed."}));
                        }
                        commit = sha;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        let text =
                            format!("the work is in the worktree but could not be committed: {e}");
                        self.emit(
                            task_id,
                            sid,
                            "note",
                            json!({"text": format!("Not committed: {text}."), "error": true}),
                        );
                        self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "commit", "why": clip(&e, 1000)}));
                        problem.get_or_insert(text);
                    }
                }
            }
            // A file put back for holding a token is back in the worktree as it was, but the sandbox's copy still
            // has it as the agent wrote it. The next take-back would then read the agent's fix of it as "changed on
            // the host" and leave it out, every turn after, while the turns went on as if it were there. So this
            // sandbox ends now and the next turn's is made from the worktree, where the agent finds the file as it
            // is; the next prompt says why (`tokens_note`). Anything else the take-back left out is set aside whole.
            if tokens_put_back {
                if left_out_n > 0 {
                    let why = format!("{left_out_n} files were left out of a take-back in which files holding a sign-in token were put back");
                    let _ = self.db(|c| {
                        db::exec(
                            c,
                            "UPDATE sessions SET work_pending = ?1 WHERE id = ?2",
                            params![why, sid],
                        )
                    });
                    self.drop_live(sid, false);
                } else {
                    self.drop_live(sid, true);
                }
            }
        }
        let head_end = worktree::head(&ctx.worktree).unwrap_or_default();
        // The work copy now holds what the turn left the branch at, when the branch moved by nothing but this turn's
        // own commit. Otherwise it is not taken to hold any commit, and the next turn gets a new sandbox.
        if !ctx.read_only {
            let own = crate::workflows::commit_of_turn(
                &ctx.head,
                &head_end,
                &commit,
                worktree::parent(&ctx.worktree, &head_end).as_deref(),
            );
            *lock(&live.handed_from) = own.unwrap_or_default();
        }
        if !head_end.is_empty() {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                    params![head_end, task_id],
                )?;
                // Where the turn left the branch: what the turn said at its end is about this commit.
                db::exec(
                    c,
                    "UPDATE turns SET head_end = ?1 WHERE id = ?2",
                    params![head_end, ctx.turn_id],
                )
            });
        }
        if let Ok(agent) = self.agent_of_task(task_id) {
            self.keep_login_link(&self.home.join("login").join(format!("s{sid}")), &agent);
        }
        if let Some(text) = &problem {
            if state == "done" {
                state = "failed";
                outcome = text.clone();
            } else {
                outcome = format!("{outcome}; {text}");
            }
        }

        let network: BTreeMap<String, Value> = live
            .egress
            .as_ref()
            .map(|e| e.summary())
            .unwrap_or_default()
            .into_iter()
            .map(|(place, (passed, refused))| {
                (
                    place,
                    json!({"passed": passed, "refused_or_failed": refused}),
                )
            })
            .collect();
        let lost = state == "failed"
            && (end.stderr.contains("No conversation found")
                || outcome.contains("No conversation found"));
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE turns SET state = ?1, outcome = ?2, commit_sha = ?3, cost_usd = ?4, no_cost = ?5, ended_ts = ?6 WHERE id = ?7",
                params![state, outcome, commit, cost.unwrap_or(0.0), reported.no_cost, now(), ctx.turn_id],
            )?;
            db::exec(
                c,
                "UPDATE sessions SET state = 'idle', cost_usd = cost_usd + ?1, \
                 no_cost = CASE WHEN ?2 = '' THEN no_cost ELSE ?2 END WHERE id = ?3",
                params![cost.unwrap_or(0.0), reported.no_cost, sid],
            )?;
            if let Some(total) = total {
                db::exec(c, "UPDATE sessions SET agent_cost = ?1 WHERE id = ?2", params![total.to_string(), sid])?;
            }
            if lost {
                db::exec(c, "UPDATE sessions SET agent_session = '', agent_cost = '' WHERE id = ?1", params![sid])?;
            }
            Ok(())
        });
        self.meter_finish(
            ctx.turn_id,
            if never_started {
                crate::budgets::NOT_STARTED
            } else {
                state
            },
            &reported,
        );
        if never_started {
            self.budget_give_back(task_id, ctx.turn_id, &ctx.allowed);
        }
        if state == "failed" && problem.is_none() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("The turn failed: {outcome}"), "error": true}),
            );
        }
        if lost {
            self.emit(task_id, sid, "note", json!({"text": "The agent could not find its earlier conversation. The next prompt starts a new one in the same worktree."}));
        }
        self.note(
            task_id,
            "workroom",
            "turn.end",
            json!({
                "session": sid, "turn": ctx.turn_id, "role": ctx.role, "state": state, "outcome": clip_ends(&outcome, 1500),
                // null with `no_cost` saying why, where the program reported no cost that Workroom keeps
                "cost_usd": cost, "no_cost": reported.no_cost, "num_turns": result.map(|r| r["num_turns"].clone()), "commit": commit, "network": network,
                // What the program itself reported for the turn, as the meter keeps it: null is "it did not say".
                "usage": reported.json(), "account": self.agent_id(task_id),
                "head_start": ctx.head, "head_end": head_end,
                "started_again": retry,
            }),
        );
        if retry {
            self.emit(task_id, sid, "note", json!({"text": "The agent lost its sign-in in this turn: another Claude session renewed it meanwhile, and an agent in a sandbox cannot renew. Workroom starts the turn again, once."}));
            return Some(format!(
                "Your last turn was cut off when the sign-in was renewed. Nothing is lost: go on from where you were. The request was:\n\n{}",
                ctx.prompt
            ));
        }
        if let Some(limit) = &limit {
            let said = self.rest_after(task_id, sid, &self.agent_id(task_id), limit, &ctx.prompt);
            // Another account of `agent.fallback` is free: the cut turn starts again now, on it, not at the reset.
            if self.fallback_to(task_id).is_some() {
                self.drop_resume(task_id);
                return Some(format!(
                    "Your last turn was cut off because the account reached its usage limit. Nothing of the work is lost: go on from where it is. The request was:\n\n{}",
                    ctx.prompt
                ));
            }
            self.emit(task_id, sid, "note", json!({"text": said, "error": true}));
            self.set_task(task_id, TaskState::Idle, &clip_ends(&said, 300));
            return None;
        }
        if sign_in_lost {
            self.emit(task_id, sid, "note", json!({"text": "The agent could not sign in, twice. Run `claude` yourself once in a terminal to renew the sign-in, then send a follow-up.", "error": true}));
        }
        // A finished task that was asked something, and changed nothing, is finished still: nothing waits for the person.
        if state == "done" && self.nothing_since_merge(task_id) {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": "Nothing changed in this turn, so the task stays finished. Ask for a change and it reopens again."}),
            );
            self.set_task(task_id, TaskState::Merged, "merged");
            self.drop_live(sid, true);
            self.drop_task_copies(task_id);
            return None;
        }
        self.set_task(task_id, TaskState::Idle, &clip_ends(&outcome, 300));
        None
    }

    /// Whether a task that was merged and reopened holds nothing beyond what was merged: no commit since it started again
    /// from the base, no merge under way, nothing left uncommitted but build output its commits leave out (a
    /// `__pycache__` a test run wrote: the same rule as tidying a merged task's worktree), and no message waiting.
    fn nothing_since_merge(&self, task_id: i64) -> bool {
        let Ok(task) = self.row("tasks", task_id) else {
            return false;
        };
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let base = task["base_sha"].as_str().unwrap_or("");
        !task["merge_sha"].as_str().unwrap_or("").is_empty()
            && !base.is_empty()
            && worktree::head(wt).is_ok_and(|h| h == base)
            && worktree::merge_head(wt).is_none()
            && worktree::uncommitted_work(wt).is_ok_and(|n| n == 0)
            // A message that waits goes next, into a task that is open.
            && self.queued(task_id).is_ok_and(|q| q.is_empty())
    }

    /// Put back every file with new content that holds something shaped like a sign-in token. `also` are files to look
    /// at that git may ignore. Gives what to say when a file that would be committed was one. An error means that one
    /// may still be there.
    ///
    /// A file that is not committed (git ignores it, or it is build output) is removed when its text holds a token
    /// shape, and that is told but does not fail the turn. A binary one that is not committed is not looked at: build
    /// tools copy the text of the sources into what they make, and a program whose sources hold token-shaped test
    /// text (Workroom's own) would have its build output called a leak. The sources themselves are looked at.
    pub(super) fn drop_tokens(
        &self,
        task_id: i64,
        sid: i64,
        wt: &Path,
        also: &[String],
    ) -> Result<Option<String>, String> {
        let mut seen = std::collections::BTreeMap::new();
        let mut committed = worktree::changed(wt)?;
        committed.retain(|p| worktree::build_output_of(wt, p, &mut seen).is_none());
        let mut others: Vec<String> = also
            .iter()
            .filter(|p| !committed.contains(p))
            .cloned()
            .collect();
        others.sort();
        others.dedup();
        let holds_token = |path: &str, text_only: bool| {
            let file = wt.join(path);
            let small =
                std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= (8 << 20));
            small
                && std::fs::read(&file).is_ok_and(|b| {
                    !(text_only && b.contains(&0)) && has_token(&String::from_utf8_lossy(&b))
                })
        };
        let mut removed = Vec::new();
        for path in others {
            if holds_token(&path, true) {
                worktree::restore_path(wt, &path)?;
                removed.push(path);
            }
        }
        if !removed.is_empty() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("Removed from the worktree, as they held what looks like a sign-in token: {}. They were not going to be committed (ignored or build output).", removed.join(", "))}),
            );
            self.note(
                task_id,
                "workroom",
                "work.token_removed",
                json!({"session": sid, "files": removed}),
            );
        }
        let mut found = Vec::new();
        for path in committed {
            if holds_token(&path, false) {
                worktree::restore_path(wt, &path)?;
                found.push(path);
            }
        }
        if found.is_empty() {
            return Ok(None);
        }
        let text = format!("{TOKENS_NOT_KEPT}: {}", found.join(", "));
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("Not brought back: {text}."), "error": true}),
        );
        self.note(
            task_id,
            "workroom",
            "work.problem",
            json!({"session": sid, "what": "sign-in token", "files": found}),
        );
        Ok(Some(text))
    }

    /// Commit what is in the worktree outside a turn's own end, with the same checks: no token, no conflict marker.
    pub(super) fn commit_rest(
        &self,
        task_id: i64,
        sid: i64,
        wt: &Path,
        what: &str,
    ) -> Result<Option<String>, String> {
        self.drop_tokens(task_id, sid, wt, &[])?;
        let marked = still_marked(wt)?;
        if !marked.is_empty() {
            return Err(format!(
                "these files still have conflict markers: {}",
                marked.join(", ")
            ));
        }
        worktree::commit_all(wt, &format!("T{task_id}: {what}"), &self.agent_id(task_id))
    }
}

impl Engine {
    /// Say which build-output folders were left out of a turn's commit: those this turn's work wrote into. A folder
    /// left out before and not written again is not named again.
    fn left_out_build_output(
        &self,
        task_id: i64,
        sid: i64,
        turn_id: i64,
        folders: &[String],
        brought: &[String],
    ) {
        let named: Vec<&String> = folders
            .iter()
            .filter(|f| brought.iter().any(|b| b.starts_with(&format!("{f}/"))))
            .collect();
        if named.is_empty() {
            return;
        }
        let list = named
            .iter()
            .map(|f| format!("{f}/"))
            .collect::<Vec<_>>()
            .join(", ");
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("Not committed, as build output: {list}. The files stay in the task's worktree. Add them to the project's .gitignore to make this the project's own rule.")}),
        );
        self.note(
            task_id,
            "workroom",
            "work.left_out",
            json!({"session": sid, "turn": turn_id, "build_output": named}),
        );
    }
}

/// The message of the commit Workroom makes of a turn's work: the item's title, then the step of its workflow
/// the turn ran in (an item on the built-in workflow has none to name) and the turn's number in the item's
/// session. The item's number is in the body, so the first line reads as what the work is. An item that was merged
/// and reopened by a message (`again`) does new work on top of what was merged: its first line is that message's,
/// and the body names the item it adds to.
pub(super) fn commit_message(
    task_id: i64,
    title_in: &str,
    again: Option<&str>,
    step: Option<&str>,
    turn_no: i64,
) -> String {
    let again = again.map(str::trim).filter(|a| !a.is_empty());
    let named = again.unwrap_or(title_in);
    let title = match subject_line(named, 60) {
        t if t.is_empty() => format!("Item T{task_id}"),
        t => t,
    };
    let step = step.map(|s| subject_line(s, 40)).filter(|s| !s.is_empty());
    let at = match &step {
        Some(step) => format!("{step}, turn {turn_no}"),
        None => format!("turn {turn_no}"),
    };
    // A title cut for the first line is in the body whole, so the log keeps what the item is called.
    let whole = title_whole(named);
    let mut full = if whole != title.trim_end_matches('…') && !whole.is_empty() {
        format!("{whole}\n\n")
    } else {
        String::new()
    };
    if again.is_some() {
        let item = title_whole(title_in);
        full.push_str(&format!(
            "More work on {}, after it was merged.\n\n",
            if item.is_empty() {
                format!("item T{task_id}")
            } else {
                format!("\"{item}\"")
            }
        ));
    }
    format!("{title} ({at})\n\n{full}Workroom item T{task_id}, turn {turn_no}.")
}

/// The first line of an item's title, whole.
fn title_whole(title: &str) -> String {
    title.lines().next().unwrap_or("").trim().to_string()
}

/// What one turn cost, from the total its result reports. A resumed Claude Code conversation reports what it has cost
/// since it began, so what it had cost before the turn is taken off. A total below that is a conversation that started
/// counting again, and is the turn's own.
pub(super) fn turn_cost(total: f64, before: f64) -> f64 {
    if before > 0.0 && total >= before {
        total - before
    } else {
        total
    }
}

/// While a merge is in progress: the files that still have both sides marked.
fn still_marked(wt: &Path) -> Result<Vec<String>, String> {
    if worktree::merge_head(wt).is_none() {
        return Ok(Vec::new());
    }
    Ok(worktree::unmerged(wt)?
        .into_iter()
        .filter(|f| has_conflict_markers(&wt.join(f)))
        .collect())
}

/// Close the program's input so it ends; one that stays anyway is ended after a grace period.
fn close_input(live: &Arc<Live>) {
    if let Some(input) = turn_input(live) {
        close_turn_input(live, input);
    }
}

/// The running turn's program: its input, the program and its scope.
type TurnInput = (
    Arc<Mutex<Option<ChildStdin>>>,
    Arc<Mutex<Child>>,
    Option<String>,
);

fn turn_input(live: &Live) -> Option<TurnInput> {
    lock(&live.turn)
        .as_ref()
        .map(|h| (h.stdin.clone(), h.child.clone(), h.unit.clone()))
}

/// End the running turn's program now, as a stop does, without waiting for it to finish what it is doing. From a
/// thread of its own, so that no lock the caller holds is waited on.
pub(super) fn end_at_once(live: &Arc<Live>) {
    let Some((_, child, unit)) = turn_input(live) else {
        return;
    };
    std::thread::spawn(move || {
        end_program(&child);
        if let Some(unit) = &unit {
            kill_unit(unit);
        }
    });
}

/// Close one turn's program input. Given the turn's own handles, so that a late close never reaches the next turn.
fn close_turn_input(live: &Arc<Live>, (stdin, child, unit): TurnInput) {
    match stdin.try_lock() {
        // Closed already: the turn is ending.
        Ok(pipe) if pipe.is_none() => return,
        Ok(mut pipe) => *pipe = None,
        Err(_) => {}
    }
    let live = live.clone();
    std::thread::spawn(move || {
        for _ in 0..(RESULT_GRACE_MS / 50) {
            std::thread::sleep(Duration::from_millis(50));
            if !matches!(lock(&child).try_wait(), Ok(None)) {
                return;
            }
        }
        live.lingered.store(true, Ordering::SeqCst);
        end_program(&child);
        if let Some(unit) = &unit {
            kill_unit(unit);
        }
        lock(&live.fence).stop();
    });
}

/// The lines of a take-back's note, most needed first: each file left out with why, then each file of the work
/// written or removed, then one line for each build-output folder (`worktree::BUILD_OUTPUT`), which is not
/// committed and is said as a count, not file by file. A build writes hundreds of files there in every turn, and
/// listed one by one they hid the file that was left out. At most 40 lines of each kind.
fn takeback_lines(
    wt: &Path,
    written: &[String],
    removed: &[String],
    left_out: &[(String, String)],
) -> Vec<String> {
    let mut seen = BTreeMap::new();
    let mut folders: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut own = Vec::new();
    for (path, wrote) in written
        .iter()
        .map(|p| (p, true))
        .chain(removed.iter().map(|p| (p, false)))
    {
        match worktree::build_output_of(wt, path, &mut seen) {
            Some(folder) => {
                let n = folders.entry(folder).or_default();
                if wrote {
                    n.0 += 1;
                } else {
                    n.1 += 1;
                }
            }
            None => own.push(format!(
                "{} {path}",
                if wrote { "wrote" } else { "removed" }
            )),
        }
    }
    let count = |n: usize, what: &str| (n > 0).then(|| format!("{what} {n}"));
    left_out
        .iter()
        .take(40)
        .map(|(p, why)| format!("left out {p}: {why}"))
        .chain(own.into_iter().take(40))
        .chain(folders.into_iter().take(40).map(|(folder, (w, r))| {
            let did: Vec<String> = [count(w, "wrote"), count(r, "removed")]
                .into_iter()
                .flatten()
                .collect();
            format!(
                "{} files in {folder}/ (build output, not committed)",
                did.join(" and ")
            )
        }))
        .collect()
}

/// What to add to a failed turn's words that name the sandbox's bridge as where the model server is: on a
/// model server of the person's own, Claude Code says to check "your inference gateway (127.0.0.1:8080)", which
/// is the bridge inside the sandbox, not the server. None when the words do not name it or the turn had no
/// server of its own.
fn bridge_named(said: &str, server_url: &str) -> Option<String> {
    let bridge = fence::bwrap::SANDBOX_PROXY_URL.trim_start_matches("http://");
    (!server_url.is_empty() && said.contains(bridge)).then(|| {
        format!(
            ". {bridge} is the sandbox's own way out to your model server: the server is {server_url}, and its log says more"
        )
    })
}

/// What the agent is told before its next prompt when its last turn's files were put back for holding something
/// shaped like a sign-in token: which ones, and that they are as they were. Without it the agent goes on as if its
/// change were there (it saw the token's text replaced wherever it printed it, so it cannot see the cause). It is
/// read from the outcome of the session's last turn, however that turn ended: one a person stopped has its files
/// put back too. A turn whose program never started (the meter's `not_started`) is passed over: its agent was
/// never told, so the note waits for the next turn that runs.
fn tokens_note_of(c: &Connection, sid: i64) -> Result<Option<String>, String> {
    let last = db::one(
        c,
        &format!(
            "SELECT t.outcome FROM turns t LEFT JOIN meter m ON m.turn_id = t.id WHERE t.session_id = ?1 \
             AND COALESCE(m.state, '') != '{}' ORDER BY t.id DESC LIMIT 1",
            crate::budgets::NOT_STARTED
        ),
        params![sid],
    )?;
    let outcome = last
        .as_ref()
        .and_then(|l| l["outcome"].as_str())
        .unwrap_or("");
    let Some(files) = outcome.split(TOKENS_NOT_KEPT).nth(1) else {
        return Ok(None);
    };
    let files = files
        .trim_start_matches(':')
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    Ok(Some(format!(
        "Your last turn's changes to these files were not kept: {files}. Each held text shaped like a sign-in \
         token (a key or token the program would sign in with), which Workroom never keeps or shows: where you \
         printed it you saw it replaced. The files are back as they were before that turn, and the rest of that \
         turn's work is kept. Make the change to them again without such text; a test that needs a token-shaped \
         value can build it at run time from pieces that are not one on any line."
    )))
}

/// The model Claude Code is told with `--model`, if any: the task's, unless the account's server is asked for its
/// one model. Such an account names that model in `ANTHROPIC_MODEL` and every name Claude Code maps its own model
/// words to (`agent::server::ModelServer::env`), and `--model` would win over them all: a full model name, or a
/// word with no such variable, would be sent to the server as it is.
fn model_flag<'a>(server: Option<&agent::server::ModelServer>, model: &'a str) -> Option<&'a str> {
    let one_model = server.is_some_and(|s| !s.model.is_empty());
    (!model.is_empty() && !one_model).then_some(model)
}

#[cfg(test)]
mod tests {
    use super::{begin_in_db, TurnRow};
    use super::{bridge_named, commit_message, model_flag, takeback_lines, turn_cost};
    use super::{tokens_note_of, TOKENS_NOT_KEPT};

    /// A database with one idle task (1), its idle session (1), and a message (7) that waits in it.
    fn one_task_waiting() -> rusqlite::Connection {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate(&c).unwrap();
        c.execute_batch(
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (1, 1, 'T', 'p', 'idle', 1);
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'claude', 'idle', 1);
             INSERT INTO queued (id, task_id, text, extra, created_ts, pos) VALUES (7, 1, 'as written', '{}', 1, 1);",
        )
        .unwrap();
        c
    }

    fn count(c: &rusqlite::Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn waiting_row(queued: Option<i64>) -> TurnRow<'static> {
        TurnRow {
            sid: 1,
            task_id: 1,
            prompt: "as written",
            head: "",
            read_only: false,
            queued,
        }
    }

    #[test]
    fn a_waiting_message_goes_as_it_is_when_its_turn_is_written() {
        let c = one_task_waiting();
        // The person changes the message after it was picked to go, before its turn is written.
        c.execute_batch(
            "UPDATE queued SET text = 'as changed', extra = '{\"files\": [{\"name\": \"a.txt\", \"text\": \"x\"}]}' WHERE id = 7;",
        )
        .unwrap();
        let begun = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        let taken = begun.taken.unwrap();
        assert_eq!(taken["text"], "as changed");
        assert_eq!(
            crate::engine::composer::Extra::stored_in(&taken).files,
            vec![("a.txt".to_string(), "x".to_string())]
        );
        let prompt: String = c
            .query_row("SELECT prompt FROM turns", [], |r| r.get(0))
            .unwrap();
        assert_eq!(prompt, "as changed");
    }

    #[test]
    fn a_message_put_back_waits_as_it_did_and_where_it_did() {
        use crate::engine::composer::{queued_back, take_queued};
        let c = one_task_waiting();
        c.execute_batch(
            "INSERT INTO queued (id, task_id, text, extra, now, created_ts, pos) VALUES (8, 1, 'next', '{}', 1, 5, 2);",
        )
        .unwrap();
        let all = |c: &rusqlite::Connection| {
            crate::db::rows(c, "SELECT * FROM queued ORDER BY id", []).unwrap()
        };
        let before = all(&c);
        // A turn took the message, and its thread could not be started: the message is put back.
        let begun = begin_in_db(&c, &waiting_row(Some(8)), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert_eq!(all(&c).len(), 1);
        queued_back(&c, begun.taken.as_ref().unwrap()).unwrap();
        assert_eq!(all(&c), before);
        // What sent it finds it there, to give it back to the person.
        assert_eq!(take_queued(&c, 8).unwrap().unwrap()["text"], "next");
    }

    #[test]
    fn a_turn_start_that_fails_part_way_writes_none_of_it() {
        let c = one_task_waiting();
        // The last write of the step fails, as a full disk would fail it.
        c.execute_batch(
            "CREATE TRIGGER no_more BEFORE UPDATE OF state ON tasks BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        )
        .unwrap();
        let failed = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()));
        assert!(failed.is_err_and(|e| e.contains("disk full")));
        // No turn, no running session (which would refuse every later message), and the message waits still.
        assert_eq!(count(&c, "SELECT COUNT(*) FROM turns"), 0);
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM sessions WHERE state = 'running'"),
            0
        );
        assert_eq!(count(&c, "SELECT COUNT(*) FROM queued WHERE id = 7"), 1);
        // Without the failure it is all written, and the message has left the line.
        c.execute_batch("DROP TRIGGER no_more;").unwrap();
        let begun = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(vec![3]))
            .unwrap()
            .unwrap();
        assert_eq!((begun.turn_no, begun.allowed), (1, vec![3]));
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM turns WHERE state = 'running'"),
            1
        );
        assert_eq!(count(&c, "SELECT COUNT(*) FROM queued"), 0);
        // A message that is not waiting any more starts no turn.
        assert!(begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()))
            .unwrap()
            .is_none());
    }

    /// A database with one session's turns, each `(state, outcome)`, oldest first.
    fn turns_of(turns: &[(&str, &str)]) -> rusqlite::Connection {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate(&c).unwrap();
        for (state, outcome) in turns {
            c.execute(
                "INSERT INTO turns (session_id, prompt, state, outcome, started_ts) VALUES (1, 'p', ?1, ?2, 1)",
                rusqlite::params![state, outcome],
            )
            .unwrap();
        }
        c
    }

    #[test]
    fn the_agent_is_told_of_files_put_back_for_a_token_however_its_turn_ended() {
        let put_back = format!("{TOKENS_NOT_KEPT}: leak.txt, b.txt; more");
        // A turn that failed for it, and one a person stopped while it ran: both had the files put back.
        for outcome in [put_back.clone(), format!("stopped by a person; {put_back}")] {
            let state = if outcome.starts_with("stopped") {
                "stopped"
            } else {
                "failed"
            };
            let note = tokens_note_of(&turns_of(&[("done", "finished"), (state, &outcome)]), 1)
                .unwrap()
                .unwrap_or_default();
            assert!(
                note.starts_with(
                    "Your last turn's changes to these files were not kept: leak.txt, b.txt."
                ),
                "{state}: {note:?}"
            );
        }
        // Said once: the turn after it has its own outcome.
        let after = turns_of(&[("failed", &put_back), ("done", "finished")]);
        assert_eq!(tokens_note_of(&after, 1).unwrap(), None);
        // Unless that turn's program never started: its agent heard nothing, so the note waits for one that runs.
        let refused = turns_of(&[
            ("failed", &put_back),
            ("failed", "the sandbox did not start the agent: refused"),
        ]);
        refused
            .execute(
                "INSERT INTO meter (turn_id, started_ts, state, task_id) VALUES (2, 1, ?1, 1)",
                [crate::budgets::NOT_STARTED],
            )
            .unwrap();
        assert!(tokens_note_of(&refused, 1)
            .unwrap()
            .is_some_and(|n| n.contains("not kept: leak.txt, b.txt.")));
        assert_eq!(tokens_note_of(&turns_of(&[]), 1).unwrap(), None);
    }

    #[test]
    fn a_server_that_is_asked_for_its_one_model_is_not_told_another() {
        use agent::server::ModelServer;
        let local = ModelServer::parse("http://127.0.0.1:8010", "qwen3-coder").unwrap();
        // Whatever the task or its named agent says, the server's own model is asked for.
        for chosen in ["claude-sonnet-4-5", "fable", "opus", ""] {
            assert_eq!(model_flag(Some(&local), chosen), None, "{chosen}");
        }
        // A key account that names its model is the same; one that names none leaves the choice to the task.
        let keyed = ModelServer::keyed("anthropic", "", "", "claude-sonnet-4-5").unwrap();
        assert_eq!(model_flag(Some(&keyed), "opus"), None);
        let open = ModelServer::keyed("anthropic", "", "", "").unwrap();
        assert_eq!(model_flag(Some(&open), "opus"), Some("opus"));
        // With a sign-in, the task's model as before.
        assert_eq!(model_flag(None, "opus"), Some("opus"));
        assert_eq!(model_flag(None, ""), None);
    }

    #[test]
    fn a_failed_turn_that_names_the_bridge_is_told_the_real_server() {
        let said = "the agent program ended with code 1; it reported: API Error: 500 Jinja Exception · check your inference gateway (127.0.0.1:8080)";
        let told = bridge_named(said, "http://127.0.0.1:8010").unwrap();
        assert!(
            told.contains("the server is http://127.0.0.1:8010"),
            "{told}"
        );
        assert!(
            told.contains("127.0.0.1:8080 is the sandbox's own way out"),
            "{told}"
        );
        // On a sign-in, or when the words do not name the bridge, nothing is added.
        assert_eq!(bridge_named(said, ""), None);
        assert_eq!(
            bridge_named("API Error: 500", "http://127.0.0.1:8010"),
            None
        );
    }

    #[test]
    fn a_turns_commit_is_named_after_the_item_and_its_step() {
        assert_eq!(
            commit_message(7, "Add a dark mode", None, Some("Building"), 2),
            "Add a dark mode (Building, turn 2)\n\nWorkroom item T7, turn 2."
        );
        // An item on the built-in workflow has no step of the person's to name.
        assert_eq!(
            commit_message(7, "Add a dark mode\nand more", None, None, 1),
            "Add a dark mode (turn 1)\n\nWorkroom item T7, turn 1."
        );
        // A long title is cut, so the first line stays one line of a log; an empty one names the item.
        let long = commit_message(3, &"x".repeat(200), None, Some("Review"), 1);
        assert!(long.lines().next().unwrap().chars().count() < 80, "{long}");
        // It is cut between words, never inside one, and the body has it whole.
        let title = "Write the named-agent docs so a person can make one from the page without reading code";
        let made = commit_message(4, title, None, None, 1);
        let first = made.lines().next().unwrap();
        assert_eq!(
            first,
            "Write the named-agent docs so a person can make one from the… (turn 1)"
        );
        assert!(
            made.contains(&format!("\n\n{title}\n\nWorkroom item T4, turn 1.")),
            "{made}"
        );
        // A title that fits is not said twice.
        assert_eq!(
            commit_message(5, "Short", None, None, 1)
                .matches("Short")
                .count(),
            1
        );
        assert!(commit_message(3, " ", None, None, 1).starts_with("Item T3 (turn 1)"));
    }

    #[test]
    fn a_reopened_items_commit_is_named_after_the_message_that_reopened_it() {
        // Seen in a run: a docstring asked for after the merge was committed as "Fix slugify trailing dash".
        let made = commit_message(
            7,
            "Fix slugify trailing dash",
            Some("Add a docstring to slugify"),
            Some("Building"),
            3,
        );
        assert_eq!(
            made,
            "Add a docstring to slugify (Building, turn 3)\n\nMore work on \"Fix slugify trailing dash\", after it was \
             merged.\n\nWorkroom item T7, turn 3."
        );
        // A long message is cut on the first line and whole in the body; an empty one leaves the title.
        let long = "Also handle the case where the input is nothing but dashes and spaces and say so in the docs";
        let made = commit_message(7, "Fix slugify", Some(long), None, 4);
        assert!(made.lines().next().unwrap().chars().count() < 80, "{made}");
        assert!(
            made.contains(&format!("\n\n{long}\n\nMore work on \"Fix slugify\"")),
            "{made}"
        );
        assert!(commit_message(7, "Fix slugify", Some("  "), None, 4)
            .starts_with("Fix slugify (turn 4)"));
    }

    #[test]
    fn a_resumed_conversation_is_charged_only_what_the_turn_added() {
        // Seen in a real run: the first turn reported 0.33, the resumed second 0.40 in all.
        assert!((turn_cost(0.40, 0.33) - 0.07).abs() < 1e-9);
        assert!((turn_cost(0.33, 0.0) - 0.33).abs() < 1e-9);
        // A total below what came before is a conversation that counts from nothing again.
        assert!((turn_cost(0.05, 0.33) - 0.05).abs() < 1e-9);
    }

    #[test]
    fn a_take_backs_note_says_what_was_left_out_first_and_build_output_as_a_count() {
        let wt =
            std::env::temp_dir().join(format!("workroom-takeback-lines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&wt);
        std::fs::create_dir_all(&wt).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(&wt)
                .env_remove("GIT_DIR")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(wt.join("Cargo.toml"), "[package]\n").unwrap();
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-q",
            "-m",
            "first",
        ]);
        let written: Vec<String> = [
            "target/debug/a",
            "src/lib.rs",
            "target/debug/b",
            "node_modules/x/y.js",
        ]
        .map(String::from)
        .to_vec();
        let removed = vec!["target/debug/c".to_string()];
        let left_out = vec![(
            "src/key.rs".to_string(),
            "changed on the host since it was handed in".to_string(),
        )];
        assert_eq!(
            takeback_lines(&wt, &written, &removed, &left_out),
            [
                "left out src/key.rs: changed on the host since it was handed in",
                "wrote src/lib.rs",
                "wrote 1 files in node_modules/ (build output, not committed)",
                "wrote 2 and removed 1 files in target/ (build output, not committed)",
            ]
        );
        std::fs::remove_dir_all(&wt).unwrap();
    }
}
