//! What agents a project and a task get: kinds, ACP profiles and the accounts named like a kind.

use super::*;

#[test]
fn a_project_has_settings_of_its_own_in_place_of_the_others() {
    let s = from(
        "[rules]\ncommands = \"deny\"\n[agent]\ntools = \"/opt/node\"\n\n\
         [projects.\"/srv/game\"]\nagent.egress = \"api.anthropic.com:443,apis.roblox.com:443\"\n\
         rules.commands = \"allow\"\nrules.edits = \"\"\n",
    )
    .unwrap();
    assert_eq!(s.project_dirs(), vec!["/srv/game".to_string()]);
    assert_eq!(
        s.project_values("/srv/game"),
        vec![
            (
                "agent.egress",
                "api.anthropic.com:443,apis.roblox.com:443".to_string()
            ),
            ("rules.commands", "allow".to_string()),
        ],
        "an empty rule is no rule of its own"
    );
    let file = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let var = |dir: &str, n: &str| s.project_var_with(dir, n, &file);
    assert_eq!(
        var("/srv/game", "WORKROOM_RULES_COMMANDS").as_deref(),
        Some("allow")
    );
    assert_eq!(
        var("/srv/other", "WORKROOM_RULES_COMMANDS").as_deref(),
        Some("deny")
    );
    assert_eq!(
        var("/srv/game", "WORKROOM_AGENT_TOOLS").as_deref(),
        Some("/opt/node"),
        "what a project does not set is as every project has it"
    );
    assert_eq!(var("/srv/game", "WORKROOM_RULES_EDITS"), None);
}

#[test]
fn a_project_that_runs_another_kind_of_agent_gets_that_kinds_program_and_places() {
    let s = from(
        "[agent]\nprogram = \"/opt/claude/bin/claude\"\negress = \"api.anthropic.com:443\"\n\
         login_file = \"/srv/me/.claude/.credentials.json\"\n\n\
         [projects.\"/srv/game\"]\nagent.kind = \"copilot\"\n\n\
         [projects.\"/srv/web\"]\nagent.kind = \"antigravity\"\nagent.egress = \"daily-cloudcode-pa.googleapis.com:443\"\n\n\
         [projects.\"/srv/same\"]\nagent.kind = \"claude\"\n",
    )
    .unwrap();
    let file = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let var = |dir: &str, n: &str| s.project_var_with(dir, n, &file);
    for name in [
        "WORKROOM_AGENT_PROGRAM",
        "WORKROOM_AGENT_LOGIN_FILE",
        "WORKROOM_AGENT_EGRESS",
    ] {
        assert_eq!(
            var("/srv/game", name),
            None,
            "{name} is set for Claude Code"
        );
        assert!(var("/srv/same", name).is_some(), "{name} for the same kind");
    }
    assert_eq!(
        var("/srv/game", "WORKROOM_AGENT_KIND").as_deref(),
        Some("copilot")
    );
    assert_eq!(
        var("/srv/web", "WORKROOM_AGENT_EGRESS").as_deref(),
        Some("daily-cloudcode-pa.googleapis.com:443"),
        "a project's own network list is its own, whatever its kind"
    );
    assert_eq!(
        var("/srv/other", "WORKROOM_AGENT_PROGRAM").as_deref(),
        Some("/opt/claude/bin/claude")
    );
}

