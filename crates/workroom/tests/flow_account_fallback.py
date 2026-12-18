"""The flow check's `account_fallback` part, in a Workroom of its own: `flow.py WORKROOM --only account_fallback` runs it alone.
What the parts share is in flowlib.py."""
import os, signal, time
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, says, Workroom


def two_accounts(base, name, others):
    """A Workroom with the default sign-in and an account `b` with a sign-in of its own, `agent.fallback` claude,b."""
    me = base / f"{name}-home"
    for file, text in ((me / ".claude" / ".credentials.json", "default sign-in\n"), (me / "logins" / "b" / ".credentials.json", "sign-in of b\n")):
        file.parent.mkdir(parents=True); file.write_text(text)
    home, repo, cfg = base / f"h-{name}", new_repo(base / f"repo-{name}"), base / f"{name}-settings" / "config.toml"
    h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
    h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
    h.start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    return h, project


def account_fallback(base, others):
    """With agent.fallback, an item whose account reached its usage limit goes on at once with the next account of the
    list, in a new conversation in the same work; without it, it waits for the reset."""
    try:
        later = [always_limited(base, others), other_refuses(base, others), other_kind(base, others)]
        h, project = two_accounts(base, "fallback", others)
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
        h.kill(signal.SIGTERM)
        for finish in later:
            finish()
    except Exception as e:
        check(False, "the fallback checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


def always_limited(base, others):
    """Both accounts of the list are limited every time: the cut turn starts again once, on the other account, and is
    not sent back and forth between them. Returns what checks it at the end."""
    h, project = two_accounts(base, "fallback2", others)
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    t = h.new_task(project, "limitalways 1\nsay never", title="Limited everywhere", start=True)

    def finish():
        try:
            h.wait(t, lambda v: len(v["turns"]) >= 2 and idle(v), secs=60)
            # Both accounts' rests (5 s at least) and the 15 s after a reset have passed: a bounce would have come.
            time.sleep(25)
            v = h.task(t)
            check([x["state"] for x in v["turns"]] == ["failed", "failed"] and v["task"]["resumes_at"] is None
                  and len(record_of(h, t, "task.account_fallback")) == 1 and v["turns"][1]["prompt"].count("The request was:") == 1,
                  "a turn started again on the next account after a limit, and cut there too, is not started again a second time",
                  str([(x["state"], x["prompt"][:80]) for x in v["turns"]]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of two limited accounts could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish


def other_refuses(base, others):
    """The next account's budget is used up: the item is not moved (nothing in the record, its account and its
    conversation as they were), and its cut turn starts again at its own account's reset. Returns what checks it at
    the end."""
    h, project = two_accounts(base, "fallback3", others)
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    h.ok("POST", "/api/budgets", {"id": "b-turns", "scope": "account:b", "measure": "turns", "limit": 1, "period": "day", "tz": "UTC"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    used = h.new_task(project, "say the one turn of b", title="Uses b", kind="b", start=True)
    h.wait(used, lambda v: idle(v) and v["turns"])
    t = h.new_task(project, "say first", title="Stays", start=True)
    v0 = h.wait(t, lambda v: idle(v) and v["turns"])
    conversation = v0["sessions"][0]["agent_session"]
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "limit 8 default sign-in\nwritenow stayed.txt ok"})
    # Looked at now, before the reset starts the turn again.
    v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v) and v["task"]["resumes_at"], secs=30)
    refused = (v, record_of(h, t, "task.account_fallback"))

    def finish():
        try:
            v, moved = refused
            check(not moved and v["task"]["kind"] in ("", "claude")
                  and v["sessions"][0]["agent_session"] == conversation
                  and not any("goes on as" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
                  "a move to an account whose budget refuses the turn is not made: no record of it, the item's account and conversation as they were",
                  str(moved) + str(v["task"].get("kind")) + str(v["sessions"][0]["agent_session"]))
            v = h.wait(t, lambda v: len(v["turns"]) == 3 and idle(v), secs=60)
            check(v["turns"][-1]["state"] == "done" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["stayed.txt"],
                  "the cut turn the next account refused starts again at its own account's reset", str([x["state"] for x in v["turns"]]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of a refused move could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish


def other_kind(base, others):
    """The next account is another kind of agent: the item's model and thinking level, which name Claude Code's, are
    left to the new program's own. Returns what checks it at the end."""
    bin_dir = base / "fallback-bin"; bin_dir.mkdir()
    (bin_dir / "copilot").symlink_to(FAKE_ACP)
    fake_home = base / "fallback4-home"; fake_home.mkdir()
    repo, cfg = new_repo(base / "repo-fallback4"), base / "fallback4-settings.toml"
    cfg.write_text(f'[projects."{repo}"]\nagent.egress = ""\n')
    h = Workroom(base / "h-fallback4", {"WORKROOM_CONFIG": str(cfg), "HOME": str(fake_home), "PATH": f"{bin_dir}:{os.environ['PATH']}",
                                        "WORKROOM_AGENT_KINDS": "copilot"}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,copilot"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    t = h.new_task(project, "limit 600\nwritenow other.txt ok", title="Moves to Copilot", model="opus", effort="high", start=True)

    def finish():
        try:
            v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=60)
            notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
            check(v["task"]["kind"] == "copilot" and v["task"]["model"] == "" and v["task"]["effort"] == ""
                  and v["turns"][-1]["state"] == "done" and not any("names the model opus" in n for n in notes)
                  and any("another kind of agent" in n for n in notes),
                  "an item moved to another kind of agent leaves Claude Code's model and thinking level to the new program's own",
                  str({k: v["task"].get(k) for k in ("kind", "model", "effort", "mode")}) + str(notes[-3:]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of a move to another kind of agent could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish
