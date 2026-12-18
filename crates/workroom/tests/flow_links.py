"""The flow check's `links` part, in a Workroom of its own: `flow.py WORKROOM --only links` runs it alone.
What the parts share is in flowlib.py."""
import sqlite3, time
from flowlib import check, new_repo, rested, step_yaml, workflow_yaml, Workroom


def links(base, others):
    """Links between tasks in any projects: one blocks, relates to or uses another. What cannot be a link is refused
    (a task linked to itself, the same link twice, a loop of tasks that would wait on each other, a quick chat). A
    task blocked by others is told as each ends, and its step's `unblocked` list runs once all have ended, not
    before; also when the last ended while Workroom was stopped. Every link made and taken away is in the record."""
    cfg = base / "links-settings" / "config.toml"
    cfg.parent.mkdir(parents=True)
    h = Workroom(base / "h-links", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-links-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-links-b"))})["id"]
    for text in (workflow_yaml("part", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done")),
                 workflow_yaml("waits", "hold",
                               step_yaml("hold", "Held", "waiting", on={"unblocked": ["move_to: go"]}),
                               step_yaml("go", "Going", "active"),
                               step_yaml("end", "End", "done"))):
        h.ok("POST", "/api/orgs/default/workflows", {"text": text})
    at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
    step_of = lambda t: h.task(t)["task"]["step"]
    link = lambda t, other, word: h.call("POST", f"/api/tasks/{t}/links", {"task": other, "as": word})
    move = lambda t, step: h.ok("POST", f"/api/tasks/{t}/move", {"step": step})

    a = h.new_task(pa, "say a", title="Schema", workflow="part")
    b = h.new_task(pb, "say b", title="API in the other project", workflow="part")
    c = h.new_task(pa, "say c", title="Page", workflow="waits")
    h.wait(c, at("hold"))

    # Made from either side; the page's state and the task's own list say the same.
    s1, l1 = link(c, a, "blocked_by")
    s2, l2 = link(b, c, "blocks")
    got = h.ok("GET", f"/api/tasks/{c}/links")
    state = [x for x in h.ok("GET", "/api/state")["links"] if x["to"] == c]
    check(s1 == s2 == 200 and (l1["from"], l1["to"], l1["kind"]) == (a, c, "blocks") and (l2["from"], l2["to"]) == (b, c)
          and got["blocked"] is True and sorted((x["as"], x["task"]["id"], x["task"]["ended"]) for x in got["links"]) == [("blocked_by", a, False), ("blocked_by", b, False)]
          and next(x for x in got["links"] if x["task"]["id"] == b)["task"]["project_id"] == pb
          and sorted((x["from"], x["kind"], x["ended"]) for x in state) == [(a, "blocks", False), (b, "blocks", False)],
          "a task is blocked by tasks in its own project and another, linked from either side, and both lists say so", str(got))
    seen_a = h.ok("GET", f"/api/tasks/{a}/links")["links"]
    check([(x["as"], x["task"]["id"]) for x in seen_a] == [("blocks", c)] and h.ok("GET", f"/api/tasks/{a}/links")["blocked"] is False,
          "the blocker sees the link from its side", str(seen_a))

    # What cannot be a link.
    chat = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
    refused = [
        (link(c, c, "blocks"), 400, "itself"),
        (link(c, a, "blocked_by"), 409, "already have"),
        (link(a, c, "blocked_by"), 409, "wait on the other"),
        (link(c, chat, "relates"), 400, "quick chat"),
        (link(c, a, "follows"), 400, "blocks, blocked_by"),
        (h.call("POST", f"/api/tasks/{c}/links", {"as": "relates"}), 400, "number of the other task"),
    ]
    d = h.new_task(pb, "say d", title="Loop end", workflow="part")
    link(c, d, "blocks")
    refused.append((link(a, d, "blocked_by"), 409, "wait on the other"))  # d waits on c, which waits on a
    bad = [(s, said) for (s, said), want, words in refused if s != want or words not in said.get("error", "")]
    check(not bad, "a task linked to itself, a link made twice, a loop through other tasks, a quick chat and a word that is no kind are refused", str(bad))
    check([{k: v for k, v in x["detail"].items() if k != "org"} for x in h.entries("link.add")] == [{"link": l1["id"], "from": a, "to": c, "kind": "blocks"},
                                                           {"link": l2["id"], "from": b, "to": c, "kind": "blocks"},
                                                           {"link": l2["id"] + 1, "from": c, "to": d, "kind": "blocks"}]
          and {e["actor"] for e in h.entries("link.add")} == {"person"},
          "each link made is in the record, by the person, and nothing refused is", str(h.entries("link.add")))

    # relates and uses only say something; taking one away is in the record.
    s, rel = link(a, b, "relates")
    s2, _ = link(b, a, "relates")
    h.ok("POST", f"/api/links/{rel['id']}/remove")
    check(s == 200 and s2 == 409 and h.call("POST", f"/api/links/{rel['id']}/remove")[0] == 404
          and [x["detail"]["kind"] for x in h.entries("link.remove")] == ["relates"],
          "relates is one link whichever side makes it; taking it away is in the record, and a link taken away is gone")

    # The blocked task is told as each blocker ends; its unblocked list runs when the last has, not before.
    move(a, "closed")
    time.sleep(0.6)
    held = step_of(c)
    notes = [e["data"]["text"] for e in h.task(c)["events"] if e["kind"] == "note" and "blocked this task" in e["data"].get("text", "")]
    move(b, "closed")
    h.wait(c, at("go"))
    last = h.entries("task.move", task=c)[-1]
    notes2 = [e["data"]["text"] for e in h.task(c)["events"] if e["kind"] == "note" and "blocked this task" in e["data"].get("text", "")]
    check(held == "hold" and len(notes) == 1 and "1 other task still blocks it" in notes[0]
          and (last["detail"]["by"], last["detail"]["principal"], last["detail"]["trigger"]) == ("unblocked", "links", "unblocked")
          and "Nothing blocks it now" in notes2[-1] and h.ok("GET", f"/api/tasks/{c}/links")["blocked"] is False,
          "a blocked task is told as each blocker ends, and its unblocked list runs once the last has ended, not before", str([held, notes2, last["detail"]]))

    # Moved back into the step, nothing runs again for the same blockers; a new blocker makes it wait anew.
    move(c, "hold")
    time.sleep(0.6)
    stays = step_of(c)
    e = h.new_task(pb, "say e", title="Late blocker", workflow="part")
    link(c, e, "blocked_by")
    time.sleep(0.4)
    waits = step_of(c)
    move(e, "closed")
    h.wait(c, at("go"))
    check(stays == "hold" and waits == "hold", "unblocked runs once for a set of blockers; a blocker linked later makes it wait, and its end runs the list again", str([stays, waits]))

    # A blocker that ended while Workroom was stopped: the blocked task gets its unblocked at the next start.
    f = h.new_task(pa, "say f", title="Ends while stopped", workflow="part")
    g = h.new_task(pb, "say g", title="Waits across a restart", workflow="waits")
    h.wait(g, at("hold"))
    link(f, g, "blocks")
    h.kill()
    con = sqlite3.connect(h.home / "workroom.db")
    con.execute("UPDATE tasks SET step = 'closed' WHERE id = ?", (f,))
    con.commit(); con.close()
    h.start()
    h.wait(g, at("go"))
    check(True, "a task whose last blocker ended while Workroom was stopped gets its unblocked at the next start")

    # A link to a discarded task is not shown; a discarded task takes no new link.
    x = h.new_task(pa, "say x", title="Dropped", workflow="part")
    link(x, g, "relates")
    h.ok("POST", f"/api/tasks/{x}/discard")
    check(all(l["task"]["id"] != x for l in h.ok("GET", f"/api/tasks/{g}/links")["links"]) and link(g, x, "relates")[0] == 409,
          "a discarded task's links are not shown, and it takes no new one")
