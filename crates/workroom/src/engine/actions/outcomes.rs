//! A person's word to a task on a workflow: a comment that sets the step's actions off, and a chosen outcome.

use super::*;

impl Engine {
    /// Whether the step a task is in says what a person's message sets off (`on: comment`).
    pub(in crate::engine) fn takes_comment(&self, task: &Value) -> R<bool> {
        if !Self::on_own_workflow(task) {
            return Ok(false);
        }
        let parsed = self.version(task["workflow_sha"].as_str().unwrap_or(""))?;
        Ok(
            step_of(&parsed, task["step"].as_str().unwrap_or("")).is_some_and(|s| {
                s["final"] != json!(true)
                    && s["on"]["comment"].as_array().is_some_and(|a| !a.is_empty())
            }),
        )
    }

    /// A person wrote to a task whose step says what a message sets off: run that, with the message. Returns
    /// whether the step took it; a step with no `comment` list leaves the message to go to the agent as before.
    pub(in crate::engine) fn flow_comment(
        &self,
        task_id: i64,
        text: &str,
        extra: &composer::Extra,
    ) -> R<bool> {
        let task = self.row("tasks", task_id)?;
        if !self.takes_comment(&task)? {
            return Ok(false);
        }
        let claim = self.flow_claim(task_id)?;
        self.flow_comment_held(claim, &task, text, extra)?;
        Ok(true)
    }

    /// The same, with the task held already and its step known to take a message.
    pub(in crate::engine) fn flow_comment_held(
        &self,
        claim: Claim,
        task: &Value,
        text: &str,
        extra: &composer::Extra,
    ) -> R<()> {
        let task_id = claim.task_id;
        self.rec(
            "person",
            "task.comment",
            &subject(task_id),
            json!({"step": task["step"], "text": clip(text, 2000), "attachments": extra.shown()}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You wrote: {}", clip(text, 2000)), "comment": true, "by": "person"}),
        );
        let mut chain = Chain::new(Cause::person("comment"));
        chain.comment = Some((text.to_string(), extra.clone()));
        self.flow_go_with(claim, "comment", chain);
        Ok(())
    }

    /// A person chooses one of the words the task's step offers, as the agent or a command would report it. The
    /// task goes where the step says the word leads, by the person's hand: no limit of the workflow's holds it.
    pub fn pick_outcome(&self, task_id: i64, body: &Value) -> R<Value> {
        let word = body["word"]
            .as_str()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .ok_or_else(|| no(400, "say which outcome: {\"word\": \"WORD\"}"))?
            .to_string();
        // Why, in the person's words: optional. It is recorded with the move and given to the next agent.
        let message = person_message(
            body,
            "an outcome",
            "{\"word\": \"WORD\", \"message\": \"why\"}",
        )?;
        self.not_for_a_chat(task_id, "choose an outcome for")?;
        let claim = self.flow_claim(task_id)?;
        let moved = (|| {
            // The same lock a turn starts under: no turn of this task starts while it is being moved.
            let _one_at_a_time = lock(&self.starting);
            let task = self.row("tasks", task_id)?;
            let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
            if !Self::on_own_workflow(&task) {
                return Err(no(
                    409,
                    "this task is on the built-in workflow, whose steps follow the task: start it, merge it or discard it",
                ));
            }
            if TaskState::parse(&text("state")).is_some_and(TaskState::closed) {
                return Err(no(409, format!("this task is {}", text("state"))));
            }
            if self.running_session(task_id)?.is_some() {
                return Err(no(
                    409,
                    "a turn is running in this task; wait for it or stop it first",
                ));
            }
            let (workflow, sha, from) = (text("workflow"), text("workflow_sha"), text("step"));
            let parsed = self.version(&sha)?;
            let step = step_of(&parsed, &from).ok_or_else(|| {
                no(
                    409,
                    format!("the step {from:?} is not in the task's workflow"),
                )
            })?;
            // Only a word of the step the task is in now.
            let to = follow(step, &word).map_err(|why| no(400, why))?;
            let target = step_of(&parsed, &to)
                .ok_or_else(|| no(500, format!("the workflow has no step {to:?}")))?;
            let mut visits = visits_of(&task);
            let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
            visits[to.as_str()] = json!(count);
            let mut detail = json!({"from": from, "to": to, "workflow": workflow, "workflow_sha": sha, "visits": count,
                "category": target["category"], "word": word, "by": "outcome", "head": self.head_now(task_id)});
            if !message.is_empty() {
                detail["message"] = json!(message);
            }
            // The record first: a move that is not in it does not happen.
            self.rec("person", "task.move", &subject(task_id), detail)
            .map_err(|e| {
                no(
                    500,
                    format!("the choice could not be written to the record ({e}), so the task was not moved"),
                )
            })?;
            let flow = Flow::of(&task).rested().text();
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET step = ?1, visits = ?2, flow = ?3 WHERE id = ?4",
                    params![to, visits.to_string(), flow, task_id],
                )
            })?;
            let name = |s: &Value| s["name"].as_str().unwrap_or("").to_string();
            // Kept with the item, as its note is, until an agent is started on it: that agent is told the word
            // and the person's words, whichever step starts it. A choice with no message replaces an older one.
            self.flow_keep(
                task_id,
                "choice",
                &if message.is_empty() {
                    json!({})
                } else {
                    json!({"word": word, "message": message, "from": from, "to": to, "ts": now()})
                },
            );
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": if message.is_empty() {
                        format!("Moved from {} to {} by a person ({word}).", name(step), name(target))
                    } else {
                        format!("Moved from {} to {} by a person ({word}): {message}", name(step), name(target))
                    },
                    "moved": {"from": from, "to": to, "word": word, "by": "person", "message": message}}),
            );
            self.flow_state(task_id);
            Ok(
                json!({"ok": true, "word": word, "from": from, "step": to, "visits": count, "message": message}),
            )
        })();
        match moved {
            Ok(mut v) => {
                self.flow_arrived(claim, Cause::person("outcome"));
                v["task"] = self.row("tasks", task_id)?;
                Ok(v)
            }
            Err(refused) => Err(refused),
        }
    }
}
