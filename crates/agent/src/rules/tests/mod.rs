use super::*;

mod command;

#[test]
fn of_two_rules_the_stricter_holds() {
    let open = Rules {
        edits: Answer::Allow,
        commands: Answer::Ask,
        other_tools: Answer::Deny,
        read_commands: true,
    };
    let shut = Rules {
        edits: Answer::Ask,
        commands: Answer::Allow,
        other_tools: Answer::Allow,
        read_commands: false,
    };
    let both = open.stricter(&shut);
    assert_eq!(both, shut.stricter(&open));
    assert_eq!(
        (both.edits, both.commands, both.other_tools),
        (Answer::Ask, Answer::Ask, Answer::Deny)
    );
    assert!(!both.read_commands);
    assert_eq!(open.stricter(&open), open);
}

fn with(pairs: &[(&str, &str)]) -> Result<Rules, String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Rules::from_lookup(&move |name| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    })
}

#[test]
fn no_rules_are_the_old_ways() {
    assert_eq!(with(&[]).unwrap(), Rules::default());
    assert_eq!(
        with(&[("WORKROOM_RULES_EDITS", "")]).unwrap(),
        Rules::default()
    );
}

#[test]
fn a_rule_that_is_not_a_word_it_knows_is_refused() {
    assert!(with(&[("WORKROOM_RULES_COMMANDS", "yes")])
        .unwrap_err()
        .contains("rules.commands is allow, ask or deny"));
    assert!(with(&[(READ_COMMANDS_VAR, "deny")])
        .unwrap_err()
        .contains("allow or ask"));
}

#[test]
fn the_persons_rules_answer_for_them() {
    let r = with(&[
        ("WORKROOM_RULES_EDITS", "allow"),
        ("WORKROOM_RULES_COMMANDS", "deny"),
    ])
    .unwrap();
    assert!(matches!(decide("Write", None, &[], &r), Decision::Allow(_)));
    assert!(matches!(decide("Edit", None, &[], &r), Decision::Allow(_)));
    assert!(matches!(decide("Bash", None, &[], &r), Decision::Deny(_)));
    // A refusal in the rules is not undone by an "always allow" given in a task.
    assert!(matches!(
        decide("Bash", Some("ls"), &[Grant::task("Bash")], &r),
        Decision::Deny(_)
    ));
    assert_eq!(decide("WebFetch", None, &[], &r), Decision::Ask);
    // A question is the person's, whatever the rules.
    let all = with(&[("WORKROOM_RULES_OTHER_TOOLS", "allow")]).unwrap();
    assert_eq!(decide(QUESTION_TOOL, None, &[], &all), Decision::Ask);
    // A plan is approved by the person, whatever the rules and grants say.
    let refuse_all = Rules {
        edits: Answer::Deny,
        commands: Answer::Deny,
        other_tools: Answer::Deny,
        ..Rules::default()
    };
    for rules in [&all, &refuse_all] {
        assert_eq!(
            decide(PLAN_TOOL, None, &[Grant::task(PLAN_TOOL)], rules),
            Decision::Ask
        );
    }
    // An ACP agent's change of mode too: a rule or a grant that allows other tools does not allow it, and a
    // rule that refuses them still refuses it.
    let other_allowed = Rules {
        other_tools: Answer::Allow,
        ..Rules::default()
    };
    for grants in [
        &[][..],
        &[Grant::task(MODE_TOOL)][..],
        &[Grant {
            project: true,
            ..Grant::task(MODE_TOOL)
        }][..],
    ] {
        assert_eq!(
            decide(MODE_TOOL, None, grants, &other_allowed),
            Decision::Ask
        );
    }
    assert!(matches!(
        decide(MODE_TOOL, None, &[], &refuse_all),
        Decision::Deny(_)
    ));
    assert_eq!(acp_tool(Some("switch_mode")), MODE_TOOL);
}

#[test]
fn an_author_asks_until_a_person_made_a_rule_and_a_question_always_asks() {
    assert_eq!(decide("Write", None, &[], &Rules::default()), Decision::Ask);
    assert!(matches!(
        decide("Write", None, &[Grant::task("Write")], &Rules::default()),
        Decision::Allow(_)
    ));
    assert_eq!(
        decide(
            QUESTION_TOOL,
            None,
            &[Grant::task(QUESTION_TOOL)],
            &Rules::default()
        ),
        Decision::Ask
    );
}

