//! What a turn's program says while it runs: each line of its stream, and the control requests it asks.

use super::*;

impl Engine {
    pub(in crate::engine) fn on_line(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        line: &str,
        end: &mut TurnEnd,
    ) {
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
            // The last word on the account's limit is what holds: a refusal that a later event lifts (the
            // account allowed again, or going on on paid overage) is no limit of the turn.
            "rate_limit_event" => end.limit = super::rest::limit_of(&v),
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
    pub(in crate::engine) fn close_after_result(&self, live: &Arc<Live>) {
        close_input(live);
    }

    /// The agent asks to use a tool. A rule or the role answers at once; otherwise a person is asked in the page.
    pub(in crate::engine) fn on_control(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value) {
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
        // With its tools as the settings have them now: a tool taken out since the turn started is not decided as
        // one of the task's (by the rule on other tools) for the rest of the turn; every request is refused instead.
        let agent = match self.task_agent(task_id) {
            Ok(agent) => agent,
            Err(e) => {
                return auto(
                    false,
                    &format!(
                        "The task's agent and tools could not be read from the settings as they are now ({}), so \
                         nothing is allowed.",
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
}
