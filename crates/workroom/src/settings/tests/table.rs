//! The settings table: one variable per key, its defaults, its words, and the README made from it.

use super::*;

#[test]
fn every_key_has_one_variable() {
    for Setting { key, var, .. } in SETTINGS {
        assert_eq!(env_of_key(key), Some(var));
        assert_eq!(key_of_env(var), Some(key));
    }
    for k in PROJECT_KEYS {
        assert!(
            setting(k).is_some_and(|s| s.widening),
            "a project's own setting widens: {k}"
        );
    }
    for (key, _) in CHOICE_LABELS {
        assert!(
            setting(key).is_some_and(|s| matches!(s.shape, Shape::Word(_))),
            "{key}"
        );
    }
    // The agent's rules are read by these names.
    for kind in agent::rules::Kind::ALL {
        let (key, var) = kind.setting();
        assert_eq!(env_of_key(key), Some(var));
    }
    assert_eq!(
        env_of_key("rules.read_commands"),
        Some(agent::rules::READ_COMMANDS_VAR)
    );
}

#[test]
fn the_lists_the_table_makes_are_the_ones_it_replaced() {
    let keys = |f: fn(&Setting) -> bool| -> Vec<&str> {
        SETTINGS.iter().filter(|s| f(s)).map(|s| s.key).collect()
    };
    assert_eq!(
        keys(|s| s.widening),
        [
            "agent.kind",
            "agent.kinds",
            "agent.program",
            "agent.args",
            "agent.login_file",
            "agent.egress",
            "agent.tools",
            "agent.extra_ro",
            "rules.edits",
            "rules.commands",
            "rules.read_commands",
            "rules.other_tools",
            INTAKE_SCHEDULES,
            INTAKE_HOOKS_START,
            MESSAGES_REACH,
        ]
    );
    assert_eq!(
        PROJECT_KEYS.join(", "),
        "agent.kind, agent.program, agent.args, agent.egress, agent.tools, agent.extra_ro, rules.edits, \
         rules.commands, rules.read_commands, rules.other_tools"
    );
    assert_eq!(
        FOLLOW_THE_KIND,
        [
            "WORKROOM_AGENT_PROGRAM",
            "WORKROOM_AGENT_ARGS",
            "WORKROOM_AGENT_LOGIN_FILE",
            "WORKROOM_AGENT_EGRESS"
        ]
    );
    let mut empty = EMPTY_IS_DEFAULT.to_vec();
    empty.sort();
    assert_eq!(
        empty,
        [
            "agent.default",
            "agent.kind",
            "agent.program",
            "agent.quiet_minutes",
            "agent.warm_minutes",
            "backup.keep",
            "base.check_remote",
            "home",
            "host",
            "https.serve",
            "intake.hooks_start",
            "intake.schedules",
            "messages.reach",
            "port",
            "rules.commands",
            "rules.edits",
            "rules.other_tools",
            "rules.read_commands",
        ]
    );
    assert_eq!(
        keys(|s| s.at_start),
        [
            "home",
            "host",
            "port",
            "https.serve",
            "https.cert",
            "https.key",
            "https.names"
        ]
    );
    assert_eq!(
        keys(|s| s.terminal_only),
        [
            "home",
            "host",
            "https.serve",
            "https.cert",
            "https.key",
            "https.names"
        ]
    );
    let choices: Vec<(&str, Vec<&str>)> = SETTINGS
        .iter()
        .filter_map(|s| s.choices().map(|c| (s.key, c)))
        .collect();
    assert_eq!(
        choices,
        [
            ("https.serve", vec!["auto", "on", "off"]),
            (
                "agent.kind",
                vec!["claude", "antigravity", "copilot", "acp"]
            ),
            ("base.check_remote", vec!["on", "update", "off"]),
            ("rules.edits", vec!["allow", "ask", "deny"]),
            ("rules.commands", vec!["allow", "ask", "deny"]),
            ("rules.read_commands", vec!["allow", "ask"]),
            ("rules.other_tools", vec!["allow", "ask", "deny"]),
            (INTAKE_SCHEDULES, vec!["off", "on"]),
            (INTAKE_HOOKS_START, vec!["wait", "run"]),
            (MESSAGES_REACH, vec!["project", "goal", "family", "off"]),
        ]
    );
    // Hermes Agent is a kind agent.kind takes, but runs only as an account: the page does not offer it.
    assert!(AgentKind::parse(Some("hermes")).is_ok());
    assert_eq!(
        check_value(setting("agent.kind").unwrap(), "hermes"),
        Ok(())
    );
}

