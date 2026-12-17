"""The flow check's `agent_switch` part, in a Workroom of its own: `flow.py WORKROOM --only agent_switch` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, idle, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


def agent_switch(base, others):
    """A turn that no step's action starts (a person's message, a start by hand) is taken by the agent of the step
    the item is in. That agent is put on the item, and told what it takes over, only when the turn really starts:
    a turn that a budget refuses changes nothing, and the next one that starts is told."""
    try:
        cfg = base / "as-settings" / "config.toml"
        (cfg.parent / "agents").mkdir(parents=True)
        (cfg.parent / "agents" / "helper.md").write_text("---\nname: Helper\nabout: Takes the second step\nkind: claude\nmode: ask\n---\nHelp.\n")
        h = Workroom(base / "h-as", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-as"))})["id"]
        entries = lambda task, action: [e for e in h.ok("GET", f"/api/record?task={task}&limit=2000")["entries"] if e["action"] == action]
        notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("handover", "first",
            step_yaml("first", "First", "active"),
            step_yaml("second", "Second", "active", agent="helper"),
            step_yaml("finished", "Finished", "done"))})

        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("helped", "work",
            step_yaml("work", "Work", "active", agent="helper"),
            step_yaml("finished", "Finished", "done"))})

        # A first start by hand on a step that names an agent: that agent takes the turn, and is not told of an agent
        # before it (there was none) nor given the prompt twice.
        a = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Fresh", "prompt": "heard", "workflow": "helped"})["id"]
        h.ok("POST", f"/api/tasks/{a}/start")
        v = h.wait(a, idle)
        took = entries(a, "task.agent")
        check(says(v)[-1] == "heard: heard" and not any("Another agent" in x for x in says(v))
              and len(took) == 1 and took[0]["detail"]["agent"] == "helper" and took[0]["detail"]["told"] == ""
              and any(n == "Helper takes this turn, as the agent of the step the item is in." for n in notes(v))
              and not any("the agent that worked last" in n for n in notes(v)),
              "a first start by hand on a step with an agent says nothing of an agent before it, and gives the prompt once",
              json.dumps({"says": says(v), "took": [e["detail"] for e in took], "notes": notes(v)})[:900])

        # An item worked on by its own agent, then moved to a step whose agent is another: the person's message there
        # is refused by a budget. Nothing of the other agent stays on the item, nothing says it took a turn.
        b = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Handed over", "prompt": "heard", "workflow": "handover"})["id"]
        h.ok("POST", f"/api/tasks/{b}/start")
        v = h.wait(b, idle)
        first_conversation = v["sessions"][0]["agent_session"]
        check(says(v)[-1] == "heard: heard" and entries(b, "task.agent") == [] and first_conversation != "",
              "an item's first turn on a step that names no agent is its own agent's, told nothing more than its prompt", json.dumps(says(v)))
        h.ok("POST", f"/api/tasks/{b}/move", {"step": "second"})
        h.wait(b, rested)
        h.ok("POST", "/api/budgets", {"id": "per-item", "scope": "item", "measure": "turns", "limit": 1, "period": "day"})
        status, said = h.call("POST", f"/api/tasks/{b}/prompt", {"text": "heard"})
        v = h.task(b)
        check(status == 409 and "per-item" in said.get("error", "") and len(v["turns"]) == 1
              and entries(b, "task.agent") == [] and not any("takes this turn" in n for n in notes(v))
              and v["task"]["agent_on"] is None and v["sessions"][0]["agent_session"] == first_conversation,
              "a turn a budget refuses puts no other agent on the item, keeps its conversation, and says no agent took it",
              json.dumps({"status": status, "said": said, "agent_on": v["task"]["agent_on"],
                          "notes": notes(v)[-3:], "conversation": v["sessions"][0]["agent_session"]})[:900])
        h.ok("POST", "/api/budgets/per-item", {"limit": 10})
        h.ok("POST", f"/api/tasks/{b}/prompt", {"text": "heard"})
        v = h.wait(b, lambda v: idle(v) and len(v["turns"]) == 2)
        took = entries(b, "task.agent")
        told = took[0]["detail"]["told"] if took else ""
        check(len(took) == 1 and took[0]["detail"]["agent"] == "helper" and v["task"]["agent_on"] == {"agent": "helper", "name": "Helper"}
              and told.startswith("Another agent worked on this item before you") and told.endswith("The item: Handed over")
              and says(v)[-1].startswith("heard: [Workroom] Another agent worked on this item before you")
              and v["sessions"][0]["agent_session"] not in ("", first_conversation)
              and sum("takes this turn" in n for n in notes(v)) == 1,
              "the next turn that starts is the step's agent's, in a new conversation, told what it takes over (and not the prompt again, which is its message): the refused one did not use that up",
              json.dumps({"took": [e["detail"] for e in took], "says": says(v)[-2:], "agent_on": v["task"]["agent_on"], "notes": notes(v)[-3:]})[:900])
    except Exception as e:
        check(False, f"the agent_switch part ran to its end ({type(e).__name__}: {e})")
