use super::*;

#[test]
fn an_agents_lines_are_read_up_to_the_bound_and_a_longer_one_is_said() {
    let mut r = BufReader::new(&b"one\ntwo is long\nend"[..]);
    let mut buf = Vec::new();
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::Read));
    assert_eq!(buf, b"one\n");
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::TooLong));
    let mut r = BufReader::new(&b"last"[..]);
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::Read));
    assert_eq!(buf, b"last", "a last line without its end is still a line");
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::End));
}

#[test]
fn refusals_say_what_is_missing_one_way_and_by_where_it_was_named() {
    let task = not_found("task", 5);
    assert_eq!(
        (task.status, task.text.as_str()),
        (404, "there is no task 5")
    );
    let org = not_found("organization", "news");
    assert_eq!(
        (org.status, org.text.as_str()),
        (404, "there is no organization \"news\"")
    );
    // Named in the body, not the path: a wrong request.
    let in_body = named_in_body(not_found("project", 9));
    assert_eq!(
        (in_body.status, in_body.text.as_str()),
        (400, "there is no project 9")
    );
    assert_eq!(named_in_body(conflict("in use")).status, 409);
    assert_eq!(bad_input("x").status, 400);
}

#[test]
fn say_limit_keeps_long_replies_without_clipping() {
    let long = "a".repeat(30_000);
    assert_eq!(clip(&long, MAX_SAY_BYTES), long);
    let over = "b".repeat(MAX_SAY_BYTES + 10);
    assert!(clip(&over, MAX_SAY_BYTES).contains("10 more bytes not shown"));
}

#[test]
fn state_omits_task_agent_report_and_uses_grouped_queries() {
    let dir = testdir::TestDir::new("wr", "state-snapshot");
    let home = dir.join("home");
    let cfg_file = dir.join("settings.toml");
    std::fs::write(&cfg_file, "[agent]\nprogram = \"/bin/true\"\n").unwrap();
    let settings = crate::settings::Settings::load_from(Some(cfg_file)).unwrap();
    let agents = crate::settings::Agents::of(&settings, None, &home).unwrap();
    let eng = Engine::open(
        home,
        Config {
            fence_bin: PathBuf::from("/bin/true"),
            program_bin: PathBuf::from("/bin/true"),
            agents,
            flags: Vec::new(),
            settings_at_start: Vec::new(),
        },
    )
    .unwrap();
    let pid = eng
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO projects (name, path, base_branch, created_ts) VALUES ('p', '/tmp/no-such-proj', 'main', 1)",
                [],
            )
        })
        .unwrap();
    let tid = eng
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, agent_report, flow, created_ts) \
                 VALUES (?1, 't', 'p', 'idle', '{\"models\":[]}', '{ \"kids\" : \"waiting\" }', 10)",
                params![pid],
            )
        })
        .unwrap();
    eng.db(|c| {
        db::insert(
            c,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (42, ?1, 0, 'state', '{}')",
            params![tid],
        )?;
        db::insert(
            c,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (55, ?1, 0, 'say', '{\"text\":\"hi\"}')",
            params![tid],
        )
    })
    .unwrap();
    let st = eng.state().unwrap();
    let task = st["tasks"].as_array().unwrap().first().unwrap();
    assert!(
        task.get("agent_report").is_none(),
        "agent_report omitted from /api/state tasks"
    );
    assert_eq!(task["state_ts"], 42);
    assert_eq!(task["activity"]["kind"], "say");
    assert_eq!(task["activity"]["ts"], 55);
    let view = eng.task_view(tid).unwrap();
    assert_eq!(view["task"]["agent_report"], "{\"models\":[]}");
    // A task no workflow ever ran on keeps `flow` empty, which is not JSON: the query still answers.
    eng.db(|c| {
        db::insert(
            c,
            "INSERT INTO tasks (project_id, title, prompt, state, flow, created_ts) VALUES (?1, 'plain', 'p', 'idle', '', 11)",
            params![pid],
        )
    })
    .unwrap();
    let waiting_kids = eng
        .db(|c| db::rows(c, super::actions::status::WAITING_FOR_ITEMS, []))
        .unwrap();
    assert_eq!(waiting_kids.len(), 1);
    assert_eq!(waiting_kids[0]["id"], tid);
}

