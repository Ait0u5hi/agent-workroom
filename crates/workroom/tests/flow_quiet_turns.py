"""The flow check's `quiet_turns` part, in a Workroom of its own: `flow.py WORKROOM --only quiet_turns` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, idle, new_repo, Workroom


def quiet_turns(base, others):
    """A turn whose agent sends nothing for agent.quiet_minutes is ended and says why; time a request waits for the
    person does not count."""
    try:
        home, repo, cfg = base / "h-quiet", new_repo(base / "repo-quiet"), base / "quiet-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        status, said = h.call("POST", "/api/settings", {"key": "agent.quiet_minutes", "value": "soon"})
        check(status == 400 and "whole number of minutes" in said.get("error", ""), "a quiet limit that is not a number of minutes is refused", str(said))
        h.ok("POST", "/api/settings", {"key": "agent.quiet_minutes", "value": "1"})
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        # Silent for longer than a minute: ended, with why, and the task can go on.
        t = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Hangs", "prompt": "writenow before.txt kept\nsleep 150"})["id"]
        started = time.time()
        h.ok("POST", f"/api/tasks/{t}/start")
        v = h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] in ("failed", "done"), secs=140)
        took = time.time() - started
        turn = v["turns"][-1]
        check(turn["state"] == "failed" and "sent nothing for 1 minute" in turn["outcome"] and "agent.quiet_minutes" in turn["outcome"]
              and 55 < took < 120,
              "a turn whose agent sends nothing for agent.quiet_minutes is ended, and says why", f"{took:.0f}s {turn}"[:500])
        check((pathlib.Path(v["task"]["worktree"]) / "before.txt").exists(), "what it wrote before is kept")

        # Waiting for the person's answer longer than the limit: not ended.
        t2 = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Asks", "prompt": "write asked.txt yes\nsay done"})["id"]
        h.ok("POST", f"/api/tasks/{t2}/start")
        v = h.wait(t2, lambda v: v["permissions"])
        time.sleep(75)
        v = h.task(t2)
        check(v["task"]["state"] == "working" and v["permissions"], "a turn that waits for the person's answer is not ended by the quiet limit", v["task"]["state"])
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})
        v = h.wait(t2, idle)
        check([x["state"] for x in v["turns"]] == ["done"] and (pathlib.Path(v["task"]["worktree"]) / "asked.txt").exists(),
              "and once answered, it ends as it would have", str(v["turns"])[:300])
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the quiet limit checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
