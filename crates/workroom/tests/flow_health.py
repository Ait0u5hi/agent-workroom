"""The flow check's `health` part, in a Workroom of its own: `flow.py WORKROOM --only health` runs it alone.
What the parts share is in flowlib.py."""
import signal
from flowlib import check, until, Workroom


def health(base, others):
    """`GET /api/health` says whether Workroom can go on with its work, check by check, with 503 when it cannot;
    it is answered to the same callers as the rest of the API."""
    try:
        home = base / "h-health"
        h = Workroom(home, accept=False)
        h.start(); others.append(h)
        # The clock thread's first look has ended: its last part, the day's first backup, is in the record.
        until(lambda: h.entries("workroom.backup"), "the clock thread's first look", 20, 0.2)
        status, v = h.call("GET", "/api/health")
        c = {k: x[0] for k, x in v.get("checks", {}).items()}
        check(status == 200 and set(c) == {"database:responsive", "record:intact", "disk:free", "clock:looked", "consent:accepted", "backup:recent"}
              and c["database:responsive"]["status"] == "pass" and c["record:intact"]["status"] == "pass" and c["record:intact"]["observedValue"] > 0
              and c["clock:looked"]["status"] == "pass" and c["clock:looked"]["observedValue"] < 30 and c["disk:free"]["observedUnit"] == "bytes"
              and v["version"] and v["uptime_s"] >= 0 and v["running_turns"] == 0,
              "the health answer names each check, what it saw and its status", str(v)[:600])
        check(all(x["name"] == k and x["words"] and x["status"] in ("pass", "warn", "fail") for k, x in c.items())
              and all(("output" in x) == (x["status"] != "pass") for x in c.values()),
              "each check is the one item every list of checks gives (name, status, words), with the draft's output where it is not pass", str(c)[:600])
        verified = h.ok("GET", "/api/record/verify")
        item = {k: c["record:intact"][k] for k in ("name", "status", "words")}
        check(verified["check"] == item and "entries" in item["words"],
              "the record's own check gives the record's item in the same words as the health answer", str(verified.get("check")) + str(item))
        check(c["consent:accepted"]["status"] == "warn" and "Before you start" in c["consent:accepted"]["output"] and v["status"] in ("warn", "fail"),
              "while \"Before you start\" is not accepted, it warns that no agent starts", str(c["consent:accepted"]))
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        status, v = h.call("GET", "/api/health")
        worst = max(("pass", "warn", "fail").index(x[0]["status"]) for x in v["checks"].values())
        check(status == 200 and v["checks"]["consent:accepted"][0]["status"] == "pass" and v["status"] == ("pass", "warn", "fail")[worst],
              "accepted, that check passes, and the whole answer is its worst check", str(v)[:400])

        ledger = home / "record" / "ledger.ndjson"
        text = ledger.read_text()
        ledger.write_text(text + '{"seq":999999,"forged":true}\n')
        status, v = h.call("GET", "/api/health")
        check(status == 503 and v["status"] == "fail" and v["checks"]["record:intact"][0]["status"] == "fail"
              and "record verify" in v["checks"]["record:intact"][0]["output"],
              "a record that does not check out makes the answer fail, with 503, and says where to look", str(v)[:400])
        verified = h.ok("GET", "/api/record/verify")
        check(verified["check"]["status"] == "fail" and verified["check"]["words"] == v["checks"]["record:intact"][0]["words"]
              and verified["check"]["fix"] == [verified["command"]],
              "and the record's own check says the same, with the command that names the problems as its fix", str(verified.get("check")))
        ledger.write_text(text)
        status, _ = h.call("GET", "/api/health")
        check(status == 200, "put back, it answers 200 again")

        status, _ = h.call("GET", "/api/health", headers={"Host": "evil.example"})
        check(status == 403, "a request addressed to another host name is refused, as for the rest of the API")
        h.kill(signal.SIGTERM)

        # A look of the clock thread that stops with an error each time (a debug build's test clock file says
        # `fail`: each look stops part way, as a part that panics would) is no look: the check warns, then fails.
        clock_file = base / "health-clock"
        clock_file.write_text("fail")
        hf = Workroom(base / "h-health-fail", {"WORKROOM_TEST_CLOCK_FILE": str(clock_file)}).start(); others.append(hf)
        def clock_now():
            st, v = hf.call("GET", "/api/health")
            return st, v["checks"]["clock:looked"][0]
        st, c = until(lambda: (lambda r: r if r[1]["status"] == "fail" else None)(clock_now()), "the clock check to fail", 20, 0.5)
        check(st == 503 and "failed its last" in c["output"] and c["observedValue"] < 30,
              "a clock thread whose every look stops with an error is reported as failing, with 503, though it began each look moments ago", str(c))
        clock_file.write_text("0")
        st, c = until(lambda: (lambda r: r if r[1]["status"] == "pass" else None)(clock_now()), "the clock check to pass again", 20, 0.5)
        check(c["status"] == "pass", "once a look goes through again, it passes", str(c))
        hf.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the health checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
