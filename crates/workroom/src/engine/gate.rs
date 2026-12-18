//! The one way an agent's request to use a tool is decided, whichever protocol asks it: Claude Code's control request
//! (`can_use_tool`) and an ACP agent's `session/request_permission` are each read into an [`Asked`] by their own
//! reader, and from there everything is the same code: the checks, in one order, and what is written down.
//!
//! The checks, in order, each before the next ([`decide`]):
//! 1. a request that names the agent's sign-in is refused, whatever the rules say;
//! 2. the task's agent is read from the settings as they are now; when that fails nothing is allowed;
//! 3. in plan mode a request to change a file is refused, until the person approved the plan in this turn;
//! 4. in a turn that may only read the work, a change or a command that does more than read is refused;
//! 5. the rules (the stricter of the turn's and the settings' now) and the person's grants decide, and what they do
//!    not decide is asked of the person.
//!
//! What is written down: a decided request is answered at once, with an `answer` event and a `permission.rule` entry
//! in the record (by `workroom`); a request for the person is stored in `permissions`, kept as pending for its answer,
//! shown with an `ask` event, written as `permission.ask` (by the agent), and noticed. Both protocols go through
//! [`Engine::gate_permission`], so neither can be decided or recorded differently.
//!
//! One difference is the protocols' own and is kept apart: a task in accept-edits mode lets Claude Code's own
//! `acceptEdits` mode decide its edits in the program (which still asks for a file outside its folder), while an ACP
//! agent has no such mode and asks for every edit, so for it the gate allows an edit the rules would ask about
//! ([`Asked::edits_accepted_here`]). An edit the rules refuse is refused for both.

use super::*;

/// A request to use a tool, as the gate decides it.
pub(super) struct Asked {
    /// The tool, by Workroom's name for it (an ACP agent's kind of call is named by `rules::acp_tool`).
    pub tool: String,
    /// What the rules read: the command, the path.
    pub input: Value,
    /// Everything the request names, looked through for the sign-in: the input, and for an ACP agent its whole tool
    /// call (its title and the places it names).
    pub names: Value,
    /// What it asks, in a line, for the record and the notice.
    pub what: String,
    /// The tool call it is for, as the conversation shows it: the page puts the answer on that step.
    pub call: Value,
    /// What the agent says it is for, shown with the question.
    pub description: Value,
    /// It is the agent's question to the person (`rules::QUESTION_TOOL`), not a tool to allow.
    pub question: bool,
    /// The protocol's own id of the request, stored with it.
    pub request_id: String,
    /// How much of the input the person is shown, and the record keeps.
    pub shown_max: usize,
    /// The task's accept-edits mode allows here an edit the rules would ask about (an ACP agent's; see the top).
    pub edits_accepted_here: bool,
    /// What the person's answer needs to reach the agent.
    pub pending: Pending,
}

/// What the gate decided before the person: allowed or refused with why, or asked of the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Gate {
    Allow(String),
    Deny(String),
    Ask,
}

/// What a request is decided by, besides itself: the rules and grants as they are now (none when the task's agent
/// could not be read, with why), the turn's mode, whether its plan was approved, and whether it may only read.
pub(super) struct Standing<'a> {
    pub rules: Result<agent::rules::Rules, String>,
    pub grants: &'a [rules::Grant],
    pub mode: &'a str,
    pub plan_approved: bool,
    pub read_only: bool,
}

