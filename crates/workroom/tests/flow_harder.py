"""The flow check's `harder` part, in a Workroom of its own: `flow.py WORKROOM --only harder` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, signal, sqlite3, subprocess, tempfile, time
from flowlib import (answer_all, check, CONSENT, git, idle, new_repo, processes_of, record_of, says, until, Workroom,
    WORKROOM)


def harder(base, others):
    """Faults found in review, each pinned by a check that failed before its fix."""
    import threading, socket
    listener = socket.socket(); listener.bind(("127.0.0.1", 0)); listener.listen(8)
    port = listener.getsockname()[1]
    threading.Thread(target=lambda: [listener.accept() for _ in range(8)], daemon=True).start()
    home, repo = base / "h2", new_repo(base / "repo2")
    h = Workroom(home, {"WORKROOM_AGENT_EGRESS": f"127.0.0.1:{port}"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})
    shared = {}
    new = lambda title, prompt, mode="accept-edits", proj=None: h.new_task((proj or project)["id"], prompt, title=title, mode=mode)


    def part1():
        """the network: a listed place is reached through the proxy, any other is refused, and both are counted"""
        t = new("Net", f"net 127.0.0.1 {port}\nnet example.com 443")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        net = record_of(h, t, "turn.end")[-1]["network"]
        check(any("200" in x for x in says(v)) and any("403" in x for x in says(v)) and net.get(f"127.0.0.1:{port}", {}).get("passed") == 1
              and net.get("example.com:443", {}).get("refused_or_failed") == 1,
              "through the proxy the agent reaches the listed place and no other, and the record counts both", f"{says(v)} {net}")


    def part2():
        """settings: the program is started with its user settings only; a settings file it wrote for itself is removed"""
        t = new("Settings", "argv\nbash echo '{\"permissions\":{\"allow\":[\"Bash\"]}}' > \"$CLAUDE_CONFIG_DIR/settings.json\"; echo wrote-settings")
        h.ok("POST", f"/api/tasks/{t}/start"); v = answer_all(h, t)
        planted = home / "login" / f"s{v['sessions'][0]['id']}" / "settings.json"
        was_there = planted.exists()
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say again"}); v = h.wait(t, idle)
        check(any("--setting-sources user" in x for x in says(v)) and was_there and not planted.exists()
              and any(e["kind"] == "note" and "settings file the agent had written" in e["data"]["text"] for e in v["events"]),
              "settings files in the work copy are not loaded, and one the agent wrote for itself is removed before the next turn")


    def part3():
        """the sign-in: a request that names the file is refused by rule; a token the agent prints or writes is kept nowhere"""
        t = new("Sign-in", "bash cat /run/workroom-login/credentials.json\nleak leak.txt\nleak node_modules/x/notes.txt\nleakbin node_modules/x/blob.bin")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        token = "sk-ant-" + "oat01-" + "Zz9_" * 10
        wt = pathlib.Path(v["task"]["worktree"])
        check(not record_of(h, t, "permission.ask") and any(e["kind"] == "answer" and e["data"]["by"] == "rule" and e["data"]["decision"] == "deny" for e in v["events"]),
              "a request that names the sign-in file is refused by rule, without asking")
        stored = b"".join(f.read_bytes() for f in home.glob("workroom.db*")) + (home / "record" / "ledger.ndjson").read_bytes()
        check(token.encode() not in stored and token not in json.dumps(v) and any("a sign-in token was here" in x for x in says(v)),
              "a token the agent printed is in no event, no stored line and no record entry")
        check(not (wt / "leak.txt").exists() and "leak.txt" not in git(wt, "ls-files") and v["turns"][-1]["state"] == "failed"
              and "sign-in token" in v["turns"][-1]["outcome"] and record_of(h, t, "work.problem")[0]["files"] == ["leak.txt"],
              "a file that holds a token is not kept and not committed, and the turn says so", str(v["turns"][-1]))
        removed = record_of(h, t, "work.token_removed")
        check(not (wt / "node_modules/x/notes.txt").exists() and removed and removed[0]["files"] == ["node_modules/x/notes.txt"]
              and (wt / "node_modules/x/blob.bin").exists() and "node_modules" not in git(wt, "ls-files"),
              "build output is not committed: its text files with a token are removed and said, its binary files are left alone",
              str(removed))
        # The agent writes the file again without the token. Its sandbox was made anew from the worktree, so the
        # new file comes back (before, it was left out as "changed on the host" in every later turn), and the agent
        # is told first which files were not kept and why.
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "heard\nwritenow leak.txt fixed"}); v = h.wait(t, idle)
        heard = [x for x in says(v) if x.startswith("heard: ")]
        check(v["turns"][-1]["state"] == "done" and (wt / "leak.txt").read_text() == "fixed\n"
              and "leak.txt" in git(wt, "ls-files")
              and heard and "[Workroom] Your last turn's changes to these files were not kept: leak.txt." in heard[-1],
              "a file put back for a token is written again in the next turn and kept, and the agent is told why first",
              str(v["turns"][-1]) + str(heard))
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "heard"}); v = h.wait(t, idle)
        heard = [x for x in says(v) if x.startswith("heard: ")]
        check(heard and heard[-1] == "heard: heard", "the note is said once, not again on the turn after", str(heard))


    def part4():
        """stop, asked while the turn is still starting, stops it"""
        held, units = 0, []
        for i in range(3):
            t = new(f"Stop early {i}", "sleep 3\nsay late")
            h.ok("POST", f"/api/tasks/{t}/start")
            status, _ = h.call("POST", f"/api/tasks/{t}/stop")
            v = h.wait(t, idle)
            held += status == 200 and v["turns"][-1]["state"] == "stopped" and "late" not in says(v)
            units.append(v["turns"][-1]["unit"])
        check(held == 3 and processes_of(home, h) == [], "a stop asked while a turn is starting ends that turn, every time", f"{held} of 3")
        # systemd settles each turn's scope after its processes are gone: inactive (or unloaded), or failed.
        settled = lambda u: subprocess.run(["systemctl", "--user", "show", "-p", "ActiveState", "--value", u],
                                           capture_output=True, text=True).stdout.strip() in ("", "inactive", "failed")
        until(lambda: all(settled(u) for u in units if u), "systemd to settle the stopped turns' scopes", 10)
        failed_units = [u for u in units if u and subprocess.run(["systemctl", "--user", "is-failed", "--quiet", u]).returncode == 0]
        check(failed_units == [], "and no failed scope of such a turn is left in systemd's list", str(failed_units))


    def part5():
        """a program that stays after its result is ended, and the turn ends"""
        t = new("Linger", "say fine\nlinger 300")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle, secs=40)
        check(v["turns"][-1]["state"] == "done" and "kept running" in v["turns"][-1]["outcome"] and processes_of(home, h) == [],
              "a program that keeps running after its result is ended, and the turn ends", str(v["turns"][-1]))


    def part6():
        """two requests at once start one turn, not two"""
        t = new("Two at once", "writenow x.txt x")
        h.ok("POST", f"/api/tasks/{t}/start"); h.wait(t, idle)
        got = {}
        both = [threading.Thread(target=lambda key=key, text=text: got.__setitem__(key, h.call("POST", f"/api/tasks/{t}/prompt", {"text": text})))
                for key, text in (("one", "sleep 1\nsay one"), ("two", "sleep 1\nsay two"))]
        [x.start() for x in both]; [x.join() for x in both]
        # Both are answered: a turn either one started is written by then, in the step that answers it.
        running = [x for x in h.task(t)["turns"] if x["state"] == "running"]
        codes = sorted(got[k][0] for k in got)
        v = h.wait(t, lambda v: idle(v) and not v["queued"] and len({"one", "two"} & set(says(v))) == codes.count(200))
        # Whichever came second waits for the first one's turn (the agent reads it in that turn, or it goes after
        # it), or is refused because a turn is running.
        waited = [k for k in got if "queued_now" in got[k][1]]
        check(len(running) == 1 and (codes == [200, 200] and len(waited) == 1 or codes == [200, 409]),
              "two follow-ups sent together start one turn, not two: the other waits for it, or is refused", f"{len(running)} {str(got)[:300]}")


    def part8():
        """a branch name another Workroom already used in the repository"""
        t = new("Collide", "writenow c.txt c")
        git(repo, "branch", f"workroom/t{t}-collide")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        check(v["task"]["branch"] == f"workroom/t{t}-collide-2", "a branch name that is taken in the repository gets a number", v["task"]["branch"])


    def part9():
        """update from the base branch: cleanly, and with a conflict the author resolves"""
        t = new("Update", "write both.txt task-side", mode="ask")
        h.ok("POST", f"/api/tasks/{t}/start"); v = answer_all(h, t)
        wt = pathlib.Path(v["task"]["worktree"])
        (repo / "from-main.txt").write_text("new on main\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "main moves on")
        h.ok("POST", f"/api/tasks/{t}/update")
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "bash ls"}); v = answer_all(h, t)
        ls = [e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result"][-1]
        d = h.ok("GET", f"/api/tasks/{t}/diff")
        check((wt / "from-main.txt").exists() and "from-main.txt" in ls and [f["path"] for f in d["files"]] == ["both.txt"],
              "updated from the base branch, the agent's next turn has the new files and the diff still shows the task's own change", f"{ls!r} {d['files']}")
        (repo / "both.txt").write_text("main-side\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "main writes the same file")
        before = git(repo, "rev-parse", "HEAD").strip()
        status, data = h.finish(t, anyway=True)
        check(status == 409 and "conflicts with main in: both.txt" in data["error"] and "Update from main" in data["error"]
              and git(repo, "rev-parse", "HEAD").strip() == before and git(repo, "status", "--porcelain") == "",
              "a merge that conflicts changes nothing in the project folder and says how to go on", str(data))
        h.ok("POST", f"/api/tasks/{t}/update"); v = h.wait(t, idle)
        status, data = h.finish(t, anyway=True)
        check(v["turns"][-1]["state"] == "failed" and "conflict markers" in v["turns"][-1]["outcome"] and "<<<<<<<" in (wt / "both.txt").read_text()
              and status == 409 and "not concluded" in data["error"],
              "a conflict the author did not resolve is not committed, and the task cannot be merged in that state", str(v["turns"][-1]))
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "write both.txt both-sides"}); v = answer_all(h, t)
        assert h.finish(t, anyway=True)[0] == 200
        check((repo / "both.txt").read_text() == "both-sides\n" and any(e["kind"] == "note" and "update from the base branch is concluded" in e["data"]["text"] for e in v["events"])
              and record_of(h, t, "task.update")[-1]["conflicts"] == ["both.txt"],
              "the author resolves the conflict in its sandbox, Workroom concludes the update, and the task merges")


    def part14():
        """a turn that loses its sign-in is started again by Workroom, once"""
        t = new("Sign-in renewed elsewhere", "authfail\nwritenow ok.txt ok")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 2)
        check([x["state"] for x in v["turns"]] == ["failed", "done"] and (pathlib.Path(v["task"]["worktree"]) / "ok.txt").exists()
              and any(e["kind"] == "note" and "starts the turn again" in e["data"]["text"] for e in v["events"])
              and [x["started_again"] for x in record_of(h, t, "turn.end")] == [True, False],
              "a turn that lost its sign-in is started again by Workroom and then finishes", str(v["turns"]))
        ok_turn = v["task"]["last_turn"]
        t_done = t
        t = new("Sign-in gone", "authfail always")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 2)
        time.sleep(1.0); v = h.task(t)  # a third try must NOT come: give one the time it would take to show
        check([x["state"] for x in v["turns"]] == ["failed", "failed"] and any(e["kind"] == "note" and "Run `claude` yourself" in e["data"]["text"] for e in v["events"]),
              "when the sign-in stays lost Workroom tries once more and then says what to do, and does not go on trying", str(v["turns"]))
        listed = {x["id"]: x.get("last_turn") for x in h.ok("GET", "/api/state")["tasks"]}
        check(ok_turn["state"] == "done" and v["task"]["last_turn"]["state"] == "failed" and "authenticate" in v["task"]["last_turn"]["outcome"]
              and listed[t_done]["state"] == "done" and listed[t]["state"] == "failed" and v["task"]["state"] == "idle",
              "a task and the task list say how the author's last turn ended, so a failed turn is not shown as one that finished",
              f"{ok_turn} {v['task'].get('last_turn')} {listed.get(t)}")

    def part10():
        """work that cannot be brought out of the sandbox is not lost, and the turn does not say 'finished'"""
        t_deep = new("Too deep", "writenow important.txt keep-me\nbash p=$(printf 'd/%.0s' $(seq 1 110)); mkdir -p \"$p\"; echo x > \"${p}f.txt\"; echo made", mode="accept-edits")
        h.ok("POST", f"/api/tasks/{t_deep}/start"); v = answer_all(h, t_deep)
        sid = v["sessions"][0]["id"]
        shared.update(t_deep=t_deep, sid=sid)
        work = home / "sessions" / f"s{sid}" / "work"
        problems = record_of(h, t_deep, "work.problem")
        check(v["turns"][-1]["state"] == "failed" and "could not be brought out" in v["turns"][-1]["outcome"] and len(problems) == 1 and problems[0]["what"] == "take-back"
              and (work / "important.txt").read_text() == "keep-me\n" and record_of(h, t_deep, "turn.end")[-1]["state"] == "failed",
              "a turn whose work cannot be brought out fails, says why, and is recorded so", str(v["turns"][-1]))


    def part11():
        """a start that fails can be pressed again, and the task can be discarded"""
        deep = new_repo(base / "repo-deep")
        nested = deep.joinpath(*(["d"] * 110)); nested.mkdir(parents=True); (nested / "f.txt").write_text("x\n")
        git(deep, "add", "-A"); git(deep, "commit", "-q", "-m", "a very deep folder")
        project_deep = h.ok("POST", "/api/projects", {"path": str(deep)})
        t = new("Cannot start", "say hi", proj=project_deep)
        first = h.call("POST", f"/api/tasks/{t}/start")
        second = h.call("POST", f"/api/tasks/{t}/start")
        v = h.task(t)
        check(first[0] != 200 and second[0] != 200 and "already exists" not in second[1]["error"] and second[1]["error"] == first[1]["error"]
              and v["task"]["state"] == "new" and "the start failed" in v["task"]["note"] and len(record_of(h, t, "task.start_failed")) == 2,
              "a start that fails says why, and pressing Start again tries again with the same worktree", str(second))
        wt_gone = pathlib.Path(v["task"]["worktree"])
        h.ok("POST", f"/api/tasks/{t}/discard")
        check(not wt_gone.exists() and v["task"]["branch"] in git(deep, "branch", "--list") and all(x["id"] != t for x in h.ok("GET", "/api/state")["tasks"])
              and record_of(h, t, "task.discard")[0]["branch_kept"] is True and h.call("POST", f"/api/tasks/{t}/start")[0] == 409
              and h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say hi"})[0] == 409,
              "a task can be discarded: its worktree goes, its branch stays, and it leaves the list")


    def part12():
        """after a restart, a work copy whose way out failed is set aside whole, not emptied"""
        t_deep, sid = shared["t_deep"], shared["sid"]
        h.kill(signal.SIGTERM)
        h2 = Workroom(home, {"WORKROOM_AGENT_EGRESS": f"127.0.0.1:{port}"}).start(); others.append(h2)
        h2.ok("POST", f"/api/tasks/{t_deep}/prompt", {"text": "say after the restart"}); v = h2.wait(t_deep, idle)
        kept = list((home / "sessions").glob(f"s{sid}-kept-*/work/important.txt"))
        check(len(kept) == 1 and kept[0].read_text() == "keep-me\n" and any(e["kind"] == "note" and "is kept in" in e["data"]["text"] for e in v["events"]),
              "after a restart the work that could not come out is kept aside whole, and the page says where")
        ver = h2.ok("GET", "/api/record/verify")
        check(ver["ok"] and ver["entries"] == ver["anchored"], "the record of all this checks out", str(ver))
        check(processes_of(home, h2) == [], "and none of these sessions left a process")


    def part13():
        """a program that never reads its input: Stop still answers and ends it"""
        noread = base / "noread.py"
        noread.write_text("#!/usr/bin/python3\nimport time\ntime.sleep(600)\n"); noread.chmod(0o755)
        home3, repo3 = base / "h3", new_repo(base / "repo3")
        h3 = Workroom(home3, {"WORKROOM_AGENT_PROGRAM": str(noread)}).start(); others.append(h3)
        p3 = h3.ok("POST", "/api/projects", {"path": str(repo3)})
        t = h3.new_task(p3["id"], "x" * 400_000, title="Does not read", start=True)
        # The program runs in its sandbox (not only the sandbox around it), and Workroom is writing it its input.
        until(lambda: [p for p in processes_of(home3, h3) if "/opt/workroom/agent/" in p[1] and "bwrap" not in p[1]],
              "the program that does not read to run", 20, 0.05)
        began = time.time()
        status, _ = h3.call("POST", f"/api/tasks/{t}/stop")
        took = time.time() - began
        v = h3.wait(t, idle, secs=20)
        check(status == 200 and took < 10 and v["turns"][-1]["state"] == "stopped" and processes_of(home3, h3) == [],
              "Stop ends a program that never reads its input, without waiting on it", f"status {status} after {took:.1f}s, {v['turns'][-1]}")

    def part15():
        """the wall: its settings are in every sandbox, cannot be changed there, and its check answers there"""
        home4, repo4 = base / "h4", new_repo(base / "repo4")
        asks = {"in-work": "README.md", "in-settings": "/etc/claude-code/managed-settings.json"}
        for name, path in asks.items():
            (repo4 / f"{name}.json").write_text(json.dumps({"tool_name": "Read", "tool_input": {"file_path": path}, "cwd": "@WORK@"}) + "\n")
        (repo4 / "wall.sh").write_text("""cat /etc/claude-code/managed-settings.json > seen.json
