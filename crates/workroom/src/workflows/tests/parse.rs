//! What the reader accepts, fills in, warns about and refuses.

use super::*;

#[test]
fn what_is_written_after_an_action_that_ends_its_list_is_said() {
    let text = PLAIN.replace(
        "    category: active\n",
        "    category: active\n    on:\n      enter: [start_agent, wait_for_person]\n      turn_end: [use_outcome]\n    outcomes:\n      ok: done\n",
    );
    let p = parse("plain", &text).unwrap();
    assert!(
        p.warnings
            .iter()
            .any(|w| w.step == "doing" && w.text.contains("end their list")),
        "{:?}",
        p.warnings
    );
    let fine = text.replace("[start_agent, wait_for_person]", "[start_agent]");
    assert!(parse("plain", &fine).unwrap().warnings.is_empty());
}

#[test]
fn a_schedule_may_name_the_step_its_items_are_made_in() {
    let head = "schema: 1\nid: daily\nname: Daily\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  \
                - id: work\n    name: Working\n    category: active\n  - id: check\n    name: Checking\n    category: active\n    \
                manual: false\n  - id: done\n    name: Done\n    category: done\n";
    let with = |step: &str| {
        format!("{head}schedules:\n  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n    step: {step}\n")
    };
    let w = parse("daily", &with("work")).unwrap().workflow;
    assert_eq!(w.schedules[0].step, "work");
    assert_eq!(w.json()["schedules"][0]["step"], "work");
    let plain = parse("daily", &with("todo").replace("    step: todo\n", ""))
        .unwrap()
        .workflow;
    assert!(plain.schedules[0].step.is_empty() && plain.json()["schedules"][0]["step"].is_null());
    for (step, said) in [
        ("nowhere", "names the step \"nowhere\", which is not there"),
        (
            "check",
            "only the workflow's own moves lead to (manual: false)",
        ),
        ("done", "a step that ends the work"),
        ("Not A Word", "must be"),
    ] {
        let got = refusal("daily", &with(step));
        assert!(got.contains(said), "{step}: {got}");
    }
}

