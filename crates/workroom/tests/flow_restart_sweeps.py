"""The flow check's `restart_sweeps` part, in a Workroom of its own: `flow.py WORKROOM --only restart_sweeps` runs it alone.
What the parts share is in flowlib.py."""
import signal, sqlite3, time
from flowlib import check, idle, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


def restart_sweeps(base, others):
    """What would have followed while Workroom was stopped, and never did, follows at the next start: a task whose
    items all ended gets its children_done, and an idle item with a message that asks it something is started on it.
    A note that asks nothing still waits for the item's next turn. A message held for an item that ended is closed."""
    try:
        cfg = base / "rs-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        h = Workroom(base / "h-rs", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-rs"))})["id"]
        for text in (workflow_yaml("part", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done")),
                     workflow_yaml("fan", "split",
                                   step_yaml("split", "Splitting", "active", on={"enter": ['create_items: [{title: One, workflow: part}, {title: Two, workflow: part}]', "move_to: gather"]}),
                                   step_yaml("gather", "Gathering", "waiting", on={"children_done": ["move_to: all-done"]}),
                                   step_yaml("all-done", "All done", "done"))):
            h.ok("POST", "/api/orgs/default/workflows", {"text": text})
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        p = h.new_task(pa, "say hi", title="Fans out", workflow="fan")
        kids = [k["id"] for k in h.wait(p, at("gather"))["workflow"]["children"]]
        h.ok("POST", f"/api/tasks/{kids[0]}/move", {"step": "closed"})

        def started(title):
            tid = h.new_task(pa, "say ready", title=title, start=True)
            return tid
        asker, asked, noted = started("Asks"), started("Is asked"), started("Is told")
        for t in (asker, asked, noted):
            h.wait(t, idle)
        turns_of = lambda t: len(h.task(t)["turns"])
        told_before = turns_of(noted)
        h.kill(signal.SIGTERM)

        # While it is stopped: the last item ends (as it would have just before a stop, before its maker was looked
        # at), and a question and a note wait, as if sent as Workroom stopped.
        con = sqlite3.connect(h.home / "workroom.db")
        con.execute("UPDATE tasks SET step = 'closed' WHERE id = ?", (kids[1],))
        last_turn = con.execute("SELECT t.id FROM turns t JOIN sessions s ON t.session_id = s.id WHERE s.task_id = ? ORDER BY t.id DESC", (asker,)).fetchone()[0]
        for to, text, needs in ((asked, "say asked after the restart", 1), (noted, "say told after the restart", 0)):
            con.execute("INSERT INTO messages (from_task, from_turn, from_actor, from_name, to_task, text, needs_reply, state, created_ts) "
                        "VALUES (?, ?, 'agent', 'Asker', ?, ?, ?, 'waiting', ?)", (asker, last_turn, to, text, needs, int(time.time())))
        # And a message held for the person, for the item that has just ended: nobody closed it as it ended.
        stale = con.execute("INSERT INTO messages (from_task, from_turn, from_actor, from_name, to_task, text, needs_reply, state, why, created_ts) "
                            "VALUES (?, ?, 'agent', 'Asker', ?, 'say held for an ended item', 1, 'held', 'held: a long chain', ?)",
                            (asker, last_turn, kids[1], int(time.time()))).lastrowid
        # And "always allow" answers an earlier version took, whose words let any code through, beside ones that do not.
        for owner, words in ((asker, "python3"), (asker, "bash -lc"), (asker, "sudo bash"), (asker, "cargo test")):
            con.execute("INSERT INTO rules (task_id, tool, prefix, created_ts) VALUES (?, 'Bash', ?, 0)", (owner, words))
        for words in ("perl", "env python3", "ls"):
            con.execute("INSERT INTO project_rules (project_id, tool, prefix, created_ts) VALUES (?, 'acp:execute', ?, 0)", (pa, words))
        con.commit(); con.close()

        h.start()
        con = sqlite3.connect(h.home / "workroom.db")
        kept = sorted(r[0] for r in con.execute("SELECT prefix FROM rules WHERE prefix != '' UNION ALL SELECT prefix FROM project_rules"))
        con.close()
        dropped = sorted((e["detail"].get("scope"), e["detail"].get("prefix")) for e in h.entries("permission.rule_dropped"))
        check(kept == ["cargo test", "ls"]
              and dropped == [("project", "env python3"), ("project", "perl"), ("task", "bash -lc"), ("task", "python3"), ("task", "sudo bash")],
              "an \"always allow\" saved before, whose words let any code through, is taken out at the start, each in the record",
              str(kept) + str(dropped))
        told = [e["data"]["text"] for e in h.task(asker)["events"] if e["kind"] == "note" and "always allow" in e["data"].get("text", "")]
        check(len(told) == 3 and all("any code" in x for x in told)
              and 'commands that start with "ls"' in [a["words"] for a in next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == pa)["allowed"]],
              "the task it was given in says so, and the project still lists what it kept", str(told)[:400])
        v = h.wait(p, at("all-done"))
        check(v["task"]["step"] == "all-done", "a task whose items all ended while Workroom was stopped gets its children_done at the next start", v["task"]["step"])
        st = h.ok("GET", "/api/state")
        sent = [m for m in h.ok("GET", f"/api/tasks/{asker}/messages")["messages"] if m["id"] == stale]
        check(sent and sent[0]["state"] == "dropped" and "ended before" in sent[0]["why"]
              and stale not in [m["id"] for m in st["held_messages"]]
              and [t["messages_held"] for t in st["tasks"] if t["id"] == kids[1]] == [0]
              and h.call("POST", f"/api/messages/{stale}/release")[0] == 409,
              "a message held for an item that ended is closed at the next start, with why, and leaves Needs you",
              str(sent)[:300] + str(st["held_messages"])[:300])
        v = h.wait(asked, lambda v: idle(v) and len(v["turns"]) >= 2, secs=60)
        check(any("asked after the restart" in x for x in says(v)),
              "an idle item with a waiting question is started on it at the next start", str(says(v)[-3:]))
        time.sleep(1)
        check(turns_of(noted) == told_before and idle(h.task(noted)),
              "a note that asks nothing still waits for the item's next turn", str(h.task(noted)["turns"])[:300])
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the restart sweep checks could not run to their end", f"{type(e).__name__}: {str(e)[:400]}")