#[test]
fn every_default_is_a_value_its_setting_takes_and_its_sentence_says_it() {
    for s in &SETTINGS {
        let Some(d) = s.default else { continue };
        check_value(s, d).unwrap_or_else(|why| panic!("{}: {why}", s.key));
        if let Some(words) = s.choices() {
            assert!(words.contains(&d), "{}: {d}", s.key);
        }
        assert!(
            s.what.contains(&format!("(default {d}")),
            "{}: its sentence says another default than {d}: {}",
            s.key,
            s.what
        );
        assert!(SECTIONS.iter().any(|(k, _)| *k == s.section), "{}", s.key);
    }
    assert_eq!(
        setting("port").unwrap().default,
        Some(crate::api::DEFAULT_PORT.to_string().as_str())
    );
    // The data folder's default is where `home_folder` looks: $XDG_DATA_HOME first.
    assert!(setting("home")
        .unwrap()
        .what
        .contains("$XDG_DATA_HOME/workroom, else ~/.local/share/workroom"));
    // What the accessors read when nothing is set is the table's default.
    let none = from("").unwrap();
    if std::env::var_os("WORKROOM_AGENT_QUIET_MINUTES").is_none() {
        assert_eq!(none.quiet_secs(), 30 * 60);
    }
    if std::env::var_os("WORKROOM_BACKUP_KEEP").is_none() {
        assert_eq!(none.backup_keep(), 7);
    }
    // A number over the most reads as the default too, as the file check would refuse it.
    let over = from("[agent]\nquiet_minutes = \"1441\"\n[backup]\nkeep = \"367\"\n").unwrap();
    if std::env::var_os("WORKROOM_AGENT_QUIET_MINUTES").is_none() {
        assert_eq!(over.quiet_secs(), 30 * 60);
    }
    if std::env::var_os("WORKROOM_BACKUP_KEEP").is_none() {
        assert_eq!(over.backup_keep(), 7);
    }
}

#[test]
fn messages_reach_is_one_of_its_words_and_another_is_refused() {
    if std::env::var_os("WORKROOM_MESSAGES_REACH").is_some() {
        return;
    }
    let t = AccountCli::new();
    assert_eq!(t.settings().messages_reach(), "project");
    // `workroom config set` refuses a word that is not one of them, and writes nothing.
    let before = t.text();
    let mut s = t.settings();
    assert_eq!(
        change(&mut s, MESSAGES_REACH, Some("everyone")),
        ExitCode::FAILURE
    );
    assert_eq!(t.text(), before);
    let mut s = t.settings();
    s.put(MESSAGES_REACH, Some("everyone"));
    assert_eq!(
        check_all(&s, Some(MESSAGES_REACH)).unwrap_err(),
        "messages.reach is project, goal, family or off, not \"everyone\""
    );
    for word in ["project", "goal", "family", "off", ""] {
        let mut s = t.settings();
        s.put(MESSAGES_REACH, Some(word));
        check_all(&s, Some(MESSAGES_REACH)).unwrap();
    }
    // One written into the file by hand is read as the narrowest.
    let mut s = t.settings();
    s.put(MESSAGES_REACH, Some("everyone"));
    assert_eq!(s.messages_reach(), "off");
    s.put(MESSAGES_REACH, Some("family"));
    assert_eq!(s.messages_reach(), "family");
    s.put(MESSAGES_REACH, Some(""));
    assert_eq!(s.messages_reach(), "project");
}

