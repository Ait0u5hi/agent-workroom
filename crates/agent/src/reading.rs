//! Commands that only read: a shell line made of programs that list, read or search files, joined by pipes, `;`, `&&`
//! or `||`, with nothing in it that writes a file, starts another program, or that this check cannot see through.
//!
//! The person's rules can let such a line through without asking (`rules.read_commands`), as the agent program's own
//! reading tools go through. The check is by the line's shape and errs towards asking: a line it is not sure of is not
//! reading. It is not a boundary. The sandbox is: a command that only reads still runs inside it, on the work copy,
//! with the same network list.

/// Programs that read whatever words they are given: none of their options writes a file or starts another program.
/// Their words may hold patterns the shell expands (`*.rs`, `{a,b}`).
const PLAIN: [&str; 28] = [
    "cat", "head", "tail", "wc", "ls", "grep", "egrep", "fgrep", "nl", "stat", "du", "tac", "cut",
    "tr", "comm", "diff", "cmp", "echo", "pwd", "basename", "dirname", "realpath", "readlink",
    "which", "true", "false", "date", "cd",
];

/// Programs that read, but have an option that writes or starts a program (checked here word by word), or take a
/// second file to write to. Their words may hold no pattern the shell expands, since a file named like that option
/// would then become one.
const CAREFUL: [&str; 6] = ["find", "rg", "sort", "uniq", "sed", "jq"];

/// The long options of `sort` that only change how it reads and orders, each whole: none writes a file or starts a
/// program.
const SORT_LONG: [&str; 24] = [
    "ignore-leading-blanks",
    "dictionary-order",
    "ignore-case",
    "general-numeric-sort",
    "ignore-nonprinting",
    "month-sort",
    "human-numeric-sort",
    "numeric-sort",
    "random-sort",
    "reverse",
    "sort",
    "version-sort",
    "check",
    "merge",
    "key",
    "stable",
    "buffer-size",
    "field-separator",
    "parallel",
    "unique",
    "zero-terminated",
    "debug",
    "help",
    "version",
];

/// The actions of `find` that delete, write or start a program. A word that starts with one is refused.
const FIND_ACTIONS: [&str; 5] = ["-exec", "-ok", "-delete", "-fprint", "-fls"];

/// One word of a command, as the shell would give it to the program, and whether the shell could make more of it
/// (a `*`, `?`, `[` or `{` outside quotes).
#[derive(Debug)]
struct Word {
    text: String,
    expands: bool,
}

/// Is `program` one that only reads with some words and writes or starts a program with others (`find -exec`,
/// `sort -o`, `sed -i`)?
pub fn reads_with_care(program: &str) -> bool {
    CAREFUL.contains(&program)
}

/// Does `line` only read? Each command in it is one of the programs above, with words that keep it reading, and the
/// line has no command substitution, variable, group, background job, here-document or redirection other than to
/// `/dev/null` (or reading a file in with `<`).
pub fn only_reads(line: &str) -> bool {
    match split(line) {
        Some(commands) => !commands.is_empty() && commands.iter().all(|c| reads(c)),
        None => false,
    }
}

/// One command of a shell line, as the shell would run it: its words with the quotes taken off. `parts` gives them
/// for a line this check reads through, so an "always allow" for some words can be asked of each command of a line
/// joined by pipes, `;`, `&&` or `||` (`rules::decide`).
#[derive(Debug)]
pub struct Part {
    words: Vec<Word>,
}

impl Part {
    /// Does this command start with the words of `prefix`, whole words, none of them a pattern the shell expands?
    pub fn starts_with(&self, prefix: &str) -> bool {
        let want: Vec<&str> = prefix.split_whitespace().collect();
        !want.is_empty()
            && self.words.len() >= want.len()
            && self
                .words
                .iter()
                .zip(&want)
                .all(|(w, p)| !w.expands && w.text == *p)
    }

    /// May word `n` (the program is word 0) be an option: does it start with `-` or `+`, or is it a pattern the shell
    /// expands, which a file's name can make into one?
    pub fn option_at(&self, n: usize) -> bool {
        self.words
            .get(n)
            .is_some_and(|w| w.expands || w.text.starts_with('-') || w.text.starts_with('+'))
    }

    /// Does this command only read (`only_reads`, for one command)?
    pub fn reads(&self) -> bool {
        reads(&self.words)
    }

