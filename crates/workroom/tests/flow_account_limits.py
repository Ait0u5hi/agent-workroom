"""The flow check's `account_limits` part, in a Workroom of its own: `flow.py WORKROOM --only account_limits` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, time
from flowlib import check, idle, new_repo, record_of, says, Workroom


def account_limits(base, others):
    """An account that reached its usage limit rests until the limit resets: no turn starts on it meanwhile, and the
    turn it cut starts again by itself afterwards."""
    try:
        # Other Workrooms first, whose waits run while this one's do.
        later = [two_cut(base, others), cut_twice(base, others), on_its_chain(base, others)]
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
              and 5 <= rest[0]["until"] - int(time.time()) <= 13 and any("reached its usage limit" in n and "starts this turn again" in n and "A message you send meanwhile waits for the reset and goes after it" in n
                      and "take it over sooner" not in n for n in notes),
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
        sent = h.entries("prompt.send", task=t)
        check(len(sent) == 2 and sent[-1]["actor"] == "person" and sent[-1]["detail"].get("after_limit") is True,
              "the record names who asked the cut turn as who asked its start again, and says it is one",
              str([(e["actor"], e["detail"].get("after_limit")) for e in sent]))
        v3 = h.wait(t3, lambda v: len(v["turns"]) == 2 and idle(v), secs=30)
        check(v3["turns"][-1]["state"] == "done" and "later" in says(v3)[-1],
              "once the limit has reset, the message that waited goes by itself", str(says(v3)[-2:]))
        h.ok("POST", f"/api/tasks/{t2}/start")
        v2 = h.wait(t2, lambda v: idle(v) and v["turns"])
        check(v2["turns"][-1]["state"] == "done" and not [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]],
              "after the reset the account takes turns again and no longer shows as resting")
        h.kill(signal.SIGTERM)
        for finish in later:
            finish()
    except Exception as e:
        check(False, "the usage limit checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


def two_cut(base, others):
    """Two items cut on one account, the second with a later reset: the first waits for that one, and both start
    again. Returns what checks it at the end."""
    h = Workroom(base / "h-limit2").start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-limit2"))})["id"]
    late = h.new_task(project, "sleep 4\nlimit 25\nwritenow late.txt ok", title="Cut later", start=True)
    h.wait(late, lambda v: v["task"]["state"] == "working")
    early = h.new_task(project, "limit 5\nwritenow early.txt ok", title="Cut first", start=True)

    def finish():
        try:
            for t, file in ((early, "early.txt"), (late, "late.txt")):
                v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=120)
                notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
                check(v["turns"][-1]["state"] == "done" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == [file]
                      and not any("could not start again" in n for n in notes),
                      f"an item cut on an account that another item's limit then rested longer starts again after the later reset ({file})",
                      str([x["state"] for x in v["turns"]]) + str(notes[-3:]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of two items cut on one account could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish


def cut_twice(base, others):
    """An account whose limit never lets the turn through: the cut turn starts again once, and not again, with the
    request as it first was. A message written while the account rests after that goes by itself after the reset,
    though the item's last turn failed, and not before the margin after the reset. Returns what checks it at the end."""
    h = Workroom(base / "h-limit3").start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-limit3"))})["id"]
    t = h.new_task(project, "limitalways 20\nsay never", title="Always limited", start=True)

    def finish():
        try:
            v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=90)
            q = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say after the reset"})
            # Long enough for a second start again of the cut turn to have been made, had it been: none is planned.
            time.sleep(2)
            v = h.task(t)
            notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
            check([x["state"] for x in v["turns"]] == ["failed", "failed"] and v["task"]["resumes_at"] is None
                  and any("does not start this turn a third time" in n for n in notes),
                  "a turn that was started again after a limit and is cut again is not started again a second time",
                  str([x["state"] for x in v["turns"]]) + str(notes[-2:]))
            check(v["turns"][1]["prompt"].count("The request was:") == 1 and v["turns"][1]["prompt"].endswith("limitalways 20\nsay never"),
                  "the start again asks the request as it first was, not wrapped twice", v["turns"][1]["prompt"][:400])
            check(q.get("queued_now") and len(v["turns"]) == 2, "a message written while the account rests waits", str(q.get("queued")))
            v = h.wait(t, lambda v: len(v["turns"]) == 3 and idle(v), secs=60)
            rest = record_of(h, t, "account.rest")[-1]
            check(v["turns"][2]["state"] == "done" and "after the reset" in says(v)[-1] and v["turns"][2]["started_ts"] >= rest["until"] + 15,
                  "the message that waited for the reset goes by itself after it, 15 seconds on, though the item's last turn failed",
                  str([(x["state"], x["started_ts"]) for x in v["turns"]]) + str(rest["until"]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of a turn cut twice could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish


def on_its_chain(base, others):
    """A cut turn that was given a message from another agent starts again on that message's chain: what it sends
    then is one hop further along it, not the first of a new chain. Returns what checks it at the end."""
    h = Workroom(base / "h-limit4").start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-limit4"))})["id"]
    x = h.new_task(project, "say ready", title="Sender", start=True)
    y = h.new_task(project, "say ready", title="Cut with a note", start=True)
    h.wait(x, idle); h.wait(y, idle)
    h.ok("POST", f"/api/tasks/{x}/prompt", {"text": f'wr send_message {{"to": {y}, "text": "say the note"}}'})
    h.wait(x, lambda v: idle(v) and len(v["turns"]) == 2)
    note = [m for m in h.ok("GET", f"/api/tasks/{y}/messages")["messages"] if m["from_task"] == x]
    h.ok("POST", f"/api/tasks/{y}/prompt", {"text": "limit 3\n" + f'wr send_message {{"to": {x}, "text": "say back"}}'})

    def finish():
        try:
            v = h.wait(y, lambda v: len(v["turns"]) == 3 and idle(v), secs=90)
            back = [m for m in h.ok("GET", f"/api/tasks/{x}/messages")["messages"] if m["from_task"] == y]
            check(note and back and back[0]["chain"] == note[0]["chain"] and back[0]["hop"] == 1,
                  "what a turn started again after a limit sends goes on along the cut turn's chain of messages, one hop further",
                  json.dumps(note)[:300] + json.dumps(back)[:300] + str([t["state"] for t in v["turns"]]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of a cut turn's chain could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish
