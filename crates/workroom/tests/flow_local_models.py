"""The flow check's `local_models` part, in a Workroom of its own: `flow.py WORKROOM --only local_models` runs it alone.
What the parts share is in flowlib.py."""
import json, signal
from flowlib import check, idle, ModelServer, new_repo, record_of, rested, says, step_yaml, workflow_yaml, Workroom


def local_models(base, others):
    """A local-model account: Claude Code pointed at a model server of the person's own. Its task reaches that server
    and no other place, is shown no sign-in, and is given a placeholder for a token and no key; an account with a
    sign-in is given none of that. And what each account says of its own use, in the list of accounts."""
    server, other, blind = ModelServer(), ModelServer(), ModelServer()
    try:
        me = base / "local-home"
        default = me / ".claude" / ".credentials.json"
        default.parent.mkdir(parents=True); default.write_text("default sign-in\n")
        # A stand-in for Antigravity CLI that says its usage, with an account a reader must drop.
        bin_dir = base / "local-bin"; bin_dir.mkdir()
        agy_said = {"account": {"email": "someone@example.com"}, "plan": {"name": "Pro"},
                    "quotas": [{"model": "gemini-3-pro", "used": 120, "limit": 500, "resetTime": "2031-01-01T00:00:00Z"}]}
        (bin_dir / "agy").write_text("#!/bin/sh\ncase \"$*\" in\n  --version) echo 'agy 1.5.22 (stand-in)';;\n  'login --status') exit 0;;\n"
                                     "  'usage --json') cat <<'END'\n" + json.dumps(agy_said) + "\nEND\n  ;;\n  *) exit 2;;\nesac\n")
        (bin_dir / "agy").chmod(0o755)
        home, repo, cfg = base / "h-local", new_repo(base / "repo-local"), base / "local-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
        h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        h.env["PATH"] = f"{bin_dir}:{h.env['PATH']}"
        h.start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        url = f"http://127.0.0.1:{server.port}"

        # Adding: an address that is more than a host and a port, a sign-in beside it, or another program is refused.
        refused = []
        for body, why in (({"base_url": url, "model": "m", "login_dir": "~/logins/x"}, "not both"),
                          ({"base_url": f"http://someone:word@127.0.0.1:{server.port}", "model": "m"}, "name or password"),
                          ({"base_url": url + "/v1", "model": "m"}, "no path"),
                          ({"base_url": f"127.0.0.1:{server.port}", "model": "m"}, "http://HOST:PORT"),
                          ({"base_url": url}, "needs model"),
                          ({"model": "m"}, "needs base_url"),
                          ({"base_url": url, "model": "m", "context_tokens": 12}, "a whole number from 1024 to 10000000"),
                          ({"base_url": url, "model": "m", "context_tokens": "many"}, "a whole number from 1024 to 10000000"),
                          ({"context_tokens": 131072}, "also needs base_url"),
                          ({"login_dir": "~/logins/x", "context_tokens": 131072}, "also needs base_url"),
                          ({"base_url": url, "model": "m", "kind": "copilot"}, "account of Claude Code")):
            status, said = h.call("POST", "/api/accounts", {"id": "local", "kind": "claude", **body})
            refused.append(status == 400 and why in said.get("error", "") or (body, said))
        check(all(r is True for r in refused) and not cfg.exists(), "a local-model account that may not be had is refused, and nothing is written",
              str([r for r in refused if r is not True])[:600])
        added = h.ok("POST", "/api/accounts", {"id": "local", "kind": "claude", "label": "Local Qwen", "base_url": url, "model": "stand-in-qwen"})
        check(f'[accounts.local]\nkind = "claude"\nlabel = "Local Qwen"\nbase_url = "{url}"\nmodel = "stand-in-qwen"\n' in cfg.read_text()
              and added["account"]["sign_in_command"] is None and "no sign-in" in added["said"],
              "a local-model account is a table of the settings file with its server and model, and has no sign-in command", str(added)[:400])
        h.ok("POST", "/api/accounts", {"id": "down", "kind": "claude", "base_url": "http://127.0.0.1:9", "model": "m"})
        page_port = int(h.url.rsplit(":", 1)[1])
        h.ok("POST", "/api/accounts", {"id": "page", "kind": "claude", "base_url": f"http://localhost:{page_port}", "model": "m"})

        # The list: what each account says of its own use, asked of the program or the server, and nothing more.
        listed = h.ok("GET", "/api/accounts")
        rows = {a["id"]: a for a in listed["accounts"]}
        local, down = rows["local"], rows["down"]
        check(local["signed_in"] == "none" and local["sign_in_file"] is None and local["login_dir"] is None and local["sign_in_command"] is None
              and local["base_url"] == url and local["model"] == "stand-in-qwen" and local["found"] is True
              and local["can_sign_in"] is False and local["can_update"] is False and local["install_line"] is None and local["install_docs"] is None,
              "a local-model account is listed with its server and model, and with no sign-in, update or install page", json.dumps(local)[:600])
        check(local["usage"] == {"known": True, "source": f"GET {url}/v1/models", "server_answers": True, "status": 200, "ok": True,
                                 "models": ["stand-in-qwen"], "model_listed": True}
              and added["model_check"] is None and [(a["method"], a["path"]) for a in server.asked] == [("GET", "/v1/models")] * 2,
              "its usage says that its server answers and lists its model, from one request for the list of models when it is added and one when it is listed",
              json.dumps(local["usage"]) + str(server.asked)[:300])
        # A model the server does not list is said when the account is added, with the models it does list, and on
        # its row; the account is kept as typed, since a server may serve one model whatever name is asked.
        typo = h.ok("POST", "/api/accounts", {"id": "typo", "kind": "claude", "base_url": url, "model": "qwen-4"})
        typo_row = next(a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == "typo")
        check(typo["model_check"] == {"model": "qwen-4", "listed": False, "offers": ["stand-in-qwen"]}
              and f'{url} does not list the model "qwen-4"; it offers: stand-in-qwen.' in typo["said"] and "[accounts.typo]" in cfg.read_text()
              and typo_row["usage"]["model_listed"] is False and typo_row["usage"]["models"] == ["stand-in-qwen"],
              "an account whose model the server does not list is saved with a warning that names the models the server offers",
              json.dumps([typo, typo_row["usage"]])[:700])
        changed = h.ok("POST", "/api/accounts/typo", {"model": "qwen-5"})
        labelled = h.ok("POST", "/api/accounts/typo", {"label": "Typo"})
        check(changed["model_check"] == {"model": "qwen-5", "listed": False, "offers": ["stand-in-qwen"]} and labelled["model_check"] is None,
              "a change of its model is checked the same way, and a change of anything else asks the server nothing", str([changed, labelled])[:500])
        h.ok("POST", "/api/accounts/typo/remove")
        check(down["usage"]["known"] is True and down["usage"]["server_answers"] is False and "status" not in down["usage"],
              "a server that does not answer is said so", json.dumps(down["usage"]))
        check(rows["claude"]["usage"] == {"known": True, "source": "claude auth status", "signed_in": True, "method": "claude.ai", "expires": "2031-01-01T00:00:00Z"},
              "Claude Code's usage is what it says of its sign-in: signed in, how and until when", json.dumps(rows["claude"]["usage"]))
        check(rows["antigravity"]["usage"] == {"known": True, "source": "agy usage --json", "quotas": [
                  {"name": "gemini-3-pro", "used": 120.0, "limit": 500.0, "resets": "2031-01-01T00:00:00Z"}]},
              "Antigravity CLI's usage is its plan's quota numbers and reset time", json.dumps(rows["antigravity"]["usage"]))
        check(rows["copilot"]["usage"]["known"] is False and rows["copilot"]["usage"].get("why"),
              "a program that cannot say its usage is shown as unknown, with why", json.dumps(rows["copilot"]["usage"]))
        check("someone" not in json.dumps(listed) and '"Pro"' not in json.dumps(listed), "whose account it is, and the rest of what a program says, is not kept")

        # Offered for a task: "Before you start" asks again and names the server.
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "local,page"})
        c = h.ok("GET", "/api/consent")
        text = json.dumps(c)
        check(c["accepted"] is False and "account local" in text and f"your own model server {url}" in text and "no sign-in file" in text,
              "offering the account asks \"Before you start\" again, which names its server and that it has no sign-in", text[:700])
        can = " | ".join(c["text"]["can"])
        check("Run Local Qwen (Claude Code) or Claude Code, account page instead, in a task you choose it for, on a model server of your own: with no sign-in and no key" in can
              and "instead, in a task you choose it for: with your sign-in" not in can,
              "\"Before you start\" says of a local-model account that it runs on your own server with no sign-in, not \"with your sign-in\", and names an account by its label", can[:900])
        h.ok("POST", "/api/consent", {"hash": c["hash"]})

        # An account whose server is this page: the page answers an agent's requests, so its task does not start.
        tp = h.new_task(project, "model hello", title="On the page", kind="page")
        status, said = h.call("POST", f"/api/tasks/{tp}/start")
        check(status == 409 and "Workroom's own page" in said.get("error", "") and not h.ok("GET", f"/api/tasks/{tp}")["turns"],
              "a task whose account's base_url is this page's own port does not start", f"{status} {said}"[:400])

        # A network list that names this page: the same, for the list the person wrote.
        h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.egress", "value": f"localhost:{page_port}"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        tq = h.new_task(project, "hello", title="Out to the page")
        status, said = h.call("POST", f"/api/tasks/{tq}/start")
        check(status == 409 and "Workroom's own page" in said.get("error", "") and not h.ok("GET", f"/api/tasks/{tq}")["turns"],
              "a task whose network list names this page's own port does not start", f"{status} {said}"[:400])
        h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.egress", "unset": True})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        # A task on it: the stand-in sends a message as the real program does, and tries other ways out.
        envs = ["ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_MODEL", "ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS", "ENABLE_TOOL_SEARCH"]
        ways = [f"net 127.0.0.1 {other.port}", f"net 127.0.0.1 {server.port}", "net api.anthropic.com 443",
                f"plain http://127.0.0.1:{other.port}/v1/models", f"plain http://127.0.0.1:{server.port}/v1/models"]
        prompt = "\n".join(["model hello"] + [f"env {n}" for n in envs] + ["signinwait 1 sign-in"] + ways)
        del server.asked[:]
        # A model of the task's own (a menu's, or a named agent's) is not sent over the server's one model.
        tl = h.ok("POST", "/api/tasks", {"project_id": project, "title": "On the local model", "prompt": prompt + "\nargv", "kind": "local",
                                         "model": "claude-sonnet-4-5"})["id"]
        td = h.new_task(project, prompt, title="On the default")
        for t in (tl, td):
            h.ok("POST", f"/api/tasks/{t}/start")
        vl, vd = h.wait(tl, idle), h.wait(td, idle)
        said = says(vl)
        # Its turn speaks as the account the person named, not as "Claude" or the account's id, and while the program
        # has started and its model has not answered, it is said to wait for that server.
        prompts = [e["data"] for e in vl["events"] if e["kind"] == "prompt"]
        started = [e["data"] for e in vl["events"] if e["kind"] == "note" and e["data"].get("text", "").startswith("Agent started")]
        check(vl["task"]["speaker"] == "Local Qwen" and vl["task"]["runs_as_name"] == "Local Qwen" and prompts and prompts[0].get("agent") == "Local Qwen"
              and started and started[0]["text"].startswith("Agent started: Local Qwen (Claude Code") and started[0].get("waiting") == "server"
              and vd["task"]["speaker"] == "Claude Code" and [e["data"].get("waiting") for e in vd["events"] if e["kind"] == "note" and e["data"].get("waiting")] == ["model"],
              "a turn on a named account speaks as its label, and its start says it waits for that account's server",
              json.dumps([vl["task"].get("speaker"), prompts[:1], started[:1], vd["task"].get("speaker")])[:700])
        check("model said: pong from stand-in-qwen" in said, "a task on the local-model account reaches its server and gets its answer", str(said)[:500])
        posts = [a for a in server.asked if a["method"] == "POST"]
        check(len(posts) == 1 and posts[0]["path"] == "/v1/messages?beta=true" and posts[0]["model"] == "stand-in-qwen"
              and posts[0]["headers"].get("authorization") == "Bearer workroom-local-model-no-key" and "x-api-key" not in posts[0]["headers"],
              "the server is asked for the account's model, with a placeholder for a token and no key", str(server.asked)[:600])
        args = [x for x in said if x.startswith("args: ")]
        check(len(args) == 1 and "--model" not in args[0] and "claude-sonnet-4-5" not in args[0],
              "the program is not told the task's model, which would be sent over the server's one model", str(args)[:600])
        check("ANTHROPIC_BASE_URL=http://127.0.0.1:8080" in said and "ANTHROPIC_MODEL=stand-in-qwen" in said and "ANTHROPIC_DEFAULT_HAIKU_MODEL=stand-in-qwen" in said
              and "ANTHROPIC_API_KEY is not set" in said and "CLAUDE_CODE_OAUTH_TOKEN is not set" in said and not any(str(server.port) in x for x in said if x.startswith("ANTHROPIC")),
              "the program is told the sandbox's own address for the server, the model, and no key", str(said)[:600])
        check("ENABLE_TOOL_SEARCH=false" in said and "ENABLE_TOOL_SEARCH is not set" in says(vd),
              "a local model is sent every MCP tool whole (no tool search), and the default login keeps the program's choice",
              str([x for x in said + says(vd) if "TOOL_SEARCH" in x]))
        check(any(x.startswith("sign-in read: unreadable") for x in said) and not any("default sign-in" in x for x in said)
              and not any(p.is_file() for p in (home / "sign-in" / f"s{vl['sessions'][0]['id']}").rglob("*")),
              "no sign-in is shown to it, the default login's neither", str(said)[:600])
        check(said.count("proxy said: HTTP/1.1 403 Forbidden") == 5 and other.asked == [] and len(server.asked) == 1,
              "it reaches no other place, by a tunnel or by a request that names one, and its own server only as the proxy joins it",
              str(said)[-500:] + str(other.asked)[:200])
        net = record_of(h, tl, "turn.end")[-1]["network"]
        check(net.get(f"127.0.0.1:{server.port}") == {"passed": 1, "refused_or_failed": 1} and net.get(f"127.0.0.1:{other.port}") == {"passed": 0, "refused_or_failed": 1}
              and net.get("api.anthropic.com:443") == {"passed": 0, "refused_or_failed": 1} and net.get("(not a tunnel request)") == {"passed": 0, "refused_or_failed": 2},
              "what reached the server and what was refused is counted, as tunnels are", str(net))
        box = record_of(h, tl, "session.sandbox")[-1]
        check(box["network"] == [f"127.0.0.1:{server.port}"] and box["sign_in"] == "none" and box["model_server"] == {"address": url, "model": "stand-in-qwen"},
              "the record says which server the sandbox reaches, and that it has no sign-in", str({k: box[k] for k in ("network", "sign_in", "model_server")}))
        # The page is told the same place: the task's view, and the account in the project's list, not the program's
        # own network list.
        st = h.ok("GET", "/api/state")
        local_kind = next(k for k in next(p for p in st["projects"] if p["id"] == project)["kinds"] if k["word"] == "local")
        check(vl["network"] == [f"127.0.0.1:{server.port}"] and vd["network"] == st["agent"]["network"]
              and local_kind["network"] == [f"127.0.0.1:{server.port}"] and local_kind["model"] == "stand-in-qwen",
              "a task's view and the account's entry say the one place a local-model account reaches, and its one model",
              str((vl["network"], vd["network"], local_kind)))
        # Its models are its one model, as the program is given it under every name: not the program's own list with
        # prices, which a choice from would change nothing. The default login keeps the program's list.
        pinned = json.loads(h.ok("GET", f"/api/tasks/{tl}")["task"]["agent_report"])["models"]
        offered = st["agent_reports"]["local"]["models"]
        own = json.loads(h.ok("GET", f"/api/tasks/{td}")["task"]["agent_report"])["models"]
        check(len(pinned) == 1 and pinned[0]["value"] == "default" and pinned[0]["name"] == "stand-in-qwen"
              and f"your own server at {url}: free" in pinned[0]["description"] and offered == pinned and len(own) > 1,
              "a local-model account offers its one model, free, in the task's report and for new tasks; the default login its program's list",
              json.dumps((pinned, offered, own))[:800])

        # No cost anywhere: the program's own estimate is from Anthropic's price list, which says nothing of this server.
        end = record_of(h, tl, "turn.end")[-1]
        result = [e["data"] for e in vl["events"] if e["kind"] == "result"][-1]
        listed_task = next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == tl)
        why = "model server of your own"
        check(vl["turns"][-1]["cost_usd"] is None and why in vl["turns"][-1]["no_cost"] and vl["sessions"][0]["cost_usd"] is None and why in vl["sessions"][0]["no_cost"]
              and end["cost_usd"] is None and why in end["no_cost"] and result["cost_usd"] is None and why in result["no_cost"]
              and listed_task["cost_usd"] is None and why in listed_task["no_cost"],
              "a turn on a local-model account has no cost in its row, its session, the record, the conversation or the task's total, each with the reason",
              str((vl["turns"][-1], vl["sessions"][0], {k: end.get(k) for k in ("cost_usd", "no_cost")}, result, listed_task.get("cost_usd"))))
        check(end["usage"]["input_tokens"] == 12 and end["usage"]["output_tokens"] == 300 and end["usage"]["cost_usd"] is None,
              "its tokens are kept as the program reported them", str(end["usage"]))
        dv = h.ok("GET", f"/api/tasks/{td}")
        dend = record_of(h, td, "turn.end")[-1]
        check(abs(dv["turns"][-1]["cost_usd"] - 0.001) < 1e-9 and dv["turns"][-1]["no_cost"] == "" and abs(dend["cost_usd"] - 0.001) < 1e-9 and dend["no_cost"] == "",
              "a turn on a signed-in account keeps the cost its program reported", str((dv["turns"][-1], dend.get("cost_usd"))))

        # A model server's error comes last in what the program says, after a long start: the item's note keeps
        # both ends, and the address the program names is said to be the sandbox's bridge, with the real server.
        te = h.new_task(project, "apierror Jinja Exception: unknown part tool_reference", title="Server error", kind="local", start=True)
        ve = h.wait(te, lambda v: idle(v) and v["turns"] and v["turns"][-1]["state"] == "failed")
        note, failed = ve["task"]["note"], [e["data"]["text"] for e in ve["events"] if e["kind"] == "note" and e["data"].get("error")]
        check("API Error: 500" in note and "bytes not shown" in note and note.endswith(f"the server is {url}, and its log says more")
              and any("unknown part tool_reference" in x and f"the server is {url}" in x for x in failed),
              "a failed turn's note keeps the start and the end of a long server error, and names the real server where the program named the bridge",
              json.dumps({"note": note, "failed": [x[-300:] for x in failed]})[:900])

        # As in a real run: an item made with no agent of its own, on a workflow whose step names an agent that runs
        # on the local model. The record says at its making which account each step's agent runs as.
        root = cfg.parent
        (root / "agents").mkdir(exist_ok=True)
        (root / "agents" / "onlocal.md").write_text("---\nname: On local\nkind: claude\naccount: local\n---\nlocal-rule\n")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("local-flow", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", agent="onlocal", on={"enter": ["start_agent"]}),
            step_yaml("finished", "Finished", "done"))})
        tw = h.new_task(project, "say built here", title="Steps on the local model", workflow="local-flow")
        made = record_of(h, tw, "task.create")[-1]
        h.ok("POST", f"/api/tasks/{tw}/move", {"step": "build"})
        vw = h.wait(tw, lambda v: rested(v) and len(v["turns"]) == 1 and v["turns"][0]["state"] == "done", secs=60)
        endw = record_of(h, tw, "turn.end")[-1]
        check(made["account"] == "claude" and made["step_agents"] == [{"step": "build", "agent": "onlocal", "account": "local"}]
              and endw["account"] == "local" and endw["cost_usd"] is None and vw["workflow"]["reply_to"]["account"] == "local",
              "an item whose step's agent runs on the local model says so in the record of its making, beside its own agent's account",
              str(({k: made.get(k) for k in ("account", "step_agents")}, endw.get("account"), vw["workflow"]["reply_to"])))
        td_made = record_of(h, td, "task.create")[-1]
        check("step_agents" not in td_made and td_made["account"] == "claude", "an item on the built-in workflow names its one account, as before", str(td_made)[:300])

        # An account with a sign-in is given no base address, token or key: the program would prefer them to its sign-in.
        said = says(vd)
        check(all(f"{n} is not set" in said for n in envs) and "no model server: ANTHROPIC_BASE_URL is not set" in said
              and "sign-in read: default sign-in" in said and len(server.asked) == 1 and other.asked == [],
              "a task on the default login is given its sign-in and none of the local model's variables, and reaches no model server", str(said)[:700])

        # How many tokens the model takes: the program is told only once the account says so, and then that number.
        # It does not ask the server, and assumes a size of its own for a model it does not know.
        first = says(vl)
        sized = h.ok("POST", "/api/accounts/local", {"context_tokens": 131072})
        row = next(a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == "local")
        check(f'base_url = "{url}"\nmodel = "stand-in-qwen"\ncontext_tokens = 131072\n' in cfg.read_text() and sized["account"]["context_tokens"] == 131072
              and row["context_tokens"] == 131072 and rows["local"]["context_tokens"] is None and rows["claude"]["context_tokens"] is None
              and h.ok("GET", "/api/consent")["accepted"] is True,
              "a local-model account's context size is a number in its table and in the list of accounts, and does not ask \"Before you start\" again",
              str(sized)[:300] + cfg.read_text()[:400])
        tc = h.new_task(project, "env CLAUDE_CODE_MAX_CONTEXT_TOKENS", title="With a context size", kind="local", start=True)
        vc = h.wait(tc, idle)
        boxc = record_of(h, tc, "session.sandbox")[-1]
        check("CLAUDE_CODE_MAX_CONTEXT_TOKENS is not set" in first and "CLAUDE_CODE_MAX_CONTEXT_TOKENS=131072" in says(vc)
              and boxc["model_server"] == {"address": url, "model": "stand-in-qwen", "context_tokens": 131072},
              "the program is told how many tokens the model takes once the account says so, and not before; the record has the number",
              str(first)[:300] + str(says(vc))[:300] + str(boxc["model_server"]))
        status, said = h.call("POST", "/api/accounts/local", {"context_tokens": "12"})
        cleared = h.ok("POST", "/api/accounts/local", {"context_tokens": ""})
        check(status == 400 and "a whole number from 1024 to 10000000" in said.get("error", "") and cleared["account"]["context_tokens"] is None
              and "context_tokens" not in cfg.read_text(),
              "a context size out of its bounds is refused and the file left as it was, and an empty one takes it out", f"{status} {said}"[:300] + str(cleared)[:300])

        # What new work runs as when nobody chooses (agent.default): the person's own model server, not the sign-in nobody
        # picked. A word that is not offered is refused; the form lists the default first; a task, a quick chat and a
        # chat carried into a task that name no agent run as it; it cannot be taken away while it is the default.
        status, said = h.call("POST", "/api/settings", {"key": "agent.default", "value": "down"})
        check(status == 400 and "agent.default" in said.get("error", "") and "agent.default" not in cfg.read_text(),
              "a default that tasks are not offered is refused, and nothing is written", f"{status} {said}"[:300])
        h.ok("POST", "/api/settings", {"key": "agent.default", "value": "local"})
        st = h.ok("GET", "/api/state")
        kinds = next(p for p in st["projects"] if p["id"] == project)["kinds"]
        rows = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        check(kinds[0]["word"] == "local" and kinds[0]["default"] is True and kinds[0]["server"] is True and kinds[0]["own"] is False
              and [k["word"] for k in kinds if k["own"]] == ["claude"] and st["chat_kinds"][0]["word"] == "local"
              and rows["local"]["new_work_default"] is True and rows["claude"]["new_work_default"] is False
              and h.ok("GET", "/api/consent")["accepted"] is True,
              "the default is listed first for a task and a quick chat, the Accounts list says which it is, and it asks nothing again",
              json.dumps(kinds)[:500] + json.dumps(st["chat_kinds"])[:300])
        tn = h.ok("POST", "/api/tasks", {"project_id": project, "title": "No agent chosen", "prompt": "say on the default"})
        tchosen = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Claude chosen", "prompt": "say x", "kind": "claude"})
        chat = h.ok("POST", "/api/chats", {"prompt": "say chat on the default"})
        vchat = h.wait(chat["id"], idle)
        carried = h.ok("GET", f"/api/tasks/{chat['id']}/carry")
        check(tn["kind"] == "local" and record_of(h, tn["id"], "task.create")[-1]["account"] == "local" and tchosen["kind"] == ""
              and vchat["task"]["kind"] == "local" and record_of(h, chat["id"], "turn.end")[-1]["account"] == "local" and carried["kind"] == "local",
              "a task and a quick chat that name no agent run as the default; one that names the program's login keeps it; a carried chat says what it ran as",
              str((tn["kind"], tchosen["kind"], vchat["task"]["kind"], carried.get("kind"))))
        s_off, said_off = h.call("POST", "/api/accounts/local/offer", {"offer": False})
        s_rm, said_rm = h.call("POST", "/api/accounts/local/remove")
        check(s_off == 409 and s_rm == 409 and "agent.default" in said_off.get("error", "") and "agent.default" in said_rm.get("error", "")
              and "[accounts.local]" in cfg.read_text(),
              "the default cannot be taken out of the offer or removed: the work would quietly run as another", f"{said_off} {said_rm}"[:400])
        h.ok("POST", "/api/settings", {"key": "agent.default", "unset": True})
        back = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Default unset", "prompt": "say x"})
        check(back["kind"] == "" and "agent.default" not in cfg.read_text(), "with the default unset, a task runs what its project runs again", str(back["kind"]))
        # Added with "Use it for new work": the same write offers it and makes it the default.
        made = h.ok("POST", "/api/accounts", {"id": "second", "kind": "claude", "base_url": url, "model": "m2", "offer": True, "default": True})
        check(made["default"] is True and 'default = "second"' in cfg.read_text() and "New work runs as it" in made["said"],
              "an account added for new work is offered and made the default in one write", str(made)[:300])
        h.ok("POST", "/api/settings", {"key": "agent.default", "unset": True})
        # "Before you start" asks again (a new account is offered): a move into a step that starts its agent is refused
        # before the item moves, in the words that open the dialog, and the state says it waits to be read.
        tm = h.new_task(project, "say x", title="Moved before reading", workflow="local-flow")
        s_mv, said_mv = h.call("POST", f"/api/tasks/{tm}/move", {"step": "build"})
        vm = h.ok("GET", f"/api/tasks/{tm}")
        check(s_mv == 409 and "Before you start" in said_mv.get("error", "") and vm["task"]["step"] == "todo" and h.ok("GET", "/api/state")["consent_needed"] is True,
              "while Before you start waits, a move into a step that starts its agent is refused and the item stays", f"{s_mv} {said_mv} {vm['task'].get('step')}")
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        check(h.ok("GET", "/api/state")["consent_needed"] is False, "once read, the state says nothing waits")

        # A budget in dollars for an account on a model server of one's own could never count a turn: refused, and the
        # form is told so for each account before it asks. One in turns is taken.
        s_usd, usd = h.call("POST", "/api/budgets", {"id": "local-usd", "scope": "account:local", "measure": "usd", "limit": "5", "period": "month"})
        took = h.ok("POST", "/api/budgets", {"id": "local-turns", "scope": "account:local", "measure": "turns", "limit": "50", "period": "day"})
        s_chg, chg = h.call("POST", "/api/budgets/local-turns", {"measure": "usd"})
        cannot = h.ok("GET", "/api/budgets")["cannot"]
        check(s_usd == 400 and "could never count a turn" in usd.get("error", "") and "Local Qwen" in usd["error"] and "turns" in usd["error"]
              and took["ok"] and s_chg == 400 and "could never count" in chg.get("error", "") and "local-usd" not in cfg.read_text()
              and cannot["local"]["usd_refused"] is True and "model server of your own" in cannot["local"]["usd"] and cannot["local"]["tokens"] is None,
              "a dollar budget for a model-server account is refused, made or changed, with the measure that counts; the budgets view says so for each account",
              f"{s_usd} {usd} {s_chg} {chg} {json.dumps(cannot)[:300]}")
        h.ok("POST", "/api/budgets/local-turns/remove", {})

        # A server whose model reads no pictures (llama.cpp's, when the model was loaded without its vision part, answers
        # a message with a picture with an error, and the turn fails): the picture goes as a file in the work copy, and
        # the agent is told where; the task's report says it takes none, so the page says so too.
        blind.vision = False
        h.ok("POST", "/api/accounts", {"id": "blind", "kind": "claude", "label": "Blind Qwen", "base_url": f"http://127.0.0.1:{blind.port}",
                                        "model": "stand-in-qwen", "offer": True})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
        tb = h.new_task(project, "blocks\nattached", title="A picture for a blind model", kind="blind", start=True,
                        attachments=[{"name": "screen.png", "type": "image/png", "data": png}])
        vb = h.wait(tb, idle)
        line = ([x for x in says(vb) if x.startswith("text parts")] or [""])[-1]
        got = ([x for x in says(vb) if x.startswith("attached:")] or [""])[-1]
        notes = [e["data"]["text"] for e in vb["events"] if e["kind"] == "note" and "cannot be given pictures" in e["data"].get("text", "")]
        report = json.loads(vb["task"]["agent_report"])
        check("images: none" in line and "screen.png at .workroom/attachments/screen.png: 70 bytes" in got and notes and "screen.png" in notes[-1]
              and report.get("images") is False and "/props?model=stand-in-qwen" in blind.props_asked,
              "a picture for a model its server says reads none goes as a file in the work copy, which the agent is told of, and the task says it takes none",
              json.dumps([line, got, notes, report.get("images"), blind.props_asked])[:600])

        # A server that is gone: the turn says so, and the request is counted as one that did not pass.
        server.close()
        h.ok("POST", f"/api/tasks/{tl}/prompt", {"text": "model again"})
        vl = h.wait(tl, lambda v: idle(v) and len(v["turns"]) == 2)
        net = record_of(h, tl, "turn.end")[-1]["network"]
        check(any(x.startswith("model server not reached") for x in says(vl)) and net.get(f"127.0.0.1:{server.port}", {}).get("refused_or_failed", 0) >= 1,
              "when the server is gone the program is told, and it is counted", str(says(vl))[-300:] + str(net))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the local-model checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    finally:
        for one in (server, other, blind):
            try: one.close()
            except Exception: pass