#[test]
fn another_kind_chosen_for_a_task_gets_that_kinds_places_and_the_projects_rules() {
    let s = from(
        "[agent]\nprogram = \"/opt/claude/bin/claude\"\negress = \"api.anthropic.com:443\"\n\
         login_file = \"/srv/me/sign-in.json\"\ntools = \"/opt/node\"\n\
         kinds = \"copilot, antigravity,copilot\"\n\n\
         [projects.\"/srv/game\"]\nagent.egress = \"api.anthropic.com:443,apis.roblox.com:443\"\n\
         rules.commands = \"allow\"\n\n\
         [projects.\"/srv/web\"]\nagent.kind = \"copilot\"\nagent.egress = \"api.githubcopilot.com:443\"\n",
    )
    .unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    assert_eq!(
        chosen(&every, &[]).unwrap(),
        vec![
            Chosen::Kind(AgentKind::Copilot),
            Chosen::Kind(AgentKind::Antigravity)
        ],
        "each kind once, in the order given"
    );
    let game = |n: &str| s.project_var_with("/srv/game", n, &every);
    let as_copilot = |n: &str| value_for_kind(AgentKind::Copilot, n, &game, &every);
    assert_eq!(
        as_copilot("WORKROOM_AGENT_KIND").as_deref(),
        Some("copilot")
    );
    for name in [
        "WORKROOM_AGENT_PROGRAM",
        "WORKROOM_AGENT_LOGIN_FILE",
        "WORKROOM_AGENT_EGRESS",
        "WORKROOM_AGENT_ARGS",
    ] {
        assert_eq!(
            as_copilot(name),
            None,
            "{name} is set for Claude Code: Copilot gets its own, not Claude's sign-in or places"
        );
    }
    assert_eq!(
        as_copilot("WORKROOM_RULES_COMMANDS").as_deref(),
        Some("allow"),
        "the project's rules hold whichever kind runs"
    );
    assert_eq!(
        as_copilot("WORKROOM_AGENT_TOOLS").as_deref(),
        Some("/opt/node")
    );
    // A project that runs Copilot, with a task that chooses Claude Code: Claude's settings of every project are
    // for it, the project's network list (set for Copilot) is not.
    let web = |n: &str| s.project_var_with("/srv/web", n, &every);
    let as_claude = |n: &str| value_for_kind(AgentKind::Claude, n, &web, &every);
    assert_eq!(
        as_claude("WORKROOM_AGENT_EGRESS").as_deref(),
        Some("api.anthropic.com:443")
    );
    assert_eq!(
        as_claude("WORKROOM_AGENT_LOGIN_FILE").as_deref(),
        Some("/srv/me/sign-in.json")
    );
    // The kind a project runs anyway is its own, as before.
    let same = |n: &str| value_for_kind(AgentKind::Copilot, n, &web, &every);
    assert_eq!(
        same("WORKROOM_AGENT_EGRESS").as_deref(),
        Some("api.githubcopilot.com:443")
    );
    for bad in ["acp", "gemini"] {
        let only = |n: &str| (n == "WORKROOM_AGENT_KINDS").then(|| bad.to_string());
        assert!(chosen(&only, &[]).is_err(), "{bad} is refused");
    }
}

#[test]
fn a_kind_whose_program_is_not_found_is_left_out_with_words_not_a_failure() {
    let s = from(
        "[agent]\nkinds = \"copilot\"\n\n[projects.\"/srv/game\"]\nrules.commands = \"allow\"\n",
    )
    .unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let asked = std::cell::RefCell::new(Vec::new());
    let (agents, left_out) =
        agents_to_choose(None, Path::new("/srv/data"), &every, &s, &[], &|p| {
            asked.borrow_mut().push(p.to_string());
            false
        })
        .unwrap();
    assert!(agents.is_empty(), "nothing is offered without its program");
    assert_eq!(
        asked.borrow().as_slice(),
        ["copilot", "copilot"],
        "the kind's program is looked for, for every project and for each with settings of its own"
    );
    assert_eq!(
        left_out.len(),
        1,
        "said once, not for each project: {left_out:?}"
    );
    assert!(
        left_out[0].contains("copilot") && left_out[0].contains("not found"),
        "{left_out:?}"
    );
    let wrong = |n: &str| (n == "WORKROOM_AGENT_KINDS").then(|| "acp".to_string());
    assert!(
        agents_to_choose(None, Path::new("/srv/data"), &wrong, &s, &[], &|_| false).is_err(),
        "a fault in the settings themselves still stops the start"
    );
}

