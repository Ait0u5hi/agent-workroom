"""The flow check's `org_edges` part, in a Workroom of its own: `flow.py WORKROOM --only org_edges` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, new_repo, step_yaml, workflow_yaml, WORKROOM, Workroom


def org_edges(base, others):
    """A project, its organization and the workflow it names stay in step: a project does not go to an organization
    that lacks the workflow its new tasks get."""
    try:
        cfg = base / "oe-settings" / "config.toml"
        root = cfg.parent
        root.mkdir(parents=True)
        h = Workroom(base / "h-oe", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        repo = new_repo(base / "repo-oe")
        pa = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        config = lambda *words: subprocess.run([WORKROOM, "config", "project", str(repo.resolve()), *words], env=h.env, capture_output=True, text=True)
        triage = workflow_yaml("triage", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done"))
        h.ok("POST", "/api/orgs/default/workflows", {"text": triage})
        h.ok("POST", "/api/orgs", {"id": "desk", "name": "Desk"})
        h.ok("POST", f"/api/projects/{pa}/workflow", {"workflow": "triage"})
        settings_before = cfg.read_text()
        status, said = h.call("POST", f"/api/projects/{pa}/org", {"org": "desk"})
        by_hand = config("set", "org", "desk")
        check(status == 409 and 'names the workflow "triage"' in said.get("error", "") and by_hand.returncode != 0
              and 'names the workflow "triage"' in by_hand.stderr and cfg.read_text() == settings_before
              and h.call("POST", "/api/tasks", {"project_id": pa, "title": "Still", "prompt": "x"})[0] == 200,
              "a project that names a workflow is not put in an organization that has none of that id, from the page or the command line",
              f"{status} {said} {by_hand.stderr}")
        h.ok("POST", "/api/orgs/desk/workflows", {"text": triage})
        h.ok("POST", f"/api/projects/{pa}/org", {"org": "desk"})
        t = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Moved", "prompt": "x"})
        h.ok("POST", "/api/orgs/default/workflows/triage/remove")
        back = config("unset", "org")
        check((t["org"], t["workflow"]) == ("desk", "triage") and back.returncode != 0 and "has no workflow" in back.stderr,
              "where the organization has it, the project goes; back to one that has lost it, it does not", t["workflow"] + back.stderr)

        # A removed organization whose folder kept other files: listed with what to do, and made again in that folder.
        h.ok("POST", "/api/orgs", {"id": "lab", "name": "Lab"})
        h.ok("POST", "/api/orgs/lab/workflows", {"text": triage})
        gone = h.ok("POST", "/api/orgs/lab/remove")
        listed = {o["id"]: o for o in h.ok("GET", "/api/orgs")["orgs"]}
        status, again = h.call("POST", "/api/orgs", {"id": "lab", "name": "Lab again"})
        listed2 = {o["id"]: o for o in h.ok("GET", "/api/orgs")["orgs"]}
        check(gone["left"] and not listed["lab"]["ok"] and "add an organization with this id" in listed["lab"]["problem"]
              and status == 200 and again.get("reused") is True and listed2["lab"]["ok"] and listed2["lab"]["name"] == "Lab again"
              and [w["id"] for w in h.ok("GET", "/api/orgs/lab/workflows")["workflows"] if w["id"] == "triage"] == ["triage"]
              and h.call("POST", "/api/orgs", {"id": "lab", "name": "Third"})[0] == 409,
              "an organization removed with other files left in its folder can be added again by its id, and has those files again",
              json.dumps([gone, listed["lab"], status, again])[:700])
    except Exception as e:
        import traceback
        check(False, "the organization edge checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