/// The checks of the top, in their order, on what they need and nothing else: the same for both protocols.
pub(super) fn decide(asked: &Asked, now: &Standing) -> Gate {
    if names_sign_in(&asked.names) {
        return Gate::Deny(
            "This request names the agent's sign-in file. Tools do not read, copy or change it."
                .into(),
        );
    }
    let rules = match &now.rules {
        Ok(rules) => rules,
        Err(why) => {
            return Gate::Deny(format!(
                "The task's agent and tools could not be read from the settings as they are now ({why}), so \
                 nothing is allowed."
            ))
        }
    };
    let edits = rules::Kind::of(&asked.tool) == rules::Kind::Edits;
    if now.mode == "plan" && !now.plan_approved && edits {
        return Gate::Deny(
            "The task is in plan mode: no file is changed until the person switches the mode. Propose the change \
             instead."
                .into(),
        );
    }
    let command = rules::command_of(&asked.tool, &asked.input);
    if now.read_only {
        if let Some(why) = rules::read_only_refuses(&asked.tool, command.as_deref()) {
            return Gate::Deny(why.into());
        }
    }
    match rules::decide(&asked.tool, command.as_deref(), now.grants, rules) {
        Decision::Allow(why) => Gate::Allow(why.into()),
        Decision::Deny(why) => Gate::Deny(why.into()),
        Decision::Ask if edits && asked.edits_accepted_here && now.mode == "accept-edits" => {
            Gate::Allow("the task accepts edits without asking".into())
        }
        Decision::Ask => Gate::Ask,
    }
}

impl Engine {
    /// Decide an agent's request to use a tool, and write down what was decided ([`decide`], and the top of this
    /// file). `answer(allowed, why)` sends the protocol's own answer to the agent at once.
    pub(super) fn gate_permission(
        &self,
        live: &Arc<Live>,
        ctx: &GateTurn,
        asked: Asked,
        answer: &dyn Fn(bool, &str),
    ) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let tool = asked.tool.clone();
        let auto = |allowed: bool, why: &str| {
            answer(allowed, why);
            let decision = if allowed { "allow" } else { "deny" };
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"tool": tool, "decision": decision, "by": "rule", "message": why,
                    "input": clip_value(&asked.input, 600), "call": asked.call}),
            );
            self.note(
                task_id,
                "workroom",
                "permission.rule",
                json!({"session": sid, "tool": tool, "decision": decision, "why": why, "what": asked.what}),
            );
        };
        // The sign-in is looked for before anything is read: a request that names it is refused whatever else holds.
        // With its tools as the settings have them now: a tool taken out since the turn started is not decided as
        // one of the task's (by the rule on other tools) for the rest of the turn; every request is refused instead.
        let grants = self.grants(task_id);
        let standing = Standing {
            rules: if names_sign_in(&asked.names) {
                Ok(ctx.rules.clone())
            } else {
                self.task_agent(task_id)
                    .map(|agent| agent.rules.stricter(ctx.rules))
                    .map_err(|e| e.text)
            },
            grants: &grants,
            mode: ctx.mode,
            plan_approved: live.plan_approved.load(Ordering::SeqCst),
            read_only: ctx.read_only,
        };
        match decide(&asked, &standing) {
            Gate::Allow(why) => auto(true, &why),
            Gate::Deny(why) => auto(false, &why),
            Gate::Ask => {
                if self.ask_person(live, ctx, &asked).is_none() {
                    auto(
                        false,
                        "Workroom could not store the request, so it was refused.",
                    );
                }
            }
        }
    }

    /// A request for the person: stored in `permissions`, kept as pending for its answer, shown with an `ask` event,
    /// written as `permission.ask` (by the agent), and noticed. Its id, or none when it could not be stored.
    pub(super) fn ask_person(
        &self,
        live: &Arc<Live>,
        ctx: &GateTurn,
        asked: &Asked,
    ) -> Option<i64> {
        let (task_id, sid, tool) = (ctx.task_id, ctx.sid, asked.tool.clone());
        let shown = clip_value(&asked.input, asked.shown_max);
        let stored = shown.to_string();
        let perm_id = self
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, asked_ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
                    params![sid, task_id, ctx.turn_id, asked.request_id, tool, stored, now()],
                )
            })
            .ok()?;
        if let Some(h) = lock(&live.turn).as_mut() {
            h.pending.insert(perm_id, asked.pending.clone());
        }
        self.emit(
            task_id,
            sid,
            "ask",
            json!({"permission_id": perm_id, "tool": tool, "input": shown, "description": asked.description,
                "question": asked.question, "call": asked.call}),
        );
        self.note(
            task_id,
            &self.agent_actor(task_id),
            "permission.ask",
            json!({"session": sid, "permission": perm_id, "tool": tool, "what": asked.what}),
        );
        self.notice_ask(task_id, perm_id, &tool, &asked.what);
        Some(perm_id)
    }
}

