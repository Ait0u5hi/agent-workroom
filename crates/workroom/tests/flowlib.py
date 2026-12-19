"""What every part of the flow check (flow.py) shares: the check count and check(), the Workroom under test,
git and process helpers, the stand-ins' paths, and every other name more than one part uses. The count lives
here alone: a part calls check(); flow.py adds the counts of the parts it runs beside it to flowlib.checks."""
import json, os, pathlib, re, signal, subprocess, sys, time, urllib.request, urllib.error

WORKROOM = str(pathlib.Path(sys.argv[1]).resolve())
FAKE = str(pathlib.Path(__file__).resolve().parent / "fake_claude.py")
# Workroom's own server, as the stand-ins say it: every agent but a quick chat's is given it (`messages`).
OWN_SERVER = "workroom (http http://127.0.0.1:8081/.workroom/mcp)"
FAKE_ACP = str(pathlib.Path(__file__).resolve().parent / "fake_acp.py")


checks, failed = 0, []


def check(ok, what, detail=""):
    global checks
    checks += 1
    print(("ok     " if ok else "FAILED ") + what + (f"  [{detail}]" if detail and not ok else ""), flush=True)
    if not ok:
        failed.append(what)
    return ok


# The version of "Before you start" this program shows, as a script that accepts it must name it.
CONSENT = "8"


