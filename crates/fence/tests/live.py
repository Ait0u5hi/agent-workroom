#!/usr/bin/env python3
"""Live checks of the process fence. Each starts `workroom-fence run`
for real (small, short fenced programs; no network; nothing listens but the two unix sockets of the launch
check, in folders of this suite's own) and judges from the host side.

  status     the status file tells the fenced program's exit code from the fence's own (a program that ends with
             70 against a refusal, which also ends with 70), and records a wrong call
  handles    no descriptor of the fence (the /etc pipes, the folder handles, the status file) reaches the program,
             and neither does one the caller left open (through a folder handle a fenced program could walk
             a folder of this machine). Control: without `workroom-fence` in between, the handle does show the folder
  swap       the work copy is swapped for a link to another folder AFTER the fence checked it and BEFORE
             bubblewrap starts. The fenced program must see the original folder. Control: the same swap with a
             bubblewrap that has no --bind-fd, where the fence binds by path and the other folder is seen
  no-fence   a bubblewrap that fails, is missing, or is too old never leads to the command running unfenced:
             the command's marker file is not made. Control: with the real bubblewrap the marker is made
  path       the bubblewrap is /usr/bin/bwrap whatever PATH says: a `bwrap` planted first on PATH is not run
  place      a bubblewrap inside the work copy or the login folder is refused and is not run, however the
             folder is named
  launch     the launcher is started in the folder the rules checked, by that folder's tidied name: with a work
             copy named through a folder that is not there it can be started at all, and a relay socket is bound
             from the checked folder, not from where the name as written leads the kernel
  layout     a login folder inside the work copy is refused and nothing starts
  read-only  a work copy asked read-only (`--work-read-only`) is read by the fenced program and cannot be changed
             by it. Control: without the option the same folder is written.
  userns     what `workroom-fence describe` says about nested user namespaces is what a fenced program finds.
             On a bubblewrap without --disable-userns the namespace can be made: reported as a KNOWN GAP

The swap and no-fence checks need something to act between the fence's check and bubblewrap's start. Nothing in
the product pauses for a test: the request names a stand-in `--bwrap` (a small shell script made here) that does
the swap, or fails, and then runs the real /usr/bin/bwrap.

usage: live.py FENCE-PROGRAM      exit 1 if a check fails (a known gap does not fail it; it is counted and named)
"""
import json, os, pathlib, shutil, socket, subprocess, sys, tempfile

REAL_BWRAP = "/usr/bin/bwrap"
results = []


def check(ok, text):
    results.append(bool(ok)); print(("  PASS  " if ok else "  FAIL  ") + text)


def script(path, body):
    path.write_text("#!/bin/sh\n" + body); path.chmod(0o755); return str(path)


def run(binary, opts, cmd, env=None, timeout=30):
    return subprocess.run([binary, "run"] + opts + ["--"] + cmd, capture_output=True, text=True, timeout=timeout, env=env)


def records(path):
    return [json.loads(line) for line in pathlib.Path(path).read_text().splitlines() if line.strip()]