#[test]
fn a_word_none_of_its_settings_refuses_only_its_own_save_and_reads_as_the_narrowest() {
    if std::env::var_os("WORKROOM_MESSAGES_REACH").is_some() {
        return;
    }
    let t = AccountCli::new();
    let mut s = t.settings();
    // An old or hand-written word (`none` for off, say) does not stop a save of another setting, nor a reload.
    s.put(MESSAGES_REACH, Some("none"));
    s.put("port", Some("7481"));
    check_all(&s, Some("port")).unwrap();
    check_all(&s, None).unwrap();
    assert!(check_all(&s, Some(MESSAGES_REACH)).is_err());
    // What agents run with after that reload: the narrowest, not the wider value from before, and it is said.
    let agents = Agents::of(&s, None, &t.data).unwrap();
    assert_eq!(agents.messages_reach, "off");
    assert_eq!(
        word_warnings(&s).as_deref(),
        Some(
            "A setting holds a word it does not take: messages.reach is project, goal, family or off, not \"none\", \
             so it reads as off."
        )
    );
    s.put(MESSAGES_REACH, Some("family"));
    assert_eq!(word_warnings(&s), None);
}

#[test]
fn every_setting_with_words_to_choose_refuses_another_when_saved() {
    let t = AccountCli::new();
    for one in SETTINGS.iter().filter(|s| s.choices().is_some()) {
        if std::env::var_os(one.var).is_some() {
            continue;
        }
        let mut s = t.settings();
        s.put(one.key, Some("sometimes"));
        let why = check_all(&s, Some(one.key)).unwrap_err();
        assert!(why.contains(one.key), "{}: {why}", one.key);
    }
    for one in SETTINGS
        .iter()
        .filter(|s| matches!(s.shape, Shape::Count { .. }))
    {
        let mut s = t.settings();
        s.put(one.key, Some("many"));
        let why = check_all(&s, Some(one.key)).unwrap_err();
        assert!(why.contains("whole number"), "{}: {why}", one.key);
    }
}

/// The README's table of settings, made from [`SETTINGS`].
fn readme_table() -> String {
    let mut out = String::from(
        "| Setting | Variable | What it is | A project may set it |\n|---|---|---|---|\n",
    );
    for s in &SETTINGS {
        let mut what = s.what.chars();
        let first = what.next().map(|c| c.to_uppercase().to_string());
        out.push_str(&format!(
            "| `{}` | `{}` | {}{} |{}|\n",
            s.key,
            s.var,
            first.unwrap_or_default(),
            what.as_str(),
            if s.project { " yes " } else { " " }
        ));
    }
    out
}

/// The README's table of settings is the one [`SETTINGS`] makes. `WORKROOM_WRITE_README=1 cargo test -p workroom
/// readme_says` writes it there.
#[test]
fn readme_says_every_setting_as_the_table_does() {
    const START: &str = "<!-- settings: made from SETTINGS in crates/workroom/src/settings/table.rs; WORKROOM_WRITE_README=1 cargo test -p workroom readme_says writes it -->\n";
    const END: &str = "<!-- end of settings -->";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    let text = std::fs::read_to_string(&path).unwrap();
    let (Some(a), Some(b)) = (text.find(START), text.find(END)) else {
        panic!("README.md has no settings table between {START:?} and {END:?}");
    };
    // Blank lines around it, so the comments are blocks of their own beside the table.
    let made = format!("\n{}\n", readme_table());
    let now = &text[a + START.len()..b];
    if now != made && std::env::var_os("WORKROOM_WRITE_README").is_some() {
        let new = format!("{}{START}{made}{}", &text[..a], &text[b..]);
        std::fs::write(&path, new).unwrap();
        return;
    }
    assert_eq!(
        now, made,
        "README.md's settings table is not the one SETTINGS makes: WORKROOM_WRITE_README=1 cargo test -p workroom \
         readme_says writes it"
    );
}