#[test]
fn schedules_read_with_nothing_of_the_machine_in_them() {
    let head = "schema: 1\nid: daily\nname: Daily\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n";
    let text = format!(
        "{head}schedules:\n  - id: morning\n    cron: \"0 9 * * 1-5\"\n    tz: Europe/Berlin\n    title: Morning look\n    \
         prompt: Read the inbox.\n    project: letters\n    agent: builder\n    overlap: allow\n  - id: hourly\n    \
         cron: \"0 * * * *\"\n    title: Hourly\n    project: letters\n"
    );
    let w = parse("daily", &text).unwrap().workflow;
    assert_eq!(w.schedules.len(), 2);
    let (a, b) = (&w.schedules[0], &w.schedules[1]);
    assert_eq!(
        (
            a.id.as_str(),
            a.cron.as_str(),
            a.tz.as_str(),
            a.title.as_str(),
            a.prompt.as_str(),
            a.project.as_str(),
            a.agent.as_str(),
            a.overlap.as_str()
        ),
        (
            "morning",
            "0 9 * * 1-5",
            "Europe/Berlin",
            "Morning look",
            "Read the inbox.",
            "letters",
            "builder",
            "allow"
        )
    );
    assert_eq!(
        (
            b.tz.as_str(),
            b.prompt.as_str(),
            b.agent.as_str(),
            b.overlap.as_str()
        ),
        ("", "", "", "skip")
    );
    assert_eq!(w.json()["schedules"][1]["tz"], "UTC");
    // A workflow with none reads as it did before there were schedules: the same parsed form.
    let plain = parse("daily", head).unwrap().workflow;
    assert!(plain.schedules.is_empty() && plain.json().get("schedules").is_none());
    // One schedule with a key set to something else, or taken out (`-`), and whatever follows it.
    let one = |key: &str, value: &str, after: &str| {
        let lines: String = [
            ("id", "s"),
            ("cron", "\"0 9 * * *\""),
            ("title", "T"),
            ("project", "p"),
            (key, value),
        ]
        .iter()
        .enumerate()
        .filter(|(i, (k, v))| (*i == 4 || *k != key) && !k.is_empty() && *v != "-")
        .map(|(_, (k, v))| format!("    {k}: {v}\n"))
        .collect();
        refusal("daily", &format!("{head}schedules:\n  -\n{lines}{after}"))
    };
    assert_eq!(one("", "", ""), "(it was read)");
    for (key, value, after, said) in [
        ("project", "/srv/work/letter", "", "never a folder"),
        ("project", "../letter", "", "never a folder"),
        ("cron", "\"61 * * * *\"", "", "cron: minute"),
        ("cron", "\"@daily\"", "", "five fields"),
        ("tz", "/etc/passwd", "", "is not a time zone's name"),
        ("overlap", "queue", "", "overlap is skip or allow"),
        ("agent", "Not A Word", "", "agent \"Not A Word\" must be"),
        ("home", "/srv", "", "\"home\" is not a key a schedule has"),
        ("command", "[\"rm\"]", "", "is not a key a schedule has"),
        (
            "",
            "",
            "  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n",
            "the schedule id \"s\" is there twice",
        ),
        ("cron", "-", "", "a schedule needs a cron line"),
        ("title", "-", "", "a schedule needs a title"),
        ("project", "-", "", "a schedule needs a project"),
        ("id", "-", "", "a schedule needs an id"),
    ] {
        let got = one(key, value, after);
        assert!(got.contains(said), "{key}: {value}: {got}");
    }
    let many: String = (0..=MAX_SCHEDULES)
        .map(|i| format!("  - id: s{i}\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n"))
        .collect();
    let got = refusal("daily", &format!("{head}schedules:\n{many}"));
    assert!(
        got.contains("more than 20 schedules") || got.contains("too long a list"),
        "{got}"
    );
    assert!(
        refusal("daily", &format!("{head}schedules: daily\n")).contains("schedules must be a list")
    );
}

#[test]
fn a_plain_board_reads_with_what_it_leaves_out_filled_in() {
    let p = parse("plain", PLAIN).unwrap();
    assert_eq!(p.warnings, []);
    let w = p.workflow;
    assert_eq!((w.id.as_str(), w.start.as_str()), ("plain", "todo"));
    assert_eq!(w.steps.len(), 3);
    assert!(w
        .steps
        .iter()
        .all(|s| s.manual && s.max_visits == DEFAULT_MAX_VISITS));
    assert_eq!(w.edges(), []);
    assert!(w.step("done").unwrap().is_final() && !w.step("doing").unwrap().is_final());
    assert_eq!(w.steps[1].line, 9);
}

#[test]
fn a_step_says_what_its_agent_may_do_with_the_work() {
    let p = parse("plain", PLAIN).unwrap();
    assert!(
        p.workflow.steps.iter().all(|s| s.access == "write"),
        "a step that does not say changes the work, as before"
    );
    let text = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    access: read\n",
        1,
    );
    assert_ne!(text, PLAIN);
    let p = parse("plain", &text).unwrap();
    assert_eq!(p.warnings, []);
    assert_eq!(p.workflow.step("doing").unwrap().access, ACCESS_READ);
    let json = p.workflow.json();
    assert_eq!(json["steps"][1]["access"], "read");
    assert_eq!(json["steps"][0]["access"], "write");
}

