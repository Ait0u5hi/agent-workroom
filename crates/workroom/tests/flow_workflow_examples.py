"""The flow check's `workflow_examples` part, in a Workroom of its own: `flow.py WORKROOM --only workflow_examples` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, Workroom


def workflow_examples(base, others):
    """An example workflow written into an organization adds all its files or none: a named agent or a prompt file
    of the organization's own that has the example's name is kept and used only when a step can use it, and one that
    cannot be used is refused before anything is written."""
    try:
        cfg = base / "we-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        h = Workroom(base / "h-we", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        files = lambda: sorted(str(p.relative_to(root)) for p in root.rglob("*") if not p.is_dir() or p.is_symlink())
        add = lambda id: h.call("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": id, "name": id})

        # An agent file of the example's name that does not read: it is not "kept", and nothing is written.
        (root / "agents" / "reviewer.md").write_text("no front matter here\n")
        before = files()
        status, said = add("broken-agent")
        check(status == 409 and "reviewer" in said.get("error", "") and files() == before,
              "an example whose agent the organization has in a file that cannot be used is refused, and writes nothing",
              f"{status} {said} {sorted(set(files()) - set(before))}")
        (root / "agents" / "reviewer.md").unlink()

        # A prompt of the example's name that is a folder, or a link out of the organization's folder: not a prompt
        # a step can read, so refused before anything is written.
        (root / "prompts" / "review.md").mkdir(parents=True)
        before = files()
        status, said = add("folder-prompt")
        check(status == 409 and "prompts/review.md" in said.get("error", "") and files() == before,
              "an example whose prompt's name is a folder is refused, and writes nothing", f"{status} {said} {sorted(set(files()) - set(before))}")
        (root / "prompts" / "review.md").rmdir()
        outside = base / "we-outside.md"
        outside.write_text("elsewhere\n")
        (root / "prompts" / "build.md").symlink_to(outside)
        before = files()
        status, said = add("linked-prompt")
        check(status == 409 and "prompts/build.md" in said.get("error", "") and files() == before and outside.read_text() == "elsewhere\n",
              "an example whose prompt's name is a link out of the organization's folder is refused, and writes nothing",
              f"{status} {said} {sorted(set(files()) - set(before))}")
        (root / "prompts" / "build.md").unlink()

        # A write that fails after the agents were made (here prompts/ is a file, so no prompt can be written in it):
        # the agents this call made are taken back, through the same door, and the record has both.
        (root / "prompts").rmdir()
        (root / "prompts").write_text("not a folder\n")
        before = files()
        status, said = add("late-failure")
        agent_rec = [(e["action"], e["detail"].get("id")) for e in h.ok("GET", "/api/record?limit=2000")["entries"] if e["action"].startswith("named_agent.")]
        check(status >= 400 and files() == before
              and sorted(agent_rec) == sorted([("named_agent.add", "builder"), ("named_agent.add", "reviewer"), ("named_agent.remove", "builder"), ("named_agent.remove", "reviewer")]),
              "an example that fails after some of its files were written takes them back, and the record has both",
              f"{status} {said} {sorted(set(files()) - set(before))} {agent_rec}")
        (root / "prompts").unlink()

        # With nothing in the way, every file is made; a second copy keeps and uses them.
        made = h.ok("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "first", "name": "Ship #2"})
        again = h.ok("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "second", "name": "Fix: crash"})
        names = {w["id"]: w.get("name") for w in h.ok("GET", "/api/orgs/default/workflows")["workflows"]}
        check(all(a["made"] for a in made["agents"] + made["prompts"]) and not any(a["made"] for a in again["agents"] + again["prompts"])
              and names.get("first") == "Ship #2" and names.get("second") == "Fix: crash",
              "an example makes its files where there are none, a second copy uses them, and each keeps the name given",
              json.dumps([made["agents"], made["prompts"], again["agents"], names])[:600])
        check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
    except Exception as e:
        import traceback
        check(False, "the example workflow checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
