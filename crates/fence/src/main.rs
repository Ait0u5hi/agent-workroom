//! `workroom-fence`: a thin command over the fence interface, for a session (which starts a fenced
//! program by running this command, so that the descriptors the fence needs are made in a process with one thread)
//! and for a person who wants to look.
//!
//! ```text
//! workroom-fence --version
//! workroom-fence describe [--bwrap PATH]              what this fence is on this machine, in plain words
//! workroom-fence run  FENCE-OPTIONS -- COMMAND...     start COMMAND inside the fence; this process becomes it
//! workroom-fence argv FENCE-OPTIONS ARGV-OPTIONS -- COMMAND...
//!                                                 print the argument list `run` would use, each element followed
//!                                                 by a NUL byte, and start nothing
//! workroom-fence env looks NAME                       does NAME look like a credential: true or false
//! workroom-fence env pass NAME [--declared N]... [--removed N]... [--harness N]... [--owned-prefix P]...
//!                                                 may NAME be on a pass list: ok, or form, declared, owned, credential
//! workroom-fence env build [--keep N]... [--passed N]... [--removed N]... [--declared N]... [--harness K=V]...
//!                                                 the environment a child would get from this process's own,
//!                                                 as NAME=value entries each followed by a NUL byte
//!
//! workroom-fence copy-in  --from HOST-DIR --to WORK-COPY --list FILE [COPY-OPTIONS]
//!                                                 fill the empty WORK-COPY from HOST-DIR and write the hand-in
//!                                                 list to FILE (which stays on the host side)
//! workroom-fence copy-out --from WORK-COPY --to HOST-DIR [--list FILE] [--staging DIR] [COPY-OPTIONS]
//!                                                 take back what was written in WORK-COPY, against the list;
//!                                                 without a list files are only added, never replaced or removed
//!
//! FENCE-OPTIONS: --work-copy DIR (needed)  --work-read-only  --login-dir DIR  --sock-dir DIR
//!                --relay-sock-name NAME
//!                --ro-bind SRC DST  --setenv NAME VALUE  --socat-bridge  --workroom-port  --node-bin PATH
//!                --bwrap PATH
//!                --status-file FILE (once)
//!                --scope  --scope-unit UNIT  --memory-max SIZE  --tasks-max N  --scope-prop NAME=VALUE
//! ARGV-OPTIONS:  --etc-fds A,B,C,D (needed)  --work-fd N  --login-fd N  --status-fd N
//!                --assume-caps LIST    (bind-fd, disable-userns, json-status-fd; without it the bubblewrap is asked)
//! ```
//!
//! `--node-bin PATH` shows that file inside the fence as `/usr/local/bin/node`; PATH is the file's real, absolute
//! path. Without the option no node is put there: nothing is looked for on `PATH`. `--setenv` is not for a secret
//! (its value is on this command's line and on bubblewrap's).
//!
//! With `--sock-dir` the relay socket in that folder is bound into the fence and the folder becomes the working
//! directory of the launcher (the socket is named by a relative path, which keeps clear of the socket path limit).
//! Without it the fence has no way out to the network at all.
//!
//! COPY-OPTIONS:  --max-files N  --max-bytes N  --max-name-bytes N   (entries, bytes of content, bytes of
//!                path text; each ends the copy with nothing changed when it is passed)
//!
//! `--staging DIR` names where copy-out makes its staging folder: outside the host folder and the work copy, on
//! the host folder's filesystem. By default that is the folder the host folder lies in.
//!
//! The two copy commands print one JSON object: what was handed in or taken back, and every entry that was left
//! out with the reason (the rules are at the top of `copy.rs`). Their exit codes: 0 = done; 70 = refused, and
//! nothing was changed on the receiving side; 73 = stopped by an error while moving staged files into place
//! (some changes were made; the object's text says how many files had been written and removed, not which). A
//! copy that is killed prints nothing: see the top of `copy.rs` for what it can leave.
//!
//! Exit codes of this command itself: 2 = it was called wrongly; 70 = the fence was refused before anything was
//! started (the reason is on stderr); 71 = the launcher program could not be started. Otherwise the exit code is
//! the fenced command's. A fenced command can end with 2, 70 or 71 too. `--status-file FILE` tells the two apart:
//! FILE (made by the caller, outside the fenced program's reach) gets one line `{"workroom-fence": ...}` when this
//! command itself refuses, and otherwise bubblewrap's own records, the last of which is the fenced command's
//! `exit-code`. There is no path from a refusal to running the command without the fence.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fence::bwrap::{self, Caps, EtcNumbers, Fds, Relay, Scope, Spec};
use fence::{copy, env, sys};

const USAGE: u8 = 2;
const REFUSED: u8 = 70;
const NO_LAUNCHER: u8 = 71;
const PART_WAY: u8 = 73;

/// A failure of this command: the exit code and the line for stderr.
struct Fail(u8, String);

fn usage<T>(why: impl Into<String>) -> Result<T, Fail> {
    Err(Fail(
        USAGE,
        format!(
            "workroom-fence: {} (see `workroom-fence --help`)",
            why.into()
        ),
    ))
}

/// The fence options of `run` and `argv`, the `argv`-only options, and the command after `--`.
#[derive(Debug, Default, PartialEq)]
struct FenceArgs {
    spec: Spec,
    etc: Option<EtcNumbers>,
    work_fd: Option<i32>,
    login_fd: Option<i32>,
    status_fd: Option<i32>,
    assume_caps: Option<String>,
    cmd: Vec<OsString>,
}

fn text(arg: &OsString, what: &str) -> Result<String, Fail> {
    match arg.to_str() {
        Some(s) => Ok(s.to_string()),
        None => usage(format!("{what} is not valid text")),
    }
}