#[test]
fn a_step_says_what_its_agent_is_shown() {
    let p = parse("plain", PLAIN).unwrap();
    assert!(
        p.workflow.steps.iter().all(|s| s.show.is_empty()),
        "a step that does not say is shown nothing more, as before"
    );
    let text = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    show: [last_message, diff, command_output]\n",
        1,
    );
    assert_ne!(text, PLAIN);
    let p = parse("plain", &text).unwrap();
    assert_eq!(p.warnings, []);
    let step = p.workflow.step("doing").unwrap();
    assert_eq!(step.show, ["last_message", "diff", "command_output"]);
    let json = p.workflow.json();
    assert_eq!(
        json["steps"][1]["show"],
        json!(["last_message", "diff", "command_output"])
    );
    assert_eq!(json["steps"][0]["show"], json!([]));
}

#[test]
fn every_trigger_and_action_reads_and_the_arrows_come_from_the_steps() {
    let p = parse("build-and-check", FULL).unwrap();
    assert_eq!(p.warnings, [], "{:?}", p.warnings);
    let w = p.workflow;
    let build = w.step("build").unwrap();
    assert_eq!(
        (
            build.agent.as_str(),
            build.prompt.as_str(),
            build.max_visits
        ),
        ("builder", "prompts/build.md", 4)
    );
    assert_eq!(build.on[0], ("enter".to_string(), vec![Action::StartAgent]));
    assert_eq!(
        w.step("check").unwrap().on[0].1,
        [
            Action::RunCommand {
                run: vec!["make".into(), "test".into()],
                timeout: 600
            },
            Action::UseOutcome
        ]
    );
    assert!(!w.step("check").unwrap().manual);
    match &w.step("split").unwrap().on[0].1[0] {
        Action::CreateItems(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(
                items[0].prompt,
                "Write the release notes.\nKeep them short.\n"
            );
            assert_eq!(items[0].workflow, "simple");
        }
        other => panic!("{other:?}"),
    }
    let edges: Vec<String> = w
        .edges()
        .iter()
        .map(|e| format!("{}-{}->{}:{}", e.from, e.word, e.to, e.kind))
        .collect();
    assert_eq!(
        edges,
        [
            "build-done->check:outcome",
            "build-blocked->needs-me:outcome",
            "build-->needs-me:on_cap",
            "check-ok->approve:outcome",
            "check-failed->build:outcome",
            "split-->approve:move_to",
            "approve-approve->finished:outcome",
            "approve-reject->build:outcome",
            "needs-me-retry->build:outcome",
            "needs-me-stop->dropped:outcome",
        ]
    );
    let drawn = w.edges_json();
    assert_eq!(drawn[4]["back"], true, "check -> build leads back");
    assert_eq!(drawn[0]["back"], false);
    // The board: by category in the fixed order, then as the file has them.
    let mut board: Vec<&Step> = w.steps.iter().collect();
    board.sort_by_key(|s| category_rank(&s.category));
    let board: Vec<&str> = board.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        board,
        ["todo", "build", "check", "split", "approve", "needs-me", "finished", "dropped"]
    );
    // As JSON an action is what the file writes.
    let v = w.json();
    assert_eq!(v["steps"][1]["on"]["enter"], json!(["start_agent"]));
    assert_eq!(
        v["steps"][2]["on"]["enter"][0],
        json!({"run_command": {"run": ["make", "test"], "timeout": 600}})
    );
    assert_eq!(v["steps"][4]["outcomes"]["reject"], "build");
}

#[test]
fn the_built_in_workflow_reads_as_a_file_and_follows_the_task() {
    let p = parse(BUILTIN, BUILTIN_TEXT).unwrap();
    assert_eq!(p.warnings, [], "{:?}", p.warnings);
    let w = builtin();
    let steps: Vec<(&str, &str)> = w
        .steps
        .iter()
        .map(|s| (s.id.as_str(), s.category.as_str()))
        .collect();
    assert_eq!(
        steps,
        [
            ("todo", "backlog"),
            ("doing", "active"),
            ("done", "done"),
            ("stopped", "stopped")
        ]
    );
    assert!(
        w.steps.iter().all(|s| !s.manual),
        "its steps follow the task"
    );
    // Every state a task has is a step of it: one never started is to do, a merged one done, a discarded one
    // stopped, and everything between doing.
    use crate::task_state::TaskState;
    for (state, step) in [
        (TaskState::New, "todo"),
        (TaskState::Working, "doing"),
        (TaskState::Idle, "doing"),
        (TaskState::Merged, "done"),
        (TaskState::Discarded, "stopped"),
    ] {
        assert_eq!(state.step(), step);
        assert!(w.step(state.step()).is_some());
    }
    assert_eq!(w.start, TaskState::New.step());
    assert_eq!(ledger::hex::sha256_hex(BUILTIN_TEXT).len(), 64);
}

