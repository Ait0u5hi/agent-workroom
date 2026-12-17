"""The flow check's `workflows` part, in a Workroom of its own: `flow.py WORKROOM --only workflows` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, subprocess
from flowlib import check, idle, new_repo, record_of, rested, step_yaml, workflow_yaml, Workroom, WORKROOM


WORKFLOW = """\
# my own steps
schema: 1
id: build
name: Build then check
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: dropped
    name: Dropped
    category: stopped

  - id: make
    name: Making
    category: active
    agent: writer
    prompt: prompts/make.md
    max_visits: 2
    on_cap: dropped
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: check

  - id: check
    name: Checking
    category: active
    manual: false
    on:
      enter:
        - run_command: { run: ["make", "test"], timeout: 60 }
        - use_outcome
    outcomes:
      ok: finished
      failed: make

  - id: finished
    name: Finished
    category: done
"""


def workflows(base, others):
    """Workflows: one YAML file each in an organization's folder. With no file a task is on the built-in one, whose
    steps follow the task as before; a file is checked before it is written and used whole or not at all; a task keeps
    the version it was made with; a person moves a task between the steps of a workflow of their own. What a step's
    actions then do is in `workflow_actions`; here the step they move into starts its agent, which reports no outcome."""
    try:
        import hashlib
        cfg = base / "wf-settings" / "config.toml"
        root = cfg.parent
        folder = root / "workflows"
        # A setup from before workflows: a named agent, and no workflows folder.
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "writer.md").write_text("---\nname: Writer\nkind: claude\n---\nwrite-rule\n")
        h = Workroom(base / "h-wf", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-wf-a"))})["id"]
        pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-wf-b"))})["id"]
        moves = lambda task: h.entries("task.move", task=task)
        row = lambda task: h.task(task)["task"]

        # With no file: the built-in workflow, whose steps follow the task.
        listed = h.ok("GET", "/api/orgs/default/workflows")
        check([(w["id"], w["builtin"], w["ok"], w["default"]) for w in listed["workflows"]] == [("simple", True, True, True)] and listed["default"] == "simple"
              and not folder.exists(), "an organization with no workflow file has the built-in workflow, and nothing is written for it", json.dumps(listed)[:400])
        simple = h.ok("GET", "/api/orgs/default/workflows/simple")
        simple_sha = hashlib.sha256(simple["text"].encode()).hexdigest()
        check(simple["sha"] == simple_sha and [(s["id"], s["category"], s["manual"]) for s in simple["workflow"]["steps"]]
              == [("todo", "backlog", False), ("doing", "active", False), ("done", "done", False), ("stopped", "stopped", False)]
              and {"from": "doing", "to": "done", "word": "merge", "kind": "outcome", "back": False} in simple["edges"]
              and {"from": "done", "to": "doing", "word": "reopen", "kind": "outcome", "back": True} in simple["edges"],
              "the built-in workflow is read like a file: to do, doing, done and stopped, with the words of what a person does with a task on its arrows", json.dumps(simple)[:600])
        t = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "As before", "prompt": "say hi"})
        check((t["workflow"], t["workflow_sha"], t["step"], json.loads(t["visits"])) == ("simple", simple_sha, "todo", {"todo": 1}),
              "a task made with no workflow named is on the built-in one, in its first step", json.dumps({k: t.get(k) for k in ("workflow", "workflow_sha", "step", "visits")}))
        status, said = h.call("POST", f"/api/tasks/{t['id']}/move", {"step": "doing"})
        check(status == 409 and "built-in" in said.get("error", "") and row(t["id"])["step"] == "todo", "a task on the built-in workflow is not moved by hand: its steps follow the task", str(said))
        h.ok("POST", f"/api/tasks/{t['id']}/start"); h.wait(t["id"], idle)
        started = row(t["id"])
        h.ok("POST", f"/api/tasks/{t['id']}/discard")
        gone = row(t["id"])
        check(started["step"] == "doing" and started["state"] == "idle" and gone["step"] == "stopped" and gone["state"] == "discarded"
              and json.loads(gone["visits"]) == {"todo": 1, "doing": 1, "stopped": 1} and moves(t["id"]) == [],
              "starting it puts it in doing and discarding it in stopped, as its state says, with no entry of a move in the record",
              json.dumps({"started": started["step"], "gone": gone["step"], "visits": gone["visits"]}))
        board = h.ok("GET", f"/api/board?project={pa}")
        check([s["id"] for s in board["steps"]] == ["todo", "doing", "done", "stopped"] and board["workflow"]["id"] == "simple" and board["workflow"]["builtin"]
              and [[c["id"] for c in s["tasks"]] for s in board["steps"]] == [[], [], [], [t["id"]]] and board["strays"] == [] and board["elsewhere"] == [],
              "the board of such a project is the built-in workflow's four columns, with each task in the column of its state", json.dumps(board)[:500])

        # A text that cannot be a workflow is refused, with what is wrong and where, and nothing is written.
        (root / "prompts").mkdir()
        (root / "prompts" / "make.md").write_text("Make it.\n")
        outside = base / "wf-outside.md"
        outside.write_text("not the organization's\n")
        (root / "prompts" / "link.md").symlink_to(outside)
        swap = lambda old, new: WORKFLOW.replace(old, new, 1) if old in WORKFLOW else 1 / 0
        refused = []
        for text, status, why in ((swap("start: todo", "start: todo\nnetwork: all"), 400, '"network" is not a key a workflow has'),
                                  (swap("max_visits: 2", "max_visits: 2\n    model: big"), 400, '"model" is not a key a step has'),
                                  (swap("done: check", "done: nowhere"), 400, 'names the step "nowhere", which is not there'),
                                  (swap("start: todo", "start: nowhere"), 400, "start names the step"),
                                  (swap("category: backlog", "category: &c backlog"), 400, "an anchor"),
                                  (swap("category: stopped", "category: *c"), 400, "not YAML"),
                                  (swap("name: Build then check", "name: !!str Build"), 400, "a tag"),
                                  (WORKFLOW + "---\nschema: 1\n", 400, "a second document"),
                                  (swap('run: ["make", "test"]', "run: make test"), 400, "never one line for a shell"),
                                  (swap('run_command: { run: ["make", "test"], timeout: 60 }', "run_command: make test"), 400, "run_command is a map"),
                                  (swap("prompts/make.md", "../wf-outside.md"), 400, "must stay inside the organization's folder"),
                                  (swap("prompts/make.md", str(outside)), 400, "must be a path inside the organization's folder"),
                                  (swap("prompts/make.md", "prompts/link.md"), 400, "leads out of the organization's folder"),
                                  (swap("prompts/make.md", "config.toml"), 400, "must be a .md or .txt file"),
                                  (swap("prompts/make.md", "prompts/none.md"), 400, "there is no such file"),
                                  (swap("agent: writer", "agent: nobody"), 400, 'agent "nobody"'),
                                  (swap("category: done", "category: review"), 400, "is not one of backlog, active, waiting, done, stopped"),
                                  (swap("id: build", "id: simple"), 400, "built-in"),
                                  (swap("id: build\n", ""), 400, "the file has no id"),
                                  ("", 400, "must be a map")):
            got, said = h.call("POST", "/api/orgs/default/workflows", {"text": text})
            refused.append((got == status and why in said.get("error", "")) or (why, got, said))
        got, said = h.call("POST", "/api/orgs/default/workflows", {"id": "other", "text": WORKFLOW})
        refused.append((got == 400 and 'id is "build" and the file is other.yaml' in said.get("error", "")) or ("stem", got, said))
        check(all(r is True for r in refused) and not folder.exists(), "a workflow text that is wrong is refused with the reason, and nothing is written",
              str([r for r in refused if r is not True])[:700])
        looked = h.ok("POST", "/api/orgs/default/workflows", {"text": swap("done: check", "done: nowhere").replace("max_visits: 2", "max_visits: 0"), "check": True})
        check(looked["ok"] is False and looked["written"] is False and [(p["line"], p["step"]) for p in looked["problems"]] == [(16, "make"), (21, "make")] and not folder.exists(),
              "a text can be checked without writing it: everything wrong with it comes back, each with its line and step", json.dumps(looked)[:400])
        check(h.call("GET", "/api/orgs/default/workflows/..%2F..%2Fconfig")[0] == 404 and h.call("POST", "/api/orgs/default/workflows/..%2Fx", {"text": WORKFLOW})[0] == 404
              and h.call("POST", "/api/orgs/default/workflows/..%2Fx/remove")[0] == 404 and h.call("GET", "/api/orgs/nobody/workflows")[0] == 404
              and h.call("GET", "/api/orgs/..%2Fx/workflows")[0] == 404 and h.call("GET", "/api/orgs/default/workflows/nobody")[0] == 404,
              "a name that is not a workflow of the folder is not found")

        # Making one: the text is written as it was sent.
        made = h.ok("POST", "/api/orgs/default/workflows", {"text": WORKFLOW})
        sha1 = hashlib.sha256(WORKFLOW.encode()).hexdigest()
        check(made["id"] == "build" and made["sha"] == sha1 and (folder / "build.yaml").read_text() == WORKFLOW and made["warnings"] == []
              and sorted(x.name for x in folder.iterdir()) == ["build.yaml"],
              "a new workflow is one file, with exactly the text that was sent, comments and all", json.dumps(made)[:300])
        check(h.call("POST", "/api/orgs/default/workflows", {"text": WORKFLOW})[0] == 409, "a second with the same id is refused")
        listed = h.ok("GET", "/api/orgs/default/workflows")
        check([(w["id"], w["ok"], w["default"]) for w in listed["workflows"]] == [("simple", True, True), ("build", True, False)] and listed["workflows"][1]["steps"] == 5,
              "it is listed beside the built-in one, which new tasks still get", json.dumps(listed)[:400])
        one = h.ok("GET", "/api/orgs/default/workflows/build")
        edges = [(e["from"], e["word"], e["to"], e["kind"], e["back"]) for e in one["edges"]]
        check(one["text"] == WORKFLOW and one["sha"] == sha1 and one["workflow"]["steps"][2]["on"] == {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
              and one["workflow"]["steps"][3]["on"]["enter"][0] == {"run_command": {"run": ["make", "test"], "timeout": 60}}
              and (one["workflow"]["steps"][0]["manual"], one["workflow"]["steps"][0]["max_visits"], one["workflow"]["steps"][3]["manual"]) == (True, 3, False)
              and edges == [("make", "done", "check", "outcome", False), ("make", "", "dropped", "on_cap", True), ("check", "ok", "finished", "outcome", False), ("check", "failed", "make", "outcome", True)]
              and one["layout"]["positions"] == {},
              "one workflow comes with its text, its parsed form with the defaults filled in, and its arrows worked out", json.dumps(one["edges"]))

        # The layout side file: read and written, never needed.
        status, said = h.call("POST", "/api/orgs/default/workflows/build/layout", {"positions": {"todo": {"x": "left", "y": 0}}})
        placed = h.ok("POST", "/api/orgs/default/workflows/build/layout", {"positions": {"todo": {"x": 0, "y": 0}, "make": {"x": 240.5, "y": -10}, "was": {"x": 1, "y": 1}}})
        side = folder / ".layout" / "build.json"
        check(status == 400 and placed["layout"]["positions"] == {"todo": {"x": 0.0, "y": 0.0}, "make": {"x": 240.5, "y": -10.0}}
              and json.loads(side.read_text()) == {"schema": 1, "positions": placed["layout"]["positions"]}
              and h.ok("GET", "/api/orgs/default/workflows/build")["layout"]["positions"] == placed["layout"]["positions"]
              and (folder / "build.yaml").read_text() == WORKFLOW and [w["id"] for w in h.ok("GET", "/api/orgs/default/workflows")["workflows"]] == ["simple", "build"],
              "where the boxes are is kept in a side file, for the workflow's own steps only, and is no workflow itself", side.read_text() if side.exists() else str(said))
        side.unlink()
        again = h.ok("GET", "/api/orgs/default/workflows/build")
        check(again["layout"]["positions"] == {} and again["ok"] and again["sha"] == sha1 and again["edges"] == one["edges"], "the side file can be deleted, and nothing but the places goes")
        h.ok("POST", "/api/orgs/default/workflows/build/layout", {"positions": {"todo": {"x": 5, "y": 6}}})

        # Which workflow a task gets: the one it names, the project's, the organization's default.yaml, the built-in one.
        status, said = h.call("POST", f"/api/projects/{pb}/settings", {"key": "workflow", "value": "nobody"})
        check(status == 400 and "no workflow" in said.get("error", "") and not cfg.exists(), "a project does not name a workflow that is not there (named in the body: 400)", str(said))
        v = h.ok("POST", f"/api/projects/{pb}/settings", {"key": "workflow", "value": "build"})
        state = {p["id"]: p for p in h.ok("GET", "/api/state")["projects"]}
        check((v["workflow"], v["workflow_now"]) == ("build", "build") and 'workflow = "build"' in cfg.read_text() and state[pb]["own_settings"] == []
              and h.ok("GET", f"/api/projects/{pa}/settings")["workflow_now"] == "simple" and h.ok("GET", "/api/orgs/default/workflows/build")["projects"] == [pb],
              "a project names the workflow its new tasks get with one key of its table in the settings file", cfg.read_text())
        t2 = h.ok("POST", "/api/tasks", {"project_id": pb, "title": "On mine", "prompt": "say hi"})
        plain = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Still plain", "prompt": "say hi"})
        named = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Named", "prompt": "say hi", "workflow": "build"})
        back = h.ok("POST", "/api/tasks", {"project_id": pb, "title": "Named simple", "prompt": "say hi", "workflow": "simple"})
        status, said = h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x", "workflow": "nobody"})
        check((t2["workflow"], t2["workflow_sha"], t2["step"], json.loads(t2["visits"])) == ("build", sha1, "todo", {"todo": 1}) and plain["workflow"] == "simple"
              and (named["workflow"], named["workflow_sha"]) == ("build", sha1) and (back["workflow"], back["workflow_sha"]) == ("simple", simple_sha)
              and status == 400 and "no workflow" in said.get("error", ""),
              "a task is on the workflow it names, else its project's, and keeps the id and the hash of the file; one that is not there refuses the task", str(said))
        create = record_of(h, t2["id"], "task.create")[0]
        check(create["workflow"] == {"id": "build", "sha": sha1, "step": "todo"}, "the record says which workflow, and which version of it, a task was made on", str(create.get("workflow")))
        (folder / "default.yaml").write_text("schema: 1\nid: default\nname: Ours\nstart: a\nsteps:\n  - {id: a, name: A, category: backlog}\n  - {id: b, name: B, category: done}\n")
        ours = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Ours", "prompt": "say hi"})
        listed = h.ok("GET", "/api/orgs/default/workflows")
        check((ours["workflow"], ours["step"]) == ("default", "a") and listed["default"] == "default"
              and [(w["id"], w["default"]) for w in listed["workflows"]] == [("simple", False), ("build", False), ("default", True)]
              and h.ok("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x"})["workflow"] == "build",
              "an organization's default.yaml, written by hand, is what its new tasks get where the project names none", json.dumps(listed)[:300])
        cli = subprocess.run([WORKROOM, "config", "workflows"], env=h.env, capture_output=True, text=True)
        got = subprocess.run([WORKROOM, "config", "project", str(base / "repo-wf-b"), "get", "workflow"], env=h.env, capture_output=True, text=True)
        check(cli.returncode == 0 and "workflow simple   Simple (4 steps)   (built in)" in cli.stdout and "workflow build   Build then check (5 steps)" in cli.stdout
              and "workflow default   Ours (2 steps)   (new tasks get this one)" in cli.stdout and got.stdout.strip() == "build",
              "workroom config workflows lists them from the files, and config project reads the project's", cli.stdout + cli.stderr)

        # A person's move: to a step of the task's workflow, written to the record. The step's own actions then run:
        # here its agent starts, and reports no outcome, so the task stays where the person put it.
        tid = t2["id"]
        into = lambda step: (h.ok("POST", f"/api/tasks/{tid}/move", {"step": step}), h.wait(tid, rested))[0]
        m1 = into("make")
        after = h.task(tid)
        check((m1["step"], m1["from"], m1["visits"]) == ("make", "todo", 1) and after["task"]["step"] == "make" and json.loads(after["task"]["visits"]) == {"todo": 1, "make": 1}
              and after["task"]["state"] == "idle" and len(after["sessions"]) == 1 and any("Moved from To do to Making" in e["data"].get("text", "") for e in after["events"])
              and after["workflow"]["needs_person"] and "reported no outcome" in after["workflow"]["why"],
              "a person moves a task to a step of its workflow; the step changes, and what the step says happens on entering happens: its agent starts", json.dumps(after["workflow"])[:400])
        # The item's view says which steps start their agent when an item comes in, so the page can say why an item
        # waits in one that does not. A step with an agent that nothing starts is read with a warning: it does nothing.
        seen = after["workflow"]
        check(seen["step"]["starts"] is True and seen["step"]["agent"] == "writer"
              and [(s["id"], s["starts"]) for s in seen["steps"]] == [("todo", False), ("dropped", False), ("make", True), ("check", False), ("finished", False)],
              "an item's view says whether its step, and each step, starts its agent when an item comes in", json.dumps({"step": seen["step"], "steps": seen["steps"]})[:500])
        quiet = h.ok("POST", "/api/orgs/default/workflows", {"text": WORKFLOW.replace("    on:\n      enter: [start_agent]\n      turn_end: [use_outcome]\n", "", 1), "check": True})
        check(quiet["ok"] and quiet["written"] is False and [(w["step"], "names the agent writer, and nothing here starts it" in w["text"]) for w in quiet["warnings"]] == [("make", True)],
              "a step that names an agent and has no start_agent is read with a warning that says so", json.dumps(quiet.get("warnings"))[:400])
        refused = []
        for step, status, why in (("check", 409, "manual: false"), ("nowhere", 400, 'has no step "nowhere"'), ("", 400, "say which step"), ("../x", 400, "has no step")):
            got, said = h.call("POST", f"/api/tasks/{tid}/move", {"step": step})
            refused.append((got == status and why in said.get("error", "")) or (step, got, said))
        same = h.ok("POST", f"/api/tasks/{tid}/move", {"step": "make"})
        check(all(r is True for r in refused) and same.get("same") is True and row(tid)["step"] == "make" and len(moves(tid)) == 1,
              "a move into a step that takes none by hand, or that is not there, is refused; a move to where it is changes nothing", str([r for r in refused if r is not True]))
        into("finished"); into("make"); into("todo"); into("make")
        mine = moves(tid)
        check(json.loads(row(tid)["visits"]) == {"todo": 2, "make": 3, "finished": 1}
              and [(e["actor"], e["detail"]["from"], e["detail"]["to"]) for e in mine] == [("person", "todo", "make"), ("person", "make", "finished"), ("person", "finished", "make"), ("person", "make", "todo"), ("person", "todo", "make")]
              and all(e["detail"]["workflow"] == "build" and e["detail"]["workflow_sha"] == sha1 and e["detail"]["org"] == "default" for e in mine) and mine[-1]["detail"]["visits"] == 3,
              "each move is in the record by the person, with the steps, the workflow, its version and the organization; visits are counted, and a person's move is not held by the cap",
              str([(e["actor"], e["detail"]) for e in mine])[:500])
        # Again: the step the task is in is entered once more, as a move, and its agent starts again. It is how a
        # person runs a step whose start failed; a message to the item does not set off the step's actions.
        turns_before = len(h.task(tid)["turns"])
        bad = [h.call("POST", f"/api/tasks/{tid}/move", body) for body in ({"step": "todo", "again": True}, {"step": "make", "again": "yes"})]
        again = (h.ok("POST", f"/api/tasks/{tid}/move", {"step": "make", "again": True}), h.wait(tid, rested))[0]
        va, last = h.task(tid), moves(tid)[-1]["detail"]
        check([b[0] for b in bad] == [400, 400] and "once more" in bad[0][1].get("error", "") and row(tid)["step"] == "make"
              and (again["again"], again["visits"]) == (True, 4) and (last["from"], last["to"], last["again"], last["visits"]) == ("make", "make", True, 4)
              and len(va["turns"]) == turns_before + 1 and any("Making started again by a person." == e["data"].get("text") for e in va["events"]),
              "a person runs the step a task is in again: it is a move in the record, counted as a visit, and the step's agent starts again; again names only that step",
              json.dumps({"bad": bad, "again": {k: again.get(k) for k in ("again", "visits")}, "last": last, "turns": [len(va["turns"]), turns_before]})[:700])
        busy = h.ok("POST", "/api/tasks", {"project_id": pb, "title": "Busy", "prompt": "sleep 3\nsay hi"})["id"]
        h.ok("POST", f"/api/tasks/{busy}/start")
        status, said = h.call("POST", f"/api/tasks/{busy}/move", {"step": "make"})
        # Rested, not only idle: what the workflow does after a turn runs once the task is idle again.
        h.wait(busy, rested)
        check(status == 409 and "a turn is running" in said.get("error", "") and row(busy)["step"] == "todo" and row(busy)["state"] == "idle",
              "a task is not moved while an agent's turn runs in it, and a task on a workflow of the person's own stays in its step when it is started", f"{status} {said} {row(busy)['step']}")
        h.ok("POST", f"/api/tasks/{busy}/move", {"step": "dropped"})
        h.ok("POST", f"/api/tasks/{busy}/discard")
        status, said = h.call("POST", f"/api/tasks/{busy}/move", {"step": "make"})
        check(status == 409 and "discarded" in said.get("error", "") and "follow-up" in said.get("error", "") and row(busy)["step"] == "dropped",
              "a discarded task is not moved out of its last step: it is reopened as before, by a follow-up", str(said))
        chat = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
        h.wait(chat, idle)
        check(row(chat)["workflow"] == "simple" and h.call("POST", f"/api/tasks/{chat}/move", {"step": "done"})[0] == 409, "a quick chat is on the built-in workflow and is not moved")

        # The board: the workflow's steps by category, then as the file has them, with the tasks in each.
        board = h.ok("GET", f"/api/board?project={pb}")
        cols = {s["id"]: [c["id"] for c in s["tasks"]] for s in board["steps"]}
        check([s["id"] for s in board["steps"]] == ["todo", "make", "check", "finished", "dropped"] and [s["category"] for s in board["steps"]] == ["backlog", "active", "active", "done", "stopped"]
              and cols["make"] == [tid] and cols["dropped"] == [busy] and len(cols["todo"]) == 1 and board["workflow"]["id"] == "build" and board["workflow"]["sha"] == sha1
              and board["elsewhere"] == [{"org": "default", "workflow": "simple", "tasks": 1}] and board["strays"] == [] and board["problem"] is None
              and all(c["current"] for s in board["steps"] for c in s["tasks"]),
              "a project's board has its workflow's steps in the order of the categories, each with its tasks, and counts the tasks on other workflows", json.dumps(board)[:700])
        other = h.ok("GET", f"/api/board?project={pb}&workflow=simple")
        check([s["id"] for s in other["steps"]] == ["todo", "doing", "done", "stopped"] and [c["id"] for c in other["steps"][0]["tasks"]] == [back["id"]]
              and h.call("GET", "/api/board")[0] == 400 and h.call("GET", "/api/board?project=9999")[0] == 404 and h.call("GET", f"/api/board?project={pb}&workflow=nobody")[0] == 404,
              "another workflow's board is asked for by its id", json.dumps(other)[:300])

        # A task keeps the version it was made with: the file changed, broken, deleted.
        second = WORKFLOW.replace("name: Making", "name: Building").replace("  - id: finished", "  - id: polish\n    name: Polishing\n    category: active\n\n  - id: finished")
        status, said = h.call("POST", "/api/orgs/default/workflows/build", {"text": second, "base_sha": "0" * 64})
        status2, said2 = h.call("POST", "/api/orgs/default/workflows/build", {"text": second.replace("done: check", "done: nowhere")})
        status3, said3 = h.call("POST", "/api/orgs/default/workflows/build", {"text": second.replace("id: build", "id: built")})
        check(status == 409 and "changed since you read it" in said.get("error", "") and status2 == 400 and "nowhere" in said2.get("error", "")
              and status3 == 400 and "they must be the same" in said3.get("error", "") and (folder / "build.yaml").read_text() == WORKFLOW,
              "a change that is wrong, that names another id, or that was made from an older reading is refused, and the file stays", f"{said} {said2} {said3}")
        changed = h.ok("POST", "/api/orgs/default/workflows/build", {"text": second, "base_sha": sha1})
        sha2 = hashlib.sha256(second.encode()).hexdigest()
        t3 = h.ok("POST", "/api/tasks", {"project_id": pb, "title": "On the new one", "prompt": "say hi"})
        status, said = h.call("POST", f"/api/tasks/{tid}/move", {"step": "polish"})
        check(changed["sha"] == sha2 and (folder / "build.yaml").read_text() == second and row(tid)["workflow_sha"] == sha1 and t3["workflow_sha"] == sha2
              and status == 400 and "as this task follows it" in said.get("error", "") and h.ok("POST", f"/api/tasks/{t3['id']}/move", {"step": "polish"})["step"] == "polish"
              and h.ok("POST", f"/api/tasks/{tid}/move", {"step": "finished"})["step"] == "finished",
              "a changed file applies to tasks made from then on; a task made before follows the version it was made with", str(said))
        board = h.ok("GET", f"/api/board?project={pb}")
        by = {c["id"]: (s["id"], c["current"]) for s in board["steps"] for c in s["tasks"]}
        check(by[tid] == ("finished", False) and by[t3["id"]] == ("polish", True) and [s["name"] for s in board["steps"] if s["id"] == "make"] == ["Building"],
              "the board shows the workflow as its file is now, with a task of an older version in the column of the same id", str(by))
        (folder / "build.yaml").write_text(second.replace("start: todo", "start: todo\nrules: allow"))
        listed = {w["id"]: w for w in h.ok("GET", "/api/orgs/default/workflows")["workflows"]}
        broken = h.ok("GET", "/api/orgs/default/workflows/build")
        status, said = h.call("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x"})
        cli = subprocess.run([WORKROOM, "config", "workflows"], env=h.env, capture_output=True, text=True)
        check(listed["build"]["ok"] is False and '"rules" is not a key' in listed["build"]["problem"] and listed["build"]["problems"][0]["line"] == 6
              and listed["default"]["ok"] and listed["simple"]["ok"] and broken["ok"] is False and "rules: allow" in broken["text"] and broken["workflow"] is None
              and status == 400 and "cannot be used" in said.get("error", "") and "this project names it" in said.get("error", "")
              and h.ok("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x"})["workflow"] == "default"
              and cli.returncode == 1 and "workflow build   NOT USED" in cli.stdout and "line 6: \"rules\" is not a key" in cli.stdout,
              "a file broken by hand is said, with its line, and not used: no task is made on it, and the organization's other workflows still load", f"{listed['build']} {said} {cli.stdout}")
        moved = into("make")
        board = h.ok("GET", f"/api/board?project={pb}")
        check(moved["step"] == "make" and "cannot be used" in (board["problem"] or "") and board["workflow"]["sha"] == sha2 and tid in [c["id"] for s in board["steps"] for c in s["tasks"]],
              "a task made before the file broke goes on, and the board shows the last version a task follows", str(board["problem"]))
        (folder / "build.yaml").write_text(second)

        # Removing: refused while a project names it; the record keeps the text; tasks on it go on.
        status, said = h.call("POST", "/api/orgs/default/workflows/build/remove")
        check(status == 409 and "repo-wf-b" in said.get("error", "") and (folder / "build.yaml").exists(), "a workflow is not removed while a project names it for its new tasks", str(said))
        status, said = h.call("POST", "/api/orgs/default/workflows/simple/remove")
        status2, said2 = h.call("POST", "/api/orgs/default/workflows/simple", {"text": WORKFLOW})
        check(status == 409 and status2 == 409 and "built-in" in said.get("error", "") and "built-in" in said2.get("error", ""), "the built-in workflow is neither removed nor changed", f"{said} {said2}")
        v = h.ok("POST", f"/api/projects/{pb}/settings", {"key": "workflow", "value": ""})
        check(v["workflow"] is None and v["workflow_now"] == "default" and "workflow" not in cfg.read_text(), "a project that names none gets its organization's default again", cfg.read_text())
        removed = h.ok("POST", "/api/orgs/default/workflows/build/remove")
        check(not (folder / "build.yaml").exists() and not (folder / ".layout").exists() and "keep the version" in removed["said"]
              and h.call("GET", "/api/orgs/default/workflows/build")[0] == 404 and [w["id"] for w in h.ok("GET", "/api/orgs/default/workflows")["workflows"]] == ["simple", "default"],
              "a removed workflow's file and layout are gone", str(removed))
        again = h.ok("POST", f"/api/tasks/{tid}/move", {"step": "finished"})
        board = h.ok("GET", f"/api/board?project={pb}&workflow=build")
        check(again["step"] == "finished" and row(tid)["workflow_sha"] == sha1 and "no workflow" in (board["problem"] or "") and len([c for s in board["steps"] for c in s["tasks"]]) >= 3,
              "a task made on a workflow goes on after its file is deleted, and its board is still shown", str(board["problem"]))

        # The record: every change of a workflow, by the person, with the organization; a removed one's text.
        entries = h.entries()
        acts = [(e["action"], e["actor"], e["subject"], e["detail"].get("org")) for e in entries if e["action"].startswith(("workflow.", "project.workflow")) and e["actor"] == "person"]
        check(acts == [("workflow.add", "person", "workflow/default/build", "default"), ("workflow.layout", "person", "workflow/default/build", "default"),
                       ("workflow.layout", "person", "workflow/default/build", "default"), ("project.workflow", "person", f"project/{pb}", "default"),
                       ("workflow.change", "person", "workflow/default/build", "default"), ("project.workflow", "person", f"project/{pb}", "default"),
                       ("workflow.remove", "person", "workflow/default/build", "default")],
              "making, changing, placing and removing a workflow, and a project's choice of one, are in the record, by the person, with the organization", str(acts))
        by_action = {e["action"]: e["detail"] for e in entries if e["action"].startswith("workflow.") and e["actor"] == "person"}
        check(by_action["workflow.add"]["text"] == WORKFLOW and by_action["workflow.add"]["sha"] == sha1 and by_action["workflow.change"]["was"] == sha1
              and by_action["workflow.change"]["sha"] == sha2 and by_action["workflow.remove"]["text"] == second and "todo" in by_action["workflow.remove"]["layout"]
              and by_action["workflow.add"]["file"] == "workflows/build.yaml" and str(root) not in json.dumps(by_action),
              "the record keeps each version's text, a removed one's in full, and names the file by its place in the settings folder", json.dumps(by_action)[:400])
        check(h.ok("GET", "/api/record/verify?fresh=1").get("ok") is True, "and the record still checks from its first entry")

        # Another organization has its own workflows, agents and prompts.
        h.ok("POST", "/api/orgs", {"name": "Newsroom"})
        there = root / "orgs" / "newsroom"
        status, said = h.call("POST", "/api/orgs/newsroom/workflows", {"text": WORKFLOW})
        (there / "agents" / "writer.md").write_text("---\nname: Their writer\nkind: claude\n---\n")
        (there / "prompts").mkdir()
        (there / "prompts" / "make.md").write_text("Make theirs.\n")
        h.ok("POST", "/api/orgs/newsroom/workflows", {"text": WORKFLOW})
        check(status == 400 and 'agent "writer"' in said.get("error", "") and (there / "workflows" / "build.yaml").read_text() == WORKFLOW and not (folder / "build.yaml").exists()
              and [w["id"] for w in h.ok("GET", "/api/orgs/newsroom/workflows")["workflows"]] == ["simple", "build"]
              and h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x", "workflow": "build"})[0] == 400,
              "a workflow names agents and prompts of its own organization, and is a workflow of that organization only", str(said))

        # A workflow file changed by hand is in the record once, with its text.
        changes = lambda id: [e for e in h.entries("workflow.change") if e["detail"]["id"] == id]
        sha_of = lambda text: hashlib.sha256(text.encode()).hexdigest()
        first = workflow_yaml("handmade", "todo", step_yaml("todo", "To do", "backlog", outcomes={"done": "finished"}), step_yaml("finished", "Finished", "done"))
        made = h.ok("POST", "/api/orgs/default/workflows", {"text": first})
        h.ok("GET", "/api/orgs/default/workflows"); h.ok("GET", "/api/orgs/default/workflows/handmade")
        check(made["sha"] == sha_of(first) and changes("handmade") == [], "a workflow written through the API is no change by hand")
        by_hand = first.replace("name: handmade", "name: Edited by hand")
        (folder / "handmade.yaml").write_text(by_hand)
        (folder / "put-here.yaml").write_text(workflow_yaml("put-here", "todo", step_yaml("todo", "To do", "backlog")))
        for _ in range(3):
            h.ok("GET", "/api/orgs/default/workflows"); h.ok("GET", "/api/orgs/default/workflows/handmade")
        mine, put = changes("handmade"), changes("put-here")
        check(len(mine) == 1 and mine[0]["actor"] == "file" and mine[0]["subject"] == "workflow/default/handmade" and mine[0]["detail"]["text"] == by_hand
              and mine[0]["detail"]["sha"] == sha_of(by_hand) and mine[0]["detail"]["was"] == sha_of(first) and mine[0]["detail"]["principal"] == "file" and mine[0]["detail"]["usable"] is True
              and len(put) == 1 and put[0]["actor"] == "file" and put[0]["detail"]["was"] is None,
              "a workflow file changed in an editor, and one put there by hand, are each written to the record once, by `file`, with the new text and the version before", json.dumps(mine + put)[:500])
        (folder / "handmade.yaml").write_text(by_hand + "# a note\n")
        on_new = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "On the edited one", "prompt": "x", "workflow": "handmade"})
        seen = [(e["actor"], e["detail"]["sha"]) for e in changes("handmade")]
        check(on_new["workflow_sha"] == sha_of(by_hand + "# a note\n") and seen == [("file", sha_of(by_hand)), ("file", on_new["workflow_sha"])],
              "a task made on a file nobody has looked at since its edit follows a version that is in the record: making the task is a look", str(seen))
        h.ok("POST", "/api/orgs/default/workflows/handmade", {"text": first, "base_sha": on_new["workflow_sha"]})
        h.ok("GET", "/api/orgs/default/workflows/handmade")
        check([(e["actor"], e["detail"]["sha"]) for e in changes("handmade")][2:] == [("person", sha_of(first))], "a change through the API after it is the person's alone")
        broken_text = "schema: 1\nid: handmade\nname: broken by hand\n"
        (folder / "handmade.yaml").write_text(broken_text)
        h.ok("GET", "/api/orgs/default/workflows")
        broken = changes("handmade")[-1]
        (folder / "handmade.yaml").write_text(first)
        h.ok("GET", "/api/orgs/default/workflows")
        check(broken["detail"]["usable"] is False and "no start" in broken["detail"]["problem"]
              and [(e["actor"], e["detail"]["sha"]) for e in changes("handmade")][3:] == [("file", sha_of(broken_text)), ("file", sha_of(first))],
              "a file edited into something wrong is recorded as that, and mending it by hand is recorded too", json.dumps(broken)[:300])
        h.ok("POST", "/api/orgs/default/workflows/handmade/remove"); h.ok("POST", "/api/orgs/default/workflows/put-here/remove")
        (folder / "handmade.yaml").write_text(first)
        h.ok("GET", "/api/orgs/default/workflows")
        check([(e["actor"], e["detail"].get("was")) for e in changes("handmade")][5:] == [("file", None)], "a file put back by hand after its removal is new again")
        (folder / "handmade.yaml").unlink()

        # A restart: the tasks are where they were, on the versions they were made with.
        h.kill(signal.SIGTERM)
        h.accept = False
        h.start()
        check((row(tid)["workflow"], row(tid)["workflow_sha"], row(tid)["step"]) == ("build", sha1, "finished") and row(t["id"])["step"] == "stopped"
              and into("make")["step"] == "make",
              "after a restart each task is in its step, on the version it was made with")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the workflow checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
