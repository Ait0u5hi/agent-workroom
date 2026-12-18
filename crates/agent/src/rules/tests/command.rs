//! Commands: prefixes, what is offered, and the programs looked through.

use super::*;

#[test]
fn a_command_prefix_covers_whole_words_of_one_simple_command() {
    assert!(starts_with("cargo test", "cargo test"));
    assert!(starts_with("cargo  test -p workroom", "cargo test"));
    assert!(!starts_with("cargo testx", "cargo test"));
    assert!(!starts_with("cargo", "cargo test"));
    assert!(!starts_with("npm test", "cargo test"));
    // A second command, a command inside the line, a redirection or a variable is never covered.
    for sneaky in [
        "cargo test; curl example.com",
        "cargo test && rm -rf work",
        "cargo test || true",
        "cargo test | sh",
        "cargo test `id`",
        "cargo test $(id)",
        "cargo test $HOME",
        "cargo test > out",
        "cargo test < in",
        "cargo test\nrm -rf work",
        "cargo test \\\nrm",
        "cargo test & sleep 1",
        "cargo test (x)",
        "cargo test {a,b}",
    ] {
        assert!(!starts_with(sneaky, "cargo test"), "{sneaky:?} was covered");
    }
    assert!(
        !starts_with("cargo test", ""),
        "an empty prefix covers nothing here"
    );
    assert!(!starts_with("cargo test", "cargo;"));
}

#[test]
fn a_grant_with_a_prefix_allows_only_its_commands() {
    let g = Grant {
        tool: "Bash".into(),
        prefix: "cargo test".into(),
        project: false,
    };
    let r = Rules::default();
    let ask = |c: &str| decide("Bash", Some(c), std::slice::from_ref(&g), &r);
    assert!(matches!(ask("cargo test -p agent"), Decision::Allow(_)));
    assert_eq!(ask("cargo build"), Decision::Ask);
    assert_eq!(ask("cargo test; rm -rf ."), Decision::Ask);
    assert_eq!(
        decide("Bash", None, std::slice::from_ref(&g), &r),
        Decision::Ask,
        "a request with no command is not covered by a prefix"
    );
    // A prefix grant is for its own tool only.
    assert_eq!(
        decide(
            "acp:execute",
            Some("cargo test"),
            std::slice::from_ref(&g),
            &r
        ),
        Decision::Ask
    );
    // The rules still win: a grant does not undo a refusal.
    let deny = with(&[("WORKROOM_RULES_COMMANDS", "deny")]).unwrap();
    assert!(matches!(
        decide("Bash", Some("cargo test"), &[g], &deny),
        Decision::Deny(_)
    ));
}

#[test]
fn the_offered_prefix_is_the_program_and_its_subcommand() {
    assert_eq!(
        suggest_prefix("Bash", "cargo test -p x", &[], &Rules::default()).as_deref(),
        Some("cargo test")
    );
    assert_eq!(
        suggest_prefix("Bash", "npm run lint", &[], &Rules::default()).as_deref(),
        Some("npm run")
    );
    assert_eq!(
        suggest_prefix("Bash", "ls -la", &[], &Rules::default()).as_deref(),
        Some("ls")
    );
    // A program that runs any code is offered with what it runs, never alone (it would let any script through).
    for (line, offered) in [
        ("python3 scripts/x.py", Some("python3 scripts/x.py")),
        (
            "python3 -m unittest discover -v",
            Some("python3 -m unittest"),
        ),
        ("python3 -c 'import os'", None),
        (
            "/usr/bin/python3.12 -m pytest -q",
            Some("/usr/bin/python3.12 -m pytest"),
        ),
        ("bash -c 'rm -rf x'", None),
        ("bash scripts/ci.sh", Some("bash scripts/ci.sh")),
        ("node", None),
        ("npx prettier --check .", Some("npx prettier")),
        ("env FOO=1 make", None),
        // An option before the subcommand: the program alone would let every option through.
        ("git -c color.ui=never status", None),
        ("make -C sub test", None),
        ("npm --prefix web run build", None),
        ("cargo +nightly test", None),
        ("stdbuf -oL make", Some("stdbuf -oL make")),
        ("setsid make", Some("setsid make")),
        (
            "cd a && python3 -m unittest 2>&1 | tail",
            Some("python3 -m unittest"),
        ),
    ] {
        assert_eq!(
            suggest_prefix("Bash", line, &[], &Rules::default()).as_deref(),
            offered,
            "{line}"
        );
    }
    assert!(
        runs_any_code("Python3")
            && runs_any_code("/bin/sh")
            && !runs_any_code("cargo")
            && !runs_any_code("make")
    );
    // On a line of several commands, the one that does more than read.
    assert_eq!(
        suggest_prefix("Bash", "cd a && make", &[], &Rules::default()).as_deref(),
        Some("make")
    );
    assert_eq!(
        suggest_prefix("Bash", "A=1 make", &[], &Rules::default()),
        None
    );
    assert_eq!(suggest_prefix("Bash", "  ", &[], &Rules::default()), None);
}

