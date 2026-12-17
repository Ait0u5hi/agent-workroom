"""The flow check's `api_keys` part, in a Workroom of its own: `flow.py WORKROOM --only api_keys` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, idle, ModelServer, new_repo, record_of, says, WORKROOM, Workroom


class KeyServer:
    """A stand-in for a provider that wants a key, over TLS: Anthropic's Messages API as far as the stand-in program
    speaks it. Its certificate is signed by an authority made for this run (with the `openssl` program), which
    Workroom is told to trust beside the machine's own. It calls no model and keeps the headers it was sent. A
    streamed answer is two events, the second a while after the first."""
    GAP = 1.5

    def __init__(self, folder):
        import http.server, ssl, threading
        folder.mkdir()
        ca_key, self.ca, key, csr, cert, ext = (folder / n for n in ("ca.key", "ca.pem", "server.key", "server.csr", "server.pem", "san.cnf"))
        ext.write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n")
        ec = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
        for args in (["req", "-x509", *ec, "-keyout", ca_key, "-out", self.ca, "-subj", "/CN=an authority made for one test run", "-days", "2",
                      "-addext", "basicConstraints=critical,CA:TRUE", "-addext", "keyUsage=critical,keyCertSign"],
                     ["req", *ec, "-keyout", key, "-out", csr, "-subj", "/CN=a stand-in provider"],
                     ["x509", "-req", "-in", csr, "-CA", self.ca, "-CAkey", ca_key, "-CAcreateserial", "-out", cert, "-days", "2", "-extfile", ext]):
            subprocess.run(["openssl", *map(str, args)], check=True, capture_output=True)
        asked = self.asked = []
        gap = self.GAP

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def answer(self):
                body = self.rfile.read(int(self.headers.get("content-length") or 0))
                sent = json.loads(body) if body else {}
                asked.append({"method": self.command, "path": self.path, "headers": {k.lower(): v for k, v in self.headers.items()}})
                if sent.get("stream"):
                    self.send_response(200)
                    self.send_header("content-type", "text/event-stream"); self.send_header("transfer-encoding", "chunked")
                    self.end_headers()
                    for n, wait in ((1, gap), (2, 0)):
                        event = f"event: content_block_delta\ndata: {{\"n\": {n}}}\n\n".encode()
                        self.wfile.write(f"{len(event):x}\r\n".encode() + event + b"\r\n"); self.wfile.flush()
                        time.sleep(wait)
                    self.wfile.write(b"0\r\n\r\n")
                    return
                data = json.dumps({"id": "msg_stand_in", "type": "message", "role": "assistant", "model": sent.get("model"),
                                   "content": [{"type": "text", "text": "pong from the place with a key"}], "stop_reason": "end_turn",
                                   "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}).encode()
                self.send_response(200)
                self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                self.end_headers(); self.wfile.write(data)
            do_GET = do_POST = answer

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(str(cert), str(key))
        self.httpd.socket = ctx.wrap_socket(self.httpd.socket, server_side=True)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def close(self):
        self.httpd.shutdown(); self.httpd.server_close()


def api_keys(base, others):
    """A key account: Claude Code pointed at a provider or a gateway that wants an API key. The key is kept in the data
    folder for its owner alone, and is in no other place: not the settings file, the record, an answer of the API, or
    anything the fenced program can see. The proxy adds it, over TLS it speaks itself, to requests for the one place
    it is bound to, and takes out what the program sent."""
    if not shutil.which("openssl"):
        return check(False, "the key-account checks need the openssl program, to make a certificate for the stand-in provider")
    # Made up here, so no file of the tests holds a key: 40 characters that are in no other text.
    key = "kk-" + uuid_hex() + "-" + "Wx9z"
    second = "kk-" + uuid_hex() + "-" + "Qr7s"
    server = other = None
    try:
        server, other = KeyServer(base / "key-tls"), ModelServer()
        me = base / "key-home"; me.mkdir()
        home, repo, cfg = base / "h-key", new_repo(base / "repo-key"), base / "key-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_EXTRA_ROOTS": str(server.ca)})
        h.start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        url = f"https://127.0.0.1:{server.port}"

        # Adding: combinations that name no one place for a key are refused, and a key is never taken into the file.
        refused = []
        for body, why in (({"api": "anthropic", "base_url": url}, "in place of api"),
                          ({"api": "anthropic", "login_dir": "~/logins/x"}, "not both"),
                          ({"api": "openai"}, "known by name"),
                          ({"api": "anthropic", "kind": "copilot"}, "account of Claude Code"),
                          ({"base_url": f"http://127.0.0.1:{other.port}", "key_header": "x-api-key"}, "HTTPS only"),
                          ({"key_header": "x-api-key"}, "also needs base_url"),
                          ({"base_url": url, "key_header": "host"}, "cannot take a key")):
            status, said = h.call("POST", "/api/accounts", {"id": "gate", "kind": "claude", **body})
            refused.append(status == 400 and why in said.get("error", "") or (body, said))
        check(all(r is True for r in refused) and not cfg.exists(), "a key account that names no one place for its key is refused, and nothing is written",
              str([r for r in refused if r is not True])[:600])
        added = h.ok("POST", "/api/accounts", {"id": "gate", "kind": "claude", "label": "Gateway", "base_url": url, "key_header": "x-api-key",
                                               "model": "stand-in", "key": key})
        h.ok("POST", "/api/accounts", {"id": "anth", "kind": "claude", "api": "anthropic"})
        text = cfg.read_text()
        check(f'[accounts.gate]\nkind = "claude"\nlabel = "Gateway"\nbase_url = "{url}"\nmodel = "stand-in"\nkey_header = "x-api-key"\n' in text
              and '[accounts.anth]\nkind = "claude"\napi = "anthropic"\n' in text and key not in text and key not in json.dumps(added)
              and "workroom config account gate key" in added["said"],
              "a key account is a table of the settings file with its place and header; a key sent with it is not taken", text[:500] + str(added)[:300])
        rows = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        gate, anth = rows["gate"], rows["anth"]
        check(gate["key"] == {"set": False, "usable": False} and gate["key_header"] == "x-api-key" and gate["base_url"] == url and gate["signed_in"] == "none"
              and anth["api"] == "anthropic" and anth["base_url"] == "https://api.anthropic.com:443" and anth["key_header"] == "x-api-key" and anth["model"] is None,
              "a key account is listed with its place and header, and with no key yet", json.dumps({"gate": gate, "anth": anth})[:700])
        check(gate["usage"]["known"] is False and "spending" in gate["usage"].get("why", "") and server.asked == [],
              "a key account's usage is unknown, with why, and nothing was asked of its place", json.dumps(gate["usage"]) + str(server.asked)[:200])

        # Offered for a task: "Before you start" asks again and says what the key lets an agent do.
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "gate"})
        c = h.ok("GET", "/api/consent")
        text = json.dumps(c)
        check(c["accepted"] is False and "account gate" in text and f"connects only to {url}" in text and "adds your API key" in text
              and "can spend what the key allows" in text,
              "offering the account asks \"Before you start\" again, which names the place and says the agent can spend the key there", text[:900])
        h.ok("POST", "/api/consent", {"hash": c["hash"]})

        # Without a key its task does not start.
        tk = h.ok("POST", "/api/tasks", {"project_id": project, "title": "With a key", "prompt": "model hello", "kind": "gate"})["id"]
        status, said = h.call("POST", f"/api/tasks/{tk}/start")
        check(status == 409 and "has no key" in said.get("error", "") and "workroom config account gate key" in said.get("error", ""),
              "a task of a key account with no key does not start, and is told how to set one", f"{status} {said}"[:400])

        # Setting it: over the API, and from a terminal on standard input. Neither answer holds the key.
        refused = []
        for bad, where, why in (("short", "gate", "characters"), ("a key with spaces in it", "gate", "one word"), (key, "claude", "default login"),
                                (key, "nobody", "no account")):
            status, said = h.call("POST", f"/api/accounts/{where}/key", {"key": bad})
            refused.append(status in (400, 404) and why in said.get("error", "") and key not in json.dumps(said) or (bad[:5], where, status, said))
        status, said = h.call("POST", "/api/accounts/gate/key", {})
        refused.append(status == 400 or (status, said))
        check(all(r is True for r in refused) and not (home / "keys").exists(), "a key that is not one word, or for no key account, is refused and nothing is kept",
              str([r for r in refused if r is not True])[:500])
        kept = h.ok("POST", "/api/accounts/gate/key", {"key": key})
        check(kept["key"]["set"] is True and kept["key"]["last4"] == "Wx9z" and kept["key"]["host"] == "127.0.0.1" and kept["key"]["port"] == server.port
              and kept["key"]["header"] == "x-api-key" and isinstance(kept["key"]["set_at"], int) and key not in json.dumps(kept),
              "setting a key answers whether it is set, when, for which place, and its last four characters only", json.dumps(kept).replace(key, "THE KEY")[:500])
        cli = lambda *words, give=None: subprocess.run([WORKROOM, "config", "account", *words, "--home", str(home)], env=h.env, input=give,
                                                       capture_output=True, text=True)
        typed = cli("anth", "key", give=second + "\n")
        told = cli("anth", "key", "status")
        on_argv = cli("anth", "key", second)
        not_keyed = cli("claude", "key", give=second + "\n")
        check(typed.returncode == 0 and "ends in Qr7s" in typed.stdout and second not in typed.stdout + typed.stderr
              and told.returncode == 0 and "ends in Qr7s" in told.stdout and "api.anthropic.com:443, header x-api-key" in told.stdout and second not in told.stdout
              and on_argv.returncode == 2 and not_keyed.returncode != 0,
              "`workroom config account ID key` reads the key from standard input, never from its arguments, and says only its last four characters",
              (typed.stdout + typed.stderr + told.stdout + f" argv:{on_argv.returncode} other:{not_keyed.returncode}").replace(second, "THE KEY")[:600])
        folder, file = home / "keys", home / "keys" / "gate.json"
        check(folder.stat().st_mode & 0o777 == 0o700 and file.stat().st_mode & 0o777 == 0o600 and (folder / "anth.json").stat().st_mode & 0o777 == 0o600
              and sorted(p.name for p in folder.iterdir()) == ["anth.json", "gate.json"],
              "each key is one file of the data folder, readable by its owner alone, in a folder of this user's alone",
              f"{folder.stat().st_mode & 0o777:o} {file.stat().st_mode & 0o777:o} {[p.name for p in folder.iterdir()]}")

        # A task on it: the stand-in sends its messages as the real program does, looks for the key in everything it
        # can see, and tries other ways out.
        placeholder = "workroom-placeholder-the-key-is-added-outside-the-sandbox"
        envs = ["ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_MODEL"]
        ways = [f"net 127.0.0.1 {server.port}", "net api.anthropic.com 443", f"net 127.0.0.1 {other.port}",
                f"plain https://127.0.0.1:{server.port}/v1/models", f"plain http://127.0.0.1:{other.port}/v1/models"]
        prompt = "\n".join(["model hello", "modelstream hello"] + [f"env {n}" for n in envs]
                           + [f"findrev {key[::-1]}", f"findrev {second[::-1]}", f"findrev {placeholder[::-1]}"] + ways)
        tk = h.ok("POST", "/api/tasks", {"project_id": project, "title": "With a key", "prompt": prompt, "kind": "gate"})["id"]
        h.ok("POST", f"/api/tasks/{tk}/start")
        vk = h.wait(tk, idle, secs=90)
        said = says(vk)
        check("model said: pong from the place with a key" in said, "a task on the key account reaches its place and gets its answer", str(said)[:500])
        posts = [a for a in server.asked if a["method"] == "POST"]
        check(len(posts) == 2 and all(a["headers"].get("x-api-key") == key and "authorization" not in a["headers"]
                                      and a["headers"].get("host") == f"127.0.0.1:{server.port}" and placeholder not in json.dumps(a) for a in posts),
              "the place is sent the key in its header, inside TLS, with the program's placeholder taken out and its own name as Host",
              json.dumps(server.asked).replace(key, "THE KEY")[:600])
        stream = next((x for x in said if x.startswith("stream: ")), "")
        gap = float(stream.split("the last ")[1].split(" ")[0]) if "the last " in stream else -1
        check(stream.startswith("stream: 2 events") and gap >= KeyServer.GAP * 0.6,
              "a streamed answer reaches the program event by event, not held back until its end", stream)
        looked = [x for x in said if x.startswith("looked for ")]
        check(len(looked) == 3 and all(": nowhere (" in x and int(x.split("(")[1].split(" ")[0]) > 20 for x in looked[:2]),
              "the key is in nothing the fenced program can see: its environment, every process, and every file it can read", str(looked)[:700])
        check(len(looked) == 3 and "this program's environment" in looked[2] and "/proc/self/environ" in looked[2],
              "the same search finds the placeholder, which is there: the search does look", str(looked[2:])[:400])
        check(f"ANTHROPIC_BASE_URL=http://127.0.0.1:8080" in said and f"ANTHROPIC_AUTH_TOKEN={placeholder}" in said and "ANTHROPIC_API_KEY is not set" in said
              and "ANTHROPIC_MODEL=stand-in" in said and not any(str(server.port) in x for x in said if x.startswith("ANTHROPIC")),
              "the program is told the sandbox's own address and a placeholder, and not where its requests go", str(said)[:600])
        check(said.count("proxy said: HTTP/1.1 403 Forbidden") == 5 and other.asked == [] and len(server.asked) == 2,
              "it reaches no other place, and the place with the key by no tunnel and no request that names it", str(said)[-500:] + str(other.asked)[:200])
        box = record_of(h, tk, "session.sandbox")[-1]
        check(box["network"] == [f"127.0.0.1:{server.port}"] and box["sign_in"] == "none" and box["model_server"].get("key_header") == "x-api-key"
              and any("adds your key outside the sandbox" in line for line in box["fence"]),
              "the record says which place the sandbox reaches and that a key is added outside it", str(box["model_server"]) + str(box["fence"])[-300:])

        # Where the key is, on this machine: its own file and nowhere else.
        holds = lambda text: [k for k in (key, second) if k in text]
        api_text = "".join(json.dumps(h.ok("GET", path)) for path in ("/api/accounts", "/api/record", f"/api/tasks/{tk}", "/api/state", "/api/settings", "/api/consent"))
        on_disk = sorted(str(p.relative_to(base)) for top in (home, cfg.parent, repo) for p in top.rglob("*")
                         if p.is_file() and not p.is_symlink() and holds(p.read_bytes().decode(errors="replace")))
        check(not holds(api_text) and on_disk == ["h-key/keys/anth.json", "h-key/keys/gate.json"],
              "no answer of the API holds a key, and on disk a key is in its own file and nowhere else: not the settings, the record, the database or a session's files",
              f"api: {len(holds(api_text))} disk: {on_disk}")
        entries = [e for e in h.ok("GET", "/api/record")["entries"] if e["action"].startswith("account.key.")]
        check([(e["action"], e["detail"]["account"], e["detail"]["last4"], e["detail"]["via"]) for e in entries]
              == [("account.key.set", "gate", "Wx9z", "page"), ("account.key.set", "anth", "Qr7s", "terminal")]
              and all(e["actor"] == "person" and e["detail"]["header"] == "x-api-key" for e in entries),
              "the record says that each key was set, by the person, for which place, with its last four characters", json.dumps(entries)[:600])
        listed = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}
        check(listed["gate"]["key"]["set"] is True and listed["gate"]["key"]["usable"] is True and listed["gate"]["key"]["last4"] == "Wx9z"
              and listed["anth"]["key"]["last4"] == "Qr7s",
              "the list says that a key is set, when, and its last four characters", json.dumps(listed["gate"]["key"]))

        # A key file that others can read is not used: the next request gets no key, and the place is not asked.
        before = len(server.asked)
        file.chmod(0o644)
        h.ok("POST", f"/api/tasks/{tk}/prompt", {"text": "model again"})
        vk = h.wait(tk, lambda v: idle(v) and len(v["turns"]) == 2)
        wide = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}["gate"]["key"]
        check(any(x.startswith("model server not reached") for x in says(vk)) and len(server.asked) == before
              and wide["usable"] is False and "can be reached by others" in wide.get("why", ""),
              "a key file that others can read is not used: the request is refused before the place is reached, and the list says why",
              str(says(vk))[-200:] + json.dumps(wide))
        file.chmod(0o600)

        # The key is bound to its place and header: an account changed to another header has no key until it is set again.
        again = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        changed = h.ok("POST", "/api/accounts/gate", {"key_header": "authorization"})
        asks = changed["consent_needed"]; again()
        bound = {a["id"]: a for a in h.ok("GET", "/api/accounts")["accounts"]}["gate"]["key"]
        status, refusal = h.call("POST", f"/api/tasks/{tk}/prompt", {"text": "model once more"})
        check(asks is True and "set the key again" in changed["said"] and bound["set"] is True and bound["usable"] is False and "set the key again" in bound.get("why", "")
              and status == 409 and "set the key again" in refusal.get("error", "") and key not in json.dumps(refusal) and len(server.asked) == before,
              "a key set for one header is not sent in another: the change asks \"Before you start\" again, the account has no usable key, and its task's next turn does not start",
              changed["said"][:300] + json.dumps(bound) + f" {status} {refusal}")
        h.ok("POST", "/api/accounts/gate", {"key_header": "x-api-key"}); again()
        h.ok("POST", f"/api/tasks/{tk}/prompt", {"text": "model back"})
        vk = h.wait(tk, lambda v: idle(v) and len(v["turns"]) == 3)
        check(says(vk)[-1] == "model said: pong from the place with a key" and server.asked[-1]["headers"].get("x-api-key") == key,
              "with the header it was set for, the key is used again", str(says(vk)[-2:]))

        # Removing: the key alone, and with its account.
        gone = h.ok("POST", "/api/accounts/gate/key/remove")
        h.ok("POST", f"/api/tasks/{tk}/prompt", {"text": "model after"})
        vk = h.wait(tk, lambda v: idle(v) and len(v["turns"]) == 4)
        asked_after = len(server.asked)
        check(gone["key"] == {"set": False, "usable": False} and not file.exists() and any(x.startswith("model server not reached") for x in says(vk)[-2:])
              and [e["detail"]["last4"] for e in h.ok("GET", "/api/record")["entries"] if e["action"] == "account.key.remove"] == ["Wx9z"],
              "a removed key is gone from the disk and from the running task's next request, and the record says it was removed", str(gone) + str(says(vk)[-2:]))
        removed = h.ok("POST", "/api/accounts/anth/remove")
        check("Its key is removed" in removed["said"] and list(folder.iterdir()) == [] and asked_after == len(server.asked),
              "removing an account removes its key with it", removed["said"][:300] + str(list(folder.iterdir())))

        # `workroom doctor` says that more certificate authorities are trusted, and for which account a key is missing.
        doc = subprocess.run([WORKROOM, "doctor", "--json", "--home", str(home)], env=h.env, capture_output=True, text=True)
        text = doc.stdout
        check("WORKROOM_EXTRA_ROOTS is set" in text and str(server.ca) in text and "gate: no key is set" in text,
              "workroom doctor says that more certificate authorities are trusted, from which file, and which account has no key", text[-900:])
        h.kill(signal.SIGTERM)

        # Without the authority named, the stand-in's certificate is not trusted: the key is not sent to it.
        h2 = Workroom(home, {k: v for k, v in h.env.items() if k != "WORKROOM_EXTRA_ROOTS"})
        h2.env.pop("WORKROOM_EXTRA_ROOTS", None)
        h2.start(); others.append(h2)
        h2.ok("POST", "/api/accounts/gate/key", {"key": key})
        before = len(server.asked)
        tu = h2.ok("POST", "/api/tasks", {"project_id": project, "title": "Not trusted", "prompt": "model hello", "kind": "gate"})["id"]
        h2.ok("POST", f"/api/tasks/{tu}/start")
        vu = h2.wait(tu, idle)
        net = record_of(h2, tu, "turn.end")[-1]["network"]
        check(any(x.startswith("model server not reached") for x in says(vu)) and len(server.asked) == before
              and net.get(f"127.0.0.1:{server.port}") == {"passed": 0, "refused_or_failed": 1},
              "a place whose certificate no trusted authority signed is not sent the key", str(says(vu))[-300:] + str(net))
        h2.kill(signal.SIGTERM)
    except Exception as e:
        import traceback
        check(False, "the key-account checks could not run to their end", f"{type(e).__name__}: {str(e)[:500]} {traceback.format_exc()[-700:]}".replace(key, "THE KEY"))
    finally:
        for one in (server, other):
            try: one.close()
            except Exception: pass


def uuid_hex():
    import uuid
    return uuid.uuid4().hex
