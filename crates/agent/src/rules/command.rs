//! A command as the rules read it: the line of a request, whether it only reads, the prefix a grant covers and
//! the one offered, and the programs that start others.

use super::*;

/// The tools a grant may name a command prefix for: they run one shell command, given in their input.
pub fn runs_command(tool: &str) -> bool {
    tool == "Bash" || tool == "acp:execute"
}

/// The command a request runs, when its tool runs one, as a shell line: Claude Code's `Bash` gives it as `command`,
/// and an ACP agent's `execute` call as `command`, a string or a list of words. A list is one program and its words,
/// run as they are: it becomes the line that runs exactly those words, each quoted where the shell would read more
/// into it (`quote_word`). So a `;` or `|` given as a word of its own is a word, never the end of a command, and the
/// rules judge the one program the list runs (`["find", ".", ";", "ls", "-delete"]` is `find . ';' ls -delete`).
pub fn command_of(tool: &str, input: &serde_json::Value) -> Option<String> {
    if !runs_command(tool) {
        return None;
    }
    match &input["command"] {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(words) if shell_line(words).is_some() => shell_line(words),
        serde_json::Value::Array(words) => words
            .iter()
            .enumerate()
            .map(|(i, w)| w.as_str().map(|w| quote_word(w, i == 0)))
            .collect::<Option<Vec<_>>>()
            .map(|w| w.join(" ")),
        _ => None,
    }
}

/// The line a list hands a shell to run, when the list is exactly a POSIX shell, `-c` or `-lc`, and that line (as
/// ACP agents run each command: `["bash", "-lc", LINE]`). That shell runs the line as Claude Code's Bash runs its own,
/// so the rules judge the line, part by part. With any other word (a further word becomes `$0`, another option
/// changes how the shell runs) the list stays one program with its words.
fn shell_line(words: &[serde_json::Value]) -> Option<String> {
    let [shell, opt, line] = words else {
        return None;
    };
    let shell = shell.as_str()?;
    let name = shell.rsplit('/').next().unwrap_or(shell);
    let known = matches!(name, "bash" | "sh" | "zsh" | "dash")
        && (shell == name
            || matches!(
                shell,
                "/bin/bash"
                    | "/bin/sh"
                    | "/bin/zsh"
                    | "/bin/dash"
                    | "/usr/bin/bash"
                    | "/usr/bin/sh"
                    | "/usr/bin/zsh"
                    | "/usr/bin/dash"
            ));
    (known && matches!(opt.as_str()?, "-c" | "-lc")).then(|| line.as_str().map(str::to_string))?
}

