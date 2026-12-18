//! An agent that has no question tool of its own asks the person through Workroom's server (`messages.rs`): the tool
//! `ask_user`. Claude Code has one (`AskUserQuestion`, a control request); an ACP agent asks only by ending its turn,
//! so it is given this tool, on the same server as the message tools, whenever it takes remote tools.
//!
//! The question is a request for the person like any other: it goes through the same steps as Claude Code's question
//! ([`Engine::ask_person`]: stored, shown with the same card, written as `permission.ask`, noticed), and the person's
//! answer is written as `permission.answer`. The call waits for that answer and gives it to the agent as its result.
//! It stops waiting when the turn ends, when the program gives up on the call, or after [`ASK_WAIT`] seconds; then the
//! card is taken away and the agent is told it had no answer. Nothing else is done with the answer: it is words for
//! the agent, like the person's message.

use super::gate::{Asked, GateTurn};
use super::*;

/// The longest the call waits for the person, in seconds: under the ten minutes an ACP agent's own MCP client
/// commonly waits for a request (a client that gives up sooner is seen, and the wait ends then).
pub const ASK_WAIT: u64 = 540;
/// The most options one question offers, and the longest question and option, in characters.
const MAX_OPTIONS: usize = 8;
const MAX_QUESTION: usize = 1000;
const MAX_OPTION: usize = 200;

/// The tool, as `tools/list` gives it.
pub(super) fn ask_tool() -> Value {
    json!({
        "name": "ask_user",
        "description": format!("Ask the person a question and wait for their answer, which comes back as this call's result. Use it when you need the person's choice or a fact only they know before you go on. Give the choices you see as options when there are any; the person may also answer in their own words. The call waits at most {} minutes: without an answer by then, end your turn with the question in your reply.", ASK_WAIT / 60),
        "inputSchema": {
            "type": "object",
            "properties": {
                "question": {"type": "string", "description": format!("the question, at most {MAX_QUESTION} characters")},
                "options": {"type": "array", "maxItems": MAX_OPTIONS, "items": {"type": "string"},
                    "description": format!("the answers to pick from, each at most {MAX_OPTION} characters (none for an open question)")},
                "multiple": {"type": "boolean", "description": "the person may pick more than one option"},
            },
            "required": ["question"],
            "additionalProperties": false,
        },
    })
}

/// The call's words as the question card takes them (the input of `AskUserQuestion`), or why they cannot be asked.
pub(super) fn question_of(args: &Value) -> Result<Value, String> {
    let question = args["question"].as_str().unwrap_or("").trim();
    if question.is_empty() {
        return Err("question: the question to ask the person".into());
    }
    if question.chars().count() > MAX_QUESTION {
        return Err(format!("question: at most {MAX_QUESTION} characters"));
    }
    let given = match &args["options"] {
        Value::Null => Vec::new(),
        Value::Array(list) => list.clone(),
        _ => return Err("options: a list of answers to pick from".into()),
    };
    if given.len() > MAX_OPTIONS {
        return Err(format!("options: at most {MAX_OPTIONS}"));
    }
    let mut options: Vec<String> = Vec::new();
    for one in &given {
        let label = one.as_str().map(str::trim).unwrap_or("");
        if label.is_empty() || label.chars().count() > MAX_OPTION {
            return Err(format!(
                "options: each is words of 1 to {MAX_OPTION} characters"
            ));
        }
        if options.iter().any(|o| o == label) {
            return Err(format!("options: \"{label}\" is given twice"));
        }
        options.push(label.to_string());
    }
    let multiple = match &args["multiple"] {
        Value::Null => false,
        Value::Bool(b) => *b,
        _ => return Err("multiple: true or false".into()),
    };
    Ok(json!({"questions": [{
        "question": question,
        "header": "",
        "options": options.iter().map(|o| json!({"label": o, "description": ""})).collect::<Vec<_>>(),
        "multiSelect": multiple,
    }]}))
}

