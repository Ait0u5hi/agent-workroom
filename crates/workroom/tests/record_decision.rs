//! `workroom record decide` and `workroom record decisions`: decision entries join the same chain as every other entry, a
//! bad decision is refused before anything is written, and the weekly count reads them back per area.

mod common;
use common::*;

fn decide(home: &str, extra: &[&str]) -> Run {
    let mut args = vec![
        "record",
        "decide",
        "--home",
        home,
        "--actor",
        "seat:builder",
        "--area",
        "ci",
        "--option",
        "github-actions",
        "--option",
        "make-ci",
        "--choice",
        "make-ci",
        "--reason",
        "runs the same checks locally",
        "--tier",
        "2",
        "--reversible",
        "yes",
    ];
    args.extend_from_slice(extra);
    workroom(&args, "")
}

#[test]
fn decisions_join_the_chain_and_are_counted() {
    let home = demo_home("decide");
    let h = home.to_str().unwrap();
    let first = decide(h, &[]);
    assert_eq!(first.code, 0, "{}", first.stderr);
    assert!(
        first.stdout.contains(r#""action":"decision""#),
        "{}",
        first.stdout
    );
    assert!(
        first.stdout.contains(r#""subject":"area:ci""#),
        "{}",
        first.stdout
    );
    assert!(first.stdout.contains(r#""seq":5"#), "{}", first.stdout);
    // A reversal of entry 5, in the same area.
    let second = decide(h, &["--choice", "github-actions", "--reverses", "5"]);
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert!(
        second.stdout.contains(r#""reverses":5"#),
        "{}",
        second.stdout
    );

    let v = verify(&home);
    assert!(v.stdout.contains("RESULT: INTACT"), "{}", v.stdout);

    let c = workroom(&["record", "decisions", "--home", h, "--json"], "");
    assert_eq!(c.code, 0, "{}", c.stderr);
    assert!(
        c.stdout
            .contains(r#""area":"ci","picks":2,"reversals":1,"tiers":[0,2,0]"#),
        "{}",
        c.stdout
    );
    let t = workroom(&["record", "decisions", "--home", h], "");
    assert_eq!(t.code, 0, "{}", t.stderr);
    assert!(t.stdout.starts_with("week of"), "{}", t.stdout);
}

#[test]
fn a_bad_decision_writes_nothing() {
    let home = demo_home("decide-bad");
    let h = home.to_str().unwrap();
    let before = lines(&home);
    for (extra, code, want) in [
        (
            vec!["--choice", "jenkins"],
            1,
            "choice must be one of the options",
        ),
        (vec!["--tier", "5"], 1, "tier must be"),
        (vec!["--tier", "abc"], 1, "tier must be"),
        (vec!["--tier", "01"], 1, "tier must be"),
        (
            vec!["--reversible", "maybe"],
            2,
            "--reversible must be yes or no",
        ),
        (vec!["--reverses", "2"], 1, "entry 2 is not a decision"),
        (vec!["--reverses", "99"], 1, "there is no entry 99"),
    ] {
        let r = decide(h, &extra);
        assert_eq!(r.code, code, "{extra:?}: {}", r.stderr);
        assert!(r.stderr.contains(want), "{extra:?}: {}", r.stderr);
    }
    let r = workroom(&["record", "decide", "--home", h, "--area", "ci"], "");
    assert_eq!(r.code, 2);
    assert!(r.stderr.contains("--actor is needed"), "{}", r.stderr);
    assert_eq!(lines(&home), before);
}

#[test]
fn a_damaged_record_is_not_counted() {
    let home = demo_home("decide-damaged");
    let h = home.to_str().unwrap();
    assert_eq!(decide(h, &[]).code, 0);
    let mut ls = lines(&home);
    let n = ls.len() - 1;
    ls[n] = ls[n].replace("make-ci\",\"options", "github-actions\",\"options");
    write_lines(&home, &ls);
    let c = workroom(&["record", "decisions", "--home", h], "");
    assert_eq!(c.code, 3, "{}", c.stdout);
    assert!(c.stderr.contains("does not verify"), "{}", c.stderr);
    assert!(c.stdout.is_empty());
}
