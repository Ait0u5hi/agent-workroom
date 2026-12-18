//! Who answers when the agent asks to use a tool: a rule or the person.

/// Who answers a request to use a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow(&'static str),
    Deny(&'static str),
    Ask,
}

/// How the tool of an ACP agent's request is named here: by the kind the agent gives it (`read`, `edit`, `delete`,
/// `move`, `search`, `execute`, `think`, `fetch`, `switch_mode` or `other`), not by the agent's own name for it, which
/// differs from program to program. A request with no kind, or one this program does not know, is `acp:other`.
pub fn acp_tool(kind: Option<&str>) -> String {
    const KNOWN: [&str; 10] = [
        "read",
        "edit",
        "delete",
        "move",
        "search",
        "execute",
        "think",
        "fetch",
        "switch_mode",
        "other",
    ];
    match kind.filter(|k| KNOWN.contains(k)) {
        Some(k) => format!("acp:{k}"),
        None => "acp:other".into(),
    }
}
/// The tool by which the agent asks the person a question. Only a person can answer it.
pub const QUESTION_TOOL: &str = "AskUserQuestion";
/// The tool Claude Code asks with, in plan mode, to start work on its plan. Its input carries the plan (`plan`, the
/// text of the plan file, and `planFilePath`). Like a question it is the person's to answer: no rule or grant does.
pub const PLAN_TOOL: &str = "ExitPlanMode";
/// An ACP agent's request to change its mode (`acp_tool` of the kind `switch_mode`): leaving plan mode, or going to a
/// mode that may act without asking, after which Workroom's rules no longer see what it does. No rule or grant
/// allows it: the person answers each one, unless their rules refuse other tools, which refuses it too.
pub const MODE_TOOL: &str = "acp:switch_mode";

/// What a rule of the person's says about a kind of request: let it through, ask the person, or refuse it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Ask,
    Deny,
}

impl Answer {
    pub fn word(self) -> &'static str {
        match self {
            Answer::Allow => "allow",
            Answer::Ask => "ask",
            Answer::Deny => "deny",
        }
    }

    /// How much it lets through: a refusal least, a "go ahead" most.
    pub fn reach(self) -> u8 {
        match self {
            Answer::Deny => 0,
            Answer::Ask => 1,
            Answer::Allow => 2,
        }
    }

    /// The one of two answers that lets less through.
    pub fn stricter(self, other: Answer) -> Answer {
        if other.reach() < self.reach() {
            other
        } else {
            self
        }
    }
}

/// The kinds of request an agent makes, as the person's rules name them. Reading the work copy is not one: the agent
/// program reads its own work copy without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Edits,
    Commands,
    OtherTools,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Edits, Kind::Commands, Kind::OtherTools];

    /// The tools of each kind. A tool that is not named here is one of the other tools.
    pub fn of(tool: &str) -> Kind {
        match tool {
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => Kind::Edits,
            "Bash" | "BashOutput" | "KillShell" | "KillBash" => Kind::Commands,
            "acp:edit" | "acp:delete" | "acp:move" => Kind::Edits,
            "acp:execute" => Kind::Commands,
            _ => Kind::OtherTools,
        }
    }

    /// The rule's name in the settings, and its environment variable.
    pub fn setting(self) -> (&'static str, &'static str) {
        match self {
            Kind::Edits => ("rules.edits", "WORKROOM_RULES_EDITS"),
            Kind::Commands => ("rules.commands", "WORKROOM_RULES_COMMANDS"),
            Kind::OtherTools => ("rules.other_tools", "WORKROOM_RULES_OTHER_TOOLS"),
        }
    }

    /// In words, for "Before you start" and for the agent when it is refused.
    pub fn words(self) -> &'static str {
        match self {
            Kind::Edits => "changing files",
            Kind::Commands => "running commands",
            Kind::OtherTools => "other tools (fetching a web page, and the like)",
        }
    }
}

