//! The session interface driven as a caller drives it, with real fences (`workroom-fence run` is the
//! program cargo built beside these tests). Each test makes its folders under the crate's target scratch place
//! and removes them.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use fence::none::Allowance;
use fence::session::{Outcome, Session, Start};
use fence::Backend;

#[path = "cases/session_cases.rs"]
mod cases;
use cases::{refusal, sh, Place, Rig, FENCE, NOW};

/// The start the bubblewrap-only tests below make.
trait StartFor {
    fn start(&self, backend: Backend) -> Start;
}

impl StartFor for Place {
    fn start(&self, backend: Backend) -> Start {
        Start::new(backend, "stand-in", &self.session(), Path::new(FENCE))
    }
}

/// The shared cases behind bubblewrap. A command is stopped through its scope, so the stoppable start asks for one.
struct Bwrap;

impl Rig for Bwrap {
    fn tag(&self) -> &'static str {
        "bwrap"
    }
    fn start(&self, place: &Place) -> Start {
        place.start(Backend::Bwrap)
    }
    fn stoppable(&self, place: &Place) -> Start {
        let mut start = place.start(Backend::Bwrap);
        start.scope = Some(fence::bwrap::Scope {
            memory_max: "256M".into(),
            tasks_max: 64,
            ..Default::default()
        });
        start
    }
}

/// The shared cases with no fence, where they apply.
struct NoFence;

impl Rig for NoFence {
    fn tag(&self) -> &'static str {
        "none"
    }
    fn start(&self, place: &Place) -> Start {
        let mut start = place.start(Backend::None);
        start.allowance = Some(allowance());
        start.now = NOW;
        start
    }
}

/// A program at `path` that can be run at once: `body` behind `#!/bin/sh`, mode 0755. It is written by a child
/// process. A file this process had open for writing can still be open in a child that another test's thread
/// forked at that moment, and running the file then fails with "Text file busy".
fn script(path: &Path, body: &str) {
    let mut writer = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a shell");
    let mut input = writer.stdin.take().expect("its input");
    input
        .write_all(format!("#!/bin/sh\n{body}").as_bytes())
        .expect("written");
    drop(input);
    assert!(writer.wait().expect("ended").success(), "not written");
}

fn allowance() -> Allowance {
    Allowance {
        agent: "stand-in".into(),
        recorded_at: NOW - 60,
        ends_at: NOW + 86_400,
        reason: "a test of the unfenced path".into(),
        record: "sha256:test".into(),
    }
}

#[test]
fn the_five_jobs_behind_bubblewrap() {
    cases::the_five_jobs(&Bwrap);
}

#[test]
fn a_programs_own_exit_codes_are_the_programs_behind_bubblewrap() {
    cases::a_programs_own_exit_codes_are_the_programs(&Bwrap);
}

#[test]
fn a_program_ended_by_a_signal_reads_the_same_on_every_backend_behind_bubblewrap() {
    cases::a_program_ended_by_a_signal_reads_the_same_on_every_backend(&Bwrap);
}

#[test]
fn a_program_that_cannot_start_is_never_read_as_its_exit_behind_bubblewrap() {
    cases::a_program_that_cannot_start_is_never_read_as_its_exit(&Bwrap);
}

#[test]
fn stop_ends_a_running_command_behind_bubblewrap() {
    cases::stop_ends_a_running_command(&Bwrap);
}

#[test]
fn a_refusal_by_the_fence_is_not_taken_for_the_programs_exit() {
    let place = Place::new("refusal");
    let mut session = Session::start(place.start(Backend::Bwrap)).expect("starts");
    // The work copy is swapped for a link after the start: the fence must refuse, and say so in the record.
    std::fs::remove_dir(session.work_copy()).expect("removed");
    std::os::unix::fs::symlink(place.host(), session.work_copy()).expect("a link");
    let mut run = session
        .command(&sh("echo ran > ran.txt; exit 70"), NOW)
        .expect("a command");
    let status = run.command.stderr(Stdio::null()).status().expect("ends");
    assert_eq!(status.code(), Some(70));
    match session.outcome(&run, status) {
        Outcome::Fence(why) => assert!(why.contains("nothing was started"), "{why}"),
        other => panic!("wanted the fence's refusal, got {other:?}"),
    }
    assert!(
        !place.host().join("ran.txt").exists(),
        "the program did not run"
    );
    // Control: in a sound session a program that itself ends with 70 is reported as the program's 70.
    let other = Place::new("refusal-control");
    let mut sound = Session::start(other.start(Backend::Bwrap)).expect("starts");
    let mut run = sound.command(&sh("exit 70"), NOW).expect("a command");
    let status = run.command.status().expect("ends");
    assert_eq!(sound.outcome(&run, status), Outcome::Program(70));
}

