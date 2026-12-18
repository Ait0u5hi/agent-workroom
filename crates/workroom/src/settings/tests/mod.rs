use super::*;

mod accounts;
mod agents;
mod cli;
mod named;
mod table;

fn from(text: &str) -> Result<Settings, String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let path =
        std::env::temp_dir().join(format!("workroom-settings-{}-{n}.toml", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let s = Settings::load_from(Some(path.clone()));
    let _ = std::fs::remove_file(path);
    s
}

#[test]
fn a_file_is_read_with_its_tables() {
    let s = from("port = 7500\n[agent]\negress = \"\"\ntools = \"/opt/node\"\n").unwrap();
    assert_eq!(s.file_value("port").as_deref(), Some("7500"));
    assert_eq!(s.file_value("agent.egress").as_deref(), Some(""));
    assert_eq!(s.file_value("agent.tools").as_deref(), Some("/opt/node"));
    assert_eq!(s.file_value("agent.program"), None);
}

/// Setup's side panel shows the file's lines as the file has them: a number with no quotes, a string in them.
#[test]
fn a_value_is_shown_as_the_file_writes_it() {
    let s = from("port = 7595 # the page\n[agent]\negress = \"\"\ndefault = \"local\"\n").unwrap();
    assert_eq!(s.file_text("port").as_deref(), Some("7595"));
    assert_eq!(s.file_text("agent.egress").as_deref(), Some("\"\""));
    assert_eq!(s.file_text("agent.default").as_deref(), Some("\"local\""));
    assert_eq!(s.file_text("agent.program"), None);
}

#[test]
fn an_unknown_key_or_a_value_that_is_not_plain_refuses_the_whole_file() {
    assert!(from("prot = 7500\n")
        .unwrap_err()
        .contains("no setting prot"));
    assert!(from("[agent]\negres = \"x\"\n")
        .unwrap_err()
        .contains("no setting agent.egres"));
    assert!(from("[agent]\ntools = [\"/a\"]\n")
        .unwrap_err()
        .contains("must be a string"));
    assert!(from("port = \n").unwrap_err().contains("is not TOML"));
}

#[test]
fn a_retired_setting_is_read_past_and_does_nothing() {
    let s = from(
        "[rules]\nfinish_unreviewed = \"deny\"\n\n[projects.\"/srv/p\"]\nrules.finish_unreviewed = \"deny\"\n",
    )
    .unwrap();
    assert_eq!(s.file_value("rules.edits"), None);
    assert!(!SETTINGS.iter().any(|s| RETIRED.contains(&s.key)));
    assert!(!PROJECT_KEYS.iter().any(|k| RETIRED.contains(k)));
}

#[test]
fn a_missing_file_is_an_empty_one() {
    let s = Settings::load_from(Some(PathBuf::from("/nonexistent/workroom/config.toml"))).unwrap();
    assert_eq!(s.file_value("home"), None);
}

#[test]
fn a_change_keeps_the_rest_of_the_file_and_its_comments() {
    let mut s = from("# mine\nport = 7500\n").unwrap();
    s.put("agent.egress", Some("api.anthropic.com:443"));
    s.put("port", Some("7600"));
    let text = s.doc.to_string();
    assert!(text.contains("# mine"), "{text}");
    assert!(text.contains("port = 7600"), "{text}");
    assert!(
        text.contains("[agent]\negress = \"api.anthropic.com:443\""),
        "{text}"
    );
    s.put("agent.egress", None);
    assert_eq!(s.file_value("agent.egress"), None);
    s.put("agent.tools", None);
    assert_eq!(s.file_value("agent.tools"), None);
}

#[test]
fn a_table_written_inline_is_changed_in_place() {
    let mut s = from("agent = { egress = \"\", tools = \"/opt/node\" }\n").unwrap();
    s.put("agent.program", Some("/usr/bin/claude"));
    assert_eq!(
        s.file_value("agent.egress").as_deref(),
        Some(""),
        "{}",
        s.doc
    );
    assert_eq!(
        s.file_value("agent.program").as_deref(),
        Some("/usr/bin/claude")
    );
    s.put("agent.egress", None);
    assert_eq!(s.file_value("agent.egress"), None, "{}", s.doc);
    assert_eq!(s.file_value("agent.tools").as_deref(), Some("/opt/node"));
}

#[test]
fn hooks_are_tables_of_the_file_with_no_key_in_them() {
    let s = from(
        "[hooks.inbox]\nproject = \"/srv/work/letter\"\nworkflow = \"triage\"\norg = \"newsroom\"\ntitle = \"/issue/title\"\n\n\
         [hooks.plain]\nproject = \"/srv/work/game\"\n",
    )
    .unwrap();
    assert_eq!(s.hook_ids(), ["inbox", "plain"]);
    let inbox = s.hook_text("inbox").unwrap();
    assert_eq!(
        (
            inbox.project.as_str(),
            inbox.workflow.as_str(),
            inbox.org.as_str(),
            inbox.title.as_str()
        ),
        ("/srv/work/letter", "triage", "newsroom", "/issue/title")
    );
    assert_eq!(
        s.hooks()["plain"],
        HookText {
            project: "/srv/work/game".into(),
            ..HookText::default()
        }
    );
    // A key, or any other thing a hook does not have, refuses the file: a hook's key is never a setting.
    for (text, said) in [
        (
            "[hooks.a]\nproject = \"/p\"\nsecret = \"whsec_abc\"\n",
            "secret in [hooks.a] is not something a hook has",
        ),
        (
            "[hooks.a]\nproject = \"/p\"\nkey = \"x\"\n",
            "is not something a hook has",
        ),
        ("[hooks.a]\nworkflow = \"w\"\n", "names no project"),
        (
            "[hooks.a]\nproject = \"relative\"\n",
            "a project's absolute folder",
        ),
        (
            "[hooks.a]\nproject = \"/p\"\nworkflow = \"Not A Word\"\n",
            "a workflow's id",
        ),
        (
            "[hooks.a]\nproject = \"/p\"\ntitle = \"issue.title\"\n",
            "a JSON pointer",
        ),
        (
            "[hooks.a]\nproject = \"/p\"\norg = \"../x\"\n",
            "an organization's id",
        ),
        ("[hooks.a]\nproject = 7\n", "must be a string"),
        ("[hooks.\"../x\"]\nproject = \"/p\"\n", "a hook's id is"),
        ("[hooks.UPPER]\nproject = \"/p\"\n", "a hook's id is"),
        ("hooks = \"x\"\n", "a table of webhooks"),
    ] {
        let e = from(text).expect_err(text);
        assert!(e.contains(said), "{text}: {e}");
    }
    // Written as its own table, changed in place, and taken out with the rest kept.
    let mut s = from("# mine\nport = 7500\n").unwrap();
    s.put_hook(
        "inbox",
        Some(&HookText {
            project: "/srv/p".into(),
            title: "/t".into(),
            ..HookText::default()
        }),
    );
    assert_eq!(
        s.doc.to_string(),
        "# mine\nport = 7500\n\n[hooks.inbox]\nproject = \"/srv/p\"\ntitle = \"/t\"\n"
    );
    s.put_hook(
        "inbox",
        Some(&HookText {
            project: "/srv/p".into(),
            workflow: "w".into(),
            ..HookText::default()
        }),
    );
    assert_eq!(s.hook_text("inbox").unwrap().title, "");
    assert_eq!(s.hook_text("inbox").unwrap().workflow, "w");
    check_doc(&s.doc, Path::new("x")).unwrap();
    s.put_hook("inbox", None);
    assert_eq!(s.doc.to_string(), "# mine\nport = 7500\n");
}

#[test]
fn nothing_starts_by_itself_unless_the_machines_settings_say_so() {
    if std::env::var_os("WORKROOM_INTAKE_SCHEDULES").is_some()
        || std::env::var_os("WORKROOM_INTAKE_HOOKS_START").is_some()
    {
        return;
    }
    let none = from("").unwrap();
    assert!(!none.schedules_on() && !none.hooks_run());
    let on = from("[intake]\nschedules = \"on\"\nhooks_start = \"run\"\n").unwrap();
    assert!(on.schedules_on() && on.hooks_run());
    let off = from("[intake]\nschedules = \"off\"\nhooks_start = \"wait\"\n").unwrap();
    assert!(!off.schedules_on() && !off.hooks_run());
    // Any other word is not "on": it is refused when it is saved, and starts nothing if it is in the file.
    let odd = from("[intake]\nschedules = \"yes\"\nhooks_start = \"go\"\n").unwrap();
    assert!(!odd.schedules_on() && !odd.hooks_run());
    for key in [INTAKE_SCHEDULES, INTAKE_HOOKS_START] {
        assert!(
            setting(key).is_some_and(|s| s.widening),
            "{key} shows Before you start again"
        );
        assert!(
            !PROJECT_KEYS.contains(&key),
            "{key} is the machine's, not a project's"
        );
    }
    // The word a schedule names a project by is a word of the project's table, and no setting of its agents.
    let mut s = from("[projects.\"/srv/work/letter\"]\norg = \"newsroom\"\n").unwrap();
    s.put_project_intake("/srv/work/letter", Some("letters"));
    s.put_project_intake("/srv/work/game", Some("game"));
    assert_eq!(
        s.project_intakes().into_iter().collect::<Vec<_>>(),
        [
            ("/srv/work/game".to_string(), "game".to_string()),
            ("/srv/work/letter".to_string(), "letters".to_string())
        ]
    );
    assert!(
        s.project_dirs().is_empty(),
        "it gives a project no settings of its own"
    );
    check_doc(&s.doc, Path::new("x")).unwrap();
    s.put_project_intake("/srv/work/game", None);
    assert_eq!(s.project_intakes().len(), 1);
    let e = from("[projects.\"/srv/p\"]\nintake = \"/srv/other\"\n").unwrap_err();
    assert!(e.contains("the word schedules name this project by"), "{e}");
}

#[test]
fn a_flag_wins_and_every_setting_says_what_decided_it() {
    let s = from("port = 7500\n[agent]\ntools = \"/opt/node\"\n").unwrap();
    let r = s.resolve(&[("home", "/srv/w".into())]);
    assert_eq!(r.len(), SETTINGS.len());
    let at = |k: &str| r.iter().find(|x| x.key == k).unwrap().clone();
    assert_eq!(
        (at("home").value.as_deref(), at("home").by),
        (Some("/srv/w"), "flag")
    );
    // WORKROOM_PORT and WORKROOM_AGENT_TOOLS are not set by the test runner.
    if std::env::var_os("WORKROOM_PORT").is_none() {
        assert_eq!(
            (at("port").value.as_deref(), at("port").by),
            (Some("7500"), "file")
        );
    }
    if std::env::var_os("WORKROOM_AGENT_EXTRA_RO").is_none() {
        assert_eq!(
            (at("agent.extra_ro").value, at("agent.extra_ro").by),
            (None, "default")
        );
    }
}

#[test]
fn a_project_is_in_one_organization_which_is_no_setting_of_its_own() {
    let s = from(
        "[projects.\"/srv/letter\"]\norg = \"newsroom\"\n[projects.\"/srv/game\"]\norg = \"studio\"\nrules.commands = \"ask\"\n",
    )
    .unwrap();
    assert_eq!(s.project_org("/srv/letter"), "newsroom");
    assert_eq!(s.project_org("/srv/elsewhere"), crate::orgs::DEFAULT);
    // The organization changes nothing an agent runs with: a project with only that has no settings of its own.
    assert_eq!(s.project_dirs(), vec!["/srv/game".to_string()]);
    assert!(s.project_values("/srv/letter").is_empty());
    assert_eq!(
        s.project_orgs().into_iter().collect::<Vec<_>>(),
        [
            ("/srv/game".to_string(), "studio".to_string()),
            ("/srv/letter".to_string(), "newsroom".to_string())
        ]
    );
    for bad in [
        "org = \"News Room\"",
        "org = \"../x\"",
        "org = \"\"",
        "org = 3",
        "org.id = \"x\"",
    ] {
        let said = from(&format!("[projects.\"/srv/letter\"]\n{bad}\n")).unwrap_err();
        assert!(said.contains("org"), "{bad}: {said}");
    }
    let mut s = from("").unwrap();
    s.put_project_org("/srv/letter", Some("newsroom"));
    assert_eq!(
        s.doc.to_string(),
        "[projects.\"/srv/letter\"]\norg = \"newsroom\"\n"
    );
    s.put_project("/srv/letter", "rules.commands", Some("ask"));
    s.put_project_org("/srv/letter", None);
    assert_eq!(s.project_org("/srv/letter"), crate::orgs::DEFAULT);
    // The workflow a project names is a second such word, beside its organization.
    assert_eq!(s.project_workflow("/srv/notes"), None);
    s.put_project_workflow("/srv/notes", Some("draft-and-check"));
    s.put_project_org("/srv/notes", Some("newsroom"));
    assert_eq!(
        s.project_workflow("/srv/notes").as_deref(),
        Some("draft-and-check")
    );
    assert_eq!(
        s.project_workflows().into_iter().collect::<Vec<_>>(),
        [("/srv/notes".to_string(), "draft-and-check".to_string())]
    );
    assert!(
        !s.project_dirs().contains(&"/srv/notes".to_string()),
        "neither is a setting of the project's agents"
    );
    s.put_project_workflow("/srv/notes", None);
    assert_eq!(s.project_workflow("/srv/notes"), None);
    assert_eq!(s.project_org("/srv/notes"), "newsroom");
    s.put_project_org("/srv/notes", None);
    for bad in [
        "workflow = \"Draft\"",
        "workflow = \"../x\"",
        "workflow = \"\"",
        "workflow = 3",
        "workflow.id = \"x\"",
    ] {
        let said = from(&format!("[projects.\"/srv/letter\"]\n{bad}\n")).unwrap_err();
        assert!(said.contains("workflow"), "{bad}: {said}");
    }
    assert_eq!(
        s.project_value("/srv/letter", "rules.commands").as_deref(),
        Some("ask")
    );
    s.put_project("/srv/letter", "rules.commands", None);
    assert_eq!(s.doc.to_string(), "");
}

#[test]
fn host_is_an_address() {
    let s = from("").unwrap();
    assert_eq!(parse_host("0.0.0.0").unwrap().to_string(), "0.0.0.0");
    assert_eq!(parse_host("[::]").unwrap().to_string(), "::");
    assert_eq!(parse_host("localhost").unwrap().to_string(), "127.0.0.1");
    assert!(parse_host("example.org").is_err());
    assert_eq!(
        host(Some("192.0.2.20".into()), &s).unwrap().to_string(),
        "192.0.2.20"
    );
    if std::env::var_os("WORKROOM_HOST").is_none() {
        assert!(host(None, &s).unwrap().is_loopback());
    }
}

/// A home folder with a data folder, a project, a stand-in agent program and two login folders with a sign-in
/// file each, by its real path.
fn accounts_home(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "workroom-settings-accounts-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    for d in [
        "data",
        "site",
        "bin",
        ".claude",
        "logins/work",
        "logins/team",
    ] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    for f in [
        "bin/agent",
        ".claude/.credentials.json",
        "logins/work/.credentials.json",
        "logins/team/config.json",
    ] {
        std::fs::write(base.join(f), "").unwrap();
    }
    std::fs::canonicalize(base).unwrap()
}

