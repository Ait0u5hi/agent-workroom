"""The flow check's `accounts` part, in a Workroom of its own: `flow.py WORKROOM --only accounts` runs it alone.
What the parts share is in flowlib.py."""
import json, os, shutil, signal, subprocess, threading, time
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, says, until, Workroom, WORKROOM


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
        entries = h.entries("settings.account.add")
        check(len(entries) == 1 and entries[0]["actor"] == "person" and entries[0]["detail"]["id"] == "b" and entries[0]["detail"]["login_dir"] == "~/logins/b",
              "the new account is in the record, by the person", str(entries)[:400])
        status, said = h.call("POST", "/api/accounts", {"id": "b", "kind": "claude", "login_dir": "~/logins/c"})
        check(status == 409, "a second account of the same name is refused", str(said))
        inside = new_repo(me / "site")
        h.ok("POST", "/api/projects", {"path": str(inside)})
        status, said = h.call("POST", "/api/accounts", {"id": "c", "kind": "claude", "login_dir": "~/site/.login"})
        check(status == 400 and "the project" in said.get("error", ""), "a login folder inside a project Workroom knows is refused", str(said))
        # The other way round: a folder that holds an account's login folder, or lies in one, is not added as a project
        # and not started with git, and the check of the folder says why.
        status, said = h.call("POST", "/api/projects", {"path": str(me / "logins"), "start_tracking": True})
        under = new_repo(me / "logins" / "b" / "work")
        status2, said2 = h.call("POST", "/api/projects", {"path": str(under)})
        seen = h.ok("POST", "/api/projects/check", {"path": str(me / "logins")})
        check(status == 400 and "login folder" in said.get("error", "") and not (me / "logins" / ".git").exists()
              and status2 == 400 and "login folder" in said2.get("error", "")
              and seen["checks"][0]["name"] == "login" and seen["checks"][0]["status"] == "fail",
              "a folder that holds an account's login folder, or lies in one, is not made a project, nor a repository",
              str(said) + str(said2) + str(seen["checks"][:1]))
        shutil.rmtree(under)
        # The same for a sign-in file set by hand (agent.login_file), and for a kind's default sign-in: a folder that
        # holds it is not made a project.
        held = new_repo(base / "repo-holds-sign-in")
        (held / "keep").mkdir(); (held / "keep" / "credentials.json").write_text("custom sign-in\n")
        hl = Workroom(base / "h-acct-login-file", {"WORKROOM_CONFIG": str(base / "no-acct-settings.toml"), "HOME": str(me),
                                                   "WORKROOM_AGENT_LOGIN_FILE": str(held / "keep" / "credentials.json")})
        hl.start(); others.append(hl)
        status, said = hl.call("POST", "/api/projects", {"path": str(held)})
        claude_dir = me / ".claude"
        subprocess.run(["git", "init", "-q", str(claude_dir)], check=True)
        status2, said2 = hl.call("POST", "/api/projects", {"path": str(claude_dir)})
        shutil.rmtree(claude_dir / ".git")
        hl.kill(signal.SIGTERM)
        check(status == 400 and "sign-in" in said.get("error", "") and status2 == 400 and "sign-in" in said2.get("error", ""),
              "a folder that holds the agent's sign-in file, or a kind's default one, is not made a project", str(said) + str(said2))
        # An account written by hand with its login folder in a project of the database: the file is not used.
        kept = cfg.read_text()
        # Workroom reads the settings file again at the next request after it changed: nothing to wait for.
        cfg.write_text(kept + '\n[accounts.d]\nkind = "claude"\nlogin_dir = "~/site/.d"\n')
        problem = h.ok("GET", "/api/accounts")["problem"] or ""
        check("meets the project" in problem and "d" not in {a["id"] for a in h.ok("GET", "/api/accounts")["accounts"]},
              "an account written by hand with its login in a project Workroom knows leaves the file unused, and says why", problem)
        cfg.write_text(kept)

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
        # Agents given no sign-in (agent.login_file = none): the default login is not called signed in, whatever its
        # program says of this machine, and no sign-in command is offered for it. The account beside it is asked as before.
        cenv = dict(h.env, WORKROOM_CONFIG=str(cfg))
        subprocess.run([WORKROOM, "config", "set", "agent.login_file", "none"], env=cenv, check=True, capture_output=True)
        hid = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        progs = {a["kind"]: a for a in h.ok("GET", "/api/agent-programs")["agents"]}
        subprocess.run([WORKROOM, "config", "unset", "agent.login_file"], env=cenv, check=True, capture_output=True)
        check(hid["claude"]["signed_in"] == "no" and hid["claude"]["sign_in_hidden"] is True and "login_file" in (hid["claude"]["sign_in_unknown_why"] or "")
              and hid["b"]["signed_in"] == "yes" and hid["b"]["sign_in_hidden"] is False and progs["claude"]["sign_in"]["signed_in"] is False
              and progs["claude"]["sign_in"]["why"] == hid["claude"]["sign_in_unknown_why"],
              "with agent.login_file none the default login is said to give agents no sign-in, on Accounts and Agents in the same words", json.dumps(hid["claude"])[:400] + json.dumps(progs["claude"].get("sign_in"))[:200])
        facts = {k["kind"]: k for k in h.ok("GET", "/api/agent-programs")["kinds"]}
        check(h.ok("GET", "/api/accounts")["kinds"] == h.ok("GET", "/api/agent-programs")["kinds"] and list(facts) == ["claude", "antigravity", "copilot", "hermes", "acp"]
              and facts["claude"]["ways"] == ["signin", "key", "server"] and facts["hermes"]["ways"] == ["server"] and facts["hermes"]["needs_model_server"] is True
              and [k for k, f in facts.items() if f["movable_login"]] == ["claude", "copilot"] and facts["copilot"]["login_dir"] == "~/.copilot"
              and facts["acp"]["program"] is None and facts["antigravity"]["program"] == "agy",
              "Agents and Accounts give the same facts of every kind, which the page reads instead of lists of its own", json.dumps(facts)[:600])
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
        # Each with the places its tasks reach (none here: the flow's agents have no network list) and no model of
        # its own: a login leaves the model to its program.
        check(kinds == [{"word": "claude", "name": "Claude Code", "kind": "claude", "default": True, "own": True, "server": False, "way": "signin",
                         "network": [], "model": None},
                        {"word": "b", "name": "Second plan", "kind": "claude", "default": False, "own": False, "server": False, "way": "signin",
                         "network": [], "model": None}],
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
              and [e["detail"]["key"] for e in h.entries() if e["action"] in ("settings.set", "settings.unset")][-2:] == ["agent.kinds", "agent.kinds"],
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
        later = h.new_task(project, "argv", title="Later", kind="b")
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

        # Another program under the same id would resume the old one's conversations: refused while items use it.
        kept = cfg.read_text()
        status, said = h.call("POST", "/api/accounts/b", {"kind": "copilot"})
        check(status == 409 and f"item {tb['id']}" in said.get("error", "") and "kind" in said.get("error", "") and cfg.read_text() == kept,
              "an account's kind is not changed while an item runs as it, and the file is left as it was", str(said))

        # What an account's program offers (its models and modes) is asked again when the account becomes another
        # program, and forgotten when it is removed: never the old program's menus under the new one.
        def report_of(word, want, secs=30):
            return until(lambda: [r for r in [h.ok("GET", "/api/state")["agent_reports"].get(word)] if want(r)], f"the report of {word}", secs)[0]
        h.ok("POST", "/api/accounts", {"id": "y", "kind": "claude", "login_dir": "~/logins/y"})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "b,y"})
        h.ok("POST", "/api/accounts/y", {"label": "Why"})
        first = report_of("y", lambda r: r is not None)
        h.ok("POST", "/api/accounts/y", {"kind": "acp", "program": FAKE_ACP, "login_dir": ""})
        then = report_of("y", lambda r: r is not None and r.get("protocol") == "acp")
        h.ok("POST", "/api/accounts/y/remove")
        gone = report_of("y", lambda r: r is None, secs=5)
        check(first is not None and first.get("protocol") != "acp" and (then or {}).get("protocol") == "acp" and gone is None,
              "an account made another program is asked again what it offers, and a removed one's offer is forgotten",
              str(first)[:200] + str(then)[:200] + str(gone)[:200])

        # Quick switches at once each count: every one reads agent.kinds where it writes it, under the one lock.
        quick = [f"q{n}" for n in range(6)]
        for q in quick:
            h.ok("POST", "/api/accounts", {"id": q, "kind": "claude", "login_dir": f"~/logins/{q}"})
        def at_once(offer):
            got = []
            threads = [threading.Thread(target=lambda q=q: got.append(h.call("POST", f"/api/accounts/{q}/offer", {"offer": offer})))
                       for q in quick]
            for t in threads: t.start()
            for t in threads: t.join()
            named = h.ok("GET", "/api/settings")
            kinds = next((r["value"] or "" for r in named["settings"] if r["key"] == "agent.kinds"), "")
            return [g[0] for g in got], sorted(w.strip() for w in kinds.split(",") if w.strip())
        statuses, kinds = at_once(True)
        statuses2, kinds2 = at_once(False)
        check(statuses == [200] * 6 and kinds == sorted(["b"] + quick) and statuses2 == [200] * 6 and kinds2 == ["b"],
              "six accounts offered at once are all offered, and all taken out again at once: no switch is lost",
              f"{statuses} {kinds} {statuses2} {kinds2}")
        for q in quick:
            h.ok("POST", f"/api/accounts/{q}/remove")
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        # Changed, then removed: the task made for it does not run, with the default login or any other.
        changed = h.ok("POST", "/api/accounts/b", {"label": "Team plan"})
        check(changed["account"]["label"] == "Team plan" and changed["account"]["login_dir"] == "~/logins/b" and 'label = "Team plan"' in cfg.read_text(),
              "a change keeps what it does not name", str(changed)[:300])
        status, said = h.call("POST", "/api/accounts/claude/remove")
        check(status == 400 and "default login" in said.get("error", ""), "a kind's own default login is not removed", str(said))
        h.ok("POST", "/api/accounts/b/remove")
        text = cfg.read_text()
        actions = [e["action"] for e in h.entries(prefix="settings.account.") if e["detail"].get("id") == "b"]
        check("accounts" not in text and 'kinds = "b"' not in text and sorted(actions) == ["settings.account.add", "settings.account.change", "settings.account.remove"]
              and second.read_text() == "sign-in of b\n",
              "removing the account takes it out of the file and of agent.kinds, is in the record, and leaves its login folder alone", text)
        reports = h.ok("GET", "/api/state")["agent_reports"]
        check("b" not in reports and "claude" in reports,
              "a removed account's models and modes are not offered from a report its task kept", str(sorted(reports)))
        outcomes = [h.call("POST", f"/api/tasks/{later}/start"), h.call("POST", f"/api/tasks/{tb['id']}/prompt", {"text": "signinwait 1 sign-in"})]
        time.sleep(1.0)  # a turn must NOT start: give one the time it would take to show
        after = h.task(tb["id"])
        check(all(status == 409 and "no longer offer" in said.get("error", "") for status, said in outcomes)
              and len(after["turns"]) == len(vb["turns"]) and h.task(later)["turns"] == [],
              "a task whose account was removed does not run: it is not started with another login", str(outcomes)[:500])
        status, said = h.call("POST", "/api/tasks", {"project_id": project, "title": "Gone", "prompt": "argv", "kind": "b"})
        check(status == 400, "and no new task can choose it", str(said))
        # Removed and added again under the same id as another program, it would resume the old one's conversations:
        # refused while an item still uses the id, as a change of kind is.
        kept = cfg.read_text()
        status, said = h.call("POST", "/api/accounts", {"id": "b", "kind": "copilot"})
        check(status == 409 and f"item {tb['id']}" in said.get("error", "") and cfg.read_text() == kept,
              "an id still used by an item is not taken by a new account, and the file is left as it was", str(said))
        t2 = h.new_task(project, "signinwait 1 sign-in", title="Still", start=True)
        check("sign-in read: default sign-in" in says(h.wait(t2, idle)), "the default login still runs")
        h.kill(signal.SIGTERM)

        # A Workroom that knows a project holding an account's login folder (one added before the rule, or the file
        # written by hand while it was stopped) still starts: the account is not used, and the settings say why.
        kept = cfg.read_text()
        cfg.write_text(kept + '\n[accounts.d]\nkind = "claude"\nlogin_dir = "~/site/.d"\n')
        h.start()
        listed = h.ok("GET", "/api/accounts")
        status, said = h.call("POST", "/api/tasks", {"project_id": project, "title": "On d", "prompt": "argv", "kind": "d"})
        check("meets the project" in (listed["problem"] or "") and "d" not in {a["id"] for a in listed["accounts"]} and status == 400,
              "a start with an account whose login is in a project Workroom knows is not refused: the account is not used, and why is said",
              f"{listed['problem']} {status} {said}")
        h.kill(signal.SIGTERM)
        cfg.write_text(kept)

        # agent.kinds in the environment wins over the file's: an account it names is not removed, with why.
        cfg.write_text(cfg.read_text() + '\n[accounts.z]\nkind = "claude"\nlogin_dir = "~/logins/z"\n')
        kept = cfg.read_text()
        he = Workroom(base / "h-acct-env", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_AGENT_KINDS": "z"})
        he.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        he.start(); others.append(he)
        status, said = he.call("POST", "/api/accounts/z/remove")
        check(status == 409 and "WORKROOM_AGENT_KINDS" in said.get("error", "") and cfg.read_text() == kept,
              "an account that agent.kinds names in the environment is not removed, and the answer says where it is named", str(said))
        # Nor is one offered or no longer offered in the file alone, which the environment's list wins over: the page
        # would say it changed while nothing did.
        outcomes = [he.call("POST", "/api/accounts/z/offer", {"offer": False}),
                    he.call("POST", "/api/accounts", {"id": "w", "kind": "claude", "login_dir": "~/logins/w", "offer": True})]
        check(all(status == 409 and "WORKROOM_AGENT_KINDS" in said.get("error", "") for status, said in outcomes) and cfg.read_text() == kept,
              "with agent.kinds set in the environment, an account is not offered or taken out in the file, and nothing is written",
              str(outcomes)[:500])
        he.kill(signal.SIGTERM)

        # An old word of a setting where Workroom starts (or in the file) does not stop the saving of any other one:
        # it reads as its narrowest, and the settings say so.
        hw = Workroom(base / "h-acct-word", {"WORKROOM_CONFIG": str(base / "word-settings" / "config.toml"),
                                             "WORKROOM_MESSAGES_REACH": "everyone"})
        hw.start(); others.append(hw)
        status, said = hw.call("POST", "/api/settings", {"key": "port", "value": "7499"})
        shown = hw.ok("GET", "/api/settings")
        check(status == 200 and "messages.reach is project, goal, family or off, not \"everyone\", so it reads as off" in (shown["problem"] or ""),
              "a word a setting does not take, set where Workroom started, does not refuse the saving of another setting, and is said",
              f"{status} {said} {shown['problem']}")
        hw.kill(signal.SIGTERM)

        # New work that nobody chose an agent for runs as agent.default; where that is not offered now (its program
        # is gone), it is refused and says why, and is not run as the project's own login instead.
        prog = base / "acct-progs" / "local-acp"
        prog.parent.mkdir(parents=True); shutil.copy(FAKE_ACP, prog)
        dcfg = base / "default-settings" / "config.toml"
        dcfg.parent.mkdir(parents=True)
        dcfg.write_text(f'[agent]\nkinds = "loc"\ndefault = "loc"\n\n[accounts.loc]\nkind = "acp"\nprogram = "{prog}"\n')
        hd = Workroom(base / "h-acct-default", {"WORKROOM_CONFIG": str(dcfg)})
        hd.start(); others.append(hd)
        dproject = hd.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-acct-default"))})["id"]
        first = hd.ok("POST", "/api/tasks", {"project_id": dproject, "title": "Runs as loc", "prompt": "say hi"})
        prog.unlink()
        dcfg.write_text(dcfg.read_text() + "\n")  # read again at the next request: nothing to wait for
        status, said = hd.call("POST", "/api/tasks", {"project_id": dproject, "title": "Nobody chose", "prompt": "say hi"})
        titles = [t["title"] for t in hd.ok("GET", "/api/state")["tasks"]]
        check(first["kind"] == "loc" and status == 409 and "loc (agent.default), which is not offered" in said.get("error", "")
              and "Nobody chose" not in titles,
              "new work nobody chose an agent for is refused while agent.default is not offered, not run as the project's own login",
              f"{first.get('kind')} {status} {said}")
        hd.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the account checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
