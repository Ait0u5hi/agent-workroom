//! The `create_items` action: items a task makes, how deep they go, and the parent's step when they have ended.

use super::*;

impl Engine {
    /// How many items stand between a task and one a person made.
    pub(super) fn item_depth(&self, task_id: i64) -> i64 {
        let (mut depth, mut at) = (0, task_id);
        while depth <= MAX_ITEM_DEPTH {
            let parent = self
                .row("tasks", at)
                .ok()
                .and_then(|t| t["parent_id"].as_i64())
                .unwrap_or(0);
            if parent == 0 {
                break;
            }
            depth += 1;
            at = parent;
        }
        depth
    }

    /// Make the action's items under the task, each in the task's project and organization, on the workflow it
    /// names or the one any new task of the project gets. Past a limit nothing is made.
    pub(super) fn act_create_items(
        &self,
        at: &At,
        value: &Value,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task_id = at.task_id;
        let items: Vec<Value> = value.as_array().cloned().unwrap_or_default();
        let task = self.task(task_id).map_err(|r| r.text)?;
        let have = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM tasks WHERE parent_id = ?1",
                    params![task_id],
                )
            })
            .map_err(|r| r.text)?
            .map_or(0, |r| r["n"].as_i64().unwrap_or(0));
        let depth = self.item_depth(task_id);
        let limit = if depth >= MAX_ITEM_DEPTH {
            Some(format!(
                "this item was made by an item that was itself made by one, and items are made {MAX_ITEM_DEPTH} deep at most"
            ))
        } else if items.len() > MAX_ITEMS_PER_ACTION {
            Some(format!(
                "one create_items makes {MAX_ITEMS_PER_ACTION} items at most, and this one names {}",
                items.len()
            ))
        } else if have + items.len() as i64 > MAX_CHILDREN {
            Some(format!(
                "an item makes {MAX_CHILDREN} items at most in all; this one has made {have} and would make {} more",
                items.len()
            ))
        } else {
            None
        };
        if let Some(why) = limit {
            let why = format!("create_items made nothing: {why}");
            self.flow_log(
                at,
                chain,
                "create_items",
                "refused",
                &why,
                json!({"why": why, "asked": items.len(), "made": [], "depth": depth, "children": have}),
            );
            return Err(why);
        }
        let (mut made, mut refused) = (Vec::new(), Vec::new());
        for item in &items {
            let title = item["title"].as_str().unwrap_or("").to_string();
            let mut body = json!({
                "project_id": task.project_id,
                "title": title,
                "prompt": item["prompt"].as_str().filter(|p| !p.trim().is_empty()).unwrap_or(&title),
            });
            if let Some(workflow) = item["workflow"].as_str() {
                body["workflow"] = json!(workflow);
            }
            let by = tasks::Made {
                parent: task_id,
                principal: &chain.cause.principal,
                source: "",
                by: "create_items",
                hold: None,
            };
            match self.create_task_by(&body, &at.actor, Some(by)) {
                Ok(child) => made.push(child["id"].clone()),
                Err(r) => refused.push(json!({"title": title, "why": r.text})),
            }
        }
        if !made.is_empty() {
            self.flow_put(task_id, |f| f["kids"] = json!("waiting"));
        }
        let text = format!(
            "made {} item{}{}",
            made.len(),
            if made.len() == 1 { "" } else { "s" },
            if refused.is_empty() {
                String::new()
            } else {
                format!(", {} refused", refused.len())
            }
        );
        self.flow_log(
            at,
            chain,
            "create_items",
            if refused.is_empty() {
                "made"
            } else {
                "refused"
            },
            &text,
            json!({"made": made, "refused": refused}),
        );
        if refused.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "create_items could not make {} of its items: {}",
                refused.len(),
                refused
                    .iter()
                    .map(|r| format!(
                        "{}: {}",
                        r["title"].as_str().unwrap_or(""),
                        r["why"].as_str().unwrap_or("")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        }
    }

    /// The items a task made, each with whether it has ended: it is in a final step, or was merged or discarded.
    pub(super) fn children_of(&self, task_id: i64) -> Vec<Value> {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, title, state, step, workflow, workflow_sha FROM tasks WHERE parent_id = ?1 ORDER BY id",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        rows.into_iter()
            .map(|mut t| {
                t["ended"] = json!(self.has_ended(&t));
                if let Some(o) = t.as_object_mut() {
                    o.remove("workflow_sha");
                }
                t
            })
            .collect()
    }

    /// Whether a task (a row with its `state`, `step` and `workflow_sha`) has ended: it is in a final step of its
    /// workflow, or was merged or discarded.
    pub(in crate::engine) fn has_ended(&self, t: &Value) -> bool {
        TaskState::is_closed(t)
            || self
                .version(t["workflow_sha"].as_str().unwrap_or(""))
                .ok()
                .and_then(|p| {
                    step_of(&p, t["step"].as_str().unwrap_or("")).map(|s| s["final"] == json!(true))
                })
                .unwrap_or(false)
    }

    /// A task has ended. When another made it, that one may have `children_done` to carry out; a task it blocks
    /// may have `unblocked`.
    pub(in crate::engine) fn child_ended(&self, task_id: i64) {
        let parent = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| t["parent_id"].as_i64())
            .unwrap_or(0);
        if parent != 0 {
            self.children_soon(parent);
        }
        self.blocker_ended(task_id);
        self.request_ended(task_id);
    }

    /// When a task's `children_done` is due, carry it out in a thread of its own: whoever asks (the end of an
    /// item, a move into the step) does not wait for the task's actions.
    pub(in crate::engine) fn children_soon(&self, task_id: i64) {
        // What waits for the same moments (no turn, no run, the person not asked) looks too.
        self.unblocked_soon(task_id);
        let Some(me) = self.me() else {
            return;
        };
        if !me.children_due(task_id) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name(format!("flow-{task_id}"))
            .spawn(move || me.children_check(task_id));
    }

    /// Whether a task waits for the items it made, they have all ended, and its step says what follows that.
    pub(super) fn children_due(&self, task_id: i64) -> bool {
        let Ok(task) = self.row("tasks", task_id) else {
            return false;
        };
        if !Self::on_own_workflow(&task)
            || Flow::of(&task).0["kids"] != "waiting"
            || TaskState::is_closed(&task)
        {
            return false;
        }
        // Not while the item waits for the person (its workflow stopped, a step asked them, or it is held): nothing of
        // the workflow runs by itself then, and after a restart nothing that was under way is run again. The items
        // stay waited for: once the person goes on (moves it, picks an outcome, writes to it), the end of that looks.
        if !Flow::of(&task).waiting_for_person().is_empty() {
            return false;
        }
        // Not while a turn runs in the task: the list's agent would not start over it, and its command would run
        // while the agent writes. The end of that turn looks again (`flow_turn_end`, through `flow_done`), and so
        // does one that ends without it: abandoned, or its second try refused (`children_soon`).
        if !matches!(self.running_session(task_id), Ok(None)) {
            return false;
        }
        let listens = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| step_of(&p, task["step"].as_str().unwrap_or("")).cloned())
            .is_some_and(|s| {
                s["final"] != json!(true)
                    && s["on"]["children_done"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty())
            });
        let children = self.children_of(task_id);
        listens && !children.is_empty() && children.iter().all(|c| c["ended"] == json!(true))
    }

    /// Carry out `children_done` on a task when it is due: once for each time its items have all ended.
    pub(super) fn children_check(self: &Arc<Self>, task_id: i64) {
        if !self.children_due(task_id) {
            return;
        }
        // A run that is under way on the task looks again when it ends (`flow_done`), and so does a turn.
        let Some(claim) = self.flow_claim_wait(task_id) else {
            return;
        };
        // Asked again with the task held, a turn's end included: the items are marked as answered only when the
        // list is about to run, before it, so that an item this list makes is waited for anew.
        if self.children_due(task_id) {
            self.flow_put(task_id, |f| f["kids"] = json!("done"));
            self.flow_chain(
                task_id,
                "children_done",
                Chain::new(Cause::event("children".into(), "children_done")),
            );
        }
        self.flow_done(claim);
    }
}
