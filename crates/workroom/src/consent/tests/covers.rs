//! Which changes ask again and which an acceptance covers.

use super::*;

#[test]
fn schedules_turned_on_are_named_as_what_changed() {
    let accepted = |f: &Facts, drop_intake: bool| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: {
            let mut v = f.to_json();
            if drop_intake {
                v.as_object_mut().unwrap().remove("intake");
            }
            v
        },
    };
    let on = facts().with_intake(true, false);
    for last in [accepted(&facts(), false), accepted(&facts(), true)] {
        let s = status_of(Some(&last), &on);
        assert_eq!(s["accepted"], false);
        assert_eq!(
            s["changed"],
            json!(["what starts work with nobody at the page (schedules, webhooks, messages between agents)"]),
            "schedules turned on are named, not \"the text itself\""
        );
    }
}

#[test]
fn a_wider_reach_is_a_different_text() {
    let mut f = facts();
    let before = hash(&f);
    f.network.push("example.com:443".into());
    assert_ne!(hash(&f), before);
    let mut g = facts();
    g.tools.push("/opt/node".into());
    assert_ne!(hash(&g), before);
    let mut k = facts();
    k.sign_in = Some("/srv/me/.ssh/id_ed25519".into());
    assert_ne!(
        hash(&k),
        before,
        "another file shown as the sign-in asks again"
    );
    assert_eq!(hash(&facts()), before, "the same facts give the same hash");
}

#[test]
fn what_starts_by_itself_is_named_and_turning_it_on_asks_again() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let off = facts();
    assert!(!one_line(&off).contains("Starts by itself"));
    assert_eq!(
        off.clone().with_intake(false, false),
        off,
        "off says nothing, and reads as before there was intake"
    );
    let schedules = facts().with_intake(true, false);
    let both = facts().with_intake(true, true);
    assert!(one_line(&schedules).contains("Starts by itself: Schedules are on (intake.schedules)"));
    assert!(!one_line(&schedules).contains("intake.hooks_start"));
    assert!(
        one_line(&both).contains("Items made by webhooks run by themselves (intake.hooks_start)")
    );
    assert_ne!(hash(&schedules), hash(&off));
    assert_ne!(hash(&both), hash(&schedules));
    // An acceptance from before covers neither; one given with both on covers turning either off again.
    assert!(!covers(&off.to_json(), &schedules));
    assert!(!covers(&schedules.to_json(), &both));
    assert!(!covers(
        &schedules.to_json(),
        &facts().with_intake(false, true)
    ));
    assert!(covers(&both.to_json(), &schedules) && covers(&both.to_json(), &off));
    let mut older = off.to_json();
    older.as_object_mut().unwrap().remove("intake");
    assert!(
        covers(&older, &off) && !covers(&older, &schedules),
        "an acceptance from before there was intake"
    );
}

