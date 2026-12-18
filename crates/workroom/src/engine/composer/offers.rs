//! What agents say they offer (models, thinking levels, modes, commands, context usage) and the person's choices for
//! the next turn.

use super::*;

/// The list of choices an ACP config option gives, its groups made flat.
fn option_values(option: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for o in option["options"].as_array().into_iter().flatten() {
        if let Some(inner) = o["options"].as_array() {
            for i in inner {
                out.push(json!({"value": i["value"], "name": i["name"], "description": i["description"]}));
            }
        } else {
            out.push(
                json!({"value": o["value"], "name": o["name"], "description": o["description"]}),
            );
        }
    }
    out
}

/// What an ACP agent's config options, modes and models say it offers, in the report's words.
pub(in crate::engine) fn acp_offer(result: &Value) -> Value {
    let mut r = json!({});
    let options = result["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let by = |category: &str| {
        options
            .iter()
            .find(|o| o["category"] == category && o["type"] == "select")
    };
    if let Some(o) = by("model") {
        r["models"] = json!(option_values(o));
        r["model_now"] = o["currentValue"].clone();
        r["model_option"] = o["id"].clone();
    } else if let Some(m) = result["models"].as_object() {
        // The older, unstable way: a list of models and `session/set_model`.
        r["models"] = json!(m
            .get("availableModels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|x| json!({"value": x["modelId"], "name": x["name"], "description": x["description"]}))
            .collect::<Vec<_>>());
        r["model_now"] = m.get("currentModelId").cloned().unwrap_or(Value::Null);
        r["model_option"] = Value::Null;
    }
    if let Some(o) = by("thought_level") {
        r["efforts"] = json!(option_values(o));
        r["effort_now"] = o["currentValue"].clone();
        r["effort_option"] = o["id"].clone();
    }
    if let Some(o) = by("mode") {
        r["modes"] = json!(option_values(o));
        r["mode_now"] = o["currentValue"].clone();
        r["mode_option"] = o["id"].clone();
    } else if let Some(m) = result["modes"].as_object() {
        r["modes"] = json!(m
            .get("availableModes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|x| json!({"value": x["id"], "name": x["name"], "description": x["description"]}))
            .collect::<Vec<_>>());
        r["mode_now"] = m.get("currentModeId").cloned().unwrap_or(Value::Null);
        r["mode_option"] = Value::Null;
    }
    r
}

/// How many tokens the conversation holds after an answer of Claude Code's: all it read (new, from the cache and
/// written to the cache) and what it wrote. None when the answer says nothing of it.
pub(in crate::engine) fn context_used(usage: &Value) -> Option<i64> {
    let input = usage["input_tokens"].as_i64()?;
    Some(
        input
            + usage["cache_creation_input_tokens"].as_i64().unwrap_or(0)
            + usage["cache_read_input_tokens"].as_i64().unwrap_or(0)
            + usage["output_tokens"].as_i64().unwrap_or(0),
    )
}

/// The most the model's conversation holds, from a result's `modelUsage`: the model's own entry, or else the
/// largest window of those it used.
pub(in crate::engine) fn context_size(model_usage: &Value, model: &str) -> Value {
    let own = model_usage[model]["contextWindow"].as_i64();
    let largest = model_usage
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|u| u["contextWindow"].as_i64())
        .max();
    own.or(largest).map_or(Value::Null, |n| json!(n))
}

/// How full Claude Code says the conversation is, from its answer to `get_context_usage`: what it holds of the
/// window it is measured against, which is the point where the program compacts it when it does so by itself.
pub(in crate::engine) fn claude_context(r: &Value) -> Option<Value> {
    let used = r["totalTokens"].as_i64()?;
    let size = r["rawMaxTokens"].as_i64().filter(|n| *n > 0)?;
    let compacts = r["isAutoCompactEnabled"].as_bool().unwrap_or(false);
    Some(json!({"used": used, "size": size, "compacts": compacts,
        "compacts_at": if compacts { r["autoCompactThreshold"].clone() } else { Value::Null }}))
}

/// What Claude Code's answer to the `initialize` control request offers: its models with their effort levels, and
/// its commands. Its account is not kept. A model it lists twice is offered once, as it first listed it.
pub(in crate::engine) fn claude_offer(r: &Value) -> Value {
    let mut models: Vec<Value> = Vec::new();
    for m in r["models"].as_array().into_iter().flatten().take(100) {
        if models.iter().any(|had| had["value"] == m["value"]) {
            continue;
        }
        models.push(
            json!({"value": m["value"], "name": m["displayName"], "description": m["description"],
            "efforts": m["supportedEffortLevels"]}),
        );
    }
    json!({"protocol": "claude", "models": models, "images": true,
        "commands": commands_of(&r["commands"], |c| c["argumentHint"].clone())})
}

/// What model servers said of whether their model reads pictures ([`usage::server_vision`]), by address and model,
/// with when it was asked. An answer is kept for [`VISION_KEPT`] (a model can be loaded again with its vision part),
/// no answer for a minute: a server that was down when Workroom started is asked again at the next picture.
static VISION: Mutex<BTreeMap<String, (std::time::Instant, Option<bool>)>> =
    Mutex::new(BTreeMap::new());
const VISION_KEPT: Duration = Duration::from_secs(600);
const NO_VISION_ANSWER_KEPT: Duration = Duration::from_secs(60);
fn vision_fresh(at: std::time::Instant, seen: Option<bool>) -> bool {
    at.elapsed()
        < if seen.is_some() {
            VISION_KEPT
        } else {
            NO_VISION_ANSWER_KEPT
        }
}
fn vision_key(server: &agent::server::ModelServer) -> String {
    format!("{} {}", server.base_url(), server.model)
}

/// What the server said last of its model and pictures, when it was asked within [`VISION_KEPT`]; nothing is asked.
pub(in crate::engine) fn known_vision(server: &agent::server::ModelServer) -> Option<bool> {
    lock(&VISION)
        .get(&vision_key(server))
        .filter(|(at, _)| at.elapsed() < VISION_KEPT)
        .and_then(|(_, seen)| *seen)
}

/// Whether the server's model reads pictures, asked of it unless it was asked within [`VISION_KEPT`]. The question
/// takes at most a few seconds, outside every lock.
pub(in crate::engine) fn server_vision(server: &agent::server::ModelServer) -> Option<bool> {
    if let Some((at, seen)) = lock(&VISION).get(&vision_key(server)) {
        if vision_fresh(*at, *seen) {
            return *seen;
        }
    }
    let seen = usage::server_vision(server);
    lock(&VISION).insert(vision_key(server), (std::time::Instant::now(), seen));
    seen
}

/// The one model an agent asks for whatever a menu names: a model server's, or that of a key account that names one.
/// The program is given it under every name it has for a model (`agent::server::ModelServer::env`), so a choice of
/// another changes nothing. None for an account that leaves the choice to its program.
pub(crate) fn fixed_model(agent: &AgentEntry) -> Option<String> {
    agent
        .server
        .as_ref()
        .map(|s| s.model.clone())
        .filter(|m| !m.is_empty())
}

/// What an agent offers, with its models as they are for an account that fixes its model: that model alone, as the
/// default, said with where it runs and who pays, and with no price. The program's own list would offer choices that
/// change nothing (Claude Code lists its own models and their prices, and the server's model again under each of its
/// words). An offer that says nothing of models is left as it is.
pub(in crate::engine) fn pin_models(offer: &mut Value, agent: &AgentEntry) {
    // A model server that said its model reads no pictures: the page attaches a picture as a file for it.
    if let Some(server) = agent.server.as_ref() {
        if offer.get("images").is_some() && known_vision(server) == Some(false) {
            offer["images"] = json!(false);
        }
    }
    let (Some(server), Some(model)) = (agent.server.as_ref(), fixed_model(agent)) else {
        return;
    };
    if offer.get("models").is_none() {
        return;
    }
    let description = if server.key.is_some() {
        format!(
            "The one model of this account, at {}: billed to its key's account",
            server.base_url()
        )
    } else {
        format!(
            "The one model of your own server at {}: free, nothing is billed",
            server.base_url()
        )
    };
    offer["models"] = json!([{"value": "default", "name": model, "description": description}]);
}

/// The commands an agent lists, in the report's words.
pub(in crate::engine) fn commands_of(list: &Value, hint: impl Fn(&Value) -> Value) -> Value {
    json!(list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["name"].as_str().is_some_and(|n| !n.is_empty()))
        .take(400)
        .map(
            |c| json!({"name": clip(c["name"].as_str().unwrap_or(""), 120),
            "description": clip(c["description"].as_str().unwrap_or(""), 300), "hint": hint(c)})
        )
        .collect::<Vec<_>>())
}

