//! The routes of `/api/`, each handed to the engine, the stream of events, and the files of the page by path.

use super::*;

fn id_of(text: &str) -> R<i64> {
    text.parse()
        .map_err(|_| no(400, format!("not an id: {text:?}")))
}

/// The body of a change to one setting, the machine's (`POST /api/settings`) or a project's
/// (`POST /api/projects/N/settings`): `{"key": K, "value": "..."}` sets it, `{"key": K, "unset": true}` takes it out
/// of the file (for a project: it then has what every project has).
pub(super) fn setting_change(body: &Value) -> R<(&str, Option<&str>)> {
    let key = body["key"].as_str().unwrap_or("");
    match (&body["value"], body["unset"].as_bool().unwrap_or(false)) {
        (Value::String(v), false) => Ok((key, Some(v.as_str()))),
        (Value::Null, true) => Ok((key, None)),
        _ => Err(no(
            400,
            "send {\"key\": K, \"value\": \"...\"} to set it, or {\"key\": K, \"unset\": true} to take it out of the file",
        )),
    }
}

/// What a request that was carried out answers. A change (a POST) answers `ok: true` beside what its handler gives,
/// whatever the handler: so every change of the API answers one way (docs/architecture.md, "The HTTP API's
/// answers"). An answer that says `ok` itself, as a check of a folder does, keeps it.
pub(super) fn carried_out(method: &str, mut answer: Value) -> Value {
    if method == "POST" {
        if let Some(fields) = answer.as_object_mut() {
            fields.entry("ok").or_insert(Value::Bool(true));
        }
    }
    answer
}