    /// Its words, the first of them the program, each as the shell would give it; None when one of the first two
    /// is a pattern the shell expands, so no prefix could be offered for it.
    pub fn plain_words(&self) -> Option<Vec<&str>> {
        if self.words.iter().take(2).any(|w| w.expands) {
            return None;
        }
        Some(self.words.iter().map(|w| w.text.as_str()).collect())
    }
}

/// The commands of `line`, or None when it has anything this check does not read through: a variable, a command
/// inside the line, a group, a background job, an escape, a comment, or output to a file other than `/dev/null`.
pub fn parts(line: &str) -> Option<Vec<Part>> {
    split(line).map(|commands| commands.into_iter().map(|words| Part { words }).collect())
}

fn reads(words: &[Word]) -> bool {
    let Some((program, args)) = words.split_first() else {
        return false;
    };
    if program.expands {
        return false;
    }
    let name = program.text.as_str();
    if PLAIN.contains(&name) {
        return true;
    }
    if !CAREFUL.contains(&name) || args.iter().any(|w| w.expands) {
        return false;
    }
    let mut args = args.iter().map(|w| w.text.as_str());
    match name {
        "find" => !args.any(|w| FIND_ACTIONS.iter().any(|a| w.starts_with(a))),
        "rg" => !args.any(|w| w.starts_with("--pre") || w.starts_with("--hostname-bin")),
        // `-o FILE` (also inside `-no`) and `--output` write; `--compress-program` starts one. GNU sort takes any
        // long option shortened while it stays unique (`--co=sh` is `--compress-program=sh`), so long options are
        // taken only whole and from a list of those that read, and `-T` (where it writes) is refused too.
        "sort" => args
            .take_while(|w| *w != "--")
            .all(|w| match w.strip_prefix("--") {
                Some(long) => {
                    SORT_LONG.contains(&long.split_once('=').map_or(long, |(name, _)| name))
                }
                None => {
                    !(w.len() > 1 && w.starts_with('-') && (w.contains('o') || w.contains('T')))
                }
            }),
        // A second file name is where `uniq` writes.
        "uniq" => args.filter(|w| !w.starts_with('-')).count() <= 1,
        "sed" => sed_prints(&args.collect::<Vec<_>>()),
        "jq" => true,
        _ => false,
    }
}

/// Is a `sed` call one that prints lines by number and nothing else (`sed -n '1,80p' FILE`)? Any other option (`-i`,
/// `-f`) or command (`w`, `e`, `s`) is refused.
fn sed_prints(args: &[&str]) -> bool {
    let mut scripts = Vec::new();
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let w = args[i];
        if w == "-e" || w == "--expression" {
            let Some(s) = args.get(i + 1) else {
                return false;
            };
            scripts.push(*s);
            i += 2;
            continue;
        }
        if let Some(s) = w.strip_prefix("--expression=") {
            scripts.push(s);
        } else if [
            "--quiet",
            "--silent",
            "--regexp-extended",
            "--separate",
            "--unbuffered",
        ]
        .contains(&w)
        {
        } else if w.len() > 1 && w.starts_with('-') && !w.starts_with("--") {
            if !w[1..].chars().all(|c| "nErsu".contains(c)) {
                return false;
            }
        } else if w.starts_with("--") {
            return false;
        } else {
            files.push(w);
        }
        i += 1;
    }
    if scripts.is_empty() {
        if files.is_empty() {
            return false;
        }
        scripts.push(files.remove(0));
    }
    scripts
        .iter()
        .all(|s| s.split([';', '\n']).all(|part| prints(part.trim())))
}

/// One `sed` command that only prints: an optional address of line numbers (`3`, `1,80`, `10,$`, `5,+3`) and `p`,
/// `=` or `q`.
fn prints(part: &str) -> bool {
    if part.is_empty() {
        return true;
    }
    let Some(command) = part.chars().last() else {
        return false;
    };
    if !"p=q".contains(command) {
        return false;
    }
    let address = &part[..part.len() - 1];
    if address.is_empty() {
        return true;
    }
    let line = |a: &str| a == "$" || (!a.is_empty() && a.chars().all(|c| c.is_ascii_digit()));
    match address.split_once(',') {
        None => line(address),
        Some((a, b)) => {
            line(a) && (line(b) || b.strip_prefix('+').is_some_and(|n| line(n) && n != "$"))
        }
    }
}