#[test]
fn a_bubblewrap_that_fails_while_building_the_fence_is_the_fences_ending_not_the_programs() {
    // The stand-in answers --help as the real bubblewrap does and then fails with 1, as bubblewrap does when it
    // cannot build a fence: it leaves no line of workroom-fence's and no record that the program started.
    let place = Place::new("no-child");
    let failing = place.base.join("bwrap-fails");
    script(
        &failing,
        "if [ \"$1\" = --help ]; then exec /usr/bin/bwrap --help; fi\nexit 1\n",
    );
    let mut start = place.start(Backend::Bwrap);
    start.bwrap = Some(failing);
    let mut session =
        Session::start(start).expect("starts: the stand-in offers what bubblewrap offers");
    let mut run = session
        .command(&sh("echo ran > ran.txt; exit 1"), NOW)
        .expect("a command");
    let status = run.command.stderr(Stdio::null()).status().expect("ends");
    assert_eq!(status.code(), Some(1));
    match session.outcome(&run, status) {
        Outcome::Fence(why) => assert!(why.contains("before it started the program"), "{why}"),
        other => panic!("wanted the fence's own ending, got {other:?}"),
    }
    assert!(!session.work_copy().join("ran.txt").exists());
}

#[test]
fn the_report_asks_the_bubblewrap_under_the_same_rule_as_the_start() {
    // A stand-in that answers as the real bubblewrap does, at a real path outside the session: the start takes it.
    let place = Place::new("describe-rule");
    let named = place.base.join("bwrap-named");
    script(&named, "exec /usr/bin/bwrap \"$@\"\n");
    let mut start = place.start(Backend::Bwrap);
    start.bwrap = Some(named.clone());
    let session = Session::start(start).expect("starts");
    session
        .describe()
        .expect("describes while the program is where it was");
    // Afterwards the name is made to lead into the work copy, to a file that leaves a mark when run. (Only the
    // caller could do this to a path outside the session; the rule is asked again all the same.)
    let mark = place.base.join("ran");
    let inside = session.work_copy().join("bwrap");
    std::fs::write(
        &inside,
        format!("#!/bin/sh\necho ran > {}\n", mark.display()),
    )
    .expect("a file");
    std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(0o755)).expect("mode");
    std::fs::remove_file(&named).expect("removed");
    std::os::unix::fs::symlink(&inside, &named).expect("a link");
    let said = refusal(session.describe());
    assert!(
        said.contains("where the fenced program can write"),
        "{said}"
    );
    assert!(
        !mark.exists(),
        "the work copy's file was run for the report"
    );
}

#[test]
fn a_fence_bubblewrap_could_not_finish_is_never_read_as_the_programs_ending() {
    // The real bubblewrap, no stand-in. It writes its "child-pid" line as soon as the fence's first process
    // exists, and its "exit-code" line only when the program ran and ended (measured on 0.6.1). Each program
    // below would itself end with 1, the code bubblewrap ends with when it fails: only the record tells them apart.
    let place = Place::new("unbuilt");
    let mut start = place.start(Backend::Bwrap);
    // A read-only bind whose source is not there: the fence cannot be finished.
    start.ro_binds = vec![(
        "/nonexistent-workroom-source".to_string(),
        "/opt/x".to_string(),
    )];
    let mut session = Session::start(start).expect("starts");
    let mut run = session
        .command(&sh("echo ran > ran.txt; exit 1"), NOW)
        .expect("a command");
    let status = run.command.stderr(Stdio::null()).status().expect("ends");
    let outcome = session.outcome(&run, status);
    assert_eq!(
        outcome,
        Outcome::Unrecorded(1),
        "a fence that could not be finished: nobody's exit code"
    );
    assert!(!session.work_copy().join("ran.txt").exists());
    session.discard().expect("discarded");

    // A program that is not there to be started.
    let other = Place::new("unstarted");
    let mut session = Session::start(other.start(Backend::Bwrap)).expect("starts");
    let mut run = session
        .command(&[OsString::from("/usr/bin/workroom-no-such-program")], NOW)
        .expect("a command");
    let status = run.command.stderr(Stdio::null()).status().expect("ends");
    assert_eq!(status.code(), Some(1));
    assert_eq!(
        session.outcome(&run, status),
        Outcome::Unrecorded(1),
        "bubblewrap could not start the program: nobody's exit code"
    );
    // Control: a program that runs and ends with 1 is recorded as the program's.
    let mut run = session.command(&sh("exit 1"), NOW).expect("a command");
    let status = run.command.status().expect("ends");
    assert_eq!(session.outcome(&run, status), Outcome::Program(1));
    session.discard().expect("discarded");
}