fn number(arg: &OsString, option: &str) -> Result<i32, Fail> {
    let v = text(arg, "a number")?;
    match v.parse::<i32>() {
        Ok(n) if n >= 0 => Ok(n),
        _ => usage(format!("{option} needs a descriptor number (got {v:?})")),
    }
}

/// How many values follow each option of a fence request. The reader of the whole request ([`parse_fence`]) and
/// the early look for the status file ([`status_path_of`]) both go by this one table, so they cannot read the
/// same words two ways.
fn values_after(option: &OsStr) -> Option<usize> {
    Some(match option.to_str()? {
        "--socat-bridge" | "--workroom-port" | "--scope" | "--work-read-only" => 0,
        "--ro-bind" | "--setenv" => 2,
        "--work-copy" | "--login-dir" | "--sock-dir" | "--relay-sock-name" | "--node-bin"
        | "--bwrap" | "--status-file" | "--scope-unit" | "--memory-max" | "--tasks-max"
        | "--scope-prop" | "--etc-fds" | "--work-fd" | "--login-fd" | "--status-fd"
        | "--assume-caps" => 1,
        _ => return None,
    })
}

fn parse_fence(args: &[OsString]) -> Result<FenceArgs, Fail> {
    let mut out = FenceArgs::default();
    let mut relay_name = "relay.sock".to_string();
    let mut sock_dir: Option<PathBuf> = None;
    let mut scope: Option<Scope> = None;
    let mut i = 0;
    // The value(s) that follow an option: as many as the table says.
    let take = |i: &mut usize, name: &str| -> Result<Vec<OsString>, Fail> {
        let Some(n) = values_after(OsStr::new(name)) else {
            return usage(format!("unknown option {name:?}"));
        };
        if *i + n >= args.len() {
            return usage(format!("{name} needs {n} value(s)"));
        }
        let values = args[*i + 1..=*i + n].to_vec();
        *i += n;
        Ok(values)
    };
    while i < args.len() {
        let name = text(&args[i], "an option")?;
        match name.as_str() {
            "--" => {
                out.cmd = args[i + 1..].to_vec();
                break;
            }
            "--work-copy" => out.spec.work_copy = PathBuf::from(&take(&mut i, &name)?[0]),
            "--login-dir" => out.spec.login_dir = Some(PathBuf::from(&take(&mut i, &name)?[0])),
            "--sock-dir" => sock_dir = Some(PathBuf::from(&take(&mut i, &name)?[0])),
            "--relay-sock-name" => relay_name = text(&take(&mut i, &name)?[0], "the socket name")?,
            "--node-bin" => out.spec.node_bin = Some(PathBuf::from(&take(&mut i, &name)?[0])),
            "--bwrap" => out.spec.bwrap = Some(PathBuf::from(&take(&mut i, &name)?[0])),
            "--status-file" => {
                // One record file for one start: a second one would be checked while the first is written.
                if out.spec.status_file.is_some() {
                    return usage("--status-file was given twice");
                }
                out.spec.status_file = Some(PathBuf::from(&take(&mut i, &name)?[0]))
            }
            "--ro-bind" => {
                let v = take(&mut i, &name)?;
                out.spec.extra_ro_binds.push((
                    text(&v[0], "a bind source")?,
                    text(&v[1], "a bind destination")?,
                ));
            }
            "--setenv" => {
                let v = take(&mut i, &name)?;
                out.spec.env.insert(
                    text(&v[0], "a variable name")?,
                    text(&v[1], "a variable value")?,
                );
            }
            "--socat-bridge" => out.spec.socat_bridge = true,
            "--workroom-port" => out.spec.workroom_port = true,
            "--work-read-only" => out.spec.work_read_only = true,
            "--scope" => {
                scope.get_or_insert_with(Scope::default);
            }
            "--scope-unit" => {
                scope.get_or_insert_with(Scope::default).unit =
                    Some(text(&take(&mut i, &name)?[0], "the unit name")?)
            }
            "--memory-max" => {
                scope.get_or_insert_with(Scope::default).memory_max =
                    text(&take(&mut i, &name)?[0], "the memory limit")?
            }
            "--tasks-max" => {
                let v = text(&take(&mut i, &name)?[0], "the task limit")?;
                match v.parse::<u32>() {
                    Ok(n) => scope.get_or_insert_with(Scope::default).tasks_max = n,
                    Err(_) => {
                        return usage(format!("--tasks-max needs a whole number (got {v:?})"))
                    }
                }
            }
            "--scope-prop" => scope
                .get_or_insert_with(Scope::default)
                .extra_props
                .push(text(&take(&mut i, &name)?[0], "a scope property")?),
            "--etc-fds" => {
                let v = text(&take(&mut i, &name)?[0], "the descriptor numbers")?;
                let n: Vec<i32> = v.split(',').filter_map(|p| p.parse().ok()).collect();
                if n.len() != 4 || v.split(',').count() != 4 {
                    return usage(format!(
                        "--etc-fds needs four numbers, as in 10,11,12,13 (got {v:?})"
                    ));
                }
                out.etc = Some(EtcNumbers {
                    users: n[0],
                    group: n[1],
                    nsswitch: n[2],
                    hosts: n[3],
                });
            }
            "--work-fd" => out.work_fd = Some(number(&take(&mut i, &name)?[0], &name)?),
            "--login-fd" => out.login_fd = Some(number(&take(&mut i, &name)?[0], &name)?),
            "--status-fd" => out.status_fd = Some(number(&take(&mut i, &name)?[0], &name)?),
            "--assume-caps" => out.assume_caps = Some(text(&take(&mut i, &name)?[0], "the list")?),
            other => return usage(format!("unknown option {other:?}")),
        }
        i += 1;
    }
    if out.spec.work_copy.as_os_str().is_empty() {
        return usage("--work-copy DIR is needed");
    }
    if out.cmd.is_empty() {
        return usage("a command is needed after `--`");
    }
    out.spec.scope = scope;
    out.spec.relay = sock_dir.map(|dir| Relay {
        dir,
        name: relay_name,
    });
    Ok(out)
}

