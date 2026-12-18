//! A turn: one run of the agent program, from the prompt to the commit of what it wrote. Here: its start (the row
//! written, the session readied, the waiting message taken in) and what the parts share. The parts, in the turn's
//! order: `spawn` starts the program, `stream` reads what it says, `finish` brings the work back and commits it.

use super::*;
use std::sync::atomic::AtomicU64;

mod finish;
mod spawn;
mod stream;

/// How often a running turn is looked at for `agent.quiet_minutes`.
const QUIET_LOOK_MS: u64 = 2000;

/// Whether a turn's program still runs, for the threads that look at the turn now and then (its sign-in, its quiet
/// time). Each waits on it in place of a sleep, so the program's end wakes them all at once: the turn's end is not
/// held up until each one's next look.
#[derive(Default)]
struct Watching {
    ended: Mutex<bool>,
    wake: std::sync::Condvar,
}

impl Watching {
    /// Wait `every`, or less when the program ends first. Whether it still runs.
    fn pause(&self, every: Duration) -> bool {
        let ended = lock(&self.ended);
        let (ended, _) = self
            .wake
            .wait_timeout_while(ended, every, |ended| !*ended)
            .unwrap_or_else(|e| e.into_inner());
        !*ended
    }

    /// The program has ended: every thread that waits is woken.
    fn end(&self) {
        *lock(&self.ended) = true;
        self.wake.notify_all();
    }
}

/// The id of Workroom's `initialize` control request to Claude Code, which it answers with its models and commands.
/// How a turn's outcome names the files that were put back for holding something shaped like a sign-in token.
const TOKENS_NOT_KEPT: &str = "these files hold what looks like a sign-in token and were not kept";

const OFFER_REQUEST: &str = "workroom-offer";
/// How much of a plan the person is shown with the request to start work on it.
pub(super) const PLAN_SHOWN: usize = 60_000;
/// After its answer Claude Code is asked how full the conversation is, measured as it measures it itself: against
/// the point where it compacts the conversation, which on a model with a 1M window is well before 1M.
const CONTEXT_REQUEST: &str = "workroom-context";
/// How long the turn waits for that answer before it closes the program's input anyway (an older program may not
/// answer at all).
const CONTEXT_WAIT_MS: u64 = 3000;

/// What follows a turn, as its end decided it.
pub(super) enum TurnAfter {
    /// What follows any turn: the check, the workflow, the team chat.
    Done,
    /// Workroom starts the turn again at once, with this prompt, by whom and with what.
    Again {
        prompt: String,
        by: String,
        extra: Box<composer::Extra>,
    },
    /// Its account's usage limit cut the turn, which starts again once the limit resets (`rest.rs`): what follows a
    /// turn follows that one.
    WaitsForReset,
}

/// What a turn's agent is told before its message, first to last: that files of its last turn were put back for a
/// token, that the item moved to another account, then what its caller gave, or else what a switch of agent tells.
fn preface_of(
    given: String,
    switch: Option<&str>,
    moved: Option<String>,
    tokens: Option<String>,
) -> String {
    let base = if given.is_empty() {
        switch.unwrap_or("").to_string()
    } else {
        given
    };
    [tokens, moved, Some(base)]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// What a turn's start writes to the database.
pub(super) struct TurnRow<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub prompt: &'a str,
    pub head: &'a str,
    pub read_only: bool,
    /// The waiting message the turn sends, which leaves the line as the turn is written.
    pub queued: Option<i64>,
    /// The person starts it (their message): an item whose workflow waits for them waits no more.
    pub by_person: bool,
}

/// A turn that was written: its id, its number in its session, the turns allowed past a budget that it used, and
/// the waiting message it sends as it was when it left the line.
pub(super) struct Begun {
    pub turn_id: i64,
    pub turn_no: i64,
    pub allowed: Vec<i64>,
    pub taken: Option<Value>,
    /// The item waited for the person (its workflow asked them, or stopped), and the person's turn ended that.
    pub answered: bool,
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
    let answered = row.by_person && answer_wait(&tx, row.task_id)?;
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
        answered,
    }))
}

