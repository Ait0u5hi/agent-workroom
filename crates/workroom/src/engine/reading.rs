//! What the page reads: the state, a task's view, its events, its diff and files, the record, consent, and the
//! record's check.

use super::*;

impl Engine {
    // ------------------------------------------------------------------ reading

    pub fn state(&self) -> R<Value> {
        let agents = self.agents();
        let agent = &agents.every;
        let (
            mut projects,
            mut tasks,
            pending,
            sessions,
            last,
            waiting,
            checks,
            granted,
            state_events,
            act_events,
            ended_rows,
            held_rows,
            resumes_rows,
        ) = self.db(|c| {
            Ok((
                db::rows(c, "SELECT * FROM projects ORDER BY id", [])?,
                db::rows(
                    c,
                    "SELECT * FROM tasks WHERE state != 'discarded' ORDER BY id DESC",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT task_id, COUNT(*) AS n FROM permissions WHERE state = 'pending' GROUP BY task_id",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT task_id, cost_usd, no_cost FROM sessions ORDER BY id",
                    [],
                )?,
                db::one(c, "SELECT COALESCE(MAX(id), 0) AS id FROM events", [])?,
                db::rows(
                    c,
                    "SELECT p.id AS permission_id, p.task_id, p.tool, p.input, p.asked_ts, t.title FROM permissions p \
                     JOIN tasks t ON t.id = p.task_id WHERE p.state = 'pending' AND t.state != 'discarded' ORDER BY p.id",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT task_id, state, head FROM checks WHERE id IN (SELECT MAX(id) FROM checks GROUP BY task_id)",
                    [],
                )?,
                db::rows(c, "SELECT * FROM project_rules ORDER BY id", [])?,
                db::rows(
                    c,
                    "SELECT task_id, ts FROM events \
                     WHERE id IN (SELECT MAX(id) FROM events WHERE kind = 'state' GROUP BY task_id)",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT task_id, ts, kind, data FROM events \
                     WHERE id IN (SELECT MAX(id) FROM events WHERE kind IN ('tool', 'say', 'ask') GROUP BY task_id)",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT s.task_id, t.state, t.outcome, t.ended_ts FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE t.id IN (SELECT MAX(t2.id) FROM turns t2 JOIN sessions s2 ON s2.id = t2.session_id \
                     WHERE s2.role = 'author' GROUP BY s2.task_id) AND t.state != 'running'",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT m.id, m.from_task, m.from_name, m.to_task, m.text, m.needs_reply, m.why, m.created_ts, \
                     t.title AS to_title, f.title AS from_title FROM messages m JOIN tasks t ON t.id = m.to_task \
                     LEFT JOIN tasks f ON f.id = m.from_task WHERE m.state = 'held' AND t.state != 'discarded' ORDER BY m.id",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT task_id, MAX(at) AS at FROM resume_after_limit GROUP BY task_id",
                    [],
                )?,
            ))
        })?;
        // For the Overview: when each task came to its state, and the last thing its agent did, cut short. Fetched in
        // the same DB snapshot above instead of separate queries per task.
        let state_ts_by_task: HashMap<i64, Value> = state_events
            .into_iter()
            .map(|r| (r["task_id"].as_i64().unwrap_or(0), r["ts"].clone()))
            .collect();
        let act_by_task: HashMap<i64, Value> = act_events
            .into_iter()
            .map(|a| {
                let id = a["task_id"].as_i64().unwrap_or(0);
                let data = a["data"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok());
                (
                    id,
                    json!({"ts": a["ts"], "kind": a["kind"], "data": clip_value(&data.unwrap_or(Value::Null), 200)}),
                )
            })
            .collect();
        let ended: HashMap<i64, Value> = ended_rows
            .into_iter()
            .map(|r| {
                let id = r["task_id"].as_i64().unwrap_or(0);
                let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
                (
                    id,
                    json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"]}),
                )
            })
            .collect();
        for task in tasks.iter_mut() {
            let tid = task["id"].as_i64().unwrap_or(0);
            task["last_turn"] = ended.get(&tid).cloned().unwrap_or(Value::Null);
            task["state_ts"] = state_ts_by_task
                .get(&tid)
                .cloned()
                .unwrap_or_else(|| task["created_ts"].clone());
            task["activity"] = act_by_task.get(&tid).cloned().unwrap_or(Value::Null);
        }
        // Every request and question that waits on the person, oldest first, with one line on what it is about, and
        // the words offered for "always allow" under its task's rules.
        let mut allowed_of: HashMap<i64, (Vec<rules::Grant>, rules::Rules)> = HashMap::new();
        let waiting: Vec<Value> = waiting
            .into_iter()
            .map(|mut w| {
                let input = w["input"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or(Value::Null);
                w["what"] = json!(summarize(w["tool"].as_str().unwrap_or(""), &input));
                let task_id = w["task_id"].as_i64().unwrap_or(0);
                let allowed = allowed_of
                    .entry(task_id)
                    .or_insert_with(|| self.allowed_now(task_id));
                w["prefix"] = json!(offered_prefix(
                    w["tool"].as_str().unwrap_or(""),
                    &input,
                    allowed
                ));
                if let Some(o) = w.as_object_mut() {
                    o.remove("input");
                }
                w
            })
            .collect();
        // Messages between agents that are held for the person (`messages/`), oldest first: Needs you lists them, and
        // each task counts its own.
        let held: Vec<Value> = held_rows
            .into_iter()
            .map(|mut m| {
                m["text"] = json!(clip(m["text"].as_str().unwrap_or(""), 600));
                m["needs_reply"] = json!(m["needs_reply"] == json!(1));
                m
            })
            .collect();
        // The quick chats' project is Workroom's own, not one of the person's: its tasks say they are chats.
        let chats_id = projects
            .iter()
            .find(|p| p["kind"] == chats::CHATS)
            .map(|p| p["id"].clone());
        projects.retain(|p| p["kind"] != chats::CHATS);
        // What each project's agents run with, where the project has settings of its own.
        for project in projects.iter_mut() {
            let dir = project["path"].as_str().unwrap_or("").to_string();
            let own: Vec<&str> = agents
                .own
                .get(&dir)
                .map(|v| v.iter().map(|(k, _)| *k).collect())
                .unwrap_or_default();
            let a = agents.for_dir(&dir);
            project["own_settings"] = json!(own);
            project["org"] = json!(agents.org_of(&dir));
            // What a person allowed for every task of this project, in answer to a request.
            project["allowed"] = allowed_rows(
                granted
                    .iter()
                    .filter(|r| r["project_id"] == project["id"])
                    .cloned()
                    .collect(),
            );
            // `word` is what a task names: a kind's word, or an account's id.
            project["kinds"] = json!(kinds_offered(&agents, &dir));
            project["agent"] = json!({
                "id": a.id,
                "kind": a.kind.name(),
                "network": a.reaches(),
                "rules": {
                    "edits": a.rules.edits.word(),
                    "commands": a.rules.commands.word(),
                    "other_tools": a.rules.other_tools.word(),
                    "read_commands": if a.rules.read_commands { "allow" } else { "ask" },
                },
            });
        }
        // Items whose last turn its account's usage limit cut: Workroom starts it again by itself at this time.
        let resumes_by_task: HashMap<i64, Value> = resumes_rows
            .into_iter()
            .map(|r| (r["task_id"].as_i64().unwrap_or(0), r["at"].clone()))
            .collect();
        let pending_by_task: HashMap<i64, i64> = pending
            .into_iter()
            .map(|p| {
                (
                    p["task_id"].as_i64().unwrap_or(0),
                    p["n"].as_i64().unwrap_or(0),
                )
            })
            .collect();
        let mut sessions_by_task: HashMap<i64, Vec<Value>> = HashMap::new();
        for s in sessions {
            sessions_by_task
                .entry(s["task_id"].as_i64().unwrap_or(0))
                .or_default()
                .push(s);
        }
        let mut held_by_task: HashMap<i64, usize> = HashMap::new();
        for m in &held {
            *held_by_task
                .entry(m["to_task"].as_i64().unwrap_or(0))
                .or_default() += 1;
        }
        let checks_by_task: HashMap<i64, Value> = checks
            .into_iter()
            .map(|c| (c["task_id"].as_i64().unwrap_or(0), c))
            .collect();
        let mut versions = HashMap::new();
        for task in tasks.iter_mut() {
            let tid = task["id"].as_i64().unwrap_or(0);
            // The final step of its own workflow it has come to, its work not merged yet: Finish is left to do.
            task["ended_in"] = self.ended_in_flow(task, &mut versions);
            task["resumes_at"] = resumes_by_task.get(&tid).cloned().unwrap_or(Value::Null);
            let n = pending_by_task.get(&tid).copied().unwrap_or(0);
            let mine = sessions_by_task.get(&tid).map(Vec::as_slice).unwrap_or(&[]);
            let cost: f64 = mine
                .iter()
                .map(|s| s["cost_usd"].as_f64().unwrap_or(0.0))
                .sum();
            actions::show_own_agent(task);
            task["pending"] = json!(n);
            task["messages_held"] = json!(held_by_task.get(&tid).copied().unwrap_or(0));
            task["chat"] = json!(chats_id.as_ref() == Some(&task["project_id"]));
            // What its turns reported, added up. Where none reported a cost and one said why not, the total is
            // unknown (null) with that reason: a turn on a model server of the person's own has no cost to show.
            let no_cost = mine
                .iter()
                .rev()
                .find_map(|s| s["no_cost"].as_str().filter(|w| !w.is_empty()));
            task["cost_usd"] = match no_cost {
                Some(_) if cost == 0.0 => Value::Null,
                _ => json!(cost),
            };
            task["no_cost"] = json!(no_cost.unwrap_or(""));
            // The task's latest check, and whether it ran on the commit the task is at.
            task["check"] = checks_by_task.get(&tid).map_or(Value::Null, |c| {
                json!({"state": c["state"], "current": c["head"] != "" && c["head"] == task["head_sha"]})
            });
            // `/api/state` carries the per-agent report map at top level; omit the raw blob from each task row.
            if let Some(o) = task.as_object_mut() {
                o.remove("agent_report");
            }
        }
        Ok(json!({
            "product": "Workroom",
            "version": env!("CARGO_PKG_VERSION"),
            "home": self.home.to_string_lossy(),
            "agent": {
                "id": agent.id,
                "kind": agent.kind.name(),
                "program": agent.program.to_string_lossy(),
                "sign_in": if agent.login_file.is_some() { "the program's own sign-in, shown to it read-only" } else { "none" },
                "network": agent.reaches(),
                "sandbox": Backend::Bwrap.label(),
                "rules": {
                    "edits": agent.rules.edits.word(),
                    "commands": agent.rules.commands.word(),
                    "other_tools": agent.rules.other_tools.word(),
                    "read_commands": if agent.rules.read_commands { "allow" } else { "ask" },
                },
            },
            "projects": projects,
            // The project that holds the quick chats, once there is one; its tasks are marked `chat`.
            "chats_project": chats_id,
            // The agents a quick chat can run: those every project without settings of its own can.
            "chat_kinds": kinds_offered(&agents, &self.home.join("chats").to_string_lossy()),
            // The agents a task on a project with no settings of its own can run, what new work runs as first, each
            // with the places it reaches: setup and Settings say them.
            "kinds": kinds_offered(&agents, ""),
            "tasks": tasks,
            // What each agent last said it offers: the reply box's menus, for a task whose agent has not reported yet.
            "agent_reports": self.reports_by_agent(),
            "last_event": last.map_or(json!(0), |l| l["id"].clone()),
            "waiting": waiting,
            "held_messages": held,
            // Follow-up tasks agents proposed, waiting for the person to start or dismiss (`proposals.rs`).
            "proposals": self.open_proposals(),
            // Links between tasks (`links.rs`): each `blocks` link says whether its blocker has ended.
            "links": self.state_links(),
            // Requests between goals that are open, or were answered in the last day (`requests.rs`).
            "requests": self.requests_now(),
            // "Before you start" waits to be read: a change made anywhere (an account added, a setting, the terminal)
            // shows the page's banner at its next reading of the state.
            "consent_needed": self.require_consent().is_err(),
        }))
    }

    fn parse_events(rows: Vec<Value>) -> Vec<Value> {
        rows.into_iter()
            .map(|mut e| {
                let data = e["data"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok());
                e["data"] = data.unwrap_or(Value::Null);
                e
            })
            .collect()
    }

    pub(super) fn last_author_turn(&self, task_id: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT t.state, t.outcome, t.ended_ts FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author' AND t.state != 'running' \
                 ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        })?;
        Ok(row.map_or(Value::Null, |r| {
            let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
            json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"]})
        }))
    }

    pub fn task_view(&self, task_id: i64) -> R<Value> {
        // The task, its turns and the messages that wait in it are read in one go, as they are written (a waiting
        // message leaves the line as its turn begins and the task works): a view never shows a turn running in a task
        // read a moment before as idle, with the message it sends gone from the line.
        let (task, sessions, turns, mut perms, events, queued, resumes_row, attached_row, last_turn_row) = self.db(|c| {
            Ok((
                db::one(c, "SELECT * FROM tasks WHERE id = ?1", params![task_id])?,
                db::rows(c, "SELECT * FROM sessions WHERE task_id = ?1 ORDER BY id", params![task_id])?,
                db::rows(
                    c,
                    "SELECT t.* FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 ORDER BY t.id",
                    params![task_id],
                )?,
                db::rows(
                    c,
                    // How many requests the same turn made before each one, so the page can show a new request as new and
                    // not as the last one coming back.
                    "SELECT p.*, (SELECT COUNT(*) FROM permissions q WHERE q.turn_id = p.turn_id AND q.id < p.id) AS asked_before \
                     FROM permissions p WHERE p.task_id = ?1 AND p.state = 'pending' ORDER BY p.id",
                    params![task_id],
                )?,
                db::rows(
                    c,
                    &format!("SELECT * FROM (SELECT * FROM events WHERE task_id = ?1 ORDER BY id DESC LIMIT {MAX_VIEW_EVENTS}) ORDER BY id"),
                    params![task_id],
                )?,
                composer::queued_in(c, task_id)?,
                db::one(
                    c,
                    "SELECT MAX(at) AS at FROM resume_after_limit WHERE task_id = ?1",
                    params![task_id],
                )?,
                db::one(
                    c,
                    "SELECT extra FROM task_attachments WHERE task_id = ?1",
                    params![task_id],
                )?,
                db::one(
                    c,
                    "SELECT t.state, t.outcome, t.ended_ts FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1 AND s.role = 'author' AND t.state != 'running' \
                     ORDER BY t.id DESC LIMIT 1",
                    params![task_id],
                )?,
            ))
        })?;
        let mut task = task.ok_or_else(|| not_found("task", task_id))?;
        // A turn its account's usage limit cut starts again by itself at this time; the page says so, not "failed".
        task["resumes_at"] = resumes_row.map_or(Value::Null, |r| r["at"].clone());
        // What the person attached to the task's own prompt, by name and size.
        task["prompt_attachments"] = attached_row
            .map(|row| composer::Extra::stored_in(&row))
            .unwrap_or_default()
            .shown();
        task["last_turn"] = last_turn_row.map_or(Value::Null, |r| {
            let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
            json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"]})
        });
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        // The words offered for "always allow" are those that would cover the command, with what the task allows.
        let allowed = if perms.is_empty() {
            (Vec::new(), rules::Rules::default())
        } else {
            self.allowed_now(task_id)
        };
        for p in perms.iter_mut() {
            let input = p["input"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            p["prefix"] = json!(offered_prefix(
                p["tool"].as_str().unwrap_or(""),
                &input,
                &allowed
            ));
            p["input"] = input;
        }
        let chat = project["kind"] == chats::CHATS;
        task["chat"] = json!(chat);
        let agent = self.task_agent(task_id).ok();
        // Where the task stands in its workflow: its step, whether it waits for the person and why, the words
        // offered, and what the workflow last did.
        let workflow = self.flow_view(&task);
        // The step that ended its workflow, as the state's list of tasks says it: the page reads it here too.
        task["ended_in"] = self.ended_in_flow(&task, &mut HashMap::new());
        // Who speaks in it now, and what it runs as, in the person's words (an account's label, not its id).
        task["speaker"] = json!(self.speaker(task_id));
        task["runs_as_name"] = json!(self.account_name(&self.agent_id(task_id)));
        // The item's agent is the one it was made to run as; the one a step put on it is beside it (`agent_on`).
        actions::show_own_agent(&mut task);
        Ok(json!({
            "task": task,
            "project": project,
            // A quick chat: no project of the person's, nothing to finish.
            "chat": chat,
            // A cost no program reported is null here, with `no_cost` saying why.
            "sessions": db::unknown_costs(sessions),
            "turns": db::unknown_costs(turns),
            "permissions": perms,
            // What a person allowed without asking, in words: in this task, then for its project.
            "rules": self.grants(task_id).iter().map(|g| if !g.project { g.words() } else if chat { format!("{} (every quick chat)", g.words()) } else { format!("{} (this project)", g.words()) }).collect::<Vec<_>>(),
            "check": self.last_check(task_id),
            // The places the task's agent reaches, as its sandbox is made (`AgentEntry::reaches`): its account's own,
            // not those of what new work runs as. None when the settings no longer offer what it runs as.
            "network": agent.as_ref().map(|a| a.reaches()),
            // What a command the agent runs reaches: Claude Code's own command sandbox, switched on by the wall,
            // takes the network from its commands (`wall::settings`); another program's commands reach what it does.
            "commands_network": agent.as_ref().map(|a| if a.protocol() == Protocol::ClaudeStream { Vec::new() } else { a.reaches() }),
            "workflow": workflow,
            "queued": queued,
            "events_cut": events.len() >= MAX_VIEW_EVENTS,
            "events": Self::parse_events(events),
        }))
    }

    pub fn events_after(&self, after: i64) -> Vec<Value> {
        Self::parse_events(
            self.db(|c| {
                db::rows(
                    c,
                    &format!("SELECT * FROM events WHERE id > ?1 ORDER BY id LIMIT {EVENT_BATCH}"),
                    params![after],
                )
            })
            .unwrap_or_default(),
        )
    }

    pub fn diff(&self, task_id: i64) -> R<Value> {
        self.diff_cut(task_id, MAX_PATCH)
    }

    /// The task's change as `diff` gives it, with its patch cut at `max_patch` bytes: 0 for the list of files alone.
    pub(crate) fn diff_cut(&self, task_id: i64, max_patch: usize) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let (worktree, base) = (
            task["worktree"].as_str().unwrap_or(""),
            task["base_sha"].as_str().unwrap_or(""),
        );
        if worktree.is_empty() {
            return Ok(
                json!({"base": "", "head": "", "stat": "", "files": [], "patch": "", "cut": false}),
            );
        }
        let wt = Path::new(worktree);
        // Where the base branch is now, for an open task: it may have moved on since the task started, and a finish
        // merges onto where it is then, not onto `base`.
        let mut base_tip = String::new();
        // Files in the worktree that no commit holds (edited there by hand since the last turn): a finish does not
        // take them, and its confirm says so.
        let mut uncommitted = None;
        let (d, head, dir) = if wt.is_dir() && worktree::is_worktree(wt) {
            uncommitted = worktree::uncommitted_work(wt).ok();
            let d = worktree::diff(wt, base, max_patch).map_err(|e| no(500, e))?;
            if !TaskState::is_closed(&task) {
                let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
                base_tip = worktree::head_of(
                    Path::new(project["path"].as_str().unwrap_or("")),
                    project["base_branch"].as_str().unwrap_or(""),
                )
                .unwrap_or_default();
            }
            (d, worktree::head(wt).unwrap_or_default(), wt.to_path_buf())
        } else {
            // A merged task's worktree is removed (`tidy.rs`), a discarded one's too: the change is read in the
            // project folder, to the branch's tip while it is there, else to the last commit the task kept.
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let repo = Path::new(project["path"].as_str().unwrap_or(""));
            let branch = task["branch"].as_str().unwrap_or("");
            let head = if !branch.is_empty() && worktree::branch_exists(repo, branch) {
                worktree::head_of(repo, branch).unwrap_or_default()
            } else {
                task["head_sha"].as_str().unwrap_or("").to_string()
            };
            if head.is_empty() || base.is_empty() {
                return Ok(
                    json!({"base": base, "head": head, "branch": task["branch"], "stat": "", "files": [], "patch": "", "cut": false}),
                );
            }
            let d = worktree::diff_to(repo, base, &head, max_patch).map_err(|e| no(500, e))?;
            (d, head, repo.to_path_buf())
        };
        // How many commits the branch has since it left the base: what Finish would bring, as its confirmation says.
        let commits = worktree::commits_between(&dir, base, &head).ok();
        // What Finish runs after the merge, so its confirm can name it.
        let after_finish = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()
            .and_then(|p| p["after_finish"].as_str().map(str::to_string))
            .unwrap_or_default();
        Ok(json!({
            "after_finish": after_finish,
            "base": base,
            "base_tip": base_tip,
            "head": head,
            "branch": task["branch"],
            "commits": commits,
            "stat": d.stat,
            "files": d.files.iter().map(|(s, f)| json!({"status": s, "path": f})).collect::<Vec<_>>(),
            "patch": d.patch,
            "cut": d.cut,
            "uncommitted": uncommitted,
        }))
    }

    /// One file of the task's change as it was where the work started (`side` "old") and as it is (`side` "new"), for
    /// the Changes view's previews (rendered Markdown, a table, a picture): text up to 1 MB, a picture (PNG, JPEG, GIF
    /// or WebP, by its name) up to 5 MB as base64. Read from the same commits as the diff, never from the files on
    /// disk; `kind` is `missing` where that side has no such file (a new one, a removed one).
    pub fn task_file(&self, task_id: i64, path: &str, side: &str) -> R<Value> {
        const TEXT: usize = 1 << 20;
        const PICTURE: usize = 5 << 20;
        use base64ct::Encoding;
        let task = self.row("tasks", task_id)?;
        let base = task["base_sha"].as_str().unwrap_or("").to_string();
        let worktree = task["worktree"].as_str().unwrap_or("");
        let wt = Path::new(worktree);
        let (dir, head) = if !worktree.is_empty() && wt.is_dir() && worktree::is_worktree(wt) {
            (wt.to_path_buf(), worktree::head(wt).unwrap_or_default())
        } else {
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let repo = PathBuf::from(project["path"].as_str().unwrap_or(""));
            let branch = task["branch"].as_str().unwrap_or("");
            let head = if !branch.is_empty() && worktree::branch_exists(&repo, branch) {
                worktree::head_of(&repo, branch).unwrap_or_default()
            } else {
                task["head_sha"].as_str().unwrap_or("").to_string()
            };
            (repo, head)
        };
        let commit = match side {
            "old" => base,
            "new" => head,
            _ => return Err(no(400, "`side` is old or new")),
        };
        if commit.is_empty() {
            return Err(no(409, "the task has no work to show yet"));
        }
        let lower = path.to_ascii_lowercase();
        let picture = [
            ("png", "image/png"),
            ("jpg", "image/jpeg"),
            ("jpeg", "image/jpeg"),
            ("gif", "image/gif"),
            ("webp", "image/webp"),
        ]
        .iter()
        .find(|(end, _)| lower.ends_with(&format!(".{end}")))
        .map(|(_, t)| *t);
        let max = if picture.is_some() { PICTURE } else { TEXT };
        let Some((bytes, cut)) = worktree::blob_at(&dir, &commit, path, max) else {
            return Ok(json!({"path": path, "side": side, "kind": "missing"}));
        };
        Ok(match picture {
            Some(t) if !cut => {
                json!({"path": path, "side": side, "kind": "image", "type": t, "size": bytes.len(),
                "data": base64ct::Base64::encode_string(&bytes)})
            }
            Some(_) => json!({"path": path, "side": side, "kind": "too_large", "max": max}),
            None if bytes.contains(&0) => {
                json!({"path": path, "side": side, "kind": "binary", "size": bytes.len()})
            }
            None => {
                json!({"path": path, "side": side, "kind": "text", "text": String::from_utf8_lossy(&bytes), "cut": cut})
            }
        })
    }

    pub fn record_entries(&self, task_id: Option<i64>, limit: usize) -> R<Value> {
        let path = crate::paths::record_file(&self.home);
        let _lock = ledger::record::read_lock(&path);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(no(500, format!("the record cannot be read: {e}"))),
        };
        let want = task_id.map(subject);
        let mut entries: Vec<Value> = text
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            // A task's entries: those about it, and the decisions an earlier version kept for it, which are about
            // their area and name the task.
            .filter(|e| {
                want.as_deref().is_none_or(|s| {
                    e["subject"] == s
                        || (e["action"] == "decision" && e["detail"]["task"].as_i64() == task_id)
                })
            })
            .collect();
        let total = entries.len();
        if entries.len() > limit {
            entries.drain(..entries.len() - limit);
        }
        Ok(json!({"total": total, "entries": entries}))
    }