/// One word of a list as the shell would give it to the program unchanged: as it is when it is plain, else in single
/// quotes, or in double quotes when it holds a single quote. A word that neither can hold as it is (both quotes, or a
/// single quote with `$`, `` ` `` or `\`) is written with escapes, which no check here reads through: it asks. The
/// first word, the program, is quoted when it holds `=`, as the shell would otherwise take it to set a variable.
fn quote_word(word: &str, program: bool) -> String {
    let plain = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c, '-' | '_' | '.' | '/' | ':' | '@' | '%' | '+' | ',')
            || (c == '=' && !program)
    };
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else if !word.contains('\'') {
        format!("'{word}'")
    } else if !word.contains(['"', '$', '`', '\\']) {
        format!("\"{word}\"")
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Characters by which a shell line does more than run one program with its words: a second command (`;`, `&`, `|`,
/// a new line), a command inside the line (`` ` ``, `$(`), a redirection, a variable, a group or an escape. A command
/// that has any of them is never covered by a prefix, so "cargo test" never allows `cargo test; curl ...`. It asks.
const SHELL_SPECIAL: [char; 14] = [
    ';', '&', '|', '`', '$', '<', '>', '(', ')', '{', '}', '\\', '\n', '\r',
];

/// Is `command` one simple command, with nothing in it that a prefix could not see?
pub fn is_simple(command: &str) -> bool {
    !command.trim().is_empty() && !command.contains(SHELL_SPECIAL)
}

/// Does `command` start with the words of `prefix`, whole words, and is it one simple command?
pub fn starts_with(command: &str, prefix: &str) -> bool {
    if !is_simple(command) || !is_simple(prefix) {
        return false;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    let want: Vec<&str> = prefix.split_whitespace().collect();
    !want.is_empty() && words.len() >= want.len() && words[..want.len()] == want[..]
}

/// Is `line` several commands (joined by pipes, `;`, `&&` or `||`) of which one starts with the words of `prefix`?
/// The line must be one that `reading::parts` reads through: no variable, command inside the line, group, background
/// job or output to a file.
pub fn names(line: &str, prefix: &str) -> bool {
    is_simple(prefix)
        && crate::reading::parts(line)
            .is_some_and(|parts| parts.iter().any(|p| p.starts_with(prefix)))
}

/// Is each command of `line` either one a grant's words cover (`granted`) or, where `reads_ok`, one that only reads?
/// At least one must be granted: a line that only reads is the rules' to let through (`reading::only_reads`).
/// False when the line is one command or cannot be read through: then the whole line is what a grant must cover
/// (`Grant::covers`).
pub(super) fn each_part_covered(
    line: &str,
    granted: &dyn Fn(&crate::reading::Part) -> bool,
    reads_ok: bool,
) -> bool {
    let Some(parts) = crate::reading::parts(line) else {
        return false;
    };
    if parts.len() < 2 {
        return false;
    }
    let mut any = false;
    for part in &parts {
        if granted(part) {
            any = true;
        } else if !(reads_ok && part.reads()) {
            return false;
        }
    }
    any
}

/// The prefix to offer for "always allow" on a request to use `tool` to run `command`: its program and, when the next
/// word is a plain word (a subcommand such as `test` in `cargo test`), that word too; a program that only starts
/// another (`sudo`, `nohup`, `timeout 10`) is offered with the one it starts, never alone. On a line of several commands
/// joined by pipes, `;`, `&&` or `||`, it is the one command in it that the `grants` already given do not cover and
/// that does more than read, or reads where `rules` ask about that (`cd x && cargo test 2>&1 | tail` offers `cargo
/// test`). None when no prefix could cover the line: a line this check cannot read through, or with more than one
/// such command. The words are offered only when, granted, they would let this very line through (`decide`), so what
/// is offered is what is then allowed.
pub fn suggest_prefix(
    tool: &str,
    command: &str,
    grants: &[Grant],
    rules: &Rules,
) -> Option<String> {
    let parts = crate::reading::parts(command);
    let mut reads_only = false;
    let words: Vec<&str> = match &parts {
        Some(parts) => {
            let covered = |p: &crate::reading::Part| {
                (rules.read_commands && p.reads()) || grants.iter().any(|g| g.covers_part(tool, p))
            };
            let mut open = parts.iter().filter(|p| !covered(p));
            // One command that only reads offers its own words, as a simple one does (`ls -la` offers `ls`).
            let one = match (open.next(), open.next()) {
                (Some(one), None) => one,
                (None, _) if parts.len() == 1 => &parts[0],
                _ => return None,
            };
            reads_only = one.reads();
            one.plain_words()?
        }
        // A simple command this check does not read through (one with a comment) is taken by its words.
        None if is_simple(command) => command.split_whitespace().collect(),
        None => return None,
    };
    // A program that only starts another (`sudo`, `nohup`, `env`, `timeout 10` ...) is looked through, with its
    // options, to the one it starts: that one is offered as it would be alone, after them (`timeout 10 cargo test`).
    let start = past_starters(&words)?;
    // A command that sets a variable (`A=1 make`, `env A=1 make`) is offered no prefix: the variable is the point of it.
    if words[..start].iter().any(|w| sets_variable(w)) {
        return None;
    }
    let mut rest = words[start..].iter().copied();
    let program = rest.next()?;
    if program.contains('=') {
        return None;
    }
    let plain = |w: &str| {
        w.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':')
            && !w.starts_with('-')
    };
    // A program that runs whatever code it is handed (python3, node, bash ...) is never offered alone: "python3" would
    // let every script and every `python3 -c` through. It is offered with the one thing it runs: a module
    // (`python3 -m unittest`) or a script (`python3 scripts/x.py`); code given on the line itself gets no prefix.
    let tail = if runs_any_code(program) {
        let named = names_what_it_runs(&words[start..])?;
        words[start..=start + named].join(" ")
    } else {
        match rest.next() {
            Some(sub) if plain(sub) => format!("{program} {sub}"),
            // An option before the subcommand can change what the program runs (`git -c alias.x=!sh`, `make -f`,
            // `cargo --config`, `npm --prefix`): the program alone would let them all through. Only a command that
            // only reads is offered by its program then (`ls -la` offers `ls`).
            Some(opt) if (opt.starts_with('-') || opt.starts_with('+')) && !reads_only => {
                return None
            }
            _ => program.to_string(),
        }
    };
    let prefix = words[..start]
        .iter()
        .copied()
        .chain([tail.as_str()])
        .collect::<Vec<_>>()
        .join(" ");
    if runs_whatever(&prefix) {
        return None;
    }
    // Asked as `decide` would be once the words are granted, with the rule on commands at "ask" (the only rule under
    // which a command is put to the person): a grant must be what lets the line through, and this one must be needed.
    let asked = Rules {
        commands: Answer::Ask,
        ..rules.clone()
    };
    let by_grant = |grants: &[Grant]| matches!(decide(tool, Some(command), grants, &asked), Decision::Allow(why) if why != READS);
    let mut with = grants.to_vec();
    with.push(Grant {
        tool: tool.into(),
        prefix: prefix.clone(),
        project: false,
    });
    (!by_grant(grants) && by_grant(&with)).then_some(prefix)
}

/// Would a grant of the words `prefix` let through whatever code a command hands on? It would when, past the
/// programs that only start another and the variables they set (`sudo`, `env A=1`, `nohup`, `timeout 10`), the words
/// end before a program, or reach one that runs any code (`runs_any_code`) without naming the one thing it runs: they
/// end at it (`python3`, `sudo bash`), or go on to an option, which may be code given on the line (`bash -c`, `bash
/// -lc`, `python3 -c`, `node -e`). So do words this check cannot read through: a starter's option it does not know,
/// or shell code (`eval`). Quotes are taken off first, as the shell would (`'bash'` is bash).
///
/// The one rule for such words, asked where "always allow" is offered (`suggest_prefix`), where words a person typed
/// are taken (the engine's answer to a request), and where a grant is asked whether it covers a command
/// (`Grant::covers`), so a grant of them saved before covers nothing. An empty prefix is not asked about here: it is
/// a grant of the whole tool, given as such.
pub fn runs_whatever(prefix: &str) -> bool {
    let words: Vec<String> = prefix
        .split_whitespace()
        .map(|w| w.replace(['\'', '"'], ""))
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let Some(start) = past_starters(&words) else {
        return true;
    };
    let Some(program) = words.get(start) else {
        return true;
    };
    let name = program.rsplit('/').next().unwrap_or(program);
    // Words that stop short of a runner's (`uv`, `npm`, `uv tool`) cover it too: `npm` covers `npm exec sh -c ...`.
    let short_of_a_runner = STARTERS.iter().any(|s| {
        s.words.len() > words.len() - start
            && s.words[0] == name
            && s.words[1..].starts_with(&words[start + 1..])
    });
    short_of_a_runner || (runs_any_code(program) && names_what_it_runs(&words[start..]).is_none())
}

/// For a program that runs any code (`words[0]`), how many of the words after it name the one thing it runs: a
/// module (`-m unittest`, two) or a script (`scripts/x.py`, one). None when they do not: no word follows, or an
/// option does (`-c`, `-lc`, `-e`, `-p`), which may be code given on the line.
fn names_what_it_runs(words: &[&str]) -> Option<usize> {
    let program = words.first()?;
    let name = program.rsplit('/').next().unwrap_or(program);
    // A runner of scripts and packages runs the one its subcommand names, and takes code on the line by another.
    if ["deno", "bun", "pipx"].contains(&name) {
        match *words.get(1)? {
            "run" | "x" => return words.get(2).filter(|w| names_a_file(w)).map(|_| 2),
            "eval" | "exec" | "repl" => return None,
            _ => {}
        }
    }
    match *words.get(1)? {
        "-m" => words.get(2).filter(|m| names_a_file(m)).map(|_| 2),
        w if names_a_file(w) => Some(1),
        _ => None,
    }
}

/// A program that runs any code it is handed, on its line or in a file: an interpreter, a shell, or a runner of any
/// package (`npx`). Named by its file name, so `/usr/bin/python3` and `python3.12` are among them.
pub fn runs_any_code(program: &str) -> bool {
    let name = program.rsplit('/').next().unwrap_or(program);
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    [
        "python",
        "pypy",
        "node",
        "nodejs",
        "deno",
        "bun",
        "bunx",
        "npx",
        "uvx",
        "pipx",
        "bash",
        "sh",
        "zsh",
        "dash",
        "fish",
        "ksh",
        "perl",
        "ruby",
        "php",
        "lua",
        "luajit",
        "rscript",
        "pwsh",
        "powershell",
        "osascript",
        "tclsh",
        "awk",
        "gawk",
        "env",
        "xargs",
        "eval",
        "exec",
        "sudo",
        "nohup",
        "timeout",
        "nice",
        "stdbuf",
        "setsid",
        "flock",
        "watch",
        "script",
        "ionice",
        "taskset",
        "doas",
        "ash",
        "csh",
        "tcsh",
        "mksh",
        "ipython",
        "ts-node",
        "tsx",
        "time",
        "command",
        "builtin",
    ]
    .contains(&base.to_ascii_lowercase().as_str())
}

/// A word that could be a script or a module's name: no option, nothing the shell would make more of.
fn names_a_file(w: &str) -> bool {
    !w.starts_with('-')
        && w.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '@'))
}

