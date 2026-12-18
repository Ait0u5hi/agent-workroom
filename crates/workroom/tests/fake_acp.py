#!/usr/bin/python3
"""A stand-in for an agent program that speaks the Agent Client Protocol (version 1) itself, as `agy acp` and
`copilot --acp --stdio` do, for the tests of this program. JSON-RPC 2.0, one message per line on standard input and
output. It calls no model and needs no network; it needs a sign-in only when told to.

What it does is written in the prompt, one command a line; other lines are ignored:
  say TEXT                 an answer in words, sent in two parts
  pid                      say a name made for this run and how many prompts it has answered (more than one when
                           Workroom keeps it ready between turns, `agent.warm_minutes`)
  think TEXT               a thought
  write PATH TEXT          ask to edit, and write the file if allowed
  writenow PATH TEXT       write the file without asking (as an agent in an "accept edits" mode would)
  bash COMMAND             ask to execute, and run it if allowed
  read PATH                ask to read, and say the first line if allowed
  plan A|B                 send a plan with two entries
  argv                     say the arguments it was started with and what Workroom offered at `initialize`
  preamble                 say, on one line, what the prompt's text holds ahead of the person's request (Workroom's
                           note and the project's instructions, on the first prompt of a conversation)
  env NAME                 say the value of a variable
  signin                   say whether the sign-in link in its home folder leads to a file it can read
  blocks                   say what kinds of parts the prompt had (an image with its type, a resource link with its
                           name) and the model, thinking level and mode its conversation is set to
  attached                 say the files and pictures the prompt's text says were attached, and for each saved in the
                           working folder whether it is there and its size
  cost AMOUNT [UNIT]       this turn costs so much: the report after the prompt (usage_update) then names what the
                           conversation has cost so far, in UNIT (USD when left out). Without it no cost is reported
  mcp                      say which MCP servers its conversation was opened with (`mcpServers` of `session/new` or
                           `session/load`)
  net HOST PORT            ask the sandbox's proxy for a tunnel to HOST:PORT, and say its answer
  selfmode MODE            change its own mode to MODE, as an agent may at any time (current_mode_update), and go on
  silent                   end the turn without a word, as Antigravity CLI did after a refused command
  stoponno                 the turn's `read`, `bash` and `write` lines are asked for one after another, saying nothing;
                           once one is refused, the ones after it are dropped (each a call that failed with nothing in
                           it) and the turn ends without a word, as Antigravity CLI 1.6 does after a "no"
  only TEXT                the whole answer is TEXT and nothing else, as Copilot CLI sends a failed request to its
                           model service ("Error: You have exceeded your monthly quota ...")
  wr TOOL JSON             call Workroom's own tool TOOL with the input JSON on the `workroom` server its conversation
                           was opened with (streamable HTTP: initialize, the initialized notice, then tools/call), as
                           an agent calls a remote tool it was given without asking, and say what it said
  wrgive SECONDS TOOL JSON the same, giving up on the call after SECONDS, as an MCP client with a short timeout does
Its conversations are kept in its home folder, so `session/load` continues the count of turns, and an unknown id is an error, as with a real agent.
It offers config options (models fast and smart, thinking low and high, modes default, plan and never-ask) and two
commands, and takes images; after each prompt it reports how full its conversation is (12000 tokens a turn, of
128000); started with `--old-lists`, it offers models and modes the older way instead (`models` and
`modes`, set with `session/set_model` and `session/set_mode`). Every setting it is asked for is said in a line of its
standard error. Started with `--sign-in PATH` (a path below its home folder), `session/new` refuses unless that file can be read, as a
real agent that is not signed in does. Started with `--mcp-http`, it says at `initialize` that it takes MCP servers
over HTTP (`mcpCapabilities.http`); every ACP agent takes one that is a program. Started with `--slow-init`, it waits
three seconds before it answers `initialize`, so a test can change the settings while a turn starts. Started with
`--no-images`, it says at `initialize` that it takes no images (`promptCapabilities.image` false), as an agent on a
model that reads none does. Started with
`--empty-mcp-config`, it writes an empty `.gemini/config/mcp_config.json` in its home folder as it starts, as
Antigravity CLI does each time.
"""
import json, os, subprocess, sys, time, uuid