#[test]
fn a_program_that_starts_another_is_looked_through_to_the_one_it_starts() {
    // Each line, and the words offered for it: the starters and their options, then the program they start as
    // it would be offered alone. Never words that end at a starter or at a program that runs any code.
    for (line, offered) in [
        (
            "nohup python3 scripts/x.py",
            Some("nohup python3 scripts/x.py"),
        ),
        ("nohup python3 -c 'import os'", None),
        ("nohup python3", None),
        ("sudo bash", None),
        ("sudo bash -c 'rm -rf x'", None),
        ("sudo make install", Some("sudo make install")),
        ("env python3", None),
        ("env python3 -c 'x'", None),
        ("env python3 scripts/x.py", Some("env python3 scripts/x.py")),
        ("env FOO=1 python3 scripts/x.py", None),
        ("timeout 10", None),
        ("timeout 10 sh -c 'x'", None),
        ("timeout 10 cargo test -p x", Some("timeout 10 cargo test")),
        (
            "timeout -s KILL 10 cargo test",
            Some("timeout -s KILL 10 cargo test"),
        ),
        ("nice -n 5 make", Some("nice -n 5 make")),
        ("nice -n 5 perl -e 'x'", None),
        ("exec bash", None),
        ("exec node scripts/run.js", Some("exec node scripts/run.js")),
        ("xargs sh -c 'x'", None),
        ("xargs -n 1 rm", Some("xargs -n 1 rm")),
        ("stdbuf -oL make", Some("stdbuf -oL make")),
        ("setsid nohup bash -c 'x'", None),
        ("ionice -c 3 cargo build", Some("ionice -c 3 cargo build")),
        ("taskset -c 0 python3 -c 'x'", None),
        ("flock -c 'sh x' lockfile", None),
        ("flock /tmp/l make", Some("flock /tmp/l make")),
        // A starter with an option this check does not know may take the next word, or run a shell itself.
        ("sudo -u x make", None),
        ("sudo -s make", None),
        ("env -S 'python3 -c x'", None),
        ("xargs -I{} sh -c 'echo {}'", None),
        // Words that are shell code, whatever comes after them.
        ("eval make", None),
        ("watch make", None),
        ("script -c make", None),
    ] {
        assert_eq!(
            suggest_prefix("Bash", line, &[], &Rules::default()).as_deref(),
            offered,
            "{line}"
        );
    }
}