/// The turn a request is decided in: its session, task and turn, the rules it started with, its mode, and whether it
/// may only read the work.
pub(super) struct GateTurn<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub turn_id: i64,
    pub rules: &'a agent::rules::Rules,
    pub mode: &'a str,
    pub read_only: bool,
}

impl TurnCtx {
    pub(super) fn gate(&self) -> GateTurn<'_> {
        GateTurn {
            sid: self.sid,
            task_id: self.task_id,
            turn_id: self.turn_id,
            rules: &self.rules,
            mode: &self.mode,
            read_only: self.read_only,
        }
    }
}

/// Claude Code's control request `can_use_tool`, as the gate reads it.
pub(super) fn asked_of_claude(request_id: &str, req: &Value) -> Asked {
    let tool = req["tool_name"].as_str().unwrap_or("?").to_string();
    let input = req["input"].clone();
    Asked {
        what: summarize(&tool, &input),
        names: input.clone(),
        call: req["tool_use_id"].clone(),
        description: req["description"].clone(),
        question: tool == rules::QUESTION_TOOL,
        request_id: request_id.to_string(),
        // A plan is read whole before it is approved; other input shows its start.
        shown_max: if tool == rules::PLAN_TOOL {
            turn::PLAN_SHOWN
        } else {
            6000
        },
        edits_accepted_here: false,
        pending: Pending::Claude {
            request_id: request_id.to_string(),
            input: input.clone(),
        },
        tool,
        input,
    }
}