/// The variable of the rule on commands that only read (`reading::only_reads`).
pub const READ_COMMANDS_VAR: &str = "WORKROOM_RULES_READ_COMMANDS";

/// The person's standing rules. Every request asks by default, but for a command that only reads files (listing,
/// reading, searching), which goes ahead as the agent program's own reading tools do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub edits: Answer,
    pub commands: Answer,
    pub other_tools: Answer,
    /// May a command that only reads go ahead without asking? Otherwise it is a command like any other. A refusal of
    /// commands refuses it too.
    pub read_commands: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            edits: Answer::Ask,
            commands: Answer::Ask,
            other_tools: Answer::Ask,
            read_commands: true,
        }
    }
}

impl Rules {
    pub fn get(&self, kind: Kind) -> Answer {
        match kind {
            Kind::Edits => self.edits,
            Kind::Commands => self.commands,
            Kind::OtherTools => self.other_tools,
        }
    }

    /// Read the rules through `var`, as the other settings are read. Unset or empty: the default.
    pub fn from_lookup(var: &dyn Fn(&str) -> Option<String>) -> Result<Rules, String> {
        let mut rules = Rules::default();
        for kind in Kind::ALL {
            let (key, name) = kind.setting();
            let answer = match var(name).as_deref().map(str::trim) {
                None | Some("") => continue,
                Some("allow") => Answer::Allow,
                Some("ask") => Answer::Ask,
                Some("deny") => Answer::Deny,
                Some(other) => return Err(format!("{key} is allow, ask or deny (got {other:?})")),
            };
            match kind {
                Kind::Edits => rules.edits = answer,
                Kind::Commands => rules.commands = answer,
                Kind::OtherTools => rules.other_tools = answer,
            }
        }
        rules.read_commands = match var(READ_COMMANDS_VAR).as_deref().map(str::trim) {
            None | Some("") | Some("allow") => true,
            Some("ask") => false,
            Some(other) => {
                return Err(format!(
                    "rules.read_commands is allow or ask (got {other:?})"
                ))
            }
        };
        Ok(rules)
    }

    /// Each rule as the stricter of the two. A turn that runs keeps the rules it started with, and a rule the person
    /// made stricter meanwhile holds at once: a looser one waits for the next turn, after "Before you start".
    pub fn stricter(&self, other: &Rules) -> Rules {
        Rules {
            edits: self.edits.stricter(other.edits),
            commands: self.commands.stricter(other.commands),
            other_tools: self.other_tools.stricter(other.other_tools),
            read_commands: self.read_commands && other.read_commands,
        }
    }
}

/// A standing "yes" a person gave in answer to a request: to a tool, for the rest of one task or for every task of a
/// project. A grant on a command tool may hold only for commands that start with some words (`prefix`); an empty
/// prefix is the whole tool, as every grant was before there were prefixes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub tool: String,
    pub prefix: String,
    pub project: bool,
}

impl Grant {
    pub fn task(tool: &str) -> Grant {
        Grant {
            tool: tool.into(),
            prefix: String::new(),
            project: false,
        }
    }

    /// Does this grant cover a request to use `tool`, with `command` when the tool runs one? A prefix covers one
    /// command that starts with its words: a simple one, or one that `reading::parts` reads through as a single
    /// command (`cargo test 2>&1`, `make < in`, `cargo run -- '{}'`).
    pub fn covers(&self, tool: &str, command: Option<&str>) -> bool {
        if self.tool != tool {
            return false;
        }
        if self.prefix.is_empty() {
            return true;
        }
        // Words that let any code through cover nothing, even saved before they were refused (`runs_whatever`).
        if runs_whatever(&self.prefix) {
            return false;
        }
        command.is_some_and(|c| {
            (starts_with(c, &self.prefix) && self.no_option_after(c))
                || (is_simple(&self.prefix)
                    && crate::reading::parts(c)
                        .is_some_and(|parts| parts.len() == 1 && self.covers_words_of(&parts[0])))
        })
    }

