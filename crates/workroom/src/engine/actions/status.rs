//! What a workflow is doing on a task, as the page shows it, and what is found again after a restart.

use super::*;

/// The tasks that wait for their items to end. `flow` is JSON, or `''` for a task no workflow ever ran on: a plain
/// `json_extract` fails the whole query on that, so it is asked only of JSON.
pub(in crate::engine) const WAITING_FOR_ITEMS: &str = "SELECT id FROM tasks \
     WHERE CASE WHEN json_valid(flow) THEN json_extract(flow, '$.kids') END = 'waiting' \
     AND state NOT IN ('merged', 'discarded')";

impl Engine {
    /// At a start: a task whose row says its workflow was doing something when the last Workroom ended is left
    /// where it is, waiting for the person. Nothing is run again.
    pub(in crate::engine) fn flow_recover(&self) {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, step, flow FROM tasks WHERE flow LIKE '%\"running\":{%'",
                    [],
                )
            })
            .unwrap_or_default();
        for task in rows {
            let flow = Flow::of(&task);
            let running = flow.0["running"].clone();
            if !running.is_object() {
                continue;
            }
            let task_id = task["id"].as_i64().unwrap_or(0);
            let what = match running["action"].as_str().unwrap_or("") {
                "start_agent" => "a turn the workflow had started".to_string(),
                "run_command" => "a command of the workflow".to_string(),
                other => format!("the workflow's {other}"),
            };
            let why = format!(
                "Workroom was restarted while {what} ran. It was not run again: nothing of a workflow is, after a restart. Move the item, choose an outcome or write to it to go on"
            );
            self.flow_put(task_id, |f| {
                f["waiting"] = json!("flagged");
                f["why"] = json!(why);
                f["running"] = Value::Null;
            });
            self.note(
                task_id,
                "workroom",
                "workflow.interrupted",
                json!({"step": task["step"], "was_running": running, "run_again": false, "principal": "workroom"}),
            );
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("{why}."), "error": true, "workflow": {"waiting": "flagged", "step": task["step"]}}),
            );
        }
    }

    /// At a start, after [`Self::flow_recover`]: what would have followed while Workroom was stopped, or as it
    /// stopped, and never did. A task that waits for its items, whose items have all ended (the last one ended just
    /// before the stop, before its maker was looked at), gets its `children_done`. An idle item with a message that
    /// wakes it (one that asks for an answer, or answers its own question) is started on it, after a message the person
    /// queued for it. Each is what the workflow or the message says should happen once; none of it was run before, so
    /// none of it is run again.
    pub(in crate::engine) fn flow_recover_waiting(&self) {
        let Some(me) = self.me() else {
            return;
        };
        let parents = self
            .db(|c| db::rows(c, WAITING_FOR_ITEMS, []))
            .unwrap_or_default();
        for p in parents {
            let id = p["id"].as_i64().unwrap_or(0);
            if me.children_due(id) {
                let me = me.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("flow-{id}"))
                    .spawn(move || me.children_check(id));
            }
        }
        // A task whose blockers all ended meanwhile gets its `unblocked`, as above.
        self.unblocked_recover();
        // A message still open for an item that has ended (it ended while Workroom was stopped, or under a version
        // that left its messages open) is closed now, with why, as it is when an item ends: it would otherwise sit in
        // Needs you, where Release is refused, and a sender that asked would never hear.
        let open = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT DISTINCT to_task FROM messages WHERE state IN ('waiting', 'held')",
                    [],
                )
            })
            .unwrap_or_default();
        for m in open {
            self.messages_to_ended(m["to_task"].as_i64().unwrap_or(0));
        }
        // Then what follows a turn's end, in its order: a message the person queued goes first, and a waiting message
        // from another agent wakes the item only after it. An item whose last turn its account's usage limit cut is
        // left to the start of that turn again (`resume_tick`), as a turn's end leaves it: a turn started here would
        // take its place, and the cut request would never run again.
        let items = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT to_task AS id FROM messages WHERE state = 'waiting' UNION SELECT task_id AS id FROM queued \
                     UNION SELECT id FROM tasks WHERE update_after != '' ORDER BY id",
                    [],
                )
            })
            .unwrap_or_default();
        for m in items {
            let id = m["id"].as_i64().unwrap_or(0);
            let cut = self
                .author_session(id)
                .is_ok_and(|s| self.waits_for_reset(s["id"].as_i64().unwrap_or(0)));
            if cut {
                continue;
            }
            me.send_queued(id);
            me.messages_after_turn(id);
        }
    }

    /// Where a task stands in its workflow, for a card: whether it waits for the person and why, the words its
    /// step offers, and what the workflow is doing on it or did last.
    pub(in crate::engine) fn flow_status(&self, task: &Value) -> Value {
        let flow = Flow::of(task);
        let own = Self::on_own_workflow(task);
        let open = !TaskState::is_closed(task);
        let step = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| step_of(&p, task["step"].as_str().unwrap_or("")).cloned())
            .unwrap_or(Value::Null);
        let acting = lock(&self.flowing).contains(&task["id"].as_i64().unwrap_or(0));
        let offered: Vec<Value> = if own && open && step["final"] != json!(true) {
            words_of(&step)
                .into_iter()
                .map(|w| json!({"word": w, "to": step["outcomes"][w.as_str()]}))
                .collect()
        } else {
            Vec::new()
        };
        json!({
            // `starts`: an item that comes into the step starts its agent (a `start_agent` under `on: enter`), so
            // the page can say when the step it waits in starts nothing by itself.
            "step": {"id": step["id"], "name": step["name"], "category": step["category"], "final": step["final"],
                "agent": step["agent"], "starts": starts_on_enter(&step)},
            // The person is waited for: a wait_for_person asked, or the workflow could not go on by itself.
            "waiting": own && open && !flow.waiting().is_empty(),
            "needs_person": own && open && flow.waiting() == "flagged",
            // It came from outside and its first step has not run: `POST /api/tasks/N/release` lets it.
            "held": own && open && flow.waiting() == "held",
            "why": if own && open { flow.0["why"].clone() } else { json!("") },
            "offered": offered,
            // The workflow is acting on it now: an agent it started, a command, or a list of actions.
            "busy": acting || flow.0["running"].is_object(),
            "running": flow.0["running"],
            "moves": flow.moves(),
            "last": flow.0["last"].as_array().cloned().unwrap_or_default(),
        })
    }

    /// The final step a task on a workflow of the person's own has come to while its work is neither merged nor
    /// discarded: `{"step", "name", "category", "changed"}` (`done` or `stopped`; whether its branch holds work since
    /// it left the base), else null. Its workflow has ended with it; its branch has not, for merging is the person's
    /// Finish and no step does it (docs/workflows.md). `versions` keeps the parsed versions read, for a caller that
    /// asks about many tasks.
    pub(in crate::engine) fn ended_in_flow(
        &self,
        task: &Value,
        versions: &mut HashMap<String, Option<Value>>,
    ) -> Value {
        let open = !["merged", "discarded"].contains(&task["state"].as_str().unwrap_or(""));
        if !open || !Self::on_own_workflow(task) {
            return Value::Null;
        }
        let sha = task["workflow_sha"].as_str().unwrap_or("").to_string();
        let parsed = versions
            .entry(sha.clone())
            .or_insert_with(|| self.version(&sha).ok());
        match parsed
            .as_ref()
            .and_then(|p| step_of(p, task["step"].as_str().unwrap_or("")))
        {
            Some(s) if s["final"] == json!(true) => {
                // Whether its branch holds work since it left the base: else there is nothing to merge.
                let head = task["head_sha"].as_str().unwrap_or("");
                let changed = !head.is_empty() && task["base_sha"].as_str() != Some(head);
                json!({"step": s["id"], "name": s["name"], "category": s["category"], "changed": changed})
            }
            _ => Value::Null,
        }
    }

    /// The same for a task's own view, with its workflow, the item that made it and the items it made.
    pub(in crate::engine) fn flow_view(&self, task: &Value) -> Value {
        let mut v = self.flow_status(task);
        let task_id = task["id"].as_i64().unwrap_or(0);
        v["id"] = task["workflow"].clone();
        v["sha"] = task["workflow_sha"].clone();
        v["builtin"] = json!(!Self::on_own_workflow(task));
        v["visits"] = visits_of(task);
        v["parent"] = match task["parent_id"].as_i64() {
            Some(0) | None => Value::Null,
            Some(p) => json!(p),
        };
        v["children"] = json!(self.children_of(task_id));
        // Who a message written to the item now goes to: its step's agent, else the item's own.
        v["reply_to"] = self.reply_to(task);
        // What the agent of the last finished turn said, without its outcome line.
        v["note"] = self.flow_kept(task_id, "note");
        // The last command a step of its workflow ran on it (the tests, say): what Review & finish shows under
        // "How it was tested", beside or instead of the project's own check. What the agent was told stays out.
        v["command"] = match self.flow_kept(task_id, "command") {
            c if c.is_object() && c["run"].is_array() => {
                json!({"step": c["step"], "head": c["head"], "result": c["result"], "run": c["run"], "exit_code": c["exit_code"],
                    "duration_ms": c["duration_ms"], "why": c["why"], "output": c["output"], "ts": c["ts"]})
            }
            _ => Value::Null,
        };
        // The reason the person gave with an outcome they chose or a move they made, until an agent has been told it.
        v["choice"] = match self.flow_kept(task_id, "choice") {
            c if c["message"].as_str().is_some_and(|m| !m.is_empty()) => c,
            _ => Value::Null,
        };
        // The steps of its version of the workflow, for the person's "move to": each with whether it takes an
        // item moved by hand.
        v["steps"] = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| p["steps"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|s| json!({"id": s["id"], "name": s["name"], "category": s["category"], "manual": s["manual"], "final": s["final"], "agent": s["agent"],
                "starts": starts_on_enter(s)}))
            .collect();
        // The person may run the step the item is in once more (`POST /api/tasks/N/move` with `again`): on a
        // workflow of their own, an open item, a step that is not final, nothing running, and not an item from
        // outside that waits to be let in (its step has not run; Let it in runs it).
        let open = !TaskState::is_closed(task);
        v["can_run_again"] = json!(
            Self::on_own_workflow(task)
                && open
                && v["held"] != json!(true)
                && v["step"]["final"] != json!(true)
                && v["step"]["id"].is_string()
                && v["busy"] != json!(true)
                && task["state"] != TaskState::Working
        );
        v["limits"] = json!({"moves": MAX_AUTO_MOVES, "chain": MAX_CHAIN, "items_per_action": MAX_ITEMS_PER_ACTION,
            "children": MAX_CHILDREN, "item_depth": MAX_ITEM_DEPTH});
        v
    }
}