/// Does `word` set a variable for the program after it (`A=1`), as the shell, `env` and `sudo` read it?
fn sets_variable(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// A program that does nothing but start the program named after it, with its own options before that one: the
/// options that stand alone (`flags`), those that take the word after them (`with_word`, also written joined: `-n5`,
/// `-oL`, `--signal=KILL`), and how many words come after the options and before the program (`timeout`'s
/// duration). An option not listed here is one this check does not know: it might take the next word, or have the
/// starter run a shell itself (`sudo -s`, `flock -c`, `env -S`).
struct Starter {
    words: &'static [&'static str],
    flags: &'static [&'static str],
    with_word: &'static [&'static str],
    leading: usize,
}

const fn starter(words: &'static [&'static str]) -> Starter {
    Starter {
        words,
        flags: &[],
        with_word: &[],
        leading: 0,
    }
}

const STARTERS: &[Starter] = &[
    starter(&["env"]),
    starter(&["sudo"]),
    starter(&["doas"]),
    starter(&["nohup"]),
    Starter {
        flags: &["-c", "-l"],
        with_word: &["-a"],
        ..starter(&["exec"])
    },
    Starter {
        with_word: &["-n", "--adjustment"],
        ..starter(&["nice"])
    },
    Starter {
        flags: &["--preserve-status", "--foreground", "-v", "--verbose"],
        with_word: &["-s", "--signal", "-k", "--kill-after"],
        leading: 1,
        ..starter(&["timeout"])
    },
    Starter {
        with_word: &["-i", "-o", "-e", "--input", "--output", "--error"],
        ..starter(&["stdbuf"])
    },
    Starter {
        flags: &["-c", "--ctty", "-f", "--fork", "-w", "--wait"],
        ..starter(&["setsid"])
    },
    Starter {
        flags: &["-t", "--ignore"],
        with_word: &["-c", "--class", "-n", "--classdata"],
        ..starter(&["ionice"])
    },
    Starter {
        flags: &["-c", "--cpu-list", "-a", "--all-tasks"],
        leading: 1,
        ..starter(&["taskset"])
    },
    Starter {
        flags: &[
            "-s",
            "--shared",
            "-x",
            "-e",
            "--exclusive",
            "-n",
            "--nb",
            "--nonblock",
            "-u",
            "--unlock",
            "-o",
            "--close",
            "-F",
            "--no-fork",
            "--verbose",
        ],
        with_word: &["-w", "--wait", "--timeout", "-E", "--conflict-exit-code"],
        leading: 1,
        ..starter(&["flock"])
    },
    Starter {
        flags: &[
            "-0",
            "--null",
            "-r",
            "--no-run-if-empty",
            "-t",
            "--verbose",
            "-p",
            "--interactive",
            "-x",
            "--exit",
        ],
        with_word: &[
            "-n",
            "--max-args",
            "-L",
            "--max-lines",
            "-P",
            "--max-procs",
            "-d",
            "--delimiter",
            "-E",
            "-s",
            "--max-chars",
            "-a",
            "--arg-file",
        ],
        ..starter(&["xargs"])
    },
    Starter {
        flags: &["-p"],
        ..starter(&["time"])
    },
    Starter {
        flags: &["-p"],
        ..starter(&["command"])
    },
    starter(&["builtin"]),
    // The runners of a project's or a package's programs: what follows them is any program.
    starter(&["uv", "run"]),
    starter(&["uv", "tool", "run"]),
    starter(&["npm", "exec"]),
    starter(&["npm", "x"]),
    starter(&["pnpm", "exec"]),
    starter(&["pnpm", "dlx"]),
    starter(&["yarn", "exec"]),
    starter(&["yarn", "dlx"]),
    starter(&["poetry", "run"]),
    starter(&["pdm", "run"]),
    starter(&["pipenv", "run"]),
    starter(&["hatch", "run"]),
    Starter {
        with_word: &["-n", "--name", "-p", "--prefix"],
        ..starter(&["conda", "run"])
    },
];

