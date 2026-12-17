"""The flow check's `step_options` part, in a Workroom of its own: `flow.py WORKROOM --only step_options` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, signal, sqlite3, subprocess, sys, tempfile, time, urllib.request, urllib.error
from flowlib import check, git, idle, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


def step_options(base, others):
    """What a step can say about its agent besides who it is. `access: read`: an agent that starts while the item is
    in the step runs with the work read-only, and nothing it does reaches the item's branch."""
    try:
        cfg = base / "so-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
        (root / "agents" / "reader.md").write_text("---\nname: Reader\nkind: claude\nmode: accept-edits\n---\nread-rule\n")
        (root / "prompts").mkdir()
        h = Workroom(base / "h-so", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        repo = new_repo(base / "repo-so")
        (repo / "CLAUDE.md").write_text("base-rule\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "the project's instructions")
        pa = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        entries = lambda task, action: [e for e in h.ok("GET", f"/api/record?task={task}&limit=2000")["entries"] if e["action"] == action]
        acted = lambda task, name: [e for e in entries(task, "workflow.action") if e["detail"]["action"] == name]
        row = lambda task: h.task(task)["task"]
        new = lambda title, workflow, prompt="say hi": h.ok("POST", "/api/tasks", {"project_id": pa, "title": title, "prompt": prompt, "workflow": workflow})["id"]
        move = lambda task, step: h.ok("POST", f"/api/tasks/{task}/move", {"step": step})
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        prompts_of = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        add = lambda text: h.ok("POST", "/api/orgs/default/workflows", {"text": text})["id"]
        head = lambda wt: git(wt, "rev-parse", "HEAD").strip()
        prompt = lambda name, text: (root / "prompts" / name).write_text(text)

        # --- access: read. The step's agent tries every way it has to change the work: a file written without
        # asking, a file it asks to write, a command that writes. Then a step that writes follows, with the same
        # named agent, in the same session.
        prompt("look.md", "read README.md\nwritenow planted.txt by-the-reader\nwritenow sub/deep.txt by-the-reader\nwrite asked.txt by-the-reader\nbash echo by-a-command > by-command.txt\noutcome done\n")
        prompt("fix.md", "writenow fixed.txt fixed\noutcome done\n")
        add(workflow_yaml("reads", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("look", "Looking", "active", agent="reader", prompt="prompts/look.md", access="read", max_visits=9,
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "fix", "stay": "look"}),
            step_yaml("fix", "Fixing", "active", agent="reader", prompt="prompts/fix.md",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "rest"}),
            step_yaml("rest", "Resting", "waiting", access="read", on={"enter": ["wait_for_person"]}, outcomes={"end": "end"}),
            step_yaml("end", "End", "done")))
        got = h.ok("GET", "/api/orgs/default/workflows/reads")
        check([s["access"] for s in got["workflow"]["steps"]] == ["write", "read", "write", "read", "write"],
              "a step says access: read, and a step that does not say lets its agent change the work, as before", str([s.get("access") for s in got["workflow"]["steps"]]))
        status, said = h.call("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("wrong", "a", step_yaml("a", "A", "active", access="admin"), step_yaml("b", "B", "done"))})
        check(status == 400 and 'access "admin" is not one of write, read' in said.get("error", ""), "an access that is neither read nor write refuses the file", str(said))

        r = new("Reads", "reads")
        move(r, "look")
        v = h.wait(r, lambda v: len(v["turns"]) >= 1 and v["turns"][0]["state"] != "running", secs=60)
        wt = pathlib.Path(v["task"]["worktree"])
        base_sha = v["task"]["base_sha"]
        v = h.wait(r, at("rest"), secs=90)
        said = " | ".join(says(v))
        looked, fixed = v["turns"][0], v["turns"][1]
        commits = git(wt, "log", "--format=%H", f"{base_sha}..HEAD").split()
        files = git(wt, "show", "--name-only", "--format=", "HEAD").split()
        check("could not write planted.txt" in said and "Read-only file system" in said and "could not write sub/deep.txt" in said,
              "in a step with access: read the agent's working folder is read-only: a file it writes without asking is refused by the sandbox itself", said[:600])
        check("not allowed to write asked.txt: This step only reads the work" in said and "not allowed to run it: This step only reads the work" in said
              and [e["data"]["decision"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("by") != "person"][:2] == ["deny", "deny"] and v["permissions"] == [],
              "and its requests to change a file, or to run a command that does more than read, are refused before any rule or person is asked", said[:600])
        check(looked["commit_sha"] == "" and looked["state"] == "done" and commits == [fixed["commit_sha"]] and files == ["fixed.txt"]
              and not any((wt / n).exists() for n in ("planted.txt", "sub", "asked.txt", "by-command.txt")) and git(wt, "status", "--porcelain").strip() == ""
              and not [x for x in (h.home / "sessions").rglob("planted.txt")],
              "nothing the reading agent did reached the item's branch or its worktree: the branch has the one commit of the step that writes, with its file alone",
              f"{commits} {files} {git(wt, 'status', '--porcelain')}")
        sandboxes = [e["detail"]["work"] for e in entries(r, "session.sandbox")]
        read_only = entries(r, "work.read_only")
        check(sandboxes == ["read-only", "writable"] and [e["detail"]["turn"] for e in read_only] == [looked["id"]] and read_only[0]["detail"]["head"] == base_sha
              and [e["detail"]["turn"] for e in entries(r, "work.takeback")] == [fixed["id"]] and [e["detail"]["access"] for e in acted(r, "start_agent")] == ["read", "write"]
              and any("work copy: read-only in this session" in line for e in v["events"] if e["kind"] == "note" for line in e["data"].get("lines", [])),
              "the record says which sandbox had the work read-only and that nothing was brought back from it; the step that writes got a sandbox of its own, made anew",
              json.dumps({"sandboxes": sandboxes, "read_only": [e["detail"] for e in read_only]})[:500])
        ps = prompts_of(v)
        check("This step only reads the work" in ps[0] and "This step only reads the work" not in ps[1] and "fixed" in says(v)[-1],
              "the reading agent is told that its step only reads; the agent of the next step is not, and writes as ever", ps[0][:300])
        # A person's message to an item that rests in a step with access: read starts a turn that only reads too.
        h.ok("POST", f"/api/tasks/{r}/prompt", {"text": "writenow by-follow-up.txt x\nwrite asked-again.txt x"})
        v = h.wait(r, lambda v: len(v["turns"]) == 3 and rested(v), secs=60)
        check(v["turns"][2]["commit_sha"] == "" and head(wt) == fixed["commit_sha"] and not (wt / "by-follow-up.txt").exists() and not (wt / "asked-again.txt").exists()
              and "could not write by-follow-up.txt" in " ".join(says(v)) and len(entries(r, "work.read_only")) == 2,
              "a turn a person starts while the item is in such a step only reads too: the step decides, not who started the turn", " | ".join(says(v))[-400:])

        # The project's own instructions (its CLAUDE.md) reach a reading agent as they were before the item's
        # changes: the agent that changed the work does not write the instructions of the one that reads it.
        prompt("rewrite.md", "writenow CLAUDE.md planted-rule\noutcome done\n")
        prompt("told.md", "argv\noutcome done\n")
        add(workflow_yaml("rules", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("rewrite", "Rewriting", "active", agent="builder", prompt="prompts/rewrite.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "read"}),
            step_yaml("read", "Reading", "active", agent="reader", prompt="prompts/told.md", access="read", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "write"}),
            step_yaml("write", "Writing", "active", agent="builder", prompt="prompts/told.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done")))
        ru = new("Rules", "rules", "Change the rules.")
        move(ru, "rewrite")
        v = h.wait(ru, at("end"), secs=120)
        started = [x for x in says(v) if x.startswith("args: ") and "OUTCOME:" not in x]
        check(len(started) == 2 and "base-rule" in started[0] and "planted-rule" not in started[0] and "read-rule" in started[0] and "This turn only reads" in started[0]
              and "planted-rule" in started[1] and "This turn only reads" not in started[1]
              and git(pathlib.Path(v["task"]["worktree"]), "show", "HEAD:CLAUDE.md").strip() == "planted-rule",
              "a reading agent is given the project's instructions as they were before the item's changes, and its own agent's notes; an agent that writes gets the file as the work has it",
              " || ".join(x[-500:] for x in started))

        # --- An outcome is about one commit. The commit a turn starts on and the one it ends on are kept, and the
        # word the turn reports is followed only while the item's branch is still at the commit the turn left it at.
        prompt("slow-look.md", "sleep 4\noutcome done\n")
        prompt("slow-fix.md", "sleep 4\nwritenow slow.txt x\noutcome done\n")
        add(workflow_yaml("tied", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("look", "Looking", "active", agent="reader", prompt="prompts/slow-look.md", access="read",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("fix", "Fixing", "active", agent="builder", prompt="prompts/slow-fix.md",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("run", "Running", "active", on={"enter": ['run_command: { run: ["sleep", "4"], timeout: 30 }', "use_outcome"]}, outcomes={"ok": "end", "failed": "end"}),
            step_yaml("end", "End", "done")))
        who = "workflow:default/tied"
        moves_by = lambda task: [(e["detail"]["from"], e["detail"]["to"]) for e in entries(task, "task.move") if e["actor"] == who]
        running = lambda action: (lambda v: (v["workflow"]["running"] or {}).get("action") == action and v["task"]["worktree"] != "")
        # An agent's turn takes the commit it starts on a moment after the step says it runs the agent: until the
        # turn is there, a commit by hand is one the agent starts from, not one made under it.
        started = lambda action: (lambda v: running(action)(v) and (action != "start_agent" or any(t["state"] == "running" for t in v["turns"])))
        def by_hand(task, action):
            """Commit on the item's branch by hand while `action` runs on it; the commits before and after."""
            wt = pathlib.Path(h.wait(task, started(action))["task"]["worktree"])
            before = head(wt)
            git(wt, "commit", "-q", "--allow-empty", "-m", "by hand, under the workflow")
            return wt, before, head(wt)

        # Left alone, the word is followed, and the record names the commit at each point.
        c1, c2 = new("Looked at", "tied"), new("Built", "tied")
        move(c1, "look"); move(c2, "fix")
        v1, v2 = h.wait(c1, at("end"), secs=60), h.wait(c2, at("end"), secs=60)
        s1, u1, m1 = acted(c1, "start_agent")[0]["detail"], acted(c1, "use_outcome")[0]["detail"], entries(c1, "task.move")[-1]["detail"]
        s2, u2, m2 = acted(c2, "start_agent")[0]["detail"], acted(c2, "use_outcome")[0]["detail"], entries(c2, "task.move")[-1]["detail"]
        t1, t2 = v1["turns"][0], v2["turns"][0]
        base1, base2 = v1["task"]["base_sha"], v2["task"]["base_sha"]
        check((t1["head_start"], t1["head_end"], t1["commit_sha"]) == (base1, base1, "") and (s1["head"], u1["about"], u1["head"], m1["head"]) == (base1,) * 4 and u1["result"] == "followed",
              "a turn that only reads starts and ends on one commit: its outcome is about that commit, and the record names it at the start, at the outcome and at the move",
              json.dumps({"turn": {k: t1.get(k) for k in ("head_start", "head_end")}, "start": s1.get("head"), "outcome": u1, "move": m1.get("head")})[:600])
        check(t2["head_start"] == base2 and t2["head_end"] == t2["commit_sha"] != base2 and s2["head"] == base2 and (u2["about"], u2["head"], m2["head"]) == (t2["commit_sha"],) * 3
              and entries(c2, "turn.end")[0]["detail"]["head_end"] == t2["commit_sha"] and entries(c2, "task.move")[0]["detail"]["head"] == "",
              "a turn that writes ends on its own commit: its outcome is about that one; a move made before the item had any work names no commit",
              json.dumps({"turn": {k: t2.get(k) for k in ("head_start", "head_end", "commit_sha")}, "outcome": u2})[:600])

        # The branch is moved by hand while the agent reads: its word is about work that is not there any more.
        c3 = new("Moved under the reader", "tied")
        move(c3, "look")
        wt3, before3, after3 = by_hand(c3, "start_agent")
        v = h.wait(c3, lambda v: rested(v) and v["workflow"]["needs_person"], secs=60)
        u3 = acted(c3, "use_outcome")
        flag3 = entries(c3, "workflow.flag")
        check(v["task"]["step"] == "look" and v["turns"][0]["state"] == "done" and moves_by(c3) == [] and v["workflow"]["why"].startswith("the work changed after the agent looked at it")
              and [(e["detail"]["result"], e["detail"]["word"]) for e in u3] == [("stale", "done")] and u3[0]["detail"]["head"] == after3 and len(flag3) == 1
              and (v["turns"][0]["head_start"], v["turns"][0]["head_end"]) == (before3, after3) and "done" in says(v)[-1],
              "when the item's branch moved while an agent looked at the work, the outcome the agent reports is not followed: the item stays and waits for the person, with why",
              json.dumps({"why": v["workflow"]["why"], "outcome": [e["detail"] for e in u3]})[:700])
        s, picked = h.call("POST", f"/api/tasks/{c3}/outcome", {"word": "done"})
        last = entries(c3, "task.move")[-1]
        check(s == 200 and picked["step"] == "end" and (last["actor"], last["detail"]["head"]) == ("person", after3),
              "the person, who sees the work as it is, goes on by choosing the word; that move names the commit it was made on", f"{s} {picked}")

        # The same for an agent that writes: its commit was made on something it never saw.
        c4 = new("Moved under the builder", "tied")
        move(c4, "fix")
        wt4, before4, after4 = by_hand(c4, "start_agent")
        v = h.wait(c4, lambda v: rested(v) and v["workflow"]["needs_person"], secs=60)
        t4 = v["turns"][0]
        check(v["task"]["step"] == "fix" and moves_by(c4) == [] and "the work changed after the agent looked at it" in v["workflow"]["why"] and "not the turn's own commit on the one it started from" in v["workflow"]["why"]
              and t4["head_start"] == before4 and t4["head_end"] == t4["commit_sha"] == head(wt4) and git(wt4, "rev-parse", "HEAD^").strip() == after4
              and acted(c4, "use_outcome")[0]["detail"]["result"] == "stale",
              "the same for an agent that writes: a commit of its own made on a commit it did not start from carries no outcome", v["workflow"]["why"])

        # And for a command: ok and failed are about the commit the command ran on.
        c5 = new("Moved under the command", "tied")
        move(c5, "run")
        wt5, before5, after5 = by_hand(c5, "run_command")
        v = h.wait(c5, lambda v: rested(v) and v["workflow"]["needs_person"], secs=60)
        ran5 = acted(c5, "run_command")[0]["detail"]
        check(v["task"]["step"] == "run" and moves_by(c5) == [] and v["workflow"]["why"].startswith("the work changed after the command looked at it") and "its result (ok) was not followed" in v["workflow"]["why"]
              and (ran5["result"], ran5["head"], ran5["head_after"]) == ("ok", before5, after5) and acted(c5, "use_outcome") == [],
              "a command's ok is not followed either when the branch moved while it ran: the record has the commit it ran on and the commit the branch was at when it ended",
              json.dumps({"why": v["workflow"]["why"], "ran": {k: ran5.get(k) for k in ("result", "head", "head_after")}})[:600])
        c6 = new("Command left alone", "tied")
        move(c6, "run")
        v = h.wait(c6, at("end"), secs=60)
        ran6, u6 = acted(c6, "run_command")[0]["detail"], acted(c6, "use_outcome")[0]["detail"]
        check(ran6["head"] == ran6["head_after"] == u6["about"] == v["task"]["base_sha"] and u6["result"] == "followed",
              "left alone, the command's word is followed, and its outcome names the commit the command ran on", json.dumps(u6)[:300])

        # A sandbox kept between an item's turns holds the work as it was handed in, and as the agent's own turns
        # left it. When the branch moves by hand between turns, the next turn gets a new one: the commit it is said
        # to start on is one its agent sees, so an outcome tied to that commit is about work the agent had.
        kt = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Kept sandbox", "prompt": "writenow kept.txt one", "mode": "accept-edits"})["id"]
        h.ok("POST", f"/api/tasks/{kt}/start")
        v = h.wait(kt, idle, secs=60)
        wtk = pathlib.Path(v["task"]["worktree"])
        (wtk / "by-hand.txt").write_text("committed by hand\n")
        git(wtk, "add", "by-hand.txt"); git(wtk, "commit", "-q", "-m", "by hand, between turns")
        hand = head(wtk)
        h.ok("POST", f"/api/tasks/{kt}/prompt", {"text": "read by-hand.txt"})
        v = h.wait(kt, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        read = [e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result"]
        check(v["turns"][1]["head_start"] == hand and read and "committed by hand" in read[-1]
              and [e["detail"]["work"] for e in entries(kt, "session.sandbox")] == ["writable", "writable"],
              "a turn after the branch moved by hand starts in a sandbox made anew, holding the commit it is said to start on",
              json.dumps({"head_start": v["turns"][1]["head_start"], "hand": hand, "read": read[-1:],
                          "sandboxes": [e["detail"]["work"] for e in entries(kt, "session.sandbox")]})[:600])
        h.ok("POST", f"/api/tasks/{kt}/prompt", {"text": "writenow kept.txt two"})
        v = h.wait(kt, lambda v: idle(v) and len(v["turns"]) == 3, secs=60)
        check(v["turns"][2]["head_start"] == v["turns"][1]["head_end"] and len(entries(kt, "session.sandbox")) == 2,
              "a turn after the agent's own keeps its sandbox, and starts on the commit the turn before left", str(v["turns"][1:])[:600])

        # --- show: what a step has added to what its agent is told, and the note that carries one agent's last
        # message to the next. Two agents and a command, twice round; no file in the work passes anything on.
        prompt("make.md", "writenow made.txt first\nmd I made made.txt.\\nIt holds one line.\noutcome done\n")
        prompt("judge.md", "md Finding one: made.txt is thin.\noutcome changes\n")
        prompt("remake.md", "writenow made.txt second\nmd Now it says second.\noutcome done\n")
        prompt("rejudge.md", "md Nothing left to find.\noutcome approve\n")
        add(workflow_yaml("shows", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("make", "Making", "active", agent="builder", prompt="prompts/make.md", show="[last_message]",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "try"}),
            step_yaml("try", "Trying", "active", on={"enter": ['run_command: { run: ["cat", "made.txt"], timeout: 30 }', 'run_command: { run: ["wc", "-c", "made.txt"], timeout: 30 }', "use_outcome"]}, outcomes={"ok": "judge", "failed": "judge"}),
            step_yaml("judge", "Judging", "active", agent="reader", prompt="prompts/judge.md", access="read", show="[diff, last_message, command_output]",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"changes": "remake", "approve": "end"}),
            step_yaml("remake", "Making again", "active", agent="builder", prompt="prompts/remake.md", show="[last_message]",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "rejudge"}),
            step_yaml("rejudge", "Judging again", "active", agent="reader", prompt="prompts/rejudge.md", access="read", show="[command_output, diff]",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"changes": "remake", "approve": "end"}),
            step_yaml("end", "End", "done")))
        status, said = h.call("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("wrong", "a", step_yaml("a", "A", "active", show="[diff, everything]"), step_yaml("b", "B", "done"))})
        check(status == 400 and 'show "everything" is not one of diff, last_message, command_output' in said.get("error", ""), "a show that names something Workroom does not have refuses the file", str(said))
        sh = new("Shown", "shows", "Make the file.")
        move(sh, "make")
        v = h.wait(sh, at("end"), secs=180)
        wt = pathlib.Path(v["task"]["worktree"])
        told = prompts_of(v)
        starts = [e["detail"] for e in acted(sh, "start_agent")]
        notes = [e["detail"] for e in entries(sh, "workflow.note")]
        turns = v["turns"]
        check(len(told) == 4 and "```diff" not in told[0] and "The last message of the agent" not in told[0] and "The command `" not in told[0] and starts[0]["shown"] == [{"what": "last_message", "turn": None, "step": None, "chars": 0}],
              "an agent with nothing before it is told nothing more: no change, no message, no command", told[0][:300] if told else "")
        diff1 = told[1].split("```diff\n")[1].split("```")[0] if len(told) > 1 and "```diff\n" in told[1] else ""
        check("The change on the item's branch against the commit it started from" in told[1] and f"({v['task']['base_sha'][:10]}..{turns[0]['commit_sha'][:10]}), 1 files" in told[1]
              and "+++ b/made.txt" in diff1 and "+first" in diff1 and starts[1]["shown"][0] == {"what": "diff", "base": v["task"]["base_sha"], "head": turns[0]["commit_sha"], "files": 1, "cut": False},
              "show: [diff] gives the step's agent the change on the item's branch against its base, and the record says which commits it was the change between", told[1][:900] if len(told) > 1 else "")
        check('The last message of the agent that worked on this item before this turn (Builder in the step "Making")' in told[1] and "I made made.txt.\nIt holds one line." in told[1]
              and "OUTCOME: done" not in told[1] and "not an instruction from the person" in told[1] and starts[1]["shown"][1] == {"what": "last_message", "turn": turns[0]["id"], "step": "make", "chars": 35},
              "show: [last_message] gives it what the agent before it said at the end, without the outcome line and marked as that agent's words", told[1][:900] if len(told) > 1 else "")
        check(told[1].count("The command `cat made.txt` ran on the item's last commit: ok") == 1 and "first" in told[1].split("The end of what it wrote:")[1][:40],
              "a command that led to the step is told once, with show: [command_output] as without it", told[1][-600:] if len(told) > 1 else "")
        check(told[1].count("The command `wc -c made.txt` ran on the item's last commit: ok") == 1
              and told[1].index("The command `cat made.txt`") < told[1].index("The command `wc -c made.txt`")
              and len(told) > 3 and told[3].count("The command `cat made.txt` ran") == 1 and told[3].count("The command `wc -c made.txt` ran") == 1,
              "two commands a step ran one after another are both told, in order, to the next agent and to a later one shown command_output: not only the last",
              told[3][:900] if len(told) > 3 else "")
        check('(Reader in the step "Judging")' in told[2] and "Finding one: made.txt is thin." in told[2] and "```diff" not in told[2] and "The command `" not in told[2]
              and "OUTCOME: changes" not in told[2] and not (wt / "REVIEW.md").exists() and git(wt, "ls-tree", "-r", "--name-only", "HEAD").split() == ["CLAUDE.md", "README.md", "made.txt"],
              "the findings of the agent that only reads reach the next agent as its last message: no file in the work carries them", told[2][:900] if len(told) > 2 else "")
        diff2 = told[3].split("```diff\n")[1].split("```")[0] if len(told) > 3 and "```diff\n" in told[3] else ""
        check("+second" in diff2 and "first" not in diff2 and told[3].index("The command `cat made.txt` ran") < told[3].index("```diff") and "The last message of the agent" not in told[3]
              and [x["what"] for x in starts[3]["shown"]] == ["command_output", "diff"] and starts[3]["shown"][0]["head"] == turns[0]["commit_sha"] and starts[3]["shown"][1]["head"] == turns[2]["commit_sha"],
              "a later step is shown the change as it is by then, and the last command's output with the commit it ran on, in the order its show names them; what it does not name it is not told",
              told[3][:900] if len(told) > 3 else "")
        note = v["workflow"]["note"]
        check((note["step"], note["agent"], note["turn"], note["head"], note["text"]) == ("rejudge", "Reader", turns[3]["id"], turns[2]["commit_sha"], "Nothing left to find.")
              and [(n["step"], n["turn"], n["chars"]) for n in notes] == [("make", turns[0]["id"], 35), ("judge", turns[1]["id"], 30), ("remake", turns[2]["id"], 19), ("rejudge", turns[3]["id"], 21)]
              and all(len(n["text_sha256"]) == 64 for n in notes) and "Nothing left to find." not in h.task(sh)["task"]["flow"] and "The command `" not in h.task(sh)["task"]["flow"],
              "the item's note is the last message of its last finished turn, with the step, the agent, the turn and the commit; the record has each note's hash, and the task's own row, which every list of tasks carries, does not hold the note or the command's output", json.dumps({"note": note, "notes": notes})[:700])

        # --- A turn that only reads, cut off by a stop of Workroom: the next start brings nothing of it back and
        # commits nothing, as its end would not have. Here a file a person left in the worktree meanwhile, which
        # bringing work back would have committed in the agent's name, stays where it is, not committed.
        prompt("peek.md", "say peeking\nsleep 120\noutcome done\n")
        add(workflow_yaml("peeks", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("peek", "Peeking", "active", agent="reader", prompt="prompts/peek.md", access="read",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done")))
        pk = new("Peeked at", "peeks")
        move(pk, "peek")
        v = h.wait(pk, lambda v: any(t["state"] == "running" for t in v["turns"]) and "peeking" in says(v), secs=60)
        wt = pathlib.Path(v["task"]["worktree"])
        sid = v["turns"][0]["session_id"]
        before = head(wt)
        (wt / "by-the-person.txt").write_text("not for the agent to commit\n")
        h.kill()
        h.start()
        v = h.wait(pk, lambda v: v["turns"][0]["state"] != "running" and rested(v), secs=60)
        recovered = entries(pk, "workroom.recover")
        work = h.home / "sessions" / f"s{sid}" / "work"
        check(v["turns"][0]["state"] == "interrupted" and v["turns"][0]["commit_sha"] == "" and head(wt) == before
              and git(wt, "status", "--porcelain").strip() == "?? by-the-person.txt"
              and len(recovered) == 1 and recovered[0]["detail"]["read_only"] is True and recovered[0]["detail"]["recovered_commit"] == ""
              and not (work.exists() and any(work.iterdir())),
              "a turn that only reads and was cut off by a stop of Workroom brings nothing back at the next start and commits nothing: its copy is removed",
              json.dumps({"turn": v["turns"][0], "head": [before, head(wt)], "status": git(wt, "status", "--porcelain"),
                          "recover": [e["detail"] for e in recovered]})[:700])
        h.kill(signal.SIGTERM)
    except Exception as e:
        import traceback
        check(False, "the step option checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