pub(super) fn route(engine: &Arc<Engine>, req: &Request) -> R<Value> {
    let body: Value = if req.method == "POST" && !req.body.is_empty() {
        serde_json::from_slice(&req.body)
            .map_err(|_| no(400, "the request body is not valid JSON"))?
    } else {
        json!({})
    };
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("GET", ["api", "state"]) => engine.state(),
        ("POST", ["api", "projects"]) => engine.add_project(&body),
        ("POST", ["api", "projects", "check"]) => engine.check_project(&body),
        ("POST", ["api", "projects", "scan"]) => engine.scan_projects(&body),
        ("POST", ["api", "projects", "clone"]) => engine.clone_project(&body),
        ("POST", ["api", "projects", "new-folder"]) => engine.new_folder(&body),
        ("POST", ["api", "folders"]) => engine.list_folders(&body),
        ("POST", ["api", "projects", id, "check-command"]) => {
            engine.set_check_command(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "after-finish"]) => {
            engine.set_after_finish(id_of(id)?, &body)
        }
        // Move the project's base forward to the remote branch it follows (a fast-forward only), and the task named.
        ("POST", ["api", "projects", id, "update-base"]) => engine.update_base(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "rules", rule, "remove"]) => {
            engine.remove_project_rule(id_of(id)?, id_of(rule)?)
        }
        ("POST", ["api", "tasks"]) => engine.create_task(&body),
        ("POST", ["api", "proposals", id, "accept"]) => engine.accept_proposal(id_of(id)?, &body),
        ("POST", ["api", "proposals", id, "dismiss"]) => engine.dismiss_proposal(id_of(id)?),
        ("POST", ["api", "chats"]) => engine.create_chat(&body),
        ("GET", ["api", "tasks", id, "carry"]) => engine.carry_chat(id_of(id)?),
        ("GET", ["api", "tasks", id]) => engine.task_view(id_of(id)?),
        ("GET", ["api", "tasks", id, "diff"]) => engine.diff(id_of(id)?),
        // One changed file as it was and as it is, for the Changes view's previews.
        ("GET", ["api", "tasks", id, "file"]) => engine.task_file(
            id_of(id)?,
            req.query.get("path").map_or("", |q| q.as_str()),
            req.query.get("side").map_or("", |q| q.as_str()),
        ),
        // A past task's summary, for the reply box of another task (`engine::referred`).
        ("GET", ["api", "tasks", id, "summary"]) => engine.task_summary_view(id_of(id)?),
        ("POST", ["api", "tasks", id, "start"]) => engine.start_task(id_of(id)?),
        ("POST", ["api", "tasks", id, "prompt"]) => engine.prompt_or_queue(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "config"]) => engine.set_config(id_of(id)?, &body),
        ("GET", ["api", "tasks", id, "files"]) => {
            engine.task_files(id_of(id)?, req.query.get("q").map_or("", |q| q.as_str()))
        }
        ("POST", ["api", "tasks", id, "queued", q, "now"]) => {
            engine.queued_now(id_of(id)?, id_of(q)?)
        }
        ("POST", ["api", "tasks", id, "queued", q, "move"]) => {
            engine.queued_move(id_of(id)?, id_of(q)?, &body)
        }
        ("POST", ["api", "tasks", id, "queued", q, "edit"]) => {
            engine.queued_edit(id_of(id)?, id_of(q)?, &body)
        }
        ("POST", ["api", "tasks", id, "queued", q, "drop"]) => {
            engine.queued_drop(id_of(id)?, id_of(q)?)
        }
        ("POST", ["api", "tasks", id, "stop"]) => engine.stop(id_of(id)?),
        // Messages between agents (`engine::messages`): an item's, and the person's two acts on a held one.
        ("GET", ["api", "tasks", id, "messages"]) => engine.task_messages(id_of(id)?),
        ("POST", ["api", "messages", id, "release"]) => engine.release_message(id_of(id)?),
        ("POST", ["api", "messages", id, "drop"]) => engine.drop_message(id_of(id)?),
        // The bell's notices (`engine::notices`): read, cleared, nothing else.
        ("GET", ["api", "notices"]) => engine.notices_view(),
        ("GET", ["api", "news"]) => engine.news_view(),
        ("POST", ["api", "notices", what]) => engine.notices_mark(&body, what),
        // Team chats (`engine::rooms`): the person and two to six named agents in one conversation.
        ("GET", ["api", "rooms"]) => engine.rooms_view(),
        ("POST", ["api", "rooms"]) => engine.create_room(&body),
        ("GET", ["api", "rooms", id]) => engine.room_view(id_of(id)?),
        ("POST", ["api", "rooms", id, "say"]) => engine.room_say(id_of(id)?, &body),
        ("POST", ["api", "rooms", id, "stop"]) => engine.room_stop(id_of(id)?),
        ("POST", ["api", "tasks", id, "merge"]) => engine.merge(id_of(id)?, body["head"].as_str()),
        ("POST", ["api", "tasks", id, "update"]) => engine.update(id_of(id)?),
        // Run the project's command for after Finish again, on the merge of the task's last Finish.
        ("POST", ["api", "tasks", id, "after-finish"]) => engine.after_finish_again(id_of(id)?),
        // Push branch and Open draft PR (`engine::publish`): what would run, then what the person read and pressed.
        ("GET", ["api", "tasks", id, "publish"]) => engine.publish_view(id_of(id)?),
        ("POST", ["api", "tasks", id, "publish"]) => engine.publish(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "discard"]) => engine.discard(id_of(id)?),
        ("POST", ["api", "tasks", id, "check"]) => engine.run_check(id_of(id)?),
        ("POST", ["api", "permissions", id, "answer"]) => engine.answer(id_of(id)?, &body),
        ("GET", ["api", "record"]) => {
            let task = req.query.get("task").and_then(|t| t.parse().ok());
            let limit = req
                .query
                .get("limit")
                .and_then(|t| t.parse().ok())
                .unwrap_or(500);
            engine.record_entries(task, limit)
        }
        ("GET", ["api", "record", "actions"]) => Ok(crate::record_actions::json()),
        ("GET", ["api", "record", "verify"]) => {
            engine.verify(req.query.get("fresh").is_some_and(|v| v == "1"))
        }
        ("GET", ["api", "consent"]) => engine.consent_view(),
        ("POST", ["api", "consent"]) => engine.accept_consent(body["hash"].as_str().unwrap_or("")),
        ("GET", ["api", "settings"]) => engine.settings_view(),
        ("POST", ["api", "restart"]) => restart(engine),
        ("GET", ["api", "doctor"]) => engine.doctor_view(),
        ("GET", ["api", "agent-programs"]) => {
            engine.agents_view(req.query.get("fresh").is_some_and(|v| v == "1"))
        }
        // Named agents live in an organization, under its path; a project's are those of the organization it is in.
        ("GET", ["api", "projects", id, "agents"]) => engine.named_agents_of_project(id_of(id)?),
        ("GET", ["api", "orgs"]) => engine.orgs_view(),
        ("POST", ["api", "orgs"]) => engine.add_org(&body),
        ("POST", ["api", "orgs", org]) => engine.change_org(org, &body),
        ("POST", ["api", "orgs", org, "remove"]) => engine.remove_org(org),
        ("GET", ["api", "orgs", org, "agents"]) => engine.named_agents(org),
        ("POST", ["api", "orgs", org, "agents"]) => engine.add_named_agent(org, &body),
        ("POST", ["api", "orgs", org, "agents", id]) => engine.change_named_agent(org, id, &body),
        ("POST", ["api", "orgs", org, "agents", id, "remove"]) => {
            engine.remove_named_agent(org, id)
        }
        // Goals: files of an organization that group work across its projects (`crate::goals`), and a task's goal.
        ("GET", ["api", "goals"]) => engine.all_goals(),
        ("GET", ["api", "orgs", org, "goals"]) => engine.goals_view(org),
        ("POST", ["api", "orgs", org, "goals"]) => engine.add_goal(org, &body),
        ("POST", ["api", "orgs", org, "goals", id]) => engine.change_goal(org, id, &body),
        ("POST", ["api", "orgs", org, "goals", id, "remove"]) => engine.remove_goal(org, id),
        ("POST", ["api", "tasks", id, "goal"]) => engine.set_task_goal(id_of(id)?, &body),
        // Links between tasks in any projects (`engine::links`): blocks, relates, uses.
        ("GET", ["api", "tasks", id, "links"]) => engine.task_links(id_of(id)?),
        ("POST", ["api", "tasks", id, "links"]) => engine.add_link(id_of(id)?, &body, "person"),
        ("POST", ["api", "links", id, "remove"]) => engine.remove_link(id_of(id)?, "person"),
        // Requests between goals (`engine::requests`): work a task asks of another goal, and its answer.
        ("GET", ["api", "requests"]) => engine.requests_view(),
        ("GET", ["api", "tasks", id, "requests"]) => engine.task_requests(id_of(id)?),
        ("POST", ["api", "tasks", id, "requests"]) => {
            engine.make_request(id_of(id)?, &body, "person")
        }
        // Workflows: files of an organization, a person's move of a task, and a project's board. The workflow a
        // project's new tasks get is a key of its settings.
        ("GET", ["api", "orgs", org, "workflows"]) => engine.workflows_view(org),
        // Examples to start a workflow from: the workflow with the named agents and prompt files it names.
        ("GET", ["api", "workflow-examples"]) => engine.workflow_examples(),
        ("POST", ["api", "orgs", org, "workflow-examples", example]) => {
            engine.add_workflow_example(org, example, &body)
        }
        ("POST", ["api", "orgs", org, "workflows"]) => engine.add_workflow(org, &body),
        ("GET", ["api", "orgs", org, "workflows", id]) => engine.workflow_view(org, id),
        ("POST", ["api", "orgs", org, "workflows", id]) => engine.change_workflow(org, id, &body),
        ("POST", ["api", "orgs", org, "workflows", id, "layout"]) => {
            engine.set_workflow_layout(org, id, &body)
        }
        ("POST", ["api", "orgs", org, "workflows", id, "remove"]) => {
            engine.remove_workflow(org, id)
        }
        // Prompt files: what a workflow's steps tell their agents. A path has slashes, so it goes in the query or
        // the body, not in the address's parts.
        ("GET", ["api", "orgs", org, "prompts"]) => match req.query.get("path") {
            Some(path) => engine.prompt_view(org, path),
            None => engine.prompts_view(org),
        },
        ("POST", ["api", "orgs", org, "prompts"]) => engine.write_prompt(org, &body),
        ("POST", ["api", "orgs", org, "prompts", "remove"]) => engine.remove_prompt(org, &body),
        ("POST", ["api", "tasks", id, "move"]) => engine.move_task(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "outcome"]) => engine.pick_outcome(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "release"]) => engine.release_task(id_of(id)?),
        ("GET", ["api", "schedules"]) => engine.schedules_view(),
        ("POST", ["api", "schedules", org, workflow, id, "fire"]) => {
            engine.fire_schedule(org, workflow, id)
        }
        ("GET", ["api", "hooks"]) => engine.hooks_view(),
        ("POST", ["api", "hooks"]) => engine.add_hook(&body),
        ("POST", ["api", "hooks", id]) => engine.change_hook(id, &body),
        ("POST", ["api", "hooks", id, "remove"]) => engine.remove_hook(id),
        ("POST", ["api", "hooks", id, "secret"]) => engine.new_hook_key(id),
        ("GET", ["api", "board"]) => {
            let project = req
                .query
                .get("project")
                .ok_or_else(|| no(400, "say which project: /api/board?project=N"))?;
            engine.board(
                id_of(project)?,
                req.query.get("workflow").map(String::as_str),
            )
        }
        ("GET", ["api", "accounts"]) => {
            engine.accounts_view(req.query.get("fresh").is_some_and(|v| v == "1"))
        }
        ("POST", ["api", "accounts"]) => engine.add_account(&body),
        ("POST", ["api", "accounts", id]) => engine.change_account(id, &body),
        ("POST", ["api", "accounts", id, "remove"]) => engine.remove_account(id),
        ("POST", ["api", "accounts", id, "offer"]) => engine.offer_account(id, &body),
        // A program's own sign-in, update or install, run in a terminal of Workroom's own and shown on the page.
        ("POST", ["api", "accounts", id, "run"]) => engine.start_program_run(id, &body),
        ("GET", ["api", "program-runs"]) => engine.program_runs_view(),
        ("GET", ["api", "program-runs", id]) => engine.program_run_view(id_of(id)? as u64),
        ("POST", ["api", "program-runs", id, "input"]) => {
            engine.program_run_input(id_of(id)? as u64, &body)
        }
        ("POST", ["api", "program-runs", id, "stop"]) => engine.program_run_stop(id_of(id)? as u64),
        // Budgets: limits of the person's own in the settings file, and what the meter holds.
        ("GET", ["api", "budgets"]) => engine.budgets_view(),
        ("POST", ["api", "budgets"]) => engine.add_budget(&body),
        ("POST", ["api", "budgets", id]) => engine.change_budget(id, &body),
        ("POST", ["api", "budgets", id, "remove"]) => engine.remove_budget(id),
        ("POST", ["api", "budgets", id, "allow"]) => engine.allow_budget(id, &body),
        ("GET", ["api", "usage"]) => engine.usage_view(
            req.query.get("by").map(String::as_str),
            req.query.get("since").map(String::as_str),
            req.query.get("tz").map(String::as_str),
        ),
        // Tools: the MCP servers of this machine, which a named agent's file names by their ids.
        ("GET", ["api", "mcp"]) => engine.mcp_view(),
        ("POST", ["api", "mcp"]) => engine.add_mcp(&body),
        ("POST", ["api", "mcp", id]) => engine.change_mcp(id, &body),
        ("POST", ["api", "mcp", id, "remove"]) => engine.remove_mcp(id),
        // A key account's key: kept outside every sandbox, and in no answer.
        ("POST", ["api", "accounts", id, "key"]) => engine.set_account_key(id, &body),
        ("POST", ["api", "accounts", id, "key", "remove"]) => engine.remove_account_key(id),
        ("POST", ["api", "settings"]) => {
            let (key, value) = setting_change(&body)?;
            engine.change_setting(key, value)
        }
        ("GET", ["api", "projects", id, "settings"]) => engine.project_settings_view(id_of(id)?),
        // A project's settings, and the keys of its table that are not settings: `org`, `workflow`, `intake`.
        ("POST", ["api", "projects", id, "settings"]) => {
            let (key, value) = setting_change(&body)?;
            engine.change_project_setting(id_of(id)?, key, value)
        }
        _ => Err(no(
            404,
            format!("no such endpoint: {} {}", req.method, req.path),
        )),
    }
}