fn refuse(e: bwrap::Error) -> Fail {
    Fail(
        REFUSED,
        format!("workroom-fence: refused: {e}; nothing was started"),
    )
}

/// `argv`: print the argument list and start nothing.
fn cmd_argv(args: &[OsString]) -> Result<u8, Fail> {
    let parsed = parse_fence(args)?;
    let Some(etc) = parsed.etc else {
        return usage("argv needs --etc-fds A,B,C,D");
    };
    let caps = match &parsed.assume_caps {
        Some(list) => {
            Caps::from_names(list).map_err(|e| Fail(USAGE, format!("workroom-fence: {e}")))?
        }
        None => Caps::read(&parsed.spec.bwrap_path(), &parsed.spec.writable()).map_err(refuse)?,
    };
    let fds = Fds {
        etc,
        work: parsed.work_fd,
        login: parsed.login_fd,
        status: parsed.status_fd,
    };
    let argv = bwrap::build_argv(&parsed.spec, &parsed.cmd, &fds, &caps).map_err(refuse)?;
    let mut out = std::io::stdout().lock();
    for element in &argv {
        let _ = out.write_all(element.as_encoded_bytes());
        let _ = out.write_all(b"\0");
    }
    Ok(0)
}

/// `text` as a JSON string, quotes included.
fn json_text(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The line this command leaves in the status file when it ends by itself.
fn status_line(fail: &Fail) -> String {
    let what = match fail.0 {
        USAGE => "called-wrongly",
        NO_LAUNCHER => "launcher-not-started",
        _ => "refused",
    };
    format!(
        "{{ \"workroom-fence\": \"{what}\", \"exit-code\": {}, \"reason\": {} }}\n",
        fail.0,
        json_text(&fail.1)
    )
}

/// The path after the first `--status-file` among the options, read ahead of everything else so that even a
/// wrong call can be recorded. The options are walked as [`parse_fence`] walks them, value by value, so a value
/// that is spelled `--` or `--status-file` is still a value. The walk ends at the `--` that ends the options and
/// at a word that is no option (which `parse_fence` then refuses).
fn status_path_of(args: &[OsString]) -> Option<PathBuf> {
    let mut i = 0;
    while i < args.len() && args[i] != "--" {
        let n = values_after(&args[i])?;
        if args[i] == "--status-file" {
            return args.get(i + 1).map(PathBuf::from);
        }
        i += 1 + n;
    }
    None
}

/// Open the status file: it must be there already, a plain file of this user's, reached through no link.
fn open_status(path: &Path) -> Result<std::fs::File, Fail> {
    let shown = path.display();
    let no = |why: String| {
        Fail(
            REFUSED,
            format!("workroom-fence: refused: the status file {shown} {why}; nothing was started"),
        )
    };
    let file = std::fs::File::from(
        sys::open_append_no_links(path)
            .map_err(|e| no(format!("cannot be opened for appending without following a link ({e}); the caller makes it beforehand")))?,
    );
    let meta = file
        .metadata()
        .map_err(|e| no(format!("cannot be looked at ({e})")))?;
    if !meta.is_file() || meta.uid() != sys::uid() {
        return Err(no("is not a plain file of this user's".to_string()));
    }
    Ok(file)
}

/// `run`: make the descriptors, build the list, and become the launcher. Returns only on failure, and every
/// failure is also written to the status file when there is one.
fn cmd_run(args: &[OsString]) -> Result<u8, Fail> {
    let path = status_path_of(args);
    let mut status = match &path {
        Some(path) => Some(open_status(path)?),
        None => None,
    };
    let fail = match launch(args, path.as_deref().zip(status.as_ref())) {
        Err(fail) => fail,
        Ok(never) => match never {},
    };
    if let Some(file) = status.as_mut() {
        let _ = file.write_all(status_line(&fail).as_bytes());
    }
    Err(fail)
}

fn launch(
    args: &[OsString],
    status: Option<(&Path, &std::fs::File)>,
) -> Result<std::convert::Infallible, Fail> {
    let parsed = parse_fence(args)?;
    // The file that is open is the file the request names and the layout rules judge, or nothing starts.
    if parsed.spec.status_file.as_deref() != status.map(|(path, _)| path) {
        return Err(Fail(
            REFUSED,
            "workroom-fence: refused: the status file that was opened is not the one the request names; nothing was started".to_string(),
        ));
    }
    let status = status.map(|(_, file)| file);
    // A folder on one of the three standard streams would hand the fenced program a way to walk the host:
    // those three are the only descriptors that pass unchecked.
    for n in 0..3u8 {
        let why = match sys::stream_is_dir(n) {
            Ok(false) => continue,
            Ok(true) => "is open on a folder".to_string(),
            // No test reaches this arm; it is kept so that an answer that cannot be had is a refusal. Closing
            // streams before this command starts is not a way to it: by the time this check runs each is open
            // again, on /dev/null (measured with every choice of the three closed, one, two or all: nothing
            // was refused, and the fenced program found each closed stream open on /dev/null).
            Err(e) => format!("cannot be examined ({e})"),
        };
        return Err(Fail(
            REFUSED,
            format!("workroom-fence: refused: standard stream {n} of this command {why}; nothing was started"),
        ));
    }
    if parsed.etc.is_some()
        || parsed.work_fd.is_some()
        || parsed.login_fd.is_some()
        || parsed.status_fd.is_some()
        || parsed.assume_caps.is_some()
    {
        return usage(
            "--etc-fds, --work-fd, --login-fd, --status-fd and --assume-caps are for `argv` only",
        );
    }
    // The named bubblewrap is run to be asked what it offers: `read` is told which folders the fenced program
    // can write, and refuses a bubblewrap inside one before it runs it.
    let caps = Caps::read(&parsed.spec.bwrap_path(), &parsed.spec.writable()).map_err(refuse)?;
    let held = bwrap::hold(&parsed.spec, &caps).map_err(refuse)?;
    let status_number = match status {
        Some(file) if caps.json_status_fd => {
            sys::keep_across_exec(file).map_err(|e| refuse(e.into()))?;
            Some(file.as_raw_fd())
        }
        _ => None,
    };
    let fds = held.numbers(status_number);
    let argv = bwrap::build_argv(&parsed.spec, &parsed.cmd, &fds, &caps).map_err(refuse)?;
    // Nothing this command inherited from its caller may reach the fenced program: only the descriptors the list
    // names stay open across the exec.
    sys::close_others_on_exec(&fds.all()).map_err(|e| {
        Fail(
            REFUSED,
            format!("workroom-fence: refused: the open descriptors could not be listed ({e}); nothing was started"),
        )
    })?;
    let cwd = parsed.spec.launch_dir().map_err(|e| refuse(e.into()))?;
    let err = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(&cwd)
        .exec();
    Err(Fail(
        NO_LAUNCHER,
        format!(
            "workroom-fence: could not start {:?} from {}: {err}; nothing was started",
            argv[0],
            cwd.display()
        ),
    ))
}

/// `describe`: what this fence is on this machine.
fn cmd_describe(args: &[OsString]) -> Result<u8, Fail> {
    let bwrap = match pairs(args) {
        Ok([]) => PathBuf::from(bwrap::DEFAULT_BWRAP),
        Ok([[flag, path]]) if flag == "--bwrap" => PathBuf::from(path),
        _ => return usage("describe takes nothing, or --bwrap PATH"),
    };
    // The command has no session: there is no folder of a fenced program to keep the bubblewrap clear of.
    for line in bwrap::describe(&bwrap, &[]).map_err(refuse)? {
        println!("{line}");
    }
    Ok(0)
}

/// The options of a command that takes only `--NAME VALUE` pairs (`env pass`, `env build`, `copy-in`, `copy-out`),
/// read pair by pair, so a value that happens to be spelled like an option is still a value. Err: the word left with
/// no value after it.
fn pairs<T>(args: &[T]) -> Result<&[[T; 2]], &T> {
    match args.as_chunks::<2>() {
        (pairs, []) => Ok(pairs),
        (_, rest) => Err(&rest[0]),
    }
}

/// The values of every pair whose option is `name`.
fn values(pairs: &[[String; 2]], name: &str) -> Vec<String> {
    pairs
        .iter()
        .filter(|[option, _]| option == name)
        .map(|[_, value]| value.clone())
        .collect()
}

/// `env ...`: the child environment rule, one question at a time.
fn cmd_env(args: &[OsString]) -> Result<u8, Fail> {
    let args: Vec<String> = args
        .iter()
        .map(|a| text(a, "an argument"))
        .collect::<Result<_, _>>()?;
    let known = [
        "--declared",
        "--removed",
        "--harness",
        "--owned-prefix",
        "--keep",
        "--passed",
    ];
    // The options after the question, when every one is a known option with its value.
    let rest = match args.first().map(String::as_str) {
        Some("pass") if args.len() >= 2 => Some(&args[2..]),
        Some("build") => Some(&args[1..]),
        _ => None,
    }
    .and_then(|rest| pairs(rest).ok())
    .filter(|p| p.iter().all(|[option, _]| known.contains(&option.as_str())));
    match (args.first().map(String::as_str), rest) {
        (Some("looks"), _) if args.len() == 2 => {
            println!("{}", env::looks_like_credential(&args[1]));
            Ok(0)
        }
        (Some("pass"), Some(rest)) => {
            let owned = values(rest, "--owned-prefix");
            let owned: Vec<&str> = if owned.is_empty() {
                env::OWNED_PREFIXES.to_vec()
            } else {
                owned.iter().map(String::as_str).collect()
            };
            let why = env::pass_refusal(
                &args[1],
                &values(rest, "--declared"),
                &values(rest, "--removed"),
                &values(rest, "--harness"),
                &owned,
            );
            println!("{}", why.map_or("ok", |w| w.word()));
            Ok(0)
        }
        (Some("build"), Some(rest)) => {
            let mut harness = BTreeMap::new();
            for pair in values(rest, "--harness") {
                match pair.split_once('=') {
                    Some((k, v)) => harness.insert(k.to_string(), v.to_string()),
                    None => return usage(format!("--harness needs NAME=VALUE (got {pair:?})")),
                };
            }
            let plan = env::Plan {
                keep: values(rest, "--keep"),
                passed: values(rest, "--passed"),
                removed: values(rest, "--removed"),
                declared: values(rest, "--declared"),
                harness,
            };
            let built = env::build(&env::inherited_from_process(), &plan);
            let mut out = std::io::stdout().lock();
            for (k, v) in &built {
                let _ = write!(out, "{k}={v}\0");
            }
            Ok(0)
        }
        _ => usage("env takes `looks NAME`, `pass NAME [options]` or `build [options]`"),
    }
}

/// The options of `copy-in` and `copy-out`.
#[derive(Default)]
struct CopyArgs {
    from: Option<PathBuf>,
    to: Option<PathBuf>,
    list: Option<PathBuf>,
    staging: Option<PathBuf>,
    limits: copy::Limits,
}

fn parse_copy(args: &[OsString]) -> Result<CopyArgs, Fail> {
    let mut out = CopyArgs::default();
    let pairs = match pairs(args) {
        Ok(pairs) => pairs,
        Err(odd) => return usage(format!("{} needs a value", odd.to_string_lossy())),
    };
    for [name, value] in pairs {
        let amount = || match value.to_str().and_then(|v| v.parse::<u64>().ok()) {
            Some(n) => Ok(n),
            None => usage(format!("{} needs a number", name.to_string_lossy())),
        };
        match name.to_str() {
            Some("--from") => out.from = Some(value.into()),
            Some("--to") => out.to = Some(value.into()),
            Some("--list") => out.list = Some(value.into()),
            Some("--staging") => out.staging = Some(value.into()),
            Some("--max-files") => out.limits.max_files = amount()?,
            Some("--max-bytes") => out.limits.max_bytes = amount()?,
            Some("--max-name-bytes") => out.limits.max_name_bytes = amount()?,
            _ => return usage(format!("unknown copy option {:?}", name.to_string_lossy())),
        }
    }
    Ok(out)
}

fn json_list(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|i| json_text(i)).collect();
    format!("[{}]", parts.join(", "))
}