/// Programs whose words are shell code, whatever they are: nothing after them names one program.
const SHELL_CODE: [&str; 3] = ["eval", "watch", "script"];

/// Where the program of a command's `words` is, past the programs that only start the next one (`STARTERS`), their
/// options, and the variables set for it (`A=1`, `env A=1`): the index of its first word, or the number of words
/// when they end before one. None when a starter's words could not be read through: an option this check does not
/// know, or words that are shell code (`eval`, `watch`, `script`).
/// How many words a prefix has, and its program, when it names a program alone, with no subcommand after it (`make`,
/// `timeout 10 make`); None when it names more (`cargo test`) or cannot be read through.
pub(super) fn lone_program(prefix: &str) -> Option<(usize, &str)> {
    let words: Vec<&str> = prefix.split_whitespace().collect();
    let start = past_starters(&words)?;
    (words.len() == start + 1).then(|| (words.len(), words[start]))
}

fn past_starters(words: &[&str]) -> Option<usize> {
    let mut i = 0;
    loop {
        while words.get(i).is_some_and(|w| sets_variable(w)) {
            i += 1;
        }
        let Some(word) = words.get(i) else {
            return Some(words.len());
        };
        let name = word.rsplit('/').next().unwrap_or(word);
        if SHELL_CODE.contains(&name) {
            return None;
        }
        let Some(s) = STARTERS
            .iter()
            .filter(|s| s.words[0] == name && words[i + 1..].starts_with(&s.words[1..]))
            .max_by_key(|s| s.words.len())
        else {
            return Some(i);
        };
        i += s.words.len();
        while let Some(w) = words.get(i) {
            if *w == "--" {
                i += 1;
                break;
            }
            if !w.starts_with('-') || *w == "-" {
                break;
            }
            let joined = |o: &&str| {
                if o.starts_with("--") {
                    w.strip_prefix(*o).is_some_and(|r| r.starts_with('='))
                } else {
                    w.len() > o.len() && w.starts_with(*o)
                }
            };
            if s.flags.contains(w)
                || (s.words == ["nice"] && w[1..].bytes().all(|b| b.is_ascii_digit()))
            {
                i += 1;
            } else if s.with_word.contains(w) {
                i += 2;
            } else if s.with_word.iter().any(joined) {
                i += 1;
            } else {
                return None;
            }
        }
        i = (i + s.leading).min(words.len());
    }
}
