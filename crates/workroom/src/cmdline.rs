//! What the subcommands of `workroom` share in reading their words: the walk through them, the value after an option
//! (`--home DIR` and the rest), and the two endings of a call that went wrong. The words, the messages and the exit
//! codes stay each subcommand's own; this is how they are read and said, written once.

use std::fmt::Display;
use std::process::ExitCode;

/// The exit code of a call made wrongly: a word that is not known, or an option without its value.
pub const CALLED_WRONGLY: u8 = 2;

/// The words after a subcommand, one at a time.
pub struct Words<'a>(std::slice::Iter<'a, String>);

impl<'a> Words<'a> {
    pub fn new(args: &'a [String]) -> Self {
        Self(args.iter())
    }

    /// The word after the option `name`, its value; without one, "NAME needs a value".
    pub fn value(&mut self, name: &str) -> Result<String, String> {
        self.0
            .next()
            .cloned()
            .ok_or(format!("{name} needs a value"))
    }

    /// The word after an option, when there is one: for an option whose missing value is said in other words.
    pub fn value_or(&mut self, missing: &str) -> Result<String, String> {
        self.0.next().cloned().ok_or(missing.to_string())
    }
}

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        self.0.next().map(String::as_str)
    }
}

/// Prints how the command is used, and gives the exit code of a call made wrongly.
pub fn usage(line: &str) -> ExitCode {
    eprintln!("{line}");
    ExitCode::from(CALLED_WRONGLY)
}

/// Prints why `workroom WHAT` failed, as `workroom WHAT: WHY`, and gives the exit code of a failure.
pub fn failed(what: &str, why: impl Display) -> ExitCode {
    eprintln!("workroom {what}: {why}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn an_option_takes_the_next_word_as_its_value_whatever_it_is_spelled() {
        let args = words(&["--home", "--port", "x"]);
        let mut w = Words::new(&args);
        assert_eq!(w.next(), Some("--home"));
        assert_eq!(w.value("--home"), Ok("--port".into()));
        assert_eq!(w.next(), Some("x"));
        assert_eq!(w.next(), None);
    }

    #[test]
    fn an_option_at_the_end_says_that_it_needs_a_value() {
        let args = words(&["--home"]);
        let mut w = Words::new(&args);
        w.next();
        assert_eq!(w.value("--home"), Err("--home needs a value".into()));
        let mut w = Words::new(&args);
        w.next();
        assert_eq!(
            w.value_or("--home needs a folder"),
            Err("--home needs a folder".into())
        );
    }
}
