//! What happens at a start after the last one ended while agents were working.

use super::*;

impl Engine {
    /// Turns that were running when the last Workroom ended: end what is left of them, bring back what the agent had
    /// written (not for a turn that only read the work), and mark them. The session stays; the next prompt resumes the agent's conversation.
    pub(super) fn recover(&self) {
        let running = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT t.id AS turn, t.unit, t.session_id, t.read_only, s.task_id, s.role FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running'",
                    [],
                )
            })
            .unwrap_or_default();
        for r in running {
            let (turn, sid, task_id) = (
                r["turn"].as_i64().unwrap_or(0),
                r["session_id"].as_i64().unwrap_or(0),
                r["task_id"].as_i64().unwrap_or(0),
            );
            let unit = r["unit"].as_str().unwrap_or("");
            let mut unit_stopped = false;
            if !unit.is_empty() {
                kill_unit(unit);
                unit_stopped = Command::new(fence::session::SYSTEMCTL)
                    .args(["--user", "stop", unit])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                forget_unit(unit);
            }
            // A turn of a review that an earlier version ran in a sandbox of its own: it wrote nothing to bring
            // back, and its session is closed.
            let author = r["role"] == "author";
            // A turn that only read the work (`access: read`) promised that nothing of it reaches the worktree or
            // the branch: its work copy is emptied, and nothing is copied out or committed, as at its end.
            let read_only = r["read_only"].as_i64().unwrap_or(0) != 0;
            let mut commit = String::new();
            if author && read_only {
                let dir = self.home.join("sessions").join(format!("s{sid}"));
                if let Ok(top) = fence::sys::open_dir_readable(&dir) {
                    let _ = fence::remove::empty_dir(&top);
                }
            } else if author {
                commit = self.recover_work(sid, task_id).unwrap_or_default();
            }
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turns SET state = 'interrupted', outcome = 'Workroom was stopped while this turn ran', commit_sha = ?1, ended_ts = ?2 WHERE id = ?3",
                    params![commit, now(), turn],
                )?;
                db::exec(
                    c,
                    "UPDATE sessions SET state = ?1 WHERE id = ?2",
                    params![if author { "idle" } else { "ended" }, sid],
                )?;
                db::exec(
                    c,
                    "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE turn_id = ?2 AND state = 'pending'",
                    params![now(), turn],
                )
            });
            let text = if author && read_only {
                "Workroom was stopped while this turn ran. The agent's processes are gone; the turn only read the work, so nothing of it was brought back or committed. Send a follow-up to resume the conversation."
            } else if author {
                "Workroom was stopped while this turn ran. The agent's processes are gone; what it had written was brought back. Send a follow-up to resume the conversation."
            } else {
                "Workroom was stopped while a review of an earlier version ran. This version runs no review of its own: a second agent that reads a change is a step of a workflow you write."
            };
            self.emit(task_id, sid, "note", json!({"text": text}));
            self.note(
                task_id,
                "workroom",
                "workroom.recover",
                json!({"session": sid, "turn": turn, "unit": unit, "unit_was_running": unit_stopped, "recovered_commit": commit,
                    "read_only": read_only}),
            );
            self.set_task(
                task_id,
                TaskState::Idle,
                "interrupted by a restart of Workroom",
            );
            // The bell tells of it: nobody stopped this turn, and the item does not wait as one whose turn ended.
            // A team chat's agent tells nothing of its own (its room does).
            if author {
                self.notice_interrupted(task_id, turn, read_only);
            }
        }
        // Their rows of the meter: nothing was reported, and they say so.
        let _ = self.db(|c| crate::budgets::meter_recover(c, now()));
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET state = 'idle' WHERE state = 'running' AND role = 'author'",
                [],
            )
        });
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET state = 'ended' WHERE state = 'running'",
                [],
            )
        });
    }

    /// What an interrupted author turn left in its work copy comes back through the fence's own copy-out command,
    /// by the list written at hand-in, and is committed. Returns the commit, if there was anything.
    pub(super) fn recover_work(&self, sid: i64, task_id: i64) -> Option<String> {
        let task = self.row("tasks", task_id).ok()?;
        let worktree = PathBuf::from(task["worktree"].as_str().filter(|w| !w.is_empty())?);
        let dir = self.home.join("sessions").join(format!("s{sid}"));
        let (work, list) = (dir.join("work"), dir.join("hand-in.list"));
        if !work.is_dir() || !list.is_file() || !worktree.is_dir() {
            return None;
        }
        let gone = wall::drop_placeholders(&work, &worktree);
        self.say_placeholders(task_id, sid, gone);
        let done = Command::new(&self.cfg.fence_bin)
            .arg("copy-out")
            .arg("--from")
            .arg(&work)
            .arg("--to")
            .arg(&worktree)
            .arg("--list")
            .arg(&list)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        if !done.status.success() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("What the interrupted turn wrote could not be brought back: {}", clip(String::from_utf8_lossy(&done.stderr).trim(), 600)), "error": true}),
            );
            return None;
        }
        let merging = worktree::merge_head(&worktree);
        let commit = match self.commit_rest(
            task_id,
            sid,
            &worktree,
            "recovered after a stop mid-turn",
        ) {
            Ok(commit) => commit,
            Err(e) => {
                self.emit(task_id, sid, "note", json!({"text": format!("What the interrupted turn wrote is in the worktree and was not committed: {}", clip(&e, 600)), "error": true}));
                None
            }
        };
        if let (Some(base_tip), Some(_)) = (merging, &commit) {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                    params![base_tip, task_id],
                )
            });
        }
        if let Ok(head) = worktree::head(&worktree) {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                    params![head, task_id],
                )
            });
        }
        commit
    }
}