/// The ACP requests that make the agent's conversation use the task's choices, each once, before the prompt. Only a
/// model or thinking level the agent itself offered is asked for, and of its modes only plan and `default`: another
/// mode could let the agent act without asking, which is how Workroom's rules see what it does.
pub(in crate::engine) fn acp_choices(
    offer: &Value,
    model: &str,
    effort: &str,
    mode: &str,
) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let offers = |list: &str, value: &str| {
        offer[list]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| x["value"] == value)
    };
    let config = |id: &Value, value: &str| {
        (
            "session/set_config_option".to_string(),
            json!({"configId": id, "value": value}),
        )
    };
    if !model.is_empty() && offer["model_now"] != model && offers("models", model) {
        out.push(if offer["model_option"].is_string() {
            config(&offer["model_option"], model)
        } else {
            ("session/set_model".to_string(), json!({"modelId": model}))
        });
    }
    if !effort.is_empty() && offer["effort_now"] != effort && offers("efforts", effort) {
        out.push(config(&offer["effort_option"], effort));
    }
    // Any other mode the conversation is in (one the agent chose for itself, or the person approved during an
    // earlier turn) is left for the task's own, so no turn starts in a mode that acts without asking.
    let want = if mode == "plan" { "plan" } else { "default" };
    if offer["mode_now"].as_str().is_some_and(|now| now != want) && offers("modes", want) {
        out.push(if offer["mode_option"].is_string() {
            config(&offer["mode_option"], want)
        } else {
            ("session/set_mode".to_string(), json!({"modeId": want}))
        });
    }
    out
}

