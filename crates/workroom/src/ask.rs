//! Asking a program on this machine something (its version, whether it is signed in): it is run with no input, what
//! it prints is read up to a bound, and it is stopped when it takes too long.

use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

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
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut p) = pipe {
                let _ = (&mut p).take(MAX_ANSWER).read_to_string(&mut text);
                let _ = std::io::copy(&mut p, &mut std::io::sink());
            }
            text
        })
    };
    let stdout = read(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = read(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if started.elapsed() > wait {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "it did not answer within {} seconds",
                wait.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok(Printed {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
