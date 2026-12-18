//! Tools over the API: the MCP servers of this machine (`agent::mcp`), each a table `[mcp.ID]` of the settings
//! file, listed, added, changed and removed.
//!
//! - `GET /api/mcp` lists every tool: what it is (a program in the sandbox, or a remote server and the place it adds
//!   to a network list), which named agents name it, in which organization, and what is wrong: a program that is
//!   not found, and each named agent's file that names a tool this machine does not have.
//! - `POST /api/mcp`, `/api/mcp/ID` and `/api/mcp/ID/remove` write the table. A change is checked as a start would
//!   check it, written to the file and to the record (`settings.mcp.add`, `.change`, `.remove`, by "person"); one
//!   the record could not take is taken back.
//! - No request takes a key, a token, a password or a header: there is no place for one, and a value that looks
//!   like one is refused, so none reaches the file or the record.
//! - A tool is used by a task only when its named agent's file names it. Adding or changing one shows "Before you
//!   start" again; removing one asks nothing, and is refused while a named agent still names it.

use std::sync::Arc;

use super::settings_page::{unusable, SAVING_SETTINGS};
use super::*;
use crate::settings::{self, McpText, Settings, MCP_KEYS};

/// A named agent that names a tool: where it is, and what it is called.
struct User {
    org: String,
    agent: String,
    name: String,
    tools: Vec<String>,
}

/// Every named agent file that can be read, of every organization, with the tools it names.
fn users() -> Vec<(User, PathBuf)> {
    let Some(root) = crate::orgs::root() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for org in crate::orgs::list(&root) {
        for listed in org.agents {
            if let Ok(a) = listed.agent {
                let file = super::org_files::relative(&root, &listed.file).to_path_buf();
                out.push((
                    User {
                        org: org.id.clone(),
                        agent: a.id,
                        name: a.name,
                        tools: a.tools,
                    },
                    file,
                ));
            }
        }
    }
    out
}

/// A tool's values from the page's JSON. With `was`, a key the body does not hold keeps its value; a body that
/// gives a `url` and no `command` (or an empty one) makes a remote tool of it (and the other way round), since a
/// tool is one of the two.
fn text_of(body: &Value, was: Option<&McpText>) -> R<McpText> {
    let word = |key: &str| match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
        Some(_) => Err(no(400, format!("{key} is a string"))),
    };
    let (command, url) = (word("command")?, word("url")?);
    let args = match body.get("args") {
        None | Some(Value::Null) => None,
        Some(Value::Array(words)) => Some(
            words
                .iter()
                .map(|w| w.as_str().map(str::to_string))
                .collect::<Option<Vec<String>>>()
                .ok_or_else(|| no(400, "args is a list of strings"))?,
        ),
        Some(_) => return Err(no(400, "args is a list of strings")),
    };
    let env = match body.get("env") {
        None | Some(Value::Null) => None,
        Some(Value::Object(pairs)) => Some(
            pairs
                .iter()
                .map(|(name, v)| v.as_str().map(|v| (name.clone(), v.to_string())))
                .collect::<Option<Vec<(String, String)>>>()
                .ok_or_else(|| no(400, "env is a table of strings, as {\"NAME\": \"value\"}"))?,
        ),
        Some(_) => {
            return Err(no(
                400,
                "env is a table of strings, as {\"NAME\": \"value\"}",
            ))
        }
    };
    let mut text = was.cloned().unwrap_or_default();
    let set = |v: &Option<String>| v.as_ref().is_some_and(|v| !v.is_empty());
    if set(&url) && !set(&command) {
        text = McpText::default();
    }
    if set(&command) && url.is_none() {
        text.url = String::new();
    }
    if let Some(command) = command {
        text.command = command;
    }
    if let Some(url) = url {
        text.url = url;
    }
    if let Some(args) = args {
        text.args = args;
    }
    if let Some(env) = env {
        text.env = env;
    }
    Ok(text)
}