#[test]
fn each_thing_that_is_wrong_refuses_the_file_and_says_where() {
    let with = |old: &str, new: &str| {
        assert!(FULL.contains(old), "{old}");
        FULL.replacen(old, new, 1)
    };
    let cases: Vec<(String, &str)> = vec![
        // A key that is not known, at each level.
        (
            with("start: todo", "start: todo\nsecrets: [KEY]"),
            "line 6: \"secrets\" is not a key a workflow has",
        ),
        (
            with("    agent: builder", "    agent: builder\n    model: big"),
            "step build: \"model\" is not a key a step has",
        ),
        (
            with(
                "    agent: builder",
                "    agent: builder\n    egress: example.com:443",
            ),
            "\"egress\" is not a key a step has",
        ),
        // What an agent may do with the work: the words Workroom has, and no other.
        (
            with(
                "    agent: builder",
                "    agent: builder\n    access: admin",
            ),
            "step build: access \"admin\" is not one of write, read",
        ),
        (
            with(
                "    agent: builder",
                "    agent: builder\n    access: [read]",
            ),
            "step build: access must be text",
        ),
        // What its agent is shown: the words Workroom has, each once.
        (
            with(
                "    agent: builder",
                "    agent: builder\n    show: [diff, secrets]",
            ),
            "step build: show \"secrets\" is not one of diff, last_message, command_output",
        ),
        (
            with(
                "    agent: builder",
                "    agent: builder\n    show: [diff, diff]",
            ),
            "step build: show has \"diff\" twice",
        ),
        (
            with("    agent: builder", "    agent: builder\n    show: diff"),
            "step build: show must be a list",
        ),
        (
            with("timeout: 600 }", "timeout: 600, shell: true }"),
            "\"shell\" is not a key run_command has",
        ),
        (
            with(
                "- title: Tell the others",
                "- title: Tell the others\n              agent: x",
            ),
            "\"agent\" is not a key an item of create_items has",
        ),
        (
            with("comment: [start_agent]", "push: [start_agent]"),
            "\"push\" is not a trigger",
        ),
        (
            with("comment: [start_agent]", "comment: [merge]"),
            "\"merge\" is not an action",
        ),
        (
            with("- move_to: approve", "- merge: now"),
            "\"merge\" is not an action",
        ),
        // A step that is named and not there.
        (
            with("start: todo", "start: nowhere"),
            "start names the step \"nowhere\", which is not there",
        ),
        (
            with("on_cap: needs-me", "on_cap: nowhere"),
            "step build: on_cap names the step \"nowhere\"",
        ),
        (
            with("done: check", "done: nowhere"),
            "the outcome done names the step \"nowhere\"",
        ),
        (
            with("- move_to: approve", "- move_to: nowhere"),
            "move_to in on.children_done names the step \"nowhere\"",
        ),
        // Ids and words.
        (
            with("  - id: check", "  - id: build"),
            "the step id \"build\" is there twice",
        ),
        (
            with("  - id: check", "  - id: Check"),
            "a step's id \"Check\" must be a lower-case letter",
        ),
        (
            with("  - id: check", "  - id: 2check"),
            "must be a lower-case letter",
        ),
        (
            with("      ok: approve", "      OK: approve"),
            "the outcome word \"OK\" must be",
        ),
        (
            with("      ok: approve", "      all_good: approve"),
            "the outcome word \"all_good\"",
        ),
        (
            with("category: waiting", "category: review"),
            "category \"review\" is not one of backlog, active, waiting, done, stopped",
        ),
        (
            with("category: waiting", "category: in_progress"),
            "is not one of",
        ),
        // Values of the wrong kind.
        (with("schema: 1", "schema: 2"), "schema must be 1"),
        (with("schema: 1", "schema: \"1\""), "schema must be 1"),
        (with("schema: 1\n", ""), "the file has no schema"),
        (
            with("name: Build and check", "name: 7"),
            "name must be text, not a number: put it in quotes",
        ),
        (with("name: Build and check\n", ""), "the file has no name"),
        (
            with("name: Build and check", "name: \"\""),
            "a workflow's name is empty",
        ),
        (
            with("    name: Building\n", ""),
            "step build: a step needs a name",
        ),
        (
            with("    name: Building", "    name: \"a\\nb\""),
            "name is one line of plain text",
        ),
        (
            with("    category: active\n    agent", "    agent"),
            "step build: a step needs a category",
        ),
        (
            with("max_visits: 4", "max_visits: 0"),
            "max_visits must be a whole number from 1 to 50",
        ),
        (with("max_visits: 4", "max_visits: 51"), "from 1 to 50"),
        (
            with("max_visits: 4", "max_visits: 2.5"),
            "max_visits must be a whole number",
        ),
        (
            with("max_visits: 4", "max_visits: many"),
            "max_visits must be a whole number",
        ),
        (
            with("manual: false", "manual: no"),
            "manual must be true or false",
        ),
        (
            with("agent: builder", "agent: The Builder"),
            "agent \"The Builder\" must be the id of a named agent",
        ),
        (
            with("agent: builder", "agent: ../other/agents/x"),
            "must be the id of a named agent",
        ),
        // A command is a list of words.
        (
            with("run: [\"make\", \"test\"]", "run: make test"),
            "run is a list of words, the program first",
        ),
        (
            with(
                "run_command: { run: [\"make\", \"test\"], timeout: 600 }",
                "run_command: make test",
            ),
            "run_command is a map",
        ),
        (
            with(
                "run_command: { run: [\"make\", \"test\"], timeout: 600 }",
                "run_command: [make, test]",
            ),
            "run_command is a map",
        ),
        (
            with("run: [\"make\", \"test\"]", "run: []"),
            "run must name a program",
        ),
        (
            with("run: [\"make\", \"test\"]", "run: [make, 3]"),
            "a word of run must be text, not a number",
        ),
        (
            with("run: [\"make\", \"test\"]", "run: [make, [a]]"),
            "a word of run must be text, not a list",
        ),
        (
            with("run: [\"make\", \"test\"], ", ""),
            "run_command needs run",
        ),
        (
            with("timeout: 600", "timeout: 0"),
            "timeout must be a whole number from 1 to 3600",
        ),
        (
            with("timeout: 600", "timeout: 99999"),
            "timeout must be a whole number",
        ),
        (
            with("enter: [start_agent]", "enter: start_agent"),
            "on.enter must be a list",
        ),
        (
            with("enter: [start_agent]", "enter: [{start_agent: true}]"),
            "start_agent takes no value",
        ),
        (
            with("enter: [start_agent]", "enter: [move_to]"),
            "move_to needs a value",
        ),
        (
            with(
                "enter: [start_agent]",
                "enter: [{move_to: check, use_outcome: x}]",
            ),
            "an action is one key",
        ),
        (
            with("- title: Tell the others", "- prompt: Tell the others"),
            "an item of create_items needs a title",
        ),
        (
            with("workflow: simple", "workflow: ../x"),
            "workflow \"../x\" must be",
        ),
        // A prompt stays inside the organization's folder.
        (
            with("prompts/build.md", "/etc/passwd"),
            "must be a path inside the organization's folder",
        ),
        (
            with("prompts/build.md", "../other/build.md"),
            "must stay inside the organization's folder",
        ),
        (
            with("prompts/build.md", "prompts/../../build.md"),
            "must stay inside",
        ),
        (
            with("prompts/build.md", "~/build.md"),
            "must be a path inside",
        ),
        (
            with("prompts/build.md", "prompts/.hidden.md"),
            "no hidden file",
        ),
        (
            with("prompts/build.md", "config.toml"),
            "must be a .md or .txt file",
        ),
        (
            with("prompts/build.md", "prompts\\\\build.md"),
            "must be a path inside",
        ),
        // The strict part of YAML.
        (
            with("category: backlog", "category: &c backlog"),
            "an anchor",
        ),
        (with("category: waiting", "category: *c"), "not YAML"),
        (with("name: Build and check", "name: !!str Build"), "a tag"),
        (format!("{FULL}---\nschema: 1\n"), "a second document"),
        (
            with("start: todo", "start: todo\nstart: build"),
            "the key \"start\" is there twice",
        ),
        (with("steps:", "steps: {}\nwas:"), "steps must be a list"),
        ("- a\n- b\n".to_string(), "a workflow file must be a map"),
        (String::new(), "a workflow file must be a map"),
        (
            format!("{FULL}#{}\n", "x".repeat(MAX_TEXT)),
            "longer than 64 KB",
        ),
    ];
    for (text, why) in &cases {
        let said = refusal("build-and-check", text);
        assert!(said.contains(why), "wanted {why:?}, got: {said}");
    }
    // The file's name is the id.
    assert!(refusal("other", FULL).contains("id is \"build-and-check\" and the file is other.yaml"));
    // Everything that is wrong is said at once, each with its line.
    let two = with("start: todo", "start: nowhere").replace("max_visits: 4", "max_visits: 0");
    let wrong = parse("build-and-check", &two).unwrap_err();
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert_eq!((wrong[0].line, wrong[1].line), (5, 17));
    assert_eq!(wrong[1].step, "build");
    assert!(first(&wrong).ends_with("(and 1 more)"));
}