#[test]
fn a_session_with_no_fence_takes_no_part_of_a_fence() {
    let place = Place::new("none-parts");
    for part in ["relay", "login", "scope", "binds"] {
        let mut start = place.start(Backend::None);
        start.allowance = Some(allowance());
        start.now = NOW;
        match part {
            "relay" => start.relay = true,
            "login" => start.login_dir = Some(place.host()),
            "scope" => start.scope = Some(fence::bwrap::Scope::default()),
            _ => start.ro_binds = vec![("/opt".into(), "/opt".into())],
        }
        assert!(
            refusal(Session::start(start)).contains("a session that is not fenced has none"),
            "{part}"
        );
    }
    assert_eq!(
        std::fs::read_dir(place.session()).expect("listed").count(),
        0,
        "a refused start leaves nothing"
    );
}

#[test]
fn a_session_folder_that_is_not_private_or_not_empty_is_refused() {
    let place = Place::new("folder");
    std::fs::set_permissions(place.session(), std::fs::Permissions::from_mode(0o750))
        .expect("mode");
    assert!(refusal(Session::start(place.start(Backend::Bwrap))).contains("this user's alone"));
    std::fs::set_permissions(place.session(), std::fs::Permissions::from_mode(0o700))
        .expect("mode");
    std::fs::write(place.session().join("left-over"), "x").expect("a file");
    assert!(refusal(Session::start(place.start(Backend::Bwrap))).contains("must be empty"));
    std::fs::remove_file(place.session().join("left-over")).expect("removed");
    let link = place.base.join("link");
    std::os::unix::fs::symlink(place.session(), &link).expect("a link");
    let mut through = place.start(Backend::Bwrap);
    through.dir = link;
    assert!(refusal(Session::start(through)).contains("no link in its path"));
    let mut relative = place.start(Backend::Bwrap);
    relative.fence_bin = PathBuf::from("workroom-fence");
    assert!(refusal(Session::start(relative)).contains("absolute path"));
    let mut by_name = place.start(Backend::Bwrap);
    by_name.dir = PathBuf::from("session");
    assert!(refusal(Session::start(by_name))
        .contains("the session folder must be named by an absolute path"));
    // An absolute name with dots in it leads the kernel to the same folder here, and is not taken: the fence
    // program reads names by their text, and would refuse every command of such a session.
    for dotted in [
        "session/../session",
        "./session",
        "session/.",
        "session/",
        "session//",
    ] {
        let mut untidy = place.start(Backend::Bwrap);
        untidy.dir = place.base.join(dotted);
        assert!(
            refusal(Session::start(untidy))
                .contains("the session folder must be named by an absolute path with no"),
            "{dotted}"
        );
    }
    let mut bare_bwrap = place.start(Backend::Bwrap);
    bare_bwrap.bwrap = Some(PathBuf::from("bwrap"));
    assert!(
        refusal(Session::start(bare_bwrap)).contains("must be named by an absolute path"),
        "a bubblewrap named without a folder is not looked for on PATH"
    );
    // A bubblewrap named inside the session's own folder, which holds the work copy, could be the agent's file.
    let mut agents_own = place.start(Backend::Bwrap);
    agents_own.bwrap = Some(place.session().join("work/bwrap"));
    assert!(
        refusal(Session::start(agents_own)).contains("where the fenced program can write"),
        "a bubblewrap inside the session's folder is not asked anything"
    );
    // So could a fence program named inside the login folder, which a fenced program of an earlier session
    // could write: the session would run it on this machine for every command.
    let login = place.base.join("login");
    std::fs::create_dir(&login).expect("a folder");
    std::fs::set_permissions(&login, std::fs::Permissions::from_mode(0o700)).expect("mode");
    std::fs::copy(FENCE, login.join("workroom-fence")).expect("a copy of the fence program");
    let mut fence_inside = place.start(Backend::Bwrap);
    fence_inside.login_dir = Some(login.clone());
    fence_inside.fence_bin = login.join("workroom-fence");
    let said = refusal(Session::start(fence_inside));
    assert!(
        said.contains("the fence program lies inside")
            && said.contains("where the fenced program can write"),
        "{said}"
    );
    let mut no_bwrap = place.start(Backend::Bwrap);
    no_bwrap.bwrap = Some(PathBuf::from("/nonexistent/bwrap"));
    assert!(
        Session::start(no_bwrap).is_err(),
        "a bubblewrap that is not there is found at the start"
    );
    assert_eq!(
        std::fs::read_dir(place.session()).expect("listed").count(),
        0,
        "a refused start leaves nothing"
    );
    // Control: the same folder, private and empty, is taken.
    Session::start(place.start(Backend::Bwrap)).expect("starts");
}

