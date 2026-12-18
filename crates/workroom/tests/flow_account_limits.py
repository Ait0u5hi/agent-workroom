"""The flow check's `account_limits` part, in a Workroom of its own: `flow.py WORKROOM --only account_limits` runs it alone.
What the parts share is in flowlib.py."""
import signal, time
from flowlib import check, idle, new_repo, record_of, says, Workroom


def account_limits(base, others):
    """An account that reached its usage limit rests until the limit resets: no turn starts on it meanwhile, and the
    turn it cut starts again by itself afterwards."""
    try:
        home, repo = base / "h-limit", new_repo(base / "repo-limit")
        h = Workroom(home).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t3 = h.new_task(project, "say first", title="Talks later", start=True)
        h.wait(t3, lambda v: idle(v) and v["turns"])
        # A refusal that a later event lifts (allowed again) is no limit: a turn that then fails for another reason
        # rests no account.
        tl = h.new_task(project, "ratelimit rejected\nratelimit allowed\nfail", title="Lifted", start=True)
        vl = h.wait(tl, lambda v: idle(v) and v["turns"])
        check(vl["turns"][-1]["state"] == "failed" and not record_of(h, tl, "account.rest")
              and not [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]],
              "a refused limit that a later event allows again, then a crash, rests no account", str(record_of(h, tl, "account.rest")))
        t = h.new_task(project, "limit 12\nwritenow after.txt ok", title="Cut by the limit", start=True)
        v = h.wait(t, lambda v: idle(v) and v["turns"])
        rest = record_of(h, t, "account.rest")
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        check(v["turns"][-1]["state"] == "failed" and len(rest) == 1 and rest[0]["kind"] == "five_hour"
              and 5 <= rest[0]["until"] - int(time.time()) <= 13 and any("reached its usage limit" in n and "starts this turn again" in n for n in notes),
              "a turn the account's usage limit refused says so, and the account rests until the time the program gave", str(rest) + str(notes[-2:]))
        account = rest[0]["account"]
        row = [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == account]
        check(row and row[0]["resting_until"] == rest[0]["until"] and row[0]["resting_kind"] == "five_hour",
              "the account shows until when it rests", str(row[:1]))
        t2 = h.new_task(project, "say hello", title="Waits")
        status, said = h.call("POST", f"/api/tasks/{t2}/start")
        check(status == 409 and "rests until" in said.get("error", "") and not h.task(t2)["turns"],
              "no other turn starts on the resting account, and the refusal says until when", str(said))
        q = h.ok("POST", f"/api/tasks/{t3}/prompt", {"text": "say later"})
        check(q.get("queued_now") and len(h.task(t3)["turns"]) == 1,
              "a message to an item on the resting account waits in its line instead of being refused", str(q.get("queued")))
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=90)
        check(v["turns"][-1]["state"] == "done" and "usage limit" in v["turns"][-1]["prompt"]
              and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["after.txt"],
              "once the limit has reset, the cut turn starts again by itself and finishes the work", str([x["state"] for x in v["turns"]]))
        v3 = h.wait(t3, lambda v: len(v["turns"]) == 2 and idle(v), secs=30)
        check(v3["turns"][-1]["state"] == "done" and "later" in says(v3)[-1],
              "once the limit has reset, the message that waited goes by itself", str(says(v3)[-2:]))
        h.ok("POST", f"/api/tasks/{t2}/start")
        v2 = h.wait(t2, lambda v: idle(v) and v["turns"])
        check(v2["turns"][-1]["state"] == "done" and not [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]],
              "after the reset the account takes turns again and no longer shows as resting")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the usage limit checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