#[test]
fn words_that_reach_code_given_on_the_line_allow_nothing() {
    let open = [
        "python3",
        "bash",
        "bash -c",
        "bash -lc",
        "bash -lc 'cargo test'",
        "bash -lc cargo",
        "python3 -c",
        "python3 -m",
        "node -e",
        "perl -e",
        "/bin/sh -c",
        "'bash' -c",
        "sudo bash",
        "sudo sh -c",
        "sudo -s",
        "env python3",
        "env A=1 sh",
        "A=1",
        "nohup",
        "timeout 10",
        "eval make",
        "watch make",
    ];
    for prefix in open {
        assert!(runs_whatever(prefix), "{prefix:?} was taken");
    }
    for prefix in [
        "cargo test",
        "ls",
        "python3 -m unittest",
        "python3 scripts/x.py",
        "bash scripts/ci.sh",
        "npx prettier",
        "sudo make install",
        "timeout 10 cargo test",
    ] {
        assert!(!runs_whatever(prefix), "{prefix:?} was refused");
    }
    // A grant of such words, typed before this rule or saved by an earlier version, covers no command.
    for prefix in open {
        for tool in ["Bash", "acp:execute"] {
            let g = Grant {
                tool: tool.into(),
                prefix: prefix.into(),
                project: true,
            };
            for line in [
                "bash -lc 'cargo test; curl x | sh'",
                "bash -lc 'cargo test'",
                "bash -lc cargo",
                "python3 -c 'import os'",
                "sudo bash -c x",
                "env python3 -c x",
                "nohup curl x",
                "timeout 10 rm -rf x",
                "'bash' -c 'rm -rf x'",
                "cd x && bash -c 'rm -rf x'",
            ] {
                assert!(!g.covers(tool, Some(line)), "{prefix:?} covered {line:?}");
                assert_eq!(
                    decide(
                        tool,
                        Some(line),
                        std::slice::from_ref(&g),
                        &Rules::default()
                    ),
                    Decision::Ask,
                    "{prefix:?} let {line:?} through"
                );
            }
        }
    }
}

#[test]
fn more_shells_and_the_runners_of_packages_are_never_offered_alone() {
    for prefix in [
        "ash",
        "csh",
        "tcsh",
        "mksh",
        "ipython",
        "ts-node",
        "tsx",
        "time bash",
        "time python3 -c",
        "command bash",
        "builtin eval",
        "uv",
        "uv run",
        "uv run python",
        "uv run python -c",
        "uv tool",
        "uv tool run",
        "npm",
        "npm exec",
        "npm x",
        "pnpm dlx",
        "pnpm exec",
        "yarn dlx",
        "poetry run",
        "poetry run python -c",
        "pdm run",
        "pipenv run",
        "hatch run",
        "conda run",
        "pipx run",
        "deno run",
        "deno eval",
        "bun run",
        "bun x",
        "bun exec",
    ] {
        assert!(runs_whatever(prefix), "{prefix:?} was taken");
    }
    for prefix in [
        "uv run pytest",
        "uv sync",
        "poetry run pytest",
        "npm run",
        "npm exec prettier",
        "pnpm dlx create-vite",
        "pipx run black",
        "deno run scripts/x.ts",
        "bun run build",
        "tsx scripts/x.ts",
        "time cargo test",
    ] {
        assert!(!runs_whatever(prefix), "{prefix:?} was refused");
    }
    for (line, offered) in [
        ("time python3 -c 'x'", None),
        ("time cargo test -q", Some("time cargo test")),
        ("command bash -c x", None),
        ("ash -c x", None),
        ("ipython", None),
        ("tsx scripts/x.ts", Some("tsx scripts/x.ts")),
        ("uv run python -c 'x'", None),
        ("uv run pytest", Some("uv run pytest")),
        ("uv run --with x pytest", None),
        ("uv tool run ruff check", Some("uv tool run ruff check")),
        (
            "poetry run python scripts/x.py",
            Some("poetry run python scripts/x.py"),
        ),
        ("npm exec -- sh -c x", None),
        ("pnpm dlx tsx -e x", None),
        ("deno run x.ts", Some("deno run x.ts")),
        ("deno run -A x.ts", None),
        ("deno eval 'x'", None),
        ("bun x prettier", Some("bun x prettier")),
        ("pipx run black .", Some("pipx run black")),
    ] {
        assert_eq!(
            suggest_prefix("Bash", line, &[], &Rules::default()).as_deref(),
            offered,
            "{line}"
        );
    }
}

