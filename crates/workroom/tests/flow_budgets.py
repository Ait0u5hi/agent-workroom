"""The flow check's `budgets` part, in a Workroom of its own: `flow.py WORKROOM --only budgets` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, FAKE_ACP, idle, new_repo, rested, step_yaml, workflow_yaml, WORKROOM, Workroom


def budgets(base, others):
    """Budgets: every turn is metered with what its program reported; a budget warns once past warn_at and refuses a
    turn at its limit, whoever starts it; a person lets more turns through or raises the limit; and a budget in
    dollars on an agent that reports no cost says so and stops nothing."""
    try:
        cfg = base / "bud-settings" / "config.toml"
        home = base / "h-bud"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-bud"))})["id"]
        entries = lambda action, task=None: [e for e in h.ok("GET", "/api/record" + (f"?task={task}&limit=2000" if task else "?limit=2000"))["entries"] if e["action"] == action]
        notes = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note" and "budget" in e["data"]]
        def meter(where="1=1"):
            db = sqlite3.connect(f"file:{home / 'workroom.db'}?mode=ro", uri=True)
            db.row_factory = sqlite3.Row
            rows = [dict(r) for r in db.execute(f"SELECT * FROM meter WHERE {where} ORDER BY turn_id")]
            db.close()
            return rows
        budget = lambda id: next(b for b in h.ok("GET", "/api/budgets")["budgets"] if b["id"] == id)
        def say(task, text):
            """A message to a task whose turn is let start, waited for until it has ended."""
            h.ok("POST", f"/api/tasks/{task}/prompt", {"text": text})
            return h.wait(task, idle)

        # The meter: one row a turn, with what the program reported and nothing worked out.
        t = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Metered", "prompt": "say hi"})["id"]
        h.ok("POST", f"/api/tasks/{t}/start")
        v = h.wait(t, idle)
        rows = meter()
        r = rows[0] if rows else {}
        check(len(rows) == 1 and r["turn_id"] == v["turns"][0]["id"] and r["task_id"] == t and r["project_id"] == project and r["org"] == "default"
              and r["account"] == "claude" and r["kind"] == "claude" and r["workflow"] == "simple" and r["step"] == "todo" and r["by"] == "person"
              and r["state"] == "done" and r["started_ts"] > 0 and r["ended_ts"] >= r["started_ts"],
              "a turn has a row in the meter: its item, project, organization, account, workflow and step, and who started it", str(r))
        check(r.get("model") == "stand-in-model" and (r["input_tokens"], r["output_tokens"], r["cache_read_tokens"], r["cache_write_tokens"]) == (12, 300, 2188, 500)
              and abs(r["cost_usd"] - 0.001) < 1e-9 and r["no_cost"] == "" and r["no_tokens"] == "",
              "the row holds what the program's result reported: tokens in, out and of the cache, the cost in dollars, the model", str(r))
        end = entries("turn.end", t)[-1]["detail"]
        check(end["usage"] == {"model": "stand-in-model", "input_tokens": 12, "output_tokens": 300, "cache_read_tokens": 2188, "cache_write_tokens": 500,
                               "cost_usd": 0.001, "no_cost": "", "no_tokens": ""} and end["account"] == "claude",
              "the record's entry of the turn's end holds the same", str(end)[:500])
        v = say(t, "cost 0.25")
        rows = meter()
        check(len(rows) == 2 and abs(rows[1]["cost_usd"] - 0.25) < 1e-9 and rows[1]["step"] == "doing",
              "a resumed conversation reports its total, and the meter keeps the turn's own share", str(rows[-1]))
        u = h.ok("GET", "/api/usage?by=account")
        a = u["usage"][0] if u["usage"] else {}
        check(u["by"] == "account" and len(u["usage"]) == 1 and a["account"] == "claude" and a["turns"] == 2 and abs(a["cost_usd"] - 0.251) < 1e-9
              and a["input_tokens"] == 24 and a["output_tokens"] == 600 and a["cache_read_tokens"] == 4376 and a["turns_without_cost"] == 0,
              "GET /api/usage adds the meter up by account", str(u)[:500])
        by = {k: h.ok("GET", f"/api/usage?by={k}&since=2020-01-01")["usage"] for k in ("org", "item", "day")}
        check([x["org"] for x in by["org"]] == ["default"] and [(x["item"], x["title"], x["turns"]) for x in by["item"]] == [(t, "Metered", 2)]
              and len(by["day"]) == 1 and by["day"][0]["day"] == time.strftime("%Y-%m-%d", time.gmtime()) and by["day"][0]["turns"] == 2,
              "and by organization, by item and by day", str(by)[:500])
        status, said = h.call("GET", "/api/usage?by=model")
        check(status == 200 and [(x["model"], x["turns"]) for x in said.get("usage", [])] == [("stand-in-model", 2)],
              "and by the model each turn ran on", str(said))
        status, said = h.call("GET", "/api/usage?by=project")
        check(status == 400 and "by is" in said.get("error", ""), "a grouping the meter does not have is refused", str(said))
        check(h.ok("GET", f"/api/usage?since={int(time.time()) + 3600}")["usage"] == [], "since leaves out what started before it")
        # The days are those of a time zone the asker names (the page sends the browser's): 14 hours ahead of UTC and
        # 11 behind, one of which is on another date than UTC at any hour.
        from datetime import datetime
        from zoneinfo import ZoneInfo
        for zone in ("Pacific/Kiritimati", "Pacific/Pago_Pago"):
            u = h.ok("GET", f"/api/usage?by=day&since=2020-01-01&tz={zone}")
            check(u.get("tz") == zone and [x["day"] for x in u["usage"]] == [datetime.now(ZoneInfo(zone)).strftime("%Y-%m-%d")],
                  f"by day with tz={zone} counts the days of that zone", str(u)[:400])
        status, said = h.call("GET", "/api/usage?tz=Mars/Olympus")
        check(status == 400 and "not a time zone" in said.get("error", ""), "a time zone this machine does not know is refused", str(said))

        # Budgets are tables of the settings file, checked before they are written, and in the record.
        refused = []
        for body, why in (({"id": "Big", "scope": "item", "measure": "usd", "limit": 1, "period": "day"}, "lower-case"),
                          ({"id": "b", "scope": "project:1", "measure": "usd", "limit": 1, "period": "day"}, "scope is"),
                          ({"id": "b", "scope": "item", "measure": "eur", "limit": 1, "period": "day"}, "measure is"),
                          ({"id": "b", "scope": "item", "measure": "usd", "limit": 0, "period": "day"}, "above 0"),
                          ({"id": "b", "scope": "item", "measure": "turns", "limit": 1.5, "period": "day"}, "whole number"),
                          ({"id": "b", "scope": "item", "measure": "usd", "limit": 1, "period": "year"}, "period is"),
                          ({"id": "b", "scope": "item", "measure": "usd", "limit": 1, "period": "day", "tz": "Mars/Olympus"}, "not a time zone"),
                          ({"id": "b", "scope": "item", "measure": "usd", "limit": 1, "period": "day", "warn_at": 0}, "1 to 100"),
                          ({"id": "b", "scope": "item", "measure": "usd", "period": "day"}, "needs its limit")):
            status, said = h.call("POST", "/api/budgets", body)
            refused.append(status == 400 and why in said.get("error", "") or (body, status, said))
        check(all(x is True for x in refused) and not cfg.exists(), "a budget that cannot be read is refused, and nothing is written", str([x for x in refused if x is not True])[:500])
        added = h.ok("POST", "/api/budgets", {"id": "org-usd", "scope": "org:default", "measure": "usd", "limit": 1, "period": "month", "tz": "UTC"})
        check('[budgets.org-usd]\nscope = "org:default"\nmeasure = "usd"\nlimit = 1\nperiod = "month"\ntz = "UTC"\n' in cfg.read_text()
              and added["budget"] == {"id": "org-usd", "scope": "org:default", "measure": "usd", "limit": 1.0, "period": "month", "tz": "UTC", "warn_at": 80},
              "a new budget is a table of the settings file", cfg.read_text() + str(added))
        e = entries("settings.budget.add")
        check(len(e) == 1 and e[0]["actor"] == "person" and e[0]["detail"]["id"] == "org-usd" and e[0]["detail"]["limit"] in (1, 1.0, "1"),
              "the new budget is in the record, by the person", str(e)[:300])
        status, said = h.call("POST", "/api/budgets", {"id": "org-usd", "scope": "item", "measure": "usd", "limit": 1, "period": "day"})
        check(status == 409, "a second budget of the same name is refused", str(said))
        b = budget("org-usd")
        month = time.gmtime()
        check(abs(b["spent"] - 0.251) < 1e-9 and b["percent"] == 25.1 and b["state"] == "ok" and b["turns"] == 2 and b["unmeasured"] == []
              and time.gmtime(b["period_start"])[:6] == (month.tm_year, month.tm_mon, 1, 0, 0, 0) and time.gmtime(b["period_end"])[2:6] == (1, 0, 0, 0)
              and b["period_end"] > time.time() > b["period_start"] and b["period_start_shown"].endswith("-01 00:00 UTC"),
              "GET /api/budgets shows what a budget has counted in its period: spent, percent, and where the period starts and ends", str(b))

        # Past warn_at the turn starts and the item is told once; at the limit no turn starts.
        v = say(t, "cost 0.55")
        check(notes(v) == [] and entries("budget.warn") == [], "under warn_at nothing is said", str(notes(v)))
        v = say(t, "cost 0.05")       # 80.1% before this turn
        warned = [n for n in notes(v) if n["budget"].get("warn")]
        e = entries("budget.warn", t)
        check(len(warned) == 1 and "80% used" in warned[0]["text"] and "The turn starts" in warned[0]["text"] and v["turns"][-1]["state"] == "done"
              and len(e) == 1 and e[0]["actor"] == "workroom" and e[0]["detail"]["budget"] == "org-usd" and abs(e[0]["detail"]["spent"] - 0.801) < 1e-9
              and e[0]["detail"]["percent"] == 80.1 and e[0]["detail"]["limit"] in (1, 1.0),
              "past warn_at the turn starts, a warning is shown on the item and written to the record", str(warned) + str(e)[:300])
        check(budget("org-usd")["state"] == "warn", "the budget says it is past its warning")
        v = say(t, "cost 0.2")        # 85.1% before this turn; 105.1% after it
        check(len([n for n in notes(v) if n["budget"].get("warn")]) == 1 and len(entries("budget.warn")) == 1 and v["turns"][-1]["state"] == "done",
              "the warning comes once in the period, not before every turn")
        b = budget("org-usd")
        check(b["state"] == "stopped" and b["percent"] == 105.1 and len(v["turns"]) == 5,
              "the turn that took the budget past its limit ran to its end: no running turn is ended for a budget", str(b))
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say more"})
        v = h.task(t)
        e = entries("budget.stop", t)
        stops = [n for n in notes(v) if n["budget"].get("stop")]
        check(status == 409 and "the budget org-usd" in said["error"] and "is used up: $1.05 of $1.00" in said["error"] and "POST" not in said["error"] and "/api/" not in said["error"]
              and "raise its limit in the settings file, or allow more turns past the budget org-usd" in said["error"]
              and said["api"] == {"allow_more_turns": 'POST /api/budgets/org-usd/allow {"turns": N}', "raise_limit": 'POST /api/budgets/org-usd {"limit": N}'}
              and len(v["turns"]) == 5 and idle(v) and len(meter()) == 5,
              "at its limit a budget refuses a person's message with 409 and why; no turn and no meter row is made", str(said))
        check(len(e) == 1 and e[0]["detail"]["budget"] == "org-usd" and e[0]["detail"]["by"] == "person" and e[0]["detail"]["account"] == "claude"
              and len(stops) == 1 and stops[0]["error"] is True and stops[0]["budget"]["stop"] == ["org-usd"],
              "the stop is in the record and shown on the item", str(e)[:300] + str(stops)[:300])

        # A workflow's start_agent is refused the same way, and the item is flagged for the person.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("auto", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", on={"enter": ["start_agent"]}),
            step_yaml("finished", "Finished", "done"))})
        w = h.ok("POST", "/api/tasks", {"project_id": project, "title": "By a workflow", "prompt": "say built", "workflow": "auto"})["id"]
        h.ok("POST", f"/api/tasks/{w}/move", {"step": "build"})
        v = h.wait(w, lambda v: v["workflow"]["waiting"] and rested(v))
        flags = entries("workflow.flag", w)
        check(v["workflow"]["needs_person"] is True and "could not be started" in v["workflow"]["why"] and "the budget org-usd" in v["workflow"]["why"]
              and v["turns"] == [] and v["task"]["step"] == "build" and len(flags) == 1 and flags[0]["actor"] == "workflow:default/auto"
              and "org-usd" in flags[0]["detail"]["why"],
              "a workflow's start_agent is refused too: no turn starts and the item is flagged for the person, with why", json.dumps(v["workflow"])[:500])
        e = entries("budget.stop", w)
        check(len(e) == 1 and e[0]["detail"]["by"] == "workflow:default/auto", "that stop is in the record, by what asked for the turn", str(e)[:300])

        # A person lets more turns through, or raises the limit. Nobody else does.
        status, said = h.call("POST", "/api/budgets/org-usd/allow", {"turns": 0})
        check(status == 400 and "turns" in said.get("error", ""), "an allowance of no turns is refused", str(said))
        status, said = h.call("POST", "/api/budgets/none/allow", {"turns": 1})
        check(status == 404, "an allowance for a budget that is not there is refused", str(said))
        allowed = h.ok("POST", "/api/budgets/org-usd/allow", {"turns": 1})
        e = entries("budget.allow")
        check(allowed["allowed_turns_left"] == 1 and len(e) == 1 and e[0]["actor"] == "person" and e[0]["detail"]["budget"] == "org-usd" and e[0]["detail"]["turns"] == 1
              and e[0]["detail"]["period_start"] == b["period_start"] and budget("org-usd")["state"] == "allowed",
              "POST /api/budgets/ID/allow lets more turns through in this period, and is in the record by the person", str(allowed) + str(e)[:300])
        # A turn the budget lets through that then cannot start (here its sandbox is refused: the network list names
        # this page) uses no allowed turn, and nothing says one passed.
        page_port = int(h.url.rsplit(":", 1)[1])
        h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.egress", "value": f"localhost:{page_port}"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say not started"})
        v = h.task(t)
        check(status == 409 and "Workroom's own page" in said.get("error", "") and len(v["turns"]) == 5
              and budget("org-usd")["allowed_turns_left"] == 1 and entries("budget.pass", t) == []
              and not [n for n in notes(v) if n["budget"].get("pass")],
              "a turn let through that cannot start keeps the allowed turn, and no pass is in the record or on the item",
              f"{status} {said} {budget('org-usd')} {entries('budget.pass', t)}"[:600])
        h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.egress", "unset": True})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        v = say(t, "say allowed")
        passed = [n for n in notes(v) if n["budget"].get("pass")]
        e = entries("budget.pass", t)
        check(len(v["turns"]) == 6 and v["turns"][-1]["state"] == "done" and len(passed) == 1 and "one you allowed" in passed[0]["text"]
              and len(e) == 1 and e[0]["detail"]["allowed_turns_left"] == 0,
              "an allowed turn starts past the limit, and says so on the item and in the record", str(passed) + str(e)[:300])
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say more"})
        check(status == 409 and budget("org-usd")["state"] == "stopped" and budget("org-usd")["allowed_turns_left"] == 0,
              "after the allowed turns the budget refuses again", str(said))
        raised = h.ok("POST", "/api/budgets/org-usd", {"limit": 50})
        e = entries("settings.budget.change")
        check("limit = 50\n" in cfg.read_text() and 'tz = "UTC"' in cfg.read_text() and raised["budget"]["limit"] == 50 and len(e) == 1
              and e[0]["detail"]["was"]["limit"] in (1, 1.0) and e[0]["detail"]["limit"] in (50, 50.0),
              "raising the limit changes the table, keeps what was not named, and is in the record with what it was", cfg.read_text() + str(e)[:300])
        v = say(t, "say on")
        check(len(v["turns"]) == 7 and budget("org-usd")["state"] == "ok", "with the limit raised the next turn starts without a restart", str(budget("org-usd")))
        h.ok("POST", f"/api/tasks/{w}/move", {"step": "todo"})
        h.ok("POST", f"/api/tasks/{w}/move", {"step": "build"})
        v = h.wait(w, lambda v: len(v["turns"]) == 1 and rested(v) and idle(v))
        check(meter(f"task_id = {w}")[0]["workflow"] == "auto" and meter(f"task_id = {w}")[0]["step"] == "build"
              and meter(f"task_id = {w}")[0]["by"] == "workflow:default/auto",
              "the workflow's agent starts now, and its turn is metered with its workflow and step", str(meter(f"task_id = {w}")))

        # A budget for each item, in turns: each item is counted alone.
        h.ok("POST", "/api/budgets", {"id": "per-item", "scope": "item", "measure": "turns", "limit": 2, "period": "total", "warn_at": 100})
        one = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Two turns", "prompt": "say one"})["id"]
        h.ok("POST", f"/api/tasks/{one}/start"); h.wait(one, idle)
        say(one, "say two")
        status, said = h.call("POST", f"/api/tasks/{one}/prompt", {"text": "say three"})
        check(status == 409 and "the budget per-item" in said["error"] and "2 turns of 2 turns" in said["error"] and "each item" in said["error"],
              "a budget for each item refuses the item's third turn at a limit of two", str(said))
        two = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Another", "prompt": "say one"})["id"]
        h.ok("POST", f"/api/tasks/{two}/start")
        check(len(h.wait(two, idle)["turns"]) == 1, "another item has its own count")
        status, said = h.call("POST", "/api/budgets/per-item/allow", {"turns": 1})
        check(status == 400 and "item" in said.get("error", ""), "an allowance for a budget of each item must name the item", str(said))
        h.ok("POST", "/api/budgets/per-item/allow", {"turns": 1, "item": one})
        v = say(one, "say three")
        items = {i["item"]: i for i in budget("per-item")["items"]}
        check(len(v["turns"]) == 3 and items[one]["spent"] == 3 and items[one]["state"] == "stopped" and items[two]["spent"] == 1 and items[two]["state"] == "ok"
              and h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say x"})[0] == 409,
              "the allowed turn ran for that item alone, and the budget shows each item by itself", str(items)[:500])
        h.ok("POST", "/api/budgets/per-item/remove")
        e = entries("settings.budget.remove")
        check("per-item" not in cfg.read_text() and "[budgets.org-usd]" in cfg.read_text() and len(e) == 1 and e[0]["detail"]["id"] == "per-item"
              and len(say(t, "say x")["turns"]) == 8,
              "a removed budget is out of the file, in the record, and checked no more", cfg.read_text())

        # An agent that speaks ACP and reports no cost: a budget in dollars on it says it cannot be measured, and stops nothing.
        h.ok("POST", "/api/accounts", {"id": "other", "kind": "acp", "label": "Other agent", "program": FAKE_ACP})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "other"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        h.ok("POST", "/api/budgets", {"id": "other-usd", "scope": "account:other", "measure": "usd", "limit": 0.01, "period": "day"})
        b = budget("other-usd")
        check(b["spent"] is None and b["percent"] is None and b["state"] == "ok" and "has reported no cost in US dollars" in b.get("cannot_measure", "")
              and "works out no price of its own" in b["cannot_measure"],
              "before any turn, a budget in dollars on such an account says it cannot be measured and why; its spent is unknown, not 0", str(b))
        r = subprocess.run([WORKROOM, "doctor", "--json", "--home", str(home)], env=h.env, capture_output=True, text=True, timeout=120)
        lines = [c for c in json.loads(r.stdout or "{}").get("checks", []) if c["name"] == "budget"]
        check([c["level"] for c in lines] == ["ok", "warn"] and lines[0]["said"].startswith("org-usd: $50.00 this month for org:default")
              and "other-usd" in lines[1]["said"] and "stops nothing" in lines[1]["said"] and "turns" in lines[1]["fix"][0],
              "`workroom doctor` lists the budgets and warns of the one that may not be measurable", str(lines))
        o = h.ok("POST", "/api/tasks", {"project_id": project, "title": "On ACP", "prompt": "say hi", "kind": "other"})["id"]
        h.ok("POST", f"/api/tasks/{o}/start")
        v = h.wait(o, idle)
        told = [n for n in notes(v) if n["budget"].get("unmeasured") == "other-usd"]
        e = [x for x in entries("budget.unmeasured", o) if x["detail"]["budget"] == "other-usd"]
        check(v["turns"][-1]["state"] == "done" and len(told) == 1 and len(notes(v)) == 2 and "cannot count this turn, so it does not stop it" in told[0]["text"] and "no cost in US dollars" in told[0]["text"]
              and len(e) == 1 and e[0]["detail"]["budget"] == "other-usd" and "Agent Client Protocol" in e[0]["detail"]["why"],
              "its turn starts, and the item and the record are told that the budget cannot count it, with why", str(told) + str(e)[:300])
        v = say(o, "say again")
        r = meter(f"task_id = {o}")
        check(len(r) == 2 and all(x["cost_usd"] is None and x["input_tokens"] is None and x["output_tokens"] is None and x["account"] == "other" and x["kind"] == "acp"
                                  and "reported no cost" in x["no_cost"] and "reports no tokens" in x["no_tokens"] for x in r)
              and [n["budget"].get("unmeasured") for n in notes(v)] == ["org-usd", "other-usd"] and len(entries("budget.unmeasured")) == 2,
              "its turns are in the meter with cost and tokens unknown and the reason, never 0; each budget that counts them says so once in its period", str(r))
        b = budget("other-usd")
        end = entries("turn.end", o)[-1]["detail"]["usage"]
        check(b["spent"] is None and b["percent"] is None and b["state"] == "ok" and b["turns"] == 2
              and [(u["account"], u["turns"]) for u in b["unmeasured"]] == [("other", 2)] and "reported no cost" in b["unmeasured"][0]["why"]
              and end["cost_usd"] is None and end["no_cost"] == b["unmeasured"][0]["why"],
              "the budget lists the turns it could not measure and why, and still has no number", str(b))
        ob = budget("org-usd")
        usage = {x["account"]: x for x in h.ok("GET", "/api/usage?by=account")["usage"]}
        check(ob["spent"] > 1 and [(u["account"], u["turns"]) for u in ob["unmeasured"]] == [("other", 2)]
              and usage["other"]["cost_usd"] is None and usage["other"]["turns_without_cost"] == 2 and usage["other"]["turns_without_tokens"] == 2
              and usage["other"]["input_tokens"] is None and usage["claude"]["turns_without_cost"] == 0,
              "a budget that also counts other accounts keeps its number and names what it could not measure beside it", str(ob)[:400] + str(usage["other"]))
        # A cost in another unit is not dollars and is not converted. A cost in dollars is metered, and then the budget holds.
        c = h.ok("POST", "/api/tasks", {"project_id": project, "title": "In credits", "prompt": "cost 3 credits", "kind": "other"})["id"]
        h.ok("POST", f"/api/tasks/{c}/start"); h.wait(c, idle)
        r = meter(f"task_id = {c}")[0]
        check(r["cost_usd"] is None and "a cost in credits, not in US dollars" in r["no_cost"], "a cost reported in another unit is kept as unknown, with the unit named", str(r))
        v = say(o, "cost 0.004")
        v = say(o, "cost 0.007")
        r = meter(f"task_id = {o}")
        b = budget("other-usd")
        check([x["cost_usd"] and round(x["cost_usd"], 9) for x in r] == [None, None, 0.004, 0.007] and r[-1]["no_cost"] == "" and abs(b["spent"] - 0.011) < 1e-9 and b["state"] == "stopped"
              and "cannot_measure" not in b,
              "a cost an ACP agent does report in dollars is metered as the turn's share of its total", str(r)[-400:] + str(b))
        status, said = h.call("POST", f"/api/tasks/{o}/prompt", {"text": "say more"})
        check(status == 409 and "the budget other-usd" in said["error"] and "$0.01 of $0.01" in said["error"],
              "and what was reported counts: past its limit the budget refuses", str(said))

        # The command line prints the same sums.
        r = subprocess.run([WORKROOM, "usage", "--home", str(home)], env=h.env, capture_output=True, text=True, timeout=60)
        lines = r.stdout.splitlines()
        row = {l.split()[0]: l for l in lines if l.split()[:1] in (["claude"], ["other"])}
        check(r.returncode == 0 and "Workroom works out no price of its own" in lines[0] and "account" in lines[2] and "cost (USD)" in lines[2]
              and "unknown" in row.get("other", "") and "0.0110" in row.get("other", "") and "tokens: 5 turns" in row.get("other", "")
              and any(l.strip().startswith("other-usd:") and "STOPPED" in l for l in lines) and any(l.strip().startswith("org-usd:") and "% used" in l for l in lines),
              "`workroom usage` prints the meter as a short table, and the budgets under it", r.stdout + r.stderr)
        r = subprocess.run([WORKROOM, "usage", "--by", "day", "--json", "--home", str(home)], env=h.env, capture_output=True, text=True, timeout=60)
        d = json.loads(r.stdout or "{}")
        check(r.returncode == 0 and d.get("by") == "day" and len(d["usage"]) == 1 and d["usage"][0]["turns"] == len(meter()) and len(d["budgets"]) == 2,
              "and as JSON, by day", r.stdout[:300] + r.stderr)
        r = subprocess.run([WORKROOM, "usage", "--by"], env=h.env, capture_output=True, text=True, timeout=60)
        check(r.returncode == 2 and "usage: workroom usage" in r.stderr, "a wrong word prints how it is used", r.stderr)

        # A budget written by hand that cannot be read is refused as a whole file, and the agents keep the budgets from before.
        good = cfg.read_text()
        cfg.write_text(good.replace('measure = "usd"\nlimit = 0.01', 'measure = "usd"\nlimit = "plenty"'))
        time.sleep(1.1)
        problem = h.ok("GET", "/api/budgets")
        status, said = h.call("POST", f"/api/tasks/{o}/prompt", {"text": "say more"})
        check("above 0" in (problem["problem"] or "") and [x["id"] for x in problem["budgets"]] == ["org-usd", "other-usd"] and status == 409,
              "a budget mistyped in the file is said, and the budgets from before go on holding: a typo is not no limit", str(problem)[:400])
        cfg.write_text(good)

        # A turn a person allowed past a stop whose program then never starts gives the allowed turn back: here the
        # sandbox kept from the item's last turn has lost its proxy's socket, and refuses to start the program.
        pn = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-bud-net"))})["id"]
        h.ok("POST", f"/api/projects/{pn}/settings", {"key": "agent.egress", "value": "example.com:443"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        h.ok("POST", "/api/budgets", {"id": "net-item", "scope": "item", "measure": "turns", "limit": 1, "period": "total", "warn_at": 100})
        n = h.ok("POST", "/api/tasks", {"project_id": pn, "title": "On the network", "prompt": "say one"})["id"]
        h.ok("POST", f"/api/tasks/{n}/start")
        v = h.wait(n, idle)
        h.ok("POST", "/api/budgets/net-item/allow", {"turns": 1, "item": n})
        left = lambda: next(i for i in budget("net-item")["items"] if i["item"] == n)["allowed_turns_left"]
        sock = home / "sessions" / f"s{v['turns'][0]['session_id']}" / "sock" / "relay.sock"
        had = sock.exists()
        sock.unlink(missing_ok=True)
        v = say(n, "say not started")
        last = v["turns"][-1]
        back = entries("budget.return", n)
        check(had and len(v["turns"]) == 2 and last["state"] == "failed" and meter(f"turn_id = {last['id']}")[0]["state"] == "not_started"
              and left() == 1 and len(entries("budget.pass", n)) == 1 and len(back) == 1
              and (back[0]["actor"], back[0]["detail"]["budget"], back[0]["detail"]["turn"], back[0]["detail"]["allowed_turns_left"]) == ("workroom", "net-item", last["id"], 1)
              and any(x["budget"].get("return") == "net-item" and "1 more may start" in x["text"] for x in notes(v)),
              "an allowed turn whose program never starts gives the allowed turn back: budget.return beside its budget.pass, and a note on the item",
              json.dumps({"had": had, "turn": {k: last.get(k) for k in ("state", "outcome")}, "left": left(), "return": [e["detail"] for e in back]})[:700])
        h.ok("POST", f"/api/projects/{pn}/settings", {"key": "agent.egress", "value": "example.org:443"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        v = say(n, "say allowed")
        check(v["turns"][-1]["state"] == "done" and left() == 0 and len(entries("budget.pass", n)) == 2,
              "the turn given back is used by the next turn that starts", str(v["turns"][-1])[:300])
        h.ok("POST", "/api/budgets/net-item/remove")
        check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record still verifies after all of it")
    except Exception as e:
        check(False, "the budgets checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]}")
