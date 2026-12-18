//! What the text says: the program, its sign-in, the rules, the projects, the agents and accounts offered.

use super::*;

#[test]
fn the_text_names_what_is_true_here() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let text = one_line(&facts());
    assert!(text.contains("/usr/local/bin/claude"), "{text}");
    assert!(
        text.contains("Connect to api.anthropic.com, and nowhere else"),
        "{text}"
    );
    assert!(
        text.contains("Network: api.anthropic.com:443."),
        "the port is in the details: {text}"
    );
    assert!(text.contains("nobody has yet tested that"), "{text}");
    assert!(text.contains("/srv/me/.claude/.credentials.json"), "{text}");
    assert!(text.contains("not a virtual machine"), "{text}");
    assert!(
        !text.contains("no password yet"),
        "the page has a password now: {text}"
    );
    let mut f = facts();
    f.network.clear();
    assert!(one_line(&f).contains("no network at all"));
    f.tools.push("/opt/node".into());
    assert!(render(&f).contains("/opt/node"));
    // The page reads the same text: a summary, and the details it rests on.
    let t = super::text(&facts());
    for key in [
        "intro",
        "can",
        "cannot",
        "rules",
        "rules_note",
        "good_to_know",
        "details",
    ] {
        assert!(!t[key].is_null(), "{key} is in the text");
    }
    assert!(
        t["projects"].is_null(),
        "no project has settings of its own"
    );
    let summary = [&t["can"], &t["cannot"], &t["good_to_know"]]
        .map(|v| v.to_string())
        .join(" ");
    assert!(
        !summary.contains("/srv/"),
        "paths stay in the details: {summary}"
    );
}

/// No sign-in file is shown: either the settings say none, which is what a person asked for, or none was found,
/// which reads as something being wrong. The text says the two apart.
#[test]
fn no_sign_in_says_which_of_the_two_it_is() {
    let said = |sign_in_none: bool| {
        let mut f = facts();
        f.sign_in = None;
        f.sign_in_none = sign_in_none;
        let t = text(&f);
        let row = t["details"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["label"] == "Sign-in file shown to agents")
            .unwrap_or_else(|| panic!("no sign-in row in {}", t["details"]));
        (
            row["items"][0].as_str().unwrap().to_string(),
            t["good_to_know"].to_string(),
        )
    };
    let (row, good) = said(true);
    assert_eq!(row, "none: your settings say none (agent.login_file)");
    assert!(
        good.contains("because your settings say none (agent.login_file)"),
        "{good}"
    );
    let (row, good) = said(false);
    assert_eq!(row, "none found");
    assert!(
        good.contains("none was found, or your settings say none"),
        "{good}"
    );
    // A file that is there names it, whichever the settings say.
    let mut f = facts();
    f.sign_in_none = true;
    let t = text(&f);
    assert!(t["details"]
        .to_string()
        .contains("/srv/me/.claude/.credentials.json"));
}

#[test]
fn another_agent_is_named_with_its_account_and_what_its_commands_can_reach() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut f = facts();
    f.kind = AgentKind::Copilot;
    f.program = "/usr/local/bin/copilot".into();
    f.sign_in = Some("/srv/me/.copilot/config.json".into());
    let text = one_line(&f);
    assert!(
        text.contains("Run GitHub Copilot CLI with your sign-in"),
        "{text}"
    );
    assert!(text.contains("your GitHub Copilot plan"), "{text}");
    assert!(
        text.contains("Reach the same places from a command they run"),
        "{text}"
    );
    assert!(!text.contains("Reach the network from a command"), "{text}");
    assert!(
        text.contains("takes the file out of the sandbox before the agent gets your prompt"),
        "{text}"
    );
    assert!(text.contains("over the Agent Client Protocol"), "{text}");
    assert!(text.contains("/etc/ssl/certs"), "{text}");
    assert!(!text.contains("Claude"), "{text}");
    assert_ne!(hash(&f), hash(&facts()), "another agent is another text");
}