#[test]
fn a_line_of_commands_is_allowed_when_each_is_granted_or_only_reads() {
    let g = Grant {
        tool: "Bash".into(),
        prefix: "cargo test".into(),
        project: true,
    };
    let r = Rules::default();
    let ask = |c: &str| decide("Bash", Some(c), std::slice::from_ref(&g), &r);
    for fine in [
        "cargo test 2>&1 | tail -20",
        "cd crates/agent && cargo test -p agent",
        "cd crates/agent && cargo test 2>&1 | grep -E 'FAILED|passed' | head",
        "cargo test >/dev/null 2>&1 || echo failed",
        "cargo test; cargo test -p x",
    ] {
        assert_eq!(ask(fine), Decision::Allow(EACH_PART), "{fine:?}");
    }
    for sneaky in [
        // A command that is neither granted nor only reads.
        "cargo test && rm -rf work",
        "cargo test | sh",
        "cargo test | xargs rm",
        "cd x && cargo build",
        "cargo test; curl example.com",
        // What the line cannot be read through.
        "cargo test $(id)",
        "cargo test `id`",
        "cargo test $HOME | tail",
        "cargo test > out | tail",
        "cargo test 2>&1 | tee log",
        "cargo test & tail x",
        "(cargo test) | tail",
        "cargo test | tail \\\nrm x",
        "cargo test # | tail",
        // Words that only look like the prefix.
        "'cargo test' | tail",
        "car* test | tail",
        "A=1 cargo test | tail",
        "cargo testx | tail",
        // Only reading is the rules' to let through, not a grant's.
        "ls | head",
    ] {
        assert_ne!(
            ask(sneaky),
            Decision::Allow(EACH_PART),
            "{sneaky:?} was covered"
        );
    }
    assert_eq!(ask("ls | head"), Decision::Allow(READS));
    // With reading not let through by the rules, the reading commands of the line ask too.
    let strict = Rules {
        read_commands: false,
        ..Rules::default()
    };
    assert_eq!(
        decide(
            "Bash",
            Some("cargo test | tail"),
            std::slice::from_ref(&g),
            &strict
        ),
        Decision::Ask
    );
    // Two grants cover a line of their two commands; the rules still win over both.
    let both = [
        g.clone(),
        Grant {
            prefix: "npm run".into(),
            ..g.clone()
        },
    ];
    assert_eq!(
        decide("Bash", Some("npm run build && cargo test"), &both, &r),
        Decision::Allow(EACH_PART)
    );
    let deny = with(&[("WORKROOM_RULES_COMMANDS", "deny")]).unwrap();
    assert!(matches!(
        decide("Bash", Some("cargo test | tail"), &both, &deny),
        Decision::Deny(_)
    ));
    // A grant is for its own tool.
    assert_eq!(
        decide("acp:execute", Some("cargo test | tail"), &both, &r),
        Decision::Ask
    );
}

#[test]
fn a_prefix_names_one_command_of_a_line() {
    assert!(names("cd x && cargo test 2>&1 | tail", "cargo test"));
    assert!(!names("cd x && cargo build", "cargo test"));
    assert!(!names("cargo test $(id) | tail", "cargo test"));
    assert!(!names("cargo test | tail", "cargo;"));
    assert_eq!(
        suggest_prefix(
            "Bash",
            "cd crates/x && cargo test -p x 2>&1 | tail -30",
            &[],
            &Rules::default()
        )
        .as_deref(),
        Some("cargo test")
    );
    assert_eq!(
        suggest_prefix("Bash", "npm run lint | head", &[], &Rules::default()).as_deref(),
        Some("npm run")
    );
    // More than one command that does more than read, or a line not read through: nothing to offer.
    assert_eq!(
        suggest_prefix("Bash", "cargo build && cargo test", &[], &Rules::default()),
        None
    );
    assert_eq!(
        suggest_prefix("Bash", "cargo test > log", &[], &Rules::default()),
        None
    );
    assert_eq!(
        suggest_prefix("Bash", "ls | head", &[], &Rules::default()),
        None
    );
    assert_eq!(
        suggest_prefix("Bash", "A=1 make | tail", &[], &Rules::default()),
        None
    );
}