#[test]
fn a_bubblewrap_left_in_the_login_folder_is_not_run_to_be_asked() {
    // A file that is there, at its real path inside the login folder (a fenced program of an earlier session
    // could have left it), and that leaves a mark when it is run. Named as the bubblewrap it is refused at the
    // start and leaves no mark, however the login folder is named: by its tidy name the file is inside it; a name through a folder that is not there, or a relative one, is not
    // taken at all. From the session's folder, where the fence
    // program is started, the relative name is the login folder; from this test's working directory it is not, and judged from
    // here the file would be run.
    let place = Place::new("login-bwrap");
    let login = place.base.join("login");
    std::fs::create_dir(&login).expect("a folder");
    std::fs::set_permissions(&login, std::fs::Permissions::from_mode(0o700)).expect("mode");
    let mark = place.base.join("ran");
    let left = login.join("bwrap");
    let marks_then_real = format!(
        "echo ran > {}\nexec /usr/bin/bwrap \"$@\"\n",
        mark.display()
    );
    script(&left, &marks_then_real);
    let untidy = "the login folder must be named by an absolute path with no";
    for (named, words) in [
        (login.clone(), "where the fenced program can write"),
        (PathBuf::from("../login"), untidy),
        (place.base.join("missing/../login"), untidy),
        (place.base.join("login/"), untidy),
    ] {
        let mut start = place.start(Backend::Bwrap);
        start.login_dir = Some(named.clone());
        start.bwrap = Some(left.clone());
        let said = refusal(Session::start(start));
        assert!(said.contains(words), "{}: {said}", named.display());
        assert!(
            !mark.exists(),
            "the login folder's file was run, with the folder named {}",
            named.display()
        );
    }
    assert_eq!(
        std::fs::read_dir(place.session()).expect("listed").count(),
        0,
        "a refused start leaves nothing"
    );
    // Control: the same file outside the login folder is asked, answers as the real bubblewrap, and leaves
    // its mark.
    let apart = place.base.join("bwrap-apart");
    script(&apart, &marks_then_real);
    let mut start = place.start(Backend::Bwrap);
    start.login_dir = Some(login.clone());
    start.bwrap = Some(apart);
    Session::start(start).expect("starts");
    assert!(mark.exists(), "the control was not run");
}

#[test]
fn outside_a_fence_only_with_a_dated_allowance() {
    let place = Place::new("none");
    let why = refusal(Session::start(place.start(Backend::None)));
    assert!(
        why.contains("needs a dated allowance") && why.contains("there is none"),
        "{why}"
    );
    let mut ended = place.start(Backend::None);
    ended.allowance = Some(allowance());
    ended.now = NOW + 2 * 86_400;
    assert!(refusal(Session::start(ended)).contains("ended on 2026-12-04"));
    let mut other_agent = place.start(Backend::None);
    other_agent.allowance = Some(Allowance {
        agent: "someone-else".into(),
        ..allowance()
    });
    other_agent.now = NOW;
    assert!(refusal(Session::start(other_agent)).contains("is for \"someone-else\""));
    assert_eq!(
        std::fs::read_dir(place.session()).expect("listed").count(),
        0,
        "a refused start leaves nothing"
    );
    // Setting a variable changes nothing: the rule reads what it is handed and no more.
    std::env::set_var("WORKROOM_ALLOW_UNFENCED", "1");
    assert!(Session::start(place.start(Backend::None)).is_err());

    let mut allowed = place.start(Backend::None);
    allowed.allowance = Some(allowance());
    allowed.now = NOW;
    let mut session = Session::start(allowed).expect("starts with the allowance");
    let said = session.describe().expect("describes");
    assert_eq!(said.label, "not fenced");
    assert!(
        said.lines
            .iter()
            .any(|l| l.contains("allowed until 2026-12-04")),
        "{:?}",
        said.lines
    );
    session.hand_in(&place.host()).expect("handed in");
    std::env::set_var("WORKROOM_TEST_OF_THE_CALLER", "not-for-the-child");
    let mut run = session
        .command(
            &sh("pwd; echo ${WORKROOM_TEST_OF_THE_CALLER:-unset}; echo made > made.txt; exit 3"),
            NOW,
        )
        .expect("a command");
    let out = run.command.output().expect("runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(
        text,
        format!("{}\nunset\n", session.work_copy().display()),
        "it starts in the work copy with the allowed-list environment"
    );
    assert_eq!(session.outcome(&run, out.status), Outcome::Program(3));
    // The allowance is read at every start of the agent, not only at the session's: its last second still
    // starts, and once it has ended this session starts nothing more.
    session
        .command(&sh("true"), NOW + 86_400)
        .expect("the last second of the allowance");
    let late = refusal(
        session
            .command(&sh("echo late > late.txt"), NOW + 86_400 + 1)
            .map(|_| ()),
    );
    assert!(
        late.contains("needs a dated allowance") && late.contains("ended on 2026-12-04"),
        "{late}"
    );
    let receipt = session.take_back().expect("taken back");
    assert_eq!(receipt.report().written, ["made.txt"]);
    assert_eq!(receipt.list_behind(), None);
    session.discard().expect("discarded");
}