/// What the agent is told of the person's answer, as the waiting call took it.
fn told(handed: &Value) -> String {
    if let Some(why) = handed["declined"].as_str() {
        return format!("The person did not answer: {why}");
    }
    let answers: Vec<String> = handed["answers"]
        .as_object()
        .map(|a| {
            a.values()
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    format!("The person answered: {}", answers.join(", "))
}

impl Engine {
    /// Is the agent at work on this task given `ask_user`? Any agent but Claude Code, which has a question tool of its
    /// own.
    pub(super) fn asks_here(&self, task_id: i64) -> bool {
        matches!(self.agent_of_task(task_id), Ok(agent) if agent.kind != AgentKind::Claude)
    }

    /// `ask_user`: the question goes to the person as Claude Code's does, and the call waits for the answer. What the
    /// agent is told, and whether the person answered (the answer was taken by this call).
    pub(super) fn ask_user(
        &self,
        sid: i64,
        task_id: i64,
        turn_id: i64,
        call: &proxy::Caller,
        args: &Value,
    ) -> R<(String, bool)> {
        if !self.asks_here(task_id) {
            return Err(no(404, "there is no tool \"ask_user\" here"));
        }
        let input = question_of(args).map_err(|e| no(400, e))?;
        let live = lock(&self.live)
            .get(&sid)
            .cloned()
            .ok_or_else(|| no(409, "no turn of yours is running"))?;
        let (to, answer) = std::sync::mpsc::sync_channel::<Value>(1);
        let asked = Asked {
            tool: rules::QUESTION_TOOL.to_string(),
            what: summarize(rules::QUESTION_TOOL, &input),
            names: input.clone(),
            call: Value::Null,
            description: Value::Null,
            question: true,
            request_id: String::new(),
            shown_max: 6000,
            edits_accepted_here: false,
            pending: Pending::Workroom { to },
            input,
        };
        // A question that names the agent's sign-in is refused as every request that does, before the person.
        if names_sign_in(&asked.names) {
            let why = "This request names the agent's sign-in file. Tools do not read, copy or change it.";
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"tool": asked.tool, "decision": "deny", "by": "rule", "message": why,
                    "input": clip_value(&asked.input, 600), "call": asked.call}),
            );
            self.note(
                task_id,
                "workroom",
                "permission.rule",
                json!({"session": sid, "tool": asked.tool, "decision": "deny", "why": why, "what": asked.what}),
            );
            return Err(no(403, why));
        }
        let task = self.row("tasks", task_id)?;
        let read_only = self
            .row("turns", turn_id)
            .is_ok_and(|t| t["read_only"].as_i64().unwrap_or(0) != 0);
        let rules = self
            .task_agent(task_id)
            .map(|a| a.rules)
            .unwrap_or_default();
        let turn = GateTurn {
            sid,
            task_id,
            turn_id,
            rules: &rules,
            mode: task["mode"].as_str().unwrap_or(""),
            read_only,
        };
        let perm_id = self
            .ask_person(&live, &turn, &asked)
            .ok_or_else(|| no(500, "Workroom could not store the question"))?;
        drop(asked);
        let started = std::time::Instant::now();
        let why = loop {
            match answer.recv_timeout(Duration::from_millis(250)) {
                Ok(handed) => return Ok((told(&handed), true)),
                // The turn ended, and with it what waits for the person. A program that let go of the call and
                // then ended its turn gave the call up; the turn's end can come before the next look below.
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    break if !live.stop_asked.load(Ordering::SeqCst) && !call.waits() {
                        "the call was given up".to_string()
                    } else {
                        "your turn has ended".to_string()
                    };
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if !call.waits() {
                break "the call was given up".to_string();
            }
            if started.elapsed() >= Duration::from_secs(ASK_WAIT) {
                break format!("no answer within {} minutes", ASK_WAIT / 60);
            }
        };
        // Taken away, unless the answer came in the meantime: then it is this call's after all.
        let still = lock(&live.turn)
            .as_mut()
            .and_then(|h| h.pending.remove(&perm_id))
            .is_some();
        if !still {
            if let Ok(handed) = answer.try_recv() {
                return Ok((told(&handed), true));
            }
        }
        // Cancelled here, or already by the turn's end, which takes away what its turn waited for without a word:
        // either way the person is told why, once, by this call.
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE id = ?2 AND state = 'pending'",
                params![now(), perm_id],
            )
        });
        let cancelled = self
            .row("permissions", perm_id)
            .is_ok_and(|p| p["state"] == "cancelled");
        if cancelled {
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"permission_id": perm_id, "tool": rules::QUESTION_TOOL, "decision": "deny", "by": "workroom",
                    "message": format!("The agent stopped waiting for your answer: {why}.")}),
            );
        }
        Ok((
            format!("The person did not answer: {why}. If you still need the answer, end your turn with the question in your reply."),
            false,
        ))
    }

    /// The person's answer to `ask_user` was handed to the program, or not (it had given up on the call as the answer
    /// came): then the person is told it did not reach the agent.
    pub(super) fn answer_sent(&self, task_id: i64, written: bool) {
        if !written {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": "Your answer to the agent's question did not reach it: it had stopped waiting. Tell it in a message.",
                    "warn": true}),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_read_into_the_shape_of_the_question_card() {
        let q = question_of(
            &json!({"question": " Which base? ", "options": ["main", "next"], "multiple": true}),
        )
        .unwrap();
        assert_eq!(q["questions"][0]["question"], "Which base?");
        assert_eq!(q["questions"][0]["multiSelect"], true);
        assert_eq!(q["questions"][0]["options"][1]["label"], "next");
        // An open question has no options.
        let open = question_of(&json!({"question": "What name?"})).unwrap();
        assert_eq!(open["questions"][0]["options"], json!([]));
        assert_eq!(summarize(rules::QUESTION_TOOL, &open), "What name?");
        for bad in [
            json!({}),
            json!({"question": "  "}),
            json!({"question": "x".repeat(MAX_QUESTION + 1)}),
            json!({"question": "Which?", "options": "main"}),
            json!({"question": "Which?", "options": ["a", "a"]}),
            json!({"question": "Which?", "options": [""]}),
            json!({"question": "Which?", "options": (0..=MAX_OPTIONS).map(|i| i.to_string()).collect::<Vec<_>>()}),
            json!({"question": "Which?", "multiple": "yes"}),
        ] {
            assert!(question_of(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_agent_is_told_the_answer_or_why_there_is_none() {
        assert_eq!(
            told(&json!({"answers": {"Which base?": "main"}})),
            "The person answered: main"
        );
        assert_eq!(
            told(&json!({"declined": "The person did not answer the question."})),
            "The person did not answer: The person did not answer the question."
        );
        let tool = ask_tool();
        assert_eq!(tool["name"], "ask_user");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
}
