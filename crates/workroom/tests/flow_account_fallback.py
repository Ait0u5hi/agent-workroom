"""The flow check's `account_fallback` part, in a Workroom of its own: `flow.py WORKROOM --only account_fallback` runs it alone.
What the parts share is in flowlib.py."""
import signal
from flowlib import check, idle, new_repo, record_of, says, Workroom


def account_fallback(base, others):
    """With agent.fallback, an item whose account reached its usage limit goes on at once with the next account of the
    list, in a new conversation in the same work; without it, it waits for the reset."""
    try:
        me = base / "fallback-home"
        for file, text in ((me / ".claude" / ".credentials.json", "default sign-in\n"), (me / "logins" / "b" / ".credentials.json", "sign-in of b\n")):
            file.parent.mkdir(parents=True); file.write_text(text)
        home, repo, cfg = base / "h-fallback", new_repo(base / "repo-fallback"), base / "fallback-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
        h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        h.start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
        status, said = h.call("POST", "/api/settings", {"key": "agent.fallback", "value": "claude"})
        check(status == 400 and "two accounts or more" in said.get("error", ""), "a fallback list of one account is refused", str(said))
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        t = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Goes on elsewhere", "prompt": "limit 600 default sign-in\nheard\nwritenow moved.txt ok"})["id"]
        h.ok("POST", f"/api/tasks/{t}/start")
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=60)
        moved = record_of(h, t, "task.account_fallback")
        check([x["state"] for x in v["turns"]] == ["failed", "done"] and moved and moved[0]["from"] == "claude" and moved[0]["to"] == "b"
              and v["task"]["kind"] == "b" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["moved.txt"],
              "the item whose account hit its limit goes on at once as the next account of agent.fallback, and does the work",
              str([x["state"] for x in v["turns"]]) + str(moved) + str(v["task"].get("kind")))
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(any("goes on as Second plan" in n and "new conversation" in n for n in notes) and any("moved from the account claude" in x for x in says(v)),
              "the item and its agent are told it moved to the other account (the person by its label), in a new conversation", str(notes[-4:]) + str(says(v)[-3:]))
        t2 = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Starts elsewhere", "prompt": "say hello"})["id"]
        h.ok("POST", f"/api/tasks/{t2}/start")
        v2 = h.wait(t2, lambda v: idle(v) and v["turns"])
        check(v2["turns"][-1]["state"] == "done" and v2["task"]["kind"] == "b",
              "a new item on the resting account starts on the next account of the list instead of being refused", str(v2["task"].get("kind")))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the fallback checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