/// The person wrote to an item whose workflow waits for them (a step asked them, or the workflow stopped): their
/// message is their answer, and the item goes on from it, as "write to it to go on" says. It waits for them no more,
/// so what waits behind it (a message they queued during this turn, another agent's question) goes on too. An item
/// held until the person lets it in stays held: only Let it in does that. Says whether it waited.
fn answer_wait(c: &Connection, task_id: i64) -> Result<bool, String> {
    let Some(task) = db::one(c, "SELECT flow FROM tasks WHERE id = ?1", params![task_id])? else {
        return Ok(false);
    };
    let mut flow = match task["flow"]
        .as_str()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
    {
        Some(f) if f.is_object() => f,
        _ => return Ok(false),
    };
    if !matches!(flow["waiting"].as_str(), Some("asked" | "flagged")) {
        return Ok(false);
    }
    flow["waiting"] = json!("");
    flow["why"] = json!("");
    db::exec(
        c,
        "UPDATE tasks SET flow = ?1 WHERE id = ?2",
        params![flow.to_string(), task_id],
    )?;
    Ok(true)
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
        // A move to another account after a usage limit (below) is given back the same way.
        let before = (task.clone(), s.clone());
        let changed = std::cell::Cell::new(decides && Self::on_own_workflow(&task));
        let give_back = |e: Refusal| {
            if changed.get() {
                self.agent_back(&before.0, Some(&before.1));
            }
            e
        };
        // What the agent is told first is put together once the turn is there, from the message as it left the
        // line: a preface its caller gave, else what a switch of agent tells, after a move to another account, after
        // files put back for a token.
        let given_preface = std::mem::take(&mut extra.preface);
        // Read before this turn is written: it is about the session's last turn, which this one is not yet.
        let tokens = self.tokens_note(sid);
        let mut switch = None;
        let (s, task) = if decides {
            switch = self.agent_for_turn(&task, sid, text).map_err(give_back)?;
            (
                self.row("sessions", sid).map_err(give_back)?,
                self.row("tasks", task_id).map_err(give_back)?,
            )
        } else {
            (s, task)
        };
        // The item's account rests after its usage limit: where the person listed accounts to go on with
        // (`agent.fallback`), the item moves to the next one free, in a new conversation.
        // The move is made here, and given back with the rest when no turn starts; it is said once the turn is there.
        let moved = self.fallback_to(task_id);
        let mut other_kind = false;
        let (s, task) = match &moved {
            Some((from, to, _)) => {
                changed.set(true);
                other_kind = self.fall_back(task_id, sid, from, to).map_err(give_back)?;
                (
                    self.row("sessions", sid).map_err(give_back)?,
                    self.row("tasks", task_id).map_err(give_back)?,
                )
            }
            None => (s, task),
        };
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
        if self.drop_agent_settings(&login, &agent, task_id, sid) {
            // A program kept ready since the last turn may have read the settings file the agent wrote: it ends,
            // and this turn starts the program afresh without it.
            super::warm::end_kept(&live);
        }
        // The commit the turn starts on: the one its work copy holds, which is what the agent sees. What the turn
        // says at its end is about the work from here on.
        let head = lock(&live.handed_from).clone();
        // The repository's view, at that commit, for git in the sandbox.
        self.git_view_to(sid, &task, &live, &head);
        // The turn, its session running, the task working and the waiting message it sends out of the line: one step,
        // so that nothing reading the task between them sees a turn running in an idle task, or the message nowhere.
        let row = TurnRow {
            sid,
            task_id,
            prompt: text,
            head: &head,
            read_only,
            queued: extra.queued,
            by_person: by == "person",
        };
        let begun = self
            .db(|c| begin_in_db(c, &row, |c| budget.take_allowed(c)))
            .map_err(give_back)?;
        let Some(Begun {
            turn_id,
            turn_no,
            allowed,
            taken,
            answered,
        }) = begun
        else {
            return Err(give_back(no(404, "that message is not waiting any more")));
        };
        // The turn is there. It takes over from one its account's limit cut, which then does not start again.
        self.drop_resume(task_id);
        if answered {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": "You wrote to the item: its workflow goes on from your message.", "workflow": {"waiting": ""}}),
            );
        }
        // A waiting message goes as it was when it left the line, with what the person changed in it until then.
        let text = match &taken {
            Some(row) => {
                let stored = composer::Extra::stored_in(row);
                extra.images = stored.images;
                extra.files = stored.files;
                extra.docs = stored.docs;
                row["text"].as_str().unwrap_or(text).to_string()
            }
            None => text.to_string(),
        };
        // Attached files that are neither text nor pictures go into the work copy the agent sees, now that the turn
        // is there: the message names where.
        self.save_attached(task_id, sid, &live, &mut extra);
        let text = text.as_str();
        if let Some(sw) = switch.as_mut() {
            sw.told_before(
                task["title"].as_str().unwrap_or(""),
                task["prompt"].as_str().unwrap_or(""),
                text,
            );
        }
        // The agent's last turn had files put back for a token: it is told first, whoever starts this turn.
        extra.preface = preface_of(
            given_preface,
            switch.as_ref().map(|sw| sw.told.as_str()),
            moved
                .as_ref()
                .map(|(from, to, _)| Self::fallback_told(from, to)),
            tokens,
        );
        // And the agent that takes it over from another is said, on the item and in the record, as is a move to
        // another account.
        if let Some(sw) = &switch {
            self.agent_switch_said(task_id, sid, sw);
        }
        if let Some(m) = &moved {
            self.fallback_said(task_id, sid, m, other_kind);
        }
        self.meter_begin(turn_id, &task, &agent, by);
        // Messages from other agents: those a wake took for this turn, and those that wait for the item, told before
        // what started the turn. They are the turn's, with their chain, before it can run; that they were given is
        // recorded once it has started, and they wait again if it does not.
        let handed = self.messages_for_turn(task_id, turn_id, &mut extra);
        // A start again after its account's usage limit goes on along the cut turn's chain of messages, so the hop
        // count of what it sends holds.
        if let Some(a) = extra.after_limit.as_ref().filter(|a| a.chain > 0) {
            self.resume_chain(turn_id, a.chain, a.hop);
        }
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
            // A turn that only reads accepts no edit without asking: it accepts none at all. Nor does it plan first:
            // plan mode holds back changes until the person approves a plan, and in a turn that may change nothing
            // that plan could not be carried out. Its agent reads and reports, as the step asks. The task keeps its
            // own mode, for the next step that writes.
            mode: match task["mode"].as_str().unwrap_or("ask") {
                "accept-edits" | "plan" if read_only => "ask".to_string(),
                mode => mode.to_string(),
            },
            read_only,
            head: head.clone(),
            worktree: PathBuf::from(task["worktree"].as_str().unwrap_or("")),
            extra,
            allowed,
            switch_told: switch.map(|sw| sw.told).unwrap_or_default(),
            by: by.to_string(),
            principal: actions::acting_for(),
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
                "attachments": attached, "mentions": ctx.extra.mentions, "model": ctx.model, "effort": ctx.effort, "mode": ctx.mode,
                "after_limit": ctx.extra.after_limit.is_some()}),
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
                    // As this turn's end decided it, not as the database says a moment later: a person's
                    // message in between must not make the cut turn's end read as a finished one's.
                    match me.finish(&live, &ctx, end) {
                        TurnAfter::Again {
                            prompt,
                            by,
                            mut extra,
                        } => {
                            // An agent that took this turn over from another, and never got as far as a
                            // conversation to go on in, is told again what it takes over: the retry starts a new one.
                            let new_conversation = me
                                .row("sessions", ctx.sid)
                                .is_ok_and(|s| s["agent_session"].as_str().unwrap_or("").is_empty());
                            if new_conversation && extra.preface.is_empty() {
                                extra.preface = ctx.switch_told.clone();
                            }
                            let start = || me.begin_turn_with(ctx.sid, &prompt, &by, *extra);
                            let started = match &ctx.principal {
                                Some(p) => actions::with_principal(p, start),
                                None => start(),
                            };
                            if let Err(e) = started {
                                me.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("The turn could not be started again: {}", e.text), "error": true}));
                                me.set_task(ctx.task_id, TaskState::Idle, &e.text);
                                // No turn runs now, and none ends to look: the items it made may have ended meanwhile.
                                me.children_soon(ctx.task_id);
                                // A team chat waiting for this agent's answer is told none comes, and goes on.
                                me.room_turn_lost(ctx.task_id, ctx.turn_id, &format!("it could not be started again: {}", e.text));
                            }
                        }
                        // Cut by the account's usage limit: the turn starts again once the limit resets, and what
                        // follows a turn (the check, the workflow, waiting messages) follows that one.
                        TurnAfter::WaitsForReset => return,
                        TurnAfter::Done => {
                            // The project's check, on what this turn committed.
                            me.check_after_turn(ctx.task_id);
                            // The task's workflow, when its step says what follows a turn.
                            me.flow_turn_end(ctx.task_id, ctx.turn_id, &said);
                            // A team chat's agent: its answer goes into the room, and the next one speaks.
                            me.room_turn_end(ctx.task_id, ctx.turn_id, &said);
                        }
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
                    me.room_turn_lost(ctx.task_id, ctx.turn_id, "Workroom hit a fault of its own in this turn");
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
            // A turn that never ran uses no turn a person allowed past a budget, and the agent it put on the item,
            // with the conversation it cleared, is given back: the next turn finds the switch still to make.
            if let Err(why) = self.db(|c| super::budgets::untake_allowed(c, &ctx2.allowed)) {
                eprintln!(
                    "workroom: the turns allowed past a budget that a turn never started took could not be given back: {}",
                    why.text
                );
            }
            give_back(no(500, ""));
            return Err(no(500, format!("the turn could not be started: {e}")));
        }
        // What the budgets let through is used and said now that the turn runs.
        self.budget_passed(&budget);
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
            no_tokens: crate::budgets::NEVER_ENDED.into(), // leak-gate: allow a token-count constant, no key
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
        // What waited for this turn to end (`children_done`, which does not run over a turn) looks again: no turn's end
        // (`flow_turn_end`) will.
        self.children_soon(ctx.task_id);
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
    use super::Watching;
    use super::{begin_in_db, TurnRow};
    use super::{bridge_named, commit_message, model_flag, takeback_lines, turn_cost};
    use super::{tokens_note_of, TOKENS_NOT_KEPT};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn a_turns_watchers_are_woken_by_its_end_and_not_at_their_next_look() {
        let watching = Arc::new(Watching::default());
        let looks = Arc::new(AtomicUsize::new(0));
        let (w, n) = (watching.clone(), looks.clone());
        let watcher = std::thread::spawn(move || {
            while w.pause(Duration::from_secs(30)) {
                n.fetch_add(1, Ordering::SeqCst);
            }
        });
        std::thread::sleep(Duration::from_millis(50));
        let started = std::time::Instant::now();
        watching.end();
        watcher.join().unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(
            looks.load(Ordering::SeqCst),
            0,
            "no look is taken once it ended"
        );
        assert!(
            !watching.pause(Duration::from_secs(30)),
            "and a later wait returns at once"
        );
    }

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
            by_person: false,
        }
    }

    /// The person's own message on an item its workflow stopped, or whose step asked them: the item waits for them no
    /// more, so a message they queue during that turn goes when it ends. A turn the workflow or a message starts
    /// leaves the wait as it is, and so does any turn on an item held until it is let in.
    #[test]
    fn a_persons_turn_ends_the_wait_for_them() {
        let c = one_task_waiting();
        let flow = |c: &rusqlite::Connection| -> serde_json::Value {
            let text: String = c
                .query_row("SELECT flow FROM tasks WHERE id = 1", [], |r| r.get(0))
                .unwrap();
            serde_json::from_str(&text).unwrap()
        };
        let set = |c: &rusqlite::Connection, waiting: &str| {
            c.execute_batch(&format!(
                "UPDATE tasks SET state = 'idle', flow = '{{\"waiting\": \"{waiting}\", \"why\": \"the check failed\", \"moves\": 2}}' WHERE id = 1;
                 UPDATE sessions SET state = 'idle';"
            ))
            .unwrap();
        };
        let person = TurnRow {
            by_person: true,
            ..waiting_row(None)
        };
        for waiting in ["flagged", "asked"] {
            set(&c, waiting);
            let begun = begin_in_db(&c, &waiting_row(None), |_| Ok(Vec::new()))
                .unwrap()
                .unwrap();
            assert!(!begun.answered);
            assert_eq!(flow(&c)["waiting"], waiting, "not the person's turn");
            set(&c, waiting);
            let begun = begin_in_db(&c, &person, |_| Ok(Vec::new()))
                .unwrap()
                .unwrap();
            assert!(begun.answered);
            let f = flow(&c);
            assert_eq!(
                (f["waiting"].as_str(), f["why"].as_str()),
                (Some(""), Some(""))
            );
            assert_eq!(f["moves"], 2, "the rest of where it stands is kept");
        }
        set(&c, "held");
        let begun = begin_in_db(&c, &person, |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert!(!begun.answered);
        assert_eq!(flow(&c)["waiting"], "held");
        // An item that waits for no one is not said to have.
        c.execute_batch("UPDATE tasks SET flow = '{}' WHERE id = 1;")
            .unwrap();
        assert!(
            !begin_in_db(&c, &person, |_| Ok(Vec::new()))
                .unwrap()
                .unwrap()
                .answered
        );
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

    #[test]
    fn an_allowed_turn_a_turn_that_never_ran_took_is_given_back() {
        let c = one_task_waiting();
        c.execute_batch(
            "INSERT INTO budget_allowed (id, budget, period_start, item, turns, used, ts) VALUES (3, 'b', 0, 0, 1, 0, 1);",
        )
        .unwrap();
        let take = |c: &rusqlite::Connection| {
            c.execute("UPDATE budget_allowed SET used = used + 1 WHERE id = 3", [])
                .map(|_| vec![3])
                .map_err(|e| e.to_string())
        };
        let begun = begin_in_db(&c, &waiting_row(None), take).unwrap().unwrap();
        assert_eq!(begun.allowed, vec![3]);
        assert_eq!(count(&c, "SELECT used FROM budget_allowed WHERE id = 3"), 1);
        // Its thread could not be started: the turn it allowed is there to use again.
        crate::engine::budgets::untake_allowed(&c, &begun.allowed).unwrap();
        assert_eq!(count(&c, "SELECT used FROM budget_allowed WHERE id = 3"), 0);
        // Never below none.
        crate::engine::budgets::untake_allowed(&c, &begun.allowed).unwrap();
        assert_eq!(count(&c, "SELECT used FROM budget_allowed WHERE id = 3"), 0);
    }

    #[test]
    fn what_the_agent_is_told_first_is_in_its_order() {
        use super::preface_of;
        let s = |x: &str| Some(x.to_string());
        assert_eq!(preface_of(String::new(), None, None, None), "");
        assert_eq!(
            preface_of(String::new(), Some("switch"), None, None),
            "switch"
        );
        // A preface its caller gave stands in place of the switch's.
        assert_eq!(
            preface_of("given".into(), Some("switch"), None, None),
            "given"
        );
        assert_eq!(
            preface_of(String::new(), Some("switch"), s("moved"), s("tokens")),
            "tokens\n\nmoved\n\nswitch"
        );
        assert_eq!(
            preface_of(String::new(), Some(""), s("moved"), None),
            "moved"
        );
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
