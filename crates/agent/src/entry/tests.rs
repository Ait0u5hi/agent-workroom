use super::*;

#[test]
fn a_sign_in_is_shown_by_a_second_name_and_taken_out_without_being_touched() {
    let base = std::env::temp_dir().join(format!("workroom-shown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("shown")).unwrap();
    let file = base.join("token");
    std::fs::write(&file, "secret").unwrap();
    // A link to the sign-in is followed first: the folder gets the file itself, never a link out of the sandbox.
    std::os::unix::fs::symlink(&file, base.join("via-link")).unwrap();
    let shown = SignInShown::try_new(&base.join("via-link"), &base.join("shown")).unwrap();
    assert!(!shown.is_shown(), "the trial name is taken away at once");
    shown.show().unwrap();
    let name = base.join("shown").join(SHOWN_LOGIN_NAME);
    let meta = std::fs::symlink_metadata(&name).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&name).unwrap(), "secret");
    shown.show().unwrap();
    shown.take_out().unwrap();
    shown.take_out().unwrap();
    assert!(!shown.is_shown());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "secret",
        "the person's file stays as it was"
    );
    assert!(SignInShown::try_new(&base.join("none"), &base.join("shown")).is_err());
    assert!(
        SignInShown::try_new(&base, &base.join("shown")).is_err(),
        "a folder is not a sign-in"
    );
    assert!(Path::new(FENCED_LOGIN_FILE) == Path::new(FENCED_LOGIN_DIR).join(SHOWN_LOGIN_NAME));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_sign_in_renewed_while_shown_is_shown_in_its_place() {
    let base = std::env::temp_dir().join(format!("workroom-renewed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("shown")).unwrap();
    let file = base.join("token");
    std::fs::write(&file, "old").unwrap();
    let shown = SignInShown::try_new(&file, &base.join("shown")).unwrap();
    shown.show().unwrap();
    let name = base.join("shown").join(SHOWN_LOGIN_NAME);
    assert!(!shown.refresh().unwrap(), "the same file is left as it is");
    // Renewed the way programs write it: a new file renamed over the old one.
    std::fs::write(base.join("token.tmp"), "new").unwrap();
    std::fs::rename(base.join("token.tmp"), &file).unwrap();
    assert_eq!(
        std::fs::read_to_string(&name).unwrap(),
        "old",
        "a second name keeps the old file"
    );
    assert!(shown.refresh().unwrap());
    assert_eq!(std::fs::read_to_string(&name).unwrap(), "new");
    assert!(!shown.refresh().unwrap());
    let names: Vec<_> = std::fs::read_dir(base.join("shown"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(
        names,
        [std::ffi::OsString::from(SHOWN_LOGIN_NAME)],
        "no other name is left in the folder"
    );
    shown.take_out().unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// A home folder with the places the rules know, a tool with `bin`, a tool without, and links.
fn people_home() -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let base = std::env::temp_dir().join(format!("workroom-tools-{}-{n}", std::process::id()));
    for d in [
        "me/node/bin",
        "me/plain",
        "me/.cargo/bin",
        "me/.ssh",
        "me/.local/share/workroom",
        "me/.local/bin",
        "me/signs",
        "me/brew/bin",
        "far/keys",
        "far/share",
    ] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    std::fs::write(base.join("me/signs/in.json"), "{}").unwrap();
    std::fs::write(base.join("me/brew/bin/socat"), "").unwrap();
    for (to, at) in [
        ("me/.ssh", "me/link-to-keys"),
        ("far/keys", "me/.gnupg"),
        ("me", "home-link"),
    ] {
        std::os::unix::fs::symlink(base.join(to), base.join(at)).unwrap();
    }
    std::fs::canonicalize(base).unwrap()
}

#[test]
fn a_tool_folder_is_taken_unless_it_meets_private_files() {
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    let sign_in = me.join("signs/in.json");
    let ask = |p: &str| tool_folder(p, Some(&me), &data, Some(&sign_in), &[]);
    let at = |p: &str| ask(me.join(p).to_str().unwrap());
    assert_eq!(at("node").unwrap(), me.join("node"));
    assert_eq!(at("plain").unwrap(), me.join("plain"));
    std::fs::create_dir(me.join(".m2")).unwrap();
    for (folder, why) in [
        ("", "whole home folder"),
        ("..", "whole home folder"),
        (".cargo", "~/.cargo"),
        (".cargo/bin", "~/.cargo"),
        ("link-to-keys", "~/.ssh"),
        (".local", "~/.local/share/keyrings"),
        (".local/share/workroom", "the data folder"),
        ("signs", "sign-in file"),
        ("signs/in.json", "not a folder"),
        (".m2", "~/.m2"),
        // ~/.gnupg is itself a link: the folder it leads to is refused by its own name too.
        ("../far/keys", "~/.gnupg"),
        ("../far", "~/.gnupg"),
        ("brew", "has a socat of its own"),
        ("gone", "No such file"),
    ] {
        let said = at(folder).unwrap_err();
        assert!(said.contains(why), "{folder}: {said}");
    }
    assert!(ask("/").unwrap_err().contains("whole home folder"));
    assert!(ask("node").unwrap_err().contains("absolute path"));
    // The home folder by the name of a link to it.
    let by_link = |p: &str| {
        let home = base.join("home-link");
        tool_folder(me.join(p).to_str().unwrap(), Some(&home), &data, None, &[])
    };
    assert!(by_link("node").is_ok());
    assert!(by_link("").unwrap_err().contains("whole home folder"));
    assert!(by_link(".cargo").unwrap_err().contains("~/.cargo"));
    // A private place that is not there yet, below a folder that is a link.
    std::fs::remove_dir_all(me.join(".local")).unwrap();
    std::fs::create_dir(me.join(".local")).unwrap();
    std::os::unix::fs::symlink(base.join("far/share"), me.join(".local/share")).unwrap();
    assert!(at("../far/share").unwrap_err().contains("keyrings"));
    let no_home = tool_folder(me.join("node").to_str().unwrap(), None, &data, None, &[]);
    assert!(no_home.unwrap_err().contains("HOME is not set"));
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_tool_folder_that_meets_a_second_accounts_sign_in_is_refused() {
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    // A second account's login folder, with a tool beside its sign-in and one inside it.
    for d in ["accounts/work/tools/bin", "accounts/tools/bin"] {
        std::fs::create_dir_all(me.join(d)).unwrap();
    }
    std::fs::write(me.join("accounts/work/.credentials.json"), "{}").unwrap();
    let default_sign_in = me.join("signs/in.json");
    let kept = vec![
        me.join("accounts/work"),
        me.join("accounts/work/.credentials.json"),
    ];
    let ask = |p: &str, kept: &[PathBuf]| {
        tool_folder(
            me.join(p).to_str().unwrap(),
            Some(&me),
            &data,
            Some(&default_sign_in),
            kept,
        )
    };
    // Without the accounts' places the rule knows the default sign-in only, and takes these folders.
    for folder in ["accounts", "accounts/work", "accounts/work/tools"] {
        assert!(ask(folder, &[]).is_ok(), "{folder}");
    }
    for folder in ["accounts", "accounts/work", "accounts/work/tools"] {
        let said = ask(folder, &kept).unwrap_err();
        assert!(
            said.contains("the sign-in of one of your accounts"),
            "{folder}: {said}"
        );
    }
    assert_eq!(
        ask("accounts/tools", &kept).unwrap(),
        me.join("accounts/tools")
    );
    // By the name of a link to the account's folder, too.
    std::os::unix::fs::symlink(me.join("accounts/work"), me.join("handy")).unwrap();
    assert!(ask("handy", &kept).is_err());
    // An agent that runs as the default login is held to the second account's places, at its start and before
    // each turn.
    let program = me.join("node/bin/agent");
    std::fs::write(&program, "").unwrap();
    let look = |tools: &Path, kept: &[PathBuf]| {
        let pairs = [
            (
                "WORKROOM_AGENT_PROGRAM".to_string(),
                program.to_string_lossy().into_owned(),
            ),
            (
                "WORKROOM_AGENT_TOOLS".to_string(),
                tools.to_string_lossy().into_owned(),
            ),
        ];
        agent_from_lookup(
            Some(&me),
            &data,
            &move |name| {
                pairs
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            },
            kept,
        )
    };
    let refused = look(&me.join("accounts"), &kept).unwrap_err();
    assert!(refused.contains("one of your accounts"), "{refused}");
    let mut agent = look(&me.join("accounts"), &[]).unwrap();
    assert_eq!(agent.check_tools(&data), Ok(()));
    agent.kept = kept;
    let later = agent.check_tools(&data).unwrap_err();
    assert!(later.contains("one of your accounts"), "{later}");
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn usr_local_bin_is_not_shown_so_a_program_there_is_bound_by_its_file_or_refused() {
    use crate::mcp::McpServer;
    // The fence puts a folder of its own over /usr/local/bin (`fence::bwrap`); the rest of /usr is shown.
    assert_eq!(host_of(Path::new("/usr/local/bin/x"), &[]), None);
    assert_eq!(host_of(Path::new("/usr/local/bin"), &[]), None);
    assert!(host_of(Path::new("/usr/local/lib/x"), &[]).is_some());
    assert!(host_of(Path::new("/usr/bin/x"), &[]).is_some());
    // A program of this machine's /usr/local/bin that is not a script, and not in /usr/bin as well.
    let Some(found) = std::fs::read_dir("/usr/local/bin")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().unwrap();
            std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
                && unseen_runner(p, &[]).is_none()
                && !Path::new("/usr/bin").join(name).exists()
                && p.to_str().is_some()
        })
    else {
        return;
    };
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    let agent = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/x/claude".into(),
        program_named: "/x/claude".into(),
        login_file: None,
        egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: Some(me.clone()),
        rules: crate::rules::Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let name = found.file_name().unwrap().to_str().unwrap();
    let by_name = McpServer::parse("local", name, &[], &[], "").unwrap();
    let err = agent.clone().with_mcp(&[by_name], &data).unwrap_err();
    assert!(
        err.contains("/usr/local/bin") && err.contains("does not show"),
        "{err}"
    );
    let by_path = McpServer::parse("local", found.to_str().unwrap(), &[], &[], "").unwrap();
    let with = agent.with_mcp(&[by_path], &data).unwrap();
    assert_eq!(
        with.mcp[0].command,
        format!("/opt/workroom/mcp-programs/local/{name}"),
        "shown by its one file, as the fence does not show it at its own path"
    );
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_tasks_tools_are_resolved_as_the_fence_shows_them_and_a_remote_one_widens_that_entry_alone() {
    use crate::mcp::McpServer;
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    for file in [
        "plain/docs-server",
        "node/bin/node-server",
        ".ssh/key-server",
        "signs/server",
    ] {
        std::fs::write(me.join(file), "#!/bin/sh\n").unwrap();
    }
    std::os::unix::fs::symlink(me.join(".ssh/key-server"), me.join("plain/innocent")).unwrap();
    let agent = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/x/claude".into(),
        program_named: "/x/claude".into(),
        login_file: Some(me.join("signs/in.json")),
        egress: vec![("api.anthropic.com".into(), 443)],
        extra_ro: vec![],
        tools: vec![me.join("node")],
        user_home: Some(me.clone()),
        rules: crate::rules::Rules::default(),
        kept: vec![me.join("signs")],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let program = |id: &str, command: &str| McpServer::parse(id, command, &[], &[], "").unwrap();
    let remote = McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp").unwrap();
    let own = me.join("plain/docs-server");
    let with = agent
        .clone()
        .with_mcp(
            &[
                program("docs", own.to_str().unwrap()),
                program(
                    "in-tools",
                    me.join("node/bin/node-server").to_str().unwrap(),
                ),
                program("by-name", "node-server"),
                program("system", "sh"),
                remote.clone(),
                remote.clone(),
            ],
            &data,
        )
        .unwrap();
    let shown: Vec<&str> = with.mcp.iter().map(|m| m.command.as_str()).collect();
    assert_eq!(
        shown[..3],
        [
            "/opt/workroom/mcp-programs/docs/docs-server",
            "/opt/workroom/tools/1/bin/node-server",
            "/opt/workroom/tools/1/bin/node-server"
        ]
    );
    assert!(
        shown[3].ends_with("/sh") && !shown[3].starts_with("/opt/"),
        "{shown:?}"
    );
    assert_eq!(
        with.mcp_binds(),
        vec![(
            own.to_string_lossy().into_owned(),
            "/opt/workroom/mcp-programs/docs/docs-server".to_string()
        )],
        "only a program the fence does not show already is bound, and as its one file"
    );
    assert_eq!(
        with.egress,
        vec![
            ("api.anthropic.com".to_string(), 443),
            ("mcp.example.com".to_string(), 443)
        ],
        "the remote server's place is added once"
    );
    assert_eq!(agent.egress.len(), 1, "and to no other entry");
    assert!(
        with.held_places().is_empty(),
        "Claude Code's are on its list"
    );
    // An ACP agent may not take remote servers: the place is held back until it says it does, and is not on
    // its list before.
    let acp = AgentEntry {
        kind: AgentKind::Acp,
        ..agent.clone()
    }
    .with_mcp(&[remote.clone(), remote.clone()], &data)
    .unwrap();
    assert_eq!(acp.egress, agent.egress);
    assert_eq!(
        acp.held_places(),
        vec![("mcp.example.com".to_string(), 443)]
    );
    let none = agent.clone().with_mcp(&[], &data).unwrap();
    assert_eq!(
        format!("{none:?}"),
        format!("{agent:?}"),
        "no tools changes nothing"
    );
    for (command, why) in [
        (me.join(".ssh/key-server"), "~/.ssh"),
        (me.join("plain/innocent"), "~/.ssh"),
        (me.join("signs/server"), "one of your accounts"),
        (me.join("signs/in.json"), "sign-in"),
        (data.join("x"), "data folder"),
        (me.join("plain/not-there"), "is not a file"),
        (me.join("plain"), "is not a file"),
    ] {
        let err = agent
            .clone()
            .with_mcp(&[program("bad", command.to_str().unwrap())], &data)
            .unwrap_err();
        assert!(
            err.contains(why) && err.contains("[mcp.bad]"),
            "{command:?}: {err}"
        );
    }
    let err = agent
        .clone()
        .with_mcp(&[program("bad", "no-such-program-here")], &data)
        .unwrap_err();
    assert!(
        err.contains("no program no-such-program-here was found"),
        "{err}"
    );
    // What the fence can run, not only what is a file here. A name on PATH that is a link into a home folder
    // finds nothing in the fence; a link within its tool folder does.
    let tool_bin = me.join("node/bin");
    std::os::unix::fs::symlink(&own, tool_bin.join("away")).unwrap();
    std::fs::create_dir_all(me.join("node/lib")).unwrap();
    std::fs::write(me.join("node/lib/near.js"), "#!/usr/bin/env node2\n").unwrap();
    std::os::unix::fs::symlink("../lib/near.js", tool_bin.join("near")).unwrap();
    // A script whose runner the fence finds (in the tool folder, by name), one whose runner it does not (by
    // name, or by a path in a home folder), and the same by an absolute command.
    std::fs::write(tool_bin.join("node2"), "\x7fELF").unwrap();
    std::fs::write(
        me.join("plain/lost.js"),
        "#!/usr/bin/env -S nodexyz-not-there --flag\n",
    )
    .unwrap();
    std::fs::write(
        me.join("plain/home-runner"),
        format!("#!{}\n", tool_bin.join("node2").display()),
    )
    .unwrap();
    std::fs::write(
        tool_bin.join("lost-by-name"),
        "#!/usr/bin/env nodexyz-not-there\n",
    )
    .unwrap();
    let fine = agent
        .clone()
        .with_mcp(&[program("near", "near")], &data)
        .unwrap();
    assert_eq!(fine.mcp[0].command, "/opt/workroom/tools/1/bin/near");
    // The system's own runners, also where /usr/bin/python3 leads through /etc/alternatives.
    if Path::new("/usr/bin/python3").exists() {
        for runner in ["#!/usr/bin/python3\n", "#!/usr/bin/env python3\n"] {
            std::fs::write(me.join("plain/py-server"), runner).unwrap();
            let py = me.join("plain/py-server");
            assert!(
                agent
                    .clone()
                    .with_mcp(&[program("py", py.to_str().unwrap())], &data)
                    .is_ok(),
                "{runner}"
            );
        }
    }
    for (command, why) in [
        (
            "away".to_string(),
            "leads where the sandbox does not show it",
        ),
        ("lost-by-name".to_string(), "run by `nodexyz-not-there`"),
        (
            me.join("plain/lost.js").to_string_lossy().into_owned(),
            "run by `nodexyz-not-there`",
        ),
        (
            me.join("plain/home-runner").to_string_lossy().into_owned(),
            "which the sandbox does not show",
        ),
    ] {
        let err = agent
            .clone()
            .with_mcp(&[program("bad", &command)], &data)
            .unwrap_err();
        assert!(
            err.contains(why) && err.contains("[mcp.bad]"),
            "{command}: {err}"
        );
    }
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_bind_never_shows_a_sign_in() {
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    let kept = [me.join("signs"), me.join("plain/other.json")];
    let with = |binds: &str| {
        let binds = binds.to_string();
        agent_from_lookup(
            Some(&me),
            &data,
            &move |name| match name {
                "WORKROOM_AGENT_PROGRAM" => Some("/bin/sh".into()),
                "WORKROOM_AGENT_LOGIN_FILE" => Some("none".into()),
                "WORKROOM_AGENT_EXTRA_RO" => Some(binds.clone()),
                _ => None,
            },
            &kept,
        )
    };
    assert!(with(&format!("{}=/opt/x", me.join("node").display())).is_ok());
    for src in [
        me.clone(),
        me.join("signs"),
        me.join("signs/in.json"),
        me.join("plain"),
    ] {
        let err = with(&format!("{}=/opt/x", src.display())).unwrap_err();
        assert!(
            err.contains("sign-in of one of your accounts"),
            "{src:?}: {err}"
        );
    }
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_bind_never_shows_another_kinds_sign_in_or_a_private_folder() {
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    for d in [".claude", ".copilot", ".gemini/antigravity-cli"] {
        std::fs::create_dir_all(me.join(d)).unwrap();
    }
    std::fs::write(me.join(".claude/.credentials.json"), "{}").unwrap();
    std::os::unix::fs::symlink(me.join("plain"), me.join("handy")).unwrap();
    let with = |kind: &str, binds: &str| {
        let (kind, binds) = (kind.to_string(), binds.to_string());
        agent_from_lookup(
            Some(&me),
            &data,
            &move |name| match name {
                "WORKROOM_AGENT_KIND" => Some(kind.clone()),
                "WORKROOM_AGENT_PROGRAM" => Some("/bin/sh".into()),
                "WORKROOM_AGENT_LOGIN_FILE" => Some("none".into()),
                "WORKROOM_AGENT_EXTRA_RO" => Some(binds.clone()),
                _ => None,
            },
            &[],
        )
    };
    let bind = |p: &str| format!("{}=/opt/x", me.join(p).display());
    assert!(with("copilot", &bind("node")).is_ok());
    // A Copilot agent is shown nothing of Claude Code's sign-in, nor of any folder that holds keys.
    for (src, why) in [
        (".claude", "~/.claude"),
        (".claude/.credentials.json", "~/.claude"),
        (".gemini/antigravity-cli", "~/.gemini"),
        (".ssh", "~/.ssh"),
        ("link-to-keys", "~/.ssh"),
        (".local/share/workroom", "data folder"),
        ("", "~/."),
    ] {
        let err = with("copilot", &bind(src)).unwrap_err();
        assert!(err.contains(why), "{src}: {err}");
    }
    assert!(with("claude", &bind(".copilot")).is_err());
    // A folder of downloaded packages inside one of those holds no keys, and builds read it: it may be shown. Not
    // the folder above it, nor a link from there to a private place.
    for d in [".cargo/registry", ".cargo/git", ".m2/repository"] {
        std::fs::create_dir_all(me.join(d)).unwrap();
        assert!(with("copilot", &bind(d)).is_ok(), "{d}");
    }
    std::fs::create_dir_all(me.join(".cargo/registry/cache")).unwrap();
    assert!(with("copilot", &bind(".cargo/registry/cache")).is_ok());
    std::os::unix::fs::symlink(me.join(".ssh"), me.join(".cargo/registry/keys")).unwrap();
    for src in [".cargo", ".cargo/registry/keys", ".cargo/credentials.toml"] {
        assert!(with("copilot", &bind(src)).is_err(), "{src}");
    }
    // Before each turn the binds are looked at again: a link pointed elsewhere since is refused.
    let mut agent = with("copilot", &bind("handy")).unwrap();
    agent.kind = AgentKind::Copilot;
    assert_eq!(agent.check_tools(&data), Ok(()));
    std::fs::remove_file(me.join("handy")).unwrap();
    std::os::unix::fs::symlink(me.join(".claude"), me.join("handy")).unwrap();
    let later = agent.check_tools(&data).unwrap_err();
    assert!(later.contains("~/.claude"), "{later}");
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_tool_folder_is_looked_at_again_before_a_turn() {
    let base = people_home();
    let me = base.join("me");
    let agent = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/x/claude".into(),
        program_named: "/x/claude".into(),
        login_file: None,
        egress: vec![],
        extra_ro: vec![],
        tools: vec![me.join("node")],
        user_home: Some(me.clone()),
        rules: crate::rules::Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    let data = me.join(".local/share/workroom");
    assert_eq!(agent.check_tools(&data), Ok(()));
    std::fs::rename(me.join("node"), me.join("node-old")).unwrap();
    let gone = agent.check_tools(&data).unwrap_err();
    assert!(gone.contains("No such file") && gone.contains("start the program again"));
    std::os::unix::fs::symlink(me.join(".ssh"), me.join("node")).unwrap();
    assert!(agent.check_tools(&data).unwrap_err().contains("~/.ssh"));
    std::fs::remove_file(me.join("node")).unwrap();
    std::os::unix::fs::symlink(me.join("plain"), me.join("node")).unwrap();
    let moved = agent.check_tools(&data).unwrap_err();
    assert!(moved.contains("since the program was started"), "{moved}");
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn each_kind_brings_its_own_program_words_places_and_sign_in() {
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    let program = base.join("me/node/bin/agent");
    std::fs::write(&program, "").unwrap();
    let program = program.to_string_lossy().into_owned();
    let look = |pairs: &[(&str, &str)]| {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        agent_from_lookup(
            Some(&me),
            &data,
            &move |name| {
                pairs
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            },
            &[],
        )
    };
    let copilot = look(&[
        ("WORKROOM_AGENT_KIND", "copilot"),
        ("WORKROOM_AGENT_PROGRAM", &program),
    ])
    .unwrap();
    assert_eq!(copilot.id, "copilot");
    assert_eq!(copilot.protocol(), Protocol::Acp);
    assert_eq!(copilot.args, ["--acp", "--stdio", "--no-auto-update"]);
    assert!(copilot
        .egress
        .contains(&("api.githubcopilot.com".to_string(), 443)));
    assert_eq!(copilot.login_file, None, "no sign-in file is there");
    assert_eq!(copilot.login_link(), Some(".copilot/config.json"));
    // The program's own sign-in file is used when it is there.
    std::fs::create_dir_all(me.join(".gemini/antigravity-cli")).unwrap();
    std::fs::write(
        me.join(".gemini/antigravity-cli/antigravity-oauth-token"),
        "",
    )
    .unwrap();
    let agy = look(&[
        ("WORKROOM_AGENT_KIND", "antigravity"),
        ("WORKROOM_AGENT_PROGRAM", &program),
        ("WORKROOM_AGENT_ARGS", "acp --sandbox"),
    ])
    .unwrap();
    assert_eq!(agy.args, ["acp", "--sandbox"]);
    assert_eq!(
        agy.login_file,
        Some(me.join(".gemini/antigravity-cli/antigravity-oauth-token"))
    );
    assert!(agy
        .egress
        .iter()
        .all(|(h, _)| h.ends_with(".googleapis.com")));
    let none = look(&[("WORKROOM_AGENT_KIND", "acp")]).unwrap_err();
    assert!(none.contains("needs the program"), "{none}");
    let args = look(&[
        ("WORKROOM_AGENT_PROGRAM", &program),
        ("WORKROOM_AGENT_ARGS", "--yolo"),
    ])
    .unwrap_err();
    assert!(args.contains("for an ACP agent"), "{args}");
    let claude = look(&[("WORKROOM_AGENT_PROGRAM", &program)]).unwrap();
    assert_eq!(
        (claude.kind, claude.egress),
        (
            AgentKind::Claude,
            vec![("api.anthropic.com".to_string(), 443)]
        )
    );
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn copilots_npm_launcher_gives_way_to_its_native_program_and_a_script_without_its_runner_is_named()
{
    let base = people_home();
    let me = base.join("me");
    let data = me.join(".local/share/workroom");
    let modules = me.join("lib/node_modules/@github");
    let loader = modules.join("copilot/npm-loader.js");
    std::fs::create_dir_all(loader.parent().unwrap()).unwrap();
    std::fs::write(&loader, "#!/usr/bin/env -S nodexyz-not-there --flag\n").unwrap();
    let look = |kind: &str, program: &Path| {
        let pairs = [
            ("WORKROOM_AGENT_KIND".to_string(), kind.to_string()),
            (
                "WORKROOM_AGENT_PROGRAM".to_string(),
                program.to_string_lossy().into_owned(),
            ),
        ];
        agent_from_lookup(
            Some(&me),
            &data,
            &move |name| {
                pairs
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            },
            &[],
        )
        .unwrap()
    };
    // Without the native program the launcher stays, and the reason it cannot run is told before a turn.
    let alone = look("copilot", &loader);
    assert_eq!(alone.program, std::fs::canonicalize(&loader).unwrap());
    let why = alone.program_problem().expect("node is not in the fence");
    assert!(
        why.contains("`nodexyz-not-there`") && why.contains("copilot-linux-ARCH"),
        "{why}"
    );
    // With it, beside the package as npm puts it, the native program is run.
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let native = modules.join(format!("copilot-linux-{arch}/copilot"));
    std::fs::create_dir_all(native.parent().unwrap()).unwrap();
    std::fs::write(&native, "\x7fELF").unwrap();
    let found = look("copilot", &loader);
    assert_eq!(found.program, std::fs::canonicalize(&native).unwrap());
    assert_eq!(found.program_problem(), None);
    // Another kind keeps the program it is given.
    assert_eq!(look("acp", &loader).program, alone.program);
    // A script whose runner is in /usr, or a program that is not a script, has no problem to tell.
    let script = me.join("agent.py");
    std::fs::write(&script, "#!/bin/sh\n").unwrap();
    assert_eq!(look("acp", &script).program_problem(), None);
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn tool_folders_come_first_on_the_agents_path() {
    let base = people_home();
    let mut agent = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/x/claude".into(),
        program_named: "/x/claude".into(),
        login_file: None,
        egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: crate::rules::Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
    };
    assert_eq!(agent.fenced_path(), None);
    agent.tools = vec![base.join("me/node"), base.join("me/plain")];
    assert_eq!(
        agent.fenced_path().unwrap(),
        "/opt/workroom/tools/1/bin:/opt/workroom/tools/2:/usr/local/bin:/usr/bin:/bin"
    );
    assert_eq!(
        agent.tool_binds()[1],
        (
            base.join("me/plain").to_string_lossy().into_owned(),
            "/opt/workroom/tools/2".to_string()
        )
    );
    std::fs::remove_dir_all(base).unwrap();
}
