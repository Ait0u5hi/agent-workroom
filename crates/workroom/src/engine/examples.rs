//! Example workflows a person may start from: a workflow file with the prompt files and named agents it names,
//! the same files `docs/examples/workflows` shows. Nothing of them is built in: choosing one writes ordinary files
//! into the organization's folder, each as the page's own forms would, and each in the record. A named agent or a
//! prompt file the organization has already is kept as it is and used, never written over. An example is written
//! whole or not at all: one refused after some of its files were written takes them back, each in the record.

use serde_json::{json, Value};

use super::orgs::{root, usable};
use super::*;
use crate::agent_files::NamedAgent;
use crate::workflows;

/// One example: its id, what it is, its workflow's text, and the files that text names.
struct Example {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    workflow: &'static str,
    prompts: &'static [(&'static str, &'static str)],
    agents: &'static [(&'static str, &'static str)],
}

const EXAMPLES: &[Example] = &[Example {
    id: "build-and-review",
    name: "Build and review",
    about: "An agent builds, a second agent reviews the change, then you decide",
    workflow: include_str!("../../../../docs/examples/workflows/build-and-review.yaml"),
    prompts: &[
        (
            "prompts/build.md",
            include_str!("../../../../docs/examples/workflows/prompts/build.md"),
        ),
        (
            "prompts/review.md",
            include_str!("../../../../docs/examples/workflows/prompts/review.md"),
        ),
    ],
    agents: &[
        (
            "builder",
            include_str!("../../../../docs/examples/workflows/agents/builder.md"),
        ),
        (
            "reviewer",
            include_str!("../../../../docs/examples/workflows/agents/reviewer.md"),
        ),
    ],
}];

fn example_of(id: &str) -> R<&'static Example> {
    EXAMPLES
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| no(404, format!("there is no example workflow {id:?}")))
}

fn agent_of(id: &str, text: &str) -> NamedAgent {
    // The examples are this program's own files and are read by a test: one that does not read is a build error,
    // not something a person can cause.
    NamedAgent::parse(id, text).expect("an example's named agent reads")
}

/// A name as one YAML scalar in double quotes, read back as exactly that text: `Ship #2`, `Fix: crash`, `2025`
/// and `true` stay text. A name has no control characters (refused before this), so a backslash and `"` are all
/// there is to escape.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A workflow's name as a person gives it: one line of text.
fn name_ok(name: &str) -> R<()> {
    if name.chars().any(char::is_control) {
        return Err(no(
            400,
            "a workflow's name is one line, with no control characters",
        ));
    }
    Ok(())
}

