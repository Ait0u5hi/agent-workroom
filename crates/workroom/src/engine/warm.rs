//! Agents kept ready between turns (`agent.warm_minutes`, off by default).
//!
//! Without it every turn starts the agent program afresh behind the session's fence and ends it after its answer:
//! Claude Code is started again with `--resume`, an ACP agent with `initialize` and `session/load`. That costs seconds
//! on every follow-up. With it, a turn that ended well leaves its program running in the session's sandbox, held
//! still: every process of the sandbox is stopped (`fence::pause`), so nothing in it runs, writes the work copy or
//! reaches the network while the work is brought out, checked for tokens and committed, or while it waits. The next
//! turn of the same session lets it go on and gives it the new message, with nothing started.
//!
//! A program is kept only for a turn that ended as a finished one would (an answer, no error, not stopped, nothing
//! waiting for the person), and only while nothing it was started with has changed. Its key ([`key_of`]) is every word
//! it was started with but the conversation it resumed, and the task's rules, model, thinking level and mode; a turn
//! whose key differs, or that is not in the conversation the program holds, ends it and starts a new one. The sandbox
//! it runs in is ended, and the program with it ([`Engine::drop_live`]), when its settings change, when the task's
//! branch moves by anything but the agent's own commit (`Update from main` among them), when the task is finished,
//! discarded or reopened, and at a restart. A kept program is ended after `agent.warm_minutes` unused, when the turn
//! that kept it failed after all (its work could not be brought out or committed), and when more than [`MOST_KEPT`]
//! are kept (the one unused longest).

use super::*;
use std::sync::mpsc;
use std::time::Instant;

/// The most programs kept ready at once; keeping one more ends the one kept longest ago.
pub(super) const MOST_KEPT: usize = 4;
/// How long a program's processes are given to stop before it is ended instead of kept.
const HOLD_WAIT: Duration = Duration::from_secs(3);

/// What the program's output thread hands the turn that reads it.
pub(super) enum Out {
    Line(Vec<u8>),
    /// A line longer than [`MAX_LINE`]: nothing more is read.
    TooLong,
    /// The output ended.
    End,
}

/// A started agent program: its input, its output as lines, what it wrote last on its error output, and how to ask
/// the fence how it ended. It lives as long as its output thread, which started it: the kernel ends the program when
/// that thread is gone (`set_parent_process_death_signal`), so a killed Workroom leaves nothing running.
pub(super) struct Program {
    pub stdin: Arc<Mutex<Option<ChildStdin>>>,
    pub child: Arc<Mutex<Child>>,
    pub unit: Option<String>,
    pub lines: mpsc::Receiver<Out>,
    pub tail: Arc<Mutex<String>>,
    pub errors: Option<std::thread::JoinHandle<()>>,
    pub run: fence::session::Run,
}

