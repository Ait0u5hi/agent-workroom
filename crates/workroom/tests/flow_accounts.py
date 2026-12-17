"""The flow check's `accounts` part, in a Workroom of its own: `flow.py WORKROOM --only accounts` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, idle, new_repo, record_of, says, Workroom


def accounts(base, others):
    """A second login of the same program: a task on the account is shown that account's sign-in file and not the default
    one, and a task whose account was removed does not run."""
    try:
        me = base / "acct-home"
        default, second = me / ".claude" / ".credentials.json", me / "logins" / "b" / ".credentials.json"
        for file, text in ((default, "default sign-in\n"), (second, "sign-in of b\n")):
            file.parent.mkdir(parents=True); file.write_text(text)
        home, repo, cfg = base / "h-acct", new_repo(base / "repo-acct"), base / "acct-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
        # The default login is the program's own, found in the home folder, as on a person's machine.
        h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        h.start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        # Adding: refused where an account may not be, written to the file and the record where it may.
        refused = []
        for body, why in (({"id": "claude", "kind": "claude"}, "default login"),
                          ({"id": "b", "kind": "antigravity", "login_dir": "~/logins/b"}, "one login of this machine"),
                          ({"id": "b", "kind": "claude", "login_dir": "/etc/logins/b"}, "inside your home folder"),
                          ({"id": "b", "kind": "claude", "login_dir": str(home / "logins")}, "home folder"),
                          ({"id": "b", "kind": "claude", "login_dir": "~/.claude"}, "default folder"),
                          ({"id": "b", "kind": "gemini"}, "kind is one of")):
            status, said = h.call("POST", "/api/accounts", body)
            refused.append(status == 400 and why in said.get("error", "") or (body, status, said))
        check(all(r is True for r in refused) and not cfg.exists(), "an account that may not be had is refused, and nothing is written",
              str([r for r in refused if r is not True])[:600])
        added = h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b"})
        command = f"CLAUDE_CONFIG_DIR={me}/logins/b claude auth login"
        check(added["account"]["sign_in_command"] == command and command in added["said"]
              and '[accounts.b]\nkind = "claude"\nlabel = "Second plan"\nlogin_dir = "~/logins/b"\n' in cfg.read_text(),
              "a new account is a table of the settings file, and the answer gives the command that signs it in", str(added)[:400])
        entries = [e for e in h.ok("GET", "/api/record")["entries"] if e["action"] == "settings.account.add"]
        check(len(entries) == 1 and entries[0]["actor"] == "person" and entries[0]["detail"]["id"] == "b" and entries[0]["detail"]["login_dir"] == "~/logins/b",
              "the new account is in the record, by the person", str(entries)[:400])
        status, said = h.call("POST", "/api/accounts", {"id": "b", "kind": "claude", "login_dir": "~/logins/c"})
        check(status == 409, "a second account of the same name is refused", str(said))
        inside = new_repo(me / "site")
        h.ok("POST", "/api/projects", {"path": str(inside)})
        status, said = h.call("POST", "/api/accounts", {"id": "c", "kind": "claude", "login_dir": "~/site/.login"})
        check(status == 400 and "the project" in said.get("error", ""), "a login folder inside a project Workroom knows is refused", str(said))

        # The list: the default login and the account, each asked with its own folder, neither file opened.
        rows = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        d, b = rows.get("claude", {}), rows.get("b", {})
        check(d.get("default") is True and d.get("login_dir") == "~/.claude" and d.get("signed_in") == "yes" and d.get("sign_in_command") == "claude auth login"
              and d.get("offered") is True and set(rows) >= {"claude", "antigravity", "copilot", "b"},
              "each kind's own default login is listed as an account named by the kind's word", json.dumps(d)[:500])
        check(b.get("default") is False and b.get("label") == "Second plan" and b.get("kind") == "claude" and b.get("login_dir") == "~/logins/b"
              and b.get("sign_in_file") == "~/logins/b/.credentials.json" and b.get("signed_in") == "yes" and b.get("expires") == "2031-01-01T00:00:00Z"
              and b.get("found") is True and b.get("version", "").startswith("9.9.9") and b.get("sign_in_command") == command and b.get("offered") is False,
              "the account is listed with its program, its folder written from the home folder, its sign-in and the command", json.dumps(b)[:600])
        check("example.com" not in json.dumps(rows), "what the program says of whose account it is is not kept")
        os.rename(second, second.with_name("away"))
        gone = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        check(gone["b"]["signed_in"] == "no" and gone["b"]["sign_in_file_there"] is False and gone["claude"]["signed_in"] == "yes",
              "each account is asked about its own login: one signed out does not show the other as signed out", json.dumps(gone["b"])[:300])
        os.rename(second.with_name("away"), second)

        # Offered for a task once agent.kinds names it, which "Before you start" asks about again.
        status, said = h.call("POST", "/api/tasks", {"project_id": project, "title": "Early", "prompt": "argv", "kind": "b"})
        check(status == 400, "an account that agent.kinds does not name is not offered for a task", str(said))
        set_kinds = h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "b"})
        c = h.ok("GET", "/api/consent")
        text = json.dumps(c)
        check(set_kinds["consent_needed"] is True and c["accepted"] is False and "account b" in text and str(second) in text,
              "offering the account asks \"Before you start\" again, which names it and its sign-in file", text[:600])
        h.ok("POST", "/api/consent", {"hash": c["hash"]})
        kinds = next(p["kinds"] for p in h.ok("GET", "/api/state")["projects"] if p["id"] == project)
        check(kinds == [{"word": "claude", "name": "Claude Code", "kind": "claude"}, {"word": "b", "name": "Second plan", "kind": "claude"}],
              "the project offers its own agent, then the account by its id and label", str(kinds))

        # The Accounts page's switch: offer a login or stop, as agent.kinds; the agent every project runs is always offered.
        off = h.ok("POST", "/api/accounts/b/offer", {"offer": False})
        rows = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        check("kinds" not in cfg.read_text() and rows["b"]["offered"] is False and rows["claude"]["always_offered"] is True
              and rows["b"]["always_offered"] is False and "no longer offered" in off["said"],
              "the switch stops offering an account: agent.kinds no longer names it", cfg.read_text())
        on = h.ok("POST", "/api/accounts/b/offer", {"offer": True})
        again = h.ok("GET", "/api/consent")
        check('kinds = "b"' in cfg.read_text() and on["consent_needed"] is False and again["accepted"] is True
              and [e["detail"]["key"] for e in h.ok("GET", "/api/record")["entries"] if e["action"] in ("settings.set", "settings.unset")][-2:] == ["agent.kinds", "agent.kinds"],
              "offering it again names it in agent.kinds, in the record as a change of the setting; \"Before you start\", accepted with it offered, is not asked again",
              json.dumps({"file": cfg.read_text()[-200:], "consent_needed": on.get("consent_needed"), "accepted": again["accepted"]}))
        refused = [h.call("POST", "/api/accounts/claude/offer", {"offer": False}), h.call("POST", "/api/accounts/nobody/offer", {"offer": True}),
                   h.call("POST", "/api/accounts/b/offer", {"offer": "yes"})]
        check([r[0] for r in refused] == [409, 404, 400] and "always offered" in refused[0][1].get("error", ""),
              "the agent every project runs is not switched off, an unknown login is not found, and the switch takes true or false", str(refused))

        # A task on the account, and one on the default login, each read their sign-in as the program does.
        prompt = "signinwait 1 sign-in\nbash cat /run/workroom-login/credentials.json"
        tb = h.ok("POST", "/api/tasks", {"project_id": project, "title": "On b", "prompt": prompt, "kind": "b"})
        td = h.ok("POST", "/api/tasks", {"project_id": project, "title": "On the default", "prompt": prompt})
        later = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Later", "prompt": "argv", "kind": "b"})["id"]
        for t in (tb, td):
            h.ok("POST", f"/api/tasks/{t['id']}/start")
        vb, vd = h.wait(tb["id"], idle), h.wait(td["id"], idle)
        check(tb["kind"] == "b" and td["kind"] == "" and [x["agent"] for x in vb["sessions"]] == ["b"] and [x["agent"] for x in vd["sessions"]] == ["claude"]
              and record_of(h, tb["id"], "task.create")[0].get("account") == "b",
              "a task keeps the account chosen for it, and its session and the record name it", str(tb)[:300])
        check("sign-in read: sign-in of b" in says(vb) and not any("default sign-in" in x for x in says(vb)),
              "a task on the account is shown that account's sign-in file, not the default one", str(says(vb))[-300:])
        check("sign-in read: default sign-in" in says(vd) and not any("sign-in of b" in x for x in says(vd)),
              "a task on the default login is shown the default sign-in file, not the account's", str(says(vd))[-300:])
        check(all(any(e["kind"] == "answer" and e["data"]["by"] == "rule" and e["data"]["decision"] == "deny" for e in v["events"]) for v in (vb, vd)),
              "a request that names the sign-in is refused by rule on the account as on the default login")
        check(second.read_text() == "sign-in of b\n" and default.read_text() == "default sign-in\n" and second.stat().st_nlink == 1
              and not any(p.is_file() for p in (home / "sign-in").rglob("*")),
              "both sign-in files are as the person left them, and no second name of either is left after the turns")

        # A tool folder that holds the account's login is refused for every agent, the default login's too.
        status, said = h.call("POST", "/api/settings", {"key": "agent.tools", "value": str(me / "logins")})
        check(status == 400 and "the sign-in of one of your accounts" in said.get("error", ""),
              "a tool folder that holds a second account's sign-in file is refused", str(said))

        # Changed, then removed: the task made for it does not run, with the default login or any other.
        changed = h.ok("POST", "/api/accounts/b", {"label": "Team plan"})
        check(changed["account"]["label"] == "Team plan" and changed["account"]["login_dir"] == "~/logins/b" and 'label = "Team plan"' in cfg.read_text(),
              "a change keeps what it does not name", str(changed)[:300])
        status, said = h.call("POST", "/api/accounts/claude/remove")
        check(status == 400 and "default login" in said.get("error", ""), "a kind's own default login is not removed", str(said))
        h.ok("POST", "/api/accounts/b/remove")
        text = cfg.read_text()
        actions = [e["action"] for e in h.ok("GET", "/api/record")["entries"] if e["action"].startswith("settings.account.")]
        check("accounts" not in text and 'kinds = "b"' not in text and sorted(actions) == ["settings.account.add", "settings.account.change", "settings.account.remove"]
              and second.read_text() == "sign-in of b\n",
              "removing the account takes it out of the file and of agent.kinds, is in the record, and leaves its login folder alone", text)
        outcomes = [h.call("POST", f"/api/tasks/{later}/start"), h.call("POST", f"/api/tasks/{tb['id']}/prompt", {"text": "signinwait 1 sign-in"})]
        time.sleep(1.0)
        after = h.task(tb["id"])
        check(all(status == 409 and "no longer offer" in said.get("error", "") for status, said in outcomes)
              and len(after["turns"]) == len(vb["turns"]) and h.task(later)["turns"] == [],
              "a task whose account was removed does not run: it is not started with another login", str(outcomes)[:500])
        status, said = h.call("POST", "/api/tasks", {"project_id": project, "title": "Gone", "prompt": "argv", "kind": "b"})
        check(status == 400, "and no new task can choose it", str(said))
        t2 = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Still", "prompt": "signinwait 1 sign-in"})["id"]
        h.ok("POST", f"/api/tasks/{t2}/start")
        check("sign-in read: default sign-in" in says(h.wait(t2, idle)), "the default login still runs")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the account checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
