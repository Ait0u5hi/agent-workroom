"""The flow check's `goals` part, in a Workroom of its own: `flow.py WORKROOM --only goals` runs it alone.
What the parts share is in flowlib.py."""
import json, sqlite3
from flowlib import check, idle, new_repo, says, step_yaml, until, workflow_yaml, Workroom


def goals(base, others):
    """Goals: files of an organization that group work across its projects. A task is put in one when it is made or
    later; its agent is told the goal's notes as they were then; an item another item made is in that item's goal;
    a paused goal takes no new work; with messages.reach goal an agent reaches the items of its goal in the
    organization's other projects, and no other project's; every change is in the record."""
    home = base / "h-goals"
    # A settings folder of its own: the built-in organization's goals are beside its settings file.
    cfg = base / "goal-settings" / "config.toml"
    root = cfg.parent
    root.mkdir(parents=True)
    h = Workroom(home, {"WORKROOM_CONFIG": str(cfg)})
    h.start(); others.append(h)
    goal_file = lambda id: root / "goals" / f"{id}.md"
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-goal-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-goal-b"))})["id"]
    con = lambda: sqlite3.connect(home / "workroom.db")

    def row(tid):
        c = con(); c.row_factory = sqlite3.Row
        r = dict(c.execute("SELECT goal, goal_name, goal_notes, project_id, parent_id FROM tasks WHERE id = ?", (tid,)).fetchone())
        c.close()
        return r

    # Making goals: a file each, in the organization's goals/ folder; what cannot be one is refused, nothing written.
    check(h.ok("GET", "/api/orgs/default/goals")["goals"] == [] and h.ok("GET", "/api/goals")["goals"] == [],
          "with no goals folder there are no goals")
    refused = []
    for body, status, why in (({"name": ""}, 400, "needs a name"), ({"name": "a\nb"}, 400, "one line"),
                              ({"name": "X", "status": "maybe"}, 400, "status is active, paused, done")):
        got, said = h.call("POST", "/api/orgs/default/goals", body)
        refused.append((got == status and why in said.get("error", "")) or (body, got, said))
    check(all(r is True for r in refused) and h.call("POST", "/api/orgs/nobody/goals", {"name": "X"})[0] == 404,
          "a goal that cannot be is refused, and an organization that is not there takes none", str([r for r in refused if r is not True]))
    made = h.ok("POST", "/api/orgs/default/goals", {"name": "Front-end design", "about": "One design system", "notes": "goal-note-one"})
    f = goal_file("front-end-design")
    check(made["goal"]["id"] == "front-end-design" and made["goal"]["status"] == "active" and f.exists()
          and f.read_text() == "---\nschema_version: 1\nname: Front-end design\nabout: One design system\nstatus: active\n---\n\ngoal-note-one\n",
          "a new goal is a file named after it in the organization's goals folder", f.read_text() if f.exists() else str(made))
    again = h.ok("POST", "/api/orgs/default/goals", {"name": "Front-end design"})
    check(again["goal"]["id"] == "front-end-design-2", "a second goal of one name gets a file of its own", str(again))
    h.ok("POST", "/api/orgs/default/goals/front-end-design-2/remove")
    check(not goal_file("front-end-design-2").exists() and h.call("POST", "/api/orgs/default/goals/front-end-design-2/remove")[0] == 404,
          "a removed goal's file is gone; removing it again finds nothing")

    # A task put in a goal keeps its name and notes; its agent is told them, after the organization's.
    t1 = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Tokens", "prompt": "argv", "goal": "front-end-design"})
    check(t1["goal"] == "front-end-design" and t1["goal_name"] == "Front-end design" and t1["goal_notes"] == "goal-note-one",
          "a task made in a goal keeps the goal and its notes in its own row", json.dumps({k: t1.get(k) for k in ("goal", "goal_name", "goal_notes")}))
    h.ok("POST", "/api/orgs/default/goals/front-end-design", {"name": "Front-end design", "about": "One design system", "notes": "goal-note-two"})
    h.ok("POST", f"/api/tasks/{t1['id']}/start"); v = h.wait(t1["id"], idle)
    args = [x for x in says(v) if x.startswith("args: ")]
    check(len(args) == 1 and "goal-note-one" in args[0] and "goal-note-two" not in args[0] and '"Front-end design"' in args[0],
          "the agent is told its goal and the notes it was given, not a later change of the file", str(args)[-400:])
    plain = h.new_task(pa, "argv", title="No goal", start=True)
    v = h.wait(plain, idle)
    check(not any("goal-note" in x or "part of the person's goal" in x for x in says(v)), "a task in no goal is told of none", str(says(v))[-300:])
    status, said = h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x", "goal": "nobody"})
    check(status == 400 and "no goal" in said.get("error", ""), "a task is not put in a goal that is not there", str(said))

    # Moving a task into a goal and out; a paused goal takes no new task; a chat is in none.
    h.ok("POST", f"/api/tasks/{plain}/goal", {"goal": "front-end-design"})
    check(row(plain)["goal"] == "front-end-design" and row(plain)["goal_notes"] == "goal-note-two",
          "a task is put in a goal later with the goal's notes as they are then", str(row(plain)))
    h.ok("POST", f"/api/tasks/{plain}/goal", {"goal": ""})
    check(row(plain)["goal"] == "" and row(plain)["goal_notes"] == "", "and taken out again", str(row(plain)))
    h.ok("POST", "/api/orgs/default/goals/front-end-design", {"name": "Front-end design", "status": "paused", "notes": "goal-note-two"})
    s1, d1 = h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x", "goal": "front-end-design"})
    s2, d2 = h.call("POST", f"/api/tasks/{plain}/goal", {"goal": "front-end-design"})
    check(s1 == 400 and "paused" in d1.get("error", "") and s2 == 400 and "paused" in d2.get("error", "") and row(plain)["goal"] == "",
          "a paused goal takes no new task, made or moved", f"{d1} {d2}")
    h.ok("POST", "/api/orgs/default/goals/front-end-design", {"name": "Front-end design", "status": "active", "notes": "goal-note-two"})
    chat = h.ok("POST", "/api/chats", {"prompt": "argv"})
    check(h.call("POST", "/api/chats", {"prompt": "argv", "goal": "front-end-design"})[0] == 400
          and h.call("POST", f"/api/tasks/{chat['id']}/goal", {"goal": "front-end-design"})[0] == 400,
          "a quick chat belongs to no goal")
    h.wait(chat["id"], idle)

    # An item another item's workflow made is in that item's goal.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("piece", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done"))})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("fan", "split",
        step_yaml("split", "Splitting", "active", on={"enter": ["create_items: [{title: Piece, workflow: piece}]", "move_to: gather"]}),
        step_yaml("gather", "Gathering", "waiting"))})
    parent = h.new_task(pb, "say ready", title="Fans out", workflow="fan", goal="front-end-design")
    kid = until(lambda: next((k["id"] for k in h.task(parent)["workflow"]["children"]), None), "the made item")
    check(row(kid)["goal"] == "front-end-design" and row(kid)["goal_notes"] == "goal-note-two" and row(kid)["project_id"] == pb,
          "an item another item's workflow made is in that item's goal", str(row(kid)))

    # The roll-up: each goal with how many of its tasks are open and finished, across projects.
    listed = h.ok("GET", "/api/goals")["goals"]
    check([(g["id"], g["org"], g["open"], g["finished"], g["ok"]) for g in listed] == [("front-end-design", "default", 3, 0, True)],
          "GET /api/goals lists each goal with its organization and how many of its tasks are open", json.dumps(listed)[:400])
    wrong = goal_file("by-hand")
    wrong.write_text("---\nschema_version: 1\nname: By hand\nlead: boss\n---\n")
    by = {g["id"]: g for g in h.ok("GET", "/api/orgs/default/goals")["goals"]}
    check(by["by-hand"]["ok"] is False and "lead" in by["by-hand"]["problem"]
          and h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x", "goal": "by-hand"})[0] == 400,
          "a goal file written by hand with a key Workroom does not know is said, and takes no task", json.dumps(by.get("by-hand")))

    # Messages across projects only through the goal, and only with messages.reach goal.
    a = h.new_task(pa, "say ready", title="Goal item in A", goal="front-end-design", start=True)
    b_in = h.new_task(pb, "say ready", title="Goal item in B", goal="front-end-design", start=True)
    b_out = h.new_task(pb, "say ready", title="Other item in B", start=True)
    for t in (a, b_in, b_out):
        h.wait(t, idle)

    def peers(tid):
        before = len(h.task(tid)["turns"])
        h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": "wr list_peers {}"})
        v = h.wait(tid, lambda v: idle(v) and len(v["turns"]) > before)
        line = next((x for x in reversed(says(v)) if x.startswith("workroom said: ")), None)
        return {p["item"]: p["relation"] for p in json.loads(line[len("workroom said: "):]).get("peers", [])} if line else {"missing": says(v)[-3:]}

    seen = peers(a)
    check(b_in not in seen and b_out not in seen, "with messages.reach project no item of another project is reached, goal or not", str(seen))
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "goal"})
    consent = h.ok("GET", "/api/consent")
    check("messages.reach = goal" in json.dumps(consent), "\"Before you start\" names the goal reach", json.dumps(consent)[:300])
    h.ok("POST", "/api/consent", {"hash": consent["hash"]})
    seen = peers(a)
    check(seen.get(b_in) == "in your goal, in another project" and b_out not in seen and seen.get(plain) == "in your project",
          "with messages.reach goal an agent reaches its project's items and its goal's items in other projects, and no other", str(seen))
    seen = peers(b_out)
    check(a not in seen and seen.get(b_in) == "in your project", "an item in no goal reaches no other project", str(seen))
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "project"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

    # The record: each goal change by the person, a task's goal on task.create and task.goal, and the chain holds.
    acts = [(e["action"], e["detail"].get("id") or e["detail"].get("goal")) for e in h.entries() if e["action"].startswith("goal.") or e["action"] == "task.goal"]
    check(acts[:3] == [("goal.add", "front-end-design"), ("goal.add", "front-end-design-2"), ("goal.remove", "front-end-design-2")]
          and ("task.goal", "front-end-design") in acts and ("task.goal", "") in acts,
          "making, changing and removing goals, and moving a task between them, is in the record", str(acts))
    create = h.entries("task.create", task=t1["id"])[0]
    check(create["detail"]["goal"] == {"id": "front-end-design", "name": "Front-end design", "notes": "goal-note-one"},
          "task.create holds the goal and the notes its agent is given", json.dumps(create["detail"].get("goal")))
    check(h.ok("GET", "/api/record/verify?fresh=1").get("ok") is True, "and the record still checks from its first entry")

