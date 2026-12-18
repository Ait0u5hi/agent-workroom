//! `workroom`: the command line. `workroom start` serves the page that runs agents.

mod agent_files;
mod api;
mod ask;
mod backup;
mod budgets;
mod checks;
mod consent;
mod cron;
mod db;
mod doctor;
mod engine;
mod first_project;
mod folders;
mod fsutil;
mod hooks;
mod keys;
mod keys_cli;
mod orgs;
mod password;
mod paths;
mod record;
mod record_actions;
mod sandbox_tools;
mod service;
mod settings;
mod setup;
mod task_state;
#[cfg(test)]
mod test_script;
mod words;
mod workflows;
mod yaml;

use std::path::PathBuf;
use std::process::ExitCode;

/// Where the data is: the folder named with `--home`, else the setting `home` (`WORKROOM_HOME`, then the settings
/// file), else `$XDG_DATA_HOME/workroom`, else `~/.local/share/workroom`.
pub fn home_folder(given: Option<String>) -> Result<PathBuf, String> {
    let settings = match given {
        // A folder given by hand needs nothing from the settings file, which may be the thing being mended.
        Some(_) => settings::Settings::load_from(None)?,
        None => settings::Settings::load()?,
    };
    settings::home_folder(given, &settings).ok_or(paths::NO_DATA_FOLDER.into())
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
        Some("config") => settings::main(&args[1..]),
        Some("password") => password::main(&args[1..]), // leak-gate: allow subcommand name
        Some("doctor") => doctor::main(&args[1..]),
        Some("consent") => consent::main(&args[1..]),
        Some("setup") => setup::main(&args[1..]),
        Some("service") => service::main(&args[1..]),
        Some("usage") => budgets::main(&args[1..]),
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
                "usage: workroom --version | setup | start | doctor | service COMMAND | consent COMMAND | config COMMAND | usage | password COMMAND | record COMMAND | wall-settings [--home DIR]"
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