#[test]
fn a_call_of_an_mcp_tool_is_another_tool_asked_about_and_allowed_by_its_own_name() {
    // Claude Code names an MCP tool `mcp__SERVER__TOOL`: it is one of the other tools, whatever it is called.
    for tool in ["mcp__docs__search", "mcp__docs__Write", "mcp__x__Bash"] {
        assert_eq!(Kind::of(tool), Kind::OtherTools, "{tool}");
        assert_eq!(decide(tool, None, &[], &Rules::default()), Decision::Ask);
    }
    // An "always allow" holds for that tool of that server, and for no other.
    let granted = [Grant::task("mcp__docs__search")];
    assert!(matches!(
        decide("mcp__docs__search", None, &granted, &Rules::default()),
        Decision::Allow(_)
    ));
    for other in ["mcp__docs__fetch", "mcp__other__search", "WebFetch"] {
        assert_eq!(
            decide(other, None, &granted, &Rules::default()),
            Decision::Ask,
            "{other}"
        );
    }
    // The rule on other tools answers for it; a rule on edits or commands says nothing about it.
    let refused = with(&[("WORKROOM_RULES_OTHER_TOOLS", "deny")]).unwrap();
    assert!(matches!(
        decide("mcp__docs__search", None, &granted, &refused),
        Decision::Deny(_)
    ));
    let open = with(&[
        ("WORKROOM_RULES_EDITS", "allow"),
        ("WORKROOM_RULES_COMMANDS", "allow"),
    ])
    .unwrap();
    assert_eq!(decide("mcp__docs__Write", None, &[], &open), Decision::Ask);
}

#[test]
fn a_turn_that_only_reads_refuses_edits_and_every_command_that_may_write() {
    for tool in [
        "Write",
        "Edit",
        "MultiEdit",
        "NotebookEdit",
        "acp:edit",
        "acp:delete",
        "acp:move",
    ] {
        assert!(read_only_refuses(tool, None).is_some(), "{tool}");
    }
    for (tool, command) in [
        ("Bash", Some("echo x > a.txt")),
        ("Bash", Some("cat a.txt; rm a.txt")),
        ("Bash", Some("make test")),
        ("Bash", None),
        ("acp:execute", Some("sed -i s/a/b/ a.txt")),
        ("acp:execute", None),
        ("KillShell", None),
    ] {
        assert!(
            read_only_refuses(tool, command).is_some(),
            "{tool} {command:?}"
        );
    }
    // What only reads is left to the person's rules, as in any turn; so is a tool that is neither.
    for (tool, command) in [
        ("Bash", Some("cat a.txt | head -5")),
        ("acp:execute", Some("ls -la")),
        ("Read", None),
        ("Grep", None),
        ("acp:read", None),
        ("WebFetch", None),
        (QUESTION_TOOL, None),
    ] {
        assert_eq!(read_only_refuses(tool, command), None, "{tool} {command:?}");
    }
}

#[test]
fn a_command_that_only_reads_goes_ahead_unless_the_rules_say_otherwise() {
    let d = Rules::default();
    let run = |c: &str, r: &Rules| decide("Bash", Some(c), &[], r);
    assert_eq!(run("cat a.txt | head -5", &d), Decision::Allow(READS));
    assert_eq!(
        decide("acp:execute", Some("ls -la"), &[], &d),
        Decision::Allow(READS)
    );
    assert_eq!(run("cat a.txt; rm a.txt", &d), Decision::Ask);
    assert_eq!(decide("Bash", None, &[], &d), Decision::Ask);
    let ask = with(&[(READ_COMMANDS_VAR, "ask")]).unwrap();
    assert!(!ask.read_commands);
    assert_eq!(run("ls", &ask), Decision::Ask);
    let deny = with(&[("WORKROOM_RULES_COMMANDS", "deny")]).unwrap();
    assert!(
        matches!(run("ls", &deny), Decision::Deny(_)),
        "a refusal of commands refuses reading ones too"
    );
    assert!(with(&[(READ_COMMANDS_VAR, "deny")])
        .unwrap_err()
        .contains("allow or ask"));
}

#[test]
fn a_project_grant_holds_in_every_task_and_says_so() {
    let g = Grant {
        tool: "Write".into(),
        prefix: String::new(),
        project: true,
    };
    assert_eq!(
        decide("Write", None, std::slice::from_ref(&g), &Rules::default()),
        Decision::Allow("allowed for this project by a person")
    );
    assert_eq!(
        decide("Write", None, &[g, Grant::task("Write")], &Rules::default()),
        Decision::Allow("allowed for the rest of this task by a person")
    );
}

#[test]
fn workroom_s_own_message_tools_are_not_asked_about_but_a_look_alike_is() {
    let refuse_all = Rules {
        other_tools: Answer::Deny,
        ..Rules::default()
    };
    for tool in ["mcp__workroom__send_message", "mcp__workroom__list_peers"] {
        assert_eq!(
            decide(tool, None, &[], &Rules::default()),
            Decision::Allow(WORKROOM_TOOLS_ALLOWED)
        );
        assert_eq!(
            decide(tool, None, &[], &refuse_all),
            Decision::Allow(WORKROOM_TOOLS_ALLOWED)
        );
    }
    for tool in [
        "mcp__workroom_x__send",
        "mcp__workroomx__send",
        "workroom__send",
    ] {
        assert_ne!(
            decide(tool, None, &[], &Rules::default()),
            Decision::Allow(WORKROOM_TOOLS_ALLOWED),
            "{tool}"
        );
    }
}
