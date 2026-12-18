//! `workroom`: the command line. `workroom start` serves the page that runs agents.

mod agent_files;
mod api;
mod ask;
mod backup;
mod budgets;
mod checks;
mod cmdline;
mod consent;
mod cron;
mod db;
mod doctor;
mod engine;
mod first_project;
mod folders;
mod fsutil;
mod goals;
mod hooks;
mod https;
mod keys;
mod keys_cli;
mod orgs;
mod password;
mod paths;
mod record;
mod record_actions;
mod rows;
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

/// What runs a command, with the words after its own.
type Run = fn(&[String]) -> ExitCode;

/// The commands: the word that names each, how the usage line shows it (none: it is not for a person to type), and
/// what runs it with the words after it. The usage line is made from this list, so no command is left out of it.
const COMMANDS: &[(&str, Option<&str>, Run)] = &[
    ("setup", Some("setup"), setup::main),
    ("start", Some("start"), api::main),
    ("doctor", Some("doctor"), doctor::main),
    ("service", Some("service COMMAND"), service::main),
    ("consent", Some("consent COMMAND"), consent::main),
    ("config", Some("config COMMAND"), settings::main),
    ("usage", Some("usage"), budgets::main),
    ("password", Some("password COMMAND"), password::main), // leak-gate: allow subcommand name
    ("record", Some("record COMMAND"), record_main),
    (
        "wall-settings",
        Some("wall-settings [--home DIR]"),
        wall_settings,
    ),
    // The check the agent program asks before every tool call, inside the sandbox.
    ("wall-hook", None, wall_hook),
];

/// How `workroom` is used, as a wrong call prints it.
fn usage_line() -> String {
    let shown: Vec<&str> = COMMANDS.iter().filter_map(|c| c.1).collect();
    format!("usage: workroom --version | {}", shown.join(" | "))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("workroom {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(word) => match COMMANDS.iter().find(|c| c.0 == word) {
            Some((_, _, run)) => run(&args[1..]),
            None => cmdline::usage(&usage_line()),
        },
        None => cmdline::usage(&usage_line()),
    }
}

fn record_main(args: &[String]) -> ExitCode {
    let out = record::run(args, &mut std::io::stdin().lock());
    print!("{}", out.stdout);
    eprint!("{}", out.stderr);
    ExitCode::from(out.code)
}

fn wall_hook(args: &[String]) -> ExitCode {
    let (code, why) = agent::wall::hook_main(args, &mut std::io::stdin().lock());
    if !why.is_empty() {
        eprintln!("{why}");
    }
    ExitCode::from(code)
}

/// Print the settings that every sandbox shows the agent program, for whoever wants to read them.
fn wall_settings(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: workroom wall-settings [--home DIR]";
    let mut given = None;
    let mut words = cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match (word, words.value(word)) {
            ("--home", Ok(dir)) if given.is_none() => given = Some(dir),
            _ => return cmdline::usage(USAGE),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_line_names_every_command_a_person_types_in_its_order() {
        assert_eq!(
            usage_line(),
            "usage: workroom --version | setup | start | doctor | service COMMAND | consent COMMAND | config COMMAND | usage | password COMMAND | record COMMAND | wall-settings [--home DIR]"
        );
        let names: Vec<&str> = COMMANDS.iter().map(|c| c.0).collect();
        for (i, name) in names.iter().enumerate() {
            assert!(!names[..i].contains(name), "{name} is in the list twice");
        }
    }
}