#[test]
fn a_project_setting_is_written_under_the_project_and_taken_out_with_it() {
    let mut s = from("# mine\nport = 7500\n").unwrap();
    s.put_project("/srv/game", "agent.egress", Some("apis.roblox.com:443"));
    s.put_project("/srv/game", "rules.commands", Some("allow"));
    let text = s.doc.to_string();
    assert!(
        text.contains(
            "[projects.\"/srv/game\"]\nagent.egress = \"apis.roblox.com:443\"\nrules.commands = \"allow\"\n"
        ) && !text.contains("[projects]\n")
            && text.contains("# mine"),
        "{text}"
    );
    let again = from(&text).unwrap();
    assert_eq!(
        again
            .project_value("/srv/game", "rules.commands")
            .as_deref(),
        Some("allow")
    );
    s.put_project("/srv/game", "agent.egress", None);
    s.put_project("/srv/game", "rules.commands", None);
    let text = s.doc.to_string();
    assert!(
        !text.contains("projects") && text.contains("port = 7500"),
        "{text}"
    );
    s.put_project("/srv/none", "rules.edits", None);
    assert!(!s.doc.to_string().contains("projects"));
}

#[test]
fn a_project_table_with_a_setting_it_cannot_have_refuses_the_whole_file() {
    for (text, says) in [
        (
            "[projects.\"/srv/g\"]\nagent.login_file = \"/bin/sh\"\n",
            "agent.login_file in",
        ),
        ("[projects.\"/srv/g\"]\nhome = \"/x\"\n", "home in"),
        (
            "[projects.\"/srv/g\"]\nrules.comands = \"allow\"\n",
            "rules.comands in",
        ),
        (
            "[projects.\"srv/g\"]\nrules.edits = \"allow\"\n",
            "absolute folder",
        ),
        (
            "[projects.\"/srv/g\"]\nrules.edits = 1\n",
            "must be a string",
        ),
        ("projects = \"/srv/g\"\n", "table of project folders"),
    ] {
        let e = from(text).unwrap_err();
        assert!(e.contains(says), "{text}: {e}");
    }
}

/// A settings file of its own that `check_all` passes wherever the tests run: an ACP agent whose program is this
/// test binary, a data folder of its own, and one local-model account. Both stay until [`AccountCli`] is dropped.
struct AccountCli {
    path: PathBuf,
    data: PathBuf,
}

impl AccountCli {
    fn new() -> AccountCli {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let at = |what: &str| {
            std::env::temp_dir().join(format!(
                "workroom-account-cli-{what}-{}-{n}",
                std::process::id()
            ))
        };
        let (path, data) = (at("file.toml"), at("data"));
        std::fs::write(
            &path,
            format!(
                "agent.kind = \"acp\"\nagent.program = {:?}\nhome = {:?}\n\n\
                 [accounts.local]\n\
                 kind = \"claude\"\n\
                 base_url = \"http://127.0.0.1:8010\"\n\
                 model = \"m\"\n",
                std::env::current_exe().unwrap(),
                data
            ),
        )
        .unwrap();
        AccountCli { path, data }
    }

    fn settings(&self) -> Settings {
        Settings::load_from(Some(self.path.clone())).unwrap()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.path).unwrap()
    }
}

impl Drop for AccountCli {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir_all(&self.data);
    }
}
