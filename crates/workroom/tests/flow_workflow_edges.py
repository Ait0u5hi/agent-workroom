"""The flow check's `workflow_edges` part, in a Workroom of its own: `flow.py WORKROOM --only workflow_edges` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, time
from flowlib import check, idle, new_repo, rested, says, step_yaml, until, workflow_yaml, Workroom


def workflow_edges(base, others):
    """Where a workflow's own run meets a turn, a person's hand or an item's end: what the items an item made set off
    waits for a turn that runs, and is not lost when the item comes into a step after they ended."""
    try:
        cfg = base / "we-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmodel: opus\n---\nbuild-rule\n")
        h = Workroom(base / "h-we", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-we"))})["id"]
        new = lambda title, workflow, prompt="say hi": h.new_task(pa, prompt, title=title, workflow=workflow)
        # A move by hand while the workflow still finishes what followed a turn is refused with "wait for it": the view
        # can say the task is at rest a moment before the workflow takes the turn's end up. Wait, as a person would.
        def move(task, step):
            def once():
                status, said = h.call("POST", f"/api/tasks/{task}/move", {"step": step})
                if status == 409 and "workflow is acting on it now" in said.get("error", ""):
                    return None
                assert status == 200, f"POST /api/tasks/{task}/move gave {status}: {said}"
                return said
            return until(once, f"task {task}'s workflow to let it move to {step}")
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        add = lambda text: h.ok("POST", "/api/orgs/default/workflows", {"text": text})
        add(workflow_yaml("piece", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done")))

        # The items end while the agent of the item that made them is at work: children_done waits for its turn to end.
        add(workflow_yaml("busy", "split",
            step_yaml("split", "Splitting", "active", on={"enter": ["create_items: [{title: Piece, workflow: piece}]", "start_agent"],
                                                           "children_done": ["start_agent"]}),
            step_yaml("end", "End", "done")))
        b = new("Busy maker", "busy", "sleep 4\nsay first")
        v = h.wait(b, lambda v: v["task"]["state"] == "working" and v["workflow"]["children"])
        move(v["workflow"]["children"][0]["id"], "closed")
        v = h.wait(b, lambda v: rested(v) and len(v["turns"]) == 2, secs=60)
        late = h.acted(b, "start_agent")
        check(not v["workflow"]["needs_person"] and [t["state"] for t in v["turns"]] == ["done", "done"]
              and [(e["detail"]["by"], e["detail"]["result"]) for e in late] == [("create", "started"), ("children_done", "started")]
              and h.entries("workflow.flag", task=b) == [],
              "the items an item made end while its agent is at work: what follows waits for the turn to end and then runs, not refused over it",
              json.dumps([v["workflow"]["why"], [e["detail"] for e in late]])[:600])

        # The items end before the item comes into the step that listens for that: the list runs when it comes.
        add(workflow_yaml("later", "split",
            step_yaml("split", "Splitting", "active", on={"enter": ["create_items: [{title: Early piece, workflow: piece}]"]}),
            step_yaml("gather", "Gathering", "waiting", on={"children_done": ["move_to: end"]}),
            step_yaml("end", "End", "done")))
        g = new("Late gatherer", "later")
        v = h.wait(g, lambda v: rested(v) and v["workflow"]["children"])
        move(v["workflow"]["children"][0]["id"], "closed")
        time.sleep(0.5)  # the item must NOT move before it is in the step: give a move the time to show
        still = h.task(g)["task"]["step"]
        move(g, "gather")
        v = h.wait(g, at("end"), secs=20)
        last = h.entries("task.move", task=g)[-1]["detail"]
        check(still == "split" and (last["from"], last["to"], last["by"]) == ("gather", "end", "children_done"),
              "an item moved into a step that listens for children_done after its items all ended runs that list then, not never",
              json.dumps(last)[:400])

        # A message written while the workflow's agent is at work waits, then goes by the workflow's rules.
        add(workflow_yaml("chat", "work",
            step_yaml("work", "Working", "active", on={"enter": ["start_agent"], "comment": ["start_agent"]}),
            step_yaml("end", "End", "done")))
        c = new("Talks later", "chat", "sleep 3\nsay working")
        h.wait(c, lambda v: v["task"]["state"] == "working")
        queued = h.prompt(c, "say queued hello")
        v = h.wait(c, lambda v: rested(v) and len(v["turns"]) == 2 and not v["queued"], secs=60)
        told = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        check(queued.get("queued_now") and [(e["actor"], e["detail"]["text"]) for e in h.entries("task.comment", task=c)] == [("person", "say queued hello")]
              and [e["detail"]["by"] for e in h.acted(c, "start_agent")] == ["create", "comment"] and "The person wrote:\n\nsay queued hello" in told[-1],
              "a message that waited for the workflow's turn goes through the step's comment list when the turn ends, as one written then would",
              json.dumps([told, [e["detail"] for e in h.acted(c, "start_agent")]])[:700])
        add(workflow_yaml("ask", "work",
            step_yaml("work", "Working", "active", on={"enter": ["start_agent"], "turn_end": ["wait_for_person"]}, outcomes={"ok": "end"}),
            step_yaml("end", "End", "done")))
        k = new("Asks me", "ask", "sleep 3\nsay asking")
        h.wait(k, lambda v: v["task"]["state"] == "working")
        late = h.prompt(k, "say late note")["queued_now"]
        v = h.wait(k, lambda v: rested(v) and v["workflow"]["waiting"], secs=60)
        time.sleep(1)  # the waiting message must NOT go by itself: give it the time it would take to go
        v = h.task(k)
        kept = (len(v["turns"]), [q["text"] for q in v["queued"]], v["workflow"]["waiting"])
        h.ok("POST", f"/api/tasks/{k}/queued/{late}/now")
        v = h.wait(k, lambda v: rested(v) and len(v["turns"]) == 2 and not v["queued"], secs=60)
        check(kept == (1, ["say late note"], True) and any("late note" in t for t in says(v)),
              "a message that waited is not sent by itself into an item whose step waits for the person: it stays in the line, and goes when the person sends it",
              str(kept))

        # Another agent asks the item something while its workflow runs a command on it: the wake is refused then
        # ("its workflow is acting on it"), and the end of the run looks again, as the end of a turn does.
        add(workflow_yaml("slowcmd", "rest",
            step_yaml("rest", "Resting", "backlog"),
            step_yaml("run", "Running", "active", on={"enter": ['run_command: { run: ["sleep", "3"], timeout: 30 }']}, outcomes={"ok": "after"}),
            step_yaml("after", "After", "active"),
            step_yaml("end", "End", "done")))
        w = new("Asked while it runs", "slowcmd", "say ready")
        h.ok("POST", f"/api/tasks/{w}/start")
        h.wait(w, lambda v: idle(v) and v["turns"])
        move(w, "run")
        h.wait(w, lambda v: (v["workflow"]["running"] or {}).get("action") == "run_command")
        asker = h.new_task(pa, f'wr send_message {{"to": {w}, "needs_reply": true, "text": "say answered after the run"}}', title="Asks it", start=True)
        va = h.wait(asker, lambda v: idle(v) and v["turns"])
        refused = " ".join(says(va))
        v = h.wait(w, lambda v: v["task"]["step"] == "after" and idle(v) and len(v["turns"]) == 2, secs=30)
        check("workflow is acting on it" in refused and v["turns"][1]["prompt"].startswith("Started by message"),
              "a question another agent sends while the item's workflow runs a command wakes the item when that run ends, not never",
              refused[-300:] + str([t["prompt"][:60] for t in v["turns"]]))

        # A step's agent that cannot start leaves nothing of itself on the item: its agent and conversation stay.
        (root / "prompts").mkdir(exist_ok=True)
        (root / "prompts" / "gone.md").write_text("Review it.\n")
        add(workflow_yaml("gone", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("review", "Reviewing", "active", agent="builder", prompt="prompts/gone.md", on={"enter": ["start_agent"]}),
            step_yaml("end", "End", "done")))
        n = new("Keeps its agent", "gone", "say mine")
        (root / "prompts" / "gone.md").unlink()
        h.ok("POST", f"/api/tasks/{n}/start")
        before = h.wait(n, lambda v: idle(v) and rested(v) and v["turns"] and v["sessions"][0]["agent_session"])
        move(n, "review")
        v = h.wait(n, lambda v: rested(v) and v["workflow"]["needs_person"])
        keys = ("kind", "named_agent", "agent_name", "agent_notes", "model", "effort", "mode", "agent_on")
        check("prompts/gone.md" in v["workflow"]["why"] and [v["task"][k] for k in keys] == [before["task"][k] for k in keys]
              and v["sessions"][0]["agent_session"] == before["sessions"][0]["agent_session"] and len(v["turns"]) == 1,
              "a step's agent whose prompt cannot be read is not started, and the item keeps the agent, model and conversation it had",
              json.dumps([v["workflow"]["why"], {k: v["task"][k] for k in keys}])[:600])

        # A task that ends by a merge leaves no copy behind: not its check's, and not the one its commands ran on.
        add(workflow_yaml("cmd", "run",
            step_yaml("run", "Running", "active", on={"enter": ["start_agent"], "turn_end": ['run_command: { run: ["test", "-f", "a.txt"], timeout: 30 }']},
                      outcomes={"ok": "ready", "failed": "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}),
            step_yaml("end", "End", "done")))
        m = new("Merged after a command", "cmd", "writenow a.txt hi")
        v = h.wait(m, at("ready"), secs=60)
        copy = pathlib.Path(h.home) / "check-copies" / f"w{m}"
        had = copy.is_dir() and [e["detail"]["result"] for e in h.acted(m, "run_command")] == ["ok"]
        assert h.finish(m)[0] == 200
        v = h.task(m)
        check(had and v["task"]["state"] == "merged" and not copy.exists() and not (pathlib.Path(h.home) / "check-copies" / f"w{m}.index").exists(),
              "a merged task's command copy is removed with it, as a discarded one's is", f"had={had} state={v['task']['state']} left={copy.exists()}")
    except Exception as e:
        import traceback
        check(False, "the workflow edge checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
