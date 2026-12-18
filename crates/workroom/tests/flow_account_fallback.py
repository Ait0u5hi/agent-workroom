"""The flow check's `account_fallback` part, in a Workroom of its own: `flow.py WORKROOM --only account_fallback` runs it alone.
What the parts share is in flowlib.py."""
import signal
from flowlib import check, idle, new_repo, record_of, says, step_yaml, workflow_yaml, Workroom


def account_fallback(base, others):
    """With agent.fallback, an item whose account reached its usage limit goes on at once with the next account of the
    list, in a new conversation in the same work; without it, it waits for the reset."""
    try:
        me = base / "fallback-home"
        for file, text in ((me / ".claude" / ".credentials.json", "default sign-in\n"), (me / "logins" / "b" / ".credentials.json", "sign-in of b\n"),
                           (me / "logins" / "c" / ".credentials.json", "sign-in of c\n")):
            file.parent.mkdir(parents=True); file.write_text(text)
        home, repo, cfg = base / "h-fallback", new_repo(base / "repo-fallback"), base / "fallback-settings" / "config.toml"
        (cfg.parent / "agents").mkdir(parents=True)
        (cfg.parent / "agents" / "helper.md").write_text("---\nname: Helper\nkind: claude\n---\nHelp.\n")
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
        h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        h.start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
        status, said = h.call("POST", "/api/settings", {"key": "agent.fallback", "value": "claude"})
        check(status == 400 and "two accounts or more" in said.get("error", ""), "a fallback list of one account is refused", str(said))
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        t = h.new_task(project, "limit 600 default sign-in\nheard\nwritenow moved.txt ok", title="Goes on elsewhere", start=True)
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=60)
        moved = record_of(h, t, "task.account_fallback")
        check([x["state"] for x in v["turns"]] == ["failed", "done"] and moved and moved[0]["from"] == "claude" and moved[0]["to"] == "b"
              and v["task"]["kind"] == "b" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["moved.txt"],
              "the item whose account hit its limit goes on at once as the next account of agent.fallback, and does the work",
              str([x["state"] for x in v["turns"]]) + str(moved) + str(v["task"].get("kind")))
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(any("goes on as Second plan" in n and "new conversation" in n for n in notes) and any("moved from the account claude" in x for x in says(v)),
              "the item and its agent are told it moved to the other account (the person by its label), in a new conversation", str(notes[-4:]) + str(says(v)[-3:]))
        t2 = h.new_task(project, "say hello", title="Starts elsewhere", start=True)
        v2 = h.wait(t2, lambda v: idle(v) and v["turns"])
        check(v2["turns"][-1]["state"] == "done" and v2["task"]["kind"] == "b",
              "a new item on the resting account starts on the next account of the list instead of being refused", str(v2["task"].get("kind")))

        # A step that names an agent of the resting account: the item goes on as the next account, and stays there in
        # its conversation for the follow-ups. The step's agent on the account the fallback chose is not another agent.
        add = lambda text: h.ok("POST", "/api/orgs/default/workflows", {"text": text})
        add(workflow_yaml("helped", "work", step_yaml("work", "Work", "active", agent="helper"), step_yaml("finished", "Finished", "done")))
        hp = h.new_task(project, "say first", title="Helped elsewhere", workflow="helped", start=True)
        v = h.wait(hp, lambda v: idle(v) and v["turns"])
        conversation = v["sessions"][0]["agent_session"]
        for n, text in ((2, "say second"), (3, "say third")):
            h.ok("POST", f"/api/tasks/{hp}/prompt", {"text": text})
            v = h.wait(hp, lambda v: idle(v) and len(v["turns"]) == n)
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check([x["state"] for x in v["turns"]] == ["done"] * 3 and v["task"]["kind"] == "b" and conversation != ""
              and v["sessions"][0]["agent_session"] == conversation and len(record_of(h, hp, "task.account_fallback")) == 1
              and sum("goes on as Second plan" in n for n in notes) == 1,
              "an item whose step names an agent of the resting account moves to the next account once, and its follow-ups go on there in the same conversation",
              str([x["state"] for x in v["turns"]]) + str(v["task"].get("kind")) + f" {conversation} {v['sessions'][0]['agent_session']} " + str(notes[-4:]))

        # The items an item made end while its turn runs; the turn is cut by a limit and its second try, on the next
        # account, is refused (a budget): no turn's end looks at the items then, so the refusal does.
        h.ok("POST", "/api/accounts", {"id": "c", "kind": "claude", "label": "Third plan", "login_dir": "~/logins/c", "offer": True})
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b,c"})
        add(workflow_yaml("piece", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done")))
        add(workflow_yaml("maker", "split",
            step_yaml("split", "Splitting", "active", on={"enter": ["create_items: [{title: Piece, workflow: piece}]", "start_agent"],
                                                           "children_done": ["move_to: end"]}),
            step_yaml("end", "End", "done")))
        h.ok("POST", "/api/budgets", {"id": "one-turn", "scope": "item", "measure": "turns", "limit": 1, "period": "day"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        mk = h.new_task(project, "sleep 4\nlimit 600 sign-in of b\nsay after", title="Maker", workflow="maker")
        v = h.wait(mk, lambda v: v["task"]["state"] == "working" and v["workflow"]["children"])
        h.ok("POST", f"/api/tasks/{v['workflow']['children'][0]['id']}/move", {"step": "closed"})
        v = h.wait(mk, lambda v: v["task"]["step"] == "end", secs=40)
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check([t["state"] for t in v["turns"]] == ["failed"] and any("could not be started again" in n and "one-turn" in n for n in notes)
              and h.entries("task.move", task=mk)[-1]["detail"]["by"] == "children_done",
              "the items an item made end during a turn whose second try is refused: what follows them runs once that try is refused, not never",
              str([t["state"] for t in v["turns"]]) + str(notes[-3:]))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the fallback checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
