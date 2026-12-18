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
    /// Whether the dialog offers a check command for it (`with_check`).
    takes_check: bool,
}

const EXAMPLES: &[Example] = &[
    Example {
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
        takes_check: true,
    },
    Example {
        id: "bug-review",
        name: "Bug review",
        about:
            "An agent that only reads lists what is wrong in the project as it is, then you decide",
        workflow: include_str!("../../../../docs/examples/workflows/bug-review.yaml"),
        prompts: &[(
            "prompts/bug-review.md",
            include_str!("../../../../docs/examples/workflows/prompts/bug-review.md"),
        )],
        agents: &[(
            "bug-reviewer",
            include_str!("../../../../docs/examples/workflows/agents/bug-reviewer.md"),
        )],
        // It has no build: nothing for a check to run on before its review.
        takes_check: false,
    },
];

fn example_of(id: &str) -> R<&'static Example> {
    EXAMPLES
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| not_found("example workflow", id))
}

fn agent_of(id: &str, text: &str) -> NamedAgent {
    // The examples are this program's own files and are read by a test: one that does not read is a build error,
    // not something a person can cause.
    NamedAgent::parse(id, text).expect("an example's named agent reads")
}

/// A name as one YAML scalar in double quotes, read back as exactly that text: `Ship #2`, `Fix: crash`, `2025`
/// and `true` stay text. A name has no control characters (refused before this) and a check command none but a
/// tab, so a backslash, `"` and a tab are all there is to escape.
fn quoted(name: &str) -> String {
    format!(
        "\"{}\"",
        name.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\t', "\\t")
    )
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

/// The longest check command the dialog takes: as long as a project's check command may be.
const MAX_CHECK: usize = 2000;

/// The Build and review example with a step of its own that runs the person's check command between the build and
/// the review: a finished build goes to it, a command that ends with 0 goes on to the review, any other result goes
/// back to the builder, who is then shown what the command printed. So the reviewer, which runs nothing itself, is
/// given that output (its step shows `command_output`). The command is one line for `sh -c`, as a project's check
/// command is. A tab is taken, as the shell takes it (a project's check command may have one, and the dialog starts
/// from that); refused with a 400 when it is not one line; the example's text is this program's own, so a text
/// these lines are not found in is a mistake here, not the person's. The step may be entered as often as the build
/// (`max_visits`), and then the item comes to the person, as from the build: without an `on_cap` a build that came
/// back a fourth time (a person moved it back by hand) would have nowhere to go.
fn with_check(text: &str, command: &str) -> R<String> {
    if command.len() > MAX_CHECK || command.chars().any(|c| c.is_control() && c != '\t') {
        return Err(no(
            400,
            format!("a check command is one line of at most {MAX_CHECK} bytes"),
        ));
    }
    let step = format!(
        "  - id: check\n    name: Checking\n    category: active\n    manual: false                  \
         # only a finished build leads here\n    max_visits: 3\n    on_cap: needs-me\n    on:\n      enter:\n        - run_command: {{ run: [\"sh\", \"-c\", {}], \
         timeout: 600 }}\n        - use_outcome\n    outcomes:\n      ok:     review\n      failed: build                \
         # back to the builder, who is shown the output; build's max_visits bounds the loop\n\n",
        quoted(command)
    );
    let swaps = [
        ("      done:    review\n", "      done:    check\n".to_string()),
        (
            "    show: [last_message]           # when the change comes back: what the reviewer wrote\n",
            "    show: [last_message, command_output]   # when the change comes back: what the reviewer wrote, or what the check printed\n"
                .to_string(),
        ),
        ("  - id: review\n", format!("{step}  - id: review\n")),
    ];
    let mut out = text.to_string();
    for (from, to) in swaps {
        if out.matches(from).count() != 1 {
            return Err(no(
                500,
                format!("the example's text has no one line {from:?}"),
            ));
        }
        out = out.replacen(from, &to, 1);
    }
    Ok(out)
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
                    "id": e.id, "name": e.name, "about": e.about, "steps": steps, "takes_check": e.takes_check,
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
            Some(word) => Some(self.login_for_agents(org, word)?),
        };
        let mut text = renamed(e.workflow, e, id, name);
        // The person's check command, when one is given: a step that runs it before the review, so the reviewer
        // is shown its result. Only an example that has a build and a review step takes one.
        let check = body["check"].as_str().map(str::trim).unwrap_or("");
        if !check.is_empty() {
            if !e.takes_check {
                return Err(no(
                    400,
                    format!("the example {:?} takes no check command", e.id),
                ));
            }
            text = with_check(&text, check)?;
        }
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
    /// own login (no account); an account's id is that account, of its kind. Only one a task of the organization may
    /// choose now is taken: the agent every project runs, one `agent.kinds` offers, or the one a project of this
    /// organization runs by its own settings (not one of another organization's), so an example cannot widen what
    /// runs.
    fn login_for_agents(&self, org: &str, word: &str) -> R<(String, String)> {
        let now = self.agents();
        let offered = now.every.id == word
            || now.choices.keys().any(|(_, k)| k == word)
            || self.projects_in(org)?.iter().any(|p| {
                now.projects
                    .get(p["path"].as_str().unwrap_or(""))
                    .is_some_and(|a| a.id == word)
            });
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
            .ok_or_else(|| named_in_body(not_found("account", word)))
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
    fn the_examples_are_build_and_review_and_bug_review() {
        let offered: Vec<(&str, &str, bool)> = EXAMPLES
            .iter()
            .map(|e| (e.id, e.name, e.takes_check))
            .collect();
        assert_eq!(
            offered,
            [
                ("build-and-review", "Build and review", true),
                ("bug-review", "Bug review", false)
            ]
        );
        // Bug review: one agent, which only reads, and its list waits for the person.
        let e = example_of("bug-review").unwrap();
        let p = workflows::parse(e.id, e.workflow).unwrap();
        let agents: Vec<_> = p
            .workflow
            .steps
            .iter()
            .filter(|s| !s.agent.is_empty())
            .collect();
        assert_eq!(agents.len(), 1);
        let review = agents[0];
        assert_eq!(
            (
                review.agent.as_str(),
                review.prompt.as_str(),
                review.access.as_str()
            ),
            ("bug-reviewer", "prompts/bug-review.md", "read")
        );
        let to = review
            .outcomes
            .iter()
            .find(|(w, _)| w == "done")
            .map(|(_, to)| to.clone())
            .unwrap();
        let after = p.workflow.steps.iter().find(|s| s.id == to).unwrap();
        assert_eq!(
            after.category, "waiting",
            "the findings wait for the person"
        );
        let prompt = e.prompts[0].1;
        for said in [
            "remote",
            "How sure you are",
            "duplicate",
            "Do not file issues",
            "top 5",
            "Check every finding",
        ] {
            assert!(prompt.contains(said), "the prompt says {said:?}");
        }
        assert_eq!(
            with_check(e.workflow, "make test").unwrap_err().status,
            500,
            "it has no build to check"
        );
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
    fn a_check_command_becomes_a_step_between_build_and_review() {
        let e = &EXAMPLES[0];
        let t = with_check(e.workflow, r#"python3 -m unittest -k "a \\ b""#).unwrap();
        let p = workflows::parse(e.id, &t).unwrap_or_else(|w| panic!("{w:?}\n{t}"));
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let ids: Vec<&str> = p.workflow.steps.iter().map(|s| s.id.as_str()).collect();
        let at = |id: &str| ids.iter().position(|s| *s == id).unwrap();
        assert!(
            at("build") < at("check") && at("check") < at("review"),
            "{ids:?}"
        );
        let v = p.workflow.json();
        let step = |id: &str| {
            v["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(step("build")["outcomes"]["done"], "check");
        assert_eq!(step("check")["outcomes"]["ok"], "review");
        assert_eq!(step("check")["outcomes"]["failed"], "build");
        let enter = &step("check")["on"]["enter"];
        assert_eq!(
            enter[0]["run_command"]["run"],
            json!(["sh", "-c", r#"python3 -m unittest -k "a \\ b""#]),
            "{enter}"
        );
        assert_eq!(enter[1], "use_outcome");
        // The builder sent back by a failed check is shown what it printed; the reviewer was shown it already.
        assert!(words(&step("build")["show"]).contains(&"command_output".to_string()));
        assert!(words(&step("review")["show"]).contains(&"command_output".to_string()));
        // A copy keeps it.
        let r = renamed(&t, e, "copy", "Copy");
        assert!(workflows::parse("copy", &r).is_ok());
    }

    fn words(v: &Value) -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap().to_string())
            .collect()
    }

    /// Every step an item comes back to by the workflow's own moves (build, check, review: each an `active` step a
    /// loop goes through) says where it goes once it has been there `max_visits` times; one that did not would leave
    /// the item flagged where it stands.
    #[test]
    fn every_step_of_a_loop_in_the_example_with_a_check_names_its_on_cap() {
        let e = &EXAMPLES[0];
        for t in [
            e.workflow.to_string(),
            with_check(e.workflow, "make test").unwrap(),
        ] {
            let p = workflows::parse(e.id, &t).unwrap_or_else(|w| panic!("{w:?}\n{t}"));
            let ids: Vec<&str> = p.workflow.steps.iter().map(|s| s.id.as_str()).collect();
            let looping: Vec<_> = p
                .workflow
                .steps
                .iter()
                .filter(|s| s.category == "active")
                .collect();
            assert!(looping.len() >= 2, "{ids:?}");
            for s in looping {
                assert!(
                    ids.contains(&s.on_cap.as_str()),
                    "step {} names no on_cap a step has: {:?}",
                    s.id,
                    s.on_cap
                );
            }
        }
        let p = workflows::parse(e.id, &with_check(e.workflow, "make test").unwrap()).unwrap();
        let check = p.workflow.steps.iter().find(|s| s.id == "check").unwrap();
        let build = p.workflow.steps.iter().find(|s| s.id == "build").unwrap();
        assert_eq!(
            (check.max_visits, check.on_cap.as_str()),
            (build.max_visits, "needs-me")
        );
    }

    /// What the dialog takes as a check command, and the command the step runs is that text exactly: a tab a
    /// project's check command has is kept, as the shell would read it.
    #[test]
    fn a_check_command_with_a_tab_is_taken_as_it_is() {
        let e = &EXAMPLES[0];
        for good in [
            "make test",
            "make\ttest",
            "cargo test -- --nocapture\t# all",
            "echo \"a\\tb\"",
            "ünï\tcödé",
        ] {
            let t = with_check(e.workflow, good).unwrap_or_else(|r| panic!("{good:?}: {}", r.text));
            let p = workflows::parse(e.id, &t).unwrap_or_else(|w| panic!("{good:?}: {w:?}"));
            let v = p.workflow.json();
            let check = v["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == "check")
                .unwrap()
                .clone();
            assert_eq!(
                check["on"]["enter"][0]["run_command"]["run"],
                json!(["sh", "-c", good]),
                "{good:?}"
            );
        }
    }

    #[test]
    fn a_check_command_is_one_line() {
        let e = &EXAMPLES[0];
        for bad in ["make test\nrm -rf x", "a\rb", "\u{1b}[31m"] {
            assert_eq!(
                with_check(e.workflow, bad).unwrap_err().status,
                400,
                "{bad:?}"
            );
        }
        assert_eq!(
            with_check(e.workflow, &"x".repeat(MAX_CHECK + 1))
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn a_name_with_a_new_line_is_refused() {
        for name in ["Ship\nstart: other", "a\rb", "tab\there", "\u{1b}[31m"] {
            assert_eq!(name_ok(name).unwrap_err().status, 400, "{name:?}");
        }
        assert!(name_ok("Ship #2: the fix").is_ok());
    }
}