/// The live stream: every event after `after`, then each new one as it happens, as server-sent events.
pub(super) fn events(engine: &Arc<Engine>, req: &Request, stream: &mut Conn) {
    // Subscribe first, then read what is stored: an event that lands in between arrives twice and is dropped
    // by its number; none is missed.
    let live = engine.subscribe();
    let after: i64 = req
        .headers
        .get("last-event-id")
        .or(req.query.get("after"))
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: {PAGE_RULES}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut last = after;
    let put = |stream: &mut Conn, id: i64, text: &str| -> bool {
        stream
            .write_all(format!("id: {id}\ndata: {text}\n\n").as_bytes())
            .and_then(|_| stream.flush())
            .is_ok()
    };
    // What is stored comes in batches; every one of them is sent, not the first alone.
    loop {
        let batch = engine.events_after(last);
        let n = batch.len();
        for e in batch {
            let id = e["id"].as_i64().unwrap_or(0);
            if !put(stream, id, &e.to_string()) {
                return;
            }
            last = last.max(id);
        }
        if n < crate::engine::EVENT_BATCH {
            break;
        }
    }
    loop {
        match live.recv_timeout(Duration::from_secs(15)) {
            Ok(text) => {
                let id = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["id"].as_i64())
                    .unwrap_or(0);
                if id != 0 && id <= last {
                    continue;
                }
                if !put(stream, id, &text) {
                    return;
                }
                last = last.max(id);
            }
            Err(RecvTimeoutError::Timeout) => {
                if stream
                    .write_all(b": keep-alive\n\n")
                    .and_then(|_| stream.flush())
                    .is_err()
                {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub(super) fn asset(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML)),
        "/ui.js" => Some(("text/javascript; charset=utf-8", UI_JS)),
        "/ui.css" => Some(("text/css; charset=utf-8", UI_CSS)),
        "/ui-licences.txt" => Some(("text/plain; charset=utf-8", UI_LICENCES)),
        "/signin.js" => Some(("text/javascript; charset=utf-8", SIGNIN_JS)),
        "/signin.css" => Some(("text/css; charset=utf-8", SIGNIN_CSS)),
        "/design/theme.css" => Some(("text/css; charset=utf-8", DESIGN_THEME)),
        _ => None,
    }
}
