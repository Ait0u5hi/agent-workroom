//! The environment rules, case by case. The expected values were computed by an earlier implementation in Python, not
//! written by hand for this one.

use std::collections::BTreeMap;

use fence::env::{build, looks_like_credential, pass_refusal, Plan, Refusal, OWNED_PREFIXES};

type Pairs = &'static [(&'static str, &'static str)];
type Names = &'static [&'static str];

fn map(pairs: Pairs) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn list(names: Names) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// Names that look like a credential, and names that do not.
const LOOKS: Names = &[
    "ANTHROPIC_API_KEY",
    "API_KEY",
    "AUTH",
    "AWS_SECRET_ACCESS_KEY",
    "A_KEY_B",
    "BYPASS",
    "COMPASS",
    "COOKIE",
    "COOKIES",
    "CRED",
    "CREDENTIALS",
    "DB_PASSWORD",
    "GH_TOKEN",
    "JWT",
    "KEYS",
    "KEY_",
    "LC_MY_KEY",
    "LC_TOKEN",
    "MONKEY",
    "MY_KEY2",
    "OAUTH",
    "OPENAI_API_KEY",
    "PASS",
    "PASSPHRASE",
    "PASSWD",
    "SECRETS9",
    "SSH_AUTH_SOCK",
    "TOKENS",
    "X_AUTH_1",
    "api_key",
];
const PLAIN: Names = &[
    "",
    "AUTHOR",
    "DATABASE_URL",
    "DSN",
    "EDITOR",
    "GIT_AUTHOR_NAME",
    "HOME",
    "HTTP_PROXY",
    "KEYBOARD_LAYOUT",
    "KEYFILE",
    "KUBECONFIG",
    "LANG",
    "LC_ALL",
    "NETRC",
    "NODE_OPTIONS",
    "PAT",
    "PATH",
    "S",
    "SESSION",
    "TERM",
    "TOKENIZER",
    "TZ",
    "WORKROOM_HOME",
    "WORKROOM_OVERLAY",
    "_",
];

#[test]
fn which_names_look_like_a_credential() {
    for name in LOOKS {
        assert!(looks_like_credential(name), "{name:?}");
    }
    for name in PLAIN {
        assert!(!looks_like_credential(name), "{name:?}");
    }
}

/// Name, declared, removed, set by the program, and why it may not be on a pass list.
const PASS: &[(&str, Names, Names, Names, Option<Refusal>)] = &[
    ("EDITOR", &[], &[], &[], None),
    ("NODE_OPTIONS", &[], &[], &[], None),
    ("HTTP_PROXY", &[], &[], &[], None),
    ("API_KEY", &[], &[], &[], Some(Refusal::Credential)),
    ("api_key", &[], &[], &[], Some(Refusal::Credential)),
    ("MY_VAR", &["MY_VAR"], &[], &[], Some(Refusal::Declared)),
    ("my_var", &["MY_VAR"], &[], &[], Some(Refusal::Declared)),
    ("MY_VAR", &["other"], &[], &[], None),
    ("WORKROOM_OVERLAY", &[], &[], &[], Some(Refusal::Owned)),
    ("workroom_x", &[], &[], &[], Some(Refusal::Owned)),
    ("GIT_AUTHOR_NAME", &[], &[], &[], Some(Refusal::Owned)),
    ("GIT_CONFIG_COUNT", &[], &[], &[], Some(Refusal::Owned)),
    ("GIT_DIR", &[], &[], &[], None),
    ("PLAIN", &[], &["PLAIN"], &[], Some(Refusal::Owned)),
    ("plain", &[], &["PLAIN"], &[], Some(Refusal::Owned)),
    ("PLAIN", &[], &[], &["plain"], Some(Refusal::Owned)),
    ("A-B", &[], &[], &[], Some(Refusal::Form)),
    ("A=B", &[], &[], &[], Some(Refusal::Form)),
    ("1A", &[], &[], &[], Some(Refusal::Form)),
    ("", &[], &[], &[], Some(Refusal::Form)),
    ("A B", &[], &[], &[], Some(Refusal::Form)),
    ("A*", &[], &[], &[], Some(Refusal::Form)),
    ("_OK", &[], &[], &[], None),
    ("BYPASS", &[], &[], &[], Some(Refusal::Credential)),
    ("KEYFILE", &[], &[], &[], None),
    ("API_KEY", &["API_KEY"], &[], &[], Some(Refusal::Declared)),
    (
        "WORKROOM_TOKEN",
        &["WORKROOM_TOKEN"],
        &[],
        &[],
        Some(Refusal::Declared),
    ),
];

