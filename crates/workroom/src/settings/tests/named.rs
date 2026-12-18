//! The named tables: accounts, budgets and tools, read, checked and written.

use super::*;

#[test]
fn accounts_are_tables_of_the_file_each_checked() {
    let me = accounts_home("read");
    let data = me.join("data");
    let read =
        |text: &str| from(text).and_then(|s| accounts_of(&s, Some(&me), &data, &[me.join("site")]));
    let got = read(
        "[accounts.work]\nkind = \"claude\"\nlabel = \"Work plan\"\nlogin_dir = \"~/logins/work\"\n\n\
         [accounts.team]\nkind = \"copilot\"\nlogin_dir = \"~/logins/team\"\nprogram = \"/opt/copilot\"\n\n\
         [accounts.agy-main]\nkind = \"antigravity\"\n",
    )
    .unwrap();
    assert_eq!(
        got.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["work", "team", "agy-main"]
    );
    assert_eq!(
        (got[0].kind, got[0].name(), got[0].login_file()),
        (
            AgentKind::Claude,
            "Work plan".to_string(),
            Some(me.join("logins/work/.credentials.json"))
        )
    );
    assert_eq!(got[1].program.as_deref(), Some("/opt/copilot"));
    assert_eq!(
        got[1].login_file(),
        Some(me.join("logins/team/config.json"))
    );
    assert_eq!(
        (got[2].login_dir.clone(), got[2].login_file()),
        (None, None)
    );
    assert_eq!(read("port = 7500\n").unwrap(), vec![]);
    let full = me.join("logins/work");
    let full = full.to_str().unwrap();
    for (text, why) in [
        ("accounts = \"work\"\n".to_string(), "a table of accounts"),
        ("[accounts]\nwork = \"claude\"\n".into(), "must be a table"),
        ("[accounts.Work]\nkind = \"claude\"\n".into(), "lower-case"),
        (
            "[accounts.claude]\nkind = \"claude\"\n".into(),
            "default login",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nreach = \"x\"\n".into(),
            "not something an account has",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\ntoken = \"x\"\n".into(),
            "never written in the settings file",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = 7\n".into(),
            "string in quotes",
        ),
        ("[accounts.work]\nlabel = \"x\"\n".into(), "needs its kind"),
        (
            "[accounts.work]\nkind = \"gemini\"\n".into(),
            "kind is one of",
        ),
        (
            "[accounts.agy]\nkind = \"antigravity\"\nlogin_dir = \"~/logins/agy\"\n".into(),
            "one login of this machine",
        ),
        (
            "[accounts.other]\nkind = \"acp\"\n".into(),
            "needs its program",
        ),
        (
            "[accounts.other]\nkind = \"acp\"\nprogram = \"/opt/a\"\nlogin_dir = \"~/logins/a\"\n"
                .into(),
            "has no login_dir",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"/etc/claude\"\n".into(),
            "inside your home",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"logins/work\"\n".into(),
            "absolute path",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/data/logins\"\n".into(),
            "data folder",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/site/.login\"\n".into(),
            "the project",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/.claude\"\n".into(),
            "default folder",
        ),
        (
            format!(
                "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n\n\
                 [accounts.again]\nkind = \"claude\"\nlogin_dir = \"{full}\"\n"
            ),
            "the same login as the account work",
        ),
        (
            format!(
                "[accounts.work]\nkind = \"claude\"\nlabel = \"{}\"\n",
                "x".repeat(61)
            ),
            "at most 60",
        ),
    ] {
        let said = read(&text).unwrap_err();
        assert!(said.contains(why), "{text:?}: {said}");
    }
    // A project with settings of its own in the file counts as a project, with none handed in.
    let s = from(&format!(
        "[projects.\"{}\"]\nrules.commands = \"allow\"\n\n[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/site/x\"\n",
        me.join("site").display()
    ))
    .unwrap();
    assert!(accounts_of(&s, Some(&me), &data, &[])
        .unwrap_err()
        .contains("the project"));
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn budgets_are_tables_of_the_file_each_checked_and_written_with_numbers_as_numbers() {
    let s = from(
        "[budgets.month]\nscope = \"account:claude\"\nmeasure = \"usd\"\nlimit = 12.5\nperiod = \"month\"\n\n\
         [budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = \"30\"\nperiod = \"total\"\nwarn_at = 90\n",
    )
    .unwrap();
    let all = s.budgets().unwrap();
    assert_eq!(s.budget_ids(), ["month", "each"]);
    assert_eq!(
        (all[0].limit, all[0].warn_at, all[1].limit, all[1].warn_at),
        (12.5, 80, 30.0, 90)
    );
    // A budget that cannot be read refuses the whole file: a mistyped limit is not no limit.
    for (text, why) in [
        ("budgets = \"month\"\n", "a table of budgets"),
        ("[budgets]\nmonth = 5\n", "must be a table"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\ncap = 3\n", "not something a budget has"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = true\nperiod = \"day\"\n", "a string in quotes or a number"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = \"plenty\"\nperiod = \"day\"\n", "above 0"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nperiod = \"day\"\n", "needs its limit"),
        ("[budgets.m]\nscope = \"everything\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\n", "scope is"),
        ("[budgets.M]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\n", "lower-case"),
    ] {
        let got = from(text).unwrap_err();
        assert!(got.contains(why), "{text}: {got}");
    }
    // Written, changed and taken out, with the rest of the file kept.
    let mut s = from("# mine\nport = 7500\n").unwrap();
    let text = |limit: &str, warn: &str| BudgetText {
        scope: "org:default".into(),
        measure: "usd".into(),
        limit: limit.into(),
        period: "week".into(),
        tz: "UTC".into(),
        warn_at: warn.into(),
    };
    s.put_budget("week", Some(&text("5", "")));
    assert_eq!(
        s.doc.to_string(),
        "# mine\nport = 7500\n\n[budgets.week]\nscope = \"org:default\"\nmeasure = \"usd\"\nlimit = 5\nperiod = \"week\"\ntz = \"UTC\"\n"
    );
    s.put_budget("week", Some(&text("7.5", "90")));
    let written = s.doc.to_string();
    assert!(
        written.contains("limit = 7.5\n") && written.contains("warn_at = 90\n"),
        "{written}"
    );
    assert_eq!(s.budget_text("week"), Some(text("7.5", "90")));
    assert!(check_doc(&s.doc, Path::new("x")).is_ok());
    s.put_budget("week", None);
    assert_eq!(s.doc.to_string(), "# mine\nport = 7500\n");
}

#[test]
fn tools_are_tables_of_the_file_each_checked() {
    let home = accounts_home("mcp");
    let data = home.join("data");
    let kept = vec![home.join("logins/work")];
    let read = |text: &str| from(text).and_then(|s| mcp_of(&s, Some(&home), &data, &kept));
    let both = read(
        "[mcp.docs]\ncommand = \"/opt/mcp/docs-server\"\nargs = [\"--root\", \"/srv/docs\"]\nenv = { DOCS_LANG = \"en\" }\n\n\
         [mcp.search]\nurl = \"https://mcp.example.com/mcp\"\n",
    )
    .unwrap();
    assert_eq!(
        both.iter()
            .map(|m| (m.id.as_str(), m.kind()))
            .collect::<Vec<_>>(),
        [("docs", "stdio"), ("search", "http")]
    );
    assert_eq!(both[1].place(), Some(("mcp.example.com".to_string(), 443)));
    assert_eq!(
        read("port = 7500\n").unwrap(),
        vec![],
        "no table is no tools"
    );
    // The shape of a table: the file is refused whole, as for any key this program does not know.
    for (text, why) in [
        ("mcp = \"docs\"\n", "is a table of tools"),
        (
            "[mcp]\ndocs = \"x\"\n",
            "must be a table with command, args, env, url",
        ),
        ("[mcp.Docs]\ncommand = \"/opt/x\"\n", "not a tool's id"),
        (
            "[mcp.workspace]\ncommand = \"/opt/x\"\n",
            "keeps for a server of its own",
        ),
        // A tool of this name from before Workroom took it: the refusal says how to rename it.
        (
            "[mcp.workroom]\ncommand = \"/opt/x\"\n",
            "[mcp.workroom]: \"workroom\" is the name of Workroom's own server now",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nheaders = { Authorization = \"x\" }\n",
            "no place for a key or a header",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\ntoken = \"x\"\n",
            "is not something a tool has",
        ),
        ("[mcp.docs]\ncommand = 7\n", "must be a string in quotes"),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nargs = \"--root /srv\"\n",
            "a list of strings",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nargs = [1]\n",
            "a list of strings",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nenv = [\"A\"]\n",
            "a table of strings",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nenv = { A = 1 }\n",
            "a table of strings",
        ),
    ] {
        let err = from(text).map(|_| ()).unwrap_err();
        assert!(err.contains(why), "{text}: {err}");
    }
    // What the values mean: refused with the table named.
    let made_up = format!("sk-{}", "Zz9x".repeat(6));
    for (text, why) in [
        ("[mcp.docs]\n".to_string(), "needs command"),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nurl = \"https://a.example\"\n".to_string(),
            "not both",
        ),
        (
            "[mcp.docs]\ncommand = \"bin/x\"\n".to_string(),
            "absolute path",
        ),
        (
            "[mcp.docs]\nurl = \"http://mcp.example.com/mcp\"\n".to_string(),
            "HTTPS only",
        ),
        (
            "[mcp.docs]\nurl = \"https://mcp.example.com/mcp?key=1\"\n".to_string(),
            "no question mark",
        ),
        (
            "[mcp.docs]\nurl = \"https://a:b@mcp.example.com/mcp\"\n".to_string(),
            "name or password",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nenv = { API_KEY = \"x\" }\n".to_string(),
            "looks like a credential by its name",
        ),
        (
            format!("[mcp.docs]\ncommand = \"/opt/x\"\nenv = {{ SETTING = \"{made_up}\" }}\n"),
            "looks like a key",
        ),
        (
            format!("[mcp.docs]\ncommand = \"/opt/x\"\nargs = [\"{made_up}\"]\n"),
            "looks like it holds a key",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nargs = [\"--token\", \"x\"]\n".to_string(),
            "looks like it holds a key",
        ),
        (
            format!("[mcp.docs]\ncommand = \"{}/.claude/x\"\n", home.display()),
            "~/.claude",
        ),
        (
            format!(
                "[mcp.docs]\ncommand = \"{}/logins/work/x\"\n",
                home.display()
            ),
            "one of your accounts",
        ),
        (
            format!("[mcp.docs]\ncommand = \"{}/data/x\"\n", home.display()),
            "data folder",
        ),
    ] {
        let err = read(&text).unwrap_err();
        assert!(
            err.starts_with("[mcp.docs]: ") && err.contains(why),
            "{text}: {err}"
        );
    }
    // A program that is not installed yet does not stop the settings: it is said when a task would use it.
    assert!(read("[mcp.docs]\ncommand = \"/opt/not-there-yet\"\n").is_ok());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_tool_is_written_as_its_own_table_and_taken_out_with_the_rest_kept() {
    let mut s = from("# mine\nport = 7500\n\n[agent]\nkinds = \"copilot\"  # more\n").unwrap();
    let docs = McpText {
        command: "/opt/mcp/docs-server".into(),
        args: vec!["--root".into(), "/srv/docs".into()],
        env: vec![("DOCS_LANG".into(), "en".into())],
        url: String::new(),
    };
    s.put_mcp("docs", Some(&docs));
    let text = s.doc.to_string();
    assert!(
        text.contains(
            "[mcp.docs]\ncommand = \"/opt/mcp/docs-server\"\nargs = [\"--root\", \"/srv/docs\"]\nenv = { DOCS_LANG = \"en\" }\n"
        ) && !text.contains("url")
            && !text.contains("[mcp]\n"),
        "{text}"
    );
    assert!(text.starts_with("# mine\nport = 7500\n") && text.contains("# more"));
    check_doc(&s.doc, Path::new("x")).unwrap();
    assert_eq!(s.mcp_ids(), ["docs"]);
    assert_eq!(s.mcp_text("docs"), Some(docs));
    let search = McpText {
        url: "https://mcp.example.com/mcp".into(),
        ..McpText::default()
    };
    // A change in place: what is emptied is taken out.
    s.put_mcp("docs", Some(&search));
    let text = s.doc.to_string();
    assert!(
        text.contains("[mcp.docs]\nurl = \"https://mcp.example.com/mcp\"\n")
            && !text.contains("command")
            && !text.contains("args")
            && !text.contains("env"),
        "{text}"
    );
    s.put_mcp("docs", None);
    let text = s.doc.to_string();
    assert!(
        !text.contains("mcp") && text.contains("kinds = \"copilot\""),
        "{text}"
    );
    s.put_mcp("gone", None);
    assert_eq!(s.mcp_text("docs"), None);
}

#[test]
fn an_account_is_written_as_its_own_table_and_taken_out_with_the_rest_kept() {
    let mut s = from("# mine\nport = 7500\n\n[agent]\nkinds = \"copilot\"  # more\n").unwrap();
    let work = AccountText {
        kind: "claude".into(),
        label: "Work plan".into(),
        login_dir: "~/.claude-work".into(),
        ..AccountText::default()
    };
    s.put_account("work", Some(&work));
    let text = s.doc.to_string();
    assert!(
        text.contains(
            "[accounts.work]\nkind = \"claude\"\nlabel = \"Work plan\"\nlogin_dir = \"~/.claude-work\"\n"
        ) && !text.contains("program")
            && !text.contains("[accounts]\n"),
        "{text}"
    );
    assert!(text.starts_with("# mine\nport = 7500\n") && text.contains("# more"));
    check_doc(&s.doc, Path::new("x")).unwrap();
    assert_eq!(s.account_ids(), ["work"]);
    assert_eq!(s.account_text("work"), Some(work.clone()));
    // A change in place: an emptied value is taken out, the rest stays.
    s.put_account(
        "work",
        Some(&AccountText {
            label: String::new(),
            ..work
        }),
    );
    assert!(!s.doc.to_string().contains("label"));
    s.put_account("work", None);
    let text = s.doc.to_string();
    assert!(
        !text.contains("accounts") && text.contains("kinds = \"copilot\""),
        "{text}"
    );
    s.put_account("gone", None);
    assert_eq!(s.account_text("work"), None);
}
