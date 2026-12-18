"""The flow check's `acp_flow` part, in a Workroom of its own: `flow.py WORKROOM --only acp_flow` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, signal
from flowlib import (check, FAKE_ACP, git, idle, new_repo, record_of, rested, says, step_yaml, until, workflow_yaml,
    Workroom)


def acp_flow(base, others):
    """An agent that speaks the Agent Client Protocol (the stand-in fake_acp.py), in the real sandbox: as the agent every
    project gets, and as one project's own."""
    def part(fn):
        try:
            fn()
        except Exception as e:
            check(False, f"a part of the ACP checks could not run to its end: {fn.__doc__}", f"{type(e).__name__}: {str(e)[:300]}")

    token = base / "agy-sign-in"
    token.write_text("not a real sign-in\n")
    rel = ".gemini/antigravity-cli/antigravity-oauth-token"
    home, repo = base / "h-acp", new_repo(base / "repo-acp")
    env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": f"acp --sign-in {rel} --empty-mcp-config",
           "WORKROOM_AGENT_LOGIN_FILE": str(token), "WORKROOM_AGENT_EGRESS": "", "WORKROOM_CONFIG": str(base / "acp-settings" / "config.toml")}
    h = Workroom(home, env).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})

    def acp_reports():
        return [r for r in h.ok("GET", "/api/state")["agent_reports"].values() if r.get("probed") and r.get("protocol") == "acp"]

    def probed():
        """what an ACP agent that wants its sign-in says when Workroom starts, before any turn"""
        asked = until(acp_reports, "the ACP agent's report from Workroom's start", 30)
        check(asked and asked[0].get("images") is True and asked[0].get("why") == "Authentication required" and "models" not in asked[0],
              "an ACP agent that wants its sign-in to open a conversation was asked without it: what it said at initialize is kept",
              str(asked)[:400])

    def one():
        """a task, a follow-up, a review step of a workflow"""
        prompt = "plan look|write\nthink pondering\nwrite hello.txt hi\nbash echo ran\nsignin\nexists /run/workroom-login/credentials.json\nargv\nenv HOME\nenv CARGO_HOME\nexists /etc/ssl/certs\nexists /etc/ssl/private"
        t = h.new_task(project["id"], prompt, title="ACP", start=True)
        v = h.wait(t, lambda v: v["permissions"])
        p = v["permissions"][0]
        wt = pathlib.Path(v["task"]["worktree"])
        check(p["tool"] == "acp:edit" and p["input"]["path"].endswith("hello.txt") and not (wt / "hello.txt").exists(),
              "an ACP agent's request to edit is asked about by its kind, with its input, before anything is written", str(p))
        h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
        v = h.wait(t, lambda v: v["permissions"] and v["permissions"][0]["tool"] == "acp:execute")
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"})
        v = h.wait(t, idle)
        said = "\n".join(says(v)).splitlines()
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check((wt / "hello.txt").read_text() == "hi\n" and git(wt, "status", "--porcelain") == "" and "wrote hello.txt" in said
              and "not allowed to run it" in said, "the allowed edit came back and was committed; the refused command did not run", str(said))
        check("turn 1 of this conversation" in said and any("Stand-in ACP agent 0.1" in n and "Agent Client Protocol" in n for n in notes),
              "the agent's words are shown whole, and the page says which agent started", str(notes)[:400])
        check(any(e["kind"] == "think" and "pondering" in e["data"]["text"] for e in v["events"])
              and any("The agent's plan:" in n for n in notes), "its thoughts and plan are shown")
        sid = v["sessions"][0]["id"]
        login = home / "login" / f"s{sid}"
        check(f"HOME={login}" in said and "CARGO_HOME=(unset)" in said,
              "its home folder is the session's own folder, kept for the next turn, and with no bind in the sandbox's no tool is sent there", str(said))
        # The stand-in opens a conversation only when it can read its sign-in, so the turn itself shows that the file
        # was there at the start. By the prompt it is gone: the agent's own reads and its commands find nothing.
        check(any(x.startswith("no sign-in at") and x.endswith("No such file or directory") for x in said)
              and "exists: /run/workroom-login/credentials.json no" in said and "turn 1 of this conversation" in said,
              "its sign-in is shown where the program looks until its conversation is open, and is gone from the sandbox before the prompt", str(said))
        shown = home / "sign-in" / f"s{sid}"
        check(shown.is_dir() and list(shown.iterdir()) == [] and token.stat().st_nlink == 1 and token.read_text() == "not a real sign-in\n",
              "after the turn no second name of the sign-in is left in Workroom's data folder, and the file is as it was")
        check(len(record_of(h, t, "agent.sign_in_out")) >= 1, "the record says the sign-in was taken out before the prompt")
        argv = next((x for x in said if x.startswith("args: ")), "")
        check(("exists: /etc/ssl/certs yes" in said or not os.path.isdir("/etc/ssl/certs")) and "exists: /etc/ssl/private no" in said,
              "the system's certificate list is shown to an ACP agent, and nothing else of /etc/ssl", str(said))
        check('"terminal": false' in argv and '"readTextFile": false' in argv and '"interactive": true' in argv and "acp --sign-in" in argv,
              "it is started in its ACP mode and offered no file system and no terminal", argv)
        check(any("wall: Antigravity CLI is shown its sign-in file only until its conversation is open" in l
                  for e in v["events"] if e["kind"] == "note" for l in e["data"].get("lines", [])),
              "the sandbox's description says that the sign-in is taken out before the prompt")
        check(record_of(h, t, "agent.acp") and record_of(h, t, "agent.acp")[0]["agent"] == "Stand-in ACP agent", "the record names the ACP agent")
        # a follow-up loads the same conversation; what the agent sends again while loading is not shown as new
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "write second.txt two\nbash mkdir -p $HOME/.gemini/antigravity-cli && echo '{}' > $HOME/.gemini/antigravity-cli/settings.json\nexists /run/workroom-login/credentials.json"})
        v = h.wait(t, lambda v: v["permissions"])
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow_always"})
        v = h.wait(t, lambda v: v["permissions"] and v["permissions"][0]["tool"] == "acp:execute")
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})
        v = h.wait(t, idle)
        planted = login / ".gemini/antigravity-cli/settings.json"
        text = "\n".join(says(v))
        check("turn 2 of this conversation (loaded)" in text and "an earlier answer, sent again" not in text and planted.exists(),
              "a follow-up continues the agent's own conversation, and its replay is not shown again", str(says(v))[-300:])
        check("exists: /run/workroom-login/credentials.json no" in text,
              "in a turn that loads the conversation the sign-in is gone before the prompt too", text[-300:])
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "write third.txt three"})
        v = h.wait(t, idle)
        check((wt / "third.txt").exists() and any(e["kind"] == "answer" and e["data"]["by"] == "rule" and e["data"]["tool"] == "acp:edit" for e in v["events"]),
              "an edit allowed for the rest of the task is not asked about again")
        notes = [e["data"] for e in v["events"] if e["kind"] == "note"]
        check(not planted.exists() and any("settings file the agent had written" in n.get("text", "") and "settings.json" in n.get("text", "") and n.get("error")
                                           for n in notes),
              "a settings file the agent wrote for itself in its home folder is removed before the next turn, with a warning", str(notes)[-600:])
        # Antigravity writes an empty mcp_config.json each time it starts (the stand-in does with --empty-mcp-config):
        # it is removed before every turn and written to the record, with no warning, since it allows nothing.
        removed = [r for r in record_of(h, t, "session.settings_removed") if r.get("file") == ".gemini/config/mcp_config.json"]
        check(len(removed) >= 2 and all(r.get("empty") is True for r in removed) and not any("mcp_config.json" in n.get("text", "") for n in notes),
              "an empty settings file the agent leaves at each start is removed before each turn and recorded, with no warning in the conversation",
              f"{removed} {[n.get('text') for n in notes if 'settings file' in n.get('text', '')]}")
        # A review the person set up as a step of a workflow of their own: what an ACP agent reports there is read
        # as any agent's is.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("acp-review", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("review", "In review", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "passed", "changes": "todo"}),
            step_yaml("passed", "Passed", "done"))})
        r = h.new_task(project["id"], "say Findings: none worth holding the change.\nsay OUTCOME: approve", title="Read it", workflow="acp-review")
        h.ok("POST", f"/api/tasks/{r}/move", {"step": "review"})
        v = h.wait(r, lambda v: v["task"]["step"] == "passed" and rested(v))
        moved = [(e["actor"], e["detail"]["to"], e["detail"].get("word", "")) for e in h.entries("task.move", task=r)]
        check(moved == [("person", "review", ""), ("workflow:default/acp-review", "passed", "approve")] and len(v["sessions"]) == 1 and v["task"]["state"] == "idle",
              "an ACP agent at a review step of the person's workflow: the outcome it reports is read, and moves the item where the step says", str(moved))
        # The same step with access: read: the agent's working folder is read-only whatever protocol it speaks, its
        # requests to edit and to run a command that writes are refused with nobody asked, and nothing comes back.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("acp-reads", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("look", "Looking", "active", access="read", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "passed"}),
            step_yaml("passed", "Passed", "done"))})
        ro = h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "Only read it", "workflow": "acp-reads",
                                         "prompt": "writenow planted.txt x\nwrite asked.txt x\nbash echo x > by-command.txt\nsay OUTCOME: done"})["id"]
        h.ok("POST", f"/api/tasks/{ro}/move", {"step": "look"})
        v = h.wait(ro, lambda v: v["task"]["step"] == "passed" and rested(v))
        wt_ro = pathlib.Path(v["task"]["worktree"])
        said = " | ".join(says(v))
        refused = [(e["data"]["tool"], e["data"]["decision"]) for e in v["events"] if e["kind"] == "answer" and e["data"].get("by") != "person"]
        check("could not write planted.txt" in said and "Read-only file system" in said and "not allowed to write asked.txt" in said and "not allowed to run it" in said
              and refused == [("acp:edit", "deny"), ("acp:execute", "deny")] and v["turns"][0]["commit_sha"] == "" and git(wt_ro, "rev-parse", "HEAD").strip() == v["task"]["base_sha"]
              and git(wt_ro, "status", "--porcelain") == "" and not any((wt_ro / n).exists() for n in ("planted.txt", "asked.txt", "by-command.txt")),
              "an ACP agent at a step with access: read cannot change the work either: the sandbox refuses its write, its requests are refused unasked, and the branch stays where it was",
              f"{said} {refused}")

    def no_with_words():
        """a no with words, to an agent that stops there as Antigravity CLI does"""
        t = h.new_task(project["id"], "stoponno\nbash echo first\nread a.txt\nread b.txt", title="Stop on no", start=True)
        v = h.wait(t, lambda v: v["permissions"])
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny", "message": "hold on, I am updating the project"})
        prompts = lambda v: [e["data"] for e in v["events"] if e["kind"] == "prompt"]
        v = h.wait(t, lambda v: idle(v) and len(prompts(v)) >= 2, secs=60)
        ends = record_of(h, t, "turn.end")
        check(ends and ends[0]["state"] == "done" and [r.get("after_no") for r in record_of(h, t, "agent.no_reply")] == [True],
              "an agent that stops without a word after the person's no ends its turn on that answer, not as a failed turn", str(ends)[:500])
        dropped = [e["data"] for e in v["events"] if e["kind"] == "tool_result" and e["data"].get("is_error") and not e["data"].get("text")]
        check(len(dropped) == 2, "the calls it dropped after the no come as failed with nothing in them (the page shows them as not run)", str(dropped))
        after = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note" and e["data"].get("after_no")]
        check(after and "stopped after you said no" in after[0] and "Your message goes to it now" in after[0], "the conversation says it stopped on the no", str(after))
        answered = [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("decision") == "deny"]
        check(answered and answered[0].get("goes_next") is True, "the answer says its words go as the next message", str(answered))
        second = prompts(v)[1]
        check(second.get("by") == "person" and second.get("text") == "About the request I said no to (echo first): hold on, I am updating the project"
              and record_of(h, t, "prompt.queue"),
              "the words given with the no, which ACP cannot carry, go to the agent as the person's next message, naming the request", str(second)[:400])
        check(any("turn 2 of this conversation" in x for x in says(v)), "and the agent reads them in its next turn", str(says(v))[-400:])
        t2 = h.new_task(project["id"], "stoponno\nbash echo first\nread a.txt", title="Plain no", start=True)
        v = h.wait(t2, lambda v: v["permissions"])
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"})
        v = h.wait(t2, idle)
        after = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note" and e["data"].get("after_no")]
        check(record_of(h, t2, "turn.end")[-1]["state"] == "done" and len(prompts(v)) == 1 and after and "Send a follow-up" in after[0],
              "a plain no ends the turn quietly too, and nothing is sent after it", str(after))

    def two():
        """an agent that is not signed in"""
        home2, repo2 = base / "h-acp2", new_repo(base / "repo-acp2")
        w = Workroom(home2, {**env, "WORKROOM_AGENT_LOGIN_FILE": "none"}).start(); others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(repo2)})["id"]
        t = w.new_task(pid, "say hi", title="No sign-in", start=True)
        v = w.wait(t, idle)
        turn = record_of(w, t, "turn.end")[-1]
        check(turn["state"] == "failed" and "not signed in" in turn["outcome"] and "Authentication required" in turn["outcome"],
              "an agent that is not signed in fails the turn with words to act on", str(turn))
        w.kill(signal.SIGTERM)

    def quota():
        """Copilot's used-up quota, which it sends as its reply"""
        home5, repo5 = base / "h-acp5", new_repo(base / "repo-acp5")
        w = Workroom(home5, {**env, "WORKROOM_AGENT_KIND": "copilot", "WORKROOM_AGENT_ARGS": "--acp"}).start(); others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(repo5)})["id"]
        error = "Error: You have exceeded your monthly quota (Request ID: 0000-test)"
        t = w.new_task(pid, f"only {error}", title="Quota", start=True)
        v = w.wait(t, idle)
        turn = record_of(w, t, "turn.end")[-1]
        result = [e["data"] for e in v["events"] if e["kind"] == "result"]
        check(turn["state"] == "failed" and "sent an error as its reply" in turn["outcome"] and "monthly quota" in turn["outcome"]
              and result and result[-1]["is_error"] is True and record_of(w, t, "agent.reply_error"),
              "Copilot's error sent as its reply (a used-up quota) fails the turn, with its words", str(turn)[:600])
        # A request's rate or a conversation's length, said by another program than Claude Code, is no usage limit
        # of its account: it does not rest, and nothing is started again by itself.
        for i, words in enumerate(("Error: Rate limit reached for requests", "Error: context length limit reached")):
            tl = w.new_task(pid, f"only {words}", title=f"Not a rest {i}", start=True)
            w.wait(tl, idle)
            end = record_of(w, tl, "turn.end")[-1]
            check(end["state"] == "failed" and "limit reached" in end["outcome"] and not record_of(w, tl, "account.rest")
                  and not [a for a in w.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]],
                  f"another program's {words!r} fails the turn and rests no account", str(end)[:400] + str(record_of(w, tl, "account.rest")))
        t2 = w.new_task(pid, "only Errors are now logged.", title="Fine", start=True)
        w.wait(t2, idle)
        check(record_of(w, t2, "turn.end")[-1]["state"] == "done", "an answer that only starts like one is still an answer")
        t3 = w.new_task(pid, "silent", title="Silent", start=True)
        w.wait(t3, idle)
        end3 = record_of(w, t3, "turn.end")[-1]
        check(end3["state"] == "failed" and "ended its turn without a reply" in end3["outcome"] and record_of(w, t3, "agent.no_reply"),
              "an agent that ends its turn without a word fails the turn instead of showing it as finished", str(end3)[:400])
        w.kill(signal.SIGTERM)

    def script():
        """a program that is a script whose runner the sandbox does not show"""
        launcher = base / "acp-launcher.js"
        launcher.write_text("#!/usr/bin/env nodexyz-not-there\n")
        launcher.chmod(0o755)
        home4, repo4 = base / "h-acp4", new_repo(base / "repo-acp4")
        w = Workroom(home4, {**env, "WORKROOM_AGENT_PROGRAM": str(launcher)}).start(); others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(repo4)})["id"]
        t = w.new_task(pid, "say hi", title="Script")
        status, said = w.call("POST", f"/api/tasks/{t}/start")
        v = w.wait(t, idle) if status == 200 else w.task(t)
        told = json.dumps(said) + json.dumps(v["events"]) + json.dumps(record_of(w, t, "turn.end"))
        check("`nodexyz-not-there`" in told and "own executable" in told,
              "a program that is a script whose runner the sandbox does not show is refused with words to act on", told[-600:])
        w.kill(signal.SIGTERM)

    def three():
        """a project runs another kind of agent than the rest"""
        bin_dir = base / "acp-bin"; bin_dir.mkdir()
        (bin_dir / "copilot").symlink_to(FAKE_ACP)
        fake_home = base / "acp-home"; fake_home.mkdir()
        home3, mine, rest = base / "h-acp3", new_repo(base / "repo-mine"), new_repo(base / "repo-rest")
        cfg = base / "acp-settings.toml"
        cfg.write_text(f'[projects."{mine}"]\nagent.kind = "copilot"\nagent.egress = ""\n')
        w = Workroom(home3, {"WORKROOM_CONFIG": str(cfg), "HOME": str(fake_home), "PATH": f"{bin_dir}:{os.environ['PATH']}",
                             "WORKROOM_AGENT_KINDS": "copilot"}).start()
        others.append(w)
        pm = w.ok("POST", "/api/projects", {"path": str(mine)})["id"]
        pr = w.ok("POST", "/api/projects", {"path": str(rest)})["id"]
        tm = w.new_task(pm, "argv\nwritenow m.txt m", title="Mine")
        tr = w.new_task(pr, "argv\nwritenow r.txt r", title="Rest")
        for t in (tm, tr):
            w.ok("POST", f"/api/tasks/{t}/start")
        vm, vr = w.wait(tm, idle), w.wait(tr, idle)
        am = next((x for x in "\n".join(says(vm)).splitlines() if x.startswith("args: ")), "")
        ar = next((x for x in says(vr) if x.startswith("args: ")), "")
        check("--acp --stdio --no-auto-update" in am and (pathlib.Path(vm["task"]["worktree"]) / "m.txt").exists(),
              "the project that names Copilot runs it, with Copilot's own words, found on PATH", am)
        check("--output-format stream-json" in ar and (pathlib.Path(vr["task"]["worktree"]) / "r.txt").exists(),
              "the other project still runs Claude Code", ar)
        check([x["agent"] for x in vm["sessions"]] == ["copilot"] and [x["agent"] for x in vr["sessions"]] == ["claude"],
              "each session names the agent it ran")
        c = w.ok("GET", "/api/consent")
        text = json.dumps(c)
        check("runs GitHub Copilot CLI" in text, "\"Before you start\" names the project's agent", text[:600])
        # A task that chooses another agent than its project runs (agent.kinds): that agent's own program and places.
        offered = {p["id"]: [k["word"] for k in p["kinds"]] for p in w.ok("GET", "/api/state")["projects"]}
        check(offered[pr] == ["claude", "copilot"] and offered[pm] == ["copilot"],
              "each project offers the agent it runs first, then the others agent.kinds names", str(offered))
        status, said = w.call("POST", "/api/tasks", {"project_id": pr, "title": "No", "prompt": "argv", "kind": "antigravity"})
        check(status == 400 and "copilot" in said.get("error", ""), "an agent the settings do not offer is refused", str(said))
        tc = w.ok("POST", "/api/tasks", {"project_id": pr, "title": "Chosen", "prompt": "argv\nwritenow c.txt c", "kind": "copilot"})
        same = w.ok("POST", "/api/tasks", {"project_id": pr, "title": "Same", "prompt": "argv", "kind": "claude"})
        check(tc["kind"] == "copilot" and same["kind"] == "", "a task keeps the agent chosen for it; the project's own is kept as none")
        w.ok("POST", f"/api/tasks/{tc['id']}/start")
        vc = w.wait(tc["id"], idle)
        ac = next((x for x in "\n".join(says(vc)).splitlines() if x.startswith("args: ")), "")
        net = lambda v: next((e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "Sandbox ready" in e["data"]["text"]), "")
        check("--acp --stdio --no-auto-update" in ac and (pathlib.Path(vc["task"]["worktree"]) / "c.txt").exists()
              and [x["agent"] for x in vc["sessions"]] == ["copilot"],
              "a task that chose Copilot in a Claude project runs Copilot", ac)
        check("api.githubcopilot.com:443" in net(vc) and "Network: none" in net(vr),
              "the task's sandbox reaches its own agent's places, not the project's", net(vc) + " | " + net(vr))
        check("Also offered for a task: GitHub Copilot CLI" in text, "\"Before you start\" names the agent a task may choose", text[:600])
        w.kill(signal.SIGTERM)

    def four():
        """the reply box with an ACP agent: its config options and commands are kept, the task's choices are set before the
        prompt, and an image and a file it points at go as parts of the prompt"""
        t = h.new_task(project["id"], "blocks", title="Box")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        report = json.loads(v["task"]["agent_report"])
        check([m["value"] for m in report["models"]] == ["fast", "smart"] and [e["value"] for e in report["efforts"]] == ["low", "high"]
              and [c["name"] for c in report["commands"]] == ["explain", "tidy"] and report["images"] is True,
              "an ACP agent's models, thinking levels and commands are kept with the task", str(report)[:400])
        check(report.get("context") == {"used": 12000, "size": 128000}, "an ACP agent's usage_update is kept as how full its conversation is", str(report.get("context")))
        # What the agent offers, as its turns said it, is what the New task form and a task with no report of its own
        # show from now on: its models and commands, and no longer the sign-in it lacked when Workroom started.
        shared = acp_reports()
        check(shared and [m["value"] for m in shared[0].get("models", [])] == ["fast", "smart"]
              and [e["value"] for e in shared[0].get("efforts", [])] == ["low", "high"]
              and [c["name"] for c in shared[0].get("commands", [])] == ["explain", "tidy"] and "why" not in shared[0],
              "an ACP agent's turn refreshes what the agent offers to every task: its models, thinking levels and commands, without the stale reason", str(shared)[:400])
        h.ok("POST", f"/api/tasks/{t}/config", {"model": "smart", "effort": "high", "mode": "plan"})
        png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "blocks @README.md", "attachments": [{"name": "s.png", "type": "image/png", "data": png}]})
        v = h.wait(t, idle)
        line = [x for x in "\n".join(says(v)).splitlines() if x.startswith("parts:")][-1]
        check("image image/png" in line and "resource_link README.md" in line and "model smart, thinking high, mode plan" in line,
              "the choices are set before the prompt, and the image and the file it points at are parts of it", line)
        h.ok("POST", f"/api/tasks/{t}/config", {"mode": "accept-edits", "model": "nothing-like-it"})
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "blocks"})
        v = h.wait(t, idle)
        line = [x for x in "\n".join(says(v)).splitlines() if x.startswith("parts:")][-1]
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        check("mode default" in line and "never-ask" not in line and any("does not offer" in n for n in notes),
              "out of plan mode the agent goes back to its default mode, never to one that does not ask, and a model it does not offer is said", line)
        # An agent that changes its own mode to one Workroom does not choose: the turn ends there, and the next turn is
        # put back in the task's mode before its prompt.
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "selfmode never-ask\nwritenow late.txt x\nsay after the switch"})
        v = h.wait(t, idle)
        said = "\n".join(says(v))
        check("after the switch" not in said and any(e["kind"] == "error" or "changed its own mode" in json.dumps(e["data"]) for e in v["events"][-12:])
              and record_of(h, t, "agent.mode_refused"),
              "an agent that changes its own mode to one that does not ask is stopped at once, and the record says so", str([(e["kind"], e["data"]) for e in v["events"][-6:]])[:900])
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "blocks"})
        v = h.wait(t, idle)
        line = [x for x in "\n".join(says(v)).splitlines() if x.startswith("parts:")][-1]
        check("mode default" in line, "the next turn starts back in the task's own mode", line)

    def no_images():
        """an ACP agent that says it takes no images is given a picture as a file in its work copy, and told where; the
        words are not sent alone"""
        w = Workroom(base / "h-acp-noimg", {"WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
                                            "WORKROOM_AGENT_ARGS": "acp --no-images", "WORKROOM_AGENT_EGRESS": "", "WORKROOM_MESSAGES_REACH": "off"}).start()
        others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-acp-noimg"))})["id"]
        png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
        t = w.new_task(pid, "blocks\nattached", title="Picture", attachments=[{"name": "screen.png", "type": "image/png", "data": png}])
        w.ok("POST", f"/api/tasks/{t}/start")
        v = w.wait(t, idle)
        said = "\n".join(says(v))
        parts = next((x for x in said.splitlines() if x.startswith("parts:")), "")
        got = next((x for x in said.splitlines() if x.startswith("attached:")), "")
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "cannot be given pictures" in e["data"].get("text", "")]
        check("image" not in parts and "screen.png at .workroom/attachments/screen.png: 70 bytes" in got and notes,
              "an agent that takes no images gets the picture as a file in its work copy, and the task says so", f"{parts} | {got} | {notes}")
        w.kill(signal.SIGTERM)

    def notes():
        """the project's AGENTS.md reaches an ACP agent ahead of its first prompt"""
        repo_n = new_repo(base / "repo-acp-agents")
        (repo_n / "AGENTS.md").write_text("acp-agents-rule\n"); git(repo_n, "add", "-A"); git(repo_n, "commit", "-q", "-m", "rules")
        pn = h.ok("POST", "/api/projects", {"path": str(repo_n)})["id"]
        t = h.new_task(pn, "preamble", title="Notes", start=True)
        told = next((x for x in "\n".join(says(h.wait(t, idle))).splitlines() if x.startswith("preamble: ")), "")
        check("(its AGENTS.md), which you follow:" in told and "acp-agents-rule" in told,
              "a project's AGENTS.md is passed to an ACP agent ahead of its first prompt, named as such", told[-300:])

    def caches():
        """a read-only bind of a tool's packages in the sandbox's home folder reaches an ACP agent's commands (#260)"""
        registry = base / "acp-cargo-registry"; registry.mkdir()
        (registry / "marker").write_text("a crate\n")
        home6, repo6 = base / "h-acp6", new_repo(base / "repo-acp6")
        w = Workroom(home6, {**env, "WORKROOM_AGENT_LOGIN_FILE": "none", "WORKROOM_AGENT_ARGS": "acp",
                             "WORKROOM_AGENT_EXTRA_RO": f"{registry}=/tmp/home/.cargo/registry"}).start(); others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(repo6)})["id"]
        t = w.new_task(pid, "env CARGO_HOME\nenv RUSTUP_HOME\nexists /tmp/home/.cargo/registry/marker", title="Caches", start=True)
        said = "\n".join(says(w.wait(t, idle))).splitlines()
        check("CARGO_HOME=/tmp/home/.cargo" in said and "RUSTUP_HOME=(unset)" in said and "exists: /tmp/home/.cargo/registry/marker yes" in said,
              "an ACP agent, whose home folder is its own, is told where a bind of cargo's packages is (CARGO_HOME), and nothing for a tool with none", str(said))
        w.kill(signal.SIGTERM)

    def asked():
        """an ACP agent that opens a conversation without a sign-in: its models, thinking levels and commands are in the
        menus before any turn"""
        w = Workroom(base / "h-acp-asked", {"WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp",
                                           "WORKROOM_AGENT_LOGIN_FILE": "none", "WORKROOM_AGENT_EGRESS": ""}).start(); others.append(w)
        r = until(lambda: [r for r in [w.ok("GET", "/api/state")["agent_reports"].get("acp", {})] if r.get("probed")], "the ACP agent's report", 15)[0]
        check([m["value"] for m in r.get("models", [])] == ["fast", "smart"] and [e["value"] for e in r.get("efforts", [])] == ["low", "high"]
              and [c["name"] for c in r.get("commands", [])] == ["explain", "tidy"] and r.get("images") is True,
              "an ACP agent that needs no sign-in to open a conversation is asked what it offers when Workroom starts", str(r)[:400])
        w.kill(signal.SIGTERM)

    def profiles():
        """two named ACP profiles (accounts of kind acp) side by side, each with its own words, network and sign-in (#212)"""
        me = base / "acp-prof-home"; (me / ".fast").mkdir(parents=True)
        (me / ".fast" / "token.json").write_text("not a real sign-in\n")
        cfg = base / "acp-prof-settings" / "config.toml"; cfg.parent.mkdir()
        cfg.write_text(f'[agent]\nkinds = "fast,slow"\n\n'
                       f'[accounts.fast]\nkind = "acp"\nprogram = "{FAKE_ACP}"\nargs = "acp --profile fast --sign-in /run/workroom-login/credentials.json"\n'
                       f'egress = "fast.example.com:443"\nlogin_file = "~/.fast/token.json"\n\n'
                       f'[accounts.slow]\nkind = "acp"\nprogram = "{FAKE_ACP}"\nargs = "acp --profile slow"\n')
        w = Workroom(base / "h-acp-prof", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)}); w.env.pop("WORKROOM_AGENT_LOGIN_FILE", None)
        w.start(); others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-acp-prof"))})["id"]
        offered = next(p for p in w.ok("GET", "/api/state")["projects"] if p["id"] == pid)["kinds"]
        check([k["word"] for k in offered][1:] == ["fast", "slow"], "each named ACP profile is offered by its own id", str(offered))
        reports = until(lambda: (lambda r: r if all(r.get(i, {}).get("probed") for i in ("fast", "slow")) else None)(w.ok("GET", "/api/state")["agent_reports"]),
                        "both profiles' reports", 30)
        # Asked with no sign-in, the profile that wants one says only what initialize says; the other opens a conversation.
        check(reports and reports["fast"].get("why") and [m["value"] for m in reports["slow"].get("models", [])] == ["fast", "smart"],
              "each profile is asked what it offers at start, under its own id", str(reports)[:400])
        text = json.dumps(w.ok("GET", "/api/consent"))
        check("started as `acp --profile fast --sign-in" in text and "sign-in " + str(me / ".fast" / "token.json") in text and "started as `acp --profile slow`" in text and "fast.example.com:443" in text,
              "\"Before you start\" names each profile with its own words and network", text[:800])
        said = {}
        for i in ("fast", "slow"):
            t = w.ok("POST", "/api/tasks", {"project_id": pid, "title": i, "prompt": "argv\nexists /run/workroom-login/credentials.json", "kind": i})["id"]
            w.ok("POST", f"/api/tasks/{t}/start")
            v = w.wait(t, idle)
            ready = next((e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "Sandbox ready" in e["data"]["text"]), "")
            said[i] = ("\n".join(says(v)), ready)
        check("--profile fast" in said["fast"][0] and "--profile slow" not in said["fast"][0] and "--profile slow" in said["slow"][0],
              "a task of each profile runs its program with that profile's own words", str(said)[:600])
        # The stand-in opens its conversation only when it can read the sign-in it was told of: the profile's own file.
        check("args: " in said["fast"][0] and "credentials.json no" in said["slow"][0],
              "the profile that names a sign-in file is shown it as its conversation opens, and the other none", str(said)[:600])
        check("fast.example.com:443" in said["fast"][1] and "Network: none" in said["slow"][1],
              "each profile's sandbox reaches its own network list and nothing of the other's", str(said)[:600])
        # One gate for both protocols (#217): Claude Code's request and an ACP agent's that name the sign-in, and an edit
        # in plan mode, are refused before any rule, with the same entry in the record.
        gated = {}
        for kind in ("claude", "slow"):
            t = w.ok("POST", "/api/tasks", {"project_id": pid, "title": f"Gate {kind}", "kind": "" if kind == "claude" else kind,
                                            "prompt": "bash cat /run/workroom-login/credentials.json\nsay done"})["id"]
            w.ok("POST", f"/api/tasks/{t}/start"); w.wait(t, idle)
            p = w.ok("POST", "/api/tasks", {"project_id": pid, "title": f"Plan {kind}", "kind": "" if kind == "claude" else kind,
                                            "prompt": "write planned.txt x\nsay done"})["id"]
            w.ok("POST", f"/api/tasks/{p}/config", {"mode": "plan"})
            w.ok("POST", f"/api/tasks/{p}/start"); w.wait(p, idle)
            gated[kind] = [(e["decision"], e["why"]) for e in record_of(w, t, "permission.rule") + record_of(w, p, "permission.rule")]
        check(len(gated["claude"]) == 2 and gated["claude"] == gated["slow"] and all(d == "deny" for d, _ in gated["claude"])
              and "sign-in" in gated["claude"][0][1] and "plan mode" in gated["claude"][1][1],
              "Claude Code's and an ACP agent's requests are refused by the same checks, with the same record entries", str(gated)[:600])
        # What a profile offered in its turn is kept in the agent_offers table, by its program and words (#219): after a
        # restart, whose ask cannot open a conversation without the sign-in, its models are still offered.
        w.kill(signal.SIGTERM); w.start()
        kept = until(lambda: [r for r in [w.ok("GET", "/api/state")["agent_reports"].get("fast")] if r and r.get("why")], "the fast profile asked again", 30)
        check(kept and [m["value"] for m in kept[0].get("models", [])] == ["fast", "smart"],
              "what a profile's turn offered is kept across a restart, though the ask at start could not open a conversation", str(kept)[:400])
        # Its words changed while Workroom was stopped: another program as far as offers go, so the old models are not shown.
        w.kill(signal.SIGTERM)
        cfg.write_text(cfg.read_text().replace("--profile fast ", "--profile faster "))
        w.start()
        fresh = until(lambda: [r for r in [w.ok("GET", "/api/state")["agent_reports"].get("fast")] if r and r.get("why")], "the changed profile asked", 30)
        check(fresh and "models" not in fresh[0],
              "a profile whose words changed does not offer what its old words offered", str(fresh)[:400])
        w.kill(signal.SIGTERM)

    def at_once():
        """the agents of the settings are asked what they offer at the same time, not one after another (#258)"""
        import time
        cfg = base / "acp-once-settings" / "config.toml"; cfg.parent.mkdir()
        ids = ["one", "two", "three"]
        cfg.write_text('[agent]\nkinds = "one,two,three"\n' + "".join(
            f'\n[accounts.{i}]\nkind = "acp"\nprogram = "{FAKE_ACP}"\nargs = "acp --slow-init --profile {i}"\n' for i in ids))
        began = time.monotonic()
        w = Workroom(base / "h-acp-once", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(w)
        until(lambda: all(w.ok("GET", "/api/state")["agent_reports"].get(i, {}).get("probed") for i in ids), "the three reports", 40)
        took = time.monotonic() - began
        # Each waits three seconds before it answers initialize: one after another would take nine and more.
        check(took < 8, "three agents that are slow to answer are asked at once: the menus wait for the slowest, not the sum", f"{took:.1f} s")
        w.kill(signal.SIGTERM)

    def per_project():
        """two projects each run an ACP program of their own, by agent.program and agent.args of the project (#220)"""
        ra, rb = new_repo(base / "repo-acp-pa"), new_repo(base / "repo-acp-pb")
        cfg = base / "acp-pp-settings" / "config.toml"; cfg.parent.mkdir()
        own = lambda repo, words: (f'[projects."{repo}"]\nagent.kind = "acp"\nagent.program = "{FAKE_ACP}"\n'
                                   f'agent.args = "{words}"\nagent.egress = ""\n')
        cfg.write_text(own(ra, "acp --profile pa") + "\n" + own(rb, "acp --profile pb"))
        w = Workroom(base / "h-acp-pp", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(w)
        pa = w.ok("POST", "/api/projects", {"path": str(ra)})["id"]
        pb = w.ok("POST", "/api/projects", {"path": str(rb)})["id"]
        text = json.dumps(w.ok("GET", "/api/consent"))
        check("started as `acp --profile pa`" in text and "started as `acp --profile pb`" in text,
              "\"Before you start\" names each project's own words", text[:900])
        said = {}
        for p in (pa, pb):
            t = w.new_task(p, "argv", title=f"P{p}", start=True)
            said[p] = next((x for x in "\n".join(says(w.wait(t, idle))).splitlines() if x.startswith("args: ")), "")
        check("--profile pa" in said[pa] and "--profile pb" in said[pb], "each project runs its ACP program with its own words", str(said))
        # A project's own words are widening: changed from the page, "Before you start" asks again.
        v = w.ok("POST", f"/api/projects/{pb}/settings", {"key": "agent.args", "value": "acp --profile pc"})
        check(v.get("consent_needed") is True and 'agent.args = "acp --profile pc"' in cfg.read_text(),
              "a project's own agent.args is saved, and \"Before you start\" asks again", str(v.get("said")))
        w.kill(signal.SIGTERM)

    def questions():
        """an ACP agent asks the person a question mid-turn with Workroom's ask_user, on the same card as Claude Code's
        (#214), and proposes follow-up tasks the person starts or dismisses (#256)"""
        cfg = base / "acp-ask-settings" / "config.toml"; cfg.parent.mkdir()
        # Messages are off: the server is given for the question alone.
        w = Workroom(base / "h-acp-ask", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
                                          "WORKROOM_AGENT_ARGS": "acp --mcp-http", "WORKROOM_AGENT_EGRESS": "", "WORKROOM_MESSAGES_REACH": "off"}).start()
        others.append(w)
        pid = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-acp-ask"))})["id"]
        t = w.new_task(pid, 'wr list\nwr ask_user {"question": "Which base?", "options": ["main", "next"]}\nsay done', title="Ask", start=True)
        v = w.wait(t, lambda v: v["permissions"])
        q = v["permissions"][0]
        check(q["tool"] == "AskUserQuestion" and q["input"]["questions"][0]["question"] == "Which base?"
              and [o["label"] for o in q["input"]["questions"][0]["options"]] == ["main", "next"],
              "the question is a request for the person in the shape of Claude Code's own, so the page shows the same card", str(q)[:400])
        waiting = w.ok("GET", "/api/state")["waiting"]
        asked_rec = record_of(w, t, "permission.ask")
        check([x["permission_id"] for x in waiting] == [q["id"]] and asked_rec and asked_rec[0]["tool"] == "AskUserQuestion" and asked_rec[0]["what"] == "Which base?",
              "it waits on the person across tasks, and the record has it as permission.ask, as Claude Code's question", str(waiting)[:300] + str(asked_rec)[:300])
        w.ok("POST", f"/api/permissions/{q['id']}/answer", {"decision": "allow", "answers": {"Which base?": "next"}})
        said = "\n".join(says(w.wait(t, idle)))
        check("tools: ask_user, propose_task" in said and "send_message" not in said,
              "with messages off the agent's server offers the question and proposal tools alone", said[-600:])
        check("ask_user said: The person answered: next" in said and said.rstrip().endswith("done"),
              "the person's answer is the call's result, and the agent goes on in the same turn", said[-600:])
        check([r["answers"] for r in record_of(w, t, "permission.answer")] == [{"Which base?": "next"}],
              "the answer is in the record as permission.answer", str(record_of(w, t, "permission.answer")))
        # Declined from the card: the agent is told, and goes on.
        w.ok("POST", f"/api/tasks/{t}/prompt", {"text": 'wr ask_user {"question": "Release now?"}'})
        q = w.wait(t, lambda v: v["permissions"])["permissions"][0]
        w.ok("POST", f"/api/permissions/{q['id']}/answer", {"decision": "deny", "message": "The person did not answer the question."})
        said = "\n".join(says(w.wait(t, idle)))
        check("ask_user said: The person did not answer: The person did not answer the question." in said, "a declined question is said to the agent", said[-400:])
        # A program that gives up on the call: the card is taken away, and an answer after that is refused.
        w.ok("POST", f"/api/tasks/{t}/prompt", {"text": 'wrgive 3 ask_user {"question": "Still there?"}\nsay after'})
        q = w.wait(t, lambda v: v["permissions"])["permissions"][0]
        # The turn may end before Workroom's next look at the call: the word of why comes either way.
        v = w.wait(t, lambda v: idle(v) and any(e["kind"] == "answer" and e["data"].get("permission_id") == q["id"] for e in v["events"]))
        status, _ = w.call("POST", f"/api/permissions/{q['id']}/answer", {"decision": "allow", "answers": {"Still there?": "yes"}})
        gone = [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("permission_id") == q["id"]]
        check(not v["permissions"] and status == 409 and gone and gone[0]["by"] == "workroom" and "the call was given up" in gone[0]["message"],
              "a question whose call the program gave up on is taken off the page, says why, and takes no answer", f"{status} {gone}")
        # A program that gives up on the call and ends its turn at once: the turn's end takes the card away first,
        # and the person is still told why, once.
        w.ok("POST", f"/api/tasks/{t}/prompt", {"text": 'wrgive 3 ask_user {"question": "Gone already?"}'})
        q = w.wait(t, lambda v: v["permissions"])["permissions"][0]
        try:
            v = w.wait(t, lambda v: idle(v) and any(e["kind"] == "answer" and e["data"].get("permission_id") == q["id"] for e in v["events"]), secs=15)
        except AssertionError:
            v = w.task(t)
        gone = [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("permission_id") == q["id"]]
        check(not v["permissions"] and len(gone) == 1 and "the call was given up" in gone[0]["message"],
              "a question whose program gave it up and ended its turn at once still says why it went", str(gone))
        # A question that names the agent's sign-in is refused before the person, as every request that does.
        w.ok("POST", f"/api/tasks/{t}/prompt", {"text": 'wr ask_user {"question": "May I read /run/workroom-login/credentials.json?"}'})
        said = "\n".join(says(w.wait(t, idle)))
        rule = record_of(w, t, "permission.rule")
        check("ask_user said: error: This request names the agent's sign-in file" in said and rule and rule[-1]["decision"] == "deny",
              "a question that names the sign-in is refused by the rule every request meets", said[-300:] + str(rule)[-300:])

        # A follow-up task proposed by the agent waits for the person; nothing is made or started until they say (#256).
        other = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-acp-elsewhere"))})
        before = len(w.ok("GET", "/api/state")["tasks"])
        calls = [{"title": "Fix the docs", "prompt": "say fixing the docs"},
                 {"title": "Over there", "prompt": "say working elsewhere", "project": other["name"]},
                 {"title": "Nowhere", "prompt": "say nowhere", "project": "no project by this name"},
                 {"title": "One too many", "prompt": "say more"}]
        w.ok("POST", f"/api/tasks/{t}/prompt", {"text": "\n".join("wr propose_task " + json.dumps(c) for c in calls)})
        said = [x for x in "\n".join(says(w.wait(t, idle))).splitlines() if x.startswith("propose_task said:")]
        st = w.ok("GET", "/api/state")
        props = st["proposals"]
        check(len(said) == 4 and all("Proposed as #" in x and "nothing starts by itself" in x for x in said[:3]) and "at most 3" in said[3],
              "a turn proposes up to three tasks, and is told the same whether the project it named is the person's or not", str(said))
        check([(p["title"], p["project_id"]) for p in props] == [("Fix the docs", pid), ("Over there", other["id"]), ("Nowhere", pid)]
              and len(st["tasks"]) == before and props[0]["from_task"] == t,
              "the proposals wait for the person, each with the project it belongs in, and no task is made", str(props)[:500])
        made = record_of(w, t, "proposal.make")
        check(len(made) == 3 and made[0]["prompt"] == "say fixing the docs" and len(made[0]["sha256"]) == 64,
              "each proposal is in the record by the agent, with its words and their SHA-256", str(made)[:400])
        # Started by the person: made in the project it names, by the person, and run as that project's agent.
        took = w.ok("POST", f"/api/proposals/{props[1]['id']}/accept", {})
        v = w.wait(took["task"], idle)
        check(took["started"] is True and v["task"]["project_id"] == other["id"] and "working elsewhere" in "\n".join(says(v)),
              "a proposal the person starts is made in its project and runs", str(took))
        status, _ = w.call("POST", f"/api/proposals/{props[1]['id']}/accept", {})
        w.ok("POST", f"/api/proposals/{props[0]['id']}/dismiss", {})
        status2, _ = w.call("POST", f"/api/proposals/{props[0]['id']}/accept", {})
        kept = w.ok("POST", f"/api/proposals/{props[2]['id']}/accept", {"start": False})
        made_kept = w.ok("GET", f"/api/tasks/{kept['task']}")["task"]
        check(status == 409 and status2 == 409 and made_kept["state"] == "new" and w.ok("GET", "/api/state")["proposals"] == [],
              "a proposal is decided once: started, dismissed, or made without starting", f"{status} {status2} {made_kept['state']}")
        acc, dis = w.entries("proposal.accept"), w.entries("proposal.dismiss")
        check(len(acc) == 2 and all(e["actor"] == "person" for e in acc + dis) and len(dis) == 1 and dis[0]["detail"]["proposal"] == props[0]["id"],
              "the person's starts and dismissals are in the record", str(acc)[:300] + str(dis)[:300])
        w.kill(signal.SIGTERM)

    for fn in (probed, one, no_with_words, four, no_images, notes, caches, two, quota, script, three, asked, profiles, at_once, per_project, questions):
        part(fn)
    h.kill(signal.SIGTERM)