/// A made-up value that has the shape of a key (a long run of letters and digits) and of no real vendor's, so
/// that no scanner reads this file as holding one.
fn made_up_key() -> String {
    "k3".repeat(21)
}

#[test]
fn a_text_that_looks_like_a_key_refuses_the_file_and_names_the_line() {
    let key = made_up_key();
    assert!(agent::mcp::looks_like_key(&key));
    let with = |old: &str, new: String| {
        assert!(FULL.contains(old), "{old}");
        FULL.replacen(old, &new, 1)
    };
    for text in [
        // A word of a command.
        with(
            "run: [\"make\", \"test\"]",
            format!("run: [\"make\", \"test\", \"{key}\"]"),
        ),
        // A step's name.
        with("    name: Checking", format!("    name: Check {key}")),
        // A comment, which the reader never sees at all.
        with("steps:\n", format!("steps:\n  # {key}\n")),
    ] {
        let line = text.lines().position(|l| l.contains(key.as_str())).unwrap() + 1;
        let said = refusal("build-and-check", &text);
        assert!(said.contains(&format!("line {line}:")), "{said}");
        assert!(said.contains("looks like a key"), "{said}");
        assert!(
            !said.contains(key.as_str()),
            "the value is said back: {said}"
        );
    }
}

#[test]
fn a_workflow_that_says_the_word_basic_is_read_and_a_key_in_it_is_not() {
    // A `Basic` or `Bearer` word is a secret in a tool's environment, but a workflow file holds prose of its
    // own: "about: A basic board" and a comment saying so are not a key.
    for text in [
        FULL.replace(
            "about: Builds, runs the tests, then asks me",
            "about: A basic board, with a bearer of news",
        ),
        FULL.replace("steps:\n", "steps:\n  # basic checks\n"),
    ] {
        let read = parse("build-and-check", &text);
        assert!(read.is_ok(), "{:?}", read.unwrap_err());
    }
    // A key is still refused, whatever the word beside it.
    let text = FULL.replace(
        "about: Builds, runs the tests, then asks me",
        &format!("about: a basic board, {}", made_up_key()),
    );
    assert!(refusal("build-and-check", &text).contains("looks like a key"));
}

