"""The flow check's `hermes_flow` part, in a Workroom of its own: `flow.py WORKROOM --only hermes_flow` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, shutil
from flowlib import answer_all, check, FAKE_ACP, ModelServer, new_repo, says, Workroom


def stand_in_hermes(me):
    """A Hermes Agent install laid out as its installer lays one out, in the home folder `me`: its code at
    ~/.hermes/hermes-agent (the stand-in ACP agent, behind a stand-in of Hermes' start-up), the Python environment its
    package manager records in ~/.hermes/installs/KEY/facts.json, a `.env` and an `auth.json` beside them as Hermes
    keeps keys there, and the launchers in the shape Hermes 1.0.4 writes them. Returns the launcher."""
    import hashlib, shlex
    data = me / ".hermes"
    root = data / "hermes-agent"
    (root / "pm").mkdir(parents=True)
    (root / "hermes_cli").mkdir()
    shutil.copy(FAKE_ACP, root / "fake_acp.py")
    # Hermes' start-up, as a sandbox launcher runs it: it says what it was given, on its standard error.
    (root / "hermes_bootstrap.py").write_text(
        "import os, sys\nsys.stderr.write('stand-in hermes start-up: state %s\\n' % os.environ.get('HERMES_INSTALL_STATE_DIR', 'none'))\n")
    (root / "hermes_cli" / "__init__.py").write_text("")
    (root / "hermes_cli" / "main.py").write_text(
        "import json, os, runpy, sys\n"
        "os.environ['STAND_IN_HERMES_ARGV'] = json.dumps(sys.orig_argv)\n"
        "if sys.argv[1:] != ['acp']:\n    sys.exit('the stand-in Hermes runs only as `acp`, not %r' % (sys.argv[1:],))\n"
        "sys.argv = [sys.argv[0], 'acp']\n"
        "runpy.run_path(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'fake_acp.py'), run_name='__main__')\n")
    real = root.resolve()
    key = hashlib.sha256(str(real).encode()).hexdigest()[:16]
    env = data / "installs" / key / "environments" / "e1" / "venv"
    (env / "bin").mkdir(parents=True)
    (env / "bin" / "python").symlink_to("/usr/bin/python3")
    (env / "pyvenv.cfg").write_text("home = /usr/bin\ninclude-system-site-packages = false\n")
    (data / "installs" / key / "facts.json").write_text(json.dumps({"packages": {"venv": {"environment": str(env)}}, "schema": 1}))
    (data / ".env").write_text("SOME_PROVIDER_API_KEY=not-a-real-key\n")
    (data / "auth.json").write_text("{}\n")
    script = f"import os, re, sys\nos.environ.pop('PYTHONHOME', None)\nsys.path.insert(0, {str(real)!r})\nimport hermes_bootstrap\n"
    # As Hermes 1.0.4 lays them out: the launcher on PATH hands on to the one in the code folder, which starts Python.
    inner = root / ".hermes" / "bin" / "hermes"
    inner.parent.mkdir(parents=True)
    inner.write_text(f"#!/bin/sh\nexec {shlex.join(['/usr/bin/python3', '-I', '-c', script])} \"$@\"\n")
    inner.chmod(0o755)
    launcher = me / ".local" / "bin" / "hermes"
    launcher.parent.mkdir(parents=True)
    launcher.write_text(f"#!/bin/sh\nexec {shlex.join([str(real / '.hermes' / 'bin' / 'hermes')])} \"$@\"\n")
    launcher.chmod(0o755)
    return launcher


def hermes_flow(base, others):
    """Hermes Agent as an account on a model server of the person's own, with a stand-in install: it is found from its
    launcher, its install's own folders are shown at their own paths and nothing else of ~/.hermes, it is started on its
    environment's Python as a sandbox launcher, and its settings for the task come from a folder it cannot write."""
    server = ModelServer()
    try:
        me = base / "hermes-home"
        launcher = stand_in_hermes(me)
        data = me / ".hermes"
        home, repo, cfg = base / "h-hermes", new_repo(base / "repo-hermes"), base / "hermes-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        url = f"http://127.0.0.1:{server.port}"
        status, said = h.call("POST", "/api/accounts", {"id": "hq", "kind": "hermes", "program": str(launcher)})
        check(status == 400 and "needs base_url and model" in said.get("error", ""),
              "an account of Hermes Agent without a model server of the person's own is refused", str(said))
        status, said = h.call("POST", "/api/settings", {"key": "agent.kinds", "value": "hermes"})
        check(status == 400 and "named by an account" in said.get("error", ""), "Hermes Agent cannot be offered by its bare kind", str(said))
        h.ok("POST", "/api/accounts", {"id": "hq", "kind": "hermes", "label": "Hermes here", "program": str(launcher),
                                       "base_url": url, "model": "stand-in-qwen", "context_tokens": 65536})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "hq"})
        c = h.ok("GET", "/api/consent")
        h.ok("POST", "/api/consent", {"hash": c["hash"]})
        prompt = "\n".join(["argv", "env HOME", "env HERMES_HOME", "env HERMES_MANAGED_DIR", "env HERMES_INSTALL_STATE_DIR",
                            "env PYTHONDONTWRITEBYTECODE", "env STAND_IN_HERMES_ARGV", f"exists {data / '.env'}", f"exists {data / 'auth.json'}",
                            f"exists {data / 'hermes-agent' / 'fake_acp.py'}", "exists /etc/hermes/config.yaml",
                            "bash cat /etc/hermes/config.yaml; touch /etc/hermes/config.yaml && echo wrote-managed || echo managed-is-read-only",
                            "write hello.txt hi"])
        t = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Hermes", "prompt": prompt, "kind": "hq"})["id"]
        h.ok("POST", f"/api/tasks/{t}/start")
        v = answer_all(h, t)
        said = "\n".join(says(v))
        sid = v["sessions"][0]["id"]
        login = home / "login" / f"s{sid}"
        argv = json.loads(next((x for x in said.splitlines() if x.startswith("STAND_IN_HERMES_ARGV=")), "=[]").split("=", 1)[1])
        ran = "\n".join(e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result")
        check("turn 1 of this conversation" in said and f"HERMES_HOME={login / '.hermes'}" in said and "HERMES_MANAGED_DIR=/etc/hermes" in said
              and f"HERMES_INSTALL_STATE_DIR={login / '.hermes-install-state'}" in said and "PYTHONDONTWRITEBYTECODE=1" in said,
              "Hermes runs in the sandbox with its own folder in the session's, its managed settings at /etc/hermes, and a state folder of its own",
              said[:900])
        python = str(next((data / "installs").glob("*/environments/e1/venv/bin/python")))
        check(len(argv) == 5 and argv[0] == python and argv[1:3] == ["-I", "-c"] and "import hermes_bootstrap" in argv[3]
              and "hermes_cli.main" in argv[3] and argv[4] == "acp",
              "it is started on its environment's Python with Hermes' own start-up and `acp`, not by the launcher", str(argv)[:400])
        check(f"exists: {data / '.env'} no" in said and f"exists: {data / 'auth.json'} no" in said
              and f"exists: {data / 'hermes-agent' / 'fake_acp.py'} yes" in said,
              "its install's code is shown, and its keys and sign-ins in ~/.hermes are not", said[-900:])
        check('base_url: "http://127.0.0.1:8080/v1"' in ran and 'default: "stand-in-qwen"' in ran and "context_length: 65536" in ran
              and "mode: manual" in ran and "managed-is-read-only" in ran and url not in ran,
              "its managed settings point it at the sandbox's own address for the server, pin asking, and cannot be written by it",
              ran[-900:])
        wt = pathlib.Path(v["task"]["worktree"])
        check((wt / "hello.txt").read_text() == "hi\n" and any(e["kind"] == "answer" and e["data"]["tool"] == "acp:edit" for e in v["events"]),
              "its request to edit is asked about and the work comes back", str([e["data"] for e in v["events"] if e["kind"] == "answer"])[:400])
        managed = home / "hermes" / f"s{sid}" / "config.yaml"
        check(managed.is_file() and oct(managed.parent.stat().st_mode & 0o777) == "0o700",
              "the managed settings are written in Workroom's data folder, for this user alone")
        # The agent's own folder is the agent's to write. Links it leaves there, in place of the folders Workroom
        # cleans and makes before each turn, lead to a folder of the person's: they are removed, not followed, so
        # the person's keys there stay and the folder keeps its mode.
        victim = me / "victim"
        victim.mkdir()
        for name in [".env", "auth.json", "config.yaml"]:
            (victim / name).write_text("the person's own\n")
        victim.chmod(0o755)
        plant = (f'bash mv "$HERMES_HOME" "$HOME/hermes-moved"; ln -s {victim} "$HERMES_HOME"; '
                 f'rm -rf "$HERMES_INSTALL_STATE_DIR"; ln -s {victim} "$HERMES_INSTALL_STATE_DIR"; echo planted')
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": plant})
        answer_all(h, t)
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "write again.txt twice"})
        v = answer_all(h, t)
        check(all((victim / name).is_file() for name in [".env", "auth.json", "config.yaml"])
              and oct(victim.stat().st_mode & 0o777) == "0o755"
              and not (login / ".hermes").is_symlink(),
              "links the agent leaves in its own folder are removed before the next turn, and nothing is removed or changed where they lead",
              str(sorted(p.name for p in victim.iterdir())) + " " + oct(victim.stat().st_mode & 0o777))
    finally:
        server.close()