args = sys.argv[1:]
home = os.environ.get("HOME", "/tmp")
sign_in = args[args.index("--sign-in") + 1] if "--sign-in" in args else None
store = os.path.join(home, ".fake-acp")
os.makedirs(store, exist_ok=True)
if "--empty-mcp-config" in args:
    os.makedirs(os.path.join(home, ".gemini", "config"), exist_ok=True)
    open(os.path.join(home, ".gemini", "config", "mcp_config.json"), "w").close()
offered = {}
# What this run has done, apart from its conversations: the prompts it answered.
run = {"prompts": 0, "id": uuid.uuid4().hex[:8]}
old_lists = "--old-lists" in args
config = {"model": "fast", "think": "low", "mode": "default"}
conversation = None
mcp_given = []
next_id = 1000


def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def update(sid, u):
    out({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": u}})


def save():
    # Replaced whole, so a stand-in killed while it writes leaves the last conversation, not an empty file.
    path = os.path.join(store, conversation["id"] + ".json")
    with open(path + f".{os.getpid()}.tmp", "w") as f:
        json.dump(conversation, f)
    os.replace(path + f".{os.getpid()}.tmp", path)


def say(sid, text):
    # ACP version 1 does not mark where one message ends: parts that come one after another are one message.
    text += "\n"
    half = len(text) // 2
    for part in (text[:half], text[half:]):
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": part}})


def ask(sid, kind, title, raw):
    """Show a tool call, then ask about it. Returns (tool call id, allowed)."""
    global next_id
    tid = "call_" + uuid.uuid4().hex[:10]
    update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": title, "kind": kind, "status": "pending", "rawInput": raw})
    next_id += 1
    rid = next_id
    options = [{"optionId": "ok-once", "name": "Allow", "kind": "allow_once"},
               {"optionId": "ok-always", "name": "Always allow", "kind": "allow_always"},
               {"optionId": "no-once", "name": "Reject", "kind": "reject_once"}]
    out({"jsonrpc": "2.0", "id": rid, "method": "session/request_permission",
         "params": {"sessionId": sid, "toolCall": {"toolCallId": tid, "title": title, "kind": kind, "rawInput": raw}, "options": options}})
    while True:
        msg = read()
        if msg is None:
            sys.exit(0)
        if msg.get("id") == rid and "method" not in msg:
            outcome = (msg.get("result") or {}).get("outcome") or {}
            return tid, outcome.get("outcome") == "selected" and outcome.get("optionId", "").startswith("ok-")
        handle(msg)


def done(sid, tid, text, failed=False):
    update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "failed" if failed else "completed",
                 "content": [{"type": "content", "content": {"type": "text", "text": text}}]})


def options():
    sel = lambda cid, name, cat, values: {"id": cid, "name": name, "category": cat, "type": "select", "currentValue": config[cid],
                                          "options": [{"value": v, "name": v.capitalize()} for v in values]}
    return [sel("model", "Model", "model", ["fast", "smart"]), sel("think", "Thinking", "thought_level", ["low", "high"]),
            sel("mode", "Mode", "mode", ["default", "plan", "never-ask"])]


def offer():
    if old_lists:
        return {"models": {"currentModelId": config["model"], "availableModels": [{"modelId": m, "name": m.capitalize()} for m in ("fast", "smart")]},
                "modes": {"currentModeId": config["mode"], "availableModes": [{"id": m, "name": m} for m in ("default", "plan", "never-ask")]}}
    return {"configOptions": options()}


