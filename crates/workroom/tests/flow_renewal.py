"""The flow check's `renewal` part, in a Workroom of its own: `flow.py WORKROOM --only renewal` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, idle, new_repo, record_of, says, Workroom


def renewal(base, others):
    """Claude Code's sign-in, renewed by another of the person's sessions while a turn runs, reaches the agent."""
    try:
        login = base / "claude-sign-in.json"
        login.write_text("first sign-in\n")
        home, repo = base / "h-renew", new_repo(base / "repo-renew")
        h = Workroom(home, {"WORKROOM_AGENT_LOGIN_FILE": str(login)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})
        t = h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "Renewed", "prompt": "signinwait 15 renewed\nwritenow ok.txt ok"})["id"]
        h.ok("POST", f"/api/tasks/{t}/start")
        h.wait(t, lambda v: any(e["kind"] == "note" and e["data"]["text"].startswith("Agent started") for e in v["events"]))
        time.sleep(1.5)
        # Renewed as programs write it: a new file put in the old one's place.
        (base / "claude-sign-in.new").write_text("renewed sign-in\n")
        os.replace(base / "claude-sign-in.new", login)
        v = h.wait(t, idle)
        check("sign-in read: renewed sign-in" in says(v) and [x["state"] for x in v["turns"]] == ["done"]
              and record_of(h, t, "agent.sign_in_renewed"),
              "a sign-in renewed elsewhere during a turn is shown to the agent in the same turn, and the turn goes on", str(says(v))[-300:])
        shown = home / "sign-in"
        check(not any(p.is_file() for p in shown.rglob("*")) and login.read_text() == "renewed sign-in\n",
              "after the turn no name of the sign-in is left in Workroom's folder, and the person's file is as they left it")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the sign-in renewal checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
