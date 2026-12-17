"""The flow check's `prompt_files` part, in a Workroom of its own: `flow.py WORKROOM --only prompt_files` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, new_repo, step_yaml, workflow_yaml, Workroom


def prompt_files(base, others):
    """Prompt files: what a workflow's steps tell their agents, listed, read, written and removed over the API, so a
    person writes a step's prompt where they build the workflow. Only files under the organization's prompts/ folder
    are written or removed, never through a link; a prompt a step names is not removed; every change is in the record
    with its text; and the next start of the step reads the new text."""
    import hashlib
    sha = lambda t: hashlib.sha256(t.encode()).hexdigest()
    cfg = base / "pf-settings" / "config.toml"
    root = cfg.parent
    (root / "agents").mkdir(parents=True)
    (root / "agents" / "writer.md").write_text("---\nname: Writer\nkind: claude\n---\nwrite-rule\n")
    h = Workroom(base / "h-pf", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    record = lambda action: [e for e in h.ok("GET", "/api/record?limit=2000")["entries"] if e["action"] == action]

    empty = h.ok("GET", "/api/orgs/default/prompts")
    check(empty["prompts"] == [] and empty["folder"] == "prompts" and empty["max_bytes"] == 16384,
          "an organization with no prompts lists none", json.dumps(empty)[:300])

    # Written where there was none: the folder is made, and the record has the text.
    made = h.ok("POST", "/api/orgs/default/prompts", {"path": "prompts/make.md", "text": "Make it.\n", "new": True})
    check(made["made"] is True and made["sha"] == sha("Make it.\n") and (root / "prompts" / "make.md").read_text() == "Make it.\n"
          and [(e["actor"], e["subject"], e["detail"]["text"], e["detail"]["was"]) for e in record("prompt.write")]
          == [("person", "prompt/default/prompts/make.md", "Make it.\n", None)],
          "a new prompt is written under prompts/, and the record has its text", json.dumps(made)[:300])
    got, said = h.call("POST", "/api/orgs/default/prompts", {"path": "prompts/make.md", "text": "Other.\n", "new": True})
    check(got == 409 and "already" in said.get("error", "") and (root / "prompts" / "make.md").read_text() == "Make it.\n",
          "a new prompt is not written over one that is there", str(said))

    # What is refused: outside prompts/, a path that is no prompt's, a link, too long, control characters.
    outside = base / "pf-outside"
    outside.mkdir()
    (root / "prompts" / "out").symlink_to(outside)
    refused = []
    for body, status, why in (({"path": "agents/writer.md", "text": "x"}, 400, "only prompts there are written"),
                              ({"path": "org.md", "text": "x"}, 400, "only prompts there are written"),
                              ({"path": "config.toml", "text": "x"}, 400, "must be a .md or .txt file"),
                              ({"path": "prompts/../agents/writer.md", "text": "x"}, 400, "must stay inside"),
                              ({"path": "/etc/x.md", "text": "x"}, 400, "must be a path inside"),
                              ({"path": "prompts/.hidden.md", "text": "x"}, 400, "no hidden file"),
                              ({"path": "prompts/out/x.md", "text": "x"}, 409, "goes through a link"),
                              ({"path": "prompts/big.md", "text": "x" * 16385}, 400, "at most 16 KB"),
                              ({"path": "prompts/ctl.md", "text": "a\x1bb"}, 400, "no control characters"),
                              ({"text": "x"}, 400, "say which prompt"),
                              ({"path": "prompts/t.md"}, 400, "send the prompt's text")):
        got, said = h.call("POST", "/api/orgs/default/prompts", body)
        refused.append((got == status and why in said.get("error", "")) or (body.get("path"), got, said))
    check(all(r is True for r in refused) and list(outside.iterdir()) == [] and "write-rule" in (root / "agents" / "writer.md").read_text()
          and not (root / "prompts" / "big.md").exists(),
          "a prompt outside prompts/, through a link, too long or not plain is refused, and nothing is written",
          str([r for r in refused if r is not True])[:600])
    (root / "prompts" / "out").unlink()

    # A step names it: listed with that step, read with it, and changed with the hash it was read at.
    wf = workflow_yaml("pf", "make",
                       step_yaml("make", "Making", "active", agent="writer", prompt="prompts/make.md", on={"enter": ["start_agent"]}),
                       step_yaml("done", "Done", "done"))
    h.ok("POST", "/api/orgs/default/workflows", {"text": wf})
    (root / "prompts" / "notes.txt").write_text("loose\n")
    listed = h.ok("GET", "/api/orgs/default/prompts")
    by = {p["path"]: p for p in listed["prompts"]}
    check(sorted(by) == ["prompts/make.md", "prompts/notes.txt"]
          and [(u["workflow"], u["step"], u["step_name"]) for u in by["prompts/make.md"]["used_by"]] == [("pf", "make", "Making")]
          and by["prompts/notes.txt"]["used_by"] == [] and by["prompts/make.md"]["sha"] == sha("Make it.\n") and by["prompts/make.md"]["writable"] is True,
          "the list has each file under prompts/ with the steps that name it", json.dumps(listed)[:600])
    one = h.ok("GET", "/api/orgs/default/prompts?path=prompts%2Fmake.md")
    check(one["text"] == "Make it.\n" and one["sha"] == sha("Make it.\n") and one["used_by"][0]["step"] == "make",
          "one prompt is read by its path, with its text and hash", json.dumps(one)[:300])
    check(h.call("GET", "/api/orgs/default/prompts?path=prompts%2Fnone.md")[0] == 404
          and h.call("GET", "/api/orgs/default/prompts?path=config.toml")[0] == 400
          and h.call("GET", "/api/orgs/default/prompts?path=..%2Fx.md")[0] == 400
          and h.call("GET", "/api/orgs/nobody/prompts")[0] == 404,
          "a prompt that is not there is not found, and a path no step could name is refused")
    got, said = h.call("POST", "/api/orgs/default/prompts", {"path": "prompts/make.md", "text": "Late.\n", "base_sha": sha("old")})
    check(got == 409 and "changed since you read it" in said.get("error", "") and (root / "prompts" / "make.md").read_text() == "Make it.\n",
          "a change made from an old reading is refused", str(said))
    got, said = h.call("POST", "/api/orgs/default/prompts", {"path": "prompts/make.md", "text": "Blind.\n"})
    check(got == 409 and "base_sha" in said.get("error", "") and (root / "prompts" / "make.md").read_text() == "Make it.\n",
          "a file that is there is not written over by a change that names no version it was read at", str(said))
    same = h.ok("POST", "/api/orgs/default/prompts", {"path": "prompts/make.md", "text": "Make it.\n", "base_sha": one["sha"]})
    changed = h.ok("POST", "/api/orgs/default/prompts", {"path": "prompts/make.md", "text": "Make it well.\n", "base_sha": one["sha"]})
    writes = record("prompt.write")
    check(same.get("same") is True and changed["made"] is False and [u["step"] for u in changed["used_by"]] == ["make"]
          and (root / "prompts" / "make.md").read_text() == "Make it well.\n" and len(writes) == 2
          and writes[-1]["detail"]["was"] == sha("Make it.\n") and writes[-1]["detail"]["text"] == "Make it well.\n",
          "a change from the current reading is written, an unchanged text writes nothing, and the record has what it replaced",
          json.dumps(writes)[-500:])

    # The step's next start reads the new text.
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-pf"))})["id"]
    tid = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Prompted", "prompt": "say hi", "workflow": "pf"})["id"]
    h.wait(tid, lambda v: v["task"]["state"] == "idle" and v["task"]["step"] == "make")
    told = [e for e in h.ok("GET", "/api/record?limit=2000")["entries"] if e["action"] == "workflow.prompt"]
    check([e["detail"]["text"] for e in told] == ["Make it well.\n"], "the step's agent is told the prompt as it was last saved", json.dumps(told)[:300])

    # Removed: not while a step names it; then gone, with its text in the record.
    got, said = h.call("POST", "/api/orgs/default/prompts/remove", {"path": "prompts/make.md"})
    check(got == 409 and "Making (pf)" in said.get("error", "") and (root / "prompts" / "make.md").exists(),
          "a prompt a step names is not removed, and the answer names the step", str(said))
    check(h.call("POST", "/api/orgs/default/prompts/remove", {"path": "agents/writer.md"})[0] == 400
          and h.call("POST", "/api/orgs/default/prompts/remove", {"path": "prompts/none.md"})[0] == 404,
          "only an existing file under prompts/ is removed")
    gone = h.ok("POST", "/api/orgs/default/prompts/remove", {"path": "prompts/notes.txt"})
    removed = record("prompt.remove")
    check(gone["ok"] and not (root / "prompts" / "notes.txt").exists() and [(e["subject"], e["detail"]["text"]) for e in removed]
          == [("prompt/default/prompts/notes.txt", "loose\n")],
          "a prompt no step names is removed, and the record keeps its text", json.dumps(removed)[:300])

    # A task follows the version of its workflow it was made with, and reads the prompt again at each step's start:
    # while it is open, the prompt its version names is not removed, whatever the workflow's file says now.
    unnamed = workflow_yaml("pf", "make", step_yaml("make", "Making", "active", agent="writer", on={"enter": ["start_agent"]}),
                            step_yaml("done", "Done", "done"))
    h.ok("POST", "/api/orgs/default/workflows/pf", {"text": unnamed})
    got, said = h.call("POST", "/api/orgs/default/prompts/remove", {"path": "prompts/make.md"})
    check(got == 409 and f"{tid} (Prompted)" in said.get("error", "") and (root / "prompts" / "make.md").exists(),
          "a prompt an open task's version of its workflow names is not removed, and the answer names the task", str(said))
    h.ok("POST", f"/api/tasks/{tid}/discard")
    h.ok("POST", "/api/orgs/default/prompts/remove", {"path": "prompts/make.md"})
    check(not (root / "prompts" / "make.md").exists(), "once the task is discarded, the prompt is removed")
    check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