class Workroom:
    def __init__(self, home, extra_env=None, accept=True):
        self.home, self.proc, self.url, self.accept = home, None, None, accept
        self.env = {k: v for k, v in os.environ.items() if k in ("PATH", "HOME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "LANG")}
        # A settings file of the person who runs the checks is not read: each run names one that is not there.
        # Commands that only read (ls, cat, echo) ask here, as every command did before that rule: the checks below run
        # such commands to see what a request does. part32 checks the rule's default.
        self.env.update(WORKROOM_AGENT_PROGRAM=FAKE, WORKROOM_AGENT_LOGIN_FILE="none", WORKROOM_AGENT_EGRESS="",
                        WORKROOM_RULES_READ_COMMANDS="ask", WORKROOM_CONFIG=str(pathlib.Path(home).parent / "no-settings.toml"))
        self.env.update(extra_env or {})

    def start(self):
        # "Before you start" is read and accepted as a person would in a terminal, for the settings of this start.
        if self.accept:
            subprocess.run([WORKROOM, "consent", "accept", CONSENT, "--home", str(self.home)], env=self.env, check=True,
                           capture_output=True, text=True)
        self.proc = subprocess.Popen([WORKROOM, "start", "--home", str(self.home), "--port", "0"], env=self.env,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        line = self.proc.stdout.readline()
        if "is at http://127.0.0.1:" not in line:
            raise SystemExit(f"workroom start did not come up: {line!r} {self.proc.stdout.read()!r}")
        self.url = line.split(" is at ")[1].strip().rstrip("/")
        return self

    def call(self, method, path, body=None, headers=None):
        data = None if method == "GET" else json.dumps(body or {}).encode()
        h = {"content-type": "application/json"} if method != "GET" else {}
        h.update(headers or {})
        req = urllib.request.Request(self.url + path, data=data, method=method, headers=h)
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return r.status, json.loads(r.read() or b"{}")
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read() or b"{}")

    def ok(self, method, path, body=None):
        status, data = self.call(method, path, body)
        if status != 200:
            raise AssertionError(f"{method} {path} gave {status}: {data}")
        return data

    def task(self, tid):
        return self.ok("GET", f"/api/tasks/{tid}")

    def new_task(self, project, prompt=None, start=False, **more):
        """Make a task on `project` (its id, or the project as the API gives it) as New task does, and give its id.
        `more` goes into the request as it is (title, mode, kind, workflow, step...); `start` starts its agent after."""
        pid = project["id"] if isinstance(project, dict) else project
        body = {"project_id": pid, **({} if prompt is None else {"prompt": prompt}), **more}
        tid = self.ok("POST", "/api/tasks", body)["id"]
        if start:
            self.ok("POST", f"/api/tasks/{tid}/start")
        return tid

    def prompt(self, tid, text, secs=20, **more):
        """Send a message to a task as its reply box does. A task with a workflow can look at rest a moment before the
        workflow has taken its turn's end up; the server then answers 409 "acting on it now", and a person waits and
        sends again. So does this, for that answer only."""
        end = time.time() + secs
        while True:
            status, said = self.call("POST", f"/api/tasks/{tid}/prompt", {"text": text, **more})
            if status == 200:
                return said
            if not (status == 409 and "acting on it now" in said.get("error", "")) or time.time() > end:
                raise AssertionError(f"POST /api/tasks/{tid}/prompt gave {status}: {said}")
            time.sleep(0.2)

    def finish(self, tid, **more):
        """Finish (merge) a task as the page does: naming the commit its diff shows. Returns (status, answer)."""
        return self.call("POST", f"/api/tasks/{tid}/merge", {"head": self.ok("GET", f"/api/tasks/{tid}/diff")["head"], **more})

    def wait(self, tid, want, secs=40):
        """Wait until `want(view)` holds; return the view."""
        end = time.time() + secs
        view = None
        while time.time() < end:
            view = self.task(tid)
            if want(view):
                return view
            time.sleep(0.1)
        raise AssertionError(f"timed out on task {tid}: state={view['task']['state']} note={view['task']['note']!r} "
                             f"pending={len(view['permissions'])} last={[(e['kind'], e['data']) for e in view['events'][-4:]]}")

    def entries(self, action=None, task=None, prefix=None, limit=100000):
        """The record's entries, oldest first: all of them, or a task's (`task`), of one action (`action`) or of the
        actions whose names start with `prefix`. The API gives the newest 500 unless asked for more, which would drop
        older entries without a word, so this asks for `limit`."""
        query = f"?limit={limit}" + (f"&task={task}" if task is not None else "")
        return [e for e in self.ok("GET", "/api/record" + query)["entries"]
                if (action is None or e["action"] == action) and (prefix is None or e["action"].startswith(prefix))]

    def acted(self, task, name):
        """The record's `workflow.action` entries of a task for one action of its workflow (start_agent, run_command...)."""
        return [e for e in self.entries("workflow.action", task=task) if e["detail"]["action"] == name]

    def kill(self, sig=signal.SIGKILL):
        self.proc.send_signal(sig)
        self.proc.wait(timeout=10)


def git(cwd, *args):
    return subprocess.run(["git", "-C", str(cwd), *args], capture_output=True, text=True, check=True,
                          env={"PATH": "/usr/bin:/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null",
                               "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid", "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid"}).stdout


def processes_of(home, server=None):
    """Every process on this machine whose command line names this run's home folder (its fences and agents),
    but for the Workroom that serves it, when one is named."""
    found = []
    # The home folder as a whole name: one run's home ("h2") must not match another's that starts with it ("h25").
    named = re.compile(re.escape(str(home)) + r"(?=[/\s=:\0]|$)")
    for d in pathlib.Path("/proc").iterdir():
        if not d.name.isdigit() or int(d.name) in (os.getpid(), server and server.proc.pid):
            continue
        try:
            cmd = (d / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
        except OSError:
            continue
        # The agent inside a fence does not have the home folder in its command line (it is started as
        # /opt/workroom/agent/...), but its environment names its settings folder under the home.
        try:
            env = (d / "environ").read_bytes().decode(errors="replace")
        except OSError:
            env = ""
        if named.search(cmd) or named.search(env):
            found.append((int(d.name), cmd[:160]))
    return found


def says(view):
    return [e["data"].get("text", "") for e in view["events"] if e["kind"] == "say"]


def idle(view):
    return view["task"]["state"] == "idle"


def rested(view):
    """The task's workflow is doing nothing on it: no list of actions, no command, no turn it started."""
    return not view["workflow"]["busy"] and view["task"]["state"] != "working"


def report(base):
    print(f"flow: {checks - len(failed)} of {checks} checks held" + ("" if not failed else f"; FAILED: {failed}"))
    return 1 if failed else 0


def new_repo(path):
    path.mkdir()
    git(path, "init", "-q", "-b", "main")
    (path / "README.md").write_text("# throwaway\n")
    git(path, "add", "-A"); git(path, "commit", "-q", "-m", "first")
    return path


def record_of(h, task, action):
    return [e["detail"] for e in h.entries(action, task=task)]


def until(fn, what, secs=40, every=0.2):
    """Ask `fn()` until it gives something true, and return that; after `secs` seconds fail as Workroom.wait does,
    naming `what` and the last answer."""
    end = time.time() + secs
    got = None
    while time.time() < end:
        got = fn()
        if got:
            return got
        time.sleep(every)
    raise AssertionError(f"timed out waiting for {what}: last {str(got)[:300]}")


def answer_all(h, tid, decision="allow"):
    """Answer every request of a task until it is at rest; return the view."""
    end = time.time() + 60
    while time.time() < end:
        v = h.task(tid)
        if v["permissions"]:
            h.call("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": decision})
        elif idle(v):
            return v
        time.sleep(0.05)
    raise AssertionError(f"task {tid} did not come to rest")


def step_yaml(id, name, category, **more):
    """One step of a workflow file, for the checks below."""
    lines = [f"  - id: {id}", f"    name: {name}", f"    category: {category}"]
    for key, value in more.items():
        if key == "on":
            lines.append("    on:")
            for trigger, actions in value.items():
                lines += [f"      {trigger}:"] + [f"        - {action}" for action in actions]
        elif key == "outcomes":
            lines.append("    outcomes:")
            lines += [f"      {word}: {to}" for word, to in value.items()]
        else:
            lines.append(f"    {key}: {json.dumps(value) if isinstance(value, bool) else value}")
    return "\n".join(lines) + "\n"


def workflow_yaml(id, start, *steps):
    return f"schema: 1\nid: {id}\nname: {id}\nstart: {start}\n\nsteps:\n" + "\n".join(steps)


class ModelServer:
    """A stand-in for a model server of the person's own that speaks Anthropic's Messages API over plain HTTP, as
    llama.cpp's server does: `GET /v1/models` and `POST /v1/messages`. It calls no model, and keeps what it was asked.
    `GET /props` says whether its model reads pictures, as llama.cpp's does, once `vision` is set (True or False);
    those asks are kept apart, in `props_asked`."""
    def __init__(self):
        import http.server, threading
        asked = self.asked = []
        props = self.props_asked = []
        me = self
        self.vision = None

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def answer(self):
                body = self.rfile.read(int(self.headers.get("content-length") or 0))
                sent = json.loads(body) if body else {}
                if self.command == "GET" and self.path.split("?")[0] == "/props":
                    props.append(self.path)
                    out = None if me.vision is None else {"model_alias": "stand-in-qwen", "modalities": {"vision": me.vision, "audio": False}}
                    data = json.dumps(out or {"error": {"code": 404, "message": "File Not Found"}}).encode()
                    self.send_response(200 if out else 404)
                    self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                asked.append({"method": self.command, "path": self.path, "headers": {k.lower(): v for k, v in self.headers.items()}, "model": sent.get("model")})
                if self.command == "GET" and self.path == "/v1/models":
                    out = {"data": [{"id": "stand-in-qwen", "type": "model"}], "has_more": False}
                elif self.command == "POST" and self.path.split("?")[0] == "/v1/messages":
                    out = {"id": "msg_stand_in", "type": "message", "role": "assistant", "model": sent.get("model"),
                           "content": [{"type": "text", "text": f"pong from {sent.get('model')}"}], "stop_reason": "end_turn",
                           "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}
                else:
                    out = None
                data = json.dumps(out or {"type": "error", "error": {"type": "not_found_error", "message": "no such path"}}).encode()
                self.send_response(200 if out else 404)
                self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                self.end_headers(); self.wfile.write(data)
            do_GET = do_POST = answer

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def close(self):
        self.httpd.shutdown(); self.httpd.server_close()
