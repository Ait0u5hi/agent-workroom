//! Asking a program on this machine something (its version, whether it is signed in): it is run with no input, what
//! it prints is read up to a bound, and it is stopped when it takes too long (`worktree::wait`).

use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use worktree::wait::{wait_bounded, Drain, Waited};

/// The most of each of a program's two outputs that is kept. The rest is read and dropped, so a program that prints
/// more is not left waiting for a reader.
pub const MAX_ANSWER: u64 = 64 << 10;

/// What a program printed and how it ended.
pub struct Printed {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Run `program` with `args` and no input, `env` set on top of this program's own, in `dir` when one is given, and
/// read what it prints, waiting at most `wait`.
pub fn ask(
    program: &Path,
    args: &[&str],
    wait: Duration,
    env: &[(&str, String)],
    dir: Option<&Path>,
) -> Result<Printed, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Read while it runs: a program that prints more than a pipe holds would otherwise wait for a reader.
    let stdout = Drain::start(child.stdout.take(), MAX_ANSWER);
    let stderr = Drain::start(child.stderr.take(), MAX_ANSWER);
    let started = Instant::now();
    let status = match wait_bounded(&mut child, wait, None, |_| {}).map_err(|e| e.to_string())? {
        Waited::Ended(status) => status,
        Waited::TimedOut | Waited::Stopped => {
            return Err(format!(
                "it did not answer within {} seconds",
                wait.as_secs()
            ))
        }
    };
    // A program it started may hold an output open after it ended: their ends are waited for while the time lasts,
    // and at least a second; what was read is kept either way.
    let until = (started + wait).max(Instant::now() + Duration::from_secs(1));
    let left = || until.saturating_duration_since(Instant::now());
    let stdout = stdout.text(left());
    let stderr = stderr.text(left());
    Ok(Printed {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_text(bytes: Vec<u8>) -> String {
        Drain::start(Some(std::io::Cursor::new(bytes)), MAX_ANSWER).text(Duration::from_secs(5))
    }

    #[test]
    fn printed_text_is_kept_when_it_is_cut_mid_character_or_is_not_utf8() {
        let mut cut = "a".repeat(MAX_ANSWER as usize - 1).into_bytes();
        cut.extend("é and more".as_bytes());
        let text = read_text(cut);
        assert_eq!(text.len(), MAX_ANSWER as usize - 1 + '\u{FFFD}'.len_utf8());
        assert!(text.starts_with("aaa") && text.ends_with('\u{FFFD}'));
        let text = read_text(b"version 1.2 \xff ok\n".to_vec());
        assert_eq!(text, "version 1.2 \u{FFFD} ok\n");
    }

    #[test]
    fn what_is_printed_is_kept_up_to_the_bound_and_the_program_is_not_held_up() {
        // Four times the bound on each output: more than a pipe holds, so a reader that stopped would leave it
        // waiting until the time ran out.
        let much = MAX_ANSWER * 4;
        let p = ask(
            Path::new("/bin/sh"),
            &[
                "-c",
                &format!("head -c {much} /dev/zero | tr '\\0' a; head -c {much} /dev/zero | tr '\\0' b >&2"),
            ],
            Duration::from_secs(20),
            &[],
            None,
        )
        .unwrap();
        assert!(p.status.success());
        assert_eq!(p.stdout.len() as u64, MAX_ANSWER);
        assert_eq!(p.stderr.len() as u64, MAX_ANSWER);
        assert!(p.stdout.bytes().all(|b| b == b'a') && p.stderr.bytes().all(|b| b == b'b'));
    }

    #[test]
    fn it_runs_where_and_with_what_it_is_told() {
        let p = ask(
            Path::new("/bin/sh"),
            &["-c", "pwd; echo \"$ASKED\""],
            Duration::from_secs(5),
            &[("ASKED", "yes".into())],
            Some(Path::new("/")),
        )
        .unwrap();
        assert_eq!(p.stdout, "/\nyes\n");
    }

    #[test]
    fn a_program_that_leaves_something_running_on_its_output_is_answered_when_it_ends() {
        // What it started holds both outputs open for half a minute; the answer comes once the time asked for is up
        // at the latest, with what was printed.
        let started = Instant::now();
        let p = ask(
            Path::new("/bin/sh"),
            &["-c", "echo version 1; sleep 30 &"],
            Duration::from_secs(2),
            &[],
            None,
        )
        .unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert!(p.status.success());
        assert_eq!(p.stdout, "version 1\n");
    }
}
