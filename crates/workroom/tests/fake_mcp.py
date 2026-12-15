#!/usr/bin/python3
"""A stand-in for an MCP server that is a program, for the tests of this program: JSON-RPC 2.0 on standard input and
output, one message a line (MCP's stdio transport). It answers `initialize`, `tools/list` and `tools/call`, needs no
network and holds no state.

Its tools each take {"text": ...} and answer in words:
  echo TEXT        "echo: TEXT"
  sees PATH        whether PATH is there for this program: "yes" or "no"
  env NAME         the value of a variable, or that it is not set
  args             the words this program was started with
  net HOST PORT    try to reach HOST:PORT through the sandbox's proxy, and say what came back
"""
import json, os, socket, sys

TOOLS = ["echo", "sees", "env", "args", "net"]


def call(name, text):
    if name == "echo":
        return f"echo: {text}"
    if name == "sees":
        return "yes" if os.path.exists(text) else "no"
    if name == "env":
        return os.environ.get(text, "(not set)")
    if name == "args":
        return " ".join(sys.argv[1:])
    if name == "net":
        host, _, port = text.partition(" ")
        try:
            s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
            s.sendall(f"CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n".encode())
            return "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
        except OSError as e:
            return f"no way out: {e}"
    return None


for line in sys.stdin:
    if not line.strip():
        continue
    msg = json.loads(line)
    method, mid = msg.get("method"), msg.get("id")
    if mid is None:
        continue
    if method == "initialize":
        result = {"protocolVersion": msg["params"].get("protocolVersion", "2025-06-18"), "capabilities": {"tools": {}},
                  "serverInfo": {"name": "fake-mcp", "version": "0.1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": t, "description": t, "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}} for t in TOOLS]}
    elif method == "tools/call":
        said = call(msg["params"].get("name"), (msg["params"].get("arguments") or {}).get("text", ""))
        result = {"content": [{"type": "text", "text": said if said is not None else "no such tool"}], "isError": said is None}
    else:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": f"no method {method}"}}) + "\n")
        sys.stdout.flush()
        continue
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": mid, "result": result}) + "\n")
    sys.stdout.flush()