/// The example's text with another id and name, for a second copy in one organization.
fn renamed(text: &str, from: &Example, id: &str, name: &str) -> String {
    text.lines()
        .map(|l| {
            if l == format!("id: {}", from.id) {
                format!("id: {id}")
            } else if l == format!("name: {}", from.name) {
                format!("name: {}", quoted(name))
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

impl Engine {
    /// The examples there are, each with the files it would add.
    pub fn workflow_examples(&self) -> R<Value> {
        let list: Vec<Value> = EXAMPLES
            .iter()
            .map(|e| {
                let steps = workflows::parse(e.id, e.workflow)
                    .map(|p| p.workflow.steps.len())
                    .unwrap_or(0);
                json!({
                    "id": e.id, "name": e.name, "about": e.about, "steps": steps,
                    "prompts": e.prompts.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
                    "agents": e.agents.iter().map(|(id, t)| json!({"id": id, "name": agent_of(id, t).name})).collect::<Vec<_>>(),
                })
            })
            .collect();
        Ok(json!({"examples": list}))
    }

    /// An example written into an organization: its named agents and prompt files where the organization has none
    /// of that name, then the workflow, under the id and name given (the example's own when none is). Each file
    /// goes through the same door as one made on the page, so each is checked and in the record; the answer says
    /// which were made and which were there already.
    pub fn add_workflow_example(&self, org: &str, example: &str, body: &Value) -> R<Value> {
        let e = example_of(example)?;
        let root = root()?;
        usable(org)?;
        let id = body["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(e.id);
        let name = body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(e.name);
        name_ok(name)?;
        if !workflows::word_ok(id) || id == workflows::BUILTIN {
            return Err(no(400, format!("{id:?} cannot be a workflow's id")));
        }
        if workflows::file_of(&root, org, id).exists() {
            return Err(no(
                409,
                format!("there is a workflow {id:?} already: give this one another name"),
            ));
        }
        // Which login the agents it makes run as (`account`: a kind's word for that kind's own login, or an
        // account's id), as the person chose it: an example decides no provider. Left out, its files say Claude
        // Code's own login, as before.
        let runs_as = match body["account"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => None,
            Some(word) => Some(self.login_for_agents(word)?),
        };
        let text = renamed(e.workflow, e, id, name);
        // Read the workflow before anything is written: an example that would be refused here adds nothing.
        workflows::parse(id, &text).map_err(|w| no(400, workflows::first(&w)))?;

        // Which of its files the organization has already, decided as a step that names them would read them,
        // before anything is written: a file of that name that could not be used is refused here, not found out
        // after the others were written.
        let folder = crate::orgs::folder_of(&root, org);
        let agents_dir = crate::orgs::agents_of(&root, org);
        let listed = self.named_agents(org)?;
        let mut agents = Vec::new();
        for (aid, _) in e.agents {
            let file = agents_dir.join(format!("{aid}.md"));
            let mine = listed["agents"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["id"] == json!(aid)));
            match mine {
                Some(v) if v["ok"] == json!(true) => {
                    agents.push(json!({"id": aid, "made": false}));
                }
                Some(v) => {
                    return Err(no(
                        409,
                        format!(
                            "your agent {aid:?} is there but cannot be used ({}): fix it or remove it on the Agents page, then add the example",
                            v["problem"].as_str().unwrap_or("it does not read")
                        ),
                    ))
                }
                None if std::fs::symlink_metadata(&file).is_ok() => {
                    return Err(no(
                        409,
                        format!("there is a file agents/{aid}.md that is not a named agent: move it away, then add the example"),
                    ))
                }
                None => agents.push(json!({"id": aid, "made": true})),
            }
        }
        let mut prompts = Vec::new();
        for (path, _) in e.prompts {
            if workflows::prompt_in(&folder, org, path).is_ok() {
                prompts.push(json!({"path": path, "made": false}));
            } else if std::fs::symlink_metadata(folder.join(path)).is_ok() {
                let why = workflows::prompt_in(&folder, org, path).unwrap_err();
                return Err(no(
                    409,
                    format!("{why}: the example's workflow names it, so move it away or make it a prompt file, then add the example"),
                ));
            } else {
                prompts.push(json!({"path": path, "made": true}));
            }
        }

        // Then each file the organization lacks, through the door the page uses. A step that fails after some
        // were written (a write that cannot be made, a name taken meanwhile) takes back the files this call made,
        // through the same doors, so a refused example adds nothing; the record has both.
        let mut made_agents: Vec<String> = Vec::new();
        let mut made_prompts: Vec<&str> = Vec::new();
        let written = (|| {
            for (aid, t) in e.agents {
                if !agents
                    .iter()
                    .any(|a| a["id"] == json!(aid) && a["made"] == json!(true))
                {
                    continue;
                }
                let mut a = agent_of(aid, t);
                if let Some((kind, account)) = &runs_as {
                    a.kind = kind.clone();
                    a.account = account.clone();
                }
                let made = self.add_named_agent(org, &a.json())?;
                let got = made["agent"]["id"].as_str().unwrap_or("").to_string();
                made_agents.push(got.clone());
                if got != *aid {
                    // Another file took the name meanwhile: the workflow would name the wrong agent.
                    return Err(no(
                        409,
                        format!("the agent {aid:?} was made as {got:?}: make the workflow again"),
                    ));
                }
            }
            for (path, t) in e.prompts {
                if !prompts
                    .iter()
                    .any(|p| p["path"] == json!(path) && p["made"] == json!(true))
                {
                    continue;
                }
                self.write_prompt(org, &json!({"path": path, "text": t, "new": true}))?;
                made_prompts.push(path);
            }
            self.add_workflow(org, &json!({"text": text, "id": id}))
        })();
        let mut made = match written {
            Ok(made) => made,
            Err(mut refused) => {
                let mut left = Vec::new();
                for path in made_prompts.iter().rev() {
                    if let Err(e) = self.remove_prompt(org, &json!({"path": path})) {
                        left.push(format!("{path} ({})", e.text));
                    }
                }
                for aid in made_agents.iter().rev() {
                    if let Err(e) = self.remove_named_agent(org, aid) {
                        left.push(format!("agents/{aid}.md ({})", e.text));
                    }
                }
                if !left.is_empty() {
                    refused.text = format!(
                        "{}; and what was written before could not all be taken back: {}",
                        refused.text,
                        left.join(", ")
                    );
                }
                return Err(refused);
            }
        };
        made["agents"] = json!(agents);
        made["prompts"] = json!(prompts);
        made["example"] = json!(e.id);
        Ok(made)
    }
}

impl Engine {
    /// A login an example's agents may run as: `(kind, account)` for a named agent's file. A kind's word is that kind's
    /// own login (no account); an account's id is that account, of its kind. Only one a task may choose now is taken,
    /// the agent every project runs or one `agent.kinds` offers, so an example cannot widen what runs.
    fn login_for_agents(&self, word: &str) -> R<(String, String)> {
        let now = self.agents();
        let offered = now.every.id == word
            || now.projects.values().any(|a| a.id == word)
            || now.choices.keys().any(|(_, k)| k == word);
        if !offered {
            return Err(no(
                400,
                format!("{word} is not offered for tasks: offer it on the Accounts page first, or choose another"),
            ));
        }
        if let Some(a) = now.accounts.iter().find(|a| a.id == word) {
            return Ok((a.kind.word().to_string(), a.id.clone()));
        }
        AgentKind::ALL
            .into_iter()
            .find(|k| k.word() == word)
            .map(|k| (k.word().to_string(), String::new()))
            .ok_or_else(|| no(400, format!("there is no account {word}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_files;

    #[test]
    fn every_example_reads_and_names_only_its_own_files() {
        for e in EXAMPLES {
            let p = workflows::parse(e.id, e.workflow).expect("the example workflow reads");
            assert!(p.warnings.is_empty(), "{:?}", p.warnings);
            for s in &p.workflow.steps {
                let (a, pr) = (&s.agent, &s.prompt);
                assert!(
                    a.is_empty() || e.agents.iter().any(|(id, _)| id == a),
                    "{} names agent {a}",
                    e.id
                );
                assert!(
                    pr.is_empty() || e.prompts.iter().any(|(path, _)| path == pr),
                    "{} names prompt {pr}",
                    e.id
                );
            }
            for (id, t) in e.agents {
                let a = agent_of(id, t);
                assert_eq!(agent_files::id_from(&a.name), *id, "the agent's file name");
            }
        }
    }

    #[test]
    fn a_second_copy_gets_its_own_id_and_name() {
        let e = &EXAMPLES[0];
        let t = renamed(e.workflow, e, "build-and-review-2", "Build and review 2");
        let p = workflows::parse("build-and-review-2", &t).unwrap();
        assert_eq!(p.workflow.name, "Build and review 2");
        assert!(!t.contains(&format!("\nid: {}\n", e.id)));
    }

    #[test]
    fn a_name_is_kept_as_written_whatever_yaml_would_make_of_it() {
        let e = &EXAMPLES[0];
        for name in [
            "Ship #2",
            "Fix: crash",
            "2025",
            "true",
            "null",
            "- a list",
            "[x]",
            "say \"hi\" \\ there",
            "'single'",
            "Ünïcödé — names",
        ] {
            let t = renamed(e.workflow, e, "copy", name);
            let p = workflows::parse("copy", &t).unwrap_or_else(|w| panic!("{name:?}: {w:?}"));
            assert_eq!(p.workflow.name, name, "{t}");
        }
    }

    #[test]
    fn a_name_with_a_new_line_is_refused() {
        for name in ["Ship\nstart: other", "a\rb", "tab\there", "\u{1b}[31m"] {
            assert_eq!(name_ok(name).unwrap_err().status, 400, "{name:?}");
        }
        assert!(name_ok("Ship #2: the fix").is_ok());
    }
}