#[test]
fn the_program_is_named_as_found_and_the_sign_in_only_when_it_is_there() {
    let dir = scratch("facts");
    let login = dir.join("credentials.json");
    let mut agent = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/opt/claude/versions/2.1.300".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: Some(login.clone()),
        egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: agent::rules::Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let before = Facts::of(&agent, &dir);
    assert_eq!(before.program, "/usr/local/bin/claude");
    assert_eq!(
        before.sign_in, None,
        "a sign-in file that is not there is not shown"
    );
    agent.program = "/opt/claude/versions/2.1.301".into();
    assert_eq!(
        hash(&Facts::of(&agent, &dir)),
        hash(&before),
        "an update does not ask again"
    );
    std::fs::write(&login, "{}").unwrap();
    let now = Facts::of(&agent, &dir);
    assert_eq!(now.sign_in.as_deref(), login.to_str());
    assert_ne!(hash(&now), hash(&before));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_text_says_the_persons_rules_and_a_change_of_them_asks_again() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let text = one_line(&facts());
    for rule in [
        "Change files: Asks you first",
        "Run commands: Asks you first",
        "Use other tools, such as fetching a web page: Asks you first",
        "Run commands that only read files, such as ls, cat or grep: Goes ahead",
        "Finish a task: Only when you press Finish",
    ] {
        assert!(text.contains(rule), "{rule}: {text}");
    }
    assert_eq!(text.matches("Goes ahead").count(), 1, "{text}");
    let mut asks = facts();
    asks.rules = rules_facts(&Rules {
        read_commands: false,
        ..Rules::default()
    });
    assert!(
        one_line(&asks).contains("such as ls, cat or grep: Asks you first"),
        "{}",
        one_line(&asks)
    );
    assert_ne!(hash(&asks), hash(&facts()));
    assert!(
        text.contains("you can let it change files without asking"),
        "{text}"
    );
    let mut f = facts();
    f.rules = rules_facts(&Rules {
        edits: agent::rules::Answer::Allow,
        commands: agent::rules::Answer::Deny,
        ..Rules::default()
    });
    let text = one_line(&f);
    assert!(text.contains("Change files: Goes ahead"), "{text}");
    assert!(text.contains("Run commands: Refused"), "{text}");
    assert!(
        !text.contains("only read files"),
        "refused commands are refused, reading or not: {text}"
    );
    assert!(
        text.contains("Finish a task: Only when you press Finish"),
        "{text}"
    );
    assert!(
        !text.contains("you can let it change files without asking"),
        "{text}"
    );
    let rows = &super::text(&f)["rules"];
    assert_eq!(rows[0]["tone"], "ok");
    assert_eq!(rows[1]["tone"], "no");
    assert_ne!(hash(&f), hash(&facts()));
}

#[test]
fn a_project_with_settings_of_its_own_is_named_with_them_and_none_reads_as_before() {
    // A text with no such project does not mention them, and its hash moves only with VERSION.
    assert_eq!(hash(&facts()), TEXT_OF_THIS_VERSION);
    assert!(!render(&facts()).contains("own settings"));
    let mut game = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/usr/local/bin/claude".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: None,
        egress: vec![
            ("api.anthropic.com".into(), 443),
            ("apis.roblox.com".into(), 443),
        ],
        extra_ro: vec![],
        tools: vec!["/opt/rokit".into()],
        user_home: None,
        rules: Rules {
            commands: agent::rules::Answer::Allow,
            ..Rules::default()
        },
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let own = || {
        BTreeMap::from([(
            "/srv/game".to_string(),
            ["agent.egress", "agent.tools", "rules.commands"]
                .iter()
                .map(|k| (*k, String::new()))
                .collect::<Vec<_>>(),
        )])
    };
    let agents = BTreeMap::from([("/srv/game".to_string(), game.clone())]);
    let f = facts().with_projects(&agents, &own());
    let text = render(&f).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        text.contains("Projects with their own settings * game has settings of its own, in place of the ones above.")
            && text.contains(
                "Project game: /srv/game; connects only to api.anthropic.com:443, apis.roblox.com:443; tool folders, \
                 read-only: /opt/rokit; running commands: allow."
            ),
        "{text}"
    );
    assert!(
        !text.contains("changing files: ask"),
        "only what the project sets is named: {text}"
    );
    assert_ne!(hash(&f), hash(&facts()));
    game.egress.pop();
    let narrower =
        facts().with_projects(&BTreeMap::from([("/srv/game".to_string(), game)]), &own());
    assert_ne!(
        hash(&narrower),
        hash(&f),
        "a change of a project's settings asks again"
    );
    let last = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&facts()),
        version: VERSION,
        facts: {
            // As an acceptance from before projects had settings wrote its facts.
            let mut v = facts().to_json();
            v.as_object_mut().unwrap().remove("projects");
            v
        },
    };
    let s = status_of(Some(&last), &f);
    assert_eq!(s["accepted"], false);
    assert_eq!(s["changed"], json!(["the settings of a project"]));
    assert_eq!(status_of(Some(&last), &facts())["accepted"], true);
}