    /// A program granted alone, with no subcommand (`make`, `git`, `timeout 10 make`), covers a command only when
    /// the word after it is no option (`make test`), or the command only reads (`ls -la`): an option
    /// before what the program runs can change what runs (`make -f`, `git -c alias.x=!sh`), and the program's name
    /// alone was never offered for those. A program that reads with some words and writes with others (`find`,
    /// `sort`, `sed`) is covered alone only where it reads (`find -exec`, wherever it comes, is not).
    fn no_option_after(&self, command: &str) -> bool {
        lone_program(&self.prefix).is_none_or(|(n, program)| {
            crate::reading::only_reads(command)
                || (!crate::reading::reads_with_care(program)
                    && !command.split_whitespace().nth(n).is_some_and(|w| {
                        w.starts_with('-') || w.starts_with('+') || w.contains(['*', '?', '['])
                    }))
        })
    }

    fn covers_words_of(&self, part: &crate::reading::Part) -> bool {
        part.starts_with(&self.prefix)
            && lone_program(&self.prefix).is_none_or(|(n, program)| {
                part.reads() || (!crate::reading::reads_with_care(program) && !part.option_at(n))
            })
    }

    /// Does this grant's prefix cover one command of a line of several (`reading::parts`), of a request to use
    /// `tool`? Never when its words let any code through (`runs_whatever`).
    pub fn covers_part(&self, tool: &str, part: &crate::reading::Part) -> bool {
        self.tool == tool
            && is_simple(&self.prefix)
            && !runs_whatever(&self.prefix)
            && self.covers_words_of(part)
    }

