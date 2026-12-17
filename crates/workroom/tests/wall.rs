//! The settings and the check fit together: the command line the settings name is one this program takes and refuses by.

mod common;

use common::workroom;

#[test]
fn the_check_named_in_the_settings_refuses_the_sign_in_and_passes_the_work() {
    // A folder this user can look at, because the check refuses when it cannot follow a path.
    let home = concat!(env!("CARGO_TARGET_TMPDIR"), "/wall");
    let made = workroom(&["wall-settings", "--home", home], "");
    assert_eq!(made.code, 0, "{}", made.stderr);
    let settings: serde_json::Value = serde_json::from_str(&made.stdout).expect("JSON");
    let words: Vec<String> =
        serde_json::from_value(settings["hooks"]["PreToolUse"][0]["hooks"][0]["args"].clone())
            .expect("the check's command line");
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let ask = |path: &str| {
        let request = serde_json::json!({"tool_name": "Read", "tool_input": {"file_path": path}, "cwd": "/work"});
        workroom(&words, &request.to_string())
    };
    let work = ask("/work/a.txt");
    assert_eq!((work.code, work.stderr.as_str()), (0, ""));
    for closed in [
        "/run/workroom-login/credentials.json".to_string(),
        format!("{home}/login/s1/.credentials.json"),
    ] {
        let run = ask(&closed);
        assert_eq!(run.code, 2, "{closed} passed");
        assert!(run.stderr.contains("closed"), "{}", run.stderr);
    }
    // Plan mode's plan file is written in the session's settings folder; nothing else there is.
    let write = |path: &str| {
        let request = serde_json::json!({"tool_name": "Write", "tool_input": {"file_path": path, "content": "x"}, "cwd": "/work"});
        workroom(&words, &request.to_string())
    };
    let plan = write(&format!("{home}/login/s1/plans/a-plan.md"));
    assert_eq!((plan.code, plan.stderr.as_str()), (0, ""));
    for refused in ["settings.json", "CLAUDE.md", "plans/a/b.md"] {
        let run = write(&format!("{home}/login/s1/{refused}"));
        assert_eq!(run.code, 2, "{refused} passed");
        assert!(run.stderr.contains("settings"), "{}", run.stderr);
    }
    assert_eq!(workroom(&words, "not a request").code, 2);
    assert_eq!(workroom(&["wall-hook"], "{}").code, 2);
}