#[test]
fn words_given_to_start_an_acp_agent_are_accepted_with_it() {
    let agent = |args: &[&str]| AgentEntry {
        id: "antigravity".into(),
        kind: AgentKind::Antigravity,
        args: args.iter().map(|a| a.to_string()).collect(),
        program: "/usr/local/bin/agy".into(),
        program_named: "/usr/local/bin/agy".into(),
        login_file: None,
        egress: vec![("aicode.googleapis.com".into(), 443)],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let usual: Vec<&str> = AgentKind::Antigravity.acp_args().to_vec();
    let mut changed = usual.clone();
    changed.retain(|w| *w != "--sandbox");
    changed.push("--yolo");
    let data = Path::new("/srv/workroom");
    let (plain, given) = (
        Facts::of(&agent(&usual), data),
        Facts::of(&agent(&changed), data),
    );
    // Words of the person's own (`agent.args`) can take away the program's own sandbox or its questions: they are
    // part of what is accepted, and said.
    assert!(
        !covers(&plain.to_json(), &given),
        "words given since ask again"
    );
    assert_ne!(hash(&plain), hash(&given));
    let text = render(&given)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("--yolo"), "{text}");
    let mut other = changed.clone();
    other.push("--more");
    assert!(
        !covers(&given.to_json(), &Facts::of(&agent(&other), data)),
        "other words ask again"
    );
    assert!(covers(&given.to_json(), &given));
    // Going back to Workroom's own words asks nothing, and an acceptance from before the words were kept holds
    // for them, not for words of the person's.
    assert!(covers(&given.to_json(), &plain));
    let mut older = plain.to_json();
    older.as_object_mut().unwrap().remove("args");
    assert!(covers(&older, &plain) && !covers(&older, &given));
    // A task's other agent too.
    let choices = |args: &[&str]| {
        BTreeMap::from([(("".to_string(), "antigravity".to_string()), agent(args))])
    };
    let (a, b) = (
        facts().with_choices(&choices(&usual)),
        facts().with_choices(&choices(&changed)),
    );
    assert!(!covers(&a.to_json(), &b));
}