/// The commands of a shell line, each as its words, or None when the line has anything this check does not read
/// through. Quotes are taken off as the shell would; a redirection to `/dev/null` or from a file is dropped.
fn split(line: &str) -> Option<Vec<Vec<Word>>> {
    let chars: Vec<char> = line.chars().collect();
    let mut commands: Vec<Vec<Word>> = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let mut text = String::new();
    let (mut in_word, mut expands, mut quoted) = (false, false, false);
    // After `|`, `&&` or `||` another command must follow.
    let mut needs_more = false;
    let mut i = 0;
    macro_rules! end_word {
        () => {
            if in_word {
                words.push(Word {
                    text: std::mem::take(&mut text),
                    expands,
                });
            }
            in_word = false;
            expands = false;
            quoted = false;
        };
    }
    macro_rules! end_command {
        ($joins:expr) => {
            end_word!();
            if words.is_empty() {
                // An empty command is a blank line or a `;` at the end; one before `|`, `&&` or `||` is not.
                if $joins || needs_more {
                    return None;
                }
            } else {
                commands.push(std::mem::take(&mut words));
            }
            needs_more = $joins;
        };
    }
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            ' ' | '\t' => {
                end_word!();
            }
            '\n' | ';' => {
                end_command!(false);
            }
            '|' => {
                if next == Some('|') {
                    i += 1;
                } else if next == Some('&') {
                    return None;
                }
                end_command!(true);
            }
            '&' => match next {
                Some('&') => {
                    i += 1;
                    end_command!(true);
                }
                Some('>') => {
                    end_word!();
                    i = redirect_target(&chars, i + 2, true)?;
                    continue;
                }
                // A job in the background, or a file descriptor this check does not follow.
                _ => return None,
            },
            '\'' => {
                let end = chars[i + 1..].iter().position(|&q| q == '\'')? + i + 1;
                text.extend(&chars[i + 1..end]);
                in_word = true;
                quoted = true;
                i = end;
            }
            '"' => {
                let mut j = i + 1;
                loop {
                    match chars.get(j)? {
                        '"' => break,
                        '$' | '`' => return None,
                        '\\' => match chars.get(j + 1)? {
                            '"' | '\\' => {
                                text.push(chars[j + 1]);
                                j += 1;
                            }
                            '$' | '`' | '\n' => return None,
                            _ => text.push('\\'),
                        },
                        other => text.push(*other),
                    }
                    j += 1;
                }
                in_word = true;
                quoted = true;
                i = j;
            }
            '<' | '>' => {
                // `2>` names a file descriptor: the digits are not a word of the command.
                if in_word
                    && !quoted
                    && !text.is_empty()
                    && text.chars().all(|d| d.is_ascii_digit())
                {
                    text.clear();
                    in_word = false;
                    expands = false;
                } else {
                    end_word!();
                }
                if c == '<' {
                    if matches!(next, Some('<' | '>' | '(' | '&')) {
                        return None;
                    }
                    i = redirect_target(&chars, i + 1, false)?;
                } else {
                    let mut j = i + 1;
                    if next == Some('>') {
                        j += 1;
                    } else if next == Some('|') || next == Some('(') {
                        return None;
                    } else if next == Some('&') {
                        // `2>&1`: one output joined to another.
                        let digits = chars[j + 1..]
                            .iter()
                            .take_while(|d| d.is_ascii_digit())
                            .count();
                        // Digits joined to more (`>&1x`, `>&1-`) are a file's name, or move the output: not read
                        // through. They must end the word.
                        let after = chars.get(j + 1 + digits).copied();
                        if digits == 0
                            || after.is_some_and(|c| {
                                !matches!(c, ' ' | '\t' | '\n' | ';' | '|' | '&' | '<' | '>')
                            })
                        {
                            return None;
                        }
                        i = j + 1 + digits;
                        continue;
                    }
                    i = redirect_target(&chars, j, true)?;
                }
                continue;
            }
            // A variable, a command inside the line, a group, an escape or a comment: not read through here.
            '$' | '`' | '(' | ')' | '\\' | '#' => return None,
            '*' | '?' | '[' | '{' => {
                text.push(c);
                in_word = true;
                expands = true;
            }
            _ => {
                text.push(c);
                in_word = true;
            }
        }
        i += 1;
    }
    if in_word {
        words.push(Word { text, expands });
    }
    if words.is_empty() {
        if needs_more {
            return None;
        }
    } else {
        commands.push(words);
    }
    Some(commands)
}