#[test]
fn discarding_a_session_takes_away_what_an_agent_made_hard_to_remove() {
    cases::discarding_takes_away_a_work_copy_made_hard_to_remove(&NoFence);
    cases::discarding_takes_away_a_work_copy_made_hard_to_remove(&Bwrap);
}

#[test]
fn a_scope_is_stopped_with_the_session() {
    use std::io::BufRead;
    let place = Place::new("scope");
    let mut start = place.start(Backend::Bwrap);
    start.scope = Some(fence::bwrap::Scope {
        memory_max: "256M".into(),
        tasks_max: 64,
        ..Default::default()
    });
    let mut session = Session::start(start).expect("starts");
    let mut run = session
        .command(&sh("echo started; sleep 300"), NOW)
        .expect("a command");
    let unit = run.unit().expect("a scope was asked for").to_string();
    assert!(
        unit.starts_with("workroom-s-") && unit.ends_with("-1.scope"),
        "{unit}"
    );
    let mut child = run
        .command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns");
    let mut first = String::new();
    std::io::BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut first)
        .expect("a line");
    let mut err = String::new();
    if first != "started\n" {
        let _ = child
            .stderr
            .take()
            .expect("stderr")
            .read_to_string(&mut err);
    }
    assert_eq!(
        first, "started\n",
        "the program runs in its scope; stderr: {err}"
    );
    // Stop: the scope is ended, and with it the program; the caller's child is collected within seconds.
    let stopped = session.stop();
    let mut ended = None;
    for _ in 0..100 {
        ended = child.try_wait().expect("asked");
        if ended.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if ended.is_none() {
        // Leave nothing running whatever the result.
        let _ = std::process::Command::new("/usr/bin/systemctl")
            .args(["--user", "stop", &unit])
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }
    assert_eq!(
        stopped,
        std::slice::from_ref(&unit),
        "the scope that ran is named as stopped"
    );
    let status = ended.expect("the program ended when its scope was stopped");
    // The stop is systemd's: it ends every process of the scope with a signal, the launcher among them, so the
    // command's ending is a signal's and not a code the program chose.
    let outcome = session.outcome(&run, status);
    assert!(
        matches!(outcome, Outcome::Killed(_)),
        "a stopped scope ends the command by a signal: {outcome:?}"
    );
    let active = std::process::Command::new("/usr/bin/systemctl")
        .args(["--user", "is-active", &unit])
        .output()
        .expect("asked");
    assert_ne!(String::from_utf8_lossy(&active.stdout).trim(), "active");
    assert!(
        session.stop().is_empty(),
        "a second stop finds nothing left"
    );
    session.discard().expect("discarded");
}

