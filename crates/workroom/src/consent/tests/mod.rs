use super::*;

mod covers;
mod text;

/// The hash of `facts()`'s text. A change to it asks everyone again, so it changes only with VERSION.
const TEXT_OF_THIS_VERSION: &str =
    "5aa41e5fdfdfa3df655963b1ea3e80bb66c90d0b5e4d3442ed7b30be3bd74fee";

fn facts() -> Facts {
    Facts {
        kind: AgentKind::Claude,
        program: "/usr/local/bin/claude".into(),
        args: None,
        network: vec!["api.anthropic.com:443".into()],
        data: "/srv/workroom".into(),
        tools: vec![],
        extra_ro: vec![],
        sign_in: Some("/srv/me/.claude/.credentials.json".into()),
        sign_in_none: false,
        rules: rules_facts(&Rules::default()),
        projects: vec![],
        choices: vec![],
        new_work: None,
        mcp: vec![],
        each_project: BTreeMap::new(),
        intake: vec![],
        names: BTreeMap::new(),
    }
}

fn scratch(name: &str) -> testdir::TestDir {
    testdir::TestDir::new("workroom-consent", name)
}

#[test]
fn accepting_withdrawing_and_a_change_are_read_back_from_the_record() {
    let home = scratch("record");
    let f = facts();
    let file = crate::paths::record_file(&home);
    assert!(
        !is_accepted(&file, &f).unwrap(),
        "nothing accepted on a new record"
    );
    assert!(
        accept_here(&home, &f, "0", "terminal").is_err(),
        "only the current version"
    );
    accept_here(&home, &f, &VERSION.to_string(), "terminal").unwrap();
    assert!(is_accepted(&file, &f).unwrap());
    let mut wider = f.clone();
    wider.network.push("example.com:443".into());
    assert!(
        !is_accepted(&file, &wider).unwrap(),
        "a wider network asks again"
    );
    let s = status(&file, &wider).unwrap();
    assert_eq!(s["changed"], json!(["where an agent can connect"]));
    append(&home, "consent.withdraw", json!({"version": VERSION})).unwrap();
    assert!(!is_accepted(&file, &f).unwrap(), "withdrawn");
    assert_eq!(status(&file, &f).unwrap()["withdrawn"], true);
    // The record still checks out after both, and holds both.
    let anchors = store::Store::open_read_only(&crate::paths::db_file(&home))
        .unwrap()
        .anchors()
        .unwrap();
    let r = ledger::report::verify(&file, Some(&anchors)).unwrap();
    assert!(r.ok && r.entries == 2, "{:?}", r.problems);
    let _ = std::fs::remove_dir_all(home);
}