/// An ACP agent's `session/request_permission` (its JSON-RPC id and params), as the gate reads it.
pub(super) fn asked_of_acp(id: &Value, params: &Value) -> Asked {
    let call = &params["toolCall"];
    let title = call["title"].as_str().unwrap_or("").to_string();
    let input = if call["rawInput"].is_null() {
        json!({"title": title, "locations": call["locations"]})
    } else {
        call["rawInput"].clone()
    };
    Asked {
        tool: rules::acp_tool(call["kind"].as_str()),
        input,
        names: call.clone(),
        what: clip(&title, 300),
        call: call["toolCallId"].clone(),
        description: json!(title),
        question: false,
        request_id: id.to_string(),
        shown_max: 6000,
        edits_accepted_here: true,
        pending: Pending::Acp {
            id: id.clone(),
            options: params["options"].as_array().cloned().unwrap_or_default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing<'a>(
        mode: &'a str,
        read_only: bool,
        rules: Result<agent::rules::Rules, String>,
    ) -> Standing<'a> {
        Standing {
            rules,
            grants: &[],
            mode,
            plan_approved: false,
            read_only,
        }
    }

    /// The same request asked by Claude Code and by an ACP agent: a command, an edit, a read.
    fn both(
        claude_tool: &str,
        claude_input: Value,
        acp_kind: &str,
        acp_input: Value,
    ) -> (Asked, Asked) {
        let claude = asked_of_claude(
            "r-1",
            &json!({"subtype": "can_use_tool", "tool_name": claude_tool,
            "input": claude_input, "tool_use_id": "tu-1"}),
        );
        let acp = asked_of_acp(
            &json!(7),
            &json!({"sessionId": "s", "toolCall": {"toolCallId": "c-1", "kind": acp_kind,
            "title": "a step", "rawInput": acp_input}, "options": []}),
        );
        (claude, acp)
    }

    /// Every check before the rules refuses, or lets the rules decide, a request in the same words whichever protocol
    /// asked it: the sign-in, settings that cannot be read, plan mode, a turn that may only read, and the rules.
    #[test]
    fn both_protocols_are_decided_the_same_way() {
        let rules = agent::rules::Rules::default();
        let command = both(
            "Bash",
            json!({"command": "make test"}),
            "execute",
            json!({"command": "make test"}),
        );
        let sign_in = both(
            "Bash",
            json!({"command": "cat /run/workroom-login/credentials.json"}),
            "execute",
            json!({"command": "cat /run/workroom-login/credentials.json"}),
        );
        let edit = both(
            "Write",
            json!({"file_path": "a.txt", "content": "x"}),
            "edit",
            json!({"path": "a.txt"}),
        );
        let read = both(
            "Read",
            json!({"file_path": "a.txt"}),
            "read",
            json!({"path": "a.txt"}),
        );
        let cases: Vec<(&str, &(Asked, Asked), Standing)> = vec![
            (
                "the sign-in",
                &sign_in,
                standing("ask", false, Ok(rules.clone())),
            ),
            (
                "unreadable settings",
                &command,
                standing("ask", false, Err("a broken file".into())),
            ),
            (
                "plan mode",
                &edit,
                standing("plan", false, Ok(rules.clone())),
            ),
            (
                "a turn that only reads",
                &edit,
                standing("ask", true, Ok(rules.clone())),
            ),
            (
                "a turn that only reads, a command",
                &command,
                standing("ask", true, Ok(rules.clone())),
            ),
            (
                "the rules, a command",
                &command,
                standing("ask", false, Ok(rules.clone())),
            ),
            (
                "the rules, an edit",
                &edit,
                standing("ask", false, Ok(rules.clone())),
            ),
            (
                "the rules, a read",
                &read,
                standing("ask", false, Ok(rules.clone())),
            ),
        ];
        for (what, (claude, acp), now) in &cases {
            assert_eq!(
                rules::Kind::of(&claude.tool),
                rules::Kind::of(&acp.tool),
                "{what}: one kind of tool by both names"
            );
            assert_eq!(decide(claude, now), decide(acp, now), "{what}");
        }
        // And what each refused is refused, with the same words.
        let said = |g: Gate| match g {
            Gate::Deny(why) => why,
            other => panic!("{other:?}"),
        };
        assert!(said(decide(&sign_in.1, &cases[0].2)).contains("sign-in"));
        assert!(said(decide(&command.1, &cases[1].2)).contains("a broken file"));
        assert!(said(decide(&edit.1, &cases[2].2)).contains("plan mode"));
        assert!(matches!(decide(&edit.0, &cases[3].2), Gate::Deny(_)));
    }

    /// The sign-in is looked for in everything an ACP request names, its title and places too, not only its input.
    #[test]
    fn an_acp_request_that_names_the_sign_in_anywhere_is_refused() {
        let asked = asked_of_acp(
            &json!(1),
            &json!({"toolCall": {"kind": "read", "title": "Read workroom-login/credentials.json",
            "locations": [{"path": "/run/workroom-login/credentials.json"}]}}),
        );
        assert!(matches!(
            decide(
                &asked,
                &standing("ask", false, Ok(agent::rules::Rules::default()))
            ),
            Gate::Deny(_)
        ));
    }

    /// Accept-edits: an ACP agent's edit the rules would ask about is allowed here, as Claude Code's own mode allows
    /// it in the program; a Claude Code request that still reaches the gate is asked, never allowed by the gate. An
    /// edit the rules refuse is refused for both.
    #[test]
    fn accept_edits_allows_an_acp_edit_and_leaves_claude_codes_to_the_program() {
        let (claude, acp) = both(
            "Write",
            json!({"file_path": "/elsewhere/a.txt"}),
            "edit",
            json!({"path": "a.txt"}),
        );
        let rules = agent::rules::Rules::default();
        let now = standing("accept-edits", false, Ok(rules.clone()));
        assert_eq!(
            decide(&acp, &now),
            Gate::Allow("the task accepts edits without asking".into())
        );
        assert_eq!(decide(&claude, &now), Gate::Ask);
        let denying = agent::rules::Rules {
            edits: agent::rules::Answer::Deny,
            ..rules
        };
        let now = standing("accept-edits", false, Ok(denying));
        assert!(matches!(decide(&acp, &now), Gate::Deny(_)));
        assert!(matches!(decide(&claude, &now), Gate::Deny(_)));
    }
}