#[test]
fn the_report_names_what_else_the_program_sees_and_the_program_sees_it() {
    let place = Place::new("sees");
    let (login, shared) = (place.base.join("login"), place.base.join("shared"));
    for dir in [&login, &shared] {
        std::fs::create_dir(dir).expect("a folder");
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).expect("mode");
    }
    std::fs::write(shared.join("note.txt"), "shared\n").expect("a file");
    let mut start = place.start(Backend::Bwrap);
    start.login_dir = Some(login.clone());
    start.ro_binds = vec![(shared.display().to_string(), "/opt/shared".to_string())];
    start.node_bin = Some(PathBuf::from("/usr/bin/true"));
    let mut session = Session::start(start).expect("starts");
    let said = session.describe().expect("describes");
    let also: Vec<&str> = said
        .lines
        .iter()
        .filter(|l| l.starts_with("also sees: "))
        .map(String::as_str)
        .collect();
    assert_eq!(
        also,
        [
            format!("also sees: its login folder {} (writable)", login.display()),
            format!("also sees: {} at /opt/shared (read-only)", shared.display()),
            "also sees: the node program /usr/bin/true at /usr/local/bin/node (read-only)"
                .to_string(),
        ],
        "every line: {:?}",
        said.lines
    );
    // And each of the three lines is true of a program started in this session.
    let script = format!(
        "cat /opt/shared/note.txt && echo in > {}/made.txt && /usr/local/bin/node && echo all-three",
        login.display()
    );
    let mut run = session.command(&sh(&script), NOW).expect("a command");
    let out = run.command.output().expect("runs");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "shared\nall-three\n",
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(login.join("made.txt")).expect("written through the fence"),
        "in\n"
    );
    session.discard().expect("discarded");
    // A session that adds nothing says nothing of the kind.
    let bare = Place::new("sees-nothing-more");
    let plain = Session::start(bare.start(Backend::Bwrap)).expect("starts");
    let said = plain.describe().expect("describes");
    assert!(
        !said.lines.iter().any(|l| l.starts_with("also sees")),
        "{:?}",
        said.lines
    );
}

#[test]
fn a_list_that_could_not_be_written_after_a_copy_is_said_on_the_receipt() {
    let place = Place::new("list-behind");
    let mut session = Session::start(place.start(Backend::Bwrap)).expect("starts");
    session.hand_in(&place.host()).expect("handed in");
    std::fs::write(session.work_copy().join("new.txt"), "from the agent\n").expect("a file");
    // The session's folder takes no new file, so the list cannot be replaced. The copy needs nothing there.
    let mode = |m| {
        std::fs::set_permissions(place.session(), std::fs::Permissions::from_mode(m)).expect("mode")
    };
    mode(0o500);
    let taken = session.take_back();
    mode(0o700);
    let receipt = taken.expect("the copy itself is done");
    assert_eq!(receipt.report().written, ["new.txt"]);
    assert_eq!(
        std::fs::read_to_string(place.host().join("new.txt")).expect("on the host"),
        "from the agent\n"
    );
    let why = receipt
        .list_behind()
        .expect("the list is one copy behind and the receipt says so");
    assert!(!why.is_empty());
    // One copy behind loses nothing on the host: the next copy writes nothing over what is there.
    let again = session.take_back().expect("taken back");
    assert!(
        again.report().written.is_empty() && again.report().removed.is_empty(),
        "{:?}",
        again.report()
    );
    assert_eq!(again.list_behind(), None);
    assert_eq!(
        std::fs::read_to_string(place.host().join("new.txt")).expect("on the host"),
        "from the agent\n"
    );
    session.discard().expect("discarded");
}

#[test]
fn a_relay_folder_is_reserved_and_a_missing_relay_is_the_fences_refusal() {
    let place = Place::new("relay");
    let mut start = place.start(Backend::Bwrap);
    start.relay = true;
    let mut session = Session::start(start).expect("starts");
    let sock = session
        .sock_dir()
        .expect("a folder for the relay's socket")
        .to_path_buf();
    assert_eq!(sock, place.session().join("sock"));
    assert_eq!(
        std::fs::metadata(&sock).expect("made").permissions().mode() & 0o777,
        0o700
    );
    let said = session.describe().expect("describes");
    assert!(
        said.lines
            .iter()
            .any(|l| l == "network: only through the relay socket of this session"),
        "{:?}",
        said.lines
    );
    // No relay was started there, so there is no socket to bind: the fence refuses, the program does not run.
    let mut run = session
        .command(&sh("echo ran > ran.txt"), NOW)
        .expect("a command");
    let status = run.command.stderr(Stdio::null()).status().expect("ends");
    assert!(matches!(session.outcome(&run, status), Outcome::Fence(_)));
    assert!(!session.work_copy().join("ran.txt").exists());
    // A bridge without a relay is refused at the start.
    let other = Place::new("relay-bridge");
    let mut bridge = other.start(Backend::Bwrap);
    bridge.socat_bridge = true;
    assert!(refusal(Session::start(bridge)).contains("needs a relay"));
}