impl Engine {
    /// Every tool of the settings file, with the named agents that name it and what is wrong.
    pub fn mcp_view(&self) -> R<Value> {
        let here = self.agents();
        let users = users();
        let mut problems: Vec<Value> = Vec::new();
        for (user, file) in &users {
            if let Some(id) = user
                .tools
                .iter()
                .find(|id| !here.mcp.iter().any(|m| m.id == **id))
            {
                problems.push(json!({
                    "file": file.display().to_string(), "org": user.org, "agent": user.agent,
                    "problem": format!("its tool {id:?} is not in the settings file ([mcp.{id}]), so this agent is not used"),
                }));
            }
        }
        let tools: Vec<Value> = here
            .mcp
            .iter()
            .map(|server| {
                let mut v = server.json();
                v["agents"] = users
                    .iter()
                    // Those that are used: an agent that also names a tool this machine does not have is not.
                    .filter(|(u, _)| {
                        u.tools.contains(&server.id)
                            && u.tools
                                .iter()
                                .all(|id| here.mcp.iter().any(|m| m.id == *id))
                    })
                    .map(|(u, _)| json!({"org": u.org, "id": u.agent, "name": u.name}))
                    .collect();
                // As the agent every project runs would be shown it. A project with tool folders of its own may
                // find a program this one does not.
                match here
                    .every
                    .clone()
                    .with_mcp(std::slice::from_ref(server), &self.home)
                {
                    Ok(entry) => {
                        v["ok"] = json!(true);
                        if let Some(shown) = entry.mcp.first().filter(|m| !m.command.is_empty()) {
                            v["in_sandbox"] = json!(shown.command);
                        }
                    }
                    Err(why) => {
                        v["ok"] = json!(false);
                        v["problem"] = json!(why);
                    }
                }
                v
            })
            .collect();
        Ok(json!({
            "tools": tools,
            "problems": problems,
            "file": settings::file_path().map(|p| p.display().to_string()),
            "keys": MCP_KEYS,
            "problem": self.agents_problem(),
            "consent_needed": self.require_consent().is_err(),
        }))
    }

    /// Write the settings file as `after` says, when the program would start with it, and write the change to the
    /// record. A change the record could not take is taken back. With `changed`, the tool of that id was changed or
    /// taken out: every "always allow" answer for one of its tools (`mcp__ID__...`), of a task or of a project, is
    /// taken out with it, since it was given for what the tool was, and the record says how many.
    fn save_mcp(
        self: &Arc<Self>,
        before: &Settings,
        after: &Settings,
        action: &str,
        detail: Value,
        changed: Option<&str>,
    ) -> R<PathBuf> {
        // With this Workroom's own data folder, which a flag may have named: a program is not shown from inside it.
        let user_home = crate::paths::user_home();
        settings::accounts_of(after, user_home.as_deref(), &self.home, &[])
            .and_then(|accounts| {
                let kept = settings::kept_places(&accounts, &|name| after.var(name));
                settings::mcp_of(after, user_home.as_deref(), &self.home, &kept)
            })
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        let change = super::settings_page::SettingsChange {
            check_key: None,
            action,
            subject: "settings",
            detail,
        };
        // Before the file: an answer that cannot be taken out keeps the tool as it was. One taken out for a change
        // the file then does not take asks again, which is the safe side.
        self.save_settings_with(before, after, change, |detail| {
            if let Some(id) = changed {
                detail["grants_dropped"] = json!(self.drop_tool_grants(id)?);
            }
            Ok(())
        })
    }