#[test]
fn another_agent_offered_for_a_task_is_named_with_its_reach_and_asks_again() {
    let copilot = AgentEntry {
        id: "copilot".into(),
        kind: AgentKind::Copilot,
        args: AgentKind::Copilot
            .acp_args()
            .iter()
            .map(|s| s.to_string())
            .collect(),
        program: "/usr/local/bin/copilot".into(),
        program_named: "/usr/local/bin/copilot".into(),
        login_file: None,
        egress: vec![("api.githubcopilot.com".into(), 443)],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let choices = BTreeMap::from([
        (("".to_string(), "copilot".to_string()), copilot.clone()),
        (
            ("/srv/game".to_string(), "copilot".to_string()),
            copilot.clone(),
        ),
    ]);
    let f = facts().with_choices(&choices);
    // A second login of the same program is a line of its own, named by its account, so offering it asks again.
    let mut with_account = choices.clone();
    with_account.insert(
        ("".to_string(), "team".to_string()),
        AgentEntry {
            id: "team".into(),
            ..copilot
        },
    );
    let g = facts().with_choices(&with_account);
    assert!(
        g.choices
            .iter()
            .any(|l| l.starts_with("GitHub Copilot CLI, account team: ")),
        "{:?}",
        g.choices
    );
    assert!(covers(&f.to_json(), &f) && !covers(&f.to_json(), &g));
    let text = render(&f).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        text.contains("Run GitHub Copilot CLI instead, in a task you choose it for")
            && text.contains(
                "Also offered for a task: GitHub Copilot CLI: /usr/local/bin/copilot; no sign-in file; connects \
                 only to api.githubcopilot.com:443"
            )
            && text.contains("Also offered for a task: GitHub Copilot CLI in /srv/game:"),
        "{text}"
    );
    assert_ne!(
        hash(&f),
        hash(&facts()),
        "a task that can run another program, with its own places, asks again"
    );
    let last = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&facts()),
        version: VERSION,
        facts: {
            // As an acceptance from before tasks could choose their agent wrote its facts.
            let mut v = facts().to_json();
            v.as_object_mut().unwrap().remove("choices");
            v
        },
    };
    let s = status_of(Some(&last), &f);
    assert_eq!(s["accepted"], false);
    assert_eq!(s["changed"], json!(["the other agents a task can run"]));
    assert_eq!(
        status_of(Some(&last), &facts())["accepted"],
        true,
        "with none offered, an earlier acceptance still holds"
    );
    // Settings are read again while Workroom runs: a change that only takes away needs no new acceptance, one that
    // adds an agent a task may choose does.
    assert!(
        !covers(&facts().to_json(), &f),
        "a new agent a task may choose asks again"
    );
    assert!(
        covers(&f.to_json(), &facts()),
        "taking one away needs nothing"
    );
    assert!(covers(&f.to_json(), &f));
}

/// The setup of a real run: the default account has no sign-in and no network, and the one account a task
/// runs as is a model server of the person's own. The text follows the accounts that are there.
#[test]
fn a_hermes_install_shown_from_other_folders_asks_again() {
    let install = |env: &str| agent::hermes::Install {
        root: "/srv/me/.hermes/hermes-agent".into(),
        python: format!("{env}/bin/python").into(),
        folders: vec![
            "/srv/me/.hermes/hermes-agent".into(),
            env.into(),
            "/srv/me/.hermes/tools/python-3.14".into(),
        ],
        home: "/srv/me".into(),
        private: vec![],
    };
    let hermes = |env: &str| AgentEntry {
        id: "local".into(),
        kind: AgentKind::Hermes,
        args: vec![],
        program: "/srv/me/.local/bin/hermes".into(),
        program_named: "/srv/me/.local/bin/hermes".into(),
        login_file: None,
        egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: Some(install(env)),
    };
    let with = |env: &str| {
        facts().with_choices(&BTreeMap::from([(
            (String::new(), "local".to_string()),
            hermes(env),
        )]))
    };
    let before = with("/srv/me/.hermes/installs/k/environments/e1/venv");
    let last = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&before),
        version: VERSION,
        facts: before.to_json(),
    };
    assert!(before.choices[0].contains("its install shown read-only: /srv/me/.hermes/hermes-agent, /srv/me/.hermes/installs/k/environments/e1/venv"));
    assert!(accepts(
        Some(&last),
        &with("/srv/me/.hermes/installs/k/environments/e1/venv")
    ));
    // After `hermes update` made another environment: another folder is shown, and it is asked again.
    assert!(!accepts(
        Some(&last),
        &with("/srv/me/.hermes/installs/k/environments/e2/venv")
    ));
}

