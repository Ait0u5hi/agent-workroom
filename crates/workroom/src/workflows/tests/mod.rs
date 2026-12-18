use super::*;

mod files;
mod parse;

#[test]
fn an_outcome_is_the_last_line_exactly_and_nothing_is_guessed() {
    let word = |text: &str| outcome_of_message(text).map(|r| r.word);
    assert_eq!(word("OUTCOME: done"), Ok("done".into()));
    assert_eq!(
        word("I built it.\n\nOUTCOME: needs-me\n\n  \n"),
        Ok("needs-me".into())
    );
    assert_eq!(word("all good\r\nOUTCOME: ok\r\n"), Ok("ok".into()));
    assert_eq!(outcome_of_message("OUTCOME: done").unwrap().from, "message");
    // Only the last line that is not empty counts.
    for text in [
        "",
        "  \n\n",
        "done",
        "OUTCOME: done\nand one more thing",
        "outcome: done",
        "Outcome: done",
        "OUTCOME:done",
        "OUTCOME:  done",
        "OUTCOME: Done",
        "OUTCOME: done.",
        "OUTCOME: done blocked",
        "**OUTCOME: done**",
        "> OUTCOME: done",
        "The OUTCOME: done",
        "OUTCOME: ",
        "OUTCOME: ../x",
    ] {
        assert!(word(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_message_is_kept_without_its_outcome_line_and_with_everything_else() {
    assert_eq!(
        message_without_outcome("Two findings.\n\n1. a.txt\n\nOUTCOME: changes\n\n"),
        "Two findings.\n\n1. a.txt"
    );
    assert_eq!(message_without_outcome("  OUTCOME: done"), "");
    assert_eq!(message_without_outcome(""), "");
    // What is no outcome line stays: a word in the middle, a line that only looks like one.
    for kept in [
        "OUTCOME: done\nand then more",
        "It works.\nOUTCOME: Done.",
        "It works.\n**OUTCOME: done**",
        "No line at all",
    ] {
        assert_eq!(message_without_outcome(kept), kept);
        assert!(outcome_of_message(kept).is_err());
    }
}

#[test]
fn an_outcome_is_about_one_commit_and_holds_only_while_the_branch_is_there() {
    let (a, b, c) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
    // A turn that committed nothing is about the commit it started on; one that committed, about its commit.
    assert_eq!(commit_of_turn(&a, &a, "", None), Ok(a.clone()));
    assert_eq!(commit_of_turn(&a, &b, &b, Some(&a)), Ok(b.clone()));
    // The branch moved under the turn: by another's commit and none of the turn's, or the turn's own commit
    // was made on something else than the commit the turn started from.
    for moved in [
        commit_of_turn(&a, &b, "", Some(&a)),
        commit_of_turn(&a, &c, &c, Some(&b)),
        commit_of_turn(&a, &c, &b, Some(&a)),
        commit_of_turn(&a, &b, &b, None),
    ] {
        assert!(moved.unwrap_err().contains("not the turn's own commit"));
    }
    assert!(commit_of_turn("", &a, "", None).is_err());
    assert!(commit_of_turn(&a, "", "", None).is_err());
    assert_eq!(still_at(&a, &a, "the agent"), Ok(()));
    let why = still_at(&a, &b, "the agent").unwrap_err();
    assert!(
        why.starts_with("the work changed after the agent looked at it")
            && why.contains("aaaaaaaaaa")
            && why.contains("bbbbbbbbbb"),
        "{why}"
    );
    assert!(
        still_at("", "", "the command").is_err(),
        "a commit nobody knows is not one to hold to"
    );
}

#[test]
fn a_word_leads_only_where_the_step_says() {
    let step = json!({"id": "build", "max_visits": 2, "outcomes": {"done": "check", "blocked": "needs-me"}});
    assert_eq!(follow(&step, "done"), Ok("check".into()));
    assert_eq!(follow(&step, "blocked"), Ok("needs-me".into()));
    let why = follow(&step, "Done").unwrap_err();
    assert!(
        why.contains("\"Done\"") && why.contains("blocked, done"),
        "{why}"
    );
    // A word never names a step by itself.
    assert!(follow(&step, "check").is_err() && follow(&step, "").is_err());
    let bare = json!({"id": "x", "outcomes": {}});
    assert!(follow(&bare, "ok").unwrap_err().contains("it has none"));
    assert_eq!(words_of(&step), ["blocked", "done"]);
}

#[test]
fn the_cap_counts_visits() {
    let step = json!({"id": "build", "max_visits": 2});
    assert!(within_cap(&step, 0) && within_cap(&step, 1));
    assert!(!within_cap(&step, 2) && !within_cap(&step, 9));
    // A stored step always has its cap; one that does not is held to the default.
    assert!(within_cap(&json!({}), DEFAULT_MAX_VISITS - 1));
    assert!(!within_cap(&json!({}), DEFAULT_MAX_VISITS));
}

#[test]
fn the_document_says_the_limits_the_program_holds() {
    let doc = include_str!("../../../../../docs/workflows.md");
    for said in [
        format!("at most {MAX_AUTO_MOVES} moves"),
        format!("At most {MAX_CHAIN} moves"),
        format!("at most {MAX_ITEMS_PER_ACTION} items an action and {MAX_CHILDREN} in all"),
        format!("`{OUTCOME_LINE}word`"),
    ] {
        assert!(
            doc.contains(&said),
            "docs/workflows.md does not say {said:?}"
        );
    }
}

const PLAIN: &str = "\
schema: 1
id: plain
name: Plain
start: todo
steps:
  - id: todo
    name: To do
    category: backlog
  - id: doing
    name: Doing
    category: active
  - id: done
    name: Done
    category: done
";

/// A person's own workflow with a build, a check and an approval: every trigger and action of the format.
const FULL: &str = "\
schema: 1
id: build-and-check
name: Build and check
about: Builds, runs the tests, then asks me
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: build
    name: Building
    category: active
    agent: builder
    prompt: prompts/build.md
    max_visits: 4
    on_cap: needs-me
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
      comment: [start_agent]
    outcomes:
      done: check
      blocked: needs-me

  - id: check
    name: Checking
    category: active
    manual: false
    on:
      enter:
        - run_command: { run: [\"make\", \"test\"], timeout: 600 }
        - use_outcome
    outcomes:
      ok: approve
      failed: build

  - id: split
    name: Split up
    category: waiting
    on:
      enter:
        - create_items:
            - title: Write the notes
              prompt: |
                Write the release notes.
                Keep them short.
              workflow: simple
            - title: Tell the others
      children_done:
        - move_to: approve

  - id: approve
    name: Waiting for me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      approve: finished
      reject: build

  - id: needs-me
    name: Needs me
    category: waiting
    outcomes:
      retry: build
      stop: dropped

  - id: finished
    name: Done
    category: done

  - id: dropped
    name: Stopped
    category: stopped
";

fn scratch(name: &str) -> testdir::TestDir {
    testdir::TestDir::new("workroom-wf", name)
}

fn refusal(stem: &str, text: &str) -> String {
    match parse(stem, text) {
        Ok(_) => "(it was read)".into(),
        Err(wrong) => wrong
            .iter()
            .map(Said::line_text)
            .collect::<Vec<_>>()
            .join(" | "),
    }
}