def workroom_call(name, arguments, timeout):
    """One call of a tool on the `workroom` server it was given; what to say."""
    import http.client, urllib.parse
    server = next((s for s in mcp_given if s.get("name") == "workroom" and s.get("type") == "http"), None)
    if server is None:
        return "no workroom server was given"
    where = urllib.parse.urlsplit(server["url"])
    conn = http.client.HTTPConnection(where.hostname, where.port, timeout=timeout)
    headers = {"content-type": "application/json", "accept": "application/json, text/event-stream"}
    def post(body):
        conn.request("POST", where.path, json.dumps(body), headers)
        r = conn.getresponse()
        data = r.read()
        return r.status, (json.loads(data) if data else None)
    try:
        status, init = post({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                             "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "0"}}})
        if status != 200 or "result" not in (init or {}):
            return f"initialize: {status} {init}"
        headers["mcp-protocol-version"] = init["result"]["protocolVersion"]
        post({"jsonrpc": "2.0", "method": "notifications/initialized"})
        if name == "list":
            status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
            return "tools: " + ", ".join(t["name"] for t in ((said or {}).get("result") or {}).get("tools", []))
        status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
        result = (said or {}).get("result") or {}
        text = "".join(p.get("text", "") for p in result.get("content", [])) or f"{status} {said}"
        return ("error: " if result.get("isError") else "") + text
    except (OSError, ValueError) as e:
        return f"gave up on the call: {e}"
    finally:
        conn.close()


def stop_on_no(sid, prompt):
    """The `stoponno` turn: no words, and nothing more after a refusal but the calls it drops."""
    refused = False
    for raw in prompt.split("\n"):
        verb, _, rest = raw.strip().partition(" ")
        if verb not in ("read", "bash", "write"):
            continue
        kind, title, given = {"read": ("read", f"Read {rest}", {"Path": rest}),
                              "bash": ("execute", rest, {"CommandLine": rest}),
                              "write": ("edit", f"Write {rest.partition(' ')[0]}", {"Path": rest.partition(" ")[0]})}[verb]
        if refused:
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": title, "kind": kind, "status": "pending", "rawInput": given})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "failed"})
            continue
        tid, ok = ask(sid, kind, title, given)
        if not ok:
            done(sid, tid, f"permission check failed for {title}", True)
            refused = True
        elif verb == "read":
            try:
                done(sid, tid, open(rest).readline().strip())
            except OSError as e:
                done(sid, tid, str(e), True)
        elif verb == "bash":
            r = subprocess.run(["/bin/sh", "-c", rest], capture_output=True, text=True)
            done(sid, tid, (r.stdout + r.stderr).strip() or f"(exit {r.returncode})", r.returncode != 0)
        else:
            name, _, text = rest.partition(" ")
            open(os.path.join(os.getcwd(), name), "w").write(text + "\n")
            done(sid, tid, f"wrote {name}")


def run_prompt(msg):
    sid = msg["params"]["sessionId"]
    blocks = msg["params"]["prompt"]
    prompt = "".join(p.get("text", "") for p in blocks if p.get("type") == "text")
    conversation["turns"] += 1
    run["prompts"] += 1
    conversation["prompts"].append(prompt)
    save()
    if any(l.strip() == "silent" for l in prompt.split("\n")):
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    if any(l.strip() == "stoponno" for l in prompt.split("\n")):
        stop_on_no(sid, prompt)
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    only = [l.strip()[len("only "):] for l in prompt.split("\n") if l.strip().startswith("only ")]
    if only:
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": only[0]}})
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    last = f"turn {conversation['turns']} of this conversation" + (" (loaded)" if conversation.get("loaded") else "")
    say(sid, last)
    for raw in prompt.split("\n"):
        line = raw.strip()
        verb, _, rest = line.partition(" ")
        if verb == "say":
            last = rest; say(sid, rest)
        elif verb == "pid":
            last = f"process {run['id']}, prompt {run['prompts']} of this run"; say(sid, last)
        elif verb == "think":
            update(sid, {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": rest}})
        elif verb in ("write", "writenow"):
            name, _, text = rest.partition(" ")
            path = os.path.join(os.getcwd(), name)
            if verb == "write":
                tid, ok = ask(sid, "edit", f"Write {name}", {"path": path, "content": text})
            else:
                tid, ok = "call_" + uuid.uuid4().hex[:10], True
                update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": f"Write {name}", "kind": "edit", "status": "in_progress", "rawInput": {"path": path}})
            if ok:
                try:
                    os.makedirs(os.path.dirname(path), exist_ok=True)
                    open(path, "w").write(text + "\n")
                    done(sid, tid, f"wrote {path}"); last = f"wrote {name}"
                except OSError as e:
                    done(sid, tid, f"could not write: {e}", True); last = f"could not write {name}: {e}"
            else:
                done(sid, tid, "refused", True); last = f"not allowed to write {name}"
            say(sid, last)
        elif verb == "bash":
            tid, ok = ask(sid, "execute", rest, {"command": rest})
            if ok:
                r = subprocess.run(["/bin/sh", "-c", rest], capture_output=True, text=True)
                done(sid, tid, (r.stdout + r.stderr).strip() or f"(exit {r.returncode})", r.returncode != 0); last = f"ran: {rest}"
            else:
                done(sid, tid, "refused", True); last = "not allowed to run it"
            say(sid, last)
        elif verb == "read":
            tid, ok = ask(sid, "read", f"Read {rest}", {"path": rest})
            if ok:
                try:
                    first = open(rest).readline().strip()
                    done(sid, tid, first); last = f"read: {first}"
                except OSError as e:
                    done(sid, tid, str(e), True); last = f"could not read: {e}"
            else:
                done(sid, tid, "refused", True); last = "not allowed to read it"
            say(sid, last)
        elif verb == "selfmode":
            config["mode"] = rest
            update(sid, {"sessionUpdate": "current_mode_update", "currentModeId": rest})
            time.sleep(1)
        elif verb == "plan":
            update(sid, {"sessionUpdate": "plan", "entries": [{"content": c, "priority": "medium", "status": "pending"} for c in rest.split("|")]})
        elif verb == "blocks":
            kinds = [p["type"] + (f" {p['mimeType']}" if p["type"] == "image" else f" {p.get('name')}" if p["type"] == "resource_link" else "") for p in blocks]
            last = f"parts: {', '.join(kinds)}; model {config['model']}, thinking {config['think']}, mode {config['mode']}"; say(sid, last)
        elif verb == "attached":
            found = []
            for line in prompt.split("\n"):
                head = next((h for h in ("[File attached by the person: ", "[Picture attached by the person: ") if line.startswith(h)), None)
                if head is None:
                    continue
                name = line[len(head):].split(",")[0].split("]")[0].rstrip(".")
                if " saved in your working folder at " in line:
                    path = line.split(" saved in your working folder at ", 1)[1].split(" (", 1)[0]
                    full = os.path.join(os.getcwd(), path)
                    found.append(f"{name} at {path}: " + (f"{os.path.getsize(full)} bytes" if os.path.isfile(full) else "missing"))
                else:
                    found.append(f"{name} in the message")
            last = "attached: " + ("; ".join(found) or "none"); say(sid, last)
        elif verb == "mcp":
            last = "mcp servers: " + (", ".join(f"{s.get('name')} ({s.get('type', 'stdio')} {s.get('command') or s.get('url')})" for s in mcp_given) or "none")
            say(sid, last)
        elif verb == "preamble":
            last = "preamble: " + prompt.split("[The person's request]")[0].replace("\n", " "); say(sid, last)
        elif verb == "argv":
            last = "args: " + " ".join(args) + " offered: " + json.dumps(offered, sort_keys=True); say(sid, last)
        elif verb == "env":
            last = f"{rest}={os.environ.get(rest, '(unset)')}"; say(sid, last)
        elif verb == "signin":
            link = os.path.join(home, sign_in or ".none")
            try:
                open(link).read(1)
                last = f"sign-in readable at {link} -> {os.readlink(link) if os.path.islink(link) else 'a file'}"
            except OSError as e:
                last = f"no sign-in at {link}: {e.strerror}"
            say(sid, last)
        elif verb == "cost":
            amount, _, unit = rest.partition(" ")
            conversation["cost"] = round(conversation.get("cost", 0) + float(amount), 6)
            conversation["unit"] = unit or "USD"
            save()
        elif verb == "exists":
            last = f"exists: {rest} {'yes' if os.path.exists(rest) else 'no'}"; say(sid, last)
        elif verb in ("wr", "wrgive"):
            timeout = 600
            if verb == "wrgive":
                secs, _, rest = rest.partition(" ")
                timeout = float(secs)
            name, _, given = rest.partition(" ")
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": f"workroom: {name}", "kind": "other", "status": "in_progress",
                         "rawInput": json.loads(given or "{}")})
            last = f"{name} said: " + workroom_call(name, json.loads(given or "{}"), timeout)
            done(sid, tid, last, last.startswith(f"{name} said: error"))
            say(sid, last)
        elif verb == "net":
            import socket
            host, _, port = rest.partition(" ")
            try:
                s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
                s.sendall(f"CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n".encode())
                last = "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
            except OSError as e:
                last = f"no way out: {e}"
            say(sid, last)
    # How full the conversation is, as an agent that reports it says so (usage_update).
    report = {"sessionUpdate": "usage_update", "used": 12_000 * conversation["turns"], "size": 128_000}
    if "cost" in conversation:
        report["cost"] = {"amount": conversation["cost"], "currency": conversation["unit"]}
    update(sid, report)
    out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})