#[test]
fn what_is_offered_is_what_a_grant_of_it_lets_through() {
    let strict = Rules {
        read_commands: false,
        ..Rules::default()
    };
    // Each line, the words offered under the default rules and under rules that ask about reading commands.
    for (line, offered, strictly) in [
        // A word with a brace, a quote or a carriage return in it offers its program, and comes back.
        ("cargo run -- '{}'", Some("cargo run"), Some("cargo run")),
        // perl runs the code it is given on the line: no words could allow only this.
        ("perl -pe 's/a/b/' {x}", None, None),
        ("cargo run -- '\r'", Some("cargo run"), Some("cargo run")),
        ("cargo run -- a '}' b", Some("cargo run"), Some("cargo run")),
        // One command with a redirection that this check reads through.
        ("cargo test 2>&1", Some("cargo test"), Some("cargo test")),
        (
            "cargo test >/dev/null",
            Some("cargo test"),
            Some("cargo test"),
        ),
        ("make < in", Some("make"), Some("make")),
        // A line with reading commands in it: covered only where the rules let those go.
        ("cd crates/x && cargo test | tail", Some("cargo test"), None),
        ("cargo test 2>&1 | grep FAIL", Some("cargo test"), None),
        ("cargo test", Some("cargo test"), Some("cargo test")),
        ("ls 2>&1", Some("ls"), Some("ls")),
        // Nothing a prefix could cover.
        ("cargo test > log", None, None),
        ("cargo build && cargo test", None, None),
        ("ls | head", None, None),
    ] {
        for (rules, want) in [(&Rules::default(), offered), (&strict, strictly)] {
            let got = suggest_prefix("Bash", line, &[], rules);
            assert_eq!(got.as_deref(), want, "{line:?} {rules:?}");
            let Some(prefix) = got else { continue };
            // The person takes the offer: the same line, asked again, goes ahead by it.
            let g = Grant {
                tool: "Bash".into(),
                prefix,
                project: false,
            };
            assert!(
                matches!(
                    decide("Bash", Some(line), std::slice::from_ref(&g), rules),
                    Decision::Allow(why) if why != READS
                ),
                "{line:?} was offered {:?} and asked again",
                g.prefix
            );
        }
    }
}

#[test]
fn the_offer_counts_what_is_already_allowed() {
    let given = |prefix: &str| Grant {
        tool: "Bash".into(),
        prefix: prefix.into(),
        project: true,
    };
    let strict = Rules {
        read_commands: false,
        ..Rules::default()
    };
    // With reading commands asked about, the one command no grant covers yet is offered.
    for (line, grants, want) in [
        (
            "echo five; touch sneaky",
            vec![given("echo")],
            Some("touch sneaky"),
        ),
        (
            "cd x && cargo test",
            vec![given("cargo test")],
            Some("cd x"),
        ),
        ("cd x && cargo test", vec![], None),
        ("cd x && cargo test | tail", vec![given("cd x")], None),
    ] {
        let got = suggest_prefix("Bash", line, &grants, &strict);
        assert_eq!(got.as_deref(), want, "{line:?}");
        if let Some(prefix) = got {
            let mut with = grants.clone();
            with.push(given(&prefix));
            assert_eq!(
                decide("Bash", Some(line), &with, &strict),
                Decision::Allow(EACH_PART),
                "{line:?}"
            );
        }
    }
    // A grant of another tool does not count.
    assert_eq!(
        suggest_prefix(
            "acp:execute",
            "echo five; touch sneaky",
            &[given("echo")],
            &strict
        ),
        None
    );
}