def main():
    if len(sys.argv) != 2:
        print("usage: live.py FENCE-PROGRAM", file=sys.stderr); return 2
    binary = str(pathlib.Path(sys.argv[1]).resolve()); gaps = []
    # Under /var/tmp: a unix socket's path may hold at most 107 bytes, and the fence puts an empty /tmp of its own.
    base = pathlib.Path(tempfile.mkdtemp(prefix="workroom-live-", dir="/var/tmp")).resolve()
    try:
        work = base / "work"; work.mkdir(); (work / "marker").write_text("original\n")
        other = base / "other"; other.mkdir(); (other / "marker").write_text("OTHER\n")
        W = ["--work-copy", str(work)]

        def fresh_status(name):
            p = base / name; p.write_text(""); return p

        # --- status
        st = fresh_status("st1")
        r = run(binary, W + ["--status-file", str(st)], ["/bin/sh", "-c", "exit 7"])
        rec = records(st)
        check(r.returncode == 7 and [x for x in rec if "exit-code" in x] == [{"exit-code": 7}] and any("child-pid" in x for x in rec) and not any("workroom-fence" in x for x in rec),
              f"status: a fenced program that ends with 7: exit {r.returncode}, records {[sorted(x)[0] for x in rec]}")
        st = fresh_status("st2")
        r = run(binary, W + ["--status-file", str(st)], ["/bin/sh", "-c", "exit 70"])
        rec = records(st)
        own70 = r.returncode == 70 and {"exit-code": 70} in rec and not any("workroom-fence" in x for x in rec)
        st = fresh_status("st3")
        # /etc is a real folder of another user's that holds no bubblewrap (a work copy that held the named
        # bubblewrap, as /usr does, is refused for that first).
        r2 = run(binary, ["--work-copy", "/etc", "--status-file", str(st)], ["/bin/true"])
        rec2 = records(st)
        ref70 = r2.returncode == 70 and len(rec2) == 1 and rec2[0].get("workroom-fence") == "refused" and rec2[0].get("exit-code") == 70 and "owned by uid" in rec2[0].get("reason", "")
        check(own70 and ref70, f"status: a program's own exit 70 and a refusal (also 70) are told apart by the file: program -> {rec[-1] if rec else None}; refusal -> {{'workroom-fence': {rec2[0].get('workroom-fence') if rec2 else None!r}}}")
        st = fresh_status("st4")
        r = run(binary, W + ["--status-file", str(st), "--nonsense"], ["/bin/true"])
        rec = records(st)
        check(r.returncode == 2 and len(rec) == 1 and rec[0].get("workroom-fence") == "called-wrongly", f"status: a wrong call is recorded too: exit {r.returncode}, {rec[0].get('workroom-fence') if rec else None!r}")
        r = run(binary, W + ["--status-file", str(base / "not-made")], ["/bin/sh", "-c", "echo ran > ran-1"])
        check(r.returncode == 70 and not (base / "not-made").exists() and not (work / "ran-1").exists() and "status file" in r.stderr,
              f"status: a status file that is not there is a refusal, it is not made, and nothing starts: exit {r.returncode}")
        (base / "st-link").symlink_to(fresh_status("st5"))
        r = run(binary, W + ["--status-file", str(base / "st-link")], ["/bin/sh", "-c", "echo ran > ran-2"])
        check(r.returncode == 70 and not (work / "ran-2").exists(), f"status: a status file that is a link is a refusal: exit {r.returncode}")

        # --- the close of inherited descriptors can fail. The fence runs inside an outer bubblewrap whose /proc
        # is empty, so /proc/self/fd cannot be listed; it is given a stand-in bubblewrap (its help text read here
        # beforehand) that would leave a marker if it were started. The fence must refuse with the listing's words
        # and start nothing. Control: the same request with /proc in place starts the stand-in.
        cl = base / "close"; (cl / "work").mkdir(parents=True)
        (cl / "help.txt").write_text(subprocess.run([REAL_BWRAP, "--help"], capture_output=True, text=True).stdout)
        standin = script(cl / "bwrap", f'if [ "$1" = "--help" ] || [ "$1" = "--version" ]; then cat {cl}/help.txt; exit 0; fi\n'
                                       f'echo ran > {cl}/work/ran-standin\n')
        inner = [binary, "run", "--work-copy", str(cl / "work"), "--bwrap", standin, "--", "/bin/true"]
        r = subprocess.run([REAL_BWRAP, "--ro-bind", "/", "/", "--dev", "/dev", "--tmpfs", "/proc", "--bind", str(cl), str(cl), "--"] + inner,
                           capture_output=True, text=True, timeout=30)
        refused_close = r.returncode == 70 and "the open descriptors could not be listed" in r.stderr and not (cl / "work" / "ran-standin").exists()
        c = subprocess.run(inner, capture_output=True, text=True, timeout=30)
        control = c.returncode == 0 and (cl / "work" / "ran-standin").exists()
        check(refused_close and control,
              f"close: when the open descriptors cannot be listed the fence refuses and starts nothing (exit {r.returncode}: "
              f"{r.stderr.strip()[-90:]!r}; control with /proc: exit {c.returncode}, stand-in ran {control})")

        # --- handles
        login = base / "login"; login.mkdir()
        st = fresh_status("st6")
        r = run(binary, W + ["--login-dir", str(login), "--status-file", str(st)], ["/bin/sh", "-c", "ls /proc/self/fd | tr '\\n' ' '"])
        fds = r.stdout.split()
        check(r.returncode == 0 and fds == ["0", "1", "2", "3"], f"handles: the fenced program has descriptors 0 1 2 and the one `ls` opens, nothing of the fence's: {fds}")
        # A folder handle the caller left open across exec (here: on the folder above the work copy)
        left = os.open(str(base), os.O_RDONLY | os.O_DIRECTORY)
        seen = subprocess.run([binary, "run"] + W + ["--", "/bin/sh", "-c", f"ls /proc/self/fd | tr '\\n' ' '; echo; ls /proc/self/fd/{left}/ 2>/dev/null | tr '\\n' ' '"],
                              pass_fds=(left,), capture_output=True, text=True, timeout=30)
        os.close(left)
        inside = seen.stdout.split("\n")
        check(seen.returncode == 0 and inside[0].split() == ["0", "1", "2", "3"] and "other" not in seen.stdout,
              f"handles: a folder handle the caller left open does not reach the fenced program: descriptors inside {inside[0].split()}, the folder's names seen through it: {inside[1].split() if len(inside) > 1 else []}")
        ctl = subprocess.run(["/bin/sh", "-c", f"ls /proc/self/fd/{left}/ | tr '\\n' ' '"], pass_fds=(left := os.open(str(base), os.O_RDONLY | os.O_DIRECTORY),), capture_output=True, text=True)
        os.close(left)
        check("other" in ctl.stdout.split(), "handles, control: with no fence command in between, the same handle shows the folder's names (so the check above can fail)")
        on_folder = os.open(str(base), os.O_RDONLY | os.O_DIRECTORY)
        r = subprocess.run([binary, "run"] + W + ["--", "/bin/sh", "-c", "echo ran > ran-stdin; ls /proc/self/fd/0/ | tr '\\n' ' '"],
                           stdin=on_folder, capture_output=True, text=True, timeout=30)
        os.close(on_folder)
        check(r.returncode == 70 and "open on a folder" in r.stderr and not (work / "ran-stdin").exists() and "other" not in r.stdout.split(),
              f"handles: a folder on standard input is refused and nothing starts (the three standard streams are the only descriptors passed on unchecked): exit {r.returncode}")

        # --- a bubblewrap the fenced program could have written
        script(work / "bwrap", f'echo agents-bwrap-ran > "{base}/agents-bwrap-ran"\nexec /usr/bin/bwrap "$@"\n')
        (base / "elsewhere").mkdir(); os.symlink(work / "bwrap", base / "elsewhere" / "bwrap")
        tries = [run(binary, W + ["--bwrap", str(where)], ["/bin/sh", "-c", "echo ran > ran-agents-bwrap"]) for where in (work / "bwrap", base / "elsewhere" / "bwrap")]
        check(all(r.returncode == 70 and "where the fenced program can write" in r.stderr for r in tries)
              and not (base / "agents-bwrap-ran").exists() and not (work / "ran-agents-bwrap").exists(),
              f"place: a bubblewrap inside the work copy, named there or through a link from elsewhere, is refused and is not run even to be asked what it offers (exit {[r.returncode for r in tries]})")
        (work / "bwrap").unlink()
        # The same with the folder named through a folder that is not there. Tidied by text, as the fence tidies a
        # folder's name, that is the work copy (or the login folder); to the kernel the name leads nowhere, and a
        # rule that judged the name as written would let the file through. Marks of its own, so that this line is not decided by
        # the one above.
        for folder in (work, login):
            script(folder / "bwrap", f'echo agents-bwrap-ran > "{base}/agents-bwrap-ran-untidy"\nexec /usr/bin/bwrap "$@"\n')
        tries = [run(binary, ["--work-copy", f"{base}/missing/../work", "--bwrap", str(work / "bwrap")], ["/bin/sh", "-c", "echo ran > ran-agents-bwrap-untidy"]),
                 run(binary, W + ["--login-dir", f"{base}/missing/../login", "--bwrap", str(login / "bwrap")], ["/bin/sh", "-c", "echo ran > ran-agents-bwrap-untidy"])]
        check(all(r.returncode == 70 and "where the fenced program can write" in r.stderr for r in tries)
              and not (base / "agents-bwrap-ran-untidy").exists() and not (work / "ran-agents-bwrap-untidy").exists(),
              f"place: a bubblewrap inside a folder named through a folder that is not there (the work copy, then the login folder) is refused and is not run (exit {[r.returncode for r in tries]})")
        (work / "bwrap").unlink(); (login / "bwrap").unlink()
        # --- launch
        # The launcher is started in a folder named by its tidied text. With a work copy named through a folder
        # that is not there, the name as written is no folder to the kernel, and the launcher could not be
        # started in it. (What the program prints is where bubblewrap put it, not where the launcher was.)
        r = run(binary, ["--work-copy", f"{base}/missing/../work"], ["/bin/sh", "-c", "pwd; cat marker"])
        check(r.returncode == 0 and r.stdout.split() == [str(work), "original"],
              f"launch: with a work copy named through a folder that is not there the launcher can be started, and the program is in the folder the tidied name gives (exit {r.returncode}, inside: {r.stdout.split()})")
        # Where the launcher's folder decides something: the relay's socket is named to bubblewrap by a relative
        # path. `x` is a link, so `x/../socks` is `socks` by its text (the folder the rules check) and
        # `decoy/socks` to the kernel. A listener in each; the fenced program connects to the one socket it has.
        socks, decoy = base / "socks", base / "decoy"
        socks.mkdir(mode=0o700); (decoy / "sub").mkdir(parents=True); (decoy / "socks").mkdir(mode=0o700)
        (base / "x").symlink_to(decoy / "sub")
        listeners = {}
        for tag, folder in (("checked", socks), ("decoy", decoy / "socks")):
            listeners[tag] = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            listeners[tag].bind(str(folder / "relay.sock")); listeners[tag].listen(2); listeners[tag].setblocking(False)
        connect = "import socket; s = socket.socket(socket.AF_UNIX); s.connect('/run/workroom/relay.sock'); s.send(b'x')"
        r = run(binary, W + ["--sock-dir", f"{base}/x/../socks", "--relay-sock-name", "relay.sock"], ["/usr/bin/python3", "-I", "-c", connect])
        heard = []
        for tag, listener in listeners.items():
            try:
                listener.accept()[0].close(); heard.append(tag)
            except BlockingIOError:
                pass
            listener.close()
        check(r.returncode == 0 and heard == ["checked"],
              f"launch: with a relay folder whose name leads the kernel elsewhere than its text, the socket the fenced program gets is the one in the folder the rules checked (exit {r.returncode}, heard by: {heard})")

        # --- path
        planted = base / "bin"; planted.mkdir()
        script(planted / "bwrap", f'echo planted-bwrap-ran > "{base}/planted-ran"\nwhile [ "$1" != "/bin/sh" ] && [ $# -gt 0 ]; do shift; done\nexec "$@"\n')
        r = run(binary, W, ["/bin/sh", "-c", "id -un"], env=dict(os.environ, PATH=f"{planted}:{os.environ.get('PATH', '')}"))
        check(r.returncode == 0 and r.stdout.strip() == "agent" and not (base / "planted-ran").exists(),
              f"path: a `bwrap` planted first on PATH is not run (inside the fence the user is {r.stdout.strip()!r})")
        on_path = dict(os.environ, PATH=f"{planted}:{os.environ.get('PATH', '')}")
        r = run(binary, W + ["--bwrap", "bwrap"], ["/bin/sh", "-c", "echo ran > ran-bare"], env=on_path)
        d = subprocess.run([binary, "describe", "--bwrap", "bwrap"], capture_output=True, text=True, timeout=30, env=on_path)
        check(r.returncode == 70 and d.returncode == 70 and "absolute path" in r.stderr and "absolute path" in d.stderr
              and not (base / "planted-ran").exists() and not (work / "ran-bare").exists(),
              f"path: a bubblewrap named without a folder is refused by `run` and by `describe` (exit {r.returncode}, {d.returncode}), and the one planted on PATH is not run even to be asked what it offers")

        # --- node (the one the request names, or none)
        script(planted / "node", 'echo planted-node\n')
        r = run(binary, W, ["/bin/sh", "-c", "test -e /usr/local/bin/node && echo THERE || echo none"], env=on_path)
        unnamed = r.returncode == 0 and r.stdout.strip() == "none"
        named_node = script(base / "node-named", 'echo the-named-node\n')
        r = run(binary, W + ["--node-bin", named_node], ["/usr/local/bin/node"], env=on_path)
        check(unnamed and r.returncode == 0 and r.stdout.strip() == "the-named-node",
              f"node: with no node named none is shown inside, whatever `node` is first on PATH; a named one is shown at /usr/local/bin/node and runs ({r.stdout.strip()!r})")
        script(work / "node", 'echo agent-node\n'); (base / "node-link").symlink_to(named_node)
        refused = []
        for bad in ("node", str(work / "node"), str(base / "node-link"), str(base / "no-such-node")):
            r = run(binary, W + ["--node-bin", bad], ["/bin/sh", "-c", "echo ran > ran-node"])
            refused.append(r.returncode == 70 and "the node program" in r.stderr)
        (work / "node").unlink()
        check(all(refused) and not (work / "ran-node").exists(),
              f"node: a node named by a bare name, one inside the work copy, one behind a link and one that is not there are each refused and nothing starts: {refused}")

        # --- swap
        def swapper(name, help_filter):
            return script(base / name,
                          f'if [ "$1" = "--help" ] || [ "$1" = "--version" ]; then {REAL_BWRAP} "$@" 2>&1{help_filter}; exit 0; fi\n'
                          f'/usr/bin/mv "{work}" "{work}.moved" && /usr/bin/ln -s "{other}" "{work}"\n'
                          f'exec {REAL_BWRAP} "$@"\n')

        def unswap():
            if work.is_symlink(): work.unlink()
            if (base / "work.moved").exists(): (base / "work.moved").rename(work)

        r = run(binary, W + ["--bwrap", swapper("bwrap-swap", "")], ["/bin/cat", "marker"])
        swapped = work.is_symlink(); unswap()
        check(swapped and r.returncode == 0 and r.stdout == "original\n", f"swap: the folder was swapped after the check, and the fenced program still got the original: {r.stdout.strip()!r} (exit {r.returncode})")
        r = run(binary, W + ["--bwrap", swapper("bwrap-swap-old", " | /usr/bin/grep -v -e --bind-fd")], ["/bin/cat", "marker"])
        swapped = work.is_symlink(); unswap()
        check(swapped and r.stdout == "OTHER\n", f"swap, control: a bubblewrap with no --bind-fd binds by path and the other folder is what is seen: {r.stdout.strip()!r} (so the check above can fail)")
        check((work / "marker").read_text() == "original\n" and not work.is_symlink(), "swap: the folders are back as they were")

        # --- no-fence
        def marked(tag):          # a marker of its own for each case: one case that runs must not fail the others
            return ["/bin/sh", "-c", f"echo ran > ran-{tag}"]
        failing = script(base / "bwrap-fails", f'if [ "$1" = "--help" ]; then exec {REAL_BWRAP} --help; fi\necho "bwrap: No permissions to create new namespace (stand-in)" >&2\nexit 1\n')
        st = fresh_status("st7")
        r = run(binary, W + ["--bwrap", failing, "--status-file", str(st)], marked("a"))
        rec = records(st)
        check(r.returncode == 1 and not (work / "ran-a").exists() and not any("exit-code" in x for x in rec) and "No permissions" in r.stderr,
              f"no-fence: a bubblewrap that cannot build the fence: exit {r.returncode}, the command did not run, no exit-code record, its message is passed on")
        st = fresh_status("st8")
        r = run(binary, W + ["--bwrap", "/nonexistent/bwrap", "--status-file", str(st)], marked("b"))
        rec = records(st)
        check(r.returncode == 70 and not (work / "ran-b").exists() and rec and rec[0].get("workroom-fence") == "refused" and "cannot be run" in r.stderr and "nothing was started" in r.stderr,
              f"no-fence: a bubblewrap that is not there: exit {r.returncode}, refused in words, the command did not run")
        old = script(base / "bwrap-old", f'{REAL_BWRAP} --help 2>&1 | /usr/bin/grep -v -e --clearenv\n')
        r = run(binary, W + ["--bwrap", old], marked("c"))
        check(r.returncode == 70 and not (work / "ran-c").exists() and "does not offer --clearenv" in r.stderr, f"no-fence: a bubblewrap too old for the profile: exit {r.returncode}, refused naming what is missing")
        notbwrap = script(base / "not-bwrap", 'echo "hello"\n')
        r = run(binary, W + ["--bwrap", notbwrap], marked("d"))
        check(r.returncode == 70 and not (work / "ran-d").exists(), f"no-fence: a program that is not bubblewrap: exit {r.returncode}, refused")
        r = run(binary, W, marked("ctl"))
        made = (work / "ran-ctl").exists()
        check(r.returncode == 0 and made, "no-fence, control: with the real bubblewrap the same command runs and its marker is made (so its absence above means something)")

        # --- layout
        (work / "login-inside").mkdir()
        r = run(binary, W + ["--login-dir", str(work / "login-inside")], ["/bin/sh", "-c", "echo ran > ran-3"])
        check(r.returncode == 70 and "inside one another" in r.stderr and not (work / "ran-3").exists(), f"layout: a login folder inside the work copy is refused and nothing starts: exit {r.returncode}")
        (work / "login-link").symlink_to(other)
        r = run(binary, W + ["--login-dir", str(work / "login-link")], ["/bin/sh", "-c", "echo ran > ran-4"])
        check(r.returncode == 70 and not (work / "ran-4").exists() and not (other / "ran-4").exists(), f"layout: a link planted where a login folder is asked for is refused: exit {r.returncode}")

        # --- read-only: a work copy asked read-only is read by the fenced program and cannot be changed by it: not a
        # file in it, not a new one, not a removal, not its permission bits. The control is the same program with
        # the option left out.
        ro = base / "ro"; ro.mkdir(); (ro / "marker").write_text("original\n"); (ro / "sub").mkdir()
        tries = "cat marker; echo changed > marker; echo new > added; echo new > sub/added; rm marker; chmod 777 .; mkdir made; ls"
        r = run(binary, ["--work-copy", str(ro), "--work-read-only"], ["/bin/sh", "-c", tries])
        kept = sorted(x.name for x in ro.iterdir()) == ["marker", "sub"] and (ro / "marker").read_text() == "original\n" and not any((ro / "sub").iterdir())
        c = run(binary, ["--work-copy", str(ro)], ["/bin/sh", "-c", "echo new > added; ls"])
        check(kept and r.stdout.split() == ["original", "marker", "sub"] and "Read-only file system" in r.stderr and c.returncode == 0 and (ro / "added").exists(),
              f"read-only: a work copy asked read-only is read and not changed by the fenced program (inside: {r.stdout.split()}); without the option the same folder is written (control: {'written' if (ro / 'added').exists() else 'not written'})")

        # --- userns
        said = subprocess.run([binary, "describe"], capture_output=True, text=True).stdout
        line = next((l for l in said.splitlines() if "user namespaces" in l), "")
        kept = ": yes" in line
        r = run(binary, W, ["/usr/bin/unshare", "-U", "/bin/true"])
        made = r.returncode == 0
        check(line != "" and kept != made, f"userns: describe says the program is kept from making user namespaces: {'yes' if kept else 'no'}; a fenced program trying it: {'made one' if made else 'was refused'}")
        if made:
            gaps.append("a fenced program can make a user namespace of its own on this bubblewrap (no --disable-userns)")
    finally:
        shutil.rmtree(base, ignore_errors=True)
    bad = results.count(False)
    for g in gaps: print("  GAP   " + g)
    print(f"bwrap live: {len(results) - bad} of {len(results)} checks hold; {bad} fail; {len(gaps)} known gap(s) on this bubblewrap")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