    /// "Before you start", as it reads with the settings this program runs with, and whether it is accepted.
    pub fn consent_view(&self) -> R<Value> {
        let last = self.consent_word().map_err(|e| no(500, e))?;
        Ok(crate::consent::status_of(last.as_ref(), &self.facts()))
    }

    /// The record's last word about consent. The record is read again only when it changed since the last reading:
    /// it is asked before every start of an agent, and it can be changed from a terminal while this program runs.
    fn consent_word(&self) -> Result<Option<crate::consent::Last>, String> {
        let file = crate::paths::record_file(&self.home);
        let mut cached = lock(&self.consent_word);
        let seen = Seen::of(std::slice::from_ref(&file));
        if let Some((was, last)) = cached.as_ref() {
            if *was == seen {
                return Ok(last.clone());
            }
        }
        let last = crate::consent::last_word(&file)?;
        *cached = Some((seen, last.clone()));
        Ok(last)
    }

    /// Accept the text the page showed. `hash` is that text's: a text that changed meanwhile is not accepted.
    pub fn accept_consent(&self, hash: &str) -> R<Value> {
        let facts = self.facts();
        if hash != crate::consent::hash(&facts) {
            return Err(no(
                409,
                "\"Before you start\" changed since this page showed it. Read it again.",
            ));
        }
        self.rec(
            "person",
            "consent.accept",
            "consent",
            crate::consent::accept_detail(&facts, "page"),
        )
        .map_err(|e| {
            no(
                500,
                format!("the acceptance could not be written to the record: {e}"),
            )
        })?;
        self.consent_view()
    }

