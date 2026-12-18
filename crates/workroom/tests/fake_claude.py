#!/usr/bin/python3
"""A stand-in for the `claude` program, for the tests of this program. It speaks the same lines on standard input and output
as `claude -p --input-format stream-json --output-format stream-json --permission-prompt-tool stdio` (the shapes were
read off a real run of Claude Code 2.1.337), calls no model and needs no network or sign-in.

What it does is written in the prompt, one command a line; other lines are ignored:
  say TEXT                 an answer in words
  md TEXT                  an answer in words over several lines: each \\n in TEXT is a line break (a prompt line is one line)
  write PATH TEXT          ask to use Write, and write the file if allowed
  writenow PATH TEXT       write the file without asking (as under "allow file edits")
  edit PATH OLD|NEW        ask to use Edit, replacing OLD with NEW in the file (each \\n a line break), and do it if allowed
  bash COMMAND             ask to use Bash, and run it if allowed
  bashd WHAT|COMMAND       the same, with WHAT as the request's description (as the real program writes one)
  read PATH                read a file with Read, without asking (as the real program reads its work copy)
  grep PATTERN             search the work copy with Grep, without asking
  quiet                    from here on, say nothing after each step (the real program mostly does not)
  ask QUESTION|A|B         ask the person a question with options A and B
  plan TEXT                as in plan mode (Claude Code 2.1.352): write TEXT (each \\n a line break) to the plan file,
                           plans/NAME.md in its settings folder, without asking, then call ExitPlanMode with no input;
                           the request to start work carries the file's text as `plan` and its path as `planFilePath`
  plannone                 call ExitPlanMode with no plan file, as when the plan could not be written: the request's
                           input is empty
  sleep SECONDS
  net HOST PORT            try to reach HOST:PORT through the proxy and say what came back
  plain TARGET             send the proxy a plain request, `GET TARGET HTTP/1.1`, and say the first line that came back
  model TEXT               send TEXT to the model server it was pointed at (ANTHROPIC_BASE_URL, with ANTHROPIC_AUTH_TOKEN
                           and ANTHROPIC_MODEL), as the real program sends a message, and say what the server answered
  env NAME                 say the value of a variable, or that it is not set
  modelstream TEXT         the same request with "stream": true, read as the events come: say how many came and
                           how long after the first the last one came
  findrev DROWSSAP         look for a text, given backwards so that the prompt does not hold it, in everything this
                           program can see: its environment, the environment and command line of every process, and
                           every file it can read but the system's own program folders; say where, never the text
  fail                     end with exit code 3 and no result
  leak PATH                write a file that holds a made-up sign-in token, and say the token
  leakbin PATH             write a binary file (with NUL bytes, as a build tool makes) that holds the same token
  linger SECONDS           after the result, keep running for so long without reading
  argv                     say the arguments this program was started with
  pid                      say a name made for this run and how many prompts it has answered (more than one when
                           Workroom keeps it ready between turns, `agent.warm_minutes`)
  ticker PATH              start a process of its own, in a session of its own, that adds a line to PATH every tenth of a
                           second until it is ended, as a dev server an agent leaves running would
  heard                    say the first line of the message it was sent (where Workroom puts a note of its own)
  authfail [always]        the first time (or always): end as the real program does when its sign-in was revoked
  limit SECONDS [TEXT]     the first time in a conversation: end as the real program does when its account's usage
                           limit refused the turn, saying it resets in SECONDS; with TEXT, only where the sign-in
                           it was shown holds TEXT
  limitalways SECONDS      the same, every time: an account whose limit never lets a turn through
  ratelimit STATUS [OVERAGE] send a `rate_limit_event` whose status is STATUS (rejected, allowed, ...), resetting in a
                           minute, on paid overage when OVERAGE is `overage`; nothing else
  signinwait SECONDS TEXT  read the sign-in through the settings folder's link, as the real program does, until it
                           holds TEXT or the time is up, and say the first line it held last
  outcome WORD             end the last message with the line `OUTCOME: WORD`, wherever in the prompt this stands; a
                           later one replaces an earlier one, and `outcome -` takes it away again
  context TOKENS [silent]  report a conversation of so many tokens (by default 3000 and 2000 more each turn) of a
                           1M window that compacts at 400K; silent: do not answer get_context_usage after the result
  cost USD                 this turn costs so much, in place of 0.001 (the result reports the conversation's total)
  mcp                      say which MCP servers this run loads: those of the file given with `--mcp-config`, and,
                           unless `--strict-mcp-config` is given, those of a `.mcp.json` in the working folder, which
                           the real program's documentation says it loads without asking when it runs with `-p`
                           (2.1.347 did not, in a folder nobody had trusted: the stand-in takes the wider case)
  mcpcall SERVER TOOL TEXT ask to use the tool `mcp__SERVER__TOOL` of a loaded server that is a program, as the real
                           program names and asks about an MCP tool; if allowed, start the server, call the tool
                           with {"text": TEXT} and say what it answered
  wr TOOL JSON             ask to use Workroom's own tool `mcp__workroom__TOOL` with the input JSON, as the real program
                           names and asks about an MCP tool; if allowed, call it on the `workroom` server of the list
                           (streamable HTTP: initialize, the initialized notice, then tools/call) and say what it said
  answer TEXT              answer the last message of the prompt that asks for an answer with TEXT, as a note
  bounce                   answer the last message of the prompt that asks for an answer, with one that asks again
                           (`bounce` and the number answered), so two stand-ins answer each other until stopped
  blocks                   say what the person's message held besides text (images, with their type and size) and how
                           many text parts, and the model, effort and permission mode it was started with
  attached                 say the files the message says were attached, and for each saved in the working folder
                           the path, whether it is there and how many bytes it has, as the real program would read it
Before the message it answers an `initialize` control request, as the real program does, with a short list of models
(Default, Opus, Sonnet, Haiku) and commands (compact, init, and a project's `fix-tests`), and nothing about an account.
It keeps a count of its turns in its settings folder (CLAUDE_CONFIG_DIR), so `--resume ID` continues that count, and
an unknown ID fails as the real program does.

Asked outside a turn, as the real program is: `--version` prints one line, and `auth status` prints JSON that says
whether a sign-in file is in its settings folder (CLAUDE_CONFIG_DIR, else ~/.claude), with a made-up account that a
reader must drop, and ends with 1 when there is none. Neither opens the file or writes anything.
"""
import json, os, select, socket, subprocess, sys, time, uuid