/// Start `run` (its streams and process settings already set) on a thread of its own, which reads its output into
/// [`Program::lines`] and lives until the program has ended.
pub(super) fn start(run: fence::session::Run) -> Result<Program, String> {
    type Started = Result<
        (
            fence::session::Run,
            Option<ChildStdin>,
            Option<std::process::ChildStderr>,
            Arc<Mutex<Child>>,
        ),
        String,
    >;
    let (started_tx, started_rx) = mpsc::sync_channel::<Started>(1);
    let (lines_tx, lines) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("agent-program".into())
        .spawn(move || {
            let mut run = run;
            let mut child = match run.command.spawn() {
                Ok(child) => child,
                Err(e) => {
                    let _ = started_tx.send(Err(e.to_string()));
                    return;
                }
            };
            let (stdin, stdout, stderr) =
                (child.stdin.take(), child.stdout.take(), child.stderr.take());
            let child = Arc::new(Mutex::new(child));
            let _ = started_tx.send(Ok((run, stdin, stderr, child.clone())));
            if let Some(stdout) = stdout {
                let mut reader = BufReader::new(stdout);
                let mut buf = Vec::new();
                loop {
                    match read_line(&mut reader, &mut buf, MAX_LINE) {
                        Line::End => break,
                        Line::TooLong => {
                            let _ = lines_tx.send(Out::TooLong);
                            break;
                        }
                        Line::Read => {
                            if lines_tx.send(Out::Line(std::mem::take(&mut buf))).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            let _ = lines_tx.send(Out::End);
            // This thread started the program: it stays until the program has ended, so that its end does not end
            // a program that still runs.
            while matches!(lock(&child).try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(200));
            }
        })
        .map_err(|e| format!("no thread for the agent program: {e}"))?;
    let (run, stdin, stderr, child) = match started_rx.recv() {
        Ok(Ok(started)) => started,
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            let _ = thread.join();
            return Err("the agent program's thread ended before it started".into());
        }
    };
    let unit = run.unit().map(|u| u.to_string());
    let tail = Arc::new(Mutex::new(String::new()));
    let tail2 = tail.clone();
    let errors = std::thread::spawn(move || {
        let Some(stderr) = stderr else { return };
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let mut t = lock(&tail2);
            t.push_str(&line);
            t.push('\n');
            if t.len() > 6000 {
                let mut cut = t.len() - 4000;
                while !t.is_char_boundary(cut) {
                    cut += 1;
                }
                t.drain(..cut);
            }
        }
    });
    Ok(Program {
        stdin: Arc::new(Mutex::new(stdin)),
        child,
        unit,
        lines,
        tail,
        errors: Some(errors),
        run,
    })
}

/// A program kept ready after its turn, held still.
pub(super) struct Kept {
    pub program: Program,
    /// What it was started with ([`key_of`]).
    pub key: String,
    /// The agent's conversation it holds.
    pub conversation: String,
    /// Where an ACP agent's conversation stands, which the next turn goes on from.
    pub acp: Option<acp::AcpKept>,
    pub since: Instant,
    /// Which keeping this is, for the timer that ends it: one taken by a turn and kept again is another.
    pub id: u64,
}

static KEPT_IDS: AtomicI64 = AtomicI64::new(1);

/// What a program was started with, as far as it decides what the program does: every word of its command line but
/// the conversation it resumed, which [`Kept::conversation`] holds; the task's rules, model, thinking level and mode;
/// and its kind. Two turns with the same key may go on in one program.
pub(super) fn key_of(argv: &[OsString], ctx: &TurnCtx) -> String {
    let mut words = Vec::new();
    let mut skip = false;
    for word in argv {
        if skip {
            skip = false;
            continue;
        }
        if word == "--resume" {
            skip = true;
            continue;
        }
        words.push(word.to_string_lossy().into_owned());
    }
    format!(
        "{:?}\n{:?}\nmodel {:?} effort {:?} mode {:?}\n{:?}",
        words, ctx.rules, ctx.model, ctx.effort, ctx.mode, ctx.kind
    )
}

/// The process the program was started as.
fn root_of(program: &Program) -> u32 {
    lock(&program.child).id()
}

/// End a kept program, and its scope when it has one. Its processes are held still: a kill ends them all the same.
pub(super) fn end(kept: Kept) {
    end_program(&kept.program.child);
    if let Some(unit) = &kept.program.unit {
        kill_unit(unit);
        forget_unit(unit);
    }
}

/// End the program `live` keeps, if any.
pub(super) fn end_kept(live: &Live) {
    let kept = lock(&live.warm).take();
    if let Some(kept) = kept {
        end(kept);
    }
}

/// Hold the program still and keep it in `live` for the next turn. Gives back the program when it could not be held,
/// for the turn to end it as it ends any other.
pub(super) fn keep(
    live: &Arc<Live>,
    program: Program,
    key: String,
    conversation: String,
    acp: Option<acp::AcpKept>,
    for_secs: u64,
) -> Result<u64, Box<(Program, String)>> {
    if let Err(why) = fence::pause::hold(root_of(&program), HOLD_WAIT) {
        return Err(Box::new((program, why)));
    }
    let id = KEPT_IDS.fetch_add(1, Ordering::SeqCst) as u64;
    let old = lock(&live.warm).replace(Kept {
        program,
        key,
        conversation,
        acp,
        since: Instant::now(),
        id,
    });
    if let Some(old) = old {
        end(old);
    }
    // Ended once it has waited so long unused. A turn that took it in the meantime and kept it again kept another.
    let live = live.clone();
    let _ = std::thread::Builder::new()
        .name("agent-kept".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(for_secs));
            let mut slot = lock(&live.warm);
            if slot.as_ref().is_some_and(|k| k.id == id) {
                let kept = slot.take();
                drop(slot);
                if let Some(kept) = kept {
                    end(kept);
                }
            }
        });
    Ok(id)
}