#[test]
fn an_account_named_hermes_of_another_kind_is_read_as_before() {
    let me = accounts_home("named-hermes");
    let data = me.join("data");
    let program = me.join("bin/agent");
    std::fs::write(&program, "\x7fELF").unwrap();
    // A file written before Workroom knew Hermes Agent: `hermes` was a free name, and is one still, since
    // Hermes Agent has no default login of its own that the name would stand for.
    let s = from(&format!(
        "[agent]\nkinds = \"hermes\"\n\n[accounts.hermes]\nkind = \"acp\"\nprogram = \"{}\"\n",
        program.display()
    ))
    .unwrap();
    let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
    assert_eq!(
        accounts
            .iter()
            .map(|a| (a.id.as_str(), a.kind))
            .collect::<Vec<_>>(),
        [("hermes", AgentKind::Acp)]
    );
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let (choices, _) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
    assert_eq!(
        choices[&(String::new(), "hermes".to_string())].kind,
        AgentKind::Acp
    );
    // The words of the programs that have a default login are no account's still.
    assert!(
        from("[accounts.claude]\nkind = \"acp\"\nprogram = \"/x\"\n")
            .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
            .unwrap_err()
            .contains("default login")
    );
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn a_hermes_install_that_cannot_be_used_leaves_out_its_account_and_no_other() {
    let me = accounts_home("hermes-broken");
    let data = me.join("data");
    // Not a launcher of Hermes Agent 1.0 or later: a broken or half-updated install, as `hermes::find` sees it.
    let launcher = me.join("bin/hermes");
    std::fs::write(&launcher, "#!/bin/sh\necho old\n").unwrap();
    // Claude Code named by its path, so the check does not hang on what this machine's PATH holds.
    let claude = me.join("bin/claude");
    std::fs::write(&claude, "\x7fELF").unwrap();
    let s = from(&format!(
        "[agent]\nkinds = \"work, local\"\n\n\
         [accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\nprogram = \"{}\"\n\n\
         [accounts.local]\nkind = \"hermes\"\nbase_url = \"http://127.0.0.1:8080\"\nmodel = \"m\"\nprogram = \"{}\"\n",
        claude.display(),
        launcher.display(),
    ))
    .unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
    let (choices, left_out) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
    assert!(
        choices.contains_key(&(String::new(), "work".to_string()))
            && !choices.contains_key(&(String::new(), "local".to_string())),
        "{:?}",
        choices.keys().collect::<Vec<_>>()
    );
    assert!(
        left_out.len() == 1
            && left_out[0].contains("agent.kinds names local")
            && left_out[0].contains("is not the launcher of Hermes Agent"),
        "{left_out:?}"
    );
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn an_open_acp_account_gets_nothing_of_the_acp_agent_of_the_settings() {
    let me = accounts_home("acp");
    let data = me.join("data");
    let (base, other) = (me.join("bin/agent"), me.join("bin/other"));
    std::fs::write(&other, "\x7fELF").unwrap();
    let login = me.join(".claude/.credentials.json");
    let s = from(&format!(
        "[agent]\nkind = \"acp\"\nprogram = \"{}\"\nargs = \"--acp --profile work\"\nlogin_file = \"{}\"\n\
         egress = \"llm.example.com:443\"\nkinds = \"other\"\n\n\
         [accounts.other]\nkind = \"acp\"\nprogram = \"{}\"\n",
        base.display(),
        login.display(),
        other.display(),
    ))
    .unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
    let (choices, _) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
    let account = &choices[&(String::new(), "other".to_string())];
    assert_eq!(account.program, std::fs::canonicalize(&other).unwrap());
    assert!(account.args.is_empty(), "{:?}", account.args);
    assert_eq!(account.login_file, None, "not the ACP agent's sign-in");
    assert!(account.egress.is_empty(), "{:?}", account.egress);
}

/// Two named profiles of open ACP agents, each with its own words, network list and sign-in file, are two agents
/// a task may choose, each given what it names and nothing of the other's or of `agent.kind = "acp"`.
#[test]
fn named_acp_profiles_each_start_with_their_own_words_network_and_sign_in() {
    let me = accounts_home("acp-named");
    let data = me.join("data");
    let other = me.join("bin/other");
    std::fs::write(&other, "\x7fELF").unwrap();
    std::fs::create_dir_all(me.join(".fast")).unwrap();
    let text = |extra: &str| {
        format!(
            "[agent]\nkind = \"acp\"\nprogram = \"{0}\"\nargs = \"--acp --profile work\"\n\
             egress = \"llm.example.com:443\"\nkinds = \"fast,slow\"\n\n\
             [accounts.fast]\nkind = \"acp\"\nprogram = \"{1}\"\nargs = \"serve --acp  --model fast\"\n\
             egress = \"fast.example.com:443, Auth.Example.com:443\"\nlogin_file = \"~/.fast/token.json\"\n\n\
             [accounts.slow]\nkind = \"acp\"\nprogram = \"{1}\"\nargs = \"serve --acp --model slow\"\n{extra}",
            me.join("bin/agent").display(),
            other.display(),
        )
    };
    let s = from(&text("")).unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
    let fast = accounts.iter().find(|a| a.id == "fast").unwrap();
    assert_eq!(fast.login_file(), Some(me.join(".fast/token.json")));
    assert!(
        fast.kept().contains(&me.join(".fast/token.json")),
        "no other agent is shown it"
    );
    let (choices, _) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
    let fast = &choices[&(String::new(), "fast".to_string())];
    assert_eq!(fast.args, ["serve", "--acp", "--model", "fast"]);
    assert_eq!(
        fast.egress,
        [
            ("fast.example.com".to_string(), 443),
            ("auth.example.com".to_string(), 443)
        ]
    );
    assert_eq!(fast.login_file, Some(me.join(".fast/token.json")));
    let slow = &choices[&(String::new(), "slow".to_string())];
    assert_eq!(slow.args, ["serve", "--acp", "--model", "slow"]);
    assert!(slow.egress.is_empty(), "{:?}", slow.egress);
    assert_eq!(slow.login_file, None);
    assert!(
        slow.kept.contains(&me.join(".fast/token.json")),
        "the other profile's sign-in is kept from it"
    );
    // Two profiles of one program and the same words are the same login.
    let twin = from(&text("\n[accounts.slow2]\nkind = \"acp\"\nprogram = \"PROGRAM\"\nargs = \"serve --acp --model slow\"\n")
        .replace("PROGRAM", &other.display().to_string()))
    .unwrap();
    let said = accounts_of(&twin, Some(&me), &data, &[]).unwrap_err();
    assert!(said.contains("same login as the account slow"), "{said}");
    // What is refused: a bad place, a sign-in in a project or the data folder, a folder, and these keys for a
    // kind whose program Workroom knows.
    for (extra, why) in [
        (
            "\n[accounts.x]\nkind = \"acp\"\nprogram = \"/bin/sh\"\negress = \"nowhere\"\n",
            "egress",
        ),
        (
            "\n[accounts.x]\nkind = \"acp\"\nprogram = \"/bin/sh\"\nlogin_file = \"~/data/t\"\n",
            "data folder",
        ),
        (
            "\n[accounts.x]\nkind = \"acp\"\nprogram = \"/bin/sh\"\nlogin_file = \"~/.fast\"\n",
            "is a folder",
        ),
        (
            "\n[accounts.x]\nkind = \"acp\"\nprogram = \"/bin/sh\"\nlogin_file = \"/etc/passwd\"\n",
            "inside your home folder",
        ),
        (
            "\n[accounts.x]\nkind = \"copilot\"\nargs = \"--yolo\"\n",
            "args is for an account of an open ACP agent",
        ),
        (
            "\n[accounts.x]\nkind = \"claude\"\negress = \"a.example.com:443\"\n",
            "egress is for",
        ),
    ] {
        let s = from(&text(extra)).unwrap();
        let said = accounts_of(&s, Some(&me), &data, &[]).unwrap_err();
        assert!(said.contains(why), "{extra}: {said}");
    }
    let s = from(&text(
        "\n[accounts.x]\nkind = \"acp\"\nprogram = \"/bin/sh\"\nlogin_file = \"~/site/t\"\n",
    ))
    .unwrap();
    let said = accounts_of(&s, Some(&me), &data, &[me.join("site")]).unwrap_err();
    assert!(said.contains("the project"), "{said}");
    std::fs::remove_dir_all(me).unwrap();
}