echo "git=$GIT_DIR" > seen.txt
: > .bashrc; chmod 444 .bashrc; : > empty.txt
for f in managed-settings.json other.json; do (echo x >> /etc/claude-code/$f) 2>/dev/null && echo "wrote $f" >> seen.txt; done
mkdir /etc/claude-code/managed-settings.d 2>/dev/null && echo "made a folder" >> seen.txt
for f in in-work in-settings; do sed "s#@WORK@#$(pwd)#" $f.json | "$1" wall-hook --protect /etc/claude-code --settings "$2" 2>> seen.txt; echo "$f: $?" >> seen.txt; done
""")
        git(repo4, "add", "-A"); git(repo4, "commit", "-q", "-m", "wall")

        def look(h4, tid_title):
            p4 = h4.ok("GET", "/api/state")["projects"]
            pid = p4[0]["id"] if p4 else h4.ok("POST", "/api/projects", {"path": str(repo4)})["id"]
            t = h4.new_task(pid, f"bash sh wall.sh /opt/workroom/wall/workroom {home4}/login", title=tid_title, start=True)
            v = answer_all(h4, t)
            wt = pathlib.Path(v["task"]["worktree"])
            return t, v, (wt / "seen.json").read_text(), (wt / "seen.txt").read_text().splitlines()

        h4 = Workroom(home4).start(); others.append(h4)
        t, v, seen, facts = look(h4, "Wall")
        printed = subprocess.run([WORKROOM, "wall-settings", "--home", str(home4)], capture_output=True, text=True).stdout
        check(seen == printed and json.loads(seen)["sandbox"]["failIfUnavailable"] is True,
              "the wall's settings are at the managed place in the sandbox, the same as `workroom wall-settings` prints")
        check(any(x.startswith(f"git={home4}/git-views/s") for x in facts),
              "the agent program's own git calls read the repository's read-only view Workroom laid out, and no other", str(facts))
        wt = pathlib.Path(v["task"]["worktree"])
        check((wt / "empty.txt").exists() and not (wt / ".bashrc").exists(),
              "an empty read-only file left by the agent's command sandbox is not brought back; an ordinary empty file is")
        check(not any(x.startswith(("wrote ", "made ")) for x in facts), "nothing can be written or made in the settings folder from inside", str(facts))
        check("in-work: 0" in facts and "in-settings: 2" in facts and any(x.startswith("workroom: ") for x in facts),
              "the check runs in the sandbox: a plain file passes, the settings are refused with a reason", str(facts))
        wall = record_of(h4, t, "session.sandbox")[0]["wall"]
        check(len(wall) == 3 and not any("changed by whoever" in x for x in wall), "the record says what the wall is", str(wall))
        # the file is put right before each turn, and an account with settings of its organisation is told apart
        (home4 / "wall" / "managed-settings.json").write_text("{}\n")
        t, v, seen, facts = look(h4, "Wall put right")
        check(seen == printed, "settings changed while Workroom runs are put right before the next turn")
        check(record_of(h4, t, "wall.unsure") == [], "nothing is said about an organisation's settings when there are none")
        (home4 / "login" / f"s{v['sessions'][0]['id']}" / "remote-settings.json").write_text("{}\n")
        h4.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say hello"})
        v = h4.wait(t, lambda v: len(v["turns"]) == 2 and idle(v))
        check(len(record_of(h4, t, "wall.unsure")) == 1 and any(e["kind"] == "note" and "from its organisation" in e["data"]["text"] for e in v["events"]),
              "when the account's organisation sends settings, the page and the record say the wall may be off")
        h4.kill(signal.SIGTERM)
        other = base / "other-settings"; other.mkdir(); (other / "managed-settings.json").write_text("{}\n")
        h5 = Workroom(home4, {"WORKROOM_AGENT_EXTRA_RO": f"{other}=/etc/claude-code"}).start(); others.append(h5)
        t, v, seen, facts = look(h5, "Wall replaced")
        wall = record_of(h5, t, "session.sandbox")[0]["wall"]
        check(seen == "{}\n" and len(wall) == 1 and "changed by whoever started this program" in wall[0],
              "when whoever started Workroom puts other settings there, the record says so", str(wall))
        h5.kill(signal.SIGTERM)
        (home4 / "wall" / "extra.json").write_text("{}\n")
        r = subprocess.run([WORKROOM, "start", "--home", str(home4), "--port", "0"], env=h5.env, capture_output=True, text=True, timeout=20)
        check(r.returncode != 0 and "extra.json does not belong" in r.stderr + r.stdout, "Workroom does not start with a stray file in the wall's folder", r.stderr[-200:])

    def part16():
        """tools of the person's: an agent can use a folder that was named, and only read it; a private one is refused"""
        home6, repo6, kit = base / "h6", new_repo(base / "repo6"), base / "person"
        GONE = []
        (kit / "tool" / "bin").mkdir(parents=True); (kit / ".ssh").mkdir()
        (kit / "tool" / "bin" / "workroom-test-tool").write_text("#!/bin/sh\necho \"tool ran: $1\"\n")
        (kit / "tool" / "bin" / "workroom-test-tool").chmod(0o755)
        (repo6 / "tool.sh").write_text('workroom-test-tool yes > seen.txt 2>&1\n(echo x > /opt/workroom/tools/1/bin/new) 2>/dev/null && echo wrote >> seen.txt\necho "$PATH" >> seen.txt\nfor c in /usr/bin/*; do t=$(readlink "$c"); case "$t" in /etc/alternatives/*) [ -e "$c" ] || echo "${c##*/}";; esac; done > gone.txt\n')
        git(repo6, "add", "-A"); git(repo6, "commit", "-q", "-m", "tool")

        def run(title, env):
            h6 = Workroom(home6, env).start(); others.append(h6)
            p6 = h6.ok("GET", "/api/state")["projects"]
            pid = p6[0]["id"] if p6 else h6.ok("POST", "/api/projects", {"path": str(repo6)})["id"]
            t = h6.new_task(pid, "bash sh tool.sh", title=title, start=True)
            v = answer_all(h6, t)
            said = record_of(h6, t, "session.sandbox")[0]["tools"]
            h6.kill(signal.SIGTERM)
            GONE.append((pathlib.Path(v["task"]["worktree"]) / "gone.txt").read_text().split())
            return (pathlib.Path(v["task"]["worktree"]) / "seen.txt").read_text().splitlines(), said

        seen, said = run("Without tools", {})
        check("not found" in seen[0] and seen[-1] == "/usr/local/bin:/usr/bin:/bin" and said == [], "control: a tool in the person's home is not there by itself", str(seen))
        seen, said = run("With tools", {"WORKROOM_AGENT_TOOLS": str(kit / "tool")})
        check(seen == ["tool ran: yes", "/opt/workroom/tools/1/bin:/usr/local/bin:/usr/bin:/bin"], "a tool folder the person named is on the agent's PATH and cannot be written", str(seen))
        # Debian and its kin reach awk, cc and others through links in /etc/alternatives. A link that leads out of /usr,
        # such as a browser's in /opt, is not shown to an agent.
        gone = [c for c in GONE[-1] if pathlib.Path("/usr/bin", c).exists() and pathlib.Path("/usr/bin", c).resolve().is_relative_to("/usr")]
        check(gone == [], "every command that lies in /usr here is there for the agent too, those behind a system link included", " ".join(gone))
        check(said == [f"tools: {kit / 'tool'}, read-only at /opt/workroom/tools/1"], "the record says which tool folders the sandbox showed", str(said))
        # a folder that goes away while Workroom runs: the next turn says what to do, and runs once the folder is back
        h6 = Workroom(home6, {"WORKROOM_AGENT_TOOLS": str(kit / "tool")}).start(); others.append(h6)
        t = h6.new_task(1, "say hello", title="Gone")
        (kit / "tool").rename(kit / "away")
        status, said = h6.call("POST", f"/api/tasks/{t}/start")
        check(status == 409 and "WORKROOM_AGENT_TOOLS" in said["error"] and "start the program again" in said["error"], "a tool folder that is gone stops the turn with words to act on", str(said))
        (kit / "away").rename(kit / "tool")
        h6.ok("POST", f"/api/tasks/{t}/start"); v = h6.wait(t, idle)
        check(v["turns"][-1]["state"] == "done", "and with the folder back the same task starts", str(v["task"]["note"]))
        h6.kill(signal.SIGTERM)
        (kit / "own" / "bin").mkdir(parents=True); (kit / "own" / "bin" / "socat").write_text("")
        for folder, why in ((kit / "own", "has a socat of its own"), (kit, "whole home folder"), (kit / ".ssh", "~/.ssh"), (home6, "the data folder")):
            env = dict(Workroom(home6, {"WORKROOM_AGENT_TOOLS": str(folder), "HOME": str(kit)}).env)
            r = subprocess.run([WORKROOM, "start", "--home", str(home6), "--port", "0"], env=env, capture_output=True, text=True, timeout=20)
            check(r.returncode != 0 and why in r.stderr + r.stdout, f"Workroom does not start with a tool folder that shows private files or stands in for the system's programs ({why})", (r.stderr + r.stdout)[-200:])

    def part17():
        """a merge takes the commit the person looked at"""
        h2 = others[-1]
        t = h2.new_task(project["id"], "writenow seen.txt seen", title="Seen", start=True)
        h2.wait(t, idle)
        seen = h2.ok("GET", f"/api/tasks/{t}/diff")["head"]
        h2.ok("POST", f"/api/tasks/{t}/prompt", {"text": "writenow unseen.txt unseen"}); h2.wait(t, idle)
        status, data = h2.call("POST", f"/api/tasks/{t}/merge", {"anyway": True, "head": seen})
        check(status == 409 and "not the one you were looking at" in data["error"] and not (repo / "seen.txt").exists(),
              "a merge is refused when the change is not the one the person looked at", str(data))
        h2.ok("POST", f"/api/tasks/{t}/merge", {"anyway": True, "head": h2.ok("GET", f"/api/tasks/{t}/diff")["head"]})
        check((repo / "unseen.txt").exists(), "and goes through with the commit that is there")

    def part18():
        """the project's CLAUDE.md reaches the agent as the task's worktree has it; a kill in the middle of a turn"""
        home7, repo7 = base / "h7", new_repo(base / "repo7")
        (repo7 / "CLAUDE.md").write_text("project-rule-one\n"); git(repo7, "add", "-A"); git(repo7, "commit", "-q", "-m", "rules")
        h7 = Workroom(home7).start(); others.append(h7)
        p7 = h7.ok("POST", "/api/projects", {"path": str(repo7)})["id"]
        t = h7.new_task(p7, "argv\nwritenow CLAUDE.md task-rule-two", title="Rules", start=True)
        v = h7.wait(t, idle)
        first = [x for x in says(v) if x.startswith("args: ")]
        h7.ok("POST", f"/api/tasks/{t}/prompt", {"text": "argv"}); v = h7.wait(t, idle)
        second = [x for x in says(v) if x.startswith("args: ")][len(first):]
        check(len(first) == 1 and "project-rule-one" in first[0] and "task-rule-two" not in first[0] and len(second) == 1 and "task-rule-two" in second[0] and "project-rule-one" not in second[0],
              "an agent is given the project's CLAUDE.md as the task's worktree has it: the base branch's at first, and the task's own once the task changed it", str(second)[-300:])
        # Many projects keep their instructions in AGENTS.md instead (#261): it is passed on too, alone or after CLAUDE.md,
        # each said with its file's name.
        only_agents = new_repo(base / "repo7-agents")
        (only_agents / "AGENTS.md").write_text("agents-rule-alone\n"); git(only_agents, "add", "-A"); git(only_agents, "commit", "-q", "-m", "rules")
        pa = h7.ok("POST", "/api/projects", {"path": str(only_agents)})["id"]
        ta = h7.new_task(pa, "argv", title="Agents only", start=True)
        told = next((x for x in says(h7.wait(ta, idle)) if x.startswith("args: ")), "")
        check("(its AGENTS.md), which you follow:" in told and "agents-rule-alone" in told and "CLAUDE.md), which" not in told,
              "a project with only an AGENTS.md has it passed to the agent, named as such", told[-300:])
        (repo7 / "AGENTS.md").write_text("agents-rule-three\n"); git(repo7, "add", "-A"); git(repo7, "commit", "-q", "-m", "more rules")
        tb = h7.new_task(p7, "argv", title="Both", start=True)
        told = next((x for x in says(h7.wait(tb, idle)) if x.startswith("args: ")), "")
        check(0 <= told.find("(its CLAUDE.md)") < told.find("project-rule-one") < told.find("(its AGENTS.md)") < told.find("agents-rule-three"),
              "a project with both has both passed, CLAUDE.md first, each named", told[-400:])

        # killed in the middle of a turn: what comes back goes through the same checks as at a turn's end
        t = h7.new_task(p7, "leak leak.txt\nwritenow good.txt good\nsleep 120", title="Killed with a token", start=True)
        h7.wait(t, lambda v: any(e["kind"] == "tool_result" for e in v["events"]))
        h7.kill(); h8 = Workroom(home7).start(); others.append(h8)
        v = h8.task(t); wt = pathlib.Path(v["task"]["worktree"])
        check((wt / "good.txt").exists() and not (wt / "leak.txt").exists() and git(wt, "ls-files", "leak.txt") == "" and v["turns"][-1]["commit_sha"] != "",
              "after a kill, a file that holds a token is not kept and not committed either", str(v["turns"][-1]))

        # and a conflict that was not resolved yet is not committed
        t = h8.new_task(p7, "writenow caf\u00e9.txt task-side", title="Killed in a conflict", start=True)
        v = h8.wait(t, idle); wt = pathlib.Path(v["task"]["worktree"])
        (repo7 / "caf\u00e9.txt").write_text("main-side\n"); git(repo7, "add", "-A"); git(repo7, "commit", "-q", "-m", "same file")
        before = git(wt, "rev-parse", "HEAD")
        h8.ok("POST", f"/api/tasks/{t}/update"); v = h8.wait(t, idle)
        check(v["turns"][-1]["state"] == "failed" and "conflict markers" in v["turns"][-1]["outcome"] and git(wt, "rev-parse", "HEAD") == before,
              "conflict markers in a file whose name git would quote are seen", str(v["turns"][-1]))
        h8.ok("POST", f"/api/tasks/{t}/prompt", {"text": "writenow other.txt x\nsleep 120"})
        h8.wait(t, lambda v: sum(e["kind"] == "tool_result" for e in v["events"]) >= 2)
        h8.kill(); h9 = Workroom(home7).start(); others.append(h9)
        check(git(wt, "rev-parse", "HEAD") == before and (wt / "other.txt").exists()
              and any("was not committed" in e["data"].get("text", "") for e in h9.task(t)["events"] if e["kind"] == "note"),
              "after a kill in an unresolved conflict nothing is committed, and the work is there")

    def part19():
        """before you start: no agent starts before it is accepted, and a wider reach asks again"""
        home0, repo0 = base / "h0", new_repo(base / "repo0")
        h0 = Workroom(home0, accept=False).start(); others.append(h0)
        pid = h0.ok("POST", "/api/projects", {"path": str(repo0)})["id"]
        t = h0.new_task(pid, "say hello", title="Early")
        status, said = h0.call("POST", f"/api/tasks/{t}/start")
        check(status == 409 and "Before you start" in said.get("error", ""), "no agent starts before \"Before you start\" is accepted", str(said))
        check(not (home0 / "worktrees" / f"t{t}").exists(), "and nothing was made for it in the project")
        c = h0.ok("GET", "/api/consent")
        check(c["accepted"] is False and c["version"] == int(CONSENT) and ("api.anthropic.com" in json.dumps(c["text"]) or "no network" in json.dumps(c["text"])),
              "the page is given the text, built from the settings this program runs with", str(c)[:300])
        status, said = h0.call("POST", "/api/consent", {"hash": "0" * 64})
        check(status == 409 and h0.ok("GET", "/api/consent")["accepted"] is False, "a text other than the one shown now is not accepted", str(said))
        check(h0.ok("POST", "/api/consent", {"hash": c["hash"]})["accepted"] is True, "the text that was shown is accepted")
        h0.ok("POST", f"/api/tasks/{t}/start"); h0.wait(t, idle)
        check(True, "and then the agent starts")
        took = h0.entries("consent.accept")
        check(len(took) == 1 and took[0]["detail"]["via"] == "page" and took[0]["detail"]["hash"] == c["hash"], "the acceptance is in the record, with the hash of the text", str(took))
        h0.kill(signal.SIGTERM)
        wider = Workroom(home0, {"WORKROOM_AGENT_EGRESS": "127.0.0.1:9"}, accept=False).start(); others.append(wider)
        c2 = wider.ok("GET", "/api/consent")
        check(c2["accepted"] is False and "where an agent can connect" in c2["changed"], "a wider network list asks again, and says what changed", str(c2["changed"]))
        status, _ = wider.call("POST", f"/api/tasks/{t}/prompt", {"text": "say again"})
        check(status == 409, "and a follow-up waits for it too")
        wider.kill(signal.SIGTERM)
        r = subprocess.run([WORKROOM, "consent", "withdraw", "--home", str(home0)], env=h0.env, capture_output=True, text=True)
        again = Workroom(home0, accept=False).start(); others.append(again)
        check(r.returncode == 0 and again.ok("GET", "/api/consent")["withdrawn"] is True, "withdrawn in a terminal, the page asks again", r.stderr[-200:])
        status, _ = again.call("POST", f"/api/tasks/{t}/prompt", {"text": "say again"})
        check(status == 409, "and no agent starts")
        # An update is refused before it does anything: no merge in the worktree.
        wt0 = pathlib.Path(again.task(t)["task"]["worktree"])
        head0 = git(wt0, "rev-parse", "HEAD")
        (repo0 / "moved.txt").write_text("main moves on\n"); git(repo0, "add", "-A"); git(repo0, "commit", "-q", "-m", "main moves on")
        status, said = again.call("POST", f"/api/tasks/{t}/update")
        check(status == 409 and "Before you start" in said.get("error", "") and git(wt0, "rev-parse", "HEAD") == head0
              and not (wt0 / "moved.txt").exists(), "an update waits for it too, and merges nothing first", str(said))
        again.kill(signal.SIGTERM)
        r = subprocess.run([WORKROOM, "consent", "accept", str(int(CONSENT) + 1), "--home", str(home0)], env=h0.env, capture_output=True, text=True)
        check(r.returncode != 0 and f"version {CONSENT}" in r.stderr, "a script can accept only the version that is current", r.stderr[-200:])
        r = subprocess.run([WORKROOM, "record", "verify", "--home", str(home0)], capture_output=True, text=True)
        check(r.returncode == 0, "the record checks out after all of it", r.stdout[-300:])

    def part35():
        """the Agents page: named agents as files, and each agent program's version and sign-in, asked of the program"""
        cfg = base / "settings35" / "config.toml"
        cfg.parent.mkdir()
        tools = base / "bin35"; tools.mkdir()
        # A stand-in Antigravity CLI that says it is signed in, and one of Copilot CLI, which has no way to say.
        for name, body in (("agy", 'case "$1" in --version) echo "agy 9.9"; exit 0;; login) [ "$2" = --status ] && exit 0;; esac; exit 3'),
                           ("copilot", 'echo "GitHub Copilot CLI 9.9"')):
            (tools / name).write_text(f"#!/bin/sh\n{body}\n"); (tools / name).chmod(0o755)
        (base / "home35" / ".copilot").mkdir(parents=True)
        (base / "home35" / ".copilot" / "config.json").write_text("not read by Workroom")
        w = Workroom(base / "h35", {"WORKROOM_CONFIG": str(cfg), "HOME": str(base / "home35")})
        w.env["PATH"] = f"{tools}:{w.env['PATH']}"
        w.start(); others.append(w)
        progs = {p["kind"]: p for p in w.ok("GET", "/api/agent-programs")["agents"]}
        check(set(progs) >= {"claude", "antigravity", "copilot"} and progs["claude"]["default"] is True, "every agent program Workroom knows is listed, with the default marked", str(list(progs)))
        a = progs["antigravity"]
        check(a["found"] and a["version"] == "agy 9.9" and a["sign_in"] == {"known": True, "signed_in": True} and a["sign_in_command"] == "agy login --no-browser",
              "a program with its own sign-in question is asked, and its version and the command to sign in are shown", json.dumps(a)[:400])
        c = progs["copilot"]
        check(c["found"] and c["sign_in"]["known"] is False and c["sign_in_file_there"] is True and c["sign_in_file"] == "~/.copilot/config.json",
              "a program that cannot say is described by whether its sign-in file is there, written from the home folder", json.dumps(c)[:400])
        folder = cfg.parent / "agents"
        check(w.ok("GET", "/api/orgs/default/agents") == {"org": "default", "folder": str(folder), "agents": [], "kinds": w.ok("GET", "/api/orgs/default/agents")["kinds"],
                                              "modes": ["ask", "accept-edits", "plan"], "messages": ["both", "send", "receive", "off"], "efforts": ["low", "medium", "high", "xhigh", "max"]},
              "with no folder there are no named agents, and the view names the words each choice may take")
        status, d = w.call("POST", "/api/orgs/default/agents", {"name": "Odd", "kind": "gemini"})
        check(status == 400 and "agent.kind is one of" in d.get("error", "") and not folder.exists(), "a named agent of a program Workroom does not know is refused", str(d))
        status, d = w.call("POST", "/api/orgs/default/agents", {"name": "Odd", "kind": "claude", "mode": "yolo"})
        check(status == 400 and "mode is one of" in d.get("error", ""), "and one with a mode that is not one of Workroom's", str(d))
        status, d = w.call("POST", "/api/orgs/default/agents", {"name": "Odd", "kind": "claude", "effort": "ultra"})
        check(status == 400 and "effort is one of low, medium, high, xhigh, max" in d.get("error", "") and not folder.exists(),
              "and one with a thinking level no program offers", str(d))
        got = w.ok("POST", "/api/orgs/default/agents", {"name": "Careful reviewer", "kind": "claude", "model": "opus", "instructions": "Look for what breaks.\r\n"})
        f = folder / "careful-reviewer.md"
        check(got["agent"]["id"] == "careful-reviewer" and f.read_text() == "---\nname: Careful reviewer\nkind: claude\nmodel: opus\n---\n\nLook for what breaks.\n",
              "a named agent is a file named after it, its choices in a header and its instructions after", f.read_text() if f.exists() else "no file")
        again = w.ok("POST", "/api/orgs/default/agents", {"name": "Careful reviewer", "kind": "copilot"})
        check(again["agent"]["id"] == "careful-reviewer-2", "a second with the same name gets a file of its own", str(again))
        w.ok("POST", "/api/orgs/default/agents/careful-reviewer", {"name": "Careful reviewer", "kind": "claude", "model": "fable", "effort": "high", "instructions": "Look for what breaks."})
        check("model: fable" in f.read_text() and "effort: high" in f.read_text(), "a change writes the file again", f.read_text())
        (folder / "by-hand.md").write_text("---\nname: By hand\nkind: copilot\nnetwork: all\n---\n")
        listed = {x["id"]: x for x in w.ok("GET", "/api/orgs/default/agents")["agents"]}
        check(listed["by-hand"]["ok"] is False and "network" in listed["by-hand"]["problem"] and listed["careful-reviewer"]["model"] == "fable",
              "a file written by hand is read as it is; one with a key Workroom does not know is shown with what is wrong, not quietly used", str(listed.get("by-hand")))
        w.ok("POST", "/api/orgs/default/agents/careful-reviewer-2/remove")
        check(not (folder / "careful-reviewer-2.md").exists(), "a named agent can be removed")
        check(w.call("POST", "/api/orgs/default/agents/..%2Fconfig/remove")[0] == 404 and w.call("POST", "/api/orgs/default/agents/nobody", {"name": "x", "kind": "claude"})[0] == 404 and cfg.parent.exists(),
              "a name that is not a file of the folder is not found")
        acts = [(e["action"], e["detail"].get("id")) for e in w.entries(prefix="named_agent.")]
        check(acts == [("named_agent.add", "careful-reviewer"), ("named_agent.add", "careful-reviewer-2"), ("named_agent.change", "careful-reviewer"), ("named_agent.remove", "careful-reviewer-2")],
              "each change made from the page is in the record", str(acts))
        removed = w.entries("named_agent.remove")[0]
        check("kind: copilot" in removed["detail"].get("text", ""), "and a removed one's file is kept there in full", str(removed["detail"]))
        added = [e for e in w.ok("GET", "/api/record?limit=1000")["entries"] if e["action"] == "named_agent.add"][0]
        check(all(not e["detail"]["file"].startswith("/") and e["detail"]["file"].endswith(".md") for e in (added, removed)),
              "the record names an agent's file by its place in the settings folder, as it names every other file there",
              str([added["detail"]["file"], removed["detail"]["file"]]))

        taken = []
        for level in ("low", "medium", "xhigh", "max", "", "high"):
            w.ok("POST", "/api/orgs/default/agents/careful-reviewer", {"name": "Careful reviewer", "kind": "claude", "model": "fable", "effort": level, "instructions": "Look for what breaks."})
            taken.append(f"effort: {level}\n" in f.read_text() if level else "effort:" not in f.read_text())
        check(all(taken), "every thinking level the page offers is taken, and none leaves it to the program", str(taken))
        (folder / "levels.md").write_text("---\nname: Levels\nkind: copilot\neffort: minimal\n---\n")
        kept = w.call("POST", "/api/orgs/default/agents/levels", {"name": "Levels again", "kind": "copilot", "effort": "minimal"})
        other = w.call("POST", "/api/orgs/default/agents/levels", {"name": "Levels again", "kind": "copilot", "effort": "lowest"})
        check(kept[0] == 200 and other[0] == 400 and "effort is one of" in other[1].get("error", "") and "effort: minimal" in (folder / "levels.md").read_text(),
              "a level a file already names is kept when it is saved again; another level no program offers is refused", str(kept) + str(other))
        w.ok("POST", "/api/orgs/default/agents/levels/remove")

        # a task started as a named agent: its program, its choices where the form leaves them, its instructions
        w.ok("POST", "/api/orgs/default/agents", {"name": "Writer", "kind": "claude", "model": "opus", "effort": "high", "mode": "plan", "instructions": "named-rule-one"})
        p35 = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo35"))})["id"]
        t = w.ok("POST", "/api/tasks", {"project_id": p35, "title": "As writer", "prompt": "argv", "agent": "writer", "effort": "low"})
        check(t["named_agent"] == "writer" and t["agent_name"] == "Writer" and t["model"] == "opus" and t["mode"] == "plan" and t["effort"] == "low" and t["agent_notes"] == "named-rule-one",
              "a task started as a named agent takes its model and mode, and what the form chose itself", json.dumps({k: t.get(k) for k in ("named_agent", "model", "mode", "effort")}))
        (folder / "writer.md").write_text((folder / "writer.md").read_text().replace("named-rule-one", "named-rule-two"))
        w.ok("POST", f"/api/tasks/{t['id']}/start"); v = w.wait(t["id"], idle)
        args = [x for x in says(v) if x.startswith("args: ")]
        check(len(args) == 1 and "named-rule-one" in args[0] and "named-rule-two" not in args[0] and "Writer" in args[0],
              "its agent is told the named agent's instructions as they were when the task was made", str(args)[-300:])
        made = w.entries("task.create")[-1]
        check(made["detail"].get("named_agent", {}).get("instructions") == "named-rule-one", "and the record has them in full", str(made["detail"])[:300])
        status, d = w.call("POST", "/api/tasks", {"project_id": p35, "title": "x", "prompt": "x", "agent": "nobody"})
        check(status == 400 and "no named agent" in d.get("error", ""), "a named agent that is not there is refused", str(d))
        status, d = w.call("POST", "/api/tasks", {"project_id": p35, "title": "x", "prompt": "x", "agent": "writer", "kind": "copilot"})
        check(status == 400 and "runs claude" in d.get("error", ""), "and so is another program than the one it runs", str(d))
        status, d = w.call("POST", "/api/tasks", {"project_id": p35, "title": "x", "prompt": "x", "agent": "by-hand"})
        check(status == 400 and "cannot be used" in d.get("error", ""), "and one whose file has something wrong", str(d))
        w.kill(signal.SIGTERM)

    def part20():
        """the checks and the settings file"""
        env = Workroom(base / "h20").env
        r = subprocess.run([WORKROOM, "doctor", "--json", "--home", str(base / "h20")], env=env, capture_output=True, text=True, timeout=120)
        d = json.loads(r.stdout or "{}")
        names = {c["name"]: c["status"] for c in d.get("checks", [])}
        check(r.returncode == 0 and d.get("ok") is True and names.get("sandbox") == "pass", "`workroom doctor` passes here and has started a sandboxed program", r.stdout[-400:] + r.stderr[-200:])
        r = subprocess.run([WORKROOM, "doctor", "--home", str(base / "h20")], env=dict(env, WORKROOM_AGENT_PROGRAM="/nonexistent/claude"), capture_output=True, text=True, timeout=120)
        check(r.returncode != 0 and "FAIL  agent program" in r.stdout and "install.sh" in r.stdout, "a missing agent program is a failure with the way to install it", r.stdout[-400:])
        r = subprocess.run([WORKROOM, "doctor", "--home", str(base / "h20"), "--port", "80800"], env=env, capture_output=True, text=True, timeout=120)
        check(r.returncode == 2 and "port number" in r.stderr and "7480" not in r.stdout, "a port that is not one is refused, not swapped for the usual one", r.stdout[-200:] + r.stderr[-200:])
        r = subprocess.run([WORKROOM, "doctor", "--home", str(base / "h20")], env=dict(env, WORKROOM_AGENT_LOGIN_FILE=str(base / "no-such-login.json")),
                           capture_output=True, text=True, timeout=120)
        check("warn  sign-in" in r.stdout and "is not there" in r.stdout, "a sign-in file that is named and missing is a warning, not \"is there\"", r.stdout[-400:])
        cfg = base / "settings" / "config.toml"
        senv = dict(env, WORKROOM_CONFIG=str(cfg))
        for k in ("WORKROOM_AGENT_EGRESS", "WORKROOM_AGENT_LOGIN_FILE"):
            senv.pop(k)
        conf = lambda *a: subprocess.run([WORKROOM, "config", *a], env=senv, capture_output=True, text=True, timeout=30)
        r = conf("set", "agent.egress", "")
        check(r.returncode == 0 and cfg.exists() and "ask you again" in r.stdout, "a setting is saved to the file, and one that widens what an agent reaches says it asks again", r.stdout + r.stderr)
        check(conf("get", "agent.egress").stdout == "\n", "and read back as it was set (empty: no network)")
        r = conf("set", "port", "seventy")
        check(r.returncode != 0 and "not a port number" in r.stderr and "seventy" not in cfg.read_text(), "a value `start` would refuse is not saved", r.stderr)
        r = conf("set", "agent.program", "/nonexistent/claude")
        check(r.returncode != 0 and "/nonexistent" not in cfg.read_text(), "nor an agent program that is not there", r.stderr)
        check(conf("set", "prot", "1").returncode != 0, "a key that does not exist is refused")
        r = subprocess.run([WORKROOM, "config", "get", "agent.egress"], env=dict(senv, WORKROOM_AGENT_EGRESS="127.0.0.1:9"), capture_output=True, text=True)
        check(r.stdout == "127.0.0.1:9\n", "an environment variable wins over the file", r.stdout)
        home20 = base / "h20"
        conf("set", "agent.login_file", "none")
        h20 = Workroom(home20, {"WORKROOM_CONFIG": str(cfg)}); h20.env.pop("WORKROOM_AGENT_EGRESS"); h20.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        h20.start(); others.append(h20)
        check(h20.ok("GET", "/api/state")["agent"]["network"] == [], "`start` takes the setting from the file", str(h20.ok("GET", "/api/state")["agent"]))
        h20.kill(signal.SIGTERM)
        cfg.write_text(cfg.read_text() + "\n[agnet]\negress = \"x:1\"\n")
        r = subprocess.run([WORKROOM, "start", "--home", str(home20), "--port", "0"], env=senv, capture_output=True, text=True, timeout=20)
        check(r.returncode != 0 and "no setting agnet.egress" in r.stderr, "a typo in the file stops `start` with the line to mend, and no setting is quietly left at its default", r.stderr[-200:])

    def part21():
        """the Settings panel"""
        cfg = base / "settings21" / "config.toml"
        cfg.parent.mkdir()
        cfg.write_text("# kept\nport = 7999\n")
        tools = base / "tools21"
        (tools / "bin").mkdir(parents=True)
        home21 = base / "h21"
        w = Workroom(home21, {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(w)
        d = w.ok("GET", "/api/doctor")
        names = [c["name"] for c in d["checks"]]
        check("bubblewrap" in names and "agent program" in names and "port" not in names and all(c["status"] in ("pass", "warn", "fail") and c["words"] for c in d["checks"])
              and d["status"] == max((c["status"] for c in d["checks"]), key=("pass", "warn", "fail").index),
              "the page's setup gets the machine's checks, each in the one shape of a check, without the port this program listens on", json.dumps(d)[:400])
        v = w.ok("GET", "/api/settings")
        rows = {r["key"]: r for r in v["settings"]}
        check(v["file"] == str(cfg) and len(rows) == 28 and "agent.default" in rows and "agent.quiet_minutes" in rows and "agent.fallback" in rows and "backup.keep" in rows and "https.serve" in rows and "agent.warm_minutes" in rows and "rules.finish_unreviewed" not in rows and v["restart"] is False, "the panel lists every setting and the file they are saved in", json.dumps(v)[:400])
        check(rows["port"]["by"] == "flag" and rows["port"]["file_value"] == "7999" and rows["agent.program"]["by"] == "environment"
              and rows["agent.tools"]["by"] == "default", "and says what decided each one: a flag, a variable, the file or the default", json.dumps(rows)[:400])
        check(rows["agent.tools"]["widening"] and not rows["port"]["widening"] and not rows["home"]["page_can_change"]
              and not rows["host"]["page_can_change"], "and which ones widen what an agent reaches, and that the data folder and the address are not changed from the page")
        status, d = w.call("POST", "/api/settings", {"key": "agent.tools", "value": str(tools)}, headers={"origin": "http://evil.example"})
        check(status == 403 and "agent.tools" not in cfg.read_text(), "another site cannot change a setting", str(d))
        status, d = w.call("POST", "/api/settings", {"key": "home", "value": str(base / "elsewhere")})
        check(status == 403 and "home" not in cfg.read_text().replace("# kept", ""), "the data folder is not changed from the page", str(d))
        status, d = w.call("POST", "/api/settings", {"key": "agent.program", "value": "/nonexistent/claude"})
        check(status == 400 and "not saved" in d.get("error", "") and "/nonexistent" not in cfg.read_text(), "a value the next start would refuse is not saved", str(d))
        status, d = w.call("POST", "/api/settings", {"key": "agent.egress", "value": "a\nb"})
        check(status == 400 and "egress" not in cfg.read_text(), "a value of more than one line is refused", str(d))
        check(w.call("POST", "/api/settings", {"key": "prot", "value": "1"})[0] == 400, "a key that does not exist is refused")
        check(w.call("POST", "/api/settings", {"key": "agent.tools"})[0] == 400, "a change that says neither a value nor unset is refused")
        # A stricter rule is used at once, with no restart, and "Before you start" does not ask again: it said more.
        check(w.ok("GET", "/api/consent")["accepted"] is True, "Before you start is accepted to begin with")
        v = w.ok("POST", "/api/settings", {"key": "rules.commands", "value": "deny"})
        check(not v["restart"] and not v["consent_needed"] and "Agents use it now" in v.get("said", "") and "Before you start" not in v.get("said", ""),
              "a stricter rule needs no restart and no new acceptance, and the page says agents use it now", v.get("said", ""))
        c = w.ok("GET", "/api/consent")
        check(w.ok("GET", "/api/state")["agent"]["rules"]["commands"] == "deny" and c["accepted"] is True and c["covered"] is True,
              "the running program uses it at once, and the acceptance covers it", str(c.get("changed")))
        v = w.ok("POST", "/api/settings", {"key": "rules.commands", "unset": True})
        check(not v["consent_needed"] and w.ok("GET", "/api/state")["agent"]["rules"]["commands"] == "ask",
              "back to what was accepted: used at once, nothing asks", v.get("said", ""))
        # A setting that lets agents reach more is used from the next turn, after "Before you start" asks again.
        v = w.ok("POST", "/api/settings", {"key": "agent.tools", "value": str(tools)})
        rows = {r["key"]: r for r in v["settings"]}
        text = cfg.read_text()
        check(f'tools = "{tools}"' in text and "# kept" in text, "a setting is saved to the file, which keeps the rest", text)
        check(not v["restart"] and not rows["agent.tools"]["restart"] and v["consent_needed"] and "next turn" in v.get("said", "") and "Before you start" in v.get("said", ""),
              "the page says agents use it from their next turn, with no restart, and that Before you start asks again first", v.get("said", ""))
        c = w.ok("GET", "/api/consent")
        check(c["accepted"] is False and any("tool" in x for x in c.get("changed", [])), "at once, \"Before you start\" asks again and names what changed", str(c.get("changed")))
        entries = w.entries()
        mine = [e for e in entries if e["action"] == "settings.set" and e["detail"].get("key") == "agent.tools"]
        check(len(mine) == 1 and mine[0]["actor"] == "person" and mine[0]["detail"].get("via") == "page",
              "the change is in the record", str(mine))
        w.ok("POST", "/api/settings", {"key": "agent.tools", "value": str(tools)})
        check(len([e for e in w.entries("settings.set") if e["detail"].get("key") == "agent.tools"]) == 1,
              "saving the same value again writes nothing")
        v = w.ok("POST", "/api/settings", {"key": "port", "value": "7998"})
        check({r["key"]: r for r in v["settings"]}["port"]["restart"] is False and "--port was given" in v.get("said", ""), "a value a flag wins over is saved, and the page says the flag wins", v.get("said", ""))
        w.kill(signal.SIGTERM)
        w2 = Workroom(home21, {"WORKROOM_CONFIG": str(cfg)}, accept=False).start(); others.append(w2)
        c = w2.ok("GET", "/api/consent")
        check(c["accepted"] is False and any("tool" in x for x in c.get("changed", [])), "after a start, \"Before you start\" still asks and names what changed", str(c.get("changed")))
        check(w2.ok("GET", "/api/settings")["restart"] is False, "and the panel does not ask for a restart")
        v = w2.ok("POST", "/api/settings", {"key": "agent.tools", "unset": True})
        check("tools" not in cfg.read_text() and {r["key"]: r for r in v["settings"]}["agent.tools"]["by"] == "default", "a setting can be taken out of the file", cfg.read_text())
        cfg.write_text("prot = 1\n" + cfg.read_text())
        status, d = w2.call("GET", "/api/settings")
        check(status == 409 and "no setting prot" in d.get("error", ""), "a file with a typo is named, with the line to mend", str(d))
        w2.kill(signal.SIGTERM)

    def part24():
        """the project's check: the person sets the command; Workroom runs it in a sandbox of its own after each turn"""
        repo24 = new_repo(base / "repo24")
        p22 = h.ok("POST", "/api/projects", {"path": str(repo24)})
        status, _ = h.call("POST", f"/api/projects/{p22['id']}/check-command", {"command": "x" * 3000})
        check(status == 400, "a check command that is too long is refused")
        cmd = f"cat ok.txt && (python3 -c 'import socket; socket.create_connection((\"127.0.0.1\", {port}), 2)' 2>/dev/null && echo NET-REACHED || echo no-net)"
        got = h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": cmd})
        check(got.get("check_command") == cmd and any(e["action"] == "project.check_command" for e in h.entries()),
              "the check command is kept on the project and the change is in the record", str(got.get("check_command")))
        # The closing event is sent last, after the row and the record entry: wait for it.
        ended = lambda v: [e["data"]["state"] for e in v["events"] if e["kind"] == "check"][-1:] not in ([], ["running"])
        done = lambda v: idle(v) and v.get("check") and v["check"]["state"] != "running" and v["check"]["current"] and ended(v)
        t = new("Checked", "writenow ok.txt fine", proj=p22)
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, done)
        c = v["check"]
        head = git(pathlib.Path(v["task"]["worktree"]), "rev-parse", "HEAD").strip()
        check(c["state"] == "passed" and c["exit_code"] == 0 and c["head"] == head and "fine" in c["output"] and c["by"] == "workroom",
              "after the agent's turn Workroom runs the check on the commit the turn left, and it passes", str(c))
        check("no-net" in c["output"] and "NET-REACHED" not in c["output"], "the check has no network", c["output"][-200:])
        kinds = [e["data"]["state"] for e in v["events"] if e["kind"] == "check"]
        check(kinds[:1] == ["running"] and kinds[-1] == "passed", "the task's events show the check start and end", str(kinds))
        runs = record_of(h, t, "check.run")
        check(len(runs) == 1 and runs[0]["head"] == head and runs[0]["state"] == "passed" and len(runs[0].get("output_sha256", "")) == 64,
              "the check is in the record, with its result and a hash of its output", str(runs))
        check(h.ok("GET", "/api/state")["tasks"] and any(x["id"] == t and x.get("check", {}).get("state") == "passed" for x in h.ok("GET", "/api/state")["tasks"]),
              "the list of tasks shows each task's last check")
        h.ok("POST", f"/api/tasks/{t}/check")
        v = h.wait(t, lambda v: v.get("check") and v["check"]["by"] == "person" and v["check"]["state"] != "running" and ended(v))
        v_t = v
        check(v["check"]["state"] == "passed" and len(record_of(h, t, "check.run")) == 2, "the person can run the check again by hand", str(v["check"]))
        t2 = new("Checked, failing", "writenow other.txt x", proj=p22)
        h.ok("POST", f"/api/tasks/{t2}/start"); v = h.wait(t2, done)
        check(v["check"]["state"] == "failed" and v["check"]["exit_code"] not in (0, None) and v["check"]["why"],
              "a check that ends with another code fails, and says how", str(v["check"]))
        # A second check must NOT run: give one the time it would take to show.
        h.ok("POST", f"/api/tasks/{t2}/prompt", {"text": "say nothing changed"}); v = h.wait(t2, idle); time.sleep(1.0)
        check(len(record_of(h, t2, "check.run")) == 1, "a turn that leaves the commit as it was is not checked again")
        # What is in the worktree and in no commit (an empty folder a tool left, a file written after the commit)
        # is not the check's: it runs on the commit's files.
        wt = pathlib.Path(v_t["task"]["worktree"])
        (wt / "left" / ".claude" / ".cc-writes").mkdir(parents=True)
        (wt / "late.txt").write_text("not committed\n")
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "test ! -e left && test ! -e late.txt && cat ok.txt"})
        n_runs = len(record_of(h, t, "check.run"))
        h.ok("POST", f"/api/tasks/{t}/check")
        v = h.wait(t, lambda v: len(record_of(h, t, "check.run")) > n_runs and v["check"]["state"] != "running" and ended(v))
        check(v["check"]["state"] == "passed" and "fine" in v["check"]["output"],
              "a check runs on the commit's files: a folder or file left in the worktree and not committed is not there", str(v["check"]))
        (wt / "late.txt").unlink()
        # Ignored folders the check needs from the work (installed packages, say) are carried in only when named.
        (repo24 / ".gitignore").write_text("deps/\n"); git(repo24, "add", "-A"); git(repo24, "commit", "-q", "-m", "ignore deps")
        status, d = h.call("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat deps/lib.txt", "carry": "../up"})
        check(status == 400 and "below the project's top" in d.get("error", ""), "a folder to carry in outside the project is refused", str(d))
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat deps/lib.txt"})
        t5 = new("Carried", "writenow deps/lib.txt installed-package", proj=p22)
        h.ok("POST", f"/api/tasks/{t5}/start"); v = h.wait(t5, done)
        check((pathlib.Path(v["task"]["worktree"]) / "deps" / "lib.txt").is_file() and v["check"]["state"] == "failed",
              "an ignored folder the agent made is not in the check unless the project names it", str(v["check"]))
        got = h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat deps/lib.txt", "carry": ["deps/", "deps"]})
        check(got.get("check_carry") == "deps" and any(e["action"] == "project.check_carry" for e in h.entries()), "the folders to carry in are kept on the project, tidied", str(got.get("check_carry")))
        n_runs = len(record_of(h, t5, "check.run"))
        h.ok("POST", f"/api/tasks/{t5}/check")
        v = h.wait(t5, lambda v: len(record_of(h, t5, "check.run")) > n_runs and v["check"]["state"] != "running" and ended(v))
        check(v["check"]["state"] == "passed" and "installed-package" in v["check"]["output"] and "carried in deps" in v["check"]["output"],
              "named, it is carried in from the worktree, and the output says so", str(v["check"]))
        # The check is a task's: Workroom runs it on no branch of the person's own, and compares it with nothing.
        time.sleep(1.0)  # a check of the base must NOT come: give one the time it would take to show
        p_now = next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p22["id"])
        status, _ = h.call("POST", f"/api/projects/{p22['id']}/check-base")
        check("base_check" not in p_now and "base_check" not in h.task(t5) and status == 404
              and not any(e["action"] == "check.base" for e in h.entries()),
              "the project's base branch is not checked: no result beside the project or in a task, no entry in the record, no route", f"{status} {p_now}")
        # A check that could not run is not a failure: a prepare step that fails, or a program that is not there.
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat deps/lib.txt", "prepare": "echo preparing; exit 3"})
        n_runs = len(record_of(h, t5, "check.run"))
        h.ok("POST", f"/api/tasks/{t5}/check")
        v = h.wait(t5, lambda v: len(record_of(h, t5, "check.run")) > n_runs and v["check"]["state"] != "running" and ended(v))
        check(v["check"]["state"] == "error" and "prepare step" in v["check"]["why"] and "not checked" in v["check"]["why"] and "preparing" in v["check"]["output"],
              "a prepare step that fails means the check could not run, and it says the work was not checked", str(v["check"]))
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "no-such-program-here", "prepare": "true"})
        n_runs = len(record_of(h, t5, "check.run"))
        h.ok("POST", f"/api/tasks/{t5}/check")
        v = h.wait(t5, lambda v: len(record_of(h, t5, "check.run")) > n_runs and v["check"]["state"] != "running" and ended(v))
        check(v["check"]["state"] == "error" and v["check"]["exit_code"] == 127 and "not there" in v["check"]["why"],
              "a check whose program is not there could not run; it did not fail", str(v["check"]))
        # A project whose check runs only when asked: a turn that commits is not checked; Run the check still runs it.
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat ok.txt", "prepare": "", "when": "asked"})
        status, d = h.call("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat ok.txt", "when": "sometimes"})
        check(status == 400 and "turn, asked" in d.get("error", ""), "when the check runs is turn or asked, nothing else", str(d))
        t6 = new("Checked when asked", "writenow ok.txt fine", proj=p22)
        h.ok("POST", f"/api/tasks/{t6}/start"); v = h.wait(t6, idle); time.sleep(1.0)
        check(v["task"]["head_sha"] and not record_of(h, t6, "check.run") and v.get("check") is None
              and any(e["action"] == "project.check_when" and e["detail"]["when"] == "asked" for e in h.entries()),
              "a project whose check runs only when asked is not checked after a turn that commits", str(v.get("check")))
        h.ok("POST", f"/api/tasks/{t6}/check")
        v = h.wait(t6, lambda v: len(record_of(h, t6, "check.run")) == 1 and v["check"]["state"] != "running" and ended(v))
        check(v["check"]["state"] == "passed" and v["check"]["by"] == "person", "and Run the check still runs it", str(v["check"]))
        # A new task's first check starts from the build output of the project's last merged task: that task's check
        # copy is kept at its merge as the project's seed, and a new copy is given its ignored files (not what the
        # check carries in) as second names. What a later check writes does not reach the seed.
        (repo24 / ".gitignore").write_text("deps/\nout/\n"); git(repo24, "add", "-A"); git(repo24, "commit", "-q", "-m", "ignore out")
        stamp = "if [ -f out/stamp ]; then echo seeded-from-$(cat out/stamp); fi; mkdir -p out && cat who.txt > out/stamp"
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": stamp, "prepare": "", "when": "turn", "carry": "deps"})
        ta = new("Seed", "writenow who.txt A\nwritenow deps/pkg.txt A's package", proj=p22)
        h.ok("POST", f"/api/tasks/{ta}/start"); v = h.wait(ta, done)
        check(v["check"]["state"] == "passed" and "seeded-from" not in v["check"]["output"] and "carried in deps" in v["check"]["output"],
              "a project's first check starts from nothing", str(v["check"]))
        status, d = h.finish(ta)
        seed = home / "check-copies" / f"s{p22['id']}"
        check(status == 200 and (seed / "out" / "stamp").read_text() == "A\n" and (seed / "deps" / "pkg.txt").is_file()
              and not (home / "check-copies" / f"t{ta}").exists(),
              "a merged task's check copy is kept as its project's seed", f"{status} {sorted(x.name for x in (home / 'check-copies').iterdir())}")
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "test ! -e deps/pkg.txt; " + stamp})
        tb = new("Seeded", "writenow who.txt B", proj=p22)
        h.ok("POST", f"/api/tasks/{tb}/start"); v = h.wait(tb, done)
        check(v["check"]["state"] == "passed" and "seeded-from-A" in v["check"]["output"] and (seed / "out" / "stamp").read_text() == "A\n"
              and (home / "check-copies" / f"t{tb}" / "out" / "stamp").read_text() == "B\n",
              "a new task's first check starts from the seed's build output, without what was carried in, and its own build does not change the seed",
              f"{v['check']} {(seed / 'out' / 'stamp').read_text()!r}")
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": "cat deps/lib.txt", "prepare": "", "when": "turn", "carry": ""})
        h.ok("POST", f"/api/projects/{p22['id']}/check-command", {"command": ""})
        status, d = h.call("POST", f"/api/tasks/{t2}/check")
        check(status == 409 and "no check command" in d.get("error", ""), "with no command there is no check", str(d))
        t3 = new("Unchecked", "writenow ok.txt fine", proj=p22)
        # No check must run: give one the time it would take to show.
        h.ok("POST", f"/api/tasks/{t3}/start"); v = h.wait(t3, idle); time.sleep(1.0)
        check(v.get("check") is None and not record_of(h, t3, "check.run"), "and no check runs after a turn", str(v.get("check")))

    def part22():
        """build output the agent leaves is not committed, and the session says so"""
        t = new("Build output", "writenow pkg/m.py x = 1\nwritenow pkg/__pycache__/m.cpython-312.pyc bytes\nsay done")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        files = subprocess.run(["git", "-C", str(repo), "ls-tree", "-r", "--name-only", v["task"]["branch"]], capture_output=True, text=True).stdout
        check("pkg/m.py" in files and "__pycache__" not in files,
              "a task in a project with no .gitignore commits the agent's work but not its __pycache__", files)
        wt = pathlib.Path(v["task"]["worktree"])
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        check((wt / "pkg/__pycache__/m.cpython-312.pyc").is_file() and any("Not committed, as build output: pkg/__pycache__/" in n for n in notes),
              "it stays in the worktree, and the session says why it was not committed", notes)

    def part27():
        """the page password and another address to listen on"""
        import functools, http.client, socket, stat
        cfg = base / "settings27" / "config.toml"
        cfg.parent.mkdir()
        home27 = base / "h27"
        # Plain HTTP from other machines, as behind a proxy: the flow part `https` checks the page's own HTTPS.
        w = Workroom(home27, {"WORKROOM_CONFIG": str(cfg), "WORKROOM_HTTPS": "off"})
        run = lambda *a, stdin=None: subprocess.run([WORKROOM, *a], env=w.env, input=stdin, capture_output=True, text=True, timeout=60)
        subprocess.run([WORKROOM, "consent", "accept", CONSENT, "--home", str(home27)], env=w.env, check=True, capture_output=True)
        check("no page password" in run("password", "status").stdout, "with no password set, `password status` says so")
        r = run("config", "set", "host", "0.0.0.0")
        check(r.returncode == 0 and "0.0.0.0" in cfg.read_text(), "another address can be saved as a setting without a password", r.stdout + r.stderr)
        check(run("config", "unset", "host").returncode == 0, "and unset again")
        pfile = cfg.parent / "page-password"

        def raw(port, method, path, host=None, body=None, cookie=None, extra=None, addr="127.0.0.1"):
            c = http.client.HTTPConnection(addr, port, timeout=30)
            h = {"Host": host or f"127.0.0.1:{port}"}
            if body is not None:
                h["content-type"] = "application/json"
            if cookie:
                h["cookie"] = cookie
            h.update(extra or {})
            c.request(method, path, body=None if body is None else json.dumps(body), headers=h)
            r = c.getresponse()
            data = r.read().decode(errors="replace")
            c.close()
            return r.status, data, r.getheader("Set-Cookie") or ""

        # With no password, another address starts anyway and prints a one-time link to choose one.
        s = subprocess.Popen([WORKROOM, "start", "--home", str(home27), "--host", "0.0.0.0", "--port", "0"], env=w.env,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        w.proc = s
        others.append(w)
        lines = [s.stdout.readline() for _ in range(5)]
        link = next((l.strip() for l in lines if "/#setup=" in l), "")
        check("is at http://127.0.0.1:" in lines[0] and "no page password yet" in "".join(lines) and link.startswith("http://"),
              "without a password, another address starts and prints a one-time setup link", "".join(lines))
        w.url = lines[0].split(" is at ")[1].strip().rstrip("/")
        port = int(w.url.rsplit(":", 1)[1])
        code = link.split("#setup=")[1] if link else ""
        away = "workroom.example.test"
        check(raw(port, "GET", "/api/state")[0] == 200, "this user's own browser here still needs nothing")
        status, page, _ = raw(port, "GET", "/", host=away)
        check(status == 200 and "New page password" in page, "a browser elsewhere gets the page that chooses the password", page[:200])
        check(json.loads(raw(port, "GET", "/api/signin", host=away)[1]) == {"password_set": False}, "and is told none is set yet")
        status, d, _ = raw(port, "GET", "/api/state", host=away)
        check(status == 401 and "setup link" in d, "and nothing else", d)
        status, d, _ = raw(port, "POST", "/api/setup", host=away, body={"code": "0" * 32, "password": "a page password from the link"})
        check(status == 403 and not pfile.exists(), "a made-up code chooses nothing", d)
        check(raw(port, "POST", "/api/setup", host=away, body={"code": code, "password": "a page password from the link"},
                  extra={"Origin": "https://evil.example"})[0] == 403 and not pfile.exists(), "nor does another site's page with the right one")
        status, d, _ = raw(port, "POST", "/api/setup", host=away, body={"code": code, "password": "short"})
        check(status == 400 and "at least 12" in d and not pfile.exists(), "a short password is refused", d)
        status, d, cookie = raw(port, "POST", "/api/setup", host=away, body={"code": code, "password": "a page password from the link"})
        token = cookie.split(";")[0]
        check(status == 200 and token.startswith("workroom_session=") and pfile.exists() and stat.S_IMODE(pfile.stat().st_mode) == 0o600,
              "the right code keeps the password, readable by its owner alone, and signs that browser in", f"{status} {d} {cookie}")
        check(raw(port, "GET", "/api/state", host=away, cookie=token)[0] == 200, "so it uses the page at once")
        status, d, _ = raw(port, "POST", "/api/setup", host=away, body={"code": code, "password": "a second password, later"})
        check(status == 409, "the link works once", d)
        check(raw(port, "GET", "/api/state", host=away)[0] == 401 and json.loads(raw(port, "GET", "/api/signin", host=away)[1]) == {"password_set": True},
              "and every other browser now signs in with the password")
        check(any(e.get("action") == "page.password_chosen" and code not in json.dumps(e) for e in w.entries()),
              "the choice is written to the record, and the code is not")
        w.kill(signal.SIGTERM)
        check(run("password", "clear").returncode == 0 and not pfile.exists(), "`password clear` removes it")
        r = run("password", "set", stdin="short\n")
        check(r.returncode != 0 and "at least 12" in r.stderr, "a short password is refused", r.stderr)
        pw = "a page password for the flow"
        r = run("password", "set", stdin=pw + "\n")
        check(r.returncode == 0 and pfile.exists() and stat.S_IMODE(pfile.stat().st_mode) == 0o600
              and pfile.read_text().startswith("$argon2id$") and pw not in pfile.read_text(),
              "`password set` keeps a hash beside the settings file, readable by its owner alone", r.stdout + r.stderr)
        w.proc = subprocess.Popen([WORKROOM, "start", "--home", str(home27), "--host", "0.0.0.0", "--port", "0"], env=w.env,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        first, second, third = w.proc.stdout.readline(), w.proc.stdout.readline(), w.proc.stdout.readline()
        check("is at http://127.0.0.1:" in first and "open to other machines on 0.0.0.0:" in second and "setup" not in third,
              "with a password, it listens on every address and says so, with no setup link", first + second + third)
        w.url = first.split(" is at ")[1].strip().rstrip("/")
        port = int(w.url.rsplit(":", 1)[1])
        raw = functools.partial(raw, port)

        check(raw("GET", "/api/state")[0] == 200, "this user's own browser on this machine still needs no sign-in")
        away = "workroom.example.test"
        status, page, _ = raw("GET", "/", host=away)
        check(status == 200 and "Page password" in page and "/signin.js" in page, "a request addressed to another name gets the sign-in page", page[:200])
        check(raw("GET", "/api/state", host=away)[0] == 401 and raw("GET", "/ui.js", host=away)[0] == 401
              and raw("GET", "/api/events", host=away)[0] == 401, "and nothing else until it signs in")
        check(raw("GET", "/api/state", extra={"X-Forwarded-For": "203.0.113.9"})[0] == 401, "a request passed on by a proxy is not taken as this user's own")
        check(raw("POST", "/api/signin", host=away, body={"password": pw}, extra={"Origin": "https://evil.example"})[0] == 403,
              "a sign-in from another site's page is refused")
        status, d, _ = raw("POST", "/api/signin", host=away, body={"password": "not it at all"})
        check(status == 401 and "not the page password" in d, "a wrong password is refused", d)
        status, d, cookie = raw("POST", "/api/signin", host=away, body={"password": pw}, extra={"Origin": f"http://{away}"})
        token = cookie.split(";")[0]
        check(status == 200 and token.startswith("workroom_session=") and "HttpOnly" in cookie and "SameSite=Strict" in cookie,
              "the right one signs the browser in with a cookie scripts and other sites do not get", f"{status} {d} {cookie}")
        status, d, _ = raw("GET", "/api/state", host=away, cookie=token)
        check(status == 200 and "tasks" in d, "and a signed-in browser uses the page", d[:200])
        status, d, _ = raw("POST", "/api/projects/check", host=away, cookie=token, body={"path": "/nonexistent"}, extra={"Origin": "https://evil.example"})
        check(status == 403, "a signed-in browser still takes changes only from the page's own origin", d)
        check(any(e.get("action") == "page.sign_in" for e in w.entries()), "a sign-in is written to the record")
        # A restart (an update, a deploy) keeps the sign-in: what is kept is a hash of the token, never the token.
        kept = cfg.parent / "page-sessions"
        check(kept.exists() and stat.S_IMODE(kept.stat().st_mode) == 0o600 and token.split("=", 1)[1] not in kept.read_text(),
              "the sign-in is kept beside the password, readable by its owner alone, without its token")
        w.kill(signal.SIGTERM)
        w.proc = subprocess.Popen([WORKROOM, "start", "--home", str(home27), "--host", "0.0.0.0", "--port", "0"], env=w.env,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        first = w.proc.stdout.readline()
        w.proc.stdout.readline(), w.proc.stdout.readline()
        w.url = first.split(" is at ")[1].strip().rstrip("/")
        port = int(w.url.rsplit(":", 1)[1])
        raw = functools.partial(raw.func, port)
        status, d, _ = raw("GET", "/api/state", host=away, cookie=token)
        check(status == 200 and "tasks" in d, "a signed-in browser is still signed in after Workroom restarts", f"{status} {d[:200]}")
        try:
            other = [a for a in socket.gethostbyname_ex(socket.gethostname())[2] if not a.startswith("127.")]
        except OSError:
            other = []
        if other:
            status, page, _ = raw("GET", "/", host=f"{other[0]}:{port}", addr=other[0])
            check(status == 200 and "Page password" in page and raw("GET", "/api/state", host=f"{other[0]}:{port}", addr=other[0])[0] == 401,
                  "a browser at this machine's other address is asked to sign in")
        status, out, gone = raw("POST", "/api/signout", host=away, cookie=token, body={}, extra={"Origin": f"http://{away}"})
        check(status == 200 and json.loads(out) == {"ok": True, "signed_in": False} and "Max-Age=0" in gone and raw("GET", "/api/state", host=away, cookie=token)[0] == 401, "signing out ends the session")
        _, _, cookie = raw("POST", "/api/signin", host=away, body={"password": pw})
        token = cookie.split(";")[0]
        r = run("password", "clear")
        status, d, _ = raw("GET", "/api/state", host=away, cookie=token)
        check(r.returncode == 0 and status == 403 and not kept.exists(), "clearing the password ends every session at once, kept ones too", f"{r.stdout} {status} {d}")
        w.kill(signal.SIGTERM)

    def part23():
        """the person's rules"""
        home22, repo22 = base / "h22", new_repo(base / "repo22")
        # The last variable was a rule on finishing, which is no more: it is read by nothing.
        rules = {"WORKROOM_RULES_EDITS": "allow", "WORKROOM_RULES_COMMANDS": "deny", "WORKROOM_RULES_FINISH_UNREVIEWED": "deny"}
        w = Workroom(home22, rules, accept=False).start(); others.append(w)
        c = w.ok("GET", "/api/consent")
        rows = {r["label"]: r["value"] for r in c["text"]["rules"]}
        check(rows.get("Change files") == "Goes ahead" and rows.get("Run commands") == "Refused"
              and rows.get("Finish a task") == "Only when you press Finish", "\"Before you start\" says the person's rules", str(rows))
        w.ok("POST", "/api/consent", {"hash": c["hash"]})
        check(w.ok("GET", "/api/state")["agent"]["rules"] == {"edits": "allow", "commands": "deny", "other_tools": "ask", "read_commands": "ask"},
              "the page is told the rules")
        pid = w.ok("POST", "/api/projects", {"path": str(repo22)})["id"]
        t = w.new_task(pid, "write a.txt hello\nbash echo ran > b.txt\nsay done", title="Rules", start=True)
        v = w.wait(t, idle)
        answers = {(e["data"]["tool"], e["data"]["decision"], e["data"]["by"]) for e in v["events"] if e["kind"] == "answer"}
        wt = pathlib.Path(v["task"]["worktree"])
        check(("Write", "allow", "rule") in answers and ("Bash", "deny", "rule") in answers and not v["permissions"]
              and not record_of(w, t, "permission.ask"), "an allowed kind goes ahead and a refused kind is refused, and neither asks", str(answers))
        check((wt / "a.txt").exists() and not (wt / "b.txt").exists(), "so the file is written and the command does not run")
        status, d = w.finish(t, anyway=True)
        check(status == 200 and (repo22 / "a.txt").exists() and "merged_anyway" not in record_of(w, t, "task.merge")[0],
              "no rule stands between the person and finishing a task", str(d)[:300])
        w.kill(signal.SIGTERM)
        # What the check of a base branch left, from before it was taken out, goes at the next start; a task's stays.
        copies = home22 / "check-copies"
        (copies / "p7" / "target").mkdir(parents=True); (copies / "p7" / "target" / "built.o").write_text("x")
        (copies / "p7.index").write_text("x"); (copies / "t9000").mkdir(); (copies / "t9000" / "kept.o").write_text("x")
        con = sqlite3.connect(home22 / "workroom.db")
        for task_id in (0, 9000):
            con.execute("INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) VALUES (?, 1, 'abc', 'true', 'workroom', 'passed', 1)", (task_id,))
        con.commit(); con.close()
        no_edits = Workroom(home22, {"WORKROOM_RULES_EDITS": "deny"}, accept=False).start(); others.append(no_edits)
        c = no_edits.ok("GET", "/api/consent")
        check(c["accepted"] is False and "your rules" in c["changed"], "changed rules ask again, and say so", str(c["changed"]))
        no_edits.ok("POST", "/api/consent", {"hash": c["hash"]})
        con = sqlite3.connect(home22 / "workroom.db")
        left = [r[0] for r in con.execute("SELECT task_id FROM checks WHERE task_id IN (0, 9000)")]; con.close()
        check(left == [9000] and not (copies / "p7").exists() and not (copies / "p7.index").exists() and (copies / "t9000" / "kept.o").exists(),
              "a start removes what the check of a base branch left (its results and its copy), and nothing of a task's", f"{left} {sorted(x.name for x in copies.iterdir())}")
        status, d = no_edits.call("POST", "/api/tasks", {"project_id": pid, "title": "Edits", "prompt": "say x", "mode": "accept-edits"})
        check(status == 400 and "rules.edits" in d.get("error", ""), "a task cannot let an agent edit when the rules refuse edits", str(d))
        no_edits.kill(signal.SIGTERM)
        r = subprocess.run([WORKROOM, "start", "--home", str(home22), "--port", "0"], env=dict(w.env, WORKROOM_RULES_COMMANDS="sometimes"),
                           capture_output=True, text=True, timeout=20)
        check(r.returncode != 0 and "rules.commands is allow, ask or deny" in r.stderr, "a rule that is not a word it knows stops the start", r.stderr[-200:])

    def part25():
        """a project's own settings"""
        cfg = base / "settings25" / "config.toml"
        cfg.parent.mkdir()
        home25 = base / "h25"
        game, other = new_repo(base / "game25"), new_repo(base / "other25")
        senv = dict(Workroom(home25).env, WORKROOM_CONFIG=str(cfg))
        conf = lambda *a: subprocess.run([WORKROOM, "config", *a], env=senv, capture_output=True, text=True, timeout=30)
        r = conf("project", str(game), "set", "rules.commands", "allow")
        text = cfg.read_text() if cfg.exists() else ""
        check(r.returncode == 0 and f'[projects."{game}"]' in text and 'rules.commands = "allow"' in text and "ask you again" in r.stdout,
              "a project's own setting is saved under the project in the settings file, and it says it asks again", r.stdout + r.stderr + text)
        check(conf("project", str(game), "set", "agent.egress", "127.0.0.1:9").returncode == 0, "a project can have its own network list")
        tools = base / "tools25"
        (tools / "bin").mkdir(parents=True)
        (tools / "bin" / "hello25").write_text("#!/bin/sh\necho hello from the project tools\n")
        (tools / "bin" / "hello25").chmod(0o755)
        check(conf("project", str(game), "set", "agent.tools", str(tools)).returncode == 0, "and its own tool folders")
        r = conf("project", str(game), "set", "agent.login_file", "/bin/sh")
        check(r.returncode != 0 and "not a setting a project can have" in r.stderr and "/bin/sh" not in cfg.read_text(),
              "a setting a project cannot have of its own is refused", r.stderr)
        r = conf("project", str(game), "set", "rules.edits", "sometimes")
        check(r.returncode != 0 and "sometimes" not in cfg.read_text(), "a value the next start would refuse is not saved", r.stderr)
        r = conf("project", str(game), "list")
        check("rules.commands = allow" in r.stdout and "rules.edits   (not set: as every project" in r.stdout,
              "`config project DIR list` says what the project sets and what it has as every project", r.stdout)
        w = Workroom(home25, {"WORKROOM_CONFIG": str(cfg)}, accept=False).start(); others.append(w)
        c = w.ok("GET", "/api/consent")
        text = json.dumps(c["text"])
        check(f'"{game}", "connects only to 127.0.0.1:9", "tool folders, read-only: {tools}", "running commands: allow"' in text
              and game.name in c["text"]["projects"],
              "\"Before you start\" names the project and what it has of its own", text[-500:])
        w.ok("POST", "/api/consent", {"hash": c["hash"]})
        pg = w.ok("POST", "/api/projects", {"path": str(game)})["id"]
        po = w.ok("POST", "/api/projects", {"path": str(other)})["id"]
        st = {p["id"]: p for p in w.ok("GET", "/api/state")["projects"]}
        check(st[pg]["own_settings"] == ["agent.egress", "agent.tools", "rules.commands"] and st[pg]["agent"]["rules"]["commands"] == "allow"
              and st[po]["own_settings"] == [] and st[po]["agent"]["rules"]["commands"] == "ask" and st[po]["agent"]["network"] == [],
              "the page is told each project's own settings and what its agents run with", json.dumps(st)[:500])
        prompt = "bash echo ran > b.txt\nsay done"
        tg = w.new_task(pg, prompt, title="Game", start=True)
        v = w.wait(tg, idle)
        answers = {(e["data"]["tool"], e["data"]["decision"], e["data"]["by"]) for e in v["events"] if e["kind"] == "answer"}
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(("Bash", "allow", "rule") in answers and not v["permissions"] and (pathlib.Path(v["task"]["worktree"]) / "b.txt").exists(),
              "in the project with its own rule, a command goes ahead without asking", str(answers))
        check(any("Network: only 127.0.0.1:9" in n for n in notes), "and its sandbox has the project's network list, over the one every project has", str(notes)[-400:])
        w.ok("POST", f"/api/projects/{pg}/check-command", {"command": "hello25"})
        w.ok("POST", f"/api/tasks/{tg}/check")
        v = w.wait(tg, lambda v: v.get("check") and v["check"]["by"] == "person" and v["check"]["state"] != "running")
        check(v["check"]["state"] == "passed" and "hello from the project tools" in v["check"].get("output", ""),
              "the project's check runs with the project's own tool folders", json.dumps(v["check"])[:400])
        to = w.new_task(po, prompt, title="Other", start=True)
        v = w.wait(to, lambda v: v["permissions"])
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(v["permissions"][0]["tool"] == "Bash" and any("Network: none" in n for n in notes),
              "in another project the same command asks, and there is no network", str(notes)[-400:])
        w.ok("POST", f"/api/tasks/{to}/stop")
        v = w.ok("GET", f"/api/projects/{po}/settings")
        rows = {r["key"]: r for r in v["settings"]}
        check(v["path"] == str(other) and len(rows) == 10 and rows["rules.commands"]["value"] is None and rows["rules.commands"]["every_project"] is None
              and "restart" not in v, "the page lists the settings a project can have, none of them its own yet", json.dumps(v)[:400])
        status, d = w.call("POST", f"/api/projects/{po}/settings", {"key": "agent.login_file", "value": "/bin/sh"})
        check(status == 400 and "/bin/sh" not in cfg.read_text(), "the page refuses a setting a project cannot have", str(d))
        status, d = w.call("POST", f"/api/projects/{po}/settings", {"key": "rules.edits", "value": "deny"}, headers={"origin": "http://evil.example"})
        check(status == 403 and str(other) not in cfg.read_text(), "another site cannot change a project's settings", str(d))
        v = w.ok("POST", f"/api/projects/{po}/settings", {"key": "rules.edits", "value": "deny"})
        rows = {r["key"]: r for r in v["settings"]}
        check(rows["rules.edits"]["value"] == "deny" and "restart" not in v and "Agents use it now" in v.get("said", "") and not v["consent_needed"]
              and f'[projects."{other}"]' in cfg.read_text(), "the page saves a project's own setting to the file, used at once", v.get("said", ""))
        mine = w.entries("settings.project.set")
        check(len(mine) == 1 and mine[0]["detail"].get("project") == str(other) and mine[0]["detail"].get("key") == "rules.edits",
              "the change is in the record", str(mine))
        c = w.ok("GET", "/api/consent")
        check(c["accepted"] is True and c["covered"] is True, "a project's rule that refuses more needs no new acceptance", str(c.get("changed")))
        status, d = w.call("POST", "/api/tasks", {"project_id": po, "title": "E", "prompt": "say x", "mode": "accept-edits"})
        check(status == 400 and "rules.edits" in d.get("error", ""), "a project's own rule refuses what a task asks for in that project, with no restart", str(d))
        check(w.call("POST", "/api/tasks", {"project_id": pg, "title": "E", "prompt": "say x", "mode": "accept-edits"})[0] == 200,
              "and not in another project")
        v = w.ok("POST", f"/api/projects/{po}/settings", {"key": "agent.egress", "value": "example.com:443"})
        c = w.ok("GET", "/api/consent")
        check(v["consent_needed"] and "Before you start" in v.get("said", "") and c["accepted"] is False and "the settings of a project" in c["changed"],
              "a place added to a project's network asks again at once, and names a project's settings", str(c["changed"]))
        w.ok("POST", f"/api/projects/{po}/settings", {"key": "agent.egress", "unset": True})
        check(w.ok("GET", "/api/consent")["accepted"] is True, "taken off again, what was accepted holds again")
        w.ok("POST", f"/api/projects/{po}/settings", {"key": "rules.edits", "unset": True})
        check(str(other) not in cfg.read_text() and str(game) in cfg.read_text(), "a project left with no settings of its own is taken out of the file", cfg.read_text())
        w.kill(signal.SIGTERM)

    def part28():
        """a restart from the page: refused while an agent works, then the same program again with the saved settings"""
        cfg = base / "settings28" / "config.toml"
        cfg.parent.mkdir()
        w = Workroom(base / "h28", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(w)
        pid, url = w.proc.pid, w.url
        p = w.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t = w.new_task(p, "sleep 4\nsay done", title="Slow", mode="accept-edits", start=True)
        w.wait(t, lambda v: v["task"]["state"] == "working" and any(x["state"] == "running" for x in v["turns"]))
        status, d = w.call("POST", "/api/restart")
        check(status == 409 and "working in “Slow”" in d.get("error", "") and f"T{t}" not in d.get("error", ""),
              "a restart is refused while an agent works, and names the task by its title", str(d))
        w.wait(t, idle)
        check(w.ok("GET", "/api/settings")["restart"] is False, "with nothing saved, nothing waits for a restart")
        w.ok("POST", "/api/settings", {"key": "rules.commands", "value": "deny"})
        check(w.ok("GET", "/api/settings")["restart"] is False and w.ok("GET", "/api/state")["agent"]["rules"]["commands"] == "deny",
              "a saved rule waits for nothing: the running program uses it")
        # The address the page listens on is used only at a start: changed in the file, it waits for one.
        cfg.write_text('host = "127.0.0.1"\n' + cfg.read_text())
        check(w.ok("GET", "/api/settings")["restart"] is True, "a changed address waits for a restart")
        r = w.ok("POST", "/api/restart")
        check(r.get("restarting") is True and str(r.get("port")) == url.rsplit(":", 1)[1], "a restart is taken, on the port it listens on", str(r))
        back = None
        for _ in range(100):
            time.sleep(0.2)
            try:
                status, back = w.call("GET", "/api/settings")
                if status == 200 and back["restart"] is False:
                    break
            except Exception:
                back = None
        st = w.ok("GET", "/api/state")
        check(back is not None and back["restart"] is False and w.proc.poll() is None and w.proc.pid == pid and st["agent"]["rules"]["commands"] == "deny"
              and [x["id"] for x in st["tasks"]] == [t],
              "the same program starts again in its place, at the same address, with the saved settings and the tasks it had", str(back)[:300])
        check(any(e["action"] == "workroom.restart" for e in w.entries()), "the restart is in the record")
        w.kill(signal.SIGTERM)

    def part29():
        """"always allow" on a command holds for the words it starts with, and for a project when asked; it can be taken back"""
        p29 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo29"))})
        t = new("Prefix", "bash echo one\nbash echo two\nbash echo three; echo four\nbash echo five; touch sneaky\nbash echo $(id)\nbash ls", mode="ask", proj=p29)
        h.ok("POST", f"/api/tasks/{t}/start")
        v = h.wait(t, lambda v: v["permissions"])
        p = v["permissions"][0]
        check(p["prefix"] == "echo one" and h.ok("GET", "/api/state")["waiting"][-1]["prefix"] == "echo one",
              "a command's request offers its program and first word as the words to always allow", str(p))
        status_sh, d_sh = h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "prefix": "sh"})
        check(status_sh == 400 and "runs any code" in d_sh.get("error", ""), "a program that runs any code is not allowed by its name alone", str(d_sh))
        open_words = {w: h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "prefix": w})
                      for w in ("sh -c", "bash -lc", "python3 -c", "node -e", "sudo sh", "env python3", "nohup", "'sh'")}
        check(all(s == 400 and "runs any code" in d.get("error", "") for s, d in open_words.values()),
              "nor by words that reach code given on the line, or that start it through sudo, env or the like", str(open_words)[:600])
        status, d = h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "prefix": "ls"})
        check(status == 400 and "does not start with" in d["error"], "words the command does not start with are refused", str(d))
        status, d = h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "scope": "everywhere"})
        check(status == 400, "a scope that is not task or project is refused")
        h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "prefix": "echo"})
        v = h.wait(t, lambda v: v["permissions"])
        q = v["permissions"][0]
        check(q["input"]["command"] == "echo five; touch sneaky" and q["prefix"] == "touch sneaky",
              "a command allowed by its first words ran without asking, so did a line of two such commands, and a line with "
              "another command in it asks, offering that command's words", str(q))
        check(any(e["kind"] == "answer" and e["data"].get("by") == "rule" and "echo three; echo four" in json.dumps(e["data"])
                  and "each command in the line" in json.dumps(e["data"]) for e in v["events"]),
              "the line of two allowed commands says why it went ahead", str([e["data"] for e in v["events"] if e["kind"] == "answer"])[:600])
        status, d = h.call("POST", f"/api/permissions/{q['id']}/answer", {"decision": "allow_always", "prefix": "ls"})
        check(status == 400 and "no command in this line starts with" in d["error"], "words no command of the line starts with are refused", str(d))
        h.ok("POST", f"/api/permissions/{q['id']}/answer", {"decision": "deny"})
        v = h.wait(t, lambda v: v["permissions"])
        q = v["permissions"][0]
        check(q["input"]["command"] == "echo $(id)" and q["prefix"] is None, "a line with a command inside it asks, and is offered no words", str(q))
        status, d = h.call("POST", f"/api/permissions/{q['id']}/answer", {"decision": "allow_always", "prefix": "echo"})
        check(status == 400 and "no words it starts with can cover" in d["error"], "and no words can be allowed for it", str(d))
        h.ok("POST", f"/api/permissions/{q['id']}/answer", {"decision": "deny"})
        v = h.wait(t, lambda v: v["permissions"])
        r = v["permissions"][0]
        check(r["input"]["command"] == "ls", "another program asks", str(r))
        h.ok("POST", f"/api/permissions/{r['id']}/answer", {"decision": "allow_always", "scope": "project", "prefix": "ls"})
        v = h.wait(t, idle)
        check(any(e["kind"] == "answer" and e["data"].get("by") == "rule" and "echo two" in json.dumps(e["data"]) for e in v["events"])
              and 'commands that start with "echo"' in v["rules"] and 'commands that start with "ls" (this project)' in v["rules"],
              "the task lists what it allows without asking, in words", str(v["rules"]))
        rec = record_of(h, t, "permission.answer")
        check([(x["scope"], x["prefix"]) for x in rec if x["decision"] == "allow_always"] == [("task", "echo"), ("project", "ls")],
              "the record holds each always-allow with what it covers and where", str(rec))
        # A second task of the same project: "ls" passes without asking, "echo" asks again.
        t2 = new("Prefix 2", "bash ls -a\nbash echo again", mode="ask", proj=p29)
        h.ok("POST", f"/api/tasks/{t2}/start")
        v = h.wait(t2, lambda v: v["permissions"])
        check(v["permissions"][0]["input"]["command"] == "echo again"
              and any(e["kind"] == "answer" and e["data"].get("message") == "allowed for this project by a person" for e in v["events"]),
              "a project's always-allow holds in its other tasks, and a task's does not", str(v["permissions"]))
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"}); h.wait(t2, idle)
        allowed = next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p29["id"])["allowed"]
        other = next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == project["id"])["allowed"]
        check([(a["tool"], a["prefix"], a["words"]) for a in allowed] == [("Bash", "ls", 'commands that start with "ls"')] and other == [],
              "the project lists what it always allows, and no other project has it", str(allowed))
        status, _ = h.call("POST", f"/api/projects/{project['id']}/rules/{allowed[0]['id']}/remove", {})
        check(status == 404, "a rule is taken back only from its own project")
        h.ok("POST", f"/api/projects/{p29['id']}/rules/{allowed[0]['id']}/remove", {})
        check(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p29["id"])["allowed"] == []
              and any(e["action"] == "project.rule_removed" and e["detail"]["prefix"] == "ls" for e in h.entries()),
              "taken back, it is gone, and the record says so")
        h.ok("POST", f"/api/tasks/{t2}/prompt", {"text": "bash ls"})
        v = h.wait(t2, lambda v: v["permissions"])
        check(v["permissions"][0]["input"]["command"] == "ls", "after it is taken back, the command asks again")
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"}); h.wait(t2, idle)

    def part30():
        """Workroom keeps no decisions of its own: a line an agent starts with DECISION: is the agent's words, and no more"""
        line = "DECISION: " + json.dumps({"area": "storage", "options": ["sqlite", "postgres"], "choice": "sqlite", "reason": "one file", "reversible": True})
        t = new("Decide", f"writenow d.txt d\nsay {line}")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        gone = [h.call("GET", "/api/decisions?days=7")[0], h.call("POST", f"/api/projects/{project['id']}/decision-areas", {"areas": "storage"})[0],
                h.call("POST", f"/api/projects/{project['id']}/decision-level", {"area": "storage", "level": "alone"})[0], h.call("POST", "/api/decisions/1/reverse", {"choice": "x", "reason": "y"})[0]]
        check(line in says(v) and not [e for e in v["events"] if e["kind"].startswith("decision")] and record_of(h, t, "decision") == []
              and not h.entries(prefix="project.decision") and gone == [404] * 4,
              "a line an agent starts with DECISION: is shown as it said it: nothing is taken from it into the record or the task, and no request lists, sorts, levels or reverses decisions",
              f"{gone} {[e['kind'] for e in v['events']][-6:]}")

    def part32():
        """a command that only reads goes ahead without asking by default, one that does more asks, and the rule turns it off"""
        w = Workroom(base / "h32")
        w.env.pop("WORKROOM_RULES_READ_COMMANDS")
        w.start(); others.append(w)
        p = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo32"))})["id"]
        check(w.ok("GET", "/api/state")["agent"]["rules"]["read_commands"] == "allow", "by default, commands that only read go ahead")
        t = w.ok("POST", "/api/tasks", {"project_id": p, "title": "Reads", "mode": "ask",
                                        "prompt": "bash ls -a | head -5\nbash cat README.md 2>/dev/null; wc -l README.md\nbash ls; touch made.txt\nsay done"})["id"]
        w.ok("POST", f"/api/tasks/{t}/start")
        v = w.wait(t, lambda v: v["permissions"])
        by_rule = [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("by") == "rule"]
        check([x["input"]["command"] for x in v["permissions"]] == ["ls; touch made.txt"]
              and [d["input"]["command"] for d in by_rule] == ["ls -a | head -5", "cat README.md 2>/dev/null; wc -l README.md"]
              and all("only reads" in d["message"] for d in by_rule),
              "two commands that only read ran without asking, and one that also writes a file asks", str(v["permissions"]))
        tools = {e["data"]["id"] for e in v["events"] if e["kind"] == "tool"}
        check(all(e["data"].get("call") in tools for e in v["events"] if e["kind"] in ("ask", "answer")),
              "a request and its answer name the tool call they are for, so the page can show them as one step")
        w.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"}); w.wait(t, idle)
        rules = w.entries("permission.rule", task=t)
        check(len(rules) == 2 and all("only reads" in e["detail"]["why"] for e in rules), "each is in the record, with why it went ahead", str(rules)[:300])
        w.kill(signal.SIGTERM)
        # Set to ask, a command that only reads is a command like any other.
        a = Workroom(base / "h32b", {"WORKROOM_RULES_READ_COMMANDS": "ask"}).start(); others.append(a)
        p = a.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo32b"))})["id"]
        t = a.new_task(p, "bash ls", title="Asks", mode="ask", start=True)
        v = a.wait(t, lambda v: v["permissions"])
        check(a.ok("GET", "/api/state")["agent"]["rules"]["read_commands"] == "ask" and v["permissions"][0]["input"]["command"] == "ls",
              "with rules.read_commands set to ask, a command that only reads asks", str(v["permissions"]))
        a.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"}); a.wait(t, idle)
        a.kill(signal.SIGTERM)

    def part33():
        """the reply box: what the agent offers is kept, choices reach the next turn, files go with a message, and a
        message written while a turn runs waits for it"""
        t = new("Box", "blocks", mode="ask")
        asked = until(lambda: [r for r in [h.ok("GET", "/api/state")["agent_reports"].get("claude", {})] if r.get("probed")], "the agent's report", 15)[0]
        check(asked.get("probed") and [m["value"] for m in asked.get("models", [])] == ["default", "opus", "sonnet", "haiku"]
              and "example.invalid" not in json.dumps(asked) and not list(pathlib.Path(tempfile.gettempdir()).glob(f"workroom-probe-{h.proc.pid}-*")),
              "the agent was asked what it offers when Workroom started, before any turn, and its scratch folder is gone", str(asked)[:300])
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        report = json.loads(v["task"]["agent_report"])
        check([m["value"] for m in report["models"]] == ["default", "opus", "sonnet", "haiku"] and "max" in report["models"][1]["efforts"]
              and [c["name"] for c in report["commands"]] == ["compact", "init", "fix-tests"] and "account" not in json.dumps(report)
              and "example.invalid" not in v["task"]["agent_report"],
              "Claude Code's models, effort levels and commands are kept with the task, and its account is not", v["task"]["agent_report"][:300])
        check(h.ok("GET", "/api/state")["agent_reports"]["claude"]["models"][0]["value"] == "default", "the newest report of each agent is in the state, for a new task")
        h.ok("POST", f"/api/tasks/{t}/config", {"model": "opus", "effort": "high", "mode": "plan"})
        check(record_of(h, t, "task.config")[-1]["model"] == {"from": "", "to": "opus"}, "a change of model is written to the record")
        status, _ = h.call("POST", f"/api/tasks/{t}/config", {"model": "op us; rm"})
        status2, _ = h.call("POST", f"/api/tasks/{t}/config", {"mode": "never-ask"})
        check(status == 400 and status2 == 400, "a model or mode that is not a plain name is refused", f"{status} {status2}")
        png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "blocks\nsleep 2\nwritenow planned.txt x\nwrite planned2.txt y\nsleep 1", "attachments": [
            {"name": "shot.png", "type": "image/png", "data": png}, {"name": "notes.txt", "text": "remember this"}]})
        q = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say second @README.md"})
        check(q.get("queued_now") and [x["text"] for x in q["queued"]] == ["say second @README.md"], "a message sent while a turn runs waits", str(q.get("queued")))
        v = h.wait(t, lambda v: idle(v) and not v["queued"] and len([e for e in v["events"] if e["kind"] == "prompt"]) >= 3)
        said = says(v)
        line = ([x for x in said if x.startswith("text parts")] or [""])[-1]
        check("images: image/png" in line and "model opus, effort high, mode plan" in line,
              "the next turn starts with the chosen model, effort and plan mode, and the image goes with the message", line)
        wt = pathlib.Path(v["task"]["worktree"])
        refused = [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"]["tool"] == "Write"]
        check(not (wt / "planned2.txt").exists() and refused and "plan mode" in refused[-1]["message"],
              "in plan mode a request to change a file is refused before any rule or grant", str(refused)[:300])
        prompts = [e["data"] for e in v["events"] if e["kind"] == "prompt"]
        check([a["name"] for a in prompts[1]["attachments"]] == ["shot.png", "notes.txt"] and "iVBOR" not in json.dumps(v["events"])
              and "iVBOR" not in json.dumps(h.entries(task=t)),
              "the conversation and the record name the attachments, and keep no picture", str(prompts[1])[:300])
        check(prompts[2]["text"] == "say second @README.md" and prompts[2]["mentions"] == ["README.md"] and prompts[2].get("steered")
              and "heard: say second @README.md" in said and len(v["turns"]) == 2 and record_of(h, t, "prompt.steer"),
              "a message written while Claude Code works goes into that turn once a tool call ends, with the file it points at",
              f"{prompts[2]} {len(v['turns'])}")
        found = h.ok("GET", f"/api/tasks/{t}/files?q=readm")["files"]
        check(found and found[0]["path"] == "README.md", "files of the work copy are found by a part of their name", str(found))
        # A waiting message can be taken back, or sent now: Claude Code takes it into the running turn, unstopped.
        h.ok("POST", f"/api/tasks/{t}/config", {"mode": "ask"})
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "sleep 4"})
        h.wait(t, lambda v: v["task"]["state"] == "working")
        turns = len(h.ok("GET", f"/api/tasks/{t}")["turns"])
        a = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say dropped"})["queued_now"]
        b = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say jumped the queue"})["queued_now"]
        back = h.ok("POST", f"/api/tasks/{t}/queued/{a}/drop")
        h.ok("POST", f"/api/tasks/{t}/queued/{b}/now")
        v = h.wait(t, lambda v: idle(v) and "heard: say jumped the queue" in says(v), secs=40)
        check(back["text"] == "say dropped" and "dropped" not in says(v)
              and len(v["turns"]) == turns and v["turns"][-1]["state"] == "done" and not v["queued"],
              "a waiting message taken back is not sent; one sent now goes into the running turn, which is not stopped",
              str([x["state"] for x in v["turns"]]))
        # One that comes while the answer is being written is answered after it, in the same turn and program.
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "sleeplate 3\nsay first answer"})
        h.wait(t, lambda v: v["task"]["state"] == "working")
        late = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say late one"})["queued_now"]
        h.ok("POST", f"/api/tasks/{t}/queued/{late}/now")
        v = h.wait(t, lambda v: idle(v) and "next: say late one" in says(v), secs=40)
        costs = [e["data"]["cost_usd"] for e in v["events"] if e["kind"] == "result"][-2:]
        check(len(v["turns"]) == turns + 1 and v["turns"][-1]["state"] == "done" and "first answer" in says(v)
              and len(costs) == 2 and all(abs(c - 0.001) < 1e-9 for c in costs),
              "a message that came too late for the answer is answered next in the same turn, each answer charged once",
              f"{[x['state'] for x in v['turns']]} {costs}")

    def part34():
        """several waiting messages: they go one a turn in their order, which can be changed, as can their words; and
        how full the conversation is comes with each turn"""
        t = new("Line", "context 150000\nsay full", mode="ask")
        h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, idle)
        ctx = json.loads(v["task"]["agent_report"]).get("context")
        check(ctx == {"used": 150000, "size": 400000, "compacts": True, "compacts_at": 367000},
              "how full the conversation is comes from Claude Code itself, against where it compacts, not the 1M window", str(ctx))
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "context 160000\nsay fuller"})
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        reports = [e["data"] for e in v["events"] if e["kind"] == "agent_report"]
        whole = json.loads(v["task"]["agent_report"])
        check(sum("commands" in r for r in reports) == 1 and sum("models" in r for r in reports) == 1 and "commands" in reports[0]
              and sum(set(r) == {"context"} for r in reports) >= 2 and all(len(json.dumps(r)) < 300 for r in reports[1:])
              and whole["context"]["used"] == 160000 and whole["commands"] and whole["models"],
              "the agent's list of commands and models is in one event of the item, not in two more with every turn: later events hold what changed, and the item's row has the whole report",
              str([sorted(r) for r in reports]))
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "sleep 4"})
        h.wait(t, lambda v: v["task"]["state"] == "working")
        ids = [h.ok("POST", f"/api/tasks/{t}/prompt", {"text": f"say message {n}"})["queued_now"] for n in (1, 2, 3)]
        h.ok("POST", f"/api/tasks/{t}/queued/{ids[2]}/move", {"to": 0})
        h.ok("POST", f"/api/tasks/{t}/queued/{ids[1]}/edit", {"text": "say message two, changed"})
        status, _ = h.call("POST", f"/api/tasks/{t}/queued/{ids[0]}/edit", {"text": "  "})
        status2, _ = h.call("POST", f"/api/tasks/{t}/queued/999999/move", {"to": 0})
        line = [x["text"] for x in h.ok("GET", f"/api/tasks/{t}")["queued"]]
        check(line == ["say message 3", "say message 1", "say message two, changed"] and status == 400 and status2 == 404,
              "three messages wait; one moved to the front and one changed, in that order", f"{line} {status} {status2}")
        # A waiting message leaves the line in the same step as its turn begins and the task works: no reading of the
        # task finds it idle with a turn running, or the message in neither place (before, both could be read
        # between the two, and the last message's turn was found still running here).
        between = []
        def drained(v):
            if v["task"]["state"] == "idle" and any(x["state"] == "running" for x in v["turns"]):
                between.append([x["state"] for x in v["turns"]])
            return idle(v) and not v["queued"] and len(v["turns"]) >= 6
        v = h.wait(t, drained, secs=60)
        sent = [x["prompt"] for x in v["turns"][-3:]]
        check(sent == ["say message 3", "say message 1", "say message two, changed"] and all(x["state"] == "done" for x in v["turns"][-3:])
              and not between,
              "the waiting messages went one a turn, in their order, and the task works while each one's turn runs",
              f"{sent} {[x['state'] for x in v['turns']]} {between[:3]}")
        moves = record_of(h, t, "prompt.queue.move")
        edits = record_of(h, t, "prompt.queue.edit")
        check(moves and moves[-1]["to"] == 0 and edits and edits[-1]["text"] == "say message two, changed",
              "a move and a change of a waiting message are written to the record", f"{moves} {edits}")
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "context 50000 silent\nsay no count"})
        v = h.wait(t, lambda v: idle(v) and "no count" in says(v), secs=30)
        ctx = json.loads(v["task"]["agent_report"]).get("context")
        check(ctx == {"used": 50000, "size": 1000000} and v["turns"][-1]["state"] == "done",
              "a program that does not say how full it is: its last answer's tokens of the model's window, and the turn ends", str(ctx))

    def part36():
        """a quick chat: no project of the person's, a scratch folder of its own, nothing to finish, and carried into a
        task on a project when it turns out to be work"""
        c = h.ok("POST", "/api/chats", {"prompt": "argv\nwritenow notes.md hello\nsay chat answered", "mode": "accept-edits"})
        cid = c["id"]
        v = h.wait(cid, idle)
        st = h.ok("GET", "/api/state")
        mine = [t for t in st["tasks"] if t["id"] == cid]
        check(v["chat"] and mine and mine[0]["chat"] and c["title"] == "argv"
              and all(p["kind"] != "chats" for p in st["projects"]) and v["project"]["path"] == str(home / "chats"),
              "a quick chat starts at once, in Workroom's own chats project, which is not listed among the person's projects",
              f"{c} {[p['name'] for p in st['projects']]}")
        wt = pathlib.Path(v["task"]["worktree"])
        check(wt.is_dir() and sorted(x.name for x in wt.iterdir() if x.name != ".git") == ["notes.md"]
              and "notes.md" in git(wt, "show", "--name-only", "--format=", "HEAD"),
              "the chat's scratch folder started empty, and what the agent wrote there is committed", str(list(wt.iterdir())))
        check(any("This is a quick chat" in x for x in says(v)), "the chat's agent is told it is a quick chat with no project")
        refused = {what: h.call("POST", f"/api/tasks/{cid}/{what}", {})[0] for what in ("merge", "update", "check")}
        check(set(refused.values()) == {409}, "a quick chat is never merged, updated or checked", str(refused))
        status, _ = h.call("POST", "/api/tasks", {"project_id": v["project"]["id"], "title": "x", "prompt": "y"})
        status2, _ = h.call("POST", "/api/chats", {"prompt": "  "})
        status5, d5 = h.call("POST", "/api/chats", {"prompt": "say x", "kind": "no-such-agent"})
        st = h.ok("GET", "/api/state")
        check(status == 400 and status2 == 400 and status5 == 400 and "can run" in d5.get("error", str(d5))
              and [k["word"] for k in st["chat_kinds"]] == ["claude"],
              "a task is not made in the chats' project by hand, a chat needs a prompt, and runs only an agent it is offered",
              f"{status} {status2} {status5} {d5} {st['chat_kinds']}")
        carry = h.ok("GET", f"/api/tasks/{cid}/carry")
        check(carry["title"] == "argv" and "Me: argv" in carry["prompt"] and "Agent: " in carry["prompt"]
              and "chat answered" in carry["prompt"] and carry["prompt"].rstrip().endswith("in this project:"),
              "what was said in the chat is carried into a new task's prompt", carry["prompt"][-300:])
        status3, _ = h.call("GET", f"/api/tasks/{new('Not a chat', 'say x')}/carry")
        t = h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "From the chat", "prompt": carry["prompt"] + "say carried", "from_chat": cid})
        v = h.task(cid)
        check(status3 == 400 and any(e["kind"] == "note" and e["data"].get("task") == t["id"] for e in v["events"])
              and record_of(h, cid, "chat.carry"), "the chat says which task it was carried into, and so does the record")
        status4, _ = h.call("POST", "/api/tasks", {"project_id": project["id"], "title": "x", "prompt": "y", "from_chat": t["id"]})
        check(status4 == 400, "only a quick chat is carried into a task")

    for part in (part36, part35, part34, part33, part32, part30, part29, part19, part20, part21, part23, part24, part25, part27, part28, part1, part22, part2, part3, part4, part5, part6, part8, part9, part14, part10, part11, part12, part17, part13, part15, part16, part18):
        try:
            part()
        except Exception as e:
            check(False, f"a part of the later checks could not run to its end: {(part.__doc__ or part.__name__)}", f"{type(e).__name__}: {str(e)[:300]}")