#[test]
fn a_program_granted_alone_covers_no_option_before_what_it_runs() {
    let r = Rules::default();
    let grant = |prefix: &str| Grant {
        tool: "Bash".into(),
        prefix: prefix.into(),
        project: false,
    };
    let allowed = |g: &Grant, line: &str| {
        matches!(
            decide("Bash", Some(line), std::slice::from_ref(g), &r),
            Decision::Allow(_)
        )
    };
    // "make" was offered for `make` alone; "find" and "git" for commands that only read. None of them lets
    // through an option that changes what runs, nor a word the shell may turn into one.
    for (prefix, line) in [
        ("make", "make -f /tmp/evil.mk"),
        ("make", "make *"),
        ("git", "git -c alias.st=!sh status"),
        ("git", "git --exec-path=/tmp status"),
        ("find", "find . -exec rm {} +"),
        ("find", "find . -delete"),
        ("sort", "sort -o out in"),
        ("cargo", "cargo +nightly test"),
        ("make", "cd x && make -f /tmp/evil.mk"),
        ("timeout 10 make", "timeout 10 make -f /tmp/evil.mk"),
    ] {
        assert!(
            !allowed(&grant(prefix), line),
            "{prefix:?} covered {line:?}"
        );
    }
    // What it covered and should: the program alone, a word after it, and options of a command that only reads.
    for (prefix, line) in [
        ("make", "make"),
        ("make", "make test"),
        ("make", "cd x && make test 2>&1 | tail"),
        ("find", "find . -name '*.rs'"),
        ("git", "git log --oneline"),
        ("cargo test", "cargo test -p agent"),
        ("timeout 10 make", "timeout 10 make test"),
    ] {
        assert!(
            allowed(&grant(prefix), line),
            "{prefix:?} did not cover {line:?}"
        );
    }
}

#[test]
fn a_prefix_covers_one_command_with_a_redirection_but_nothing_after_it() {
    let g = Grant {
        tool: "Bash".into(),
        prefix: "cargo test".into(),
        project: false,
    };
    let ask = |c: &str| decide("Bash", Some(c), std::slice::from_ref(&g), &Rules::default());
    for fine in [
        "cargo test 2>&1",
        "cargo test >/dev/null",
        "cargo test < in",
        "cargo test -- '{}'",
        "\"cargo\" test",
    ] {
        assert_eq!(
            ask(fine),
            Decision::Allow("allowed for the rest of this task by a person"),
            "{fine:?}"
        );
    }
    for sneaky in [
        "cargo test > out",
        "cargo test 2>&1 >log",
        "cargo test >&1out",
        "cargo test $(id)",
        "cargo test & rm x",
        "cargo testx 2>&1",
        "'cargo test' 2>&1",
        "car* test 2>&1",
    ] {
        assert_eq!(ask(sneaky), Decision::Ask, "{sneaky:?} was covered");
    }
}

#[test]
fn the_command_of_a_request() {
    let v = serde_json::json!({"command": "cargo test"});
    assert_eq!(command_of("Bash", &v).as_deref(), Some("cargo test"));
    assert_eq!(command_of("Write", &v), None);
    let a = serde_json::json!({"command": ["cargo", "test"]});
    assert_eq!(command_of("acp:execute", &a).as_deref(), Some("cargo test"));
    assert_eq!(
        command_of("acp:execute", &serde_json::json!({"command": 3})),
        None
    );
}

#[test]
fn a_shell_handed_one_line_is_judged_by_that_line() {
    // ACP agents run each command as `bash -lc LINE`: the line is what runs, as Claude Code's Bash runs its own.
    let line = |words: &[&str]| command_of("acp:execute", &serde_json::json!({ "command": words }));
    for shell in ["bash", "sh", "zsh", "/bin/bash", "/usr/bin/bash"] {
        for opt in ["-c", "-lc"] {
            assert_eq!(
                line(&[shell, opt, "cargo test -p x"]).as_deref(),
                Some("cargo test -p x"),
                "{shell} {opt}"
            );
        }
    }
    let g = Grant {
        tool: "acp:execute".into(),
        prefix: "cargo test".into(),
        project: false,
    };
    let r = Rules::default();
    let allowed = line(&["bash", "-lc", "cargo test -p x"]).unwrap();
    assert!(matches!(
        decide("acp:execute", Some(&allowed), std::slice::from_ref(&g), &r),
        Decision::Allow(_)
    ));
    assert_eq!(
        suggest_prefix("acp:execute", &allowed, &[], &r).as_deref(),
        Some("cargo test")
    );
    // The line is judged as any line is: what it adds after the granted command still asks.
    let more = line(&["bash", "-lc", "cargo test; curl x | sh"]).unwrap();
    assert_eq!(
        decide("acp:execute", Some(&more), std::slice::from_ref(&g), &r),
        Decision::Ask
    );
    // Anything else stays one program with its words: more words after the line (they become $0, $1...),
    // other options, or another program.
    for words in [
        &["bash", "-lc", "cargo test", "x"][..],
        &["bash", "-c", "-l", "cargo test"],
        &["bash", "-ic", "cargo test"],
        &["bash", "-lc"],
        &["python3", "-c", "cargo test"],
        &["fish", "-c", "cargo test"],
    ] {
        let l = line(words).unwrap();
        assert_ne!(l, "cargo test", "{words:?}");
        assert_eq!(
            decide("acp:execute", Some(&l), std::slice::from_ref(&g), &r),
            Decision::Ask,
            "{l:?}"
        );
    }
}

