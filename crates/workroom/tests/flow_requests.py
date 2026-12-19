"""The flow check's `requests` part, in a Workroom of its own: `flow.py WORKROOM --only requests` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import check, idle, new_repo, says, Workroom


def requests(base, others):
    """Requests between goals: a task asks another goal for work. The request is a task made in that goal, in the
    project named, and the task that asks waits on it (a link). When the request's task ends, its summary is the
    answer: kept with the request, told in the asking task's conversation and given to its agent, which starts on it
    when idle. A discarded request is declined. What cannot be asked is refused. An agent never asks by itself: it
    proposes, and the person's Start makes the request. Every request made and answered is in the record."""
    h = Workroom(base / "h-requests").start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-req-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-req-b"))})["id"]
    for name in ("Product", "Design system"):
        h.ok("POST", "/api/orgs/default/goals", {"name": name})
    h.ok("POST", "/api/orgs/default/goals", {"name": "Old work", "status": "done"})
    ask = lambda t, body: h.call("POST", f"/api/tasks/{t}/requests", body)
    turns = lambda v: sum(1 for e in v["events"] if e["kind"] == "prompt")

    asker = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Checkout page", "prompt": "say ready", "goal": "product"})["id"]
    h.ok("POST", f"/api/tasks/{asker}/start"); h.wait(asker, idle)

    # What cannot be asked.
    chat = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
    refused = [
        (ask(asker, {"project_id": pb, "title": "T", "prompt": "say x"}), 400, "goal is the id"),
        (ask(asker, {"goal": "no-such-goal", "project_id": pb, "title": "T", "prompt": "say x"}), 400, "no goal"),
        (ask(asker, {"goal": "old-work", "project_id": pb, "title": "T", "prompt": "say x"}), 400, "only an active goal"),
        (ask(asker, {"goal": "design-system", "project_id": pb, "title": "", "prompt": "say x"}), 400, "title"),
        (ask(chat, {"goal": "design-system", "project_id": pb, "title": "T", "prompt": "say x"}), 400, "quick chat"),
    ]
    bad = [(s, said, want) for (s, said), want, words in refused if s != want or words not in said.get("error", "")]
    check(not bad and h.entries("request.make") == [] and h.ok("GET", "/api/requests")["requests"] == [],
          "no goal, a goal that is not there or not active, no title, and a quick chat are refused, and nothing is made", str(bad))

    # Made by the person: a task in the goal asked, in the project named; the asker waits on it.
    made = h.ok("POST", f"/api/tasks/{asker}/requests", {"goal": "design-system", "project_id": pb, "title": "Button colours",
                                                         "prompt": "writenow colours.txt blue\nsay the colours are blue", "start": False})
    to = made["task"]
    task_to = h.task(to)["task"]
    links = h.ok("GET", f"/api/tasks/{asker}/links")
    listed = h.ok("GET", "/api/requests")["requests"]
    check(made["started"] is None and made["linked"] is None and task_to["project_id"] == pb and task_to["goal"] == "design-system"
          and task_to["state"] == "new" and links["blocked"] is True and [x["task"]["id"] for x in links["links"]] == [to]
          and [(r["from_task"], r["to_task"], r["from_goal"], r["to_goal"], r["status"], r["wait"]) for r in listed]
          == [(asker, to, "product", "design-system", "open", True)]
          and listed[0]["to_goal_name"] == "Design system" and listed[0]["from_title"] == "Checkout page",
          "a request is a task in the goal asked, in the project named, that the asker waits on, and the list says so", json.dumps([made, listed])[:600])
    rec = h.entries("request.make")
    notes = [e["data"]["text"] for e in h.task(asker)["events"] if e["kind"] == "note" and "Asked the goal" in e["data"].get("text", "")]
    check(len(rec) == 1 and rec[0]["actor"] == "person" and rec[0]["detail"]["goal"] == "design-system" and rec[0]["detail"]["to"] == to
          and rec[0]["detail"]["from"] == asker and rec[0]["detail"]["wait"] is True
          and notes == [f"Asked the goal “Design system” for “Button colours”: task {to}. This task waits for its answer."],
          "the request is in the record, by the person, and the asking task's conversation says it was made", str(rec) + str(notes))

    # Its task runs like any other; when it ends, the answer goes back to the asker, which starts on it.
    before = turns(h.task(asker))
    h.ok("POST", f"/api/tasks/{to}/start")
    h.wait(to, lambda v: idle(v) and "the colours are blue" in says(v))
    working = [r["status"] for r in h.ok("GET", "/api/requests")["requests"]]
    status, said = h.finish(to)
    v = h.wait(asker, lambda v: idle(v) and turns(v) > before)
    box = [m for m in h.ok("GET", f"/api/tasks/{asker}/messages")["messages"] if m["from_task"] == to]
    mine = h.ok("GET", f"/api/tasks/{asker}/requests")["requests"]
    check(status == 200 and working == ["needs_input"] and len(box) == 1 and "the colours are blue" in box[0]["text"]
          and "Button colours" in box[0]["text"] and box[0]["state"] == "delivered"
          and [(r["status"], r["outcome"]) for r in mine] == [("done", "done")] and "the colours are blue" in mine[0]["answer"],
          "the request's task ended, its summary is the answer: kept with the request and given to the idle asker, which starts on it",
          json.dumps([status, said, working, box, mine])[:800])
    told = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "answered the request" in e["data"].get("text", "")]
    ans = h.entries("request.answer")
    check(told and "Button colours" in told[0] and len(ans) == 1 and ans[0]["actor"] == "workroom" and ans[0]["detail"]["outcome"] == "done"
          and len(ans[0]["detail"]["sha256"]) == 64 and h.ok("GET", f"/api/tasks/{asker}/links")["blocked"] is False,
          "the asker's conversation says the request was answered, the record has the answer's SHA-256, and nothing blocks the asker now", str(told) + str(ans))

    # A request whose task is discarded is declined; one that does not wait leaves the asker free.
    free = h.ok("POST", f"/api/tasks/{asker}/requests", {"goal": "design-system", "project_id": pb, "title": "Icons",
                                                          "prompt": "say icons", "wait": False, "start": False})
    side = [x["as"] for x in h.ok("GET", f"/api/tasks/{asker}/links")["links"] if x["task"]["id"] == free["task"]]
    blocked = h.ok("GET", f"/api/tasks/{asker}/links")["blocked"]
    h.ok("POST", f"/api/tasks/{free['task']}/discard")
    time.sleep(0.5)
    gone = next(r for r in h.ok("GET", f"/api/tasks/{asker}/requests")["requests"] if r["id"] == free["id"])
    declined = [m for m in h.ok("GET", f"/api/tasks/{asker}/messages")["messages"] if m["from_task"] == free["task"]]
    check(side == ["uses"] and blocked is False and (gone["status"], gone["outcome"]) == ("declined", "declined")
          and len(declined) == 1 and "declined" in declined[0]["text"],
          "a request that does not wait only links the asker as using it; discarded, it is declined and the asker is told", json.dumps([side, gone, declined])[:600])

    # An agent proposes asking a goal; nothing is made until the person starts it, which makes the request.
    h.prompt(asker, "wr propose_task " + json.dumps({"title": "Spacing scale", "prompt": "say spacing", "goal": "Design System",
                                                    "project": h.ok("GET", "/api/state")["projects"][1]["name"]}))
    v = h.wait(asker, lambda v: idle(v) and any(x.startswith("workroom said: Proposed as #") for x in says(v)))
    props = h.ok("GET", "/api/state")["proposals"]
    n_before = len(h.entries("request.make"))
    check(len(props) == 1 and props[0]["goal"] == "Design System" and n_before == 2,
          "an agent's proposal can name a goal; it waits for the person and makes no request", str(props))
    took = h.ok("POST", f"/api/proposals/{props[0]['id']}/accept", {"start": False})
    last = h.entries("request.make")[-1]
    check(took["request"] and h.task(took["task"])["task"]["goal"] == "design-system" and last["actor"] == "person"
          and last["detail"]["request"] == took["request"] and h.entries("proposal.accept")[-1]["detail"]["request"] == took["request"],
          "the person's Start makes the request, by the person, in the goal the agent named by its name", json.dumps([took, last])[:500])