#[test]
fn the_examples_of_the_documents_hold_nothing_that_looks_like_a_key() {
    let example = include_str!("../../../../../docs/examples/workflows/build-and-review.yaml");
    assert!(
        secret_lines(example).is_empty(),
        "{:?}",
        secret_lines(example)
    );
    let read = parse("build-and-review", example);
    assert!(read.is_ok(), "{:?}", read.unwrap_err());

    let doc = include_str!("../../../../../docs/workflows.md");
    let mut found = 0;
    for block in doc.split("```yaml\n").skip(1) {
        let text = block.split("```").next().unwrap();
        if !text.starts_with("schema: 1") {
            continue;
        }
        assert!(
            secret_lines(text).is_empty(),
            "a key looks like it is in a printed example"
        );
        found += 1;
    }
    assert!(found >= 2, "the examples of docs/workflows.md");
    assert!(secret_lines(BUILTIN_TEXT).is_empty());
}

#[test]
fn a_workflow_no_item_can_end_in_is_read_with_a_warning() {
    let open = PLAIN.replace("category: done", "category: waiting");
    let p = parse("plain", &open).unwrap();
    assert!(
        p.warnings[0].text.contains("never ends"),
        "{:?}",
        p.warnings
    );
    // A final step no arrow leads to, where a person may not put an item either.
    let shut = PLAIN.replace("category: done", "category: done\n    manual: false");
    let p = parse("plain", &shut).unwrap();
    assert_eq!(p.warnings.len(), 2, "{:?}", p.warnings);
    assert!(p.warnings[1].text.contains("nothing leads here") && p.warnings[1].step == "done");
    // An arrow reaches it.
    let led = shut.replace(
        "category: active",
        "category: active\n    outcomes: {ok: done}",
    );
    assert_eq!(parse("plain", &led).unwrap().warnings, []);
    let asked = PLAIN.replace(
        "category: active",
        "category: active\n    on: {turn_end: [use_outcome, {run_command: {run: [echo, \"{{item.title}}\"]}}]}",
    );
    let p = parse("plain", &asked).unwrap();
    let texts: Vec<&str> = p.warnings.iter().map(|w| w.text.as_str()).collect();
    assert!(
        texts[0].contains("no outcomes") && texts[1].contains("nothing is filled into"),
        "{texts:?}"
    );
    // A command that does not say how long it may run gets the default.
    assert_eq!(
        p.workflow.steps[1].on[0].1[1],
        Action::RunCommand {
            run: vec!["echo".into(), "{{item.title}}".into()],
            timeout: DEFAULT_TIMEOUT
        }
    );
}

