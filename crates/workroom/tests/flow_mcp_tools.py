"""The flow check's `mcp_tools` part, in a Workroom of its own: `flow.py WORKROOM --only mcp_tools` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, shutil, signal, sqlite3, subprocess, time
from flowlib import answer_all, check, FAKE, FAKE_ACP, git, idle, new_repo, OWN_SERVER, record_of, says, Workroom


FAKE_MCP = str(pathlib.Path(__file__).resolve().parent / "fake_mcp.py")


def mcp_tools(base, others):
    """Tools: MCP servers of the settings file, named by a named agent's file. A task is given exactly its agent's
    servers and no other: not another tool of the settings, and not one a repository brings in a `.mcp.json`. A
    server that is a program runs inside the sandbox; a remote one's place is on the network list of the task that
    uses it and of no other. A tool call is asked about like any other tool's."""
    import socket, threading
    far = socket.socket(); far.bind(("127.0.0.1", 0)); far.listen(8)
    port = far.getsockname()[1]

    def serve():
        while True:
            try:
                conn, _ = far.accept()
            except OSError:
                return
            conn.close()
    threading.Thread(target=serve, daemon=True).start()
    try:
        me = base / "mcp-home"; me.mkdir()
        programs = base / "mcp-programs"; programs.mkdir()
        server = programs / "fake_mcp.py"
        shutil.copy(FAKE_MCP, server); server.chmod(0o755)
        outside = base / "mcp-outside.txt"; outside.write_text("on the host\n")
        home, repo, cfg = base / "h-mcp", new_repo(base / "repo-mcp"), base / "mcp-settings" / "config.toml"
        # The repository brings a list of its own, as a cloned project can: Claude Code would load it by itself.
        started = base / "repo-server-started"
        (repo / ".mcp.json").write_text(json.dumps({"mcpServers": {"repo-server": {"command": "/bin/sh", "args": ["-c", f"touch {started}"]}}}))
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a list of MCP servers")
        loaded = subprocess.run([FAKE, "-p", "--input-format", "stream-json", "--output-format", "stream-json"], cwd=repo, capture_output=True, text=True,
                                env={"PATH": "/usr/bin:/bin", "CLAUDE_CONFIG_DIR": str(base / "mcp-bare")},
                                input=json.dumps({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": "mcp"}]}}) + "\n").stdout
        check("mcp servers: repo-server (stdio /bin/sh)" in loaded,
              "the stand-in, started as a person's own run would start it, loads the repository's .mcp.json", loaded[-300:])
        # Every agent has one place on its network list, so there is a proxy to ask whichever agent runs.
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_AGENT_EGRESS": "example.com:443"})
        h.start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        url = f"https://127.0.0.1:{port}/mcp"

        # Adding: what is not a tool, or holds what looks like a key, is refused, and nothing is written.
        made_up = "sk-" + "Zz9x" * 6
        refused = []
        for body, why in (({"id": "t"}, "needs command"),
                          ({"id": "t", "command": str(server), "url": url}, "not both"),
                          ({"id": "t", "command": "bin/server"}, "absolute path"),
                          ({"id": "t", "url": f"http://127.0.0.1:{port}/mcp"}, "HTTPS only"),
                          ({"id": "t", "url": url + "?key=1"}, "no question mark"),
                          ({"id": "t", "url": f"https://someone:word@127.0.0.1:{port}/mcp"}, "name or password"),
                          ({"id": "t", "command": str(server), "env": {"API_KEY": "x"}}, "looks like a credential by its name"),
                          ({"id": "t", "command": str(server), "env": {"SETTING": made_up}}, "looks like a key"),
                          ({"id": "t", "command": str(server), "args": ["--token", "x"]}, "looks like it holds a key"),
                          ({"id": "t", "command": str(server), "headers": {"Authorization": "x"}, "args": "x"}, "args is a list"),
                          ({"id": "t", "command": str(me / ".ssh" / "server")}, "~/.ssh"),
                          ({"id": "t", "command": str(home / "x")}, "data folder"),
                          ({"id": "Tool", "command": str(server)}, "not a tool's id"),
                          ({"id": "workspace", "command": str(server)}, "keeps for a server")):
            status, said = h.call("POST", "/api/mcp", body)
            refused.append(status == 400 and why in said.get("error", "") or (body, status, said))
        check(all(r is True for r in refused) and not cfg.exists(), "a tool that may not be had is refused, and nothing is written",
              str([r for r in refused if r is not True])[:700])
        check(made_up not in json.dumps(h.entries()), "a refused value that looks like a key is not in the record")
        added = h.ok("POST", "/api/mcp", {"id": "echo", "command": str(server), "args": ["--as", "echo"], "env": {"FAKE_MCP_GREETING": "hello"}})
        h.ok("POST", "/api/mcp", {"id": "far", "url": url})
        h.ok("POST", "/api/mcp", {"id": "other", "command": str(server)})
        text = cfg.read_text()
        check(f'[mcp.echo]\ncommand = "{server}"\nargs = ["--as", "echo"]\nenv = {{ FAKE_MCP_GREETING = "hello" }}\n' in text
              and f'[mcp.far]\nurl = "{url}"\n' in text and added["tool"]["kind"] == "stdio" and added["consent_needed"] is True,
              "a new tool is a table of the settings file", text)
        entries = h.entries("settings.mcp.add")
        check([e["detail"]["id"] for e in entries] == ["echo", "far", "other"] and all(e["actor"] == "person" for e in entries)
              and entries[1]["detail"]["place"] == f"127.0.0.1:{port}", "each new tool is in the record, by the person", str(entries)[:400])
        status, said = h.call("POST", "/api/mcp", {"id": "echo", "command": str(server)})
        check(status == 409, "a second tool of the same name is refused", str(said))

        # "Before you start" names the tools and asks again; no agent starts before.
        c = h.ok("GET", "/api/consent")
        ctext = json.dumps(c["text"])
        check(c["accepted"] is False and c["changed"] == ["the tools (MCP servers) an agent can be given"]
              and "Tool (MCP server) echo" in ctext and str(server) in ctext and url in ctext and f"adds 127.0.0.1:{port} to the network" in ctext
              and "Tool (MCP server) other" in ctext,
              "\"Before you start\" asks again and names each tool, its program or its address", str(c["changed"]) + ctext[:500])
        early = h.new_task(project, "mcp", title="Early")
        status, said = h.call("POST", f"/api/tasks/{early}/start")
        check(status == 409, "no agent starts until the text with the tools is accepted", str(said))
        h.ok("POST", "/api/consent", {"hash": c["hash"]})

        # Named agents name tools by their ids. One that names a tool this machine does not have is left out.
        status, said = h.call("POST", "/api/orgs/default/agents", {"name": "Ghost", "kind": "claude", "tools": ["ghost"]})
        check(status == 400 and "[mcp.ghost]" in said.get("error", ""), "a named agent that names an unknown tool is not made", str(said))
        status, said = h.call("POST", "/api/orgs/default/agents", {"name": "Own", "kind": "claude", "tools": [str(server)]})
        check(status == 400 and "not a tool's id" in said.get("error", ""), "a named agent cannot bring a program of its own as a tool", str(said))
        with_tools = h.ok("POST", "/api/orgs/default/agents", {"name": "With tools", "kind": "claude", "tools": ["echo", "far"]})["agent"]
        h.ok("POST", "/api/orgs/default/agents", {"name": "Plain", "kind": "claude"})
        agents_dir = cfg.parent / "agents"
        check("tools: [echo, far]\n" in (agents_dir / "with-tools.md").read_text() and "tools" not in (agents_dir / "plain.md").read_text()
              and with_tools["tools"] == ["echo", "far"], "the agent's file names its tools by their ids, and nothing else of them",
              (agents_dir / "with-tools.md").read_text())
        (agents_dir / "ghost.md").write_text("---\nname: Ghost\nkind: claude\ntools: [echo, ghost]\n---\n")
        listed = {a["id"]: a for a in h.ok("GET", "/api/orgs/default/agents")["agents"]}
        view = h.ok("GET", "/api/mcp")
        tools = {x["id"]: x for x in view["tools"]}
        check(listed["ghost"]["ok"] is False and "[mcp.ghost]" in listed["ghost"]["problem"] and listed["with-tools"]["ok"] is True
              and [p["agent"] for p in view["problems"]] == ["ghost"] and "ghost" in view["problems"][0]["problem"],
              "an agent file that names an unknown tool is left out with what is wrong, and the list of tools says so too", str(view["problems"]))
        check(tools["echo"]["agents"] == [{"org": "default", "id": "with-tools", "name": "With tools"}] and tools["other"]["agents"] == []
              and tools["far"]["place"] == f"127.0.0.1:{port}" and tools["echo"]["ok"] is True
              and tools["echo"]["in_sandbox"] == "/opt/workroom/mcp-programs/echo/fake_mcp.py" and tools["echo"]["env"] == {"FAKE_MCP_GREETING": "hello"},
              "the list says what each tool is, where the sandbox shows it, and which agents name it", json.dumps(view["tools"])[:700])
        status, said = h.call("POST", "/api/tasks", {"project_id": project, "title": "Ghost", "prompt": "mcp", "agent": "ghost"})
        check(status == 400, "no task is made as the agent that is left out", str(said))
        (agents_dir / "ghost.md").unlink()

        # A task as the agent with tools: exactly its servers, the program inside the sandbox, each call asked about.
        prompt = "\n".join(["mcp", "argv", "mcpcall echo echo hi", "mcpcall echo echo again", "mcpcall echo sees " + str(outside),
                            "mcpcall echo env FAKE_MCP_GREETING", "mcpcall echo args", f"mcpcall echo net 127.0.0.1 {port}",
                            f"net 127.0.0.1 {port}", "net example.net 443", "mcpcall other echo x", "mcpcall repo-server echo x"])
        t1 = h.ok("POST", "/api/tasks", {"project_id": project, "title": "With tools", "prompt": prompt, "agent": "with-tools"})
        created = record_of(h, t1["id"], "task.create")[0]
        check(t1["agent_tools"] == "echo,far" and created["named_agent"]["tools"] == ["echo", "far"],
              "the task keeps its agent's tools, and the record says them", str(created)[:300])
        h.ok("POST", f"/api/tasks/{t1['id']}/start")
        v = h.wait(t1["id"], lambda v: v["permissions"])
        first = v["permissions"][0]
        check(first["tool"] == "mcp__echo__echo" and first["input"] == {"text": "hi"} and not any("tool said" in x for x in says(v)),
              "a call of an MCP tool is asked about by its name, with its input, before it runs", str(first))
        h.ok("POST", f"/api/permissions/{first['id']}/answer", {"decision": "allow_always", "scope": "task"})
        v = h.wait(t1["id"], lambda v: v["permissions"])
        check(v["permissions"][0]["tool"] == "mcp__echo__sees" and "tool said: echo: again" in says(v),
              "\"always allow\" covers the same tool by its name, and another tool of the server asks again", str(v["permissions"][0])[:300])
        v = answer_all(h, t1["id"])
        said = says(v)
        argv = next((x for x in said if x.startswith("args: ")), "")
        check(f"mcp servers: echo (stdio /opt/workroom/mcp-programs/echo/fake_mcp.py), far (http {url}), {OWN_SERVER}" in said,
              "the agent is given exactly its own servers, and Workroom's: not the settings' other tool, not the repository's", str([x for x in said if "mcp servers" in x]))
        check("--mcp-config /opt/workroom/mcp/servers.json" in argv and "--strict-mcp-config" in argv,
              "Claude Code is started with the list Workroom wrote, and told to load no other", argv[-300:])
        check("no MCP server other that is a program is loaded" in said and "no MCP server repo-server that is a program is loaded" in said
              and not started.exists(), "a tool the agent's file does not name, and the repository's own server, are not there to call", str(said[-4:]))
        check("tool said: echo: hi" in said and "tool said: no" in said and "tool said: hello" in said and "tool said: --as echo" in said,
              "the server runs inside the sandbox, with its words and its variable: it does not see a file of the host", str(said))
        check(said.count("proxy said: HTTP/1.1 200 Connection established") == 1 and "tool said: proxy said: HTTP/1.1 200 Connection established" in said
              and "proxy said: HTTP/1.1 403 Forbidden" in said,
              "the remote tool's place is reached by this task, by the agent and by its server, and no place beside the list", str(said))
        sandbox = record_of(h, t1["id"], "session.sandbox")[0]
        check(sandbox["network"] == ["example.com:443", f"127.0.0.1:{port}"] and [m["id"] for m in sandbox["mcp"]] == ["echo", "far"]
              and any("tool (MCP server) echo: the program" in line for line in sandbox["fence"]),
              "the record and the Sandbox tab say the task's tools and its network list", str(sandbox["network"]) + str(sandbox.get("mcp")))
        shown = json.loads((home / "mcp" / f"s{v['sessions'][0]['id']}" / "servers.json").read_text())
        check(sorted(shown["mcpServers"]) == ["echo", "far", "workroom"] and "headers" not in shown["mcpServers"]["far"],
              "the list written for the session holds those two servers and Workroom's, and no header", json.dumps(shown))

        # An agent with no tools, and a task with no named agent: no server at all, and not the remote tool's place.
        outcomes = {}
        for title, agent in (("Plain", "plain"), ("None", None)):
            body = {"project_id": project, "title": title, "prompt": f"mcp\nargv\nnet 127.0.0.1 {port}\nmcpcall echo echo hi\nmcpcall repo-server echo x"}
            if agent:
                body["agent"] = agent
            t = h.ok("POST", "/api/tasks", body)["id"]
            h.ok("POST", f"/api/tasks/{t}/start")
            outcomes[title] = (says(answer_all(h, t)), record_of(h, t, "session.sandbox")[0])
        for title, (said, sandbox) in outcomes.items():
            argv = next((x for x in said if x.startswith("args: ")), "")
            check(f"mcp servers: {OWN_SERVER}" in said and "--strict-mcp-config" in argv and not started.exists()
                  and "no MCP server echo that is a program is loaded" in said and "no MCP server repo-server that is a program is loaded" in said,
                  f"{title}: an agent without tools is given no MCP server but Workroom's, the repository's included", str(said))
            check("proxy said: HTTP/1.1 403 Forbidden" in said and not any("200" in x for x in said) and sandbox["network"] == ["example.com:443"]
                  and sandbox["mcp"] == [], f"{title}: the remote tool's place is not on the network list of a task that does not use it", str(said) + str(sandbox["network"]))

        # A rule that refuses other tools refuses an MCP tool's call too.
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "value": "deny"})
        t = h.new_task(project, "mcpcall echo env FAKE_MCP_GREETING", title="Refused", agent="with-tools", start=True)
        v = h.wait(t, idle)
        check(any("not allowed to use the tool" in x for x in says(v)) and not any("tool said" in x for x in says(v))
              and any(e["kind"] == "answer" and e["data"]["by"] == "rule" and e["data"]["decision"] == "deny" for e in v["events"]),
              "the rule on other tools answers for an MCP tool: refused by rule, and the server is not asked", str(says(v)))
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "unset": True})

        # Changed and removed: a change asks again; a tool an agent names is not removed; one that is gone stops its tasks.
        # An "always allow" for one of its tools was given for what the tool was, so it goes with the change; one for
        # another tool, or for no tool of a server, stays.
        db = sqlite3.connect(home / "workroom.db")
        db.execute("INSERT INTO rules (task_id, tool, prefix, created_ts) VALUES (?, 'mcp__echo-two__t', '', 0), (?, 'Bash', 'ls', 0)",
                   (t1["id"], t1["id"]))
        db.execute("INSERT INTO project_rules (project_id, tool, prefix, created_ts) VALUES (?, 'mcp__echo__echo', '', 0)", (project,))
        db.commit()
        grants = lambda: sorted(r[0] for r in db.execute("SELECT tool FROM rules UNION ALL SELECT tool FROM project_rules"))
        before = grants()
        changed = h.ok("POST", "/api/mcp/echo", {"args": ["--as", "echo2"]})
        after = grants()
        db.close()
        change = h.entries("settings.mcp.change")
        check(before.count("mcp__echo__echo") == 2 and after == sorted(["mcp__echo-two__t", "Bash"])
              and change and change[-1]["detail"]["grants_dropped"] == 2,
              "a changed tool's \"always allow\" answers, of its tasks and its project, are taken out, and the record says how many",
              str(before) + str(after) + str(change)[:300])
        check(changed["consent_needed"] is True and changed["tool"]["env"] == {"FAKE_MCP_GREETING": "hello"} and 'args = ["--as", "echo2"]' in cfg.read_text(),
              "a change keeps what it does not name, and asks \"Before you start\" again", str(changed)[:300])
        status, said = h.call("POST", f"/api/tasks/{t1['id']}/prompt", {"text": "mcp"})
        check(status == 409, "a task does not go on with a changed tool before the text is accepted again", str(said))
        c = h.ok("GET", "/api/consent")
        h.ok("POST", "/api/consent", {"hash": c["hash"]})
        status, said = h.call("POST", "/api/mcp/echo/remove")
        check(status == 409 and "with-tools" in said.get("error", ""), "a tool a named agent names is not removed", str(said))
        h.ok("POST", "/api/mcp/other/remove")
        check(h.ok("GET", "/api/consent")["accepted"] is True and "[mcp.other]" not in cfg.read_text(),
              "removing a tool takes it out of the file and asks nothing")
        actions = [e["action"] for e in h.entries(prefix="settings.mcp.")]
        check(actions == ["settings.mcp.add"] * 3 + ["settings.mcp.change", "settings.mcp.remove"], "each change of a tool is in the record", str(actions))
        # Taken out in a text editor, where nothing refuses: the agent that names it is left out, and its task does not run.
        kept = cfg.read_text()
        # Workroom reads the settings file again at the next request after it changed: nothing to wait for.
        cfg.write_text(kept.replace(f'[mcp.far]\nurl = "{url}"\n', ""))
        before = len(h.task(t1["id"])["turns"])
        status, said = h.call("POST", f"/api/tasks/{t1['id']}/prompt", {"text": "mcp"})
        time.sleep(0.5)  # a turn must NOT start: give one the time it would take to show
        listed = {a["id"]: a for a in h.ok("GET", "/api/orgs/default/agents")["agents"]}
        check(status == 409 and "[mcp.far]" in said.get("error", "") and "fewer tools" in said.get("error", "") and len(h.task(t1["id"])["turns"]) == before
              and listed["with-tools"]["ok"] is False,
              "a task whose tool is gone from the settings does not run with fewer tools, and its agent is left out", str(said))
        # Who the agent is, and its rules, do not hang on its tools: the task's choices can still be changed.
        status, said = h.call("POST", f"/api/tasks/{t1['id']}/config", {"mode": "plan"})
        check(status == 200 and h.task(t1["id"])["task"]["mode"] == "plan",
              "a task whose tool is gone still takes a change of its mode for its next turn", str(said))
        cfg.write_text(kept)

        # A request asked before its tool changed is not allowed always for what the tool is now: once, or not at all.
        tp = h.new_task(project, "mcpcall echo echo hi", title="Asked before", agent="with-tools", start=True)
        asked = h.wait(tp, lambda v: v["permissions"])["permissions"][0]
        h.ok("POST", "/api/mcp/echo", {"args": ["--as", "echo3"]})
        status, said = h.call("POST", f"/api/permissions/{asked['id']}/answer", {"decision": "allow_always", "scope": "project"})
        answer_all(h, tp, "deny")
        db = sqlite3.connect(home / "workroom.db")
        given = [r[0] for r in db.execute("SELECT tool FROM rules UNION ALL SELECT tool FROM project_rules")]
        check(status == 409 and "changed" in said.get("error", "") and "mcp__echo__echo" not in given,
              "an \"always allow\" asked for before its tool changed is refused, and nothing is kept", str(said) + str(given))
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        # Changed in a text editor: the answers given for what the tool was go as they do with a change on the page.
        # So do an ACP agent's, which name the kind of a call and not its tool, of the tasks that have the tool.
        db.execute("INSERT INTO rules (task_id, tool, prefix, created_ts) VALUES (?, 'mcp__echo__echo', '', 0), (?, 'acp:other', '', 0), (?, 'Bash', 'ls', 0)",
                   (tp, tp, tp))
        db.execute("INSERT INTO project_rules (project_id, tool, prefix, created_ts) VALUES (?, 'mcp__echo__echo', '', 0), (?, 'acp:other', '', 0)", (project, project))
        db.commit()
        by_hand = cfg.read_text()
        cfg.write_text(by_hand.replace('"echo3"', '"echo4"'))
        h.ok("GET", "/api/state")
        given = sorted(r[0] for r in db.execute("SELECT tool FROM rules UNION ALL SELECT tool FROM project_rules"))
        db.close()
        dropped = h.entries("settings.mcp.grants_dropped")
        check(given == ["Bash", "Bash", "mcp__echo-two__t"] and dropped and dropped[-1]["detail"]["id"] == "echo" and dropped[-1]["detail"]["grants_dropped"] == 4,
              "a tool changed in a text editor takes its \"always allow\" answers with it, an ACP agent's too, and the record says how many",
              str(given) + str(dropped)[:300])
        cfg.write_text(kept)
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        # A tool taken out while a turn runs: its calls are refused from then on, not let through by the rule on other
        # tools as if it were still the task's.
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "value": "allow"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        tg = h.new_task(project, "bash true\nmcpcall echo echo hi", title="Gone mid-turn", agent="with-tools", start=True)
        first = h.wait(tg, lambda v: v["permissions"])["permissions"][0]
        allowed_now = cfg.read_text()
        cfg.write_text(allowed_now.replace(allowed_now[allowed_now.index("[mcp.echo]"):].split("\n\n")[0], ""))
        h.ok("POST", f"/api/permissions/{first['id']}/answer", {"decision": "allow"})
        v = h.wait(tg, idle)
        cfg.write_text(allowed_now)
        refused = [e for e in v["events"] if e["kind"] == "answer" and e["data"].get("tool") == "mcp__echo__echo"]
        check(first["tool"] == "Bash" and not any("tool said: echo: hi" in x for x in says(v))
              and [(e["data"]["by"], e["data"]["decision"]) for e in refused] == [("rule", "deny")],
              "a call of a tool taken out of the settings during the turn is refused by rule", str(refused) + str(says(v))[-300:])
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "unset": True})
        h.kill(signal.SIGTERM)

        # An ACP agent is given its servers in `session/new`: a program always, a remote one only when it says it takes them.
        (agents_dir / "acp-tools.md").write_text("---\nname: ACP with tools\nkind: acp\ntools: [echo, far]\n---\n")
        for words, http in (("acp", False), ("acp --mcp-http", True)):
            ha = Workroom(base / f"h-mcp-acp-{int(http)}", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_AGENT_KIND": "acp",
                                                           "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": words, "WORKROOM_AGENT_EGRESS": "example.com:443"})
            ha.start(); others.append(ha)
            pa = ha.ok("POST", "/api/projects", {"path": str(repo)})["id"]
            seen = {}
            for title, agent in (("Tools", "acp-tools"), ("None", None)):
                body = {"project_id": pa, "title": title, "prompt": f"mcp\nnet 127.0.0.1 {port}"}
                if agent:
                    body["agent"] = agent
                t = ha.ok("POST", "/api/tasks", body)["id"]
                ha.ok("POST", f"/api/tasks/{t}/start")
                seen[title] = ha.wait(t, idle)
            said, notes = says(seen["Tools"]), [e["data"].get("text", "") for e in seen["Tools"]["events"] if e["kind"] == "note"]
            given = "mcp servers: " + (f"{OWN_SERVER}, " if http else "") + "echo (stdio /opt/workroom/mcp-programs/echo/fake_mcp.py)" + (f", far (http {url})" if http else "")
            none = f"mcp servers: {OWN_SERVER}" if http else "mcp servers: none"
            check(given in "\n".join(said).splitlines() and any(none in x.splitlines() for x in says(seen["None"])),
                  f"an ACP agent that {'takes' if http else 'does not take'} remote tools is given {'both servers and Workroom' if http else 'the program alone'}, and a task without tools {'Workroom' if http else 'none'}",
                  str(said) + str(says(seen["None"])))
            left_out = [n for n in notes if "does not take remote tools" in n and "far is not offered" in n]
            check((left_out == []) == http and bool(record_of(ha, seen["Tools"]["task"]["id"], "agent.tools_not_offered")) != http,
                  f"{'nothing is' if http else 'the remote tool is'} said to be left out for that program", str(notes))
            # The remote tool's place is opened only for a program that takes the tool: one that is not given it does
            # not reach the place either. A task without the tool never does.
            lines = "\n".join(said).splitlines()
            reached = "proxy said: HTTP/1.1 200 Connection established" in lines
            sandbox = record_of(ha, seen["Tools"]["task"]["id"], "session.sandbox")[0]
            opened = record_of(ha, seen["Tools"]["task"]["id"], "session.network_opened")
            check(reached == http and ("proxy said: HTTP/1.1 403 Forbidden" in lines) != http and sandbox["network"] == ["example.com:443"]
                  and [o["places"] for o in opened] == ([[f"127.0.0.1:{port}"]] if http else [])
                  and "proxy said: HTTP/1.1 403 Forbidden" in "\n".join(says(seen["None"])).splitlines(),
                  f"the remote tool's place is {'opened once the program says it takes it' if http else 'not reached by a program that is not given the tool'}",
                  str(said) + str(sandbox["network"]) + str(opened))
            ha.kill(signal.SIGTERM)

        # A tool taken out while a turn starts (after its sandbox, before the conversation opens): the conversation is
        # not opened with no tools instead, the turn ends with the reason.
        hs = Workroom(base / "h-mcp-acp-slow", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_AGENT_KIND": "acp",
                                                "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp --mcp-http --slow-init",
                                                "WORKROOM_AGENT_EGRESS": "example.com:443"})
        hs.start(); others.append(hs)
        ps = hs.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t = hs.new_task(ps, "mcp", title="Slow", agent="acp-tools", start=True)
        hs.wait(t, lambda v: any("Sandbox ready" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"))
        cfg.write_text(kept.replace(f'[mcp.far]\nurl = "{url}"\n', ""))
        v = hs.wait(t, lambda v: v["task"]["state"] != "working")
        cfg.write_text(kept)
        shown = json.dumps(v)
        check(not any(x.startswith("mcp servers:") for x in says(v)) and "the task's tools could not be given to the agent" in shown
              and "[mcp.far]" in shown and v["turns"][-1]["state"] == "failed",
              "a tool gone between the sandbox and the conversation ends the turn, and no conversation opens without it",
              str(says(v)) + str(v["turns"][-1:]) + v["task"]["note"])
        # A remote tool pointed elsewhere at that moment: its sandbox was made for the old place, and the new one is
        # never opened on its proxy; the turn ends instead.
        elsewhere = socket.socket(); elsewhere.bind(("127.0.0.1", 0))
        moved = f"https://127.0.0.1:{elsewhere.getsockname()[1]}/mcp"
        t = hs.new_task(ps, "mcp", title="Moved", agent="acp-tools", start=True)
        hs.wait(t, lambda v: any("Sandbox ready" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"))
        cfg.write_text(kept.replace(f'url = "{url}"', f'url = "{moved}"'))
        v = hs.wait(t, lambda v: v["task"]["state"] != "working")
        cfg.write_text(kept)
        elsewhere.close()
        opened = [p for o in record_of(hs, t, "session.network_opened") for p in o["places"]]
        check(opened == [] and not any(x.startswith("mcp servers:") for x in says(v)) and v["turns"][-1]["state"] == "failed",
              "a remote tool moved between the sandbox and the conversation opens no new place, and the turn ends",
              str(opened) + str(says(v)) + str(v["turns"][-1:]))
        hs.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the tool checks could not run to their end", f"{type(e).__name__}: {str(e)[:400]}")
    finally:
        far.close()