#[test]
fn the_text_names_each_tool_and_a_new_or_changed_one_asks_again() {
    use agent::mcp::McpServer;
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let docs = |root: &str| {
        McpServer::parse(
            "docs",
            "/opt/mcp/docs-server",
            &["--root".to_string(), root.to_string()],
            &[("DOCS_LANG".to_string(), "en".to_string())],
            "",
        )
        .unwrap()
    };
    let search = McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp").unwrap();
    let none = facts();
    let one = facts().with_mcp(&[docs("/srv/docs")]);
    let two = facts().with_mcp(&[docs("/srv/docs"), search.clone()]);
    // The text: each tool by its id, what it runs or reaches, and what that means.
    let shown = text(&two).to_string();
    for part in [
        "Use the tools (MCP servers) you set up, docs and search",
        "Tool (MCP server) docs, for a named agent that lists it",
        "the program /opt/mcp/docs-server --root /srv/docs in the sandbox",
        "with DOCS_LANG=en",
        "the remote server https://mcp.example.com/mcp",
        "adds mcp.example.com:443 to the network of a task whose agent uses it",
        "A tool that is a program runs inside the agent's sandbox",
        "A remote tool is sent whatever the agent passes to it",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    let plain = text(&none).to_string();
    assert!(
        !plain.contains("MCP") && !plain.contains("remote tool"),
        "{plain}"
    );
    assert!(render(&two).contains("Tool (MCP server) search"));
    // With no tools the text is what it was before there were any: an acceptance from then still holds.
    let mut before = none.to_json();
    before.as_object_mut().unwrap().remove("mcp");
    let old = Last {
        facts: before,
        ..accepted(&none)
    };
    assert!(accepts(Some(&old), &none));
    // A first tool, a second one, and a changed one each ask again, and the change is named.
    assert!(
        !accepts(Some(&old), &one),
        "an acceptance from before tools covers none"
    );
    assert!(!accepts(Some(&accepted(&none)), &one));
    assert!(!accepts(Some(&accepted(&one)), &two));
    let moved = facts().with_mcp(&[docs("/srv/other")]);
    assert!(
        !accepts(Some(&accepted(&one)), &moved),
        "other words for the program"
    );
    for last in [old, accepted(&one)] {
        let s = status_of(Some(&last), &two);
        assert_eq!(s["accepted"], false);
        assert_eq!(
            s["changed"],
            json!(["the tools (MCP servers) an agent can be given"])
        );
    }
    // One taken away is covered, and asks nothing.
    assert!(accepts(Some(&accepted(&two)), &one));
    assert!(accepts(Some(&accepted(&two)), &none));
    let s = status_of(Some(&accepted(&two)), &one);
    assert_eq!(
        (&s["accepted"], &s["covered"]),
        (&json!(true), &json!(true))
    );
    // The tools are no part of what a project's own agent reaches: they are weighed on their own.
    assert!(two.reach().get("mcp").is_none());
}

#[test]
fn an_acceptance_covers_a_change_that_only_takes_away() {
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let with_rules = |r: Rules| Facts {
        rules: rules_facts(&r),
        ..facts()
    };
    let open = with_rules(Rules {
        edits: agent::rules::Answer::Allow,
        ..Rules::default()
    });
    let last = accepted(&open);
    // Stricter rules, fewer places, no sign-in: covered, and nothing asks again.
    for narrower in [
        facts(),
        with_rules(Rules {
            edits: agent::rules::Answer::Deny,
            commands: agent::rules::Answer::Deny,
            read_commands: false,
            ..Rules::default()
        }),
        Facts {
            network: vec![],
            sign_in: None,
            ..open.clone()
        },
    ] {
        assert!(accepts(Some(&last), &narrower), "{:?}", narrower.to_json());
        let s = status_of(Some(&last), &narrower);
        assert_eq!(s["accepted"], true);
        assert_eq!(s["covered"], hash(&narrower) != hash(&open));
    }
    // Back to what was accepted: covered too.
    assert!(!accepts(Some(&accepted(&facts())), &open));
    assert!(accepts(Some(&last), &open));
    // Anything that lets an agent do more asks again.
    for wider in [
        with_rules(Rules {
            edits: agent::rules::Answer::Allow,
            commands: agent::rules::Answer::Allow,
            ..Rules::default()
        }),
        Facts {
            network: vec!["api.anthropic.com:443".into(), "example.com:443".into()],
            ..open.clone()
        },
        Facts {
            tools: vec!["/opt/node".into()],
            ..open.clone()
        },
        Facts {
            sign_in: Some("/srv/me/.ssh/id_ed25519".into()),
            ..open.clone()
        },
        Facts {
            program: "/usr/local/bin/other".into(),
            ..open.clone()
        },
        Facts {
            data: "/srv/elsewhere".into(),
            ..open.clone()
        },
    ] {
        assert!(!accepts(Some(&last), &wider), "{:?}", wider.to_json());
    }
    // Another version of the text is never covered, nor is a withdrawal.
    let old = Last {
        version: VERSION - 1,
        ..accepted(&open)
    };
    assert!(!accepts(Some(&old), &facts()));
    let gone = Last {
        action: "consent.withdraw".into(),
        ..accepted(&open)
    };
    assert!(!accepts(Some(&gone), &facts()));
}

#[test]
fn a_project_may_take_away_but_not_add_without_asking() {
    // No sign-in file here, so a project's agent is shown none either.
    let base = || Facts {
        sign_in: None,
        ..facts()
    };
    let agent = |egress: Vec<(&str, u16)>, commands| AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/usr/local/bin/claude".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: None,
        egress: egress
            .into_iter()
            .map(|(h, p)| (h.to_string(), p))
            .collect(),
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules {
            commands,
            ..Rules::default()
        },
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let own = |keys: &[&'static str]| {
        BTreeMap::from([(
            "/srv/game".to_string(),
            keys.iter().map(|k| (*k, String::new())).collect::<Vec<_>>(),
        )])
    };
    let with = |a: AgentEntry, keys: &[&'static str]| {
        base().with_projects(&BTreeMap::from([("/srv/game".to_string(), a)]), &own(keys))
    };
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let api = ("api.anthropic.com", 443);
    let roblox = ("apis.roblox.com", 443);
    let game = with(
        agent(vec![api, roblox], agent::rules::Answer::Allow),
        &["agent.egress", "rules.commands"],
    );
    let last = accepted(&game);
    // The project asks before commands now, and reaches one place fewer: covered.
    let narrower = with(
        agent(vec![api], agent::rules::Answer::Ask),
        &["agent.egress", "rules.commands"],
    );
    assert!(accepts(Some(&last), &narrower));
    // Its own settings taken out: it is as every project, which was accepted, and reaches less than it did.
    assert!(accepts(Some(&last), &base()));
    // A place added for it asks again.
    let wider = with(
        agent(
            vec![api, roblox, ("example.com", 443)],
            agent::rules::Answer::Allow,
        ),
        &["agent.egress", "rules.commands"],
    );
    assert!(!accepts(Some(&last), &wider));
    // A project that had none of its own and now refuses commands: covered. One that now allows them: not.
    let plain = accepted(&base());
    assert!(accepts(
        Some(&plain),
        &with(
            agent(vec![api], agent::rules::Answer::Deny),
            &["rules.commands"]
        )
    ));
    assert!(!accepts(
        Some(&plain),
        &with(
            agent(vec![api], agent::rules::Answer::Allow),
            &["rules.commands"]
        )
    ));
    // An acceptance from before each project's reach was kept covers no change of the projects.
    let mut older = base().to_json();
    older.as_object_mut().unwrap().remove("each_project");
    let older = Last {
        facts: older,
        ..accepted(&base())
    };
    assert!(accepts(Some(&older), &base()));
    assert!(!accepts(
        Some(&older),
        &with(
            agent(vec![api], agent::rules::Answer::Deny),
            &["rules.commands"]
        )
    ));
}