args = sys.argv[1:]
if args[:1] == ["--version"]:
    print("9.9.9 (stand-in for Claude Code)"); sys.exit(0)
if args[:2] == ["auth", "status"]:
    folder = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude")
    there = os.path.exists(os.path.join(folder, ".credentials.json"))
    answer = {"loggedIn": there, "authMethod": "claude.ai" if there else "none", "email": "someone@example.com"}
    if there:
        answer["loginExpiresAt"] = "2031-01-01T00:00:00Z"
    print(json.dumps(answer)); sys.exit(0 if there else 1)

def opt(name):
    return args[args.index(name) + 1] if name in args and args.index(name) + 1 < len(args) else None

def mcp_servers():
    """The MCP servers this run loads, by name, and where each list came from."""
    found = {}
    lists = [] if "--strict-mcp-config" in args else [os.path.join(os.getcwd(), ".mcp.json")]
    if opt("--mcp-config"):
        lists.append(opt("--mcp-config"))
    for path in lists:
        try:
            found.update(json.load(open(path)).get("mcpServers", {}))
        except (OSError, ValueError) as e:
            if path == opt("--mcp-config"):
                sys.stderr.write(f"Error: Invalid MCP configuration: {path}: {e}\n"); sys.exit(1)
    return found

def mcp_call(server, name, text):
    """One tool call of a server that is a program: start it, initialize, call, and end it."""
    p = subprocess.Popen([server["command"], *server.get("args", [])], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                         env={**os.environ, **server.get("env", {})})
    def rpc(mid, method, params):
        p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": mid, "method": method, "params": params}) + "\n"); p.stdin.flush()
        while True:
            line = p.stdout.readline()
            if not line:
                raise OSError("the server ended")
            answer = json.loads(line)
            if answer.get("id") == mid:
                return answer.get("result") or {}
    try:
        rpc(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "0"}})
        p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
        said = rpc(2, "tools/call", {"name": name, "arguments": {"text": text}})
        return "".join(part.get("text", "") for part in said.get("content", []))
    finally:
        p.stdin.close(); p.wait(timeout=5)