    /// In words, for the task's header and the project's list.
    pub fn words(&self) -> String {
        if self.prefix.is_empty() {
            self.tool.clone()
        } else {
            format!("commands that start with \"{}\"", self.prefix)
        }
    }
}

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
fn each_part_covered(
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
fn lone_program(prefix: &str) -> Option<(usize, &str)> {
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

/// How Claude Code names Workroom's own message tools (`mcp::WORKROOM`).
pub const WORKROOM_TOOLS: &str = "mcp__workroom__";
/// Why they are allowed.
pub const WORKROOM_TOOLS_ALLOWED: &str =
    "Workroom's own message tools: their limits are Workroom's, and messages.reach turns them off";

/// Who answers when the agent asks to use `tool`, running `command` when the tool runs one. `grants` are the "always
/// allow" answers a person gave in this task and in its project; `rules` are the person's standing rules. A question
/// to the person, and a plan to approve, are always theirs to answer, and a rule that refuses a kind of request wins
/// over any grant.
pub fn decide(tool: &str, command: Option<&str>, grants: &[Grant], rules: &Rules) -> Decision {
    if tool == QUESTION_TOOL || tool == PLAN_TOOL {
        return Decision::Ask;
    }
    if tool == MODE_TOOL {
        return match rules.get(Kind::OtherTools) {
            Answer::Deny => Decision::Deny("The person's rules do not let an agent use this tool."),
            _ => Decision::Ask,
        };
    }
    // Workroom's own message tools are not asked about one call at a time: what a message may do is held by
    // Workroom where it answers them (who the agent may reach, how many, how far a chain of them goes), and is
    // turned off as a whole with `messages.reach = off`, which gives the tools to no agent.
    if tool.starts_with(WORKROOM_TOOLS) {
        return Decision::Allow(WORKROOM_TOOLS_ALLOWED);
    }
    let kind = Kind::of(tool);
    let granted = |project: bool| {
        grants
            .iter()
            .any(|g| g.project == project && g.covers(tool, command))
    };
    match rules.get(kind) {
        Answer::Deny => Decision::Deny(match kind {
            Kind::Edits => "The person's rules do not let an agent change files.",
            Kind::Commands => "The person's rules do not let an agent run commands.",
            Kind::OtherTools => "The person's rules do not let an agent use this tool.",
        }),
        _ if granted(false) => Decision::Allow("allowed for the rest of this task by a person"),
        _ if granted(true) => Decision::Allow("allowed for this project by a person"),
        Answer::Allow => Decision::Allow("allowed by the person's rules"),
        // A line of several commands: each one granted by its words, or only reading where the rules let that go.
        Answer::Ask
            if kind == Kind::Commands
                && command.is_some_and(|c| {
                    let by_grant = |part: &crate::reading::Part| {
                        grants.iter().any(|g| g.covers_part(tool, part))
                    };
                    each_part_covered(c, &by_grant, rules.read_commands)
                }) =>
        {
            Decision::Allow(EACH_PART)
        }
        Answer::Ask
            if kind == Kind::Commands
                && rules.read_commands
                && command.is_some_and(crate::reading::only_reads) =>
        {
            Decision::Allow(READS)
        }
        Answer::Ask => Decision::Ask,
    }
}

/// What a turn that may only read the work refuses, before the person's rules and grants are asked: every tool that
/// changes files, and every command but one that only reads (`reading::only_reads`). Such a command, and every
/// other tool, is then decided by the rules as in any turn. A refusal here is not undone by a rule or a grant.
/// This is the polite half of a read-only turn: the half that holds is the sandbox, which shows the work read-only
/// and brings nothing back.
pub fn read_only_refuses(tool: &str, command: Option<&str>) -> Option<&'static str> {
    match Kind::of(tool) {
        Kind::Edits => Some(
            "This step only reads the work: no file is changed in it. Say what should change in your reply instead.",
        ),
        Kind::Commands if !command.is_some_and(crate::reading::only_reads) => Some(
            "This step only reads the work: a command runs in it only when it does nothing but read files (listing, reading, searching).",
        ),
        _ => None,
    }
}

/// Why a line of several commands went ahead.
pub const EACH_PART: &str =
    "each command in the line is one a person allowed by its words, or one that only reads";

/// Why a command that only reads went ahead.
pub const READS: &str = "it only reads files, and the person's rules let such commands go ahead";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_two_rules_the_stricter_holds() {
        let open = Rules {
            edits: Answer::Allow,
            commands: Answer::Ask,
            other_tools: Answer::Deny,
            read_commands: true,
        };
        let shut = Rules {
            edits: Answer::Ask,
            commands: Answer::Allow,
            other_tools: Answer::Allow,
            read_commands: false,
        };
        let both = open.stricter(&shut);
        assert_eq!(both, shut.stricter(&open));
        assert_eq!(
            (both.edits, both.commands, both.other_tools),
            (Answer::Ask, Answer::Ask, Answer::Deny)
        );
        assert!(!both.read_commands);
        assert_eq!(open.stricter(&open), open);
    }

    fn with(pairs: &[(&str, &str)]) -> Result<Rules, String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Rules::from_lookup(&move |name| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        })
    }

    #[test]
    fn no_rules_are_the_old_ways() {
        assert_eq!(with(&[]).unwrap(), Rules::default());
        assert_eq!(
            with(&[("WORKROOM_RULES_EDITS", "")]).unwrap(),
            Rules::default()
        );
    }

    #[test]
    fn a_rule_that_is_not_a_word_it_knows_is_refused() {
        assert!(with(&[("WORKROOM_RULES_COMMANDS", "yes")])
            .unwrap_err()
            .contains("rules.commands is allow, ask or deny"));
        assert!(with(&[(READ_COMMANDS_VAR, "deny")])
            .unwrap_err()
            .contains("allow or ask"));
    }

    #[test]
    fn the_persons_rules_answer_for_them() {
        let r = with(&[
            ("WORKROOM_RULES_EDITS", "allow"),
            ("WORKROOM_RULES_COMMANDS", "deny"),
        ])
        .unwrap();
        assert!(matches!(decide("Write", None, &[], &r), Decision::Allow(_)));
        assert!(matches!(decide("Edit", None, &[], &r), Decision::Allow(_)));
        assert!(matches!(decide("Bash", None, &[], &r), Decision::Deny(_)));
        // A refusal in the rules is not undone by an "always allow" given in a task.
        assert!(matches!(
            decide("Bash", Some("ls"), &[Grant::task("Bash")], &r),
            Decision::Deny(_)
        ));
        assert_eq!(decide("WebFetch", None, &[], &r), Decision::Ask);
        // A question is the person's, whatever the rules.
        let all = with(&[("WORKROOM_RULES_OTHER_TOOLS", "allow")]).unwrap();
        assert_eq!(decide(QUESTION_TOOL, None, &[], &all), Decision::Ask);
        // A plan is approved by the person, whatever the rules and grants say.
        let refuse_all = Rules {
            edits: Answer::Deny,
            commands: Answer::Deny,
            other_tools: Answer::Deny,
            ..Rules::default()
        };
        for rules in [&all, &refuse_all] {
            assert_eq!(
                decide(PLAN_TOOL, None, &[Grant::task(PLAN_TOOL)], rules),
                Decision::Ask
            );
        }
        // An ACP agent's change of mode too: a rule or a grant that allows other tools does not allow it, and a
        // rule that refuses them still refuses it.
        let other_allowed = Rules {
            other_tools: Answer::Allow,
            ..Rules::default()
        };
        for grants in [
            &[][..],
            &[Grant::task(MODE_TOOL)][..],
            &[Grant {
                project: true,
                ..Grant::task(MODE_TOOL)
            }][..],
        ] {
            assert_eq!(
                decide(MODE_TOOL, None, grants, &other_allowed),
                Decision::Ask
            );
        }
        assert!(matches!(
            decide(MODE_TOOL, None, &[], &refuse_all),
            Decision::Deny(_)
        ));
        assert_eq!(acp_tool(Some("switch_mode")), MODE_TOOL);
    }

    #[test]
    fn an_author_asks_until_a_person_made_a_rule_and_a_question_always_asks() {
        assert_eq!(decide("Write", None, &[], &Rules::default()), Decision::Ask);
        assert!(matches!(
            decide("Write", None, &[Grant::task("Write")], &Rules::default()),
            Decision::Allow(_)
        ));
        assert_eq!(
            decide(
                QUESTION_TOOL,
                None,
                &[Grant::task(QUESTION_TOOL)],
                &Rules::default()
            ),
            Decision::Ask
        );
    }

    #[test]
    fn a_call_of_an_mcp_tool_is_another_tool_asked_about_and_allowed_by_its_own_name() {
        // Claude Code names an MCP tool `mcp__SERVER__TOOL`: it is one of the other tools, whatever it is called.
        for tool in ["mcp__docs__search", "mcp__docs__Write", "mcp__x__Bash"] {
            assert_eq!(Kind::of(tool), Kind::OtherTools, "{tool}");
            assert_eq!(decide(tool, None, &[], &Rules::default()), Decision::Ask);
        }
        // An "always allow" holds for that tool of that server, and for no other.
        let granted = [Grant::task("mcp__docs__search")];
        assert!(matches!(
            decide("mcp__docs__search", None, &granted, &Rules::default()),
            Decision::Allow(_)
        ));
        for other in ["mcp__docs__fetch", "mcp__other__search", "WebFetch"] {
            assert_eq!(
                decide(other, None, &granted, &Rules::default()),
                Decision::Ask,
                "{other}"
            );
        }
        // The rule on other tools answers for it; a rule on edits or commands says nothing about it.
        let refused = with(&[("WORKROOM_RULES_OTHER_TOOLS", "deny")]).unwrap();
        assert!(matches!(
            decide("mcp__docs__search", None, &granted, &refused),
            Decision::Deny(_)
        ));
        let open = with(&[
            ("WORKROOM_RULES_EDITS", "allow"),
            ("WORKROOM_RULES_COMMANDS", "allow"),
        ])
        .unwrap();
        assert_eq!(decide("mcp__docs__Write", None, &[], &open), Decision::Ask);
    }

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
    fn a_turn_that_only_reads_refuses_edits_and_every_command_that_may_write() {
        for tool in [
            "Write",
            "Edit",
            "MultiEdit",
            "NotebookEdit",
            "acp:edit",
            "acp:delete",
            "acp:move",
        ] {
            assert!(read_only_refuses(tool, None).is_some(), "{tool}");
        }
        for (tool, command) in [
            ("Bash", Some("echo x > a.txt")),
            ("Bash", Some("cat a.txt; rm a.txt")),
            ("Bash", Some("make test")),
            ("Bash", None),
            ("acp:execute", Some("sed -i s/a/b/ a.txt")),
            ("acp:execute", None),
            ("KillShell", None),
        ] {
            assert!(
                read_only_refuses(tool, command).is_some(),
                "{tool} {command:?}"
            );
        }
        // What only reads is left to the person's rules, as in any turn; so is a tool that is neither.
        for (tool, command) in [
            ("Bash", Some("cat a.txt | head -5")),
            ("acp:execute", Some("ls -la")),
            ("Read", None),
            ("Grep", None),
            ("acp:read", None),
            ("WebFetch", None),
            (QUESTION_TOOL, None),
        ] {
            assert_eq!(read_only_refuses(tool, command), None, "{tool} {command:?}");
        }
    }

    #[test]
    fn a_command_that_only_reads_goes_ahead_unless_the_rules_say_otherwise() {
        let d = Rules::default();
        let run = |c: &str, r: &Rules| decide("Bash", Some(c), &[], r);
        assert_eq!(run("cat a.txt | head -5", &d), Decision::Allow(READS));
        assert_eq!(
            decide("acp:execute", Some("ls -la"), &[], &d),
            Decision::Allow(READS)
        );
        assert_eq!(run("cat a.txt; rm a.txt", &d), Decision::Ask);
        assert_eq!(decide("Bash", None, &[], &d), Decision::Ask);
        let ask = with(&[(READ_COMMANDS_VAR, "ask")]).unwrap();
        assert!(!ask.read_commands);
        assert_eq!(run("ls", &ask), Decision::Ask);
        let deny = with(&[("WORKROOM_RULES_COMMANDS", "deny")]).unwrap();
        assert!(
            matches!(run("ls", &deny), Decision::Deny(_)),
            "a refusal of commands refuses reading ones too"
        );
        assert!(with(&[(READ_COMMANDS_VAR, "deny")])
            .unwrap_err()
            .contains("allow or ask"));
    }

    #[test]
    fn a_project_grant_holds_in_every_task_and_says_so() {
        let g = Grant {
            tool: "Write".into(),
            prefix: String::new(),
            project: true,
        };
        assert_eq!(
            decide("Write", None, std::slice::from_ref(&g), &Rules::default()),
            Decision::Allow("allowed for this project by a person")
        );
        assert_eq!(
            decide("Write", None, &[g, Grant::task("Write")], &Rules::default()),
            Decision::Allow("allowed for the rest of this task by a person")
        );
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
        let line =
            |words: &[&str]| command_of("acp:execute", &serde_json::json!({ "command": words }));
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

    #[test]
    fn workroom_s_own_message_tools_are_not_asked_about_but_a_look_alike_is() {
        let refuse_all = Rules {
            other_tools: Answer::Deny,
            ..Rules::default()
        };
        for tool in ["mcp__workroom__send_message", "mcp__workroom__list_peers"] {
            assert_eq!(
                decide(tool, None, &[], &Rules::default()),
                Decision::Allow(WORKROOM_TOOLS_ALLOWED)
            );
            assert_eq!(
                decide(tool, None, &[], &refuse_all),
                Decision::Allow(WORKROOM_TOOLS_ALLOWED)
            );
        }
        for tool in [
            "mcp__workroom_x__send",
            "mcp__workroomx__send",
            "workroom__send",
        ] {
            assert_ne!(
                decide(tool, None, &[], &Rules::default()),
                Decision::Allow(WORKROOM_TOOLS_ALLOWED),
                "{tool}"
            );
        }
    }
}