#[test]
fn a_step_with_an_agent_that_nothing_starts_is_read_with_a_warning() {
    // What the graph editor wrote before: an agent on a step, arrows out of it, and no `on`.
    let idle = PLAIN.replace(
        "category: active",
        "category: active\n    agent: planner\n    outcomes:\n      next: done",
    );
    let p = parse("plain", &idle).unwrap();
    assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
    assert_eq!(p.warnings[0].step, "doing");
    assert!(
        p.warnings[0].text.contains("names the agent planner")
            && p.warnings[0].text.contains("nothing here starts it"),
        "{:?}",
        p.warnings
    );
    // A prompt with no agent is told by start_agent alone, too.
    let told = PLAIN.replace(
        "category: active",
        "category: active\n    prompt: prompts/doing.md",
    );
    let p = parse("plain", &told).unwrap();
    assert!(
        p.warnings.len() == 1 && p.warnings[0].text.contains("names a prompt"),
        "{:?}",
        p.warnings
    );
    // A start under any trigger is a start: on entering, or when the person writes.
    for on in ["enter: [start_agent]", "comment: [start_agent]"] {
        let started = idle.replace(
            "    outcomes:",
            &format!("    on:\n      {on}\n      turn_end: [use_outcome]\n    outcomes:"),
        );
        assert_eq!(parse("plain", &started).unwrap().warnings, [], "{on}");
    }
    // A final step's agent starts nothing anyway: no word about it.
    let last = PLAIN.replace("category: done", "category: done\n    agent: planner");
    assert_eq!(parse("plain", &last).unwrap().warnings, []);
}