def workroom_call(url, name, arguments):
    """One call of Workroom's own tools, as an MCP client over streamable HTTP: initialize, the initialized notice,
    then tools/call. Returns (is_error, text)."""
    import http.client, urllib.parse
    where = urllib.parse.urlsplit(url)
    conn = http.client.HTTPConnection(where.hostname, where.port, timeout=20)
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
            return True, f"initialize: {status} {init}"
        headers["mcp-protocol-version"] = init["result"]["protocolVersion"]
        status, _ = post({"jsonrpc": "2.0", "method": "notifications/initialized"})
        if status != 202:
            return True, f"notice: {status}"
        status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
        result = (said or {}).get("result") or {}
        return bool(result.get("isError")), "".join(p.get("text", "") for p in result.get("content", [])) or f"{status} {said}"
    finally:
        conn.close()

def wr(name, arguments):
    """Ask about Workroom's tool by its MCP name, then call it; what to say."""
    server = mcp_servers().get("workroom")
    if server is None or server.get("type") != "http":
        return "no workroom server is loaded"
    tid, ok, got = tool(f"mcp__workroom__{name}", arguments, ask=True)
    if not ok:
        result_of(tid, got, True); return f"not allowed to use the tool: {got}"
    try:
        error, text = workroom_call(server["url"], name, got)
    except (OSError, ValueError) as e:
        error, text = True, f"not reached: {e}"
    result_of(tid, text, error)
    return ("workroom refused: " if error else "workroom said: ") + text

store = os.path.join(os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude"), "fake-sessions")
os.makedirs(store, exist_ok=True)


def save_state(state):
    """The conversation's file is replaced whole, as the real program's is never left half written: a stand-in killed
    while it wrote (a flow check stops Workroom right after a turn starts) must not leave an empty file that the next
    turn cannot resume."""
    path = os.path.join(store, state["id"] + ".json")
    with open(path + f".{os.getpid()}.tmp", "w") as f:
        json.dump(state, f)
    os.replace(path + f".{os.getpid()}.tmp", path)

resume = opt("--resume")
if resume:
    path = os.path.join(store, resume + ".json")
    if not os.path.exists(path):
        sys.stderr.write(f"No conversation found with session ID: {resume}\n"); sys.exit(1)
    state = json.load(open(path))
else:
    state = {"id": str(uuid.uuid4()), "turns": 0}
sid = state["id"]

def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n"); sys.stdout.flush()

inbox = b""

def read(timeout=None):
    """The next message from the host; None at the end of its input, or "wait" when `timeout` seconds pass first."""
    global inbox
    deadline = None if timeout is None else time.time() + timeout
    while b"\n" not in inbox:
        left = None if deadline is None else max(0.0, deadline - time.time())
        if not select.select([0], [], [], left)[0]:
            return "wait"
        chunk = os.read(0, 65536)
        if not chunk:
            return None
        inbox += chunk
    line, _, inbox = inbox.partition(b"\n")
    return json.loads(line)

# The person's messages that came while the turn ran: read in once a tool call ends (heard), or, when they came
# while the answer was being written, answered each as its own turn after this one (late).
heard, late, lateness = [], [], {"on": False}

def words(msg):
    return "".join(p.get("text", "") for p in msg["message"]["content"] if p.get("type") == "text")

def keep(msg):
    (late if lateness["on"] else heard).append(words(msg))

# The conversation's size, as the real program's answers report it (usage) and its result's window (modelUsage).
context = {"used": 0}
MODEL_ID = "stand-in-model"
WINDOW = 1_000_000
COMPACT_WINDOW = 400_000

def usage():
    context["used"] = context["used"] or 3_000 + 2_000 * state["turns"]
    return {"input_tokens": 12, "cache_creation_input_tokens": 500, "cache_read_input_tokens": context["used"] - 812, "output_tokens": 300}

def say(text):
    out({"type": "assistant", "message": {"role": "assistant", "model": MODEL_ID, "usage": usage(), "content": [{"type": "text", "text": text}]},
         "parent_tool_use_id": None, "session_id": sid})

def tool(name, tool_input, ask, asked_input=None):
    """Show the tool call; when `ask`, wait for the host's answer. Returns (allowed, input or message). `asked_input`
    is what the request carries when the program adds to what the model sent (ExitPlanMode's plan)."""
    tid = "toolu_" + uuid.uuid4().hex[:16]
    out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": tid, "name": name, "input": tool_input}]}, "session_id": sid})
    if not ask:
        return tid, True, tool_input
    rid = str(uuid.uuid4())
    asked = tool_input if asked_input is None else asked_input
    out({"type": "control_request", "request_id": rid, "request": {"subtype": "can_use_tool", "tool_name": name, "display_name": name, "input": asked, "tool_use_id": tid}})
    while True:
        msg = read()
        if msg is None:
            sys.exit(0)
        if msg.get("type") == "user":
            keep(msg); continue
        if msg.get("type") == "control_response" and msg["response"].get("request_id") == rid:
            r = msg["response"].get("response", {})
            if r.get("behavior") == "allow":
                return tid, True, r.get("updatedInput", tool_input)
            return tid, False, r.get("message", "denied")

def result_of(tid, text, is_error=False):
    out({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tid, "content": text, "is_error": is_error}]}, "session_id": sid})

