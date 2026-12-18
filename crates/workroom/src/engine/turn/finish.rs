//! The end of a turn: the work brought back and committed, what the turn cost and how it went, and where the task stands after it.

use super::*;

impl Engine {
    /// The turn's program has ended: bring the work back, commit it, and say how it went. Returns what follows.
    pub(in crate::engine) fn finish(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        end: TurnEnd,
    ) -> TurnAfter {
        *lock(&live.steerable) = None;
        let unit = lock(&live.turn).as_ref().and_then(|h| h.unit.clone());
        let again = self.finish_turn(live, ctx, end);
        if let Some(unit) = unit {
            forget_unit(&unit);
        }
        again
    }

    /// Returns what follows the turn: Workroom starts it again itself (the sign-in was lost in it, or its account's
    /// usage limit cut it and another account of `agent.fallback` takes it), it waits for its account's reset, or
    /// what follows any turn.
    pub(in crate::engine) fn finish_turn(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        end: TurnEnd,
    ) -> TurnAfter {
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
        // A program kept ready after its answer has not ended: its turn went as one that ended well does.
        let ok = result.is_some()
            && !is_error
            && (end.outcome == Some(Outcome::Program(0)) || lingered || end.parked);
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
        // The account's usage limit refused the turn: said by an event, else in the program's last words (Claude
        // Code's only).
        let limit = if state == "failed" && !stopped && !sign_in_lost {
            end.limit.clone().or_else(|| {
                super::rest::limit_in_words(ctx.kind, &outcome).then(|| super::rest::Limit {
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
        // A program kept after a turn that failed after all (its work not brought out or not committed) is not
        // kept: the next turn starts afresh, as after any failed one.
        let kept_ready = end.parked && state == "done";
        if end.parked && !kept_ready {
            self.warm_end(live);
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
                "started_again": retry, "kept_ready": kept_ready,
            }),
        );
        if retry {
            self.emit(task_id, sid, "note", json!({"text": "The agent lost its sign-in in this turn: another Claude session renewed it meanwhile, and an agent in a sandbox cannot renew. Workroom starts the turn again, once."}));
            return TurnAfter::Again {
                prompt: format!(
                    "Your last turn was cut off when the sign-in was renewed. Nothing is lost: go on from where you were. The request was:\n\n{}",
                    ctx.prompt
                ),
                by: "workroom".into(),
                extra: Box::default(),
            };
        }
        if let Some(limit) = &limit {
            let (said, again) = self.rest_after(ctx, &self.agent_id(task_id), limit);
            // Another account of `agent.fallback` is free: the cut turn starts again now, on it, not at the reset.
            // Its start again at the reset stays until this one has begun (`begin_turn_with`): when the other
            // account refuses it after all, the turn still starts again at the reset.
            if again {
                if self.fallback_to(task_id).is_some() {
                    return TurnAfter::Again {
                        prompt: super::rest::again_prompt(&ctx.prompt, true),
                        by: ctx.by.clone(),
                        extra: Box::new(self.after_limit_of(ctx)),
                    };
                }
                self.emit(task_id, sid, "note", json!({"text": said, "error": true}));
                self.set_task(task_id, TaskState::Idle, &clip_ends(&said, 300));
                return TurnAfter::WaitsForReset;
            }
            // Started again once already, and cut again: a failed turn, which the person goes on from.
            self.emit(task_id, sid, "note", json!({"text": said, "error": true}));
            self.set_task(task_id, TaskState::Idle, &clip_ends(&said, 300));
            return TurnAfter::Done;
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
            // On a workflow of the person's own, the item goes back to the final step its message took it from.
            if let Err(e) = self.back_to_final(task_id) {
                self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": format!("It stays in its step: {}", e.text), "error": true}),
                );
            }
            self.set_task(task_id, TaskState::Merged, "merged");
            self.drop_live(sid, true);
            self.drop_task_copies(task_id);
            return TurnAfter::Done;
        }
        self.set_task(task_id, TaskState::Idle, &clip_ends(&outcome, 300));
        TurnAfter::Done
    }

    /// Whether a task that was merged and reopened holds nothing beyond what was merged: no commit since it started again
    /// from the base, no merge under way, nothing left uncommitted but build output its commits leave out (a
    /// `__pycache__` a test run wrote: the same rule as tidying a merged task's worktree), and no message waiting.
    pub(super) fn nothing_since_merge(&self, task_id: i64) -> bool {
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
    pub(in crate::engine) fn drop_tokens(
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
    pub(in crate::engine) fn commit_rest(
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

    /// Say which build-output folders were left out of a turn's commit: those this turn's work wrote into. A folder
    /// left out before and not written again is not named again.
    pub(super) fn left_out_build_output(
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