def commands():
    update(conversation["id"], {"sessionUpdate": "available_commands_update", "availableCommands": [
        {"name": "explain", "description": "Explain the code you point at", "input": {"hint": "what to explain"}},
        {"name": "tidy", "description": "Tidy the imports"}]})


def handle(msg):
    global conversation, offered, mcp_given
    method, mid = msg.get("method"), msg.get("id")
    if method in ("session/new", "session/load"):
        mcp_given = msg["params"].get("mcpServers", [])
    if method == "initialize":
        offered = msg["params"].get("clientCapabilities", {})
        if "--slow-init" in args:
            import time
            time.sleep(3)
        out({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "promptCapabilities": {"image": "--no-images" not in args},
                                                                                              "mcpCapabilities": {"http": "--mcp-http" in args, "sse": False}},
             "authMethods": [], "agentInfo": {"name": "fake-acp", "title": "Stand-in ACP agent", "version": "0.1"}}})
    elif method == "session/new":
        if sign_in:
            try:
                open(os.path.join(home, sign_in)).read(1)
            except OSError:
                out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32000, "message": "Authentication required"}})
                return
        conversation = {"id": "conv-" + uuid.uuid4().hex[:12], "turns": 0, "prompts": []}
        save()
        out({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": conversation["id"], **offer()}})
        commands()
    elif method == "session/load":
        sid = msg["params"]["sessionId"]
        path = os.path.join(store, sid + ".json")
        if not os.path.exists(path):
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32002, "message": f"Session not found: {sid}"}})
            return
        conversation = json.load(open(path))
        conversation["loaded"] = True
        # The earlier conversation is sent again, as the protocol asks, before the answer.
        for p in conversation["prompts"]:
            update(sid, {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": p}})
            say(sid, "an earlier answer, sent again")
        out({"jsonrpc": "2.0", "id": mid, "result": offer()})
        commands()
    elif method == "session/set_config_option":
        p = msg["params"]
        if p["configId"] not in config or p["value"] not in [o["value"] for o in next(x for x in options() if x["id"] == p["configId"])["options"]]:
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32602, "message": f"no such value {p['value']}"}})
            return
        config[p["configId"]] = p["value"]
        sys.stderr.write(f"fake-acp: set {p['configId']} {p['value']}\n")
        out({"jsonrpc": "2.0", "id": mid, "result": {"configOptions": options()}})
    elif method in ("session/set_model", "session/set_mode") and old_lists:
        key, field = ("model", "modelId") if method == "session/set_model" else ("mode", "modeId")
        config[key] = msg["params"][field]
        sys.stderr.write(f"fake-acp: set {key} {config[key]}\n")
        out({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/prompt":
        run_prompt(msg)
    elif mid is not None:
        out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": f"no method {method}"}})


while True:
    m = read()
    if m is None:
        break
    handle(m)
