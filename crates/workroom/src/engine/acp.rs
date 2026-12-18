//! A turn with an agent program that speaks the Agent Client Protocol, version 1 (`agent::kinds`).
//!
//! The program is started in its ACP mode behind the session's fence, as Claude Code is, and spoken to in JSON-RPC 2.0,
//! one message per line. Each turn is one run of the program: `initialize`, then `session/load` of the session's
//! conversation (or `session/new`), then one `session/prompt`. What the agent sends back is turned into the same events
//! a Claude Code turn makes (`say`, `think`, `tool`, `tool_result`, `ask`, `result`), so the page and the record read
//! both alike.
//!
//! Workroom offers the agent neither its file system nor a terminal: the agent works with its own tools, inside the
//! sandbox, on the work copy. Each tool call it asks about comes to the same rules as Claude Code's, by the kind of
//! tool the agent names (`rules::acp_tool`). A call the agent makes without asking is not seen before it runs; it is
//! shown as it is reported.

use super::*;

/// The protocol version Workroom speaks.
pub(super) const PROTOCOL_VERSION: i64 = 1;
/// The ids of Workroom's own requests in a turn. Each is sent once.
const INIT: i64 = 1;
const LOAD: i64 = 2;
const NEW: i64 = 3;
const PROMPT: i64 = 4;
/// The first id of the requests that set the task's model, thinking level and mode, one after another, before the prompt.
const CHOICE: i64 = 10;
/// A JSON-RPC error: the method is not offered.
const NO_SUCH_METHOD: i64 = -32601;

/// Where an ACP turn stands, kept between the lines the agent sends.
#[derive(Default)]
pub(super) struct AcpTurn {
    /// The agent's id of the conversation, once it is known.
    session: String,
    /// The working folder as the agent sees it inside the fence.
    cwd: String,
    /// While an earlier conversation is loaded, the agent sends it again. That is not new, so it is not shown.
    replaying: bool,
    /// Text of the agent's message and of its thinking, gathered from their parts until something else comes.
    message: String,
    thought: String,
    /// The tool calls already shown, so that an update is not shown as a second call.
    tools: HashSet<String>,
    /// Workroom's note and the project's instructions, sent ahead of the first prompt of a new conversation.
    preamble: String,
    /// The agent takes images in a prompt.
    images: bool,
    /// Requests that set the task's choices, still to be sent before the prompt, and how many were sent.
    choices: Vec<(String, Value)>,
    sent_choices: i64,
    /// The task's tools as `mcpServers` of `session/new` and `session/load`: those the agent said it takes.
    mcp: Vec<Value>,
    /// The agent's mode when the turn's choices were made, before any was sent. With the modes Workroom itself
    /// chooses (plan and `default`), the modes the agent may be in during the turn.
    mode_start: Option<String>,
}

/// May the agent be in `mode` during a turn? Plan and `default`, the modes Workroom chooses, and the mode it was in
/// when the turn began (an agent whose usual mode has another name, which Workroom could not change).
fn mode_is_chosen(mode: &str, at_start: Option<&str>) -> bool {
    mode == "plan" || mode == "default" || at_start == Some(mode)
}

/// The answer to an ACP permission request: the option of the agent's that allows (or refuses) once, else the one that
/// allows (or refuses) always. When the agent offered no fitting option the request is cancelled, which allows nothing.
pub(super) fn answer(id: &Value, options: &[Value], allow: bool) -> Value {
    let kinds: [&str; 2] = if allow {
        ["allow_once", "allow_always"]
    } else {
        ["reject_once", "reject_always"]
    };
    let chosen = kinds
        .iter()
        .find_map(|k| options.iter().find(|o| o["kind"] == *k))
        .and_then(|o| o["optionId"].as_str());
    let outcome = match chosen {
        Some(option) => json!({"outcome": "selected", "optionId": option}),
        None => json!({"outcome": "cancelled"}),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}})
}