#[test]
fn what_a_pass_list_may_name() {
    for (name, declared, removed, harness, want) in PASS {
        let got = pass_refusal(name, declared, removed, harness, &OWNED_PREFIXES);
        assert_eq!(
            got, *want,
            "{name:?} declared {declared:?} removed {removed:?} set {harness:?}"
        );
    }
}

const INHERITED: Pairs = &[
    ("API_KEY", "fake-key"),
    ("EDITOR", "vi"),
    ("WORKROOM_OVERLAY", "/somewhere"),
    ("GH_TOKEN", "fake-gh"),
    ("HOME", "/root"),
    ("LANG", "C.UTF-8"),
    ("LC_ALL", "C.UTF-8"),
    ("LC_TOKEN", "fake-lc"),
    ("MODEL_KEY", "fake-model-key"),
    ("NODE_OPTIONS", "--max-old-space-size=256"),
    ("PATH", "/usr/bin:/bin"),
    ("Path", "lower-case-twin"),
    ("SSH_AUTH_SOCK", "/run/fake.sock"),
    ("TERM", "xterm"),
    ("TZ", "UTC"),
    ("USER", "u"),
    ("mixed_Case", "v"),
];

struct Case {
    keep: Names,
    passed: Names,
    removed: Names,
    harness: Pairs,
    declared: Names,
    want: Pairs,
}

const BUILD: &[Case] = &[
    Case {
        keep: &[],
        passed: &[],
        removed: &[],
        harness: &[],
        declared: &[],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["EDITOR", "NODE_OPTIONS"],
        removed: &[],
        harness: &[],
        declared: &[],
        want: &[
            ("EDITOR", "vi"),
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("NODE_OPTIONS", "--max-old-space-size=256"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["EDITOR", "NOT_SET"],
        removed: &[],
        harness: &[],
        declared: &[],
        want: &[
            ("EDITOR", "vi"),
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &["MODEL_KEY"],
        passed: &[],
        removed: &[],
        harness: &[],
        declared: &["MODEL_KEY"],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("MODEL_KEY", "fake-model-key"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &["MODEL_KEY"],
        passed: &[],
        removed: &[],
        harness: &[],
        declared: &["model_key"],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("MODEL_KEY", "fake-model-key"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["API_KEY"],
        removed: &[],
        harness: &[],
        declared: &["API_KEY"],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["API_KEY"],
        removed: &[],
        harness: &[],
        declared: &["api_key"],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["EDITOR"],
        removed: &["EDITOR"],
        harness: &[],
        declared: &[],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["EDITOR"],
        removed: &["editor"],
        harness: &[],
        declared: &[],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["EDITOR"],
        removed: &[],
        harness: &[("EDITOR", "set-by-workroom")],
        declared: &[],
        want: &[
            ("EDITOR", "set-by-workroom"),
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &[],
        removed: &["PATH"],
        harness: &[],
        declared: &[],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &[],
        removed: &[],
        harness: &[("WORKROOM_SESSION", "s1"), ("PATH", "/harness/bin")],
        declared: &[],
        want: &[
            ("WORKROOM_SESSION", "s1"),
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/harness/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &[],
        removed: &[],
        harness: &[],
        declared: &["LANG"],
        want: &[
            ("HOME", "/root"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &[],
        removed: &[],
        harness: &[],
        declared: &["lc_all"],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &["GH_TOKEN"],
        passed: &["SSH_AUTH_SOCK"],
        removed: &["TERM"],
        harness: &[("GIT_AUTHOR_NAME", "workroom")],
        declared: &["GH_TOKEN", "API_KEY"],
        want: &[
            ("GH_TOKEN", "fake-gh"),
            ("GIT_AUTHOR_NAME", "workroom"),
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("SSH_AUTH_SOCK", "/run/fake.sock"),
            ("TZ", "UTC"),
            ("USER", "u"),
        ],
    },
    Case {
        keep: &[],
        passed: &["mixed_Case", "Path"],
        removed: &[],
        harness: &[],
        declared: &[],
        want: &[
            ("HOME", "/root"),
            ("LANG", "C.UTF-8"),
            ("LC_ALL", "C.UTF-8"),
            ("PATH", "/usr/bin:/bin"),
            ("Path", "lower-case-twin"),
            ("TERM", "xterm"),
            ("TZ", "UTC"),
            ("USER", "u"),
            ("mixed_Case", "v"),
        ],
    },
];

#[test]
fn what_a_child_starts_with() {
    for (n, c) in BUILD.iter().enumerate() {
        let plan = Plan {
            keep: list(c.keep),
            passed: list(c.passed),
            removed: list(c.removed),
            declared: list(c.declared),
            harness: map(c.harness),
        };
        assert_eq!(build(&map(INHERITED), &plan), map(c.want), "case {n}");
    }
}