impl Engine {
    /// Keep what the task's agent says it offers. The page is told when it changed.
    pub(in crate::engine) fn report(&self, task_id: i64, mut patch: Value) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if patch.get("models").is_some() {
            if let Ok(agent) = self.agent_of_task(task_id) {
                pin_models(&mut patch, &agent);
            }
        }
        let mut report: Value = task["agent_report"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        let before = report.clone();
        if let (Some(r), Some(p)) = (report.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                r.insert(k.clone(), v.clone());
            }
            r.insert("agent".into(), json!(self.agent_id(task_id)));
        }
        if report == before {
            return;
        }
        let text = report.to_string();
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET agent_report = ?1 WHERE id = ?2",
                params![text, task_id],
            )
        });
        // The event holds what changed, not the whole report: the list of the program's commands and models is
        // long and the same turn after turn, while how full the conversation is changes with every answer. The
        // whole report is in the task's row; a reader of the events puts each change over what it has.
        let changed: serde_json::Map<String, Value> = report
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| before.get(k.as_str()) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        self.emit(task_id, 0, "agent_report", Value::Object(changed));
    }

    /// What each agent of the settings offers, for a task that has no report of its own yet: what its program, as it
    /// is started now, last said (at Workroom's start or in a turn), by the agent's id. Read from memory: no task row.
    pub(in crate::engine) fn reports_by_agent(&self) -> Value {
        let now = self.agents();
        let mut out = serde_json::Map::new();
        for a in std::iter::once(&now.every)
            .chain(now.projects.values())
            .chain(now.choices.values())
        {
            if out.contains_key(&a.id) {
                continue;
            }
            if let Some(v) = self.offer_of(a) {
                out.insert(a.id.clone(), v);
            }
        }
        Value::Object(out)
    }

    /// The model, thinking level or mode of a task, for its next turn. Each change is written to the record and shown
    /// in the conversation.
    pub fn set_config(&self, task_id: i64, body: &Value) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let report: Value = task["agent_report"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .or_else(|| {
                self.agent_of_task(task_id)
                    .ok()
                    .and_then(|a| self.offer_of(&a))
            })
            .unwrap_or(Value::Null);
        // A choice is said by the name the agent gave it.
        let named = |list: &str, value: &str| {
            report[list]
                .as_array()
                .into_iter()
                .flatten()
                .find(|m| m["value"] == value)
                .and_then(|m| m["name"].as_str())
                .unwrap_or(value)
                .to_string()
        };
        let mut said = Vec::new();
        let mut changed = serde_json::Map::new();
        for key in ["model", "effort", "mode"] {
            let Some(value) = body.get(key).filter(|v| !v.is_null()) else {
                continue;
            };
            let value = value
                .as_str()
                .ok_or_else(|| no(400, format!("{key} is text")))?
                .trim()
                .to_string();
            if key == "mode" {
                if !MODES.contains(&value.as_str()) {
                    return Err(no(400, "mode is ask, accept-edits or plan"));
                }
                let rule = self.agent_of_task(task_id)?.rules.edits;
                if value == "accept-edits" && rule == agent::rules::Answer::Deny {
                    return Err(no(
                        409,
                        "your rules do not let an agent change files (rules.edits is deny)",
                    ));
                }
            } else if !valid_choice(&value) {
                return Err(no(400, format!("{key} is a name the agent offered")));
            }
            let before = task[key].as_str().unwrap_or("").to_string();
            if before == value {
                continue;
            }
            changed.insert(key.into(), json!({"from": before, "to": value}));
            said.push(match key {
                "model" if value.is_empty() => "the model to the agent's default".to_string(),
                "model" => format!("the model to {}", named("models", &value)),
                "effort" if value.is_empty() => "thinking to the agent's default".to_string(),
                "effort" => format!("thinking to {value}"),
                _ => format!(
                    "the mode to {}",
                    match value.as_str() {
                        "accept-edits" => "edits go ahead",
                        "plan" => "plan first",
                        _ => "asks before edits",
                    }
                ),
            });
            let sql = format!("UPDATE tasks SET {key} = ?1 WHERE id = ?2");
            self.db(|c| db::exec(c, &sql, params![value, task_id]))?;
        }
        if changed.is_empty() {
            return self.task_view(task_id);
        }
        self.rec(
            "person",
            "task.config",
            &subject(task_id),
            Value::Object(changed),
        )
        .map_err(|e| no(500, e))?;
        let running = self.running_session(task_id)?.is_some();
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You set {}. {}", said.join(" and "),
                if running { "It applies from the next turn, after this one." } else { "It applies from the next turn." }),
                "config": true}),
        );
        self.task_view(task_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_codes_own_count_is_against_where_it_compacts() {
        let r = json!({"totalTokens": 131000, "maxTokens": 400000, "rawMaxTokens": 400000, "percentage": 33,
            "isAutoCompactEnabled": true, "autoCompactThreshold": 367000});
        assert_eq!(
            claude_context(&r),
            Some(json!({"used": 131000, "size": 400000, "compacts": true, "compacts_at": 367000}))
        );
        let off = json!({"totalTokens": 5, "rawMaxTokens": 1000000, "isAutoCompactEnabled": false, "autoCompactThreshold": 9});
        assert_eq!(claude_context(&off).unwrap()["compacts_at"], Value::Null);
        assert_eq!(
            claude_context(&json!({"totalTokens": 5, "rawMaxTokens": 0})),
            None
        );
        assert_eq!(claude_context(&json!({})), None);
    }

    #[test]
    fn the_context_is_all_an_answer_read_and_wrote_of_the_models_window() {
        let usage = json!({"input_tokens": 10, "cache_creation_input_tokens": 200, "cache_read_input_tokens": 3000,
            "output_tokens": 40});
        assert_eq!(context_used(&usage), Some(3250));
        assert_eq!(context_used(&json!({})), None);
        let models = json!({"small": {"contextWindow": 100_000}, "big": {"contextWindow": 1_000_000},
            "used": {"contextWindow": 200_000}});
        assert_eq!(context_size(&models, "used"), json!(200_000));
        assert_eq!(context_size(&models, "unknown"), json!(1_000_000));
        assert_eq!(context_size(&json!(null), "used"), Value::Null);
    }

    /// A model Claude Code lists twice is offered once; an account that fixes its model offers that one alone, as
    /// the default, with no price, whatever the program listed.
    #[test]
    fn a_model_is_offered_once_and_a_fixed_model_alone() {
        let model = |value: &str, name: &str| json!({"value": value, "displayName": name, "description": format!("{name} · $4/$20")});
        let mut offer = claude_offer(&json!({"models": [
            model("default", "Default (currently Opus 5.5)"), model("qwen", "qwen"), model("qwen", "qwen"), model("fable", "Fable"),
        ]}));
        let values: Vec<&str> = offer["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["value"].as_str().unwrap())
            .collect();
        assert_eq!(values, ["default", "qwen", "fable"]);
        let entry = AgentEntry {
            id: "claude".into(),
            kind: agent::kinds::AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![("api.anthropic.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Default::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let mut login = offer.clone();
        pin_models(&mut login, &entry);
        assert_eq!(login, offer, "a login leaves the program's list as it is");
        let local = entry.with_server(
            agent::server::ModelServer::parse("http://127.0.0.1:8010", "qwen").unwrap(),
        );
        assert_eq!(fixed_model(&local).as_deref(), Some("qwen"));
        pin_models(&mut offer, &local);
        assert_eq!(
            offer["models"],
            json!([{"value": "default", "name": "qwen",
                "description": "The one model of your own server at http://127.0.0.1:8010: free, nothing is billed"}])
        );
        let mut context = json!({"context": {"used": 1}});
        pin_models(&mut context, &local);
        assert_eq!(
            context,
            json!({"context": {"used": 1}}),
            "a report that says nothing of models is left alone"
        );
    }

    /// A model server that said its model reads no pictures makes its account's offer say so, so the page and the
    /// turn give it pictures as files; a server that said nothing, or yes, leaves the program's word.
    #[test]
    fn a_server_without_vision_takes_no_pictures() {
        let blind = agent::server::ModelServer::parse("http://127.0.0.1:1", "blind-model").unwrap();
        let sees = agent::server::ModelServer::parse("http://127.0.0.1:1", "seeing-model").unwrap();
        let now = std::time::Instant::now();
        lock(&VISION).insert(vision_key(&blind), (now, Some(false)));
        lock(&VISION).insert(vision_key(&sees), (now, Some(true)));
        let offer = || json!({"protocol": "claude", "models": [], "images": true});
        let entry = |s: agent::server::ModelServer| {
            AgentEntry {
                id: "local".into(),
                kind: agent::kinds::AgentKind::Claude,
                args: vec![],
                program: "/usr/local/bin/claude".into(),
                program_named: "/usr/local/bin/claude".into(),
                login_file: None,
                egress: vec![],
                extra_ro: vec![],
                tools: vec![],
                user_home: None,
                rules: Default::default(),
                kept: vec![],
                server: None,
                mcp: vec![],
                hermes: None,
            }
            .with_server(s)
        };
        let mut a = offer();
        pin_models(&mut a, &entry(blind.clone()));
        assert_eq!(a["images"], json!(false));
        let mut b = offer();
        pin_models(&mut b, &entry(sees));
        assert_eq!(b["images"], json!(true));
        // Asked long ago: not known any more, and the program's word stands.
        lock(&VISION).insert(
            vision_key(&blind),
            (now - VISION_KEPT - Duration::from_secs(1), Some(false)),
        );
        assert_eq!(known_vision(&blind), None);
        let mut c = offer();
        pin_models(&mut c, &entry(blind));
        assert_eq!(c["images"], json!(true));
    }

    #[test]
    fn acp_offers_are_read_from_config_options_or_the_older_lists() {
        let config = json!({"configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "fast",
             "options": [{"group": "g", "name": "G", "options": [{"value": "fast", "name": "Fast"}, {"value": "smart", "name": "Smart"}]}]},
            {"id": "think", "name": "Thinking", "category": "thought_level", "type": "select", "currentValue": "low",
             "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default", "name": "Ask"}, {"value": "plan", "name": "Plan"}, {"value": "yolo", "name": "Never ask"}]}]});
        let o = acp_offer(&config);
        assert_eq!(o["models"][1]["value"], "smart");
        assert_eq!(o["effort_now"], "low");
        let asks = acp_choices(&o, "smart", "high", "plan");
        assert_eq!(asks.len(), 3);
        assert_eq!(asks[0].1, json!({"configId": "model", "value": "smart"}));
        assert_eq!(asks[2].1, json!({"configId": "mode", "value": "plan"}));
        // What the agent did not offer is not asked for, and no mode but plan and its default is ever chosen.
        assert!(acp_choices(&o, "other", "", "ask").is_empty());
        assert!(acp_choices(&o, "", "", "accept-edits").is_empty());
        // A conversation left in a mode that does not ask (the agent's own choice in an earlier turn) is put back.
        let mut left = o.clone();
        left["mode_now"] = json!("yolo");
        assert_eq!(
            acp_choices(&left, "", "", "ask"),
            vec![(
                "session/set_config_option".to_string(),
                json!({"configId": "mode", "value": "default"})
            )]
        );
        let older = json!({"models": {"currentModelId": "a", "availableModels": [{"modelId": "a", "name": "A"}, {"modelId": "b", "name": "B"}]},
            "modes": {"currentModeId": "default", "availableModes": [{"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]}});
        let o = acp_offer(&older);
        let asks = acp_choices(&o, "b", "", "plan");
        assert_eq!(asks[0].0, "session/set_model");
        assert_eq!(
            asks[1],
            ("session/set_mode".to_string(), json!({"modeId": "plan"}))
        );
    }
}