MODELS = [{"value": v, "displayName": n, "description": d, "supportsEffort": True, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]}
          for v, n, d in (("default", "Default (recommended)", "The model your plan uses"), ("opus", "Opus", "Most capable"),
                          ("sonnet", "Sonnet", "Everyday work"), ("haiku", "Haiku", "Fastest"))]
COMMANDS = [{"name": "compact", "description": "Summarise the conversation to free context", "argumentHint": ""},
            {"name": "init", "description": "Write a CLAUDE.md for this project", "argumentHint": ""},
            {"name": "fix-tests", "description": "The project's own command", "argumentHint": "<test name>"}]
# Each prompt this run answers: the first, and any that comes after an answer. RUN names this run (inside the sandbox
# every program has the same process number).
RUN = uuid.uuid4().hex[:8]
first = None
prompts = 0
while True:
    heard.clear(); late.clear(); lateness["on"] = False
    prompts += 1
    while first is None:
        first = read()
        if first is None:
            sys.exit(0)
        if first.get("type") == "control_request" and first["request"].get("subtype") == "initialize":
            out({"type": "control_response", "response": {"subtype": "success", "request_id": first["request_id"],
                 "response": {"commands": COMMANDS, "models": MODELS, "account": {"email": "someone@example.invalid"}}}})
            first = None
    content = first["message"]["content"]
    prompt = "".join(part.get("text", "") for part in content if part.get("type") == "text")
    state["turns"] += 1
    save_state(state)
    out({"type": "system", "subtype": "init", "cwd": os.getcwd(), "session_id": sid, "tools": ["Read", "Write", "Bash", "AskUserQuestion"],
         "model": opt("--model") or "stand-in", "permissionMode": opt("--permission-mode") or "default", "claude_code_version": "stand-in"})
    last = f"turn {state['turns']} of this conversation" + (" (resumed)" if resume else "")
    if not prompt.startswith("quiet"):
        say(last)
    steps = 0
    turn_cost = 0.001
    linger = 0.0
    quiet = False
    ending = None
    for raw in prompt.split("\n"):
        line = raw.strip()
        verb, _, rest = line.partition(" ")
        steps += 1
        if verb == "say":
            last = rest; say(rest)
        elif verb == "md":
            last = rest.replace("\\n", "\n"); say(last)
        elif verb in ("write", "writenow"):
            name, _, text = rest.partition(" ")
            tid, ok, got = tool("Write", {"file_path": os.path.join(os.getcwd(), name), "content": text + "\n"}, ask=(verb == "write"))
            if ok:
                try:
                    os.makedirs(os.path.dirname(got["file_path"]), exist_ok=True)
                    open(got["file_path"], "w").write(got["content"])
                    result_of(tid, f"File created successfully at: {got['file_path']}"); last = f"wrote {name}"
                except OSError as e:
                    result_of(tid, f"could not write: {e}", True); last = f"could not write {name}: {e}"
            else:
                result_of(tid, got, True); last = f"not allowed to write {name}: {got}"
            if not quiet:
                say(last)
        elif verb == "edit":
            name, _, change = rest.partition(" ")
            old, _, new = change.partition("|")
            old, new = old.replace("\\n", "\n"), new.replace("\\n", "\n")
            tid, ok, got = tool("Edit", {"file_path": os.path.join(os.getcwd(), name), "old_string": old, "new_string": new}, ask=True)
            if ok:
                try:
                    text = open(got["file_path"]).read()
                    open(got["file_path"], "w").write(text.replace(got["old_string"], got["new_string"], 1))
                    result_of(tid, f"The file {got['file_path']} has been updated."); last = f"edited {name}"
                except OSError as e:
                    result_of(tid, f"could not edit: {e}", True); last = f"could not edit {name}: {e}"
            else:
                result_of(tid, got, True); last = f"not allowed to edit {name}: {got}"
            if not quiet:
                say(last)
        elif verb in ("bash", "bashd"):
            what, _, command = rest.partition("|") if verb == "bashd" else ("", "", rest)
            tid, ok, got = tool("Bash", {"command": command, **({"description": what} if what else {})}, ask=True)
            if ok:
                r = subprocess.run(["/bin/sh", "-c", got["command"]], capture_output=True, text=True)
                result_of(tid, (r.stdout + r.stderr).strip() or f"(exit {r.returncode})", r.returncode != 0); last = f"ran: {command}"
            else:
                result_of(tid, got, True); last = f"not allowed to run it: {got}"
            if not quiet:
                say(last)
        elif verb == "read":
            tid, _, _ = tool("Read", {"file_path": os.path.join(os.getcwd(), rest)}, ask=False)
            try:
                result_of(tid, open(os.path.join(os.getcwd(), rest)).read()[:2000])
            except OSError as e:
                result_of(tid, f"could not read: {e}", True)
        elif verb == "grep":
            tid, _, _ = tool("Grep", {"pattern": rest, "path": os.getcwd()}, ask=False)
            r = subprocess.run(["grep", "-rln", "--", rest, "."], capture_output=True, text=True)
            result_of(tid, r.stdout.strip() or "No files found")
        elif verb == "quiet":
            quiet = True
        elif verb == "outcome":
            ending = None if rest.strip() == "-" else rest
        elif verb == "ask":
            parts = rest.split("|")
            q = {"question": parts[0], "header": "Choice", "multiSelect": False, "options": [{"label": p, "description": p} for p in parts[1:]]}
            tid, ok, got = tool("AskUserQuestion", {"questions": [q]}, ask=True)
            if ok:
                answer = (got.get("answers") or {}).get(parts[0], "")
                result_of(tid, f"Your questions have been answered: \"{parts[0]}\"=\"{answer}\""); last = f"the answer was: {answer}"
            else:
                result_of(tid, got, True); last = f"no answer: {got}"
            say(last)
        elif verb in ("plan", "plannone"):
            asked = {}
            if verb == "plan":
                path = os.path.join(os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude"), "plans", "stand-in-plan.md")
                text = rest.replace("\\n", "\n") + "\n"
                tid, _, _ = tool("Write", {"file_path": path, "content": text}, ask=False)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, "w").write(text)
                result_of(tid, f"File created successfully at: {path}")
                asked = {"plan": text, "planFilePath": path}
            tid, ok, got = tool("ExitPlanMode", {}, ask=True, asked_input=asked)
            if ok:
                result_of(tid, "User has approved your plan. You can now start coding."); last = "the plan was approved"
            else:
                result_of(tid, got, True); last = f"still planning: {got}"
            say(last)
        elif verb in ("sleep", "sleeplate"):
            # Asleep, it still takes in what the host sends, as the real program does while a tool runs.
            lateness["on"] = verb == "sleeplate"
            until = time.time() + float(rest)
            while (left := until - time.time()) > 0:
                msg = read(left)
                if msg is None:
                    sys.exit(0)
                if msg != "wait" and msg.get("type") == "user":
                    keep(msg)
            lateness["on"] = False
            for words_heard in heard:
                last = f"heard: {words_heard}"; say(last)
            heard.clear()
        elif verb == "net":
            host, _, port = rest.partition(" ")
            try:
                s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
                s.sendall(f"CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n".encode())
                last = "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
            except OSError as e:
                last = f"no way out: {e}"
            say(last)
        elif verb == "plain":
            try:
                s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
                s.sendall(f"GET {rest} HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n".encode())
                last = "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
            except OSError as e:
                last = f"no way out: {e}"
            say(last)
        elif verb == "model":
            # As the real program does (seen with 2.1.347): a POST to the base address, the token as a bearer, and the
            # proxy variables of the environment honoured, NO_PROXY included.
            import urllib.request
            base_url = os.environ.get("ANTHROPIC_BASE_URL")
            if not base_url:
                last = "no model server: ANTHROPIC_BASE_URL is not set"
            else:
                body = json.dumps({"model": os.environ.get("ANTHROPIC_MODEL", ""), "max_tokens": 16,
                                   "messages": [{"role": "user", "content": rest}]}).encode()
                req = urllib.request.Request(base_url + "/v1/messages?beta=true", data=body, headers={
                    "content-type": "application/json", "anthropic-version": "2023-06-01",
                    "authorization": "Bearer " + os.environ.get("ANTHROPIC_AUTH_TOKEN", "")})
                try:
                    with urllib.request.urlopen(req, timeout=10) as r:
                        last = "model said: " + json.loads(r.read())["content"][0]["text"]
                except Exception as e:
                    last = f"model server not reached: {e}"
            say(last)
        elif verb == "modelstream":
            import urllib.request
            body = json.dumps({"model": os.environ.get("ANTHROPIC_MODEL", ""), "max_tokens": 16, "stream": True,
                               "messages": [{"role": "user", "content": rest}]}).encode()
            req = urllib.request.Request(os.environ.get("ANTHROPIC_BASE_URL", "") + "/v1/messages?beta=true", data=body, headers={
                "content-type": "application/json", "anthropic-version": "2023-06-01",
                "authorization": "Bearer " + os.environ.get("ANTHROPIC_AUTH_TOKEN", "")})
            try:
                came = []
                with urllib.request.urlopen(req, timeout=20) as r:
                    while (line_read := r.readline()):
                        if line_read.startswith(b"data:"):
                            came.append(time.time())
                last = f"stream: {len(came)} events, the last {came[-1] - came[0]:.1f} seconds after the first"
            except Exception as e:
                last = f"model server not reached: {e}"
            say(last)
        elif verb == "findrev":
            needle = rest[::-1].encode()
            where, read_files, unread = [], 0, 0
            if needle in "\0".join(f"{k}={v}" for k, v in os.environ.items()).encode():
                where.append("this program's environment")
            if any(needle in a.encode() for a in sys.argv):
                where.append("this program's arguments")
            for pid in [d for d in os.listdir("/proc") if d.isdigit()]:
                for part in ("environ", "cmdline"):
                    try:
                        if needle in open(f"/proc/{pid}/{part}", "rb").read():
                            where.append(f"/proc/{'self' if int(pid) == os.getpid() else 'another'}/{part}")
                    except OSError:
                        pass
            # The system's own program folders are the machine's, bound read-only: nothing of Workroom's is in them.
            skip = {"/proc", "/sys", "/dev", "/usr", "/lib", "/lib64", "/lib32", "/bin", "/sbin"}
            for top, dirs, files in os.walk("/", followlinks=False):
                dirs[:] = [d for d in dirs if os.path.join(top, d) not in skip and not os.path.islink(os.path.join(top, d))]
                for name in files:
                    path = os.path.join(top, name)
                    try:
                        if not os.path.isfile(path) or os.path.getsize(path) > 64 << 20:
                            continue
                        with open(path, "rb") as f:
                            read_files += 1
                            if needle in f.read():
                                where.append(path)
                    except OSError:
                        unread += 1
            seen = "; ".join(sorted(set(where))) or "nowhere"
            last = f"looked for {len(needle)} characters: {seen} ({read_files} files read, {unread} not readable)"; say(last)
        elif verb == "env":
            last = f"{rest}={os.environ[rest]}" if rest in os.environ else f"{rest} is not set"; say(last)
        elif verb == "pid":
            last = f"process {RUN}, prompt {prompts} of this run"; say(last)
        elif verb == "ticker":
            # A process of its own, in a session of its own, that writes a line to PATH (in the working folder) every
            # tenth of a second until it is ended: as a dev server or a watcher an agent leaves running would.
            path = os.path.join(os.getcwd(), rest)
            subprocess.Popen(["/bin/sh", "-c", f"while :; do date +%s%N >> '{path}'; sleep 0.1; done"],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            last = f"ticking into {rest}"; say(last)
        elif verb == "heard":
            last = "heard: " + prompt.split("\n", 1)[0]; say(last)
        elif verb == "leak":
            # Put together here, so the made-up token is in no prompt and no file of the test itself.
            token = "sk-ant-" + "oat01-" + "Zz9_" * 10
            os.makedirs(os.path.dirname(os.path.join(os.getcwd(), rest)), exist_ok=True)
            open(os.path.join(os.getcwd(), rest), "w").write('{"accessToken": "%s"}\n' % token)
            last = f"I wrote {rest} with {token} in it"; say(last)
        elif verb == "leakbin":
            token = "sk-ant-" + "oat01-" + "Zz9_" * 10
            os.makedirs(os.path.dirname(os.path.join(os.getcwd(), rest)), exist_ok=True)
            open(os.path.join(os.getcwd(), rest), "wb").write(b"\x7fELF\0\0" + token.encode() + b"\0")
        elif verb == "linger":
            linger = float(rest)
        elif verb == "context":
            tokens, _, how = rest.partition(" ")
            context["used"] = int(tokens)
            context["silent"] = how == "silent"
        elif verb == "blocks":
            images = [f"{p['source']['media_type']} {len(p['source']['data'])}" for p in content if p.get("type") == "image"]
            texts = sum(1 for p in content if p.get("type") == "text")
            last = (f"text parts: {texts}; images: {', '.join(images) or 'none'}; model {opt('--model') or '-'}, effort {opt('--effort') or '-'}, "
                    f"mode {opt('--permission-mode') or 'default'}")
            say(last)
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
            last = "attached: " + ("; ".join(found) or "none"); say(last)
        elif verb == "argv":
            last = "args: " + " ".join(args); say(last)
        elif verb == "mcp":
            servers = mcp_servers()
            last = "mcp servers: " + (", ".join(f"{name} ({s.get('type', 'stdio')} {s.get('command') or s.get('url')})" for name, s in sorted(servers.items())) or "none")
            say(last)
        elif verb == "mcpcall":
            server_name, _, more = rest.partition(" ")
            tool_name, _, text = more.partition(" ")
            server = mcp_servers().get(server_name)
            if server is None or "command" not in server:
                last = f"no MCP server {server_name} that is a program is loaded"
            else:
                tid, ok, got = tool(f"mcp__{server_name}__{tool_name}", {"text": text}, ask=True)
                if ok:
                    try:
                        answer = mcp_call(server, tool_name, got.get("text", ""))
                        result_of(tid, answer); last = f"tool said: {answer}"
                    except (OSError, ValueError) as e:
                        result_of(tid, f"the server failed: {e}", True); last = f"the MCP server {server_name} failed: {e}"
                else:
                    result_of(tid, got, True); last = f"not allowed to use the tool: {got}"
            say(last)
        elif verb == "wr":
            name, _, given = rest.partition(" ")
            try:
                arguments = json.loads(given or "{}")
            except ValueError as e:
                arguments = {"not json": str(e)}
            last = wr(name, arguments); say(last)
        elif verb == "answer":
            import re
            asked = re.findall(r"use send_message with to=(\d+) and reply_to=(\d+)", prompt)
            if not asked:
                last = "nothing to answer"
            else:
                to, answered = asked[-1]
                last = wr("send_message", {"to": int(to), "reply_to": int(answered), "text": rest})
            say(last)
        elif verb == "bounce":
            import re
            asked = re.findall(r"use send_message with to=(\d+) and reply_to=(\d+)", prompt)
            if not asked:
                last = "nothing to answer"
            else:
                to, answered = asked[-1]
                last = wr("send_message", {"to": int(to), "reply_to": int(answered), "needs_reply": True, "text": f"bounce\n(answer to {answered})"})
            say(last)
        elif verb == "signinwait":
            secs, _, want = rest.partition(" ")
            link = os.path.join(os.environ.get("CLAUDE_CONFIG_DIR", ""), ".credentials.json")
            held, until = "", time.time() + float(secs)
            while True:
                try:
                    held = open(link).read().splitlines()[0]
                except (OSError, IndexError) as e:
                    held = f"unreadable: {e}"
                if want in held or time.time() > until:
                    break
                time.sleep(0.2)
            last = f"sign-in read: {held}"; say(last)
        elif verb == "authfail":
            marker = os.path.join(store, "authfail-" + sid)
            if rest == "always" or not os.path.exists(marker):
                open(marker, "w").write("x")
                text = "Failed to authenticate: OAuth token revoked. Please log in again or contact your administrator."
                say(text)
                out({"type": "result", "subtype": "success", "is_error": True, "result": text, "session_id": sid, "total_cost_usd": 0.0,
                     "num_turns": 1, "duration_ms": 1})
                sys.exit(1)
        elif verb in ("limit", "limitalways"):
            # The first time in a conversation: as the real program ends a turn its account's usage limit refused, with
            # the event that says until when (SECONDS from now) and its words at the end. Then as usual. With TEXT, only
            # where the sign-in it was shown holds TEXT (one account of several).
            marker = os.path.join(store, "limit-" + sid)
            secs, _, only = rest.partition(" ")
            try:
                signin = open(os.path.join(os.environ.get("CLAUDE_CONFIG_DIR", ""), ".credentials.json")).read()
            except OSError:
                signin = ""
            if (verb == "limitalways" or not os.path.exists(marker)) and only in signin:
                open(marker, "w").write("x")
                out({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": int(time.time()) + int(secs or "10"),
                     "rateLimitType": "five_hour", "overageStatus": "rejected", "isUsingOverage": False}, "session_id": sid})
                text = "You've hit your limit · resets 3pm"
                say(text)
                out({"type": "result", "subtype": "success", "is_error": True, "result": text, "session_id": sid, "total_cost_usd": 0.0,
                     "num_turns": 1, "duration_ms": 1})
                sys.exit(1)
        elif verb == "ratelimit":
            status, _, overage = rest.partition(" ")
            out({"type": "rate_limit_event", "rate_limit_info": {"status": status, "resetsAt": int(time.time()) + 60,
                 "rateLimitType": "five_hour", "isUsingOverage": overage == "overage"}, "session_id": sid})
        elif verb == "apierror":
            # As Claude Code reports a model server's error: its words first, the server's own last, and then a hint
            # that names the address it was given.
            text = f"API Error: 500 {{\"error\":{{\"message\":\"{'x' * 900} {rest}\"}}}} · check your inference gateway (127.0.0.1:8080)"
            say(text)
            out({"type": "result", "subtype": "success", "is_error": True, "result": text, "session_id": sid, "total_cost_usd": 0.0,
                 "num_turns": 1, "duration_ms": 1})
            sys.exit(1)
        elif verb == "cost":
            turn_cost = float(rest)
        elif verb == "fail":
            sys.stderr.write("stand-in: asked to fail\n"); sys.exit(3)
        else:
            steps -= 1
    if ending is not None:
        last = f"{last}\n\nOUTCOME: {ending}"; say(last)
    # Like the real program, a resumed conversation reports what it has cost since it began (total_cost_usd: 0.001 a
    # turn here, or what `cost` said), and each message that came too late for this answer gets one of its own, after
    # it. A result's `usage` is of its own answer alone: 12 tokens in, 300 out, 500 written to the cache, 2188 read.
    for n in range(len(late) + 1):
        if n:
            state["turns"] += 1
            last = f"next: {late[n - 1]}"; say(last)
        state["cost"] = round(state.get("cost", 0.001 * (state["turns"] - 1)) + (0.001 if n else turn_cost), 6)
        save_state(state)
        out({"type": "result", "subtype": "success", "is_error": False, "result": last, "session_id": sid,
         "total_cost_usd": state["cost"], "queued_turn_count": len(late) - n,
         "usage": {"input_tokens": 12, "cache_creation_input_tokens": 500, "cache_read_input_tokens": 2188, "output_tokens": 300},
         "modelUsage": {"other-small-model": {"contextWindow": 100_000}, MODEL_ID: {"contextWindow": WINDOW}},
         "num_turns": max(steps, 1), "duration_ms": 1})
    if linger:
        time.sleep(linger)
    # Asked afterwards how full the conversation is, it answers as the real program does: against the point where it
    # compacts (COMPACT_WINDOW), not the model's whole window.
    # A message that comes after the answer is the next prompt, answered by this same run, as the real program answers
    # each message of its input in turn (Workroom sends one when it keeps the program ready between turns).
    first = None
    while (asked := read()) is not None:
        if asked.get("type") == "user":
            first = asked
            break
        if asked.get("type") == "control_request" and asked["request"].get("subtype") == "get_context_usage":
            if context.get("silent"):
                continue
            used = usage()
            total = used["input_tokens"] + used["cache_read_input_tokens"] + used["cache_creation_input_tokens"] + used["output_tokens"]
            out({"type": "control_response", "response": {"subtype": "success", "request_id": asked["request_id"], "response": {
                "categories": [], "totalTokens": total, "maxTokens": COMPACT_WINDOW, "rawMaxTokens": COMPACT_WINDOW,
                "percentage": round(100 * total / COMPACT_WINDOW), "model": MODEL_ID, "isAutoCompactEnabled": True,
                "autoCompactThreshold": COMPACT_WINDOW - 33_000, "memoryFiles": [], "mcpTools": [], "agents": []}}})
    if first is None:
        sys.exit(0)