fn request(id: i64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// The text of an ACP content block, or of a tool call's content list: text parts as they are, a diff as its path.
fn text_of(content: &Value) -> String {
    match content {
        Value::Array(parts) => parts
            .iter()
            .map(text_of)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(o) => match o.get("type").and_then(Value::as_str) {
            Some("text") => o.get("text").and_then(Value::as_str).unwrap_or("").into(),
            Some("content") => o.get("content").map(text_of).unwrap_or_default(),
            Some("diff") => format!(
                "changed {}",
                o.get("path").and_then(Value::as_str).unwrap_or("a file")
            ),
            Some("terminal") => "a command's output".into(),
            Some("resource_link") => o
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        },
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

impl Engine {
    /// The program, then the words that start its ACP mode.
    pub(super) fn acp_argv(
        &self,
        live: &Live,
        agent: &AgentEntry,
        ctx: &TurnCtx,
        end: &mut TurnEnd,
    ) -> Vec<OsString> {
        let mut argv: Vec<OsString> = vec![agent.fenced_program().into()];
        argv.extend(agent.args.iter().map(OsString::from));
        end.acp.cwd = lock(&live.fence).work_copy().to_string_lossy().into_owned();
        // The same note and project instructions Claude Code is given as its system prompt; ACP has no such place,
        // so they go ahead of the first prompt of a conversation.
        let note = format!(
            "{AUTHOR_NOTE_ACP}{}{}",
            if ctx.read_only { READER_NOTE } else { "" },
            self.chat_note(ctx.task_id)
        );
        let mut preamble = format!("[Workroom] {note}");
        if let Some(text) = self.org_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.named_agent_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.project_notes(ctx).filter(|t| !t.trim().is_empty()) {
            preamble.push_str(
                "\n\nThe project's own instructions (its CLAUDE.md), which you follow:\n\n",
            );
            preamble.push_str(text.trim());
        }
        end.acp.preamble = preamble;
        argv
    }

    /// The first message: `initialize`, with no file system and no terminal offered.
    pub(super) fn acp_first(&self) -> Value {
        let mut caps =
            json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false});
        // GitHub's Copilot treats a client as automation unless it says that a person is there. One is: every turn
        // is started by a person, who answers what the rules leave to them.
        caps["_meta"] = json!({"github.com/copilot": {"interactive": true}});
        request(
            INIT,
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "clientCapabilities": caps,
                "clientInfo": {"name": "workroom", "title": "Agent Workroom", "version": env!("CARGO_PKG_VERSION")},
            }),
        )
    }

    pub(super) fn on_acp_line(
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
        let method = v["method"].as_str();
        let has_id = v.get("id").is_some_and(|id| !id.is_null());
        match (method, has_id) {
            (Some("session/request_permission"), true) => self.on_acp_permission(live, ctx, &v),
            (Some(_), true) => {
                // Workroom offered no file system and no terminal, and has nothing else to give.
                let refuse = json!({"jsonrpc": "2.0", "id": v["id"], "error": {"code": NO_SUCH_METHOD,
                    "message": "Workroom does not offer this"}});
                let _ = self.send(live, ctx, &refuse);
            }
            (Some("session/update"), false) => {
                if !end.acp.replaying {
                    self.on_acp_update(live, ctx, &v["params"]["update"], end);
                }
            }
            (Some(_), false) => {}
            (None, _) => self.on_acp_response(live, ctx, &v, end),
        }
    }

    /// An answer to one of Workroom's requests moves the turn on.
    fn on_acp_response(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) {
        let error = v.get("error").filter(|e| !e.is_null());
        let said = |e: &Value| {
            let text = e["message"].as_str().unwrap_or("an error").to_string();
            match e["data"].as_str() {
                Some(more) if !more.is_empty() => format!("{text} ({})", clip(more, 600)),
                _ => text,
            }
        };
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let fail = |end: &mut TurnEnd, why: String| {
            end.error = Some(why);
            self.close_after_result(live);
        };
        match v["id"].as_i64() {
            Some(INIT) => {
                if let Some(e) = error {
                    return fail(end, format!("the agent refused to start: {}", said(e)));
                }
                let r = &v["result"];
                let version = r["protocolVersion"].as_i64().unwrap_or(0);
                if version != PROTOCOL_VERSION {
                    return fail(end, format!("the agent speaks version {version} of the Agent Client Protocol, and Workroom speaks version {PROTOCOL_VERSION}"));
                }
                end.init_seen = true;
                let info = &r["agentInfo"];
                end.acp.tools.clear();
                let name = info["title"]
                    .as_str()
                    .or(info["name"].as_str())
                    .unwrap_or("the agent");
                let version = info["version"].as_str().unwrap_or("");
                self.note(task_id, "workroom", "agent.acp", json!({"session": sid, "agent": clip(name, 200), "version": clip(version, 100), "protocol": PROTOCOL_VERSION}));
                end.acp.images = r["agentCapabilities"]["promptCapabilities"]["image"]
                    .as_bool()
                    .unwrap_or(false);
                // What the agent offers is kept with the task, and for the tasks of the same agent that have not run
                // (their menus, and the New task form): its answer here and those below, each a part of it.
                let said = json!({"protocol": "acp", "images": end.acp.images});
                self.refresh_offer(task_id, &said);
                self.report(task_id, said);
                let can_load = r["agentCapabilities"]["loadSession"]
                    .as_bool()
                    .unwrap_or(false);
                // The task's tools (MCP servers). Every ACP agent takes a program; a remote server is given only to
                // an agent that says it takes them, and is said to be left out otherwise.
                let takes_http = r["agentCapabilities"]["mcpCapabilities"]["http"]
                    .as_bool()
                    .unwrap_or(false);
                // Workroom's own message tools are a remote server too: an agent that takes none is not given them.
                let messages = self.messaging_for(task_id);
                // As the turn's start resolved them. When that cannot be done again now (a tool taken out of the
                // settings since), the turn ends here: a conversation is not opened with fewer tools, or none.
                let entry = match self.task_agent(task_id) {
                    Ok(entry) => entry,
                    Err(e) => {
                        return fail(
                            end,
                            format!(
                                "the task's tools could not be given to the agent: {}",
                                e.text
                            ),
                        )
                    }
                };
                let (servers, left_out) = agent::mcp::acp_servers(&entry.mcp, takes_http, messages);
                // The remote tools' places were held back from the sandbox's proxy until now: opened for an agent
                // that takes them, and never for one that does not, which is not given the tools.
                // Only the places the sandbox was made for: the settings read again now may point a tool elsewhere
                // (a changed url), and the new place was in no sandbox that was checked and shown.
                let held = live.held.clone();
                if entry.held_places() != held {
                    return fail(
                        end,
                        "the task's remote tools changed in the settings since its sandbox was made, so they are not \
                         given to the agent in it; the next turn makes the sandbox anew"
                            .into(),
                    );
                }
                if takes_http && !held.is_empty() {
                    let Some(proxy) = live.egress.as_ref() else {
                        return fail(
                            end,
                            "the sandbox has no way to the network for the task's remote tools"
                                .into(),
                        );
                    };
                    proxy.allow_also(&held);
                    let places: Vec<String> =
                        held.iter().map(|(h, p)| format!("{h}:{p}")).collect();
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": format!(
                        "{name} takes remote tools, so {} {} opened for them in this sandbox.",
                        places.join(", "), if places.len() == 1 { "is" } else { "are" })}),
                    );
                    self.note(task_id, "workroom", "session.network_opened", json!({"session": sid, "places": places,
                        "why": "the task's remote tools, which the agent program said it takes (mcpCapabilities.http)"}));
                }
                if messages && !takes_http {
                    self.emit(task_id, sid, "note", json!({"text": format!(
                        "{name} does not take remote tools (MCP servers over HTTP), so it is not given Workroom's message tools in this task."
                    )}));
                }
                if !left_out.is_empty() {
                    self.emit(task_id, sid, "note", json!({"text": format!(
                        "{name} does not take remote tools (MCP servers over HTTP), so {} {} not offered to it in this task.",
                        left_out.join(", "), if left_out.len() == 1 { "is" } else { "are" }), "error": true}));
                    self.note(task_id, "workroom", "agent.tools_not_offered", json!({"session": sid, "tools": left_out,
                        "why": "the agent program did not say it takes MCP servers over HTTP (mcpCapabilities.http)"}));
                }
                end.acp.mcp = servers;
                let next = if !ctx.resume.is_empty() && can_load {
                    end.acp.replaying = true;
                    request(
                        LOAD,
                        "session/load",
                        json!({"sessionId": ctx.resume, "cwd": end.acp.cwd, "mcpServers": end.acp.mcp}),
                    )
                } else {
                    if !ctx.resume.is_empty() {
                        self.emit(task_id, sid, "note", json!({"text": "This agent cannot resume an earlier conversation, so this prompt starts a new one in the same worktree."}));
                    }
                    request(
                        NEW,
                        "session/new",
                        json!({"cwd": end.acp.cwd, "mcpServers": end.acp.mcp}),
                    )
                };
                self.emit(task_id, sid, "note", json!({"text": format!("Agent started: {name} {version}, over the Agent Client Protocol.")}));
                if let Err(e) = self.send(live, ctx, &next) {
                    fail(end, e);
                }
            }
            Some(LOAD) => {
                end.acp.replaying = false;
                if let Some(e) = error {
                    self.emit(task_id, sid, "note", json!({"text": format!("The agent could not find its earlier conversation ({}). This prompt starts a new one in the same worktree.", clip(&said(e), 300))}));
                    let next = request(
                        NEW,
                        "session/new",
                        json!({"cwd": end.acp.cwd, "mcpServers": end.acp.mcp}),
                    );
                    if let Err(e) = self.send(live, ctx, &next) {
                        fail(end, e);
                    }
                    return;
                }
                end.acp.session = ctx.resume.clone();
                end.acp.preamble.clear();
                self.acp_offered(ctx, &v["result"], end);
                self.acp_open(live, ctx, end);
            }
            Some(NEW) => {
                if let Some(e) = error {
                    let why = said(e);
                    let sign_in = e["code"].as_i64() == Some(-32000) || why.contains("uthentic");
                    return fail(
                        end,
                        if sign_in {
                            format!("the agent is not signed in: {why}. If you have not signed in, do it once with the program itself in a terminal; if you have, the program could not renew its sign-in from the sandbox, and its own log says why. Then send a follow-up")
                        } else {
                            format!("the agent did not open a conversation: {why}")
                        },
                    );
                }
                let id = v["result"]["sessionId"].as_str().unwrap_or("").to_string();
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE sessions SET agent_session = ?1 WHERE id = ?2",
                        params![id, sid],
                    )
                });
                end.acp.session = id;
                self.acp_offered(ctx, &v["result"], end);
                self.acp_open(live, ctx, end);
            }
            Some(PROMPT) => {
                self.flush_acp(ctx, end);
                let result = match error {
                    Some(e) => json!({"subtype": "error", "is_error": true, "result": said(e)}),
                    None => {
                        let stop = v["result"]["stopReason"].as_str().unwrap_or("end_turn");
                        let kind = self.agent_of_task(task_id).map(|a| a.kind).ok();
                        if kind
                            .is_some_and(|k| k.reply_is_error(&end.said, !end.acp.tools.is_empty()))
                        {
                            // The program's request to its model service failed, and it sent the error as its reply.
                            let name = kind.map_or("The agent", |k| k.name());
                            end.error = Some(format!(
                                "{name} sent an error as its reply; nothing was done"
                            ));
                            self.note(
                                task_id,
                                "workroom",
                                "agent.reply_error",
                                json!({"session": sid, "text": clip(end.said.trim(), 600)}),
                            );
                            json!({"subtype": "error", "is_error": true, "result": end.said.trim()})
                        } else if stop == "end_turn" && end.said.trim().is_empty() {
                            // An agent that ends its turn without a word (Antigravity CLI 1.5.30 did, after a refused
                            // command) leaves the person nothing to go on: the turn is not shown as finished.
                            let name = kind.map_or("The agent", |k| k.name());
                            let tools = end.acp.tools.len();
                            end.error = Some(format!(
                                "{name} ended its turn without a reply{}; look at its tool calls above, or send a follow-up",
                                if tools == 0 { String::new() } else { format!(" after {tools} tool call{}", if tools == 1 { "" } else { "s" }) }
                            ));
                            self.note(
                                task_id,
                                "workroom",
                                "agent.no_reply",
                                json!({"session": sid, "tools": tools}),
                            );
                            json!({"subtype": "error", "is_error": true, "result": "no reply"})
                        } else {
                            json!({"subtype": stop, "is_error": stop == "refusal", "result": end.said})
                        }
                    }
                };
                // The conversation's cost so far in US dollars, where the agent said one, is kept as Claude
                // Code's total is: the turn's own share is what was added since the turn before.
                let mut result = result;
                let total = end
                    .acp_cost
                    .as_ref()
                    .filter(|(_, unit)| unit.eq_ignore_ascii_case("USD"))
                    .map(|(amount, _)| *amount);
                if let Some(total) = total {
                    result["total_cost_usd"] = json!(total);
                }
                self.emit(
                    task_id,
                    sid,
                    "result",
                    json!({"subtype": result["subtype"], "is_error": result["is_error"],
                        "text": clip(result["result"].as_str().unwrap_or(""), 20000),
                        "cost_usd": total.map(|t| super::turn::turn_cost(t, ctx.cost_before)),
                        "num_turns": null, "duration_ms": null}),
                );
                end.result = Some(result);
                self.close_after_result(live);
            }
            Some(n) if n >= CHOICE => {
                if let Some(e) = error {
                    let (method, params) = end
                        .acp
                        .choices
                        .get((n - CHOICE) as usize)
                        .cloned()
                        .unwrap_or_default();
                    self.emit(task_id, sid, "note", json!({"text": format!(
                        "The agent did not take the task's choice ({method} {params}): {}. It goes on with its own.",
                        clip(&said(e), 300))}));
                } else if v["result"]["configOptions"].is_array() {
                    let offer = composer::acp_offer(&v["result"]);
                    self.refresh_offer(task_id, &offer);
                    self.report(task_id, offer);
                }
                self.acp_next(live, ctx, end);
            }
            _ => {}
        }
    }

    /// What the agent offers, as its conversation opened: kept for the menus, and compared with the task's choices.
    fn acp_offered(&self, ctx: &TurnCtx, result: &Value, end: &mut TurnEnd) {
        let offer = composer::acp_offer(result);
        let model = if offer["models"].is_array() {
            ctx.model.as_str()
        } else {
            ""
        };
        if !ctx.model.is_empty() && model.is_empty() {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!(
                "The task names the model {}, but this agent offers no choice of model: it uses the one in its own settings.",
                ctx.model)}));
        } else if !model.is_empty()
            && !offer["models"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|m| m["value"] == model)
        {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!(
                "The task names the model {model}, which this agent does not offer; it uses {}.",
                offer["model_now"].as_str().unwrap_or("its own"))}),
            );
        }
        end.acp.mode_start = offer["mode_now"].as_str().map(str::to_string);
        end.acp.choices = composer::acp_choices(&offer, &ctx.model, &ctx.effort, &ctx.mode);
        end.acp.sent_choices = 0;
        self.refresh_offer(ctx.task_id, &offer);
        self.report(ctx.task_id, offer);
    }

    /// The next of the task's choices, or the prompt when they are all set.
    fn acp_next(&self, live: &Arc<Live>, ctx: &TurnCtx, end: &mut TurnEnd) {
        let i = end.acp.sent_choices as usize;
        if let Some((method, params)) = end.acp.choices.get(i).cloned() {
            let mut params = params;
            params["sessionId"] = json!(end.acp.session);
            end.acp.sent_choices += 1;
            if let Err(e) = self.send(live, ctx, &request(CHOICE + i as i64, &method, params)) {
                end.error = Some(e);
                self.close_after_result(live);
            }
            return;
        }
        self.acp_prompt(live, ctx, end);
    }

    /// The conversation is open: the program has its sign-in by now. It is taken out of the sandbox before the
    /// prompt, so no tool call, which can only follow the prompt, finds it. If it cannot be, the prompt is not sent.
    fn acp_open(&self, live: &Arc<Live>, ctx: &TurnCtx, end: &mut TurnEnd) {
        if let Err(why) = self.sign_in_out(live) {
            end.error = Some(format!("{why}; the prompt was not sent"));
            self.close_after_result(live);
            return;
        }
        if live.sign_in.is_some() {
            self.note(
                ctx.task_id,
                "workroom",
                "agent.sign_in_out",
                json!({"session": ctx.sid, "turn": ctx.turn_id}),
            );
        }
        self.acp_next(live, ctx, end);
    }

    fn acp_prompt(&self, live: &Arc<Live>, ctx: &TurnCtx, end: &mut TurnEnd) {
        let mut text = std::mem::take(&mut end.acp.preamble);
        if !text.is_empty() {
            text.push_str("\n\n[The person's request]\n\n");
        }
        text.push_str(&ctx.extra.text_after(&ctx.prompt));
        let mut blocks = vec![json!({"type": "text", "text": text})];
        // A file the person pointed at with @: the agent is given where it is in its working folder.
        for path in &ctx.extra.mentions {
            blocks.push(json!({"type": "resource_link", "name": path,
                "uri": format!("file://{}/{}", end.acp.cwd.trim_end_matches('/'), path)}));
        }
        if !ctx.extra.images.is_empty() {
            if end.acp.images {
                blocks.extend(ctx.extra.images.iter().map(
                    |(kind, data, _)| json!({"type": "image", "mimeType": kind, "data": data}),
                ));
            } else {
                self.emit(ctx.task_id, ctx.sid, "note", json!({"text": "This agent does not take images, so the attached images were not sent; the words were."}));
            }
        }
        let prompt = request(
            PROMPT,
            "session/prompt",
            json!({"sessionId": end.acp.session, "prompt": blocks}),
        );
        if let Err(e) = self.send(live, ctx, &prompt) {
            end.error = Some(e);
            self.close_after_result(live);
        }
    }

    /// What the agent says or thinks comes in parts; it is shown whole, when something else comes.
    fn flush_acp(&self, ctx: &TurnCtx, end: &mut TurnEnd) {
        let thought = std::mem::take(&mut end.acp.thought);
        if !thought.trim().is_empty() {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "think",
                json!({"text": clip(&thought, 4000)}),
            );
        }
        let message = std::mem::take(&mut end.acp.message);
        if !message.trim().is_empty() {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "say",
                json!({"text": clip(&message, 20000)}),
            );
            end.said = message;
        }
    }

    fn on_acp_update(&self, live: &Arc<Live>, ctx: &TurnCtx, u: &Value, end: &mut TurnEnd) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => {
                if !end.acp.thought.is_empty() {
                    let thought = std::mem::take(&mut end.acp.thought);
                    self.emit(task_id, sid, "think", json!({"text": clip(&thought, 4000)}));
                }
                end.acp.message.push_str(&text_of(&u["content"]));
            }
            "agent_thought_chunk" => end.acp.thought.push_str(&text_of(&u["content"])),
            "available_commands_update" => {
                let said = json!({"commands": composer::commands_of(&u["availableCommands"], |c| c["input"]["hint"].clone())});
                self.refresh_offer(task_id, &said);
                self.report(task_id, said);
            }
            "current_mode_update" => {
                self.report(task_id, json!({"mode_now": u["currentModeId"]}));
                // The agent changed its own mode, to one Workroom did not choose: one that may act without asking,
                // when Workroom's rules no longer see what it does. The turn ends at once, not at its next step.
                let mode = u["currentModeId"].as_str().unwrap_or("");
                if !mode_is_chosen(mode, end.acp.mode_start.as_deref()) && end.error.is_none() {
                    let why = format!("the agent changed its own mode to {}, which Workroom does not choose: only plan and its default are, so that the person's rules see what it does", clip(mode, 80));
                    self.note(
                        task_id,
                        "workroom",
                        "agent.mode_refused",
                        json!({"session": sid, "mode": clip(mode, 80)}),
                    );
                    end.error = Some(why);
                    super::turn::end_at_once(live);
                }
            }
            "config_option_update" => {
                let offer = composer::acp_offer(u);
                self.refresh_offer(task_id, &offer);
                self.report(task_id, offer);
            }
            // How full the conversation is: tokens in it and the most it holds.
            "usage_update" => {
                if let (Some(used), Some(size)) = (u["used"].as_i64(), u["size"].as_i64()) {
                    self.report(task_id, json!({"context": {"used": used, "size": size}}));
                }
                // An agent may say what its conversation has cost so far (`cost`, optional): an amount and its
                // unit. The last one of the turn is kept; only one in US dollars is a cost Workroom meters.
                if let Some(amount) = u["cost"]["amount"]
                    .as_f64()
                    .filter(|a| a.is_finite() && *a >= 0.0)
                {
                    let unit = u["cost"]["currency"].as_str().unwrap_or("").to_string();
                    end.acp_cost = Some((amount, unit));
                }
            }
            "tool_call" => {
                self.flush_acp(ctx, end);
                let id = u["toolCallId"].as_str().unwrap_or("").to_string();
                if end.acp.tools.insert(id.clone()) {
                    let input = if u["rawInput"].is_null() {
                        json!({"title": u["title"], "locations": u["locations"]})
                    } else {
                        u["rawInput"].clone()
                    };
                    self.emit(
                        task_id,
                        sid,
                        "tool",
                        json!({"id": id, "name": u["title"].as_str().unwrap_or("a tool"),
                            "kind": rules::acp_tool(u["kind"].as_str()), "input": clip_value(&input, 3000)}),
                    );
                }
                if matches!(u["status"].as_str(), Some("completed" | "failed")) {
                    self.acp_tool_done(ctx, u);
                }
            }
            "tool_call_update" => {
                if matches!(u["status"].as_str(), Some("completed" | "failed")) {
                    self.flush_acp(ctx, end);
                    self.acp_tool_done(ctx, u);
                }
            }
            "plan" => {
                let lines: Vec<String> = u["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| {
                        format!(
                            "[{}] {}",
                            e["status"].as_str().unwrap_or("pending"),
                            clip(e["content"].as_str().unwrap_or(""), 300)
                        )
                    })
                    .take(40)
                    .collect();
                if !lines.is_empty() {
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": "The agent's plan:", "lines": lines}),
                    );
                }
            }
            _ => {}
        }
    }

    fn acp_tool_done(&self, ctx: &TurnCtx, u: &Value) {
        let mut text = text_of(&u["content"]);
        if text.is_empty() && !u["rawOutput"].is_null() {
            text = match &u["rawOutput"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
        }
        self.emit(
            ctx.task_id,
            ctx.sid,
            "tool_result",
            json!({"id": u["toolCallId"], "text": clip(&text, 3000), "is_error": u["status"] == "failed"}),
        );
    }

    /// The agent asks before a tool call. A rule or the role answers at once; otherwise a person is asked in the page.
    fn on_acp_permission(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value) {
        let id = v["id"].clone();
        let p = &v["params"];
        let call = &p["toolCall"];
        let options: Vec<Value> = p["options"].as_array().cloned().unwrap_or_default();
        let tool = rules::acp_tool(call["kind"].as_str());
        let title = call["title"].as_str().unwrap_or("").to_string();
        let input = if call["rawInput"].is_null() {
            json!({"title": title, "locations": call["locations"]})
        } else {
            call["rawInput"].clone()
        };
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let auto = |allowed: bool, why: &str| {
            let _ = self.send(live, ctx, &answer(&id, &options, allowed));
            let decision = if allowed { "allow" } else { "deny" };
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"tool": tool, "decision": decision, "by": "rule", "message": why, "input": clip_value(&input, 600),
                    "call": call["toolCallId"]}),
            );
            self.note(
                task_id,
                "workroom",
                "permission.rule",
                json!({"session": sid, "tool": tool, "decision": decision, "why": why, "what": clip(&title, 300)}),
            );
        };
        if names_sign_in(call) {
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
        if let Some(why) = turn::plan_refuses(ctx, live, &tool) {
            return auto(false, why);
        }
        let edits = rules::Kind::of(&tool) == rules::Kind::Edits;
        let command = rules::command_of(&tool, &input);
        if let Some(why) = turn::reading_refuses(ctx, &tool, command.as_deref()) {
            return auto(false, why);
        }
        let decision = match rules::decide(
            &tool,
            command.as_deref(),
            &self.grants(task_id),
            &agent.rules.stricter(&ctx.rules),
        ) {
            // A task started to accept edits does so here as Claude Code's `acceptEdits` mode does, unless the rules
            // refuse edits.
            Decision::Ask if edits && ctx.mode == "accept-edits" => {
                Decision::Allow("the task accepts edits without asking")
            }
            other => other,
        };
        match decision {
            Decision::Allow(why) => auto(true, why),
            Decision::Deny(why) => auto(false, why),
            Decision::Ask => {
                let shown = clip_value(&input, 6000);
                let stored = shown.to_string();
                let request_id = id.to_string();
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
                        Pending::Acp {
                            id: id.clone(),
                            options: options.clone(),
                        },
                    );
                }
                self.emit(
                    task_id,
                    sid,
                    "ask",
                    json!({"permission_id": perm_id, "tool": tool, "input": shown, "description": title,
                        "question": false, "call": call["toolCallId"]}),
                );
                self.note(
                    task_id,
                    &self.agent_actor(task_id),
                    "permission.ask",
                    json!({"session": sid, "permission": perm_id, "tool": tool, "what": clip(&title, 300)}),
                );
                self.notice_ask(task_id, perm_id, &tool, &clip(&title, 300));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<Value> {
        vec![
            json!({"optionId": "yes", "name": "Allow", "kind": "allow_once"}),
            json!({"optionId": "always", "name": "Always", "kind": "allow_always"}),
            json!({"optionId": "no", "name": "Reject", "kind": "reject_once"}),
        ]
    }

    #[test]
    fn an_answer_picks_the_agents_option_for_once() {
        let yes = answer(&json!(7), &options(), true);
        assert_eq!(yes["id"], 7);
        assert_eq!(yes["result"]["outcome"]["optionId"], "yes");
        let no = answer(&json!("r-1"), &options(), false);
        assert_eq!(no["id"], "r-1");
        assert_eq!(no["result"]["outcome"]["optionId"], "no");
        // Only an "always" option to allow: that one. No option to refuse: cancelled, which allows nothing.
        let only_always = vec![json!({"optionId": "a", "kind": "allow_always"})];
        assert_eq!(
            answer(&json!(1), &only_always, true)["result"]["outcome"]["optionId"],
            "a"
        );
        assert_eq!(
            answer(&json!(1), &only_always, false)["result"]["outcome"],
            json!({"outcome": "cancelled"})
        );
        assert_eq!(
            answer(&json!(1), &[], true)["result"]["outcome"]["outcome"],
            "cancelled"
        );
    }

    #[test]
    fn content_is_read_as_text() {
        assert_eq!(text_of(&json!({"type": "text", "text": "hi"})), "hi");
        let list = json!([
            {"type": "content", "content": {"type": "text", "text": "ran"}},
            {"type": "diff", "path": "/w/a.txt", "oldText": "x", "newText": "y"},
            {"type": "image", "data": "...."},
        ]);
        assert_eq!(text_of(&list), "ran\nchanged /w/a.txt");
    }
}