fn json_left_out(items: &[(String, String)]) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|(path, why)| {
            format!(
                "{{\"path\": {}, \"why\": {}}}",
                json_text(path),
                json_text(why)
            )
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

/// The hand-in list may not lie inside a tree an agent writes, or one that is handed in: the agent could then
/// edit the record of what it was given.
fn list_outside(list: &Path, trees: &[&Path]) -> Result<(), Fail> {
    let parent = match list.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let Ok(parent) = std::fs::canonicalize(&parent) else {
        return Err(Fail(
            REFUSED,
            format!(
                "workroom-fence: refused: the folder for the list does not exist: {}",
                parent.display()
            ),
        ));
    };
    for tree in trees {
        if let Ok(tree) = std::fs::canonicalize(tree) {
            if parent.starts_with(&tree) {
                return Err(Fail(
                    REFUSED,
                    format!(
                        "workroom-fence: refused: the hand-in list may not lie inside {}",
                        tree.display()
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn write_list(path: &Path, list: &copy::List) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}", std::process::id()));
    std::fs::write(&tmp, list.render())?;
    std::fs::rename(&tmp, path)
}

/// A copy that did not finish: the object on stdout, the reason on stderr, the exit code.
fn copy_failed(e: copy::Error) -> Fail {
    let (code, key, changed, why) = match e {
        copy::Error::Refused(why) => (REFUSED, "refused", false, why),
        copy::Error::PartWay(why) => (PART_WAY, "failed", true, why),
    };
    println!("{{\"{key}\": {}, \"changed\": {changed}}}", json_text(&why));
    Fail(code, format!("workroom-fence: {key}: {why}"))
}

fn cmd_copy_in(args: &[OsString]) -> Result<u8, Fail> {
    let a = parse_copy(args)?;
    let (Some(from), Some(to), Some(list_path)) = (a.from, a.to, a.list) else {
        return usage("copy-in needs --from HOST-DIR --to WORK-COPY --list FILE");
    };
    if a.staging.is_some() {
        return usage("--staging goes with copy-out");
    }
    list_outside(&list_path, &[&from, &to])?;
    let (list, report) = copy::copy_in(&from, &to, &a.limits).map_err(copy_failed)?;
    if let Err(e) = write_list(&list_path, &list) {
        return Err(copy_failed(copy::Error::Refused(format!(
            "the hand-in list could not be written to {}: {e}; throw the work copy away",
            list_path.display()
        ))));
    }
    println!(
        "{{\"handed_in\": {{\"files\": {}, \"dirs\": {}, \"links\": {}, \"bytes\": {}}}, \"left_out\": {}}}",
        report.files,
        report.dirs,
        report.links,
        report.bytes,
        json_left_out(&report.left_out)
    );
    Ok(0)
}

fn cmd_copy_out(args: &[OsString]) -> Result<u8, Fail> {
    let a = parse_copy(args)?;
    let (Some(from), Some(to)) = (a.from, a.to) else {
        return usage("copy-out needs --from WORK-COPY --to HOST-DIR");
    };
    let list = match &a.list {
        None => None,
        Some(path) => {
            list_outside(path, &[&from, &to])?;
            let read = std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| copy::List::parse(&text));
            match read {
                Ok(list) => Some(list),
                Err(why) => {
                    return Err(copy_failed(copy::Error::Refused(format!(
                        "the hand-in list {} cannot be used: {why}",
                        path.display()
                    ))))
                }
            }
        }
    };
    let (report, new_list) =
        copy::copy_out(&from, &to, list.as_ref(), &a.limits, a.staging.as_deref())
            .map_err(copy_failed)?;
    let mut list_note = String::new();
    if let (Some(path), Some(new_list)) = (&a.list, &new_list) {
        if let Err(e) = write_list(path, new_list) {
            // The host folder is as the report says; the list is one copy behind, which the next copy
            // survives (a file whose stamps do not match is compared byte for byte).
            list_note = format!(", \"list_not_updated\": {}", json_text(&e.to_string()));
        }
    }
    println!(
        "{{\"changed\": {}, \"written\": {}, \"removed\": {}, \"made_dirs\": {}, \"removed_dirs\": {}, \"unchanged\": {}, \"kept_host\": {}, \"left_out\": {}, \"bytes\": {}{list_note}}}",
        report.changed(),
        json_list(&report.written),
        json_list(&report.removed),
        json_list(&report.made_dirs),
        json_list(&report.removed_dirs),
        report.unchanged,
        json_list(&report.kept_host),
        json_left_out(&report.left_out),
        report.bytes
    );
    Ok(0)
}

fn dispatch(args: &[OsString]) -> Result<u8, Fail> {
    match args.first().and_then(|a| a.to_str()) {
        Some("--version") if args.len() == 1 => {
            println!(
                "workroom-fence {} ({})",
                env!("CARGO_PKG_VERSION"),
                bwrap::LABEL
            );
            Ok(0)
        }
        Some("--help") => {
            println!("workroom-fence describe [--bwrap PATH]");
            println!("workroom-fence run|argv FENCE-OPTIONS -- COMMAND...   |   workroom-fence env looks|pass|build ...");
            println!("FENCE-OPTIONS: --work-copy DIR  --work-read-only  --login-dir DIR  --sock-dir DIR  --relay-sock-name NAME");
            println!("  --ro-bind SRC DST  --setenv NAME VALUE  --socat-bridge  --workroom-port  --node-bin PATH");
            println!("  --bwrap PATH");
            println!("  --status-file FILE  --scope  --scope-unit UNIT  --memory-max SIZE  --tasks-max N");
            println!("  --scope-prop NAME=VALUE");
            println!("argv only: --etc-fds A,B,C,D  --work-fd N  --login-fd N  --status-fd N  --assume-caps LIST");
            println!("exit 2 = called wrongly, 70 = refused, 71 = launcher not started; else the fenced command's");
            println!("workroom-fence copy-in --from HOST-DIR --to WORK-COPY --list FILE [--max-files N] [--max-bytes N]");
            println!("workroom-fence copy-out --from WORK-COPY --to HOST-DIR [--list FILE] [--staging DIR] [--max-...]");
            println!("  one JSON object on stdout; exit 70 = refused, nothing changed; 73 = stopped part-way");
            Ok(0)
        }
        Some("describe") => cmd_describe(&args[1..]),
        Some("run") => cmd_run(&args[1..]),
        Some("argv") => cmd_argv(&args[1..]),
        Some("env") => cmd_env(&args[1..]),
        Some("copy-in") => cmd_copy_in(&args[1..]),
        Some("copy-out") => cmd_copy_out(&args[1..]),
        _ => usage("expected describe, run, argv, env, copy-in, copy-out or --version"),
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => ExitCode::from(code),
        Err(Fail(code, line)) => {
            eprintln!("{line}");
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn code(result: Result<u8, Fail>) -> u8 {
        match result {
            Ok(c) => c,
            Err(Fail(c, _)) => c,
        }
    }

    #[test]
    fn argv_does_not_run_a_bubblewrap_from_the_work_copy_to_ask_it() {
        // `argv` starts no fence, but without --assume-caps it asks the named bubblewrap what it offers, and
        // asking is running. A file in the work copy that leaves a mark when run must leave none.
        let base =
            std::env::temp_dir().join(format!("workroom-fence-argv-asks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("folders");
        let base = std::fs::canonicalize(&base).expect("its real path");
        let work = base.join("work");
        std::fs::create_dir_all(&work).expect("folders");
        let mark = base.join("ran");
        let script = format!("#!/bin/sh\necho ran > {}\n", mark.display());
        std::fs::write(work.join("bwrap"), script).expect("a file");
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(work.join("bwrap"), mode).expect("mode");
        // The work copy by its tidy name, then by a name through a folder that is not there: the same folder to
        // the fence, which tidies the name by its text.
        for named in [work.clone(), base.join("missing/../work")] {
            let mut args = os(&["--etc-fds", "3,4,5,6", "--work-copy"]);
            args.push(named.clone().into_os_string());
            args.push("--bwrap".into());
            args.push(work.join("bwrap").into_os_string());
            args.extend(os(&["--", "/bin/true"]));
            match cmd_argv(&args) {
                Err(Fail(REFUSED, said)) => {
                    assert!(
                        said.contains("where the fenced program can write"),
                        "{said}"
                    )
                }
                other => panic!(
                    "wanted the refusal, got {:?}",
                    other.map_err(|Fail(c, m)| (c, m))
                ),
            }
            assert!(
                !mark.exists(),
                "the work copy's file was run to be asked, with the work copy named {}",
                named.display()
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_request_written_as_options_is_read_back_as_the_same_request() {
        let full = Spec {
            work_copy: PathBuf::from("/w/work copy"),
            work_read_only: true,
            login_dir: Some(PathBuf::from("/w/login")),
            relay: Some(Relay {
                dir: PathBuf::from("/w/sock"),
                name: "r.sock".into(),
            }),
            extra_ro_binds: vec![
                ("/opt/a".into(), "/opt/a".into()),
                ("/x y".into(), "/z".into()),
            ],
            env: BTreeMap::from([
                ("A".to_string(), "--scope".to_string()),
                ("B".to_string(), String::new()),
            ]),
            socat_bridge: true,
            workroom_port: true,
            scope: Some(Scope {
                unit: Some("workroom-s-1-2.scope".into()),
                memory_max: "256M".into(),
                tasks_max: 64,
                extra_props: vec!["CPUQuota=50%".into()],
            }),
            node_bin: Some(PathBuf::from("/usr/bin/node")),
            bwrap: Some(PathBuf::from("/usr/bin/bwrap")),
            status_file: Some(PathBuf::from("/w/status/1")),
        };
        let least = Spec {
            work_copy: PathBuf::from("/w/work"),
            ..Spec::default()
        };
        let scope_only = Spec {
            scope: Some(Scope::default()),
            ..least.clone()
        };
        for spec in [full, least, scope_only] {
            let mut args = spec.to_options();
            args.extend(os(&["--", "/bin/true", "--work-copy", "/not/an/option"]));
            let read = parse_fence(&args).unwrap_or_else(|Fail(_, why)| panic!("{why}"));
            assert_eq!(read.spec, spec);
            assert_eq!(
                read.cmd,
                os(&["/bin/true", "--work-copy", "/not/an/option"])
            );
        }
    }

    fn said(result: Result<u8, Fail>) -> String {
        match result {
            Ok(c) => format!("exit {c}"),
            Err(Fail(c, line)) => format!("exit {c}: {line}"),
        }
    }

    #[test]
    fn the_commands_of_pairs_read_them_pair_by_pair_and_say_what_is_wrong() {
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(
            pairs(&words(&["--keep", "A", "--keep"]))
                .err()
                .map(String::as_str),
            Some("--keep")
        );
        let wrong = |m: &str| format!("exit 2: workroom-fence: {m} (see `workroom-fence --help`)");
        let env = wrong("env takes `looks NAME`, `pass NAME [options]` or `build [options]`");
        assert_eq!(
            said(dispatch(&os(&["env", "pass", "X", "--declared"]))),
            env
        );
        assert_eq!(said(dispatch(&os(&["env", "build", "--bogus", "v"]))), env);
        assert_eq!(
            said(dispatch(&os(&["env", "pass", "X", "--declared", "X"]))),
            "exit 0"
        );
        assert_eq!(
            said(dispatch(&os(&["copy-in", "--from"]))),
            wrong("--from needs a value")
        );
        assert_eq!(
            said(dispatch(&os(&["copy-in", "--bogus", "v"]))),
            wrong("unknown copy option \"--bogus\"")
        );
        // The pairs are read in order: the first wrong one is the one said.
        assert_eq!(
            said(dispatch(&os(&[
                "copy-out",
                "--max-files",
                "x",
                "--bogus",
                "y"
            ]))),
            wrong("--max-files needs a number")
        );
        let describe = wrong("describe takes nothing, or --bwrap PATH");
        assert_eq!(said(dispatch(&os(&["describe", "--bwrap"]))), describe);
        assert_eq!(said(dispatch(&os(&["describe", "--path", "/x"]))), describe);
        assert_eq!(
            said(dispatch(&os(&[
                "describe", "--bwrap", "/x", "--bwrap", "/y"
            ]))),
            describe
        );
    }

    #[test]
    fn version_answers_and_a_wrong_call_is_a_usage_error() {
        assert_eq!(code(dispatch(&os(&["--version"]))), 0);
        assert_eq!(code(dispatch(&os(&[]))), USAGE);
        assert_eq!(code(dispatch(&os(&["start"]))), USAGE);
        assert_eq!(code(dispatch(&os(&["--version", "extra"]))), USAGE);
        assert_eq!(
            code(dispatch(&os(&["run", "--work-copy", "/tmp"]))),
            USAGE,
            "no command"
        );
        assert_eq!(
            code(dispatch(&os(&["run", "--", "true"]))),
            USAGE,
            "no work copy"
        );
        assert_eq!(
            code(dispatch(&os(&["run", "--nonsense", "--", "true"]))),
            USAGE
        );
        assert_eq!(
            code(dispatch(&os(&[
                "argv",
                "--work-copy",
                "/tmp",
                "--",
                "true"
            ]))),
            USAGE,
            "no descriptor numbers"
        );
    }

    #[test]
    fn a_refusal_is_one_line_of_json_whatever_the_reason_holds() {
        let line = status_line(&Fail(
            REFUSED,
            "a \"quoted\" path\\with\na newline\u{1}".into(),
        ));
        assert_eq!(
            line,
            "{ \"workroom-fence\": \"refused\", \"exit-code\": 70, \"reason\": \"a \\\"quoted\\\" path\\\\with\\na newline\\u0001\" }\n"
        );
        assert_eq!(line.matches('\n').count(), 1, "one line");
        assert!(status_line(&Fail(USAGE, String::new())).contains("called-wrongly"));
        assert!(status_line(&Fail(NO_LAUNCHER, String::new())).contains("launcher-not-started"));
    }

    #[test]
    fn the_status_file_is_found_among_the_options_only() {
        assert_eq!(
            status_path_of(&os(&[
                "--work-copy",
                "/w",
                "--status-file",
                "/s/f",
                "--",
                "true"
            ])),
            Some(PathBuf::from("/s/f"))
        );
        assert_eq!(
            status_path_of(&os(&[
                "--work-copy",
                "/w",
                "--",
                "tool",
                "--status-file",
                "/x"
            ])),
            None,
            "the command's own arguments are not read"
        );
        assert_eq!(status_path_of(&os(&["--status-file"])), None);
    }

    #[test]
    fn a_value_spelled_like_an_option_does_not_hide_or_move_the_status_file() {
        // The session writes --setenv before --status-file: a variable whose value is `--` is still a value.
        let hidden = os(&[
            "--work-copy",
            "/w",
            "--setenv",
            "SEP",
            "--",
            "--status-file",
            "/s/f",
            "--",
            "true",
        ]);
        assert_eq!(status_path_of(&hidden), Some(PathBuf::from("/s/f")));
        let parsed = parse_fence(&hidden).unwrap_or_else(|f| panic!("{}", f.1));
        assert_eq!(parsed.spec.status_file, Some(PathBuf::from("/s/f")));
        assert_eq!(parsed.spec.env.get("SEP").map(String::as_str), Some("--"));
        // A value spelled --status-file is not the option.
        let value = os(&[
            "--work-copy",
            "/w",
            "--setenv",
            "--status-file",
            "/not/this",
            "--status-file",
            "/s/f",
            "--",
            "true",
        ]);
        assert_eq!(status_path_of(&value), Some(PathBuf::from("/s/f")));
        assert_eq!(
            parse_fence(&value)
                .unwrap_or_else(|f| panic!("{}", f.1))
                .spec
                .status_file,
            Some(PathBuf::from("/s/f"))
        );
        // Two record files for one start are refused: one would be checked and the other written.
        let twice = os(&[
            "--work-copy",
            "/w",
            "--status-file",
            "/a",
            "--status-file",
            "/b",
            "--",
            "true",
        ]);
        let Err(refused) = parse_fence(&twice) else {
            panic!("two status files were taken")
        };
        assert_eq!(refused.0, USAGE);
        assert!(refused.1.contains("given twice"), "{}", refused.1);
    }

    #[test]
    fn every_option_the_reader_knows_is_in_the_table_of_value_counts() {
        // Each option with as many values as the table says, then the command: the reader must take the whole
        // line. An option the reader knows and the table does not, or the reverse, fails here.
        for option in [
            "--work-copy",
            "--login-dir",
            "--sock-dir",
            "--relay-sock-name",
            "--node-bin",
            "--bwrap",
            "--status-file",
            "--ro-bind",
            "--setenv",
            "--socat-bridge",
            "--workroom-port",
            "--scope",
            "--scope-unit",
            "--memory-max",
            "--tasks-max",
            "--scope-prop",
            "--etc-fds",
            "--work-fd",
            "--login-fd",
            "--status-fd",
            "--assume-caps",
        ] {
            let n = values_after(OsStr::new(option))
                .unwrap_or_else(|| panic!("{option} is not in the table"));
            let mut line = vec![
                "--work-copy".to_string(),
                "/w".to_string(),
                option.to_string(),
            ];
            let value = match option {
                "--etc-fds" => "10,11,12,13",
                "--tasks-max" | "--work-fd" | "--login-fd" | "--status-fd" => "7",
                _ => "/v",
            };
            line.extend(std::iter::repeat_n(value.to_string(), n));
            line.extend(["--".to_string(), "true".to_string()]);
            let words: Vec<&str> = line.iter().map(String::as_str).collect();
            let parsed = parse_fence(&os(&words)).unwrap_or_else(|f| panic!("{option}: {}", f.1));
            assert_eq!(parsed.cmd, os(&["true"]), "{option}");
        }
        assert_eq!(values_after(OsStr::new("--no-such-option")), None);
    }

    #[test]
    fn the_argv_only_options_are_refused_by_run() {
        for extra in [
            &["--etc-fds", "1,2,3,4"][..],
            &["--work-fd", "5"],
            &["--assume-caps", ""],
        ] {
            let mut args = os(&["run", "--work-copy", "/tmp"]);
            args.extend(os(extra));
            args.extend(os(&["--", "true"]));
            assert_eq!(code(dispatch(&args)), USAGE, "{extra:?}");
        }
        assert_eq!(code(dispatch(&os(&["describe", "extra"]))), USAGE);
        assert_eq!(
            code(dispatch(&os(&[
                "describe",
                "--bwrap",
                "/nonexistent/bwrap"
            ]))),
            REFUSED
        );
    }

    #[test]
    fn a_value_spelled_like_an_option_is_still_a_value() {
        let args: Vec<String> = ["--declared", "--removed", "--removed", "X"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let read = pairs(&args).unwrap_or_else(|odd| panic!("{odd} left over"));
        assert_eq!(values(read, "--declared"), ["--removed"]);
        assert_eq!(values(read, "--removed"), ["X"]);
    }

    #[test]
    fn the_relay_is_bound_only_when_a_socket_folder_is_given() {
        let a = parse_fence(&os(&[
            "--work-copy",
            "/w",
            "--relay-sock-name",
            "r.sock",
            "--",
            "true",
        ]))
        .ok()
        .expect("parses");
        assert_eq!(a.spec.relay, None, "a name alone binds nothing");
        let b = parse_fence(&os(&[
            "--work-copy",
            "/w",
            "--sock-dir",
            "/s",
            "--",
            "true",
        ]))
        .ok()
        .expect("parses");
        assert_eq!(
            b.spec.relay,
            Some(Relay {
                dir: PathBuf::from("/s"),
                name: "relay.sock".into()
            })
        );
        assert_eq!(b.spec.launch_dir().expect("tidied"), PathBuf::from("/s"));
    }

    #[test]
    fn options_reach_the_spec_and_the_command_is_everything_after_the_dashes() {
        let a = parse_fence(&os(&[
            "--work-copy",
            "/w",
            "--login-dir",
            "/l",
            "--ro-bind",
            "/a",
            "/b",
            "--setenv",
            "B",
            "2",
            "--setenv",
            "A",
            "1",
            "--socat-bridge",
            "--scope-unit",
            "u.scope",
            "--tasks-max",
            "64",
            "--scope-prop",
            "CPUQuota=50%",
            "--etc-fds",
            "5,6,7,8",
            "--",
            "sh",
            "-c",
            "echo --work-copy",
        ]))
        .ok()
        .expect("parses");
        assert_eq!(a.spec.login_dir, Some(PathBuf::from("/l")));
        assert_eq!(
            a.spec.extra_ro_binds,
            vec![("/a".to_string(), "/b".to_string())]
        );
        assert_eq!(a.spec.env.keys().collect::<Vec<_>>(), ["A", "B"]);
        assert!(a.spec.socat_bridge);
        let scope = a.spec.scope.expect("a scope option turns the scope on");
        assert_eq!(
            (
                scope.unit.as_deref(),
                scope.tasks_max,
                scope.memory_max.as_str()
            ),
            (Some("u.scope"), 64, "512M")
        );
        assert_eq!(scope.extra_props, ["CPUQuota=50%"]);
        assert_eq!(
            a.etc,
            Some(EtcNumbers {
                users: 5,
                group: 6,
                nsswitch: 7,
                hosts: 8
            })
        );
        assert_eq!(a.cmd, os(&["sh", "-c", "echo --work-copy"]));
        assert_eq!(
            code(
                parse_fence(&os(&[
                    "--work-copy",
                    "/w",
                    "--etc-fds",
                    "1,2,3",
                    "--",
                    "true"
                ]))
                .map(|_| 0)
            ),
            USAGE
        );
        assert_eq!(
            code(
                parse_fence(&os(&[
                    "--work-copy",
                    "/w",
                    "--tasks-max",
                    "many",
                    "--",
                    "true"
                ]))
                .map(|_| 0)
            ),
            USAGE
        );
        assert_eq!(
            code(parse_fence(&os(&["--work-copy", "/w", "--ro-bind", "/a"])).map(|_| 0)),
            USAGE
        );
    }
}