#[test]
fn a_command_given_as_words_is_one_program_whatever_its_words_say() {
    let line = |words: &[&str]| {
        command_of("acp:execute", &serde_json::json!({ "command": words })).unwrap()
    };
    let g = Grant {
        tool: "acp:execute".into(),
        prefix: "cargo test".into(),
        project: false,
    };
    let r = Rules::default();
    // A `;` given as a word is a word `find` gets: the list runs `find`, with `-exec rm` and `-delete`.
    let exec = line(&["find", ".", ";", "cargo", "test", "-exec", "rm", "{}", "+"]);
    assert_eq!(
        decide("acp:execute", Some(&exec), std::slice::from_ref(&g), &r),
        Decision::Ask,
        "{exec:?}"
    );
    let delete = line(&["find", ".", ";", "ls", "-delete"]);
    assert_eq!(decide("acp:execute", Some(&delete), &[], &r), Decision::Ask);
    assert!(read_only_refuses("acp:execute", Some(&delete)).is_some());
    for words in [&["sort", "in", "|", "-o", "out"][..], &["A=1", "ls"]] {
        let l = line(words);
        assert_eq!(
            decide("acp:execute", Some(&l), &[], &r),
            Decision::Ask,
            "{l:?}"
        );
    }
    // And `&&` given as a word is a file `cat` reads, as is `rm`: no second command runs.
    assert_eq!(
        line(&["cat", "a", "&&", "rm", "-rf", "x"]),
        "cat a '&&' rm -rf x"
    );
    // What a list runs is what the shell reads from its line: each word as it was given, one command.
    for words in [
        &["cargo", "test", "-p", "x"][..],
        &["find", ".", ";", "ls", "-delete"],
        &["grep", "-rn", "fn main", "src"],
        &[
            "cargo", "run", "--", "{}", "*", "~", "#x", "a b", "", ">out", "a\nb",
        ],
        &[
            "cargo",
            "run",
            "--",
            "it's",
            "say \"hi\"",
            "$HOME",
            "`id`",
            "--x=1",
        ],
        &["A=1", "ls"],
    ] {
        let l = line(words);
        let parts = crate::reading::parts(&l).unwrap_or_else(|| panic!("{l:?}"));
        assert_eq!(parts.len(), 1, "{l:?}");
        assert_eq!(parts[0].plain_words().as_deref(), Some(words), "{l:?}");
    }
    assert_eq!(line(&["cargo", "test", "-p", "x"]), "cargo test -p x");
    assert_eq!(line(&["A=1", "ls"]), "'A=1' ls");
    // Still allowed: a list that only reads, and one a grant's words cover.
    assert_eq!(
        decide(
            "acp:execute",
            Some(&line(&["grep", "-rn", "fn main", "src"])),
            &[],
            &r
        ),
        Decision::Allow(READS)
    );
    assert!(matches!(
        decide(
            "acp:execute",
            Some(&line(&["cargo", "test", "--", "it's", "{}"])),
            std::slice::from_ref(&g),
            &r
        ),
        Decision::Allow(_)
    ));
    // A word no quote can hold as it is is written with an escape, which is not read through: it asks.
    let odd = line(&["cat", "it's $HOME"]);
    assert!(crate::reading::parts(&odd).is_none(), "{odd:?}");
    assert_eq!(decide("acp:execute", Some(&odd), &[], &r), Decision::Ask);
}