    /// No agent starts before "Before you start" is accepted as it reads now.
    pub(crate) fn require_consent(&self) -> R<()> {
        match self.consent_word() {
            Ok(last) if crate::consent::accepts(last.as_ref(), &self.facts()) => Ok(()),
            Ok(_) => Err(no(409, crate::consent::REFUSAL)),
            Err(e) => Err(no(500, e)),
        }
    }

    fn facts(&self) -> crate::consent::Facts {
        crate::consent::Facts::of_agents(&self.agents(), &self.home)
    }

    /// The same check as `workroom record verify`: the chain against itself and against the anchor copy. The page
    /// asks often; while neither the record nor the database that holds its anchor copy has changed, the last answer
    /// is given again (`checked_ts` says when the check ran). Otherwise the check goes on from the last one that
    /// found the record intact, when every byte it read and every anchor up to there are still the same: only the
    /// entries added since are worked out (`whole` is false), and the answer is the one a check of everything gives.
    /// `fresh` checks every entry again, whatever. `check` is the record's check as `GET /api/health` lists it.
    pub fn verify(&self, fresh: bool) -> R<Value> {
        let file = crate::paths::record_file(&self.home);
        let db = crate::paths::db_file(&self.home);
        let _lock = ledger::record::read_lock(&file);
        let seen = (
            Seen::of(std::slice::from_ref(&file)),
            Seen::written(&[db.clone(), self.home.join("workroom.db-wal")]),
        );
        let mut cached = lock(&self.verified);
        if let Some((was, answer)) = cached.as_ref().filter(|_| !fresh) {
            if *was == seen {
                return Ok(answer.clone());
            }
        }
        let anchors = Store::open_read_only(&db)
            .and_then(|s| s.anchors())
            .map_err(|e| no(500, e))?;
        let since = if fresh {
            None
        } else {
            lock(&self.record_checked).clone()
        };
        let checked = ledger::report::verify_since(&file, Some(&anchors), since.as_ref())
            .map_err(|e| no(500, e))?;
        *lock(&self.record_checked) = checked.checked;
        let r = checked.report;
        let mut answer = json!({
            "whole": checked.whole,
            "ok": r.ok,
            "entries": r.entries,
            "anchored": r.anchored,
            "head": r.head,
            "problems": r.problems.iter().map(|p| json!({"line": p.line, "seq": p.seq, "problem": p.problem})).collect::<Vec<_>>(),
            "command": self.verify_command(),
            "checked_ts": now(),
        });
        // The same check, in the same words, as `GET /api/health` gives.
        answer["check"] = health::record_check(Ok(&answer)).json();
        *cached = Some((seen, answer.clone()));
        Ok(answer)
    }

    /// The command that checks this record, as a person can paste it: this program by its path, since `workroom` is
    /// usually not on PATH.
    pub fn verify_command(&self) -> String {
        format!(
            "{} record verify --home {}",
            agent::accounts::shell_word(&self.cfg.program_bin.to_string_lossy()),
            agent::accounts::shell_word(&self.home.to_string_lossy())
        )
    }
}
