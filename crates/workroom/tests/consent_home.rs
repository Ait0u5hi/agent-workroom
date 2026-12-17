//! `workroom setup` and `workroom consent` work out the facts of "Before you start" as `start` does, from the same
//! settings and the same home folder: an empty `HOME` is no home folder to either.

mod common;

use std::process::Command;

/// `workroom consent show` with a settings file of its own, and `HOME` as given (`None`: not set).
fn show(base: &std::path::Path, home: Option<&str>) -> (i32, String, String) {
    let mut cmd = Command::new(common::bin());
    cmd.args(["consent", "show", "--home"])
        .arg(base.join("data"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("WORKROOM_CONFIG", base.join("config.toml"))
        .env("WORKROOM_AGENT_PROGRAM", "/bin/true");
    if let Some(h) = home {
        cmd.env("HOME", h);
    }
    let o = cmd.output().expect("start workroom");
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

#[test]
fn an_empty_home_is_no_home_folder_to_the_facts() {
    let base = common::tmp("consent-home");
    // An MCP server's program is checked against the private folders of the home folder: with none known, the
    // settings cannot be used, by `start` or here.
    std::fs::write(
        base.join("config.toml"),
        "[mcp.echo]\ncommand = \"/bin/true\"\n",
    )
    .unwrap();
    let unset = show(&base, None);
    let empty = show(&base, Some(""));
    assert_ne!(unset.0, 0, "{unset:?}");
    assert!(unset.2.contains("HOME is not set"), "{unset:?}");
    assert_eq!(empty, unset);
    let _ = std::fs::remove_dir_all(&base);
}