/// The file a redirection names, from `at`. Output (`out`) may go only to `/dev/null`; input may come from a plainly
/// named file. Returns where the line goes on.
fn redirect_target(chars: &[char], at: usize, out: bool) -> Option<usize> {
    let mut i = at;
    while matches!(chars.get(i), Some(' ' | '\t')) {
        i += 1;
    }
    let start = i;
    while chars.get(i).is_some_and(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '/' | '.' | '_' | '-' | '+' | ',' | ':' | '@' | '%')
    }) {
        i += 1;
    }
    let target: String = chars[start..i].iter().collect();
    let ends = chars
        .get(i)
        .is_none_or(|c| matches!(c, ' ' | '\t' | '\n' | ';' | '|' | '&'));
    if target.is_empty() || !ends || (out && target != "/dev/null") {
        return None;
    }
    Some(i)
}

#[cfg(test)]
mod tests {
    use super::only_reads;

    #[test]
    fn lines_that_only_read() {
        for line in [
            "ls",
            "ls -la crates",
            "cat AGENTS.md | head -80",
            "cat AGENTS.md | head -80; ls crates crates/*/src | head -40",
            "ls && grep -rniE \"provider\" --include=*.{ts,tsx,js,jsx,py,go,rs} -l . 2>/dev/null | grep -v node_modules | head -50",
            "cd crates/workroom; grep -niE \"provider|model|agent_kind|kind\" web/app.js | head -80; grep -niE \"model|provider|kind|<select\" web/index.html | head -40",
            "grep -rn 'fn main' src",
            "wc -l src/*.rs",
            "find . -name '*.rs' -not -path './target/*'",
            "rg -n provider crates",
            "sed -n '1,80p' src/lib.rs",
            "sed -n '10,$p' x",
            "sed -n -e 1,5p -e 20p notes.txt",
            "sort -u names.txt | uniq -c",
            "jq '.dependencies' package.json",
            "head -5 README.md 2>&1",
            "head -5 README.md 2>&1|tail -1",
            "ls >&2;ls",
            "tail -n 20 log.txt > /dev/null",
            "wc -l < src/main.rs",
            "echo done",
            "pwd",
            "ls\n",
            "ls;",
        ] {
            assert!(only_reads(line), "{line:?} should read");
        }
    }

    #[test]
    fn lines_that_do_more_ask() {
        for line in [
            "",
            "   ",
            "rm -rf target",
            "ls; rm -rf target",
            "cat a | sh",
            "cat a > b",
            "cat a >> b",
            "echo x >b",
            "ls 2> errors.txt",
            "cat a &> out",
            "ls &",
            "ls & rm x",
            "cat $(echo a)",
            "cat `id`",
            "cat $HOME/x",
            "cat \"$HOME\"",
            "cat \"`id`\"",
            "(ls)",
            "{ ls; }",
            "cat <<EOF",
            "diff <(ls a) <(ls b)",
            "ls \\; rm x",
            "ls # comment",
            "A=1 ls",
            "./cat x",
            "/bin/cat x",
            "find . -exec rm {} \\;",
            "find . -delete",
            "find . -name x -execdir sh",
            "find . -fprint out",
            "find *",
            "rg --pre=sh x",
            "rg --pre sh x",
            "rg x *",
            "sort -o out in",
            "sort -no out in",
            "sort --output=out in",
            "sort --compress-program=sh in",
            // GNU sort takes a long option shortened while it stays unique (`--co` starts `sh`), and `-T` writes.
            "sort --co=sh -S 1K in",
            "sort --com sh in",
            "echo a | sort --compres=sh -",
            "sort --ou=out in",
            "sort -T /tmp in",
            "sort --temporary-directory=/tmp in",
            "uniq in out",
            "uniq *",
            "sed -i 's/a/b/' x",
            "sed 's/a/b/w out' x",
            "sed -n '1e id' x",
            "sed -n 1p *",
            "sed -f script x",
            "sed 1d x",
            "xargs rm",
            "git status",
            "cargo test",
            "python3 -c 'print(1)'",
            "ls |",
            "| ls",
            "ls && ",
            "ls ||| x",
            "ls |& x",
            "cat 'unclosed",
            "cat \"unclosed",
            "ls >&",
            "cat a >| b",
            // bash writes a file named `1x` here: digits joined to more are a file's name, not an output.
            "ls >&1x",
            "ls 2>&1out",
            "ls >&1-",
            "ls >&1'x'",
        ] {
            assert!(!only_reads(line), "{line:?} was taken as reading");
        }
    }

    #[test]
    fn quotes_keep_special_characters_as_words() {
        assert!(only_reads("grep -E 'a|b;c>d' src"));
        assert!(only_reads("grep \"a|b && c\" src"));
        assert!(only_reads("grep -n \"x\\\"y\" f"));
        assert!(!only_reads("grep \"a\\$b\" f"));
    }
}
