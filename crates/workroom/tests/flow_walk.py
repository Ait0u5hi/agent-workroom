"""The flow check's the first walk (`flow`), in the same Workroom. What the parts share is in flowlib.py."""
import json, os, pathlib, signal, sqlite3, subprocess, time, urllib.request, urllib.error
from flowlib import check, git, idle, processes_of, record_of, says, until, Workroom, WORKROOM


def flow(h, home, repo):
    # 1. a project and a task
    status, _ = h.call("POST", "/api/projects", {"path": str(home)})
    check(status == 400, "a folder that is no git repository is refused as a project")
    seen = h.ok("POST", "/api/projects/check", {"path": str(home)})
    check(not seen["ok"] and seen["checks"][0]["name"] == "repository" and seen["checks"][0]["status"] == "fail",
          "the first-project check says why a folder cannot be a project", seen)
    seen = h.ok("POST", "/api/projects/check", {"path": str(repo)})
    check(seen["ok"] and not seen["already"] and seen["path"] == str(repo.resolve())
          and not h.ok("GET", "/api/state")["projects"], "a git repository passes the check, and checking adds nothing", seen)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})
    check(h.ok("POST", "/api/projects/check", {"path": str(repo)})["already"], "checked again, it is already a project")
    check(project["base_branch"] == "main", "the project is added with its checked-out branch as the base")
    prompt = "write hello.txt hi\nask Which word?|alpha|beta\nsay first turn done"
    task = h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "Say hello", "prompt": prompt})
    t1 = task["id"]
    check(task["state"] == "new", "a new task waits to be started")

    # 2. start: its own worktree, live output
    h.ok("POST", f"/api/tasks/{t1}/start")
    v = h.wait(t1, lambda v: v["permissions"])
    wt = pathlib.Path(v["task"]["worktree"])
    check(wt.is_dir() and (wt / "README.md").exists() and v["task"]["branch"].startswith("workroom/t"), "the task has a git worktree on a branch of its own")
    check(any(e["kind"] == "note" and "Sandbox ready" in e["data"]["text"] for e in v["events"]), "the session says what its sandbox is")
    # 3. a permission request, answered; a question, answered
    p = v["permissions"][0]
    check(p["tool"] == "Write" and p["input"]["file_path"].endswith("hello.txt"), "the agent's request to write is shown with its input")
    waiting = h.ok("GET", "/api/state")["waiting"]
    check([(w["permission_id"], w["task_id"], w["tool"]) for w in waiting] == [(p["id"], t1, "Write")] and waiting[0]["what"].endswith("hello.txt")
          and waiting[0]["title"] and waiting[0]["asked_ts"] > 0, "the state lists what waits on the person, across tasks, with what it is about", str(waiting))
    work = home / "sessions" / f"s{v['sessions'][0]['id']}" / "work"
    check(work.is_dir() and (work / "README.md").exists() and not (work / "hello.txt").exists() and not (wt / "hello.txt").exists(),
          "nothing is written before the answer")
    h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
    status, again = h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
    status2, _ = h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "deny"})
    answers = [e for e in h.ok("GET", f"/api/tasks/{t1}")["events"] if e["kind"] == "answer" and e["data"].get("permission_id") == p["id"]]
    check(status == 200 and again.get("already") and status2 == 409 and len(answers) == 1,
          "the same answer given twice (a double tap) is taken once, quietly; another answer after it is refused", f"{status} {again} {status2} {len(answers)}")
    v = h.wait(t1, lambda v: v["permissions"] and v["permissions"][0]["tool"] == "AskUserQuestion")
    q = v["permissions"][0]
    status, _ = h.call("POST", f"/api/permissions/{q['id']}/answer", {"decision": "allow"})
    check(status == 400, "a question cannot be allowed without an answer")
    h.ok("POST", f"/api/permissions/{q['id']}/answer", {"decision": "allow", "answers": {"Which word?": "beta"}})
    v = h.wait(t1, idle)
    check("the answer was: beta" in says(v), "the answer given in the page reached the agent")
    check((wt / "hello.txt").read_text() == "hi\n", "the file the agent wrote came back to the worktree")
    check(not (repo / "hello.txt").exists(), "the project folder itself is untouched")
    d = h.ok("GET", f"/api/tasks/{t1}/diff")
    check([f["path"] for f in d["files"]] == ["hello.txt"] and "+hi" in d["patch"], "the diff shows the change, committed on the task's branch")
    check(git(wt, "status", "--porcelain") == "", "the worktree is clean: Workroom committed the turn")

    # 3b. a follow-up resumes the same conversation; "always allow" is remembered; a denial reaches the agent
    h.ok("POST", f"/api/tasks/{t1}/prompt", {"text": "write second.txt two\nbash echo ran-in-sandbox"})
    v = h.wait(t1, lambda v: v["permissions"])
    check(v["permissions"][0]["asked_before"] == 0, "a turn's first request counts no request before it", str(v["permissions"][0].get("asked_before")))
    h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow_always"})
    v = h.wait(t1, lambda v: v["permissions"] and v["permissions"][0]["tool"] == "Bash")
    check(v["permissions"][0]["asked_before"] == 1, "the next request in the same turn counts the one before it, so the page can call it new",
          str(v["permissions"][0].get("asked_before")))
    h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny", "message": "no shell today"})
    v = h.wait(t1, idle)
    check("turn 2 of this conversation (resumed)" in says(v), "the follow-up continued the agent's own conversation")
    costs = [e["data"]["cost_usd"] for e in v["events"] if e["kind"] == "result"]
    check(costs == [0.001, 0.001], "each turn is charged what it added, not the resumed conversation's total", str(costs))
    check("not allowed to run it: no shell today" in says(v), "a denial and its reason reached the agent")
    h.ok("POST", f"/api/tasks/{t1}/prompt", {"text": "write third.txt three"})
    v = h.wait(t1, idle)
    check((wt / "third.txt").exists() and any(e["kind"] == "answer" and e["data"]["by"] == "rule" for e in v["events"]),
          "a tool allowed for the rest of the task is not asked about again")

    # 4. merge: the person's own button, with nothing of Workroom's in front of it
    v0 = h.task(t1)
    listed = next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t1)
    gone = {what: h.call("POST", f"/api/tasks/{t1}/{what}", {"text": "writenow no.txt no"})[0] for what in ("review", "sendback")}
    time.sleep(0.5)  # no turn may start: give one the time it would take to show
    v = h.task(t1)
    check(gone == {"review": 404, "sendback": 404} and len(v["turns"]) == len(v0["turns"]) and [s["role"] for s in v["sessions"]] == ["author"] and v["task"]["state"] == "idle"
          and "review" not in v and "review" not in listed and "review_current" not in listed and not (wt / "no.txt").exists(),
          "Workroom has no review of its own: there is no request that starts one or sends one back, no second session, and a task's view names none", f"{gone} {sorted(v)}")
    h.ok("POST", f"/api/tasks/{t1}/prompt", {"text": "writenow fixed.txt fixed"})
    v = h.wait(t1, idle)
    check((wt / "fixed.txt").exists() and "turn 4 of this conversation (resumed)" in says(v), "a change the person asks for after reading goes to the author, in its own conversation")
    t_r = h.new_task(project["id"], "writenow r.txt r", title="Read and finished", mode="accept-edits", start=True)
    v = h.wait(t_r, idle)
    wt_r = pathlib.Path(v["task"]["worktree"])
    status, said = h.call("POST", f"/api/tasks/{t_r}/merge", {})
    check(status == 400 and "`head`" in said.get("error", "") and h.task(t_r)["task"]["state"] == "idle" and not (repo / "r.txt").exists(),
          "Finish that does not name the commit the person looked at merges nothing and says what is missing", str(said))
    status, data = h.finish(t_r)
    assert status == 200, data
    check((repo / "r.txt").exists() and h.task(t_r)["task"]["state"] == "merged" and len(v["sessions"]) == 1 and len(v["turns"]) == 1,
          "a change the person finishes is merged into the base branch in the project folder: no agent read it first and none was asked to")
    check(git(repo, "log", "--format=%s", "-1").startswith(f"Merge task T{t_r}") and git(repo, "rev-parse", "HEAD").strip() == data["merge_commit"],
          "the merge is a merge commit of the project's own")
    status, data = h.finish(t1, anyway=True)
    assert status == 200, data
    merges = [e["detail"] for e in h.entries("task.merge", task=t1)]
    check((repo / "hello.txt").exists() and (repo / "fixed.txt").exists() and len(merges) == 1
          and {k for k in merges[0] if k != "org"} == {"branch", "into", "merge_commit", "head", "worktree_removed", "branch_removed"}
          and merges[0]["merge_commit"] == data["merge_commit"] and merges[0]["worktree_removed"] and merges[0]["branch_removed"],
          "the record's entry of a merge says what was merged into what and what was cleared away after it, and names no review; a page of an earlier version that still sends `anyway` is answered the same",
          str(merges))

    # 4b. a finished task takes more work: a question leaves it finished, a change reopens it from the base branch
    tip = git(repo, "rev-parse", "HEAD").strip()
    turns_before = len(h.task(t_r)["turns"])
    h.ok("POST", f"/api/tasks/{t_r}/prompt", {"text": "say it is all merged"})
    v = h.wait(t_r, lambda v: v["task"]["state"] == "merged" and len(v["turns"]) == turns_before + 1 and v["turns"][-1]["state"] != "running")
    reopened = record_of(h, t_r, "task.reopen")
    notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
    check("it is all merged" in says(v) and len(reopened) == 1 and reopened[0]["was"] == "merged" and reopened[0]["base_sha"] == tip
          and any(n.startswith("Reopened.") for n in notes) and any("stays finished" in n for n in notes)
          and git(wt_r, "rev-parse", "HEAD").strip() == tip and (wt_r / "hello.txt").exists(),
          "a message to a finished task reopens it from the base branch's tip; when nothing changed it is finished again", str(notes[-3:]))
    h.ok("POST", f"/api/tasks/{t_r}/prompt", {"text": "writenow __pycache__/r.cpython-312.pyc built"})
    v = h.wait(t_r, lambda v: v["task"]["state"] in ("merged", "idle") and len(v["turns"]) == turns_before + 2 and v["turns"][-1]["state"] != "running")
    check(v["task"]["state"] == "merged" and git(wt_r, "rev-parse", "HEAD").strip() == tip,
          "a turn that leaves only build output its commits leave out (a __pycache__ a test run wrote) leaves the finished task finished",
          v["task"]["state"])
    h.ok("POST", f"/api/tasks/{t_r}/prompt", {"text": "writenow more.txt more"})
    v = h.wait(t_r, idle)
    d = h.ok("GET", f"/api/tasks/{t_r}/diff")
    check(v["task"]["state"] == "idle" and v["task"]["base_sha"] == tip and [f["path"] for f in d["files"]] == ["more.txt"],
          "a change to a finished task is a new change on top of what was merged, and waits for the person", str([f["path"] for f in d["files"]]))
    assert h.finish(t_r, anyway=True)[0] == 200
    check((repo / "more.txt").exists() and h.task(t_r)["task"]["state"] == "merged" and len(record_of(h, t_r, "task.merge")) == 2,
          "and it is finished again with a merge of its own")
    t_d = h.new_task(project["id"], "writenow d.txt d", title="Discarded then wanted", mode="accept-edits", start=True)
    v = h.wait(t_d, idle)
    wt_d = pathlib.Path(v["task"]["worktree"])
    h.ok("POST", f"/api/tasks/{t_d}/discard")
    gone = not wt_d.exists()
    h.ok("POST", f"/api/tasks/{t_d}/prompt", {"text": "writenow e.txt e"})
    v = h.wait(t_d, idle)
    check(gone and (wt_d / "d.txt").exists() and (wt_d / "e.txt").exists() and record_of(h, t_d, "task.reopen")[0]["worktree_made_again"] is True,
          "a discarded task takes a message too: its worktree comes back on its branch, with its work")
    h.ok("POST", f"/api/tasks/{t_d}/discard")

    # 5. two tasks at once, each in its own worktree and fence
    a = h.new_task(project["id"], "write a.txt A\nsleep 1\nbash ls", title="A")
    b = h.new_task(project["id"], "write b.txt B\nsleep 1\nbash ls", title="B")
    h.ok("POST", f"/api/tasks/{a}/start"); h.ok("POST", f"/api/tasks/{b}/start")
    va, vb = h.wait(a, lambda v: v["permissions"]), h.wait(b, lambda v: v["permissions"])
    check(va["task"]["state"] == "working" and vb["task"]["state"] == "working", "two tasks run at the same time")
    for tid, v in ((a, va), (b, vb)):
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})
    for tid in (a, b):
        v = h.wait(tid, lambda v: v["permissions"] and v["permissions"][0]["tool"] == "Bash")
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})
    va, vb = h.wait(a, idle), h.wait(b, idle)
    wa, wb = pathlib.Path(va["task"]["worktree"]), pathlib.Path(vb["task"]["worktree"])
    check((wa / "a.txt").exists() and not (wa / "b.txt").exists() and (wb / "b.txt").exists() and not (wb / "a.txt").exists(),
          "each task's files are in its own worktree only")
    ls_a = [e["data"]["text"] for e in va["events"] if e["kind"] == "tool_result"][-1]
    check("a.txt" in ls_a and "b.txt" not in ls_a and "hello.txt" in ls_a, "inside its sandbox an agent sees its own work copy and not the other task's", ls_a)

    # 5b. the sandbox: no network without a listed place, and no host files
    user_home = os.path.expanduser("~")
    s = h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "Sandbox", "mode": "accept-edits",
                                    "prompt": f"net example.com 443\nbash cat {repo}/README.md; echo cat-ended\nbash ls -a {user_home}; echo ls-ended"})["id"]
    h.ok("POST", f"/api/tasks/{s}/start")
    for _ in range(2):
        v = h.wait(s, lambda v: v["permissions"])
        pid = v["permissions"][0]["id"]
        h.ok("POST", f"/api/permissions/{pid}/answer", {"decision": "allow"})
        h.wait(s, lambda v: not any(p["id"] == pid for p in v["permissions"]))
    v = h.wait(s, idle)
    # The sandbox has its bridge for Workroom's own message tools (messages.reach is "project" by default), so the
    # proxy is there to refuse: with messages off there is no bridge at all (`messages` below).
    check("proxy said: HTTP/1.1 403 Forbidden" in says(v), "with no place listed the agent reaches no place: the proxy refuses it", str(says(v)))
    outs = [e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result"]
    cat_out, ls_out = outs[-2], outs[-1]
    mine = set(os.listdir(user_home))
    seen = {line.strip() for line in ls_out.splitlines()} - {".", "..", "ls-ended"}
    check("cat-ended" in cat_out and "No such file" in cat_out and "throwaway" not in cat_out and "ls-ended" in ls_out and len(mine) > 0 and not (seen & mine),
          "the agent cannot read the project folder or the person's home from its sandbox", f"cat: {cat_out!r} ls saw of the real home: {sorted(seen & mine)[:5]}")

    # 6. stop a session
    st = h.new_task(project["id"], "writenow kept.txt kept\nsleep 120\nsay never", title="Stop me", start=True)
    h.wait(st, lambda v: any(e["kind"] == "tool_result" for e in v["events"]))
    before = processes_of(home, h)
    h.ok("POST", f"/api/tasks/{st}/stop")
    v = h.wait(st, idle)
    check(v["turns"][-1]["state"] == "stopped" and "never" not in says(v), "a stopped turn ends as stopped")
    check(len(before) > 0 and processes_of(home, h) == [], "stopping leaves none of the session's processes", str(processes_of(home, h)))
    check((pathlib.Path(v["task"]["worktree"]) / "kept.txt").exists(), "what the agent had written before the stop is kept")

    # 6b. kill Workroom while a turn runs, start it again
    k = h.new_task(project["id"], "writenow before-kill.txt x\nsleep 120", title="Survive a kill", start=True)
    h.wait(k, lambda v: any(e["kind"] == "tool_result" for e in v["events"]))
    check(len(processes_of(home, h)) > 0, "before the kill the agent's processes are there")
    h.kill(signal.SIGKILL)
    until(lambda: not processes_of(home), "the killed Workroom's processes to end", 10, 0.1)
    check(processes_of(home) == [], "after Workroom is killed no process of its sessions is left", str(processes_of(home)))
    h2 = Workroom(home).start()
    h.proc, h.url = h2.proc, h2.url
    state = h.ok("GET", "/api/state")
    check(len(state["tasks"]) == 7 and len(state["projects"]) == 1, "after the restart the projects and tasks are still there")
    v = h.task(k)
    check(v["task"]["state"] == "idle" and v["turns"][-1]["state"] == "interrupted", "the turn that was running is marked interrupted")
    # The bell tells of it, once, as a turn cut by the restart (not as one that ended and waits for the person); the
    # state's list says the same of the item's last turn, which the page words as interrupted.
    cut = [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == k]
    check([(n["kind"], n["key"]) for n in cut] == [("interrupted", f"interrupted-{v['turns'][-1]['id']}")] and "interrupted by a restart" in cut[0]["title"]
          and "follow-up" in cut[0]["body"], "the bell tells that the restart cut the turn", json.dumps(cut)[:400])
    check(next(t for t in state["tasks"] if t["id"] == k)["last_turn"]["state"] == "interrupted", "the state's list says the item's last turn was interrupted")
    check(not [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == st], "a turn the person stopped tells the bell nothing")
    d = h.ok("GET", f"/api/tasks/{k}/diff")
    check([f["path"] for f in d["files"]] == ["before-kill.txt"], "what the agent had written before the kill was brought back and committed")
    check(len(h.task(t1)["events"]) > 20 and "+hi" in h.ok("GET", f"/api/tasks/{t1}/diff")["patch"], "history and diffs of earlier tasks are still there")
    h.ok("POST", f"/api/tasks/{k}/prompt", {"text": "say back again"})
    v = h.wait(k, idle)
    check("turn 2 of this conversation (resumed)" in says(v) and "back again" in says(v), "after the restart the session is resumed in its own conversation")

    # 6c. Workroom stops while it writes an entry: the next start cuts the part that reached the file, keeps it beside
    # the record, and says so in the record.
    h.kill(signal.SIGKILL)
    ledger = home / "record" / "ledger.ndjson"
    last = json.loads(ledger.read_text().splitlines()[-1])
    cut = {"seq": last["seq"] + 1, "ts": last["ts"], "org": "local", "actor": "workroom", "action": "flow.cut_short",
           "subject": "record", "detail": {}, "prev_hash": last["hash"]}
    whole = subprocess.run([WORKROOM, "record", "hash", "--entry"], input=json.dumps(cut), capture_output=True, text=True).stdout.strip()
    con = sqlite3.connect(home / "workroom.db")
    con.execute("INSERT OR REPLACE INTO ledger_intent (one, seq, hash, line) VALUES (1, ?, ?, ?)", (cut["seq"], json.loads(whole)["hash"], whole))
    con.commit(); con.close()
    with open(ledger, "a") as f:
        f.write(whole[:len(whole) // 2])
    r = subprocess.run([WORKROOM, "record", "verify", "--home", str(home)], capture_output=True, text=True)
    check(r.returncode == 3, "a line cut short by a stop shows while Workroom is stopped", r.stdout[-300:])
    h2 = Workroom(home).start()
    h.proc, h.url = h2.proc, h2.url
    ver = h.ok("GET", "/api/record/verify")
    fixed = [e for e in h.entries() if e["action"] in ("record.repair", "flow.cut_short")]
    check(ver["ok"] and [e["action"] for e in fixed] == ["record.repair"] and fixed[0]["detail"]["entry"] == cut["seq"]
          and (home / "record" / f"ledger.ndjson.cut-{cut['seq']}").read_text() == whole[:len(whole) // 2],
          "starting again cuts that line, keeps its bytes beside the record, and writes what it did", str(ver["problems"]) + str(fixed))

    # 7. the record
    ver = h.ok("GET", "/api/record/verify")
    check(ver["ok"] and ver["entries"] == ver["anchored"] and ver["entries"] > 60, "the record checks out, every entry matched against the second copy", str(ver))
    listed = {a["name"]: a for a in h.ok("GET", "/api/record/actions")["actions"]}
    unlisted = sorted({e["action"] for e in h.entries()} - set(listed))
    check(not unlisted and len(listed) > 100 and all(a["words"] and a["writer"] in ("workroom", "record", "old") for a in listed.values()),
          "every action in the record is in the list of actions the page says entries with, each with its words", str(unlisted))
    r = subprocess.run([WORKROOM, "record", "verify", "--home", str(home)], capture_output=True, text=True)
    check(r.returncode == 0, "`workroom record verify` passes on the same record", r.stdout[-300:] + r.stderr[-300:])
    shown = h.ok("GET", "/api/record/verify")["command"]
    r = subprocess.run(["sh", "-c", shown], capture_output=True, text=True, cwd="/")
    check(r.returncode == 0 and "RESULT: INTACT" in r.stdout, "the check command that the page shows runs as it is shown, from any folder", shown + " " + r.stderr[-200:])
    actions = {e["action"] for e in h.entries()}
    want = {"workroom.start", "project.add", "task.create", "task.start", "session.sandbox", "prompt.send", "permission.ask", "permission.answer",
            "permission.rule", "work.takeback", "work.commit", "turn.end", "task.merge",
            "session.stop", "workroom.recover"}
    check(want <= actions, "every step is in the record", f"missing: {sorted(want - actions)}")
    mine = [e["action"] for e in h.entries(task=t1)]
    check(mine[0] == "task.create" and mine[-1] == "task.merge" and "permission.answer" in mine, "a task's own entries can be read in order")
    # a tampered record is caught
    ledger = home / "record" / "ledger.ndjson"
    text = ledger.read_text()
    ledger.write_text(text.replace('"decision":"deny"', '"decision":"allow"', 1))
    check(not h.ok("GET", "/api/record/verify")["ok"], "an edited record line is caught by the check")
    ledger.write_text(text)
    check(h.ok("GET", "/api/record/verify")["ok"], "and the untouched record checks out again")
    # asked again with nothing changed, the last check's answer is given again; an edit of the same size whose
    # modification time is put back is still caught, since its status-change time moved
    first = h.ok("GET", "/api/record/verify")
    time.sleep(1.1)  # the record check's time is in whole seconds: a fresh check must come a second later
    again = h.ok("GET", "/api/record/verify")
    fresh = h.ok("GET", "/api/record/verify?fresh=1")
    check(again["checked_ts"] == first["checked_ts"] and fresh["checked_ts"] > first["checked_ts"] and fresh["ok"],
          "the page's repeated record check is answered from the last one while nothing changed, and `fresh` checks again", f"{first} {again} {fresh}")
    h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "One more entry", "prompt": "say hi"})
    added = h.ok("GET", "/api/record/verify")
    check(fresh["whole"] and added["ok"] and not added["whole"] and added["entries"] == fresh["entries"] + 1 == added["anchored"],
          "after an entry is added the next check works out only that entry, going on from the last intact one", f"{fresh} {added}")
    text = ledger.read_text()
    st = ledger.stat()
    ledger.write_text(text.replace('"decision":"deny"', '"decision":"DENY"', 1))
    os.utime(ledger, ns=(st.st_atime_ns, st.st_mtime_ns))
    check(ledger.stat().st_size == st.st_size and not h.ok("GET", "/api/record/verify")["ok"],
          "an edit of the same size with its time put back is caught too")
    ledger.write_text(text)
    check(h.ok("GET", "/api/record/verify")["ok"], "and the record checks out once it is put back")

    # the page's own guard: only this machine, only JSON from its own page
    status, _ = h.call("GET", "/api/state", headers={"Host": "evil.example"})
    check(status == 403, "a request addressed to another host name is refused")
    status, _ = h.call("POST", "/api/tasks", {"project_id": 1, "title": "x", "prompt": "y"}, headers={"Origin": "http://evil.example"})
    check(status == 403, "a change from another site's page is refused")
    with urllib.request.urlopen(h.url + "/") as r:
        page = r.read().decode()
        check("<title>Workroom</title>" in page and "script-src 'self'" in r.headers.get("Content-Security-Policy", ""), "the page is served with its content rules")
