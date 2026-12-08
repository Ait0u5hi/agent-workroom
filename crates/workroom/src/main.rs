//! `workroom`: the command line. `workroom start` runs agents and answers the HTTP API; its page comes later.

mod api;
mod db;
mod engine;
mod record;

use std::path::PathBuf;
use std::process::ExitCode;

/// Where the data is: the folder named with `--home`, else `WORKROOM_HOME`, else `$XDG_DATA_HOME/workroom`, else
/// `~/.local/share/workroom`.
pub fn home_folder(given: Option<String>) -> Option<PathBuf> {
    let env = |name: &str| std::env::var(name).ok().filter(|s| !s.is_empty());
    given
        .or_else(|| env("WORKROOM_HOME"))
        .map(PathBuf::from)
        .or_else(|| env("XDG_DATA_HOME").map(|d| PathBuf::from(d).join("workroom")))
        .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".local/share/workroom")))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("workroom {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("record") => {
            let out = record::run(&args[1..], &mut std::io::stdin().lock());
            print!("{}", out.stdout);
            eprint!("{}", out.stderr);
            ExitCode::from(out.code)
        }
        Some("start") => api::main(&args[1..]),
        // The check the agent program asks before every tool call, inside the sandbox.
        Some("wall-hook") => {
            let (code, why) = agent::wall::hook_main(&args[1..], &mut std::io::stdin().lock());
            if !why.is_empty() {
                eprintln!("{why}");
            }
            ExitCode::from(code)
        }
        Some("wall-settings") => wall_settings(&args[1..]),
        _ => {
            eprintln!(
                "usage: workroom --version | start | record COMMAND | wall-settings [--home DIR]"
            );
            ExitCode::from(2)
        }
    }
}

/// Print the settings that every sandbox shows the agent program, for whoever wants to read them.
fn wall_settings(args: &[String]) -> ExitCode {
    let given = match args {
        [] => None,
        [word, dir] if word == "--home" => Some(dir.clone()),
        _ => {
            eprintln!("usage: workroom wall-settings [--home DIR]");
            return ExitCode::from(2);
        }
    };
    let made = home_folder(given)
        .ok_or("no data folder: give --home DIR or set WORKROOM_HOME".to_string())
        .and_then(|h| std::path::absolute(&h).map_err(|e| e.to_string()))
        .map(|h| std::fs::canonicalize(&h).unwrap_or(h))
        .and_then(|h| agent::wall::settings(&h));
    match made {
        Ok(v) => {
            println!("{v:#}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom: {why}");
            ExitCode::FAILURE
        }
    }
}
