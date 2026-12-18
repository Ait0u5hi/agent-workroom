"""`workroom service`, for real: installed as a systemd user service, judged from outside, then taken out.

    python3 tests/install/service_live.py target/debug/workroom

It needs this user's systemd manager. Without one it says NOT RUN and passes, unless WORKROOM_SERVICE_TEST=required
(as CI sets it). The service has a name of its own, a data folder, a settings file and a port of their own, so a
Workroom service this user already has is never touched."""
import os
import pathlib
import shutil
import socket
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parents[2]
FAKE = ROOT / "crates" / "workroom" / "tests" / "fake_claude.py"


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def manager_answers():
    if not os.environ.get("XDG_RUNTIME_DIR") or not shutil.which("systemctl"):
        return False
    r = subprocess.run(["systemctl", "--user", "is-system-running"], capture_output=True, text=True, timeout=15)
    return r.stdout.strip() in ("running", "degraded", "starting")


def main():
    program = pathlib.Path(sys.argv[1]).resolve()
    if not manager_answers():
        print("service_live: NOT RUN, there is no systemd user manager here")
        if os.environ.get("WORKROOM_SERVICE_TEST") == "required":
            print("service_live: it is required here (WORKROOM_SERVICE_TEST=required)", file=sys.stderr)
            return 1
        return 0
    name = f"workroom-test-{os.getpid()}"
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="workroom-service-"))
    port = free_port()
    env = dict(
        os.environ,
        WORKROOM_HOME=str(tmp / "data"),
        WORKROOM_CONFIG=str(tmp / "config.toml"),
        WORKROOM_PORT=str(port),
        WORKROOM_AGENT_PROGRAM=str(FAKE),
        WORKROOM_AGENT_LOGIN_FILE="none",
        WORKROOM_AGENT_EGRESS="",
    )
    unit_file = pathlib.Path(os.environ.get("XDG_CONFIG_HOME") or pathlib.Path.home() / ".config") / "systemd" / "user" / f"{name}.service"
    failures = []

    def run(*words, ok=True):
        r = subprocess.run([str(program), "service", *words, "--name", name], env=env, capture_output=True, text=True, timeout=90)
        if ok is not None and (r.returncode == 0) != ok:
            failures.append(f"service {' '.join(words)} ended with {r.returncode}:\n{r.stdout}{r.stderr}")
        return r

    def main_pid():
        r = subprocess.run(["systemctl", "--user", "show", "-p", "MainPID", "--value", f"{name}.service"], capture_output=True, text=True)
        return r.stdout.strip()

    def page_answers():
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return True
        except OSError:
            return False

    try:
        dry = run("install", "--dry-run")
        if f"Environment=\"WORKROOM_PORT={port}\"" not in dry.stdout or unit_file.exists():
            failures.append(f"a dry run shows the unit and writes nothing:\n{dry.stdout}")
        # Listening on the network with no page password: the one-time link would go to the journal, so it refuses.
        bare = subprocess.run([str(program), "service", "install", "--name", name], env=dict(env, WORKROOM_HOST="0.0.0.0"),
                              capture_output=True, text=True, timeout=90)
        if bare.returncode == 0 or "no page password yet" not in bare.stderr or unit_file.exists():
            failures.append(f"install on 0.0.0.0 with no password is refused:\n{bare.stdout}{bare.stderr}")
        r = run("install")
        text = unit_file.read_text() if unit_file.exists() else ""
        if f"ExecStart=\"{program}\" start" not in text or f"Environment=\"WORKROOM_HOME={tmp / 'data'}\"" not in text:
            failures.append(f"the unit runs this program with the settings it was installed with:\n{text}")
        if f"runs as the service {name}.service, at http://127.0.0.1:{port}/" not in r.stdout:
            failures.append(f"install says where the page is:\n{r.stdout}{r.stderr}")
        if "cargo target folder" not in r.stdout:
            failures.append(f"install of a cargo build says the next build replaces it:\n{r.stdout}")
        status = run("status")
        if "active, enabled" not in status.stdout or f"127.0.0.1:{port}" not in status.stdout:
            failures.append(f"status says it runs, and where:\n{status.stdout}")
        # A crash: systemd starts it again by itself.
        before = main_pid()
        os.kill(int(before), 9)
        deadline = time.time() + 20
        while time.time() < deadline and not (main_pid() not in ("", "0", before) and page_answers()):
            time.sleep(0.3)
        if main_pid() in ("", "0", before) or not page_answers():
            failures.append(f"after a kill the service did not come back (pid was {before}, is {main_pid()})")
        # Installed again, it keeps the same unit and restarts.
        again = run("install")
        if "Kept" not in again.stdout:
            failures.append(f"installed again with nothing changed, the unit file is kept:\n{again.stdout}")
        run("stop")
        stopped = run("status", ok=False)
        if "inactive" not in stopped.stdout or "nothing answers" not in stopped.stdout:
            failures.append(f"status of a stopped service:\n{stopped.stdout}")
        run("uninstall")
        if unit_file.exists():
            failures.append("uninstall leaves the unit file")
        if not (tmp / "data").is_dir():
            failures.append("uninstall took the data folder")
        gone = run("status", ok=False)
        if "There is no service" not in gone.stdout:
            failures.append(f"status after uninstall:\n{gone.stdout}")
    finally:
        subprocess.run(["systemctl", "--user", "disable", "--now", f"{name}.service"], capture_output=True)
        unit_file.unlink(missing_ok=True)
        subprocess.run(["systemctl", "--user", "daemon-reload"], capture_output=True)
        subprocess.run(["systemctl", "--user", "reset-failed", f"{name}.service"], capture_output=True)
        shutil.rmtree(tmp, ignore_errors=True)
    for f in failures:
        print(f"service_live: FAIL {f}", file=sys.stderr)
    if not failures:
        print("service_live: install, status, a crash and its restart, install again, stop, uninstall: all as said")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
