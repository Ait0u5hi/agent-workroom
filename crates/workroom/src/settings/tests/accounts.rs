//! What a task on an account runs with: its sign-in, its key, its model server, and no other account's.

use super::*;

#[test]
fn a_task_on_an_account_gets_that_accounts_sign_in_and_never_another() {
    let me = accounts_home("entries");
    let data = me.join("data");
    let program = me.join("bin/agent");
    let default_login = me.join(".claude/.credentials.json");
    let s = from(&format!(
        "[agent]\nprogram = \"{}\"\nlogin_file = \"{}\"\negress = \"api.anthropic.com:443\"\n\
         kinds = \"work, team, work\"\n\n\
         [projects.\"/srv/game\"]\nrules.commands = \"allow\"\n\n\
         [accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n\n\
         [accounts.team]\nkind = \"copilot\"\nlabel = \"Team\"\nlogin_dir = \"~/logins/team\"\nprogram = \"{}\"\n\n\
         [accounts.spare]\nkind = \"claude\"\nlogin_dir = \"~/logins/spare\"\n",
        program.display(),
        default_login.display(),
        program.display(),
    ))
    .unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
    assert_eq!(
        chosen(&every, &accounts)
            .unwrap()
            .iter()
            .map(|c| match c {
                Chosen::Account(a) => a.id.clone(),
                Chosen::Kind(k) => k.word().to_string(),
            })
            .collect::<Vec<_>>(),
        ["work", "team"],
        "each account once, in the order given"
    );
    let (choices, left_out) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let work = &choices[&(String::new(), "work".to_string())];
    assert_eq!((work.id.as_str(), work.kind), ("work", AgentKind::Claude));
    assert_eq!(
        work.login_file,
        Some(me.join("logins/work/.credentials.json")),
        "the account's own sign-in file, not the one set for every project"
    );
    assert_eq!(
        work.egress,
        vec![("api.anthropic.com".to_string(), 443)],
        "its kind's network list"
    );
    let team = &choices[&(String::new(), "team".to_string())];
    assert_eq!((team.id.as_str(), team.kind), ("team", AgentKind::Copilot));
    assert_eq!(team.login_file, Some(me.join("logins/team/config.json")));
    assert_eq!(team.login_link(), Some(".copilot/config.json"));
    assert!(team
        .egress
        .contains(&("api.githubcopilot.com".to_string(), 443)));
    // In a project with rules of its own the account runs with those rules.
    let in_game = &choices[&("/srv/game".to_string(), "work".to_string())];
    assert_eq!(in_game.rules.commands, agent::rules::Answer::Allow);
    assert_eq!(work.rules.commands, agent::rules::Answer::Ask);
    // Every entry, whichever login it runs with, keeps every account's sign-in out of its tool folders.
    for place in [
        me.join("logins/work"),
        me.join("logins/team/config.json"),
        me.join("logins/spare/.credentials.json"),
        default_login.clone(),
    ] {
        assert!(
            work.kept.contains(&place) && team.kept.contains(&place),
            "{place:?}"
        );
    }
    // An account whose sign-in file is not there yet is still given its own file's place, and so no sign-in:
    // never the default login in its stead.
    let spare = accounts.iter().find(|a| a.id == "spare").unwrap();
    let as_spare = |n: &str| value_for_account(spare, n, &every, &every);
    assert_eq!(
        as_spare("WORKROOM_AGENT_LOGIN_FILE"),
        Some(
            me.join("logins/spare/.credentials.json")
                .to_string_lossy()
                .into_owned()
        )
    );
    assert_eq!(
        as_spare("WORKROOM_AGENT_EGRESS").as_deref(),
        Some("api.anthropic.com:443")
    );
    // Choosing: by the account's id, or by the kind's word for the default login; a name that is not offered
    // gives no agent, never another login of the same kind.
    let agents = Agents {
        every: agent::entry::agent_from_lookup(Some(&me), &data, &every, &[]).unwrap(),
        projects: BTreeMap::new(),
        own: BTreeMap::new(),
        choices,
        accounts: accounts.clone(),
        left_out: vec![],
        orgs: BTreeMap::new(),
        workflows: BTreeMap::new(),
        budgets: vec![],
        intakes: BTreeMap::new(),
        hooks: BTreeMap::new(),
        schedules_on: false,
        hooks_run: false,
        messages_reach: "project",
        quiet_secs: 30 * 60,
        warm_secs: 0,
        backup_keep: 7,
        fallback: Vec::new(),
        mcp: vec![],
        sign_in_none: false,
        default: String::new(),
    };
    assert_eq!(agents.of_kind("/srv/x", "work").unwrap().id, "work");
    assert_eq!(
        agents.of_kind("/srv/x", "claude").unwrap().login_file,
        Some(default_login.clone())
    );
    assert_eq!(agents.of_kind("/srv/x", "").unwrap().id, "claude");
    assert!(
        agents.of_kind("/srv/x", "spare").is_none(),
        "not named in agent.kinds"
    );
    assert!(agents.of_kind("/srv/x", "gone").is_none());
    assert_eq!(
        agents
            .offered("/srv/x")
            .iter()
            .map(|a| agents.name_of(a))
            .collect::<Vec<_>>(),
        ["Claude Code", "Team", "Claude Code (work)"]
    );
    // What new work runs as when nobody chooses: the project's own (the empty word) until agent.default names
    // an offered one; one that is not offered there is not used, and the project's own is never named by it.
    assert_eq!(agents.default_word("/srv/x"), "");
    let mut agents = agents;
    agents.default = "work".into();
    assert_eq!(agents.default_word("/srv/x"), "work");
    assert_eq!(
        agents
            .of_kind("/srv/x", &agents.default_word("/srv/x"))
            .unwrap()
            .id,
        "work"
    );
    agents.default = "claude".into();
    assert_eq!(
        agents.default_word("/srv/x"),
        "",
        "the project's own is the empty word"
    );
    // One that is not offered there is refused, and says why: the work is not run as the project's own login.
    agents.default = "spare".into();
    let why = agents.default_for("/srv/x").unwrap_err();
    assert!(
        why.contains("spare (agent.default), which is not offered"),
        "{why}"
    );
    assert_eq!(
        agents.default_word("/srv/x"),
        "",
        "shown as the project's own"
    );
    // A project's own agent.kind wins over the default of every project, offered there or not.
    agents.default = "work".into();
    agents
        .own
        .insert("/srv/own".into(), vec![("agent.kind", "copilot".into())]);
    assert_eq!(agents.default_for("/srv/own"), Ok(String::new()));
    agents
        .own
        .insert("/srv/own".into(), vec![("rules.edits", "ask".into())]);
    assert_eq!(agents.default_for("/srv/own"), Ok("work".into()));
    // The setting names what is offered, or the start is refused: a task must not quietly run as another.
    let with = |word: &'static str| {
        move |n: &str| {
            if n == "WORKROOM_AGENT_DEFAULT" {
                Some(word.to_string())
            } else {
                every(n)
            }
        }
    };
    assert!(default_ok(&with("work"), &accounts).is_ok());
    assert!(default_ok(&with("team"), &accounts).is_ok());
    assert!(default_ok(&with("claude"), &accounts).is_ok());
    assert!(default_ok(&with(""), &accounts).is_ok());
    let said = default_ok(&with("spare"), &accounts).unwrap_err();
    assert!(
        said.contains("agent.default") && said.contains("\"spare\"") && said.contains("work"),
        "{said}"
    );
    assert!(default_ok(&with("gone"), &accounts).is_err());
    // A name in agent.kinds that is neither a kind nor an account stops the start: so does an account taken out
    // of the file while agent.kinds still names it.
    let fewer: Vec<Account> = accounts
        .iter()
        .filter(|a| a.id != "team")
        .cloned()
        .collect();
    let said = agents_to_choose(Some(&me), &data, &every, &s, &fewer, &|_| true).unwrap_err();
    assert!(
        said.contains("\"team\"") && said.contains("the id of an account"),
        "{said}"
    );
    // An account whose program is not found is left out with words, as a kind is.
    let (none, left_out) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| false).unwrap();
    assert!(
        none.is_empty()
            && left_out
                .iter()
                .any(|w| w.contains("agent.kinds names team"))
    );
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn a_key_account_names_where_its_key_goes_and_never_the_key() {
    let me = accounts_home("keyed");
    let data = me.join("data");
    let read = |table: &str| {
        from(&format!("[accounts.api]\n{table}"))
            .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
    };
    let api = read("kind = \"claude\"\napi = \"anthropic\"\n")
        .unwrap()
        .remove(0);
    let server = api.server.clone().unwrap();
    assert_eq!(
        (
            server.base_url().as_str(),
            server.key.as_ref().map(|k| k.header.as_str())
        ),
        ("https://api.anthropic.com:443", Some("x-api-key"))
    );
    assert_eq!((api.login_file(), api.sign_in_command()), (None, None));
    let gate = read(
        "kind = \"claude\"\nbase_url = \"https://llm.example.org:8443\"\nkey_header = \"Authorization\"\nmodel = \"m1\"\n",
    )
    .unwrap()
    .remove(0);
    let server = gate.server.clone().unwrap();
    assert_eq!(
        (
            server.place().as_str(),
            server.model.as_str(),
            server.key.unwrap().header.as_str()
        ),
        ("llm.example.org:8443", "m1", "authorization")
    );
    // Without key_header the same address is a server that wants no key, reached by a tunnel as before.
    let plain =
        read("kind = \"claude\"\nbase_url = \"https://llm.example.org:8443\"\nmodel = \"m1\"\n")
            .unwrap()
            .remove(0);
    assert_eq!(plain.server.unwrap().key, None);
    for (table, why) in [
        // The key itself, under any name a person might try, is refused with where it goes instead.
        ("kind = \"claude\"\napi = \"anthropic\"\nkey = \"made-up\"\n", "never written in the settings file"),
        ("kind = \"claude\"\napi = \"anthropic\"\napi_key = \"made-up\"\n", "never written in the settings file"),
        ("kind = \"claude\"\napi = \"anthropic\"\nToken = \"made-up\"\n", "never written in the settings file"),
        ("kind = \"claude\"\napi = \"openai\"\n", "known by name"),
        ("kind = \"copilot\"\napi = \"anthropic\"\n", "an account of Claude Code"),
        ("kind = \"claude\"\napi = \"anthropic\"\nlogin_dir = \"~/logins/x\"\n", "not both"),
        ("kind = \"claude\"\napi = \"anthropic\"\nbase_url = \"https://llm.example.org\"\n", "in place of api"),
        ("kind = \"claude\"\napi = \"anthropic\"\nkey_header = \"x-api-key\"\n", "in place of api"),
        ("kind = \"claude\"\nkey_header = \"x-api-key\"\n", "also needs base_url"),
        ("kind = \"claude\"\nbase_url = \"http://llm.example.org\"\nkey_header = \"x-api-key\"\n", "HTTPS only"),
        ("kind = \"claude\"\nbase_url = \"https://k@llm.example.org\"\nkey_header = \"x-api-key\"\n", "name or password"),
        ("kind = \"claude\"\nbase_url = \"https://llm.example.org\"\nkey_header = \"host\"\n", "cannot take a key"),
        ("kind = \"claude\"\nbase_url = \"https://llm.example.org\"\nkey_header = \"x key\"\n", "a header is named"),
    ] {
        let said = read(table).unwrap_err();
        assert!(said.contains(why), "{table}: {said}");
        assert!(!said.contains("made-up"), "what was written as a key is not said back: {said}");
    }
    // Two keys for one provider are two accounts.
    let two = read("kind = \"claude\"\napi = \"anthropic\"\n\n[accounts.second]\nkind = \"claude\"\napi = \"anthropic\"\n");
    assert_eq!(two.unwrap().len(), 2);
    // Its agent: no sign-in, no tunnel at all, and the place behind the bridge.
    let lookup = |name: &str| value_for_account(&api, name, &|_| None, &|_| None);
    assert_eq!(lookup("WORKROOM_AGENT_LOGIN_FILE").as_deref(), Some("none"));
    assert_eq!(lookup("WORKROOM_AGENT_EGRESS").as_deref(), Some(""));
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn a_local_model_account_can_say_how_many_tokens_its_model_takes() {
    let me = accounts_home("context");
    let data = me.join("data");
    let read = |table: &str| {
        from(&format!("[accounts.local]\n{table}"))
            .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
    };
    const LOCAL: &str = "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\n";
    let tokens = |table: &str| {
        read(table).map(|mut a| a.remove(0).server.unwrap().context_tokens.map(|n| n.get()))
    };
    assert_eq!(tokens(LOCAL), Ok(None));
    // A number, as a person writes it, and the same in quotes.
    for line in [
        "context_tokens = 131072",
        "context_tokens = \"131072\"",
        "context_tokens = 131_072",
    ] {
        assert_eq!(
            tokens(&format!("{LOCAL}{line}\n")),
            Ok(Some(131_072)),
            "{line}"
        );
    }
    assert_eq!(
        tokens(&format!("{LOCAL}context_tokens = 1024\n")),
        Ok(Some(1024))
    );
    assert_eq!(
        tokens(&format!("{LOCAL}context_tokens = 10000000\n")),
        Ok(Some(10_000_000))
    );
    for (table, why) in [
        (format!("{LOCAL}context_tokens = 1023\n"), "a whole number from 1024 to 10000000"),
        (format!("{LOCAL}context_tokens = 0\n"), "a whole number from 1024 to 10000000"),
        (format!("{LOCAL}context_tokens = -131072\n"), "a whole number from 1024 to 10000000"),
        (format!("{LOCAL}context_tokens = 10000001\n"), "a whole number from 1024 to 10000000"),
        (format!("{LOCAL}context_tokens = \"131k\"\n"), "a whole number from 1024 to 10000000"),
        (format!("{LOCAL}context_tokens = 131072.0\n"), "must be a whole number"),
        (format!("{LOCAL}context_tokens = true\n"), "must be a whole number"),
        (format!("{LOCAL}context_tokens = [131072]\n"), "must be a whole number"),
        // Only a local-model account has one: not an account with a sign-in, of any program, and not one
        // with an API key.
        ("kind = \"claude\"\ncontext_tokens = 131072\n".to_string(), "also needs base_url"),
        (
            "kind = \"claude\"\nlogin_dir = \"~/logins/x\"\ncontext_tokens = 131072\n".to_string(),
            "also needs base_url",
        ),
        ("kind = \"copilot\"\ncontext_tokens = 131072\n".to_string(), "also needs base_url"),
        (
            "kind = \"copilot\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\ncontext_tokens = 131072\n"
                .to_string(),
            "account of Claude Code",
        ),
        (
            "kind = \"claude\"\napi = \"anthropic\"\ncontext_tokens = 131072\n".to_string(),
            "an API key is not given one",
        ),
        (
            "kind = \"claude\"\nbase_url = \"https://llm.example.org\"\nkey_header = \"x-api-key\"\n\
             context_tokens = 131072\n"
                .to_string(),
            "an API key is not given one",
        ),
    ] {
        let said = read(&table).unwrap_err();
        assert!(said.contains(why), "{table}: {said}");
    }
    // The same server and model under another size is still the same login twice.
    let twin = read(&format!(
        "{LOCAL}\n[accounts.other]\n{LOCAL}context_tokens = 65536\n"
    ));
    assert!(twin.unwrap_err().contains("the same login"));
    // Written by the program it is a number in the file, read back as it was given, and taken out when empty.
    let mut s = from(&format!("[accounts.local]\n{LOCAL}")).unwrap();
    let mut text = s.account_text("local").unwrap();
    assert_eq!(text.context_tokens, "");
    text.context_tokens = "65536".into();
    s.put_account("local", Some(&text));
    assert!(
        s.doc.to_string().contains("\ncontext_tokens = 65536\n"),
        "{}",
        s.doc
    );
    assert_eq!(s.account_text("local").unwrap().context_tokens, "65536");
    text.context_tokens.clear();
    s.put_account("local", Some(&text));
    assert!(!s.doc.to_string().contains("context_tokens"));
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn a_local_model_account_names_a_server_and_a_model_and_no_sign_in() {
    let me = accounts_home("server");
    let data = me.join("data");
    let read = |table: &str| {
        from(&format!("[accounts.local]\n{table}"))
            .and_then(|s| accounts_of(&s, Some(&me), &data, &[]))
    };
    let local =
        read("kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen3-coder\"\n")
            .unwrap()
            .remove(0);
    let server = local.server.clone().unwrap();
    assert_eq!(
        (server.base_url().as_str(), server.model.as_str()),
        ("http://127.0.0.1:8010", "qwen3-coder")
    );
    assert_eq!(
        (local.login_file(), local.sign_in_command(), local.env()),
        (None, None, None),
        "nothing to sign in to"
    );
    for (table, why) in [
        (
            "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\nlogin_dir = \"~/logins/x\"\n",
            "not both",
        ),
        ("kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\n", "needs model"),
        ("kind = \"claude\"\nmodel = \"m\"\n", "also needs base_url"),
        (
            "kind = \"copilot\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\n",
            "account of Claude Code",
        ),
        (
            "kind = \"claude\"\nbase_url = \"http://key@127.0.0.1:8010\"\nmodel = \"m\"\n",
            "name or password",
        ),
        (
            "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010/v1\"\nmodel = \"m\"\n",
            "no path",
        ),
        (
            "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"two words\"\n",
            "a model is named",
        ),
        (
            "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"m\"\nreach = \"x\"\n",
            "not something an account has",
        ),
    ] {
        let said = read(table).unwrap_err();
        assert!(said.contains(why), "{table}: {said}");
    }
    // Two accounts on one server with two models are two accounts; the same server and model twice is one.
    let two = "kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"a\"\n\n[accounts.other]\n\
               kind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = ";
    assert_eq!(read(&format!("{two}\"b\"\n")).unwrap().len(), 2);
    assert!(read(&format!("{two}\"a\"\n"))
        .unwrap_err()
        .contains("the same login"));

    // Its agent: no sign-in file and its own network list, whatever is set for its kind and though the default
    // login's file is there.
    let default_login = me.join(".claude/.credentials.json");
    std::fs::create_dir_all(default_login.parent().unwrap()).unwrap();
    std::fs::write(&default_login, "x").unwrap();
    let s = from(&format!(
        "[agent]\nprogram = \"{0}\"\nlogin_file = \"{1}\"\negress = \"api.anthropic.com:443,example.com:443\"\n\
         kinds = \"local, tls, work\"\n\n\
         [accounts.local]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n\n\
         [accounts.tls]\nkind = \"claude\"\nbase_url = \"https://llm.example.org\"\nmodel = \"qwen\"\n\n\
         [accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n",
        me.join("bin/agent").display(),
        default_login.display(),
    ))
    .unwrap();
    let every = |n: &str| key_of_env(n).and_then(|k| s.file_value(k));
    let accounts = accounts_of(&s, Some(&me), &data, &[]).unwrap();
    let (choices, _) =
        agents_to_choose(Some(&me), &data, &every, &s, &accounts, &|_| true).unwrap();
    let of = |id: &str| &choices[&(String::new(), id.to_string())];
    let local = of("local");
    assert_eq!(
        local.login_file, None,
        "no sign-in, the default login's neither"
    );
    assert!(local.egress.is_empty(), "no tunnel to any place");
    assert_eq!(local.reaches(), ["127.0.0.1:8010"]);
    assert_eq!(
        local.server.as_ref().and_then(|s| s.joined()),
        Some(("127.0.0.1".to_string(), 8010))
    );
    let tls = of("tls");
    assert_eq!(tls.login_file, None);
    assert_eq!(tls.egress, vec![("llm.example.org".to_string(), 443)]);
    assert_eq!(tls.server.as_ref().and_then(|s| s.joined()), None);
    // An account with a sign-in beside them is as before: its sign-in, its kind's list, and no server.
    let work = of("work");
    assert_eq!(work.server, None);
    assert_eq!(work.egress.len(), 2);
    assert_eq!(
        work.login_file,
        Some(me.join("logins/work/.credentials.json"))
    );
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn a_tool_folder_that_holds_a_second_accounts_sign_in_stops_the_settings() {
    let me = accounts_home("tools");
    let data = me.join("data");
    std::fs::create_dir_all(me.join("logins/work/tools")).unwrap();
    std::fs::create_dir_all(me.join("tools")).unwrap();
    let text = |tools: &Path, account: bool| {
        format!(
            "[agent]\nprogram = \"{}\"\nlogin_file = \"none\"\ntools = \"{}\"\n{}",
            me.join("bin/agent").display(),
            tools.display(),
            if account {
                "\n[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n"
            } else {
                ""
            }
        )
    };
    let agents = |tools: &Path, account: bool| {
        Agents::of(&from(&text(tools, account)).unwrap(), Some(&me), &data)
    };
    // The default login's agent is refused a tool folder that holds, or lies in, the second account's login.
    for tools in [
        me.join("logins"),
        me.join("logins/work"),
        me.join("logins/work/tools"),
    ] {
        assert!(
            agents(&tools, false).is_ok(),
            "{tools:?} without the account"
        );
        let said = agents(&tools, true).unwrap_err();
        assert!(
            said.contains("the sign-in of one of your accounts"),
            "{tools:?}: {said}"
        );
    }
    assert!(agents(&me.join("tools"), true).is_ok());
    std::fs::remove_dir_all(me).unwrap();
}

/// The settings that say `login_file = "none"` are a person's word, not a sign-in file that went missing;
/// "Before you start" says the two apart (`consent/`).
#[test]
fn a_sign_in_the_settings_say_none_is_not_read_as_one_that_is_missing() {
    let me = accounts_home("sign-in-none");
    let data = me.join("data");
    let said = |setting: &str| {
        let text = format!(
            "[agent]\nprogram = \"{}\"\n{setting}\n",
            me.join("bin/agent").display()
        );
        Agents::of(&from(&text).unwrap(), Some(&me), &data)
            .unwrap()
            .sign_in_none
    };
    assert!(said("login_file = \"none\""), "the settings say none");
    // An empty word is none too, as `agent::entry` reads it.
    assert!(
        said("login_file = \"\""),
        "an empty login_file leaves the agent with no sign-in"
    );
    assert!(
        !said(""),
        "no login_file is set (the account's own file is there)"
    );
    assert!(
        !said(&format!(
            "login_file = \"{}\"",
            me.join(".claude/.credentials.json").display()
        )),
        "a file is named"
    );
    std::fs::remove_dir_all(me).unwrap();
}