#[test]
fn the_walls_settings_are_private_and_written_beside_their_folder() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let home = std::env::temp_dir().join(format!("wr-wall-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("wall")).unwrap();
    let file = home.join("wall").join("managed-settings.json");
    // One that is wrong and open to others is replaced by one for this user alone.
    std::fs::write(&file, "{}").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    write_wall(&home).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
    assert!(std::fs::read_to_string(&file).unwrap().contains("deny"));
    // Nothing is left beside it, in its folder or in the data folder.
    for dir in [home.join("wall"), home.clone()] {
        let new: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".new"))
            .collect();
        assert!(new.is_empty(), "{new:?}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_name_whose_address_is_this_machine_is_the_page() {
    for host in [
        "localhost",
        "models.localhost",
        "127.0.0.1",
        "127.0.0.2",
        "0.0.0.0",
        "[::1]",
        "::ffff:127.0.0.1",
    ] {
        assert!(names_the_page(host, 7480, None), "{host}");
    }
    // `127.1` is no address as written here, but the resolver (and so the proxy) takes it for 127.0.0.1: a name
    // whose DNS answer is this machine.
    assert!(names_the_page("127.1", 7480, None));
    // The host the page was started on, by its name or by a name of that address.
    let lan = [192, 168, 1, 20].map(|b: u8| b.to_string()).join(".");
    assert!(names_the_page("Desk", 7480, Some("desk")));
    assert!(names_the_page(&lan, 7480, Some(&lan)));
    // Another machine's address, and a name that is no machine's, are not.
    assert!(!names_the_page(&lan, 7480, None));
    assert!(!names_the_page("nowhere.invalid", 7480, None));
}

/// A page started on every address (`0.0.0.0`, `[::]`) is reached on each address of this machine, its address
/// on the network among them: that address, or a name that resolves to it, is the page too. And the host it was
/// started with is read as the start reads it, brackets and all.
#[test]
fn a_page_on_every_address_is_reached_on_this_machines_network_address() {
    let probe = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    if probe.connect("192.0.2.1:9").is_ok() {
        let own = probe.local_addr().unwrap().ip();
        if !own.is_unspecified() && !own.is_loopback() {
            let own = own.to_string();
            for every in ["0.0.0.0", "[::]", "::"] {
                assert!(names_the_page(&own, 7480, Some(every)), "{own} on {every}");
            }
            assert!(!names_the_page(&own, 7480, Some("127.0.0.1")), "{own}");
            assert!(!names_the_page(&own, 7480, None), "{own}");
        }
    }
    // An address of no interface here is not the page, however the page was started.
    assert!(!names_the_page("93.184.216.34", 7480, Some("0.0.0.0")));
    let v6 = "2001:db8::5";
    assert!(names_the_page(v6, 7480, Some(&format!("[{v6}]"))));
    assert!(names_the_page(
        &format!("[{v6}]"),
        7480,
        Some(&format!("[{v6}]"))
    ));
}

#[test]
fn a_subject_is_cut_between_words() {
    assert_eq!(subject_line("Fix the board", 60), "Fix the board");
    assert_eq!(subject_line("  Fix the board  \nmore", 60), "Fix the board");
    assert_eq!(
        subject_line("Make the reply box grow with its text", 20),
        "Make the reply box…"
    );
    // Ending on a whole word already: nothing more is taken off.
    assert_eq!(
        subject_line("Make the reply box grow", 18),
        "Make the reply box…"
    );
    // A comma or dash left at the end goes with the cut.
    assert_eq!(
        subject_line("Mend it, then check the rest of it", 10),
        "Mend it…"
    );
    // One long word is cut where it must be, on a character.
    assert_eq!(
        subject_line(&"é".repeat(40), 11),
        format!("{}…", "é".repeat(5))
    );
    // A space too early would lose most of the line: the cut stays on the character.
    assert_eq!(
        subject_line("A verylongwordthatgoeson", 12),
        "A verylongwo…"
    );
}

#[test]
fn a_long_text_is_cut_on_a_character_and_says_so() {
    assert_eq!(clip("short", 10), "short");
    let cut = clip("ééééé", 3);
    assert!(
        cut.starts_with('é') && cut.contains("more bytes not shown"),
        "{cut}"
    );
}

#[test]
fn a_long_error_keeps_its_start_and_its_end() {
    assert_eq!(clip_ends("short", 10), "short");
    let said = format!(
        "API Error: 500 {} Jinja Exception: tool_reference is not a known part",
        "x".repeat(700)
    );
    let cut = clip_ends(&said, 120);
    assert!(cut.starts_with("API Error: 500"), "{cut}");
    assert!(cut.ends_with("tool_reference is not a known part"), "{cut}");
    assert!(cut.contains("bytes not shown"), "{cut}");
    assert!(cut.len() < 160, "{cut}");
    let cut = clip_ends(&"é".repeat(100), 51);
    assert!(cut.starts_with('é') && cut.ends_with('é'), "{cut}");
}

#[test]
fn a_title_becomes_a_branch_name_part() {
    assert_eq!(slug("Add a README, please!"), "add-a-readme-please");
    assert_eq!(slug("***"), "");
    assert!(slug(&"x".repeat(100)).len() <= 32);
}

#[test]
fn no_token_goes_into_the_record() {
    let fake = format!("sk-ant-api03-{}", "Ab1_Cd2-Ef".repeat(4));
    let v = to_ledger(&json!({"text": format!("here: {fake}"), "deep": [{"x": fake.clone()}]}));
    let line = ledger::json::canonical(&v).unwrap();
    assert!(!line.contains(&fake), "{line}");
    assert!(line.contains(agent::guards::TOKEN_REMOVED));
}

#[test]
fn numbers_keep_their_kind_on_the_way_to_the_record() {
    let v = to_ledger(&json!({"n": 3, "f": 0.5, "s": "x", "l": [true, null]}));
    let LValue::Object(m) = v else {
        panic!("not an object")
    };
    assert_eq!(m["n"], LValue::Int("3".into()));
    assert_eq!(m["f"], LValue::Float(0.5));
    assert_eq!(
        m["l"],
        LValue::Array(vec![LValue::Bool(true), LValue::Null])
    );
}

#[test]
fn a_tool_call_is_summed_up_in_one_line() {
    assert_eq!(summarize("Bash", &json!({"command": "ls"})), "ls");
    assert_eq!(
        summarize("Write", &json!({"file_path": "/w/a.txt", "content": "x"})),
        "/w/a.txt"
    );
    assert!(summarize("Other", &json!({"k": 1})).contains("\"k\""));
}

#[test]
fn the_agent_is_told_git_reads_and_what_finish_does_so_it_does_not_guess() {
    // Since the read-only git view, telling the agent "do not run git" kept it from the history it can read; and an
    // agent that was not told what Finish does told the person Finish would run the whole check.
    for note in [AUTHOR_NOTE, AUTHOR_NOTE_ACP] {
        assert!(!note.contains("do not run git"), "{note}");
        assert!(
            note.contains("Git there reads the project's history read-only"),
            "{note}"
        );
        assert!(note.contains("do not commit, branch or push"), "{note}");
        assert!(
            note.contains("Finish merges the task's branch into the project's base branch")
                && note.contains("command for after Finish")
                && note.contains("Finish runs no check of its own"),
            "{note}"
        );
    }
}

#[test]
fn drop_task_copies_keeps_copy_while_check_runs() {
    let dir = testdir::TestDir::new("wr", "drop-copy-busy");
    let home = dir.join("home");
    let cfg_file = dir.join("settings.toml");
    std::fs::write(&cfg_file, "[agent]\nprogram = \"/bin/true\"\n").unwrap();
    let settings = crate::settings::Settings::load_from(Some(cfg_file)).unwrap();
    let agents = crate::settings::Agents::of(&settings, None, &home).unwrap();
    let eng = Engine::open(
        home.clone(),
        Config {
            fence_bin: PathBuf::from("/bin/true"),
            program_bin: PathBuf::from("/bin/true"),
            agents,
            flags: Vec::new(),
            settings_at_start: Vec::new(),
        },
    )
    .unwrap();
    let copy = home.join("check-copies/t7");
    let index = home.join("check-copies/t7.index");
    let artifact = copy.join("target/debug/incremental/a.o");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, "obj").unwrap();
    std::fs::write(&index, "idx").unwrap();

    // While a check is running for task 7, dropping task copies leaves its check copy intact.
    lock(&eng.checking).insert(7, None);
    eng.drop_task_copies(7);
    assert!(artifact.is_file(), "running check copy must not be removed");
    assert!(index.is_file(), "running check index must not be removed");

    // Once the check finishes, dropping task copies removes both.
    lock(&eng.checking).remove(&7);
    eng.drop_task_copies(7);
    assert!(!copy.exists(), "idle check copy should be removed");
    assert!(!index.exists(), "idle check index should be removed");
}