/// The program `live` keeps, let go again for a turn with `key` in `conversation`: `None` when none is kept, or the
/// one kept was started with something else, holds another conversation, speaks another protocol or has ended. Such a
/// one is ended here.
pub(super) fn take(live: &Live, key: &str, conversation: &str, acp: bool) -> Option<Kept> {
    let kept = lock(&live.warm).take()?;
    let alive = matches!(lock(&kept.program.child).try_wait(), Ok(None));
    if alive && kept.key == key && kept.conversation == conversation && kept.acp.is_some() == acp {
        fence::pause::release(root_of(&kept.program));
        return Some(kept);
    }
    end(kept);
    None
}

impl Engine {
    /// The key of this turn's program when it may be kept ready after the turn ([`key_of`]); `None` when programs
    /// are not kept (the setting is off) or the turn only reads the work (its sandbox ends with it).
    pub(super) fn warm_key(&self, ctx: &TurnCtx, argv: &[OsString]) -> Option<String> {
        (self.agents().warm_secs > 0 && !ctx.read_only).then(|| key_of(argv, ctx))
    }

    /// At most [`MOST_KEPT`] programs are kept: past that, the ones kept longest ago are ended.
    pub(super) fn warm_cap(&self) {
        let lives: Vec<Arc<Live>> = lock(&self.live).values().cloned().collect();
        let mut kept: Vec<(Instant, Arc<Live>)> = lives
            .into_iter()
            .filter_map(|l| {
                let since = lock(&l.warm).as_ref().map(|k| k.since)?;
                Some((since, l))
            })
            .collect();
        if kept.len() <= MOST_KEPT {
            return;
        }
        kept.sort_by_key(|(since, _)| *since);
        let over = kept.len() - MOST_KEPT;
        for (_, live) in kept.into_iter().take(over) {
            end_kept(&live);
        }
    }

    /// The program kept for this session, if any, is ended (its turn failed after all, say).
    pub(super) fn warm_end(&self, live: &Live) {
        end_kept(live);
    }
}

#[cfg(test)]
mod tests {
    use super::key_of;
    use std::ffi::OsString;

    #[test]
    fn a_programs_key_leaves_out_only_the_conversation_it_resumed() {
        let argv = |words: &[&str]| -> Vec<OsString> { words.iter().map(OsString::from).collect() };
        let ctx = crate::engine::TurnCtx::for_tests();
        let first = key_of(&argv(&["claude", "-p", "--model", "opus"]), &ctx);
        let resumed = key_of(
            &argv(&["claude", "-p", "--resume", "abc", "--model", "opus"]),
            &ctx,
        );
        assert_eq!(first, resumed);
        // Any other word, and the task's rules, model, thinking level or mode, makes another key.
        assert_ne!(
            first,
            key_of(&argv(&["claude", "-p", "--model", "sonnet"]), &ctx)
        );
        let mut planning = ctx.clone();
        planning.mode = "plan".into();
        assert_ne!(
            first,
            key_of(&argv(&["claude", "-p", "--model", "opus"]), &planning)
        );
        let mut stricter = ctx.clone();
        stricter.rules.edits = agent::rules::Answer::Deny;
        assert_ne!(
            first,
            key_of(&argv(&["claude", "-p", "--model", "opus"]), &stricter)
        );
        let mut effort = ctx;
        effort.effort = "high".into();
        assert_ne!(
            first,
            key_of(&argv(&["claude", "-p", "--model", "opus"]), &effort)
        );
    }
}