    /// Take out every "always allow" answer for a tool of the server `id`, of every task and every project. Its
    /// tools are named `mcp__ID__TOOL`; the name is compared as text, so the `_` of the name is no pattern. An ACP
    /// agent's answers name the kind of a call (`acp:other`), not its tool, so those of every task that has the tool
    /// (`tasks.agent_tools`), and of the projects of such tasks, go too. When it happened is kept (`mcp_changes`):
    /// a request asked before it is not allowed always for what the tool is now ([`Engine::tool_changed_since`]).
    pub(crate) fn drop_tool_grants(&self, id: &str) -> R<usize> {
        let prefix = format!("mcp__{id}__");
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO mcp_changes (id, ts) VALUES (?1, ?2)",
                params![id, now()],
            )?;
            let tasks = db::exec(
                c,
                "DELETE FROM rules WHERE substr(tool, 1, length(?1)) = ?1 OR (substr(tool, 1, 4) = 'acp:' AND \
                 task_id IN (SELECT id FROM tasks WHERE instr(',' || agent_tools || ',', ',' || ?2 || ',') > 0))",
                params![prefix, id],
            )?;
            let projects = db::exec(
                c,
                "DELETE FROM project_rules WHERE substr(tool, 1, length(?1)) = ?1 OR (substr(tool, 1, 4) = 'acp:' \
                 AND project_id IN (SELECT project_id FROM tasks WHERE \
                 instr(',' || agent_tools || ',', ',' || ?2 || ',') > 0))",
                params![prefix, id],
            )?;
            Ok(tasks + projects)
        })
        .map_err(|e| {
            no(
                500,
                format!(
                    "the tool's \"always allow\" answers could not be taken out: {}",
                    e.text
                ),
            )
        })
    }

    /// The tool whose change since `asked` (a time) means a request of the task `task_id` for `tool` is not to be
    /// allowed always: for `mcp__ID__...`, that tool; for an ACP agent's request (`acp:...`), any tool the task has.
    /// The answer given always was for what the tool was when the person read the request.
    pub(crate) fn tool_changed_since(
        &self,
        tool: &str,
        task_id: i64,
        asked: i64,
    ) -> R<Option<String>> {
        let row = if let Some(rest) = tool.strip_prefix("mcp__") {
            let id = rest.split("__").next().unwrap_or("").to_string();
            self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM mcp_changes WHERE id = ?1 AND ts >= ?2",
                    params![id, asked],
                )
            })?
        } else if tool.starts_with("acp:") {
            self.db(|c| {
                db::one(
                    c,
                    "SELECT m.id AS id FROM mcp_changes m JOIN tasks t ON t.id = ?1 WHERE m.ts >= ?2 AND \
                     instr(',' || t.agent_tools || ',', ',' || m.id || ',') > 0 LIMIT 1",
                    params![task_id, asked],
                )
            })?
        } else {
            None
        };
        Ok(row.and_then(|r| r["id"].as_str().map(str::to_string)))
    }

    /// The tools changed or taken out in the settings file by something other than this page (a text editor,
    /// `workroom config`), seen when the file is read again: their "always allow" answers go as a change here takes
    /// them, and the record says how many. A change made here has taken them already, and is not said twice.
    pub(crate) fn tools_changed_by_hand(&self, ids: &[String]) {
        for id in ids {
            match self.drop_tool_grants(id) {
                Ok(0) => {}
                Ok(n) => {
                    let _ = self.rec(
                        "workroom",
                        "settings.mcp.grants_dropped",
                        "settings",
                        json!({"id": id, "grants_dropped": n,
                            "why": "the tool was changed or taken out in the settings file outside this page"}),
                    );
                }
                Err(e) => eprintln!(
                    "workroom: the tool {id} changed in the settings file, but its \"always allow\" answers could \
                     not be taken out: {}",
                    e.text
                ),
            }
        }
    }

    /// The tool `id` as the file `s` has it, read and checked: what the record and the answer show.
    fn mcp_in(&self, s: &Settings, id: &str) -> R<Value> {
        let text = s.mcp_text(id).unwrap_or_default();
        agent::mcp::McpServer::parse(id, &text.command, &text.args, &text.env, &text.url)
            .map(|server| server.json())
            .map_err(|why| no(400, format!("not saved: [mcp.{id}]: {why}")))
    }

    /// A new tool: `{"id", "command", "args", "env"}` or `{"id", "url"}`.
    pub fn add_mcp(self: &Arc<Self>, body: &Value) -> R<Value> {
        let id = body["id"].as_str().unwrap_or("").trim().to_string();
        agent::mcp::id_ok(&id).map_err(|why| no(400, why))?;
        let text = text_of(body, None)?;
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        if before.mcp_text(&id).is_some() {
            return Err(no(409, format!("there is a tool {id} already")));
        }
        let mut after = before.clone();
        after.put_mcp(&id, Some(&text));
        let shown = self.mcp_in(&after, &id)?;
        let file = self.save_mcp(&before, &after, "settings.mcp.add", shown.clone(), None)?;
        Ok(json!({
            "ok": true, "tool": shown,
            "said": format!(
                "Tool {id} saved to {}. A task is given it when its named agent's file lists it (tools: [{id}]); \
                 \"Before you start\" asks you again first.",
                file.display()
            ),
            "consent_needed": self.require_consent().is_err(),
        }))
    }

    /// A tool changed in place. A key the body leaves out stays as it is.
    pub fn change_mcp(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        let text = text_of(body, Some(&was))?;
        if text == was {
            return Ok(json!({"ok": true, "same": true, "tool": self.mcp_in(&before, id)?}));
        }
        let mut after = before.clone();
        after.put_mcp(id, Some(&text));
        let shown = self.mcp_in(&after, id)?;
        let file = self.save_mcp(
            &before,
            &after,
            "settings.mcp.change",
            shown.clone(),
            Some(id),
        )?;
        let consent_needed = self.require_consent().is_err();
        let mut said = format!(
            "Tool {id} saved to {}. Tasks that use it get it as it is now, from their next turn.",
            file.display()
        );
        if consent_needed {
            said.push_str(" \"Before you start\" asks you again before the next agent starts.");
        }
        Ok(json!({"ok": true, "tool": shown, "said": said, "consent_needed": consent_needed}))
    }

    /// A tool taken out of the file. Refused while a named agent's file names it: that agent would be left out, and
    /// its tasks would not start.
    pub fn remove_mcp(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        if before.mcp_text(id).is_none() {
            return Err(not_found("tool", id));
        }
        let named: Vec<String> = users()
            .into_iter()
            .filter(|(u, _)| u.tools.iter().any(|t| t == id))
            .map(|(u, _)| {
                if u.org == crate::orgs::DEFAULT {
                    u.agent
                } else {
                    format!("{}/{}", u.org, u.agent)
                }
            })
            .collect();
        if !named.is_empty() {
            return Err(no(
                409,
                format!(
                    "the tool {id} is named by {} {}: take it out of {} tools first",
                    if named.len() == 1 {
                        "the named agent"
                    } else {
                        "the named agents"
                    },
                    named.join(", "),
                    if named.len() == 1 { "its" } else { "their" },
                ),
            ));
        }
        let shown = self
            .mcp_in(&before, id)
            .unwrap_or_else(|_| json!({"id": id}));
        let mut after = before.clone();
        after.put_mcp(id, None);
        let file = self.save_mcp(&before, &after, "settings.mcp.remove", shown, Some(id))?;
        Ok(json!({
            "ok": true,
            "said": format!(
                "Tool {id} taken out of {}. A task made as an agent that had it does not run until the tool is back.",
                file.display()
            ),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_keeps_what_the_body_leaves_out_and_a_tool_stays_one_of_the_two() {
        let was = McpText {
            command: "/opt/mcp/docs-server".into(),
            args: vec!["--root".into(), "/srv/docs".into()],
            env: vec![("DOCS_LANG".into(), "en".into())],
            url: String::new(),
        };
        let more = text_of(&json!({"args": ["--root", "/srv/other"]}), Some(&was)).unwrap();
        assert_eq!(more.args, ["--root", "/srv/other"]);
        assert_eq!(
            (more.command.as_str(), &more.env),
            ("/opt/mcp/docs-server", &was.env)
        );
        let cleared = text_of(&json!({"env": {}, "args": []}), Some(&was)).unwrap();
        assert!(cleared.env.is_empty() && cleared.args.is_empty());
        // Made remote: the program and its words go with it.
        let remote = text_of(&json!({"url": "https://mcp.example.com/mcp"}), Some(&was)).unwrap();
        assert_eq!(
            remote,
            McpText {
                url: "https://mcp.example.com/mcp".into(),
                ..McpText::default()
            }
        );
        // The page sends both keys, the program's empty: the same.
        let emptied = text_of(
            &json!({"command": "", "url": "https://mcp.example.com/mcp"}),
            Some(&was),
        )
        .unwrap();
        assert_eq!(emptied, remote);
        let back = text_of(&json!({"command": "docs-server"}), Some(&remote)).unwrap();
        assert_eq!(
            (back.command.as_str(), back.url.as_str()),
            ("docs-server", "")
        );
        // Both given is kept as given, and refused where a tool is checked.
        let both = text_of(
            &json!({"command": "/opt/x", "url": "https://mcp.example.com"}),
            None,
        )
        .unwrap();
        assert!(!both.command.is_empty() && !both.url.is_empty());
        for bad in [
            json!({"command": 7}),
            json!({"args": "--root /srv"}),
            json!({"args": [1]}),
            json!({"env": ["A"]}),
            json!({"env": {"A": 1}}),
        ] {
            assert_eq!(text_of(&bad, None).unwrap_err().status, 400, "{bad}");
        }
    }
}
