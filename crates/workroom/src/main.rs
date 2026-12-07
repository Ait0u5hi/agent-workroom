//! `workroom`: the command line. So far it checks a record; the page that runs agents and writes one comes later.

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
        _ => {
            eprintln!("usage: workroom --version | record COMMAND");
            ExitCode::from(2)
        }
    }
}