#[test]
fn the_text_follows_the_accounts_offered_and_names_no_sign_in_that_is_not_there() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let entry =
        |id: &str, login: Option<PathBuf>, server: Option<agent::server::ModelServer>| AgentEntry {
            id: id.into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: login,
            egress: vec![("api.anthropic.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server,
            mcp: vec![],
            hermes: None,
        };
    let server = |key: Option<&str>| agent::server::ModelServer {
        scheme: if key.is_some() {
            agent::server::Scheme::Https
        } else {
            agent::server::Scheme::Http
        },
        host: if key.is_some() {
            "gateway.example".into()
        } else {
            "127.0.0.1".into()
        },
        port: if key.is_some() { 443 } else { 8080 },
        model: "qwen".into(),
        key: key.map(|h| agent::server::KeyHeader {
            api: None,
            header: h.into(),
        }),
        context_tokens: None,
    };
    let local = entry("local", None, Some(server(None)));
    let mut f = facts();
    f.sign_in = None;
    f.network.clear();
    let none = one_line(&f);
    assert!(
        none.contains(
            "Use the network: they have no network at all, so they can't reach their model either"
        ) && none.contains(
            "Use a sign-in of yours on Claude Code's default account: none is shown to them"
        ) && none.contains("with no sign-in shown to it"),
        "with no other account the text says there is no way to a model: {none}"
    );
    let f = f.with_choices(&BTreeMap::from([(
        ("".to_string(), "local".to_string()),
        local.clone(),
    )]));
    let text = one_line(&f);
    for wrong in [
        "Use your Claude sign-in",
        "your Claude plan",
        "can't reach their model",
        "with your sign-in",
        "signed in as you",
    ] {
        assert!(!text.contains(wrong), "{wrong:?} is not true here: {text}");
    }
    assert!(
        text.contains("Run Claude Code, account local instead, in a task you choose it for, on a model server of your own: with no sign-in and no key")
            && text.contains("Use the network on Claude Code's default account: it has none.")
            && text.contains("connects only to your own model server http://127.0.0.1:8080 (model qwen)"),
        "{text}"
    );
    // Each way to a model is said as what it is: a sign-in, a key, a server of the person's own.
    let dir = scratch("ways");
    let login = dir.join("credentials.json");
    std::fs::write(&login, "{}").unwrap();
    let all = facts().with_choices(&BTreeMap::from([
        (("".to_string(), "local".to_string()), local),
        (
            ("".to_string(), "gate".to_string()),
            entry("gate", None, Some(server(Some("x-api-key")))),
        ),
        (
            ("".to_string(), "work".to_string()),
            entry("work", Some(login), None),
        ),
        (
            ("".to_string(), "lost".to_string()),
            entry("lost", Some(dir.join("gone.json")), None),
        ),
    ]));
    let text = one_line(&all);
    assert!(
        text.contains("Use your Claude sign-in: their work counts against your Claude plan or API account")
            && text.contains("Run Claude Code, account work instead, in a task you choose it for: with your sign-in")
            && text.contains("Run Claude Code, account lost instead, in a task you choose it for: no sign-in file was found for it")
            && text.contains("Run Claude Code, account local instead, in a task you choose it for, on a model server of your own")
            && text.contains("Run Claude Code, account gate instead, in a task you choose it for, with an API key you stored: their work is billed to that key's account"),
        "{text}"
    );
    // An account the person named is said by its name, with its program; the details keep its id, and the name
    // is no fact of what agents can do: an acceptance of the text without it still holds.
    let named = all.clone().with_names(&[agent::accounts::Account {
        id: "local".into(),
        kind: AgentKind::Claude,
        label: "Qwen 4 on this machine".into(),
        login_dir: None,
        program: None,
        server: None,
        acp: Default::default(),
    }]);
    let text = one_line(&named);
    assert!(
        text.contains("Run Qwen 4 on this machine (Claude Code) instead, in a task you choose it for, on a model server of your own")
            && !text.contains("Run Claude Code, account local instead")
            && text.contains("Claude Code, account local: "),
        "{text}"
    );
    let last = Last {
        action: "consent.accept".into(),
        version: VERSION,
        hash: hash(&all),
        facts: all.to_json(),
        ts: 1,
    };
    assert!(
        accepts(Some(&last), &named),
        "a new name for an account asks nothing again"
    );
    // Labels need not be unique: accounts of one label are each said, told apart by their ids, and one with the
    // label of the account new work runs as is still said, as what it is (a key's billing too).
    let work = |id: &str| agent::accounts::Account {
        id: id.into(),
        kind: AgentKind::Claude,
        label: "Work".into(),
        login_dir: None,
        program: None,
        server: None,
        acp: Default::default(),
    };
    let mut same =
        all.clone()
            .with_names(&[work("local"), work("gate"), work("work"), work("lost")]);
    same.new_work = same
        .choices
        .iter()
        .find(|l| l.contains("account local:"))
        .cloned();
    let text = one_line(&same);
    assert!(
        text.contains("Run Work (Claude Code, account local) for new work")
            && text.contains("Run Work (Claude Code, account gate) instead, in a task you choose it for, with an API key you stored: their work is billed to that key's account")
            && text.contains("Run Work (Claude Code, account work) instead, in a task you choose it for: with your sign-in")
            && text.contains("Run Work (Claude Code, account lost) instead, in a task you choose it for: no sign-in file was found for it"),
        "{text}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// New work that runs as a model server of the person's own (`agent.default`) is said as that, first, with the one
/// place it reaches: not as an account "you choose for a task", and the program's own network list is said as
/// that account's. It is what the text says, not what agents can reach, so picking it asks nothing again.
#[test]
fn new_work_on_another_account_is_said_first_with_its_place_and_asks_nothing_again() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut local = AgentEntry {
        id: "local".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/usr/local/bin/claude".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: None,
        egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    local = local
        .with_server(agent::server::ModelServer::parse("http://127.0.0.1:8010", "qwen").unwrap());
    assert_eq!(local.reaches(), ["127.0.0.1:8010"]);
    let offered = facts().with_choices(&BTreeMap::from([(
        ("".to_string(), "local".to_string()),
        local.clone(),
    )]));
    let mut runs_local = offered.clone();
    runs_local.new_work = Some(choice_line("", &local));
    let before = one_line(&offered);
    let text = one_line(&runs_local);
    assert!(
        before.contains("account local instead, in a task you choose it for")
            && !before.contains("for new work")
            && !before.contains("when a task runs as"),
        "{before}"
    );
    assert!(
        text.contains(
            "Run Claude Code, account local for new work, which is any task, quick chat or item that names no \
             other agent: on a model server of your own, with no sign-in and no key, connecting to \
             http://127.0.0.1:8010 and nowhere else"
        ) && text.contains(
            "Connect to api.anthropic.com, and nowhere else when a task runs as Claude Code's default account, \
             which you choose for it"
        ) && text.contains(
            "Use your Claude sign-in when a task runs as Claude Code's default account, which you choose for it"
        ) && text.contains("New work runs as: Claude Code, account local:"),
        "{text}"
    );
    assert!(
        !text.contains("account local instead")
            && !text.contains("Also offered for a task: Claude Code, account local"),
        "what new work runs as is not said as a choice for a task: {text}"
    );
    // The first line after the copy is what new work runs as.
    let can = super::text(&runs_local)["can"].clone();
    assert!(
        can[1]
            .as_str()
            .unwrap()
            .starts_with("Run Claude Code, account local for new work"),
        "{can}"
    );
    // The picture draws the same: new work reaches the server alone, and the program's own account its list.
    let drawn = super::text(&runs_local)["picture"].clone();
    assert_eq!(
        drawn,
        json!({"new_work": {"name": "Claude Code, account local", "places": ["127.0.0.1:8010"]},
            "others": [{"name": "Claude Code", "places": ["api.anthropic.com:443"]}]}),
        "{drawn}"
    );
    assert_eq!(
        super::text(&offered)["picture"],
        json!({"new_work": {"name": "Claude Code", "places": ["api.anthropic.com:443"]},
            "others": [{"name": "Claude Code, account local", "places": ["127.0.0.1:8010"]}]})
    );
    // The text is another, and an acceptance of the one before covers it: no agent reaches more.
    assert_ne!(hash(&offered), hash(&runs_local));
    let accepted = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&offered),
        version: VERSION,
        facts: offered.to_json(),
    };
    assert!(accepts(Some(&accepted), &runs_local));
    assert_eq!(
        status_of(Some(&accepted), &runs_local)["covered"],
        json!(true)
    );
    // With no other account for new work, the text is the one of this version.
    assert_eq!(hash(&facts()), TEXT_OF_THIS_VERSION);
}