#[test]
fn the_published_schema_names_the_same_words_as_the_reader() {
    let schema: Value =
        serde_json::from_str(include_str!("../../../../../docs/workflow.schema.json")).unwrap();
    let words = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let keys = |v: &Value| -> Vec<String> {
        v.as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    let sorted = |list: &[&str]| {
        let mut v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
        v.sort();
        v
    };
    assert_eq!(schema["properties"]["schema"]["const"], SCHEMA);
    assert_eq!(keys(&schema["properties"]), sorted(&KEYS));
    assert_eq!(schema["additionalProperties"], false);
    let step = &schema["$defs"]["step"];
    assert_eq!(keys(&step["properties"]), sorted(&STEP_KEYS));
    assert_eq!(step["additionalProperties"], false);
    assert_eq!(words(&step["properties"]["category"]["enum"]), CATEGORIES);
    assert_eq!(words(&step["properties"]["access"]["enum"]), ACCESS);
    assert_eq!(step["properties"]["access"]["default"], ACCESS[0]);
    assert_eq!(words(&step["properties"]["show"]["items"]["enum"]), SHOWS);
    assert_eq!(step["properties"]["show"]["uniqueItems"], true);
    assert_eq!(
        keys(&step["properties"]["on"]["properties"]),
        sorted(&TRIGGERS)
    );
    assert_eq!(step["properties"]["max_visits"]["maximum"], MAX_VISITS);
    assert_eq!(
        step["properties"]["max_visits"]["default"],
        DEFAULT_MAX_VISITS
    );
    let schedule = &schema["$defs"]["schedule"];
    assert_eq!(keys(&schedule["properties"]), sorted(&SCHEDULE_KEYS));
    assert_eq!(schedule["additionalProperties"], false);
    assert_eq!(words(&schedule["properties"]["overlap"]["enum"]), OVERLAPS);
    assert_eq!(schema["properties"]["schedules"]["maxItems"], MAX_SCHEDULES);
    let action = &schema["$defs"]["action"]["oneOf"];
    assert_eq!(words(&action[0]["enum"]), PLAIN_ACTIONS);
    let valued: Vec<String> = (1..=3)
        .flat_map(|i| keys(&action[i]["properties"]))
        .collect();
    assert_eq!(valued, VALUE_ACTIONS);
    let run = &action[2]["properties"]["run_command"];
    assert_eq!(run["properties"]["timeout"]["maximum"], MAX_TIMEOUT);
    assert_eq!(run["properties"]["run"]["type"], "array");
    // The two examples of docs/workflows.md are read by this reader as they are printed there.
    let doc = include_str!("../../../../../docs/workflows.md");
    let mut found = 0;
    for block in doc.split("```yaml\n").skip(1) {
        let text = block.split("```").next().unwrap();
        if !text.starts_with("schema: 1") {
            continue;
        }
        let id = text.lines().find_map(|l| l.strip_prefix("id: ")).unwrap();
        let p = parse(id, text).unwrap_or_else(|w| panic!("{id}: {w:?}"));
        assert_eq!(p.warnings, [], "{id}");
        found += 1;
    }
    assert!(found >= 2, "the examples of docs/workflows.md");
    assert!(
        doc.contains(BUILTIN_TEXT.trim_end()),
        "docs/workflows.md prints the built-in workflow as it is"
    );
}
