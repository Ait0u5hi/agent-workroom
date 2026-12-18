"""The flow check's `workflow_actions` part, in a Workroom of its own: `flow.py WORKROOM --only workflow_actions` runs it alone.
What the parts share is in flowlib.py."""
import json, os, signal, subprocess, time
from flowlib import check, idle, new_repo, processes_of, rested, says, step_yaml, until, workflow_yaml, Workroom


def workflow_actions(base, others):
    """Workflows run: a step's triggers and actions are carried out, and only they. An agent starts through the same
    turn as any other; a command runs behind a fence of its own with no network; an outcome is one of the step's own
    words or the task waits for the person; loops, made items and chains of moves end at their limits; everything
    the workflow does is in the record under its own name; and nothing is run again after a restart."""
    try:
        import hashlib, socket
        cfg = base / "wa-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\n---\nbuild-rule\n")
        (root / "prompts").mkdir()
        build_prompt = "Build it.\noutcome done\n"
        (root / "prompts" / "build.md").write_text(build_prompt)
        # A file of the machine that no task holds, and a port of the machine that answers: a command must reach neither.
        secret = base / "wa-secret.txt"
        secret.write_text("only-on-the-machine\n")
        listener = socket.socket(); listener.bind(("127.0.0.1", 0)); listener.listen(8)
        port = listener.getsockname()[1]
        h = Workroom(base / "h-wa", {"WORKROOM_CONFIG": str(cfg), "FLOW_TEST_SECRET_TOKEN": "must-not-pass"}).start(); others.append(h)  # leak-gate: allow a made-up value the test checks is not passed on
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-wa"))})["id"]
        row = lambda task: h.task(task)["task"]
        flow_of = lambda task: h.task(task)["workflow"]
        new = lambda title, workflow, prompt="say hi": h.new_task(pa, prompt, title=title, workflow=workflow)
        move = lambda task, step: h.ok("POST", f"/api/tasks/{task}/move", {"step": step})
        pick = lambda task, word: h.call("POST", f"/api/tasks/{task}/outcome", {"word": word})
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        ran = lambda task: [(e["data"]["action"], e["data"]["result"]) for e in h.task(task)["events"] if e["kind"] == "workflow"]
        outputs = lambda task: [e["data"].get("output", "") for e in h.task(task)["events"] if e["kind"] == "workflow" and e["data"]["action"] == "run_command" and e["data"]["result"] != "running"]
        def add(text):
            made = h.ok("POST", "/api/orgs/default/workflows", {"text": text})
            return made["id"]

        add(workflow_yaml("loop", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=2, on_cap="needs-me",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"], "comment": ["start_agent"]}, outcomes={"done": "check", "blocked": "needs-me"}),
            step_yaml("check", "Checking", "active", manual=False,
                      on={"enter": ['run_command: { run: ["test", "-f", "ok.txt"], timeout: 30 }', "use_outcome"]}, outcomes={"ok": "approve", "failed": "build"}),
            step_yaml("approve", "Waiting for me", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"approve": "finished", "reject": "build"}),
            step_yaml("needs-me", "Needs me", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"retry": "build", "stop": "dropped"}),
            step_yaml("finished", "Finished", "done"),
            step_yaml("dropped", "Dropped", "stopped")))
        who = "workflow:default/loop"

        # Nothing runs that the file does not say: a task made into a step with no actions rests there.
        a = new("Loops", "loop")
        time.sleep(0.3)  # nothing may run by itself: give it the time it would take to show
        v = h.task(a)
        check(v["task"]["state"] == "new" and v["sessions"] == [] and v["workflow"]["busy"] is False and v["workflow"]["waiting"] is False
              and v["workflow"]["step"]["id"] == "todo" and h.entries("workflow.action", task=a) == [],
              "a task made into a step that says nothing rests there: no agent, no command, nothing by itself", json.dumps(v["workflow"])[:300])

        # The loop: build (an agent) -> check (a command) -> build, until build has taken it as often as it may.
        move(a, "build")
        v = h.wait(a, at("needs-me"), secs=90)
        w = v["workflow"]
        visits = json.loads(v["task"]["visits"])
        check(visits == {"todo": 1, "build": 2, "check": 2, "needs-me": 1} and w["waiting"] and not w["needs_person"] and "waits for you" in w["why"]
              and [o["word"] for o in w["offered"]] == ["retry", "stop"] and w["moves"] == 4 and w["running"] is None,
              "the loop of an agent and a command ends at the step's max_visits: the task goes to on_cap, which waits for the person and offers its words", json.dumps(w)[:500])
        mv = [(e["actor"], e["detail"]["from"], e["detail"]["to"], e["detail"].get("word", ""), e["detail"].get("principal", "")) for e in h.entries("task.move", task=a)]
        turns = [t["id"] for t in v["turns"]]
        check(len(turns) == 2 and mv == [("person", "todo", "build", "", ""), (who, "build", "check", "done", f"turn:{turns[0]}"), (who, "check", "build", "failed", f"turn:{turns[0]}"),
                                          (who, "build", "check", "done", f"turn:{turns[1]}"), (who, "check", "needs-me", "failed", f"turn:{turns[1]}")]
              and h.entries("task.move", task=a)[-1]["detail"]["capped"] == {"wanted": "build", "visits": 2, "max_visits": 2},
              "every move the workflow made is in the record under the workflow's name, with the word followed and the turn that set it off; the capped one says where it wanted to go", str(mv))
        starts, commands = h.acted(a, "start_agent"), h.acted(a, "run_command")
        sha = hashlib.sha256(build_prompt.encode()).hexdigest()
        kept = h.entries("workflow.prompt")
        check([(e["actor"], e["detail"]["principal"], e["detail"]["by"], e["detail"]["result"]) for e in starts] == [(who, "person", "move", "started"), (who, f"turn:{turns[0]}", "turn_end", "started")]
              and all(e["detail"]["prompt"] == {"path": "prompts/build.md", "sha": sha} and e["detail"]["agent"] == "builder" for e in starts)
              and [(k["detail"]["text"], k["detail"]["sha"], k["actor"]) for k in kept] == [(build_prompt, sha, who)]
              and [(e["actor"], e["detail"]["result"], e["detail"]["exit_code"], e["detail"]["network"], e["detail"]["run"]) for e in commands] == [(who, "failed", 1, "none", ["test", "-f", "ok.txt"])] * 2
              and [e["detail"]["result"] for e in h.acted(a, "wait_for_person")] == ["waiting"] and h.entries("task.start", task=a)[0]["actor"] == who,
              "each action is in the record by the workflow, with who or what caused it; the prompt file's text is kept once under its hash, and each start names that hash",
              str([e["detail"] for e in starts + commands])[:700])
        prompts = [e["data"] for e in v["events"] if e["kind"] == "prompt"]
        check(len(prompts) == 2 and prompts[0]["by"] == who and "Build it." in prompts[0]["text"] and "The item: Loops" in prompts[0]["text"] and "say hi" in prompts[0]["text"]
              and "`OUTCOME: word`, where the word is one of: blocked, done" in prompts[0]["text"] and "The item: Loops" not in prompts[1]["text"]
              and 'came to the step "Building" from "Checking" (failed)' in prompts[1]["text"] and "The command `test -f ok.txt` ran on the item's last commit: failed" in prompts[1]["text"]
              and (v["task"]["agent_on"], v["task"]["named_agent"], v["task"]["agent_notes"].strip()) == ({"agent": "builder", "name": "Builder"}, "", "build-rule") and len(v["sessions"]) == 1,
              "the agent is the step's named agent, started through the task's own session, and is told the step's prompt, the item, why it came back and what the command wrote",
              str([p["text"] for p in prompts])[:900])
        board = h.ok("GET", f"/api/board?project={pa}&workflow=loop")
        card = [c for s in board["steps"] if s["id"] == "needs-me" for c in s["tasks"]]
        check(len(card) == 1 and card[0]["status"]["waiting"] and [o["word"] for o in card[0]["status"]["offered"]] == ["retry", "stop"] and "flow" not in card[0],
              "the board's card says that the task waits for the person, and which words it offers", json.dumps(card)[:300])

        # A move by hand can carry a note for the agent: it is in the record with the move, in the conversation, and the
        # next agent started on the item is told it once, as the person's words. A note that is not text, or too long,
        # is refused and moves nothing.
        n = new("Noted", "loop")
        refused = [h.call("POST", f"/api/tasks/{n}/move", {"step": "build", "message": m}) for m in (7, ["why"], "x" * 4001)]
        unmoved = row(n)["step"]
        s_n, said_n = h.call("POST", f"/api/tasks/{n}/move", {"step": "build", "message": "  Use the blue theme.  "})
        v = h.wait(n, at("needs-me"), secs=90)
        told = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        noted = [e for e in h.entries("task.move", task=n) if e["actor"] == "person"]
        said = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "moved" in e["data"]]
        check(all(st == 400 and "message" in r.get("error", "") for st, r in refused) and unmoved == "todo" and s_n == 200 and said_n["message"] == "Use the blue theme."
              and len(told) == 2 and 'The person moved the item from "To do" to "Building": Use the blue theme.' in told[0] and "Use the blue theme" not in told[1]
              and [e["detail"].get("message") for e in noted] == ["Use the blue theme."] and said[0] == "Moved from To do to Building by a person: Use the blue theme."
              and v["workflow"]["choice"] is None and {"what": "choice", "word": None, "chars": 19} in h.acted(n, "start_agent")[0]["detail"]["shown"],
              "a move by hand takes an optional note: it is recorded with the move, said in the conversation, and told to the next agent once, as the person's words",
              json.dumps({"refused": refused, "told": [t[-200:] for t in told], "said": said, "moves": [e["detail"] for e in noted]})[:1200])

        # The person's choice: only a word of the step the task is in.
        s1, said1 = pick(a, "approve")
        s2, said2 = pick(a, "")
        s3, said3 = pick(a, "dropped")
        check((s1, s2, s3) == (400, 400, 400) and '"approve" is not one of the step "needs-me"' in said1.get("error", "") and row(a)["step"] == "needs-me",
              "an outcome that is not a word of the task's step is refused: not another step's word, not a step's id", f"{said1} {said2} {said3}")
        s, done = pick(a, "stop")
        last = h.entries("task.move", task=a)[-1]
        s4, said4 = pick(a, "retry")
        v = h.task(a)
        check(s == 200 and done["step"] == "dropped" and (last["actor"], last["detail"]["word"], last["detail"]["by"]) == ("person", "stop", "outcome")
              and not v["workflow"]["waiting"] and v["workflow"]["offered"] == [] and s4 == 400 and "it has none" in said4.get("error", "")
              and len(h.acted(a, "start_agent")) == 2,
              "the person picks one of the offered words and the task goes where it leads, by the person; in a final step nothing is offered and nothing runs", f"{done} {said4}")

        # The same loop when the command ends with 0: wait_for_person, the person sends it back, then lets it through.
        b = new("Passes", "loop", "writenow ok.txt yes")
        move(b, "build")
        v = h.wait(b, at("approve"), secs=90)
        check(json.loads(v["task"]["visits"]) == {"todo": 1, "build": 1, "check": 1, "approve": 1} and v["workflow"]["waiting"]
              and [(e["detail"]["result"], e["detail"]["exit_code"]) for e in h.acted(b, "run_command")] == [("ok", 0)]
              and [e["detail"]["word"] for e in h.acted(b, "use_outcome")] == ["done", "ok"] and [e["detail"]["from"] for e in h.acted(b, "use_outcome")] == ["message", "command"],
              "a command that ends with 0 reports ok, and the step's outcomes say where that leads", json.dumps(v["workflow"])[:400])
        s, _ = pick(b, "reject")
        v = h.wait(b, at("approve"), secs=90)
        s2, _ = pick(b, "approve")
        time.sleep(0.5)  # nothing may run in the final step: give it the time it would take to show
        v2 = h.task(b)
        check(s == 200 and json.loads(v["task"]["visits"])["build"] == 2 and len(v["turns"]) == 2 and s2 == 200 and v2["task"]["step"] == "finished"
              and v2["task"]["state"] == "idle" and not v2["workflow"]["busy"] and len(v2["turns"]) == 2 and v2["task"]["merge_sha"] == "",
              "a person's choice sends it round again, and the next lets it into the final step, where nothing runs and nothing is merged", json.dumps(v2["workflow"])[:300])

        # A person's message: what the step's comment list says. An unknown outcome, or none, moves nothing.
        add(workflow_yaml("talk", "inbox",
            step_yaml("inbox", "Inbox", "backlog", on={"comment": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "closed"}),
            step_yaml("closed", "Closed", "done")))
        c = new("Talks", "talk")
        time.sleep(0.3)  # nothing may run before a message: give it the time it would take to show
        quiet = h.task(c)
        h.prompt(c, "say hello there\noutcome maybe")
        v = h.wait(c, lambda v: rested(v) and v["workflow"]["needs_person"])
        flag = h.entries("workflow.flag", task=c)
        check(quiet["sessions"] == [] and v["task"]["step"] == "inbox" and "hello there\n\nOUTCOME: maybe" in says(v)
              and 'does not have: the outcome "maybe" is not one of the step "inbox" (it has done)' in v["workflow"]["why"]
              and [(e["actor"], e["detail"]["step"]) for e in h.entries("task.comment", task=c)] == [("person", "inbox")] and len(flag) == 1 and flag[0]["actor"] == "workflow:default/talk"
              and h.acted(c, "start_agent")[0]["detail"]["by"] == "comment" and "The person wrote:\n\nsay hello there" in [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"][0]
              and h.entries("task.move", task=c) == [],
              "a message to a task whose step has a comment list starts its agent with the message; an outcome the step does not have moves nothing, and the task is shown as needing the person, with why",
              json.dumps(v["workflow"])[:500])
        h.prompt(c, "say I think it is done, OUTCOME: done, more or less")
        v = h.wait(c, lambda v: rested(v) and len(v["turns"]) == 2 and len(h.entries("workflow.flag", task=c)) == 2)
        check(v["task"]["step"] == "inbox" and v["workflow"]["needs_person"] and "did not end with a line `OUTCOME: word`" in v["workflow"]["why"],
              "a message with no outcome line at its end reports none, whatever it says in the middle: nothing is guessed", v["workflow"]["why"])
        h.prompt(c, "outcome done")
        v = h.wait(c, at("closed"))
        check(not v["workflow"]["waiting"] and [(e["actor"], e["detail"]["word"], e["detail"]["by"]) for e in h.entries("task.move", task=c)] == [("workflow:default/talk", "done", "turn_end")],
              "the step's own word, on the last line, moves it", str(h.entries("task.move", task=c))[:300])

        # A command runs behind a fence: the task's files and nothing else of the machine, no network, a short environment.
        add(workflow_yaml("fenced", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("inside", "Inside", "active", on={"enter": ['run_command: { run: ["cat", "README.md"], timeout: 30 }']}, outcomes={"ok": "outside", "failed": "bad"}),
            step_yaml("outside", "Outside", "active", on={"enter": ['run_command: { run: ["cat", "%s"], timeout: 30 }' % secret]}, outcomes={"ok": "bad", "failed": "network"}),
            step_yaml("network", "Network", "active", on={"enter": ['run_command: { run: ["python3", "-c", \'import socket; socket.create_connection(("127.0.0.1", %d), 3)\'], timeout: 30 }' % port]},
                      outcomes={"ok": "bad", "failed": "environment"}),
            step_yaml("environment", "Environment", "active", on={"enter": ['run_command: { run: ["env"], timeout: 30 }']}, outcomes={"ok": "good", "failed": "bad"}),
            step_yaml("good", "Good", "done"),
            step_yaml("bad", "Bad", "stopped")))
        f = new("Fenced", "fenced")
        on_host = subprocess.run(["cat", str(secret)], capture_output=True, text=True).stdout
        reached = socket.create_connection(("127.0.0.1", port), 3); reached.close()
        move(f, "inside")
        v = h.wait(f, lambda v: rested(v) and v["task"]["step"] != "inside" and (v["workflow"]["step"]["final"] or v["workflow"]["waiting"]), secs=120)
        out = outputs(f)
        check(on_host == "only-on-the-machine\n" and v["task"]["step"] == "good" and ran(f)[1::2] == [("run_command", "ok"), ("run_command", "failed"), ("run_command", "failed"), ("run_command", "ok")]
              and len(out) == 4 and "# throwaway" in out[0] and "only-on-the-machine" not in "".join(out) and "No such file" in out[1],
              "a workflow's command reads the task's files and cannot read a file of the machine outside them, which the same command reads on the machine itself", str(out)[:600])
        check(len(out) == 4 and ran(f)[5] == ("run_command", "failed") and ("Connection refused" in out[2] or "unreachable" in out[2]),
              "a workflow's command has no network: a port of this machine that answers here does not answer there", out[2][-300:] if len(out) > 2 else "")
        env = dict(line.split("=", 1) for line in (out[3] if len(out) > 3 else "").splitlines() if "=" in line)
        check(env.get("WORKROOM_ITEM_ID") == str(f) and env.get("WORKROOM_STEP") == "environment" and env.get("WORKROOM_WORKFLOW") == "fenced"
              and not [k for k in env if "SECRET" in k or "TOKEN" in k or k in ("WORKROOM_CONFIG", "WORKROOM_AGENT_PROGRAM", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS")]
              and [k for k, x in env.items() if str(base) in x] == ["PWD"],
              "a command's environment is a short list and the item's id, step and workflow: nothing of Workroom's own environment, and of the machine only where its working folder is", str(env))
        listener.close()

        # Made items: each enters its own workflow; children_done when all have ended; depth and count are limited.
        add(workflow_yaml("part", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done")))
        add(workflow_yaml("fan", "split",
            step_yaml("split", "Splitting", "active", on={"enter": ['create_items: [{title: Part one, workflow: part}, {title: Part two, prompt: "say two", workflow: part}]', "move_to: gather"]}),
            step_yaml("gather", "Gathering", "waiting", on={"children_done": ["move_to: all-done"]}),
            step_yaml("all-done", "All done", "done")))
        p = new("Fans out", "fan")
        v = h.wait(p, at("gather"))
        kids = v["workflow"]["children"]
        made = [h.entries("task.create", task=k["id"])[0] for k in kids]
        check([(k["title"], k["step"], k["workflow"], k["ended"]) for k in kids] == [("Part one", "open", "part", False), ("Part two", "open", "part", False)]
              and [(e["actor"], e["detail"]["parent"], e["detail"]["principal"], e["detail"]["project"]) for e in made] == [("workflow:default/fan", p, "person", pa)] * 2
              and [h.task(k["id"])["workflow"]["parent"] for k in kids] == [p, p] and row(kids[1]["id"])["prompt"] == "say two" and row(kids[0]["id"])["prompt"] == "Part one"
              and h.acted(p, "create_items")[0]["detail"]["made"] == [k["id"] for k in kids] and h.acted(p, "create_items")[0]["detail"]["by"] == "create",
              "a task made into a step that says create_items makes its items, in the same project, each in the first step of its own workflow, and the record says which item made them",
              json.dumps(kids))
        move(kids[0]["id"], "closed")
        time.sleep(0.5)  # the parent must NOT move on one item ended: give a move the time to show
        still = row(p)["step"]
        move(kids[1]["id"], "closed")
        v = h.wait(p, at("all-done"))
        last = h.entries("task.move", task=p)[-1]
        check(still == "gather" and (last["actor"], last["detail"]["principal"], last["detail"]["by"], last["detail"]["trigger"]) == ("workflow:default/fan", "children", "children_done", "children_done")
              and all(k["ended"] for k in v["workflow"]["children"]),
              "children_done sets its list off on the task that made the items when the last of them has ended, and not before", str(last["detail"]))
        add(workflow_yaml("deep", "s",
            step_yaml("s", "Making one", "active", on={"enter": ["create_items: [{title: Deeper, workflow: deep}]"]}),
            step_yaml("e", "End", "done")))
        before = len(h.ok("GET", "/api/state")["tasks"])
        r = new("Deep", "deep")
        chain = [r]
        def deeper():
            kids = h.task(chain[-1])["workflow"]["children"]
            chain.extend([kids[0]["id"]] if kids else [])
            return len(chain) >= 3
        until(deeper, "an item's item's item", 30, 0.1)
        v = h.wait(chain[-1], lambda v: v["workflow"]["needs_person"])
        refused = h.acted(chain[-1], "create_items")
        check(len(chain) == 3 and len(h.ok("GET", "/api/state")["tasks"]) == before + 3 and v["workflow"]["children"] == [] and "2 deep at most" in v["workflow"]["why"]
              and [(e["detail"]["result"], e["detail"]["made"], e["detail"]["depth"]) for e in refused] == [("refused", [], 2)]
              and [h.task(t)["workflow"]["needs_person"] for t in chain[:2]] == [False, False],
              "an item that an item's item made makes none: the refusal is in the record and it waits for the person", json.dumps(v["workflow"])[:400])
        twenty = "create_items: [%s]" % ", ".join("{title: Piece %d, workflow: part}" % n for n in range(20))
        add(workflow_yaml("many", "one",
            step_yaml("one", "One", "active", on={"enter": [twenty, "move_to: two"]}),
            step_yaml("two", "Two", "active", on={"enter": [twenty, "move_to: three"]}),
            step_yaml("three", "Three", "active", on={"enter": [twenty, "move_to: four"]}),
            step_yaml("four", "Four", "done")))
        add(workflow_yaml("toomany", "one",
            step_yaml("one", "One", "active", on={"enter": [twenty.replace("]", ", {title: One more, workflow: part}]")]}),
            step_yaml("four", "Four", "done")))
        m = new("Many", "many")
        v = h.wait(m, lambda v: rested(v) and v["workflow"]["needs_person"], secs=90)
        over = new("Too many", "toomany")
        v2 = h.wait(over, lambda v: rested(v) and v["workflow"]["needs_person"])
        check(v["task"]["step"] == "three" and len(v["workflow"]["children"]) == 40 and "50 items at most in all" in v["workflow"]["why"]
              and [(e["detail"]["result"], len(e["detail"]["made"])) for e in h.acted(m, "create_items")] == [("made", 20), ("made", 20), ("refused", 0)]
              and v2["workflow"]["children"] == [] and "20 items at most" in v2["workflow"]["why"] and h.acted(over, "create_items")[0]["detail"]["result"] == "refused",
              "one action makes 20 items at most and one item 50 in all: past either, nothing is made, the refusal is recorded and the task waits for the person",
              f"{v['workflow']['why']} | {v2['workflow']['why']}")

        # Moves with no turn between them end after 20; the workflow moves one item 100 times in all, and no more.
        add(workflow_yaml("circle", "todo",
            step_yaml("todo", "To do", "backlog"),
            *[step_yaml(x, x.upper(), "active", max_visits=50, on={"enter": [f"move_to: {y}"]}) for x, y in (("a", "b"), ("b", "c"), ("c", "d"), ("d", "a"))],
            step_yaml("end", "End", "done")))
        o = new("Circles", "circle")
        counts = []
        for n in range(6):
            move(o, "todo") if n else None
            move(o, "a")
            v = h.wait(o, lambda v: rested(v) and v["workflow"]["needs_person"])
            counts.append((v["workflow"]["moves"], v["workflow"]["why"][:40]))
        check([c[0] for c in counts] == [20, 40, 60, 80, 100, 100] and all("20 moves followed one another" in c[1] for c in counts[:4]) and "100 times by itself" in v["workflow"]["why"]
              and len([e for e in h.entries("task.move", task=o) if e["actor"] == "workflow:default/circle"]) == 100 and v["task"]["step"] == "a" and v["sessions"] == [],
              "steps that lead in a circle stop after 20 moves with no turn between them, and after 100 moves of one item the workflow moves it no more: it waits for the person", str(counts))

        # Stop ends a running command; a restart mid-command or mid-turn runs nothing again.
        add(workflow_yaml("slow", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("run", "Running", "active", max_visits=9, on={"enter": ['run_command: { run: ["sleep", "40"], timeout: 60 }']}, outcomes={"ok": "end", "failed": "end"}),
            step_yaml("end", "End", "done")))
        sl = new("Slow", "slow")
        running = lambda v: (v["workflow"]["running"] or {}).get("action") == "run_command"
        move(sl, "run")
        v = h.wait(sl, running)
        s_move, said_move = h.call("POST", f"/api/tasks/{sl}/move", {"step": "end"})
        s_out, _ = pick(sl, "ok")
        s_gone, _ = h.call("POST", f"/api/tasks/{sl}/discard")
        h.ok("POST", f"/api/tasks/{sl}/stop")
        v = h.wait(sl, lambda v: rested(v) and v["workflow"]["needs_person"])
        check((s_move, s_out, s_gone) == (409, 409, 409) and "workflow is acting" in said_move.get("error", "") and v["task"]["step"] == "run" and "stopped by a person" in v["workflow"]["why"]
              and h.acted(sl, "run_command")[0]["detail"]["result"] == "stopped" and [e["actor"] for e in h.entries("workflow.stop", task=sl)] == ["person"]
              and not [p for p in processes_of(h.home, h) if "sleep" in p[1]],
              "while a command runs the task is not moved or discarded; stopping the task ends the command, which is neither ok nor failed: the task waits for the person", json.dumps(v["workflow"])[:400])
        move(sl, "todo"); move(sl, "run")
        h.wait(sl, running)
        mid = new("Mid turn", "loop", "sleep 40")
        move(mid, "build")
        h.wait(mid, lambda v: v["task"]["state"] == "working" and (v["workflow"]["running"] or {}).get("action") == "start_agent")
        h.kill()
        for pid, _ in processes_of(h.home):
            try: os.kill(pid, signal.SIGKILL)
            except OSError: pass
        h.accept = False
        h.start()
        time.sleep(1.5)  # nothing may run again after the start: give it the time it would take to show
        v, vm = h.task(sl), h.task(mid)
        check(v["task"]["step"] == "run" and v["workflow"]["needs_person"] and not v["workflow"]["busy"] and "restarted while a command of the workflow ran" in v["workflow"]["why"]
              and "not run again" in v["workflow"]["why"] and len(h.acted(sl, "run_command")) == 1 and [e["detail"]["run_again"] for e in h.entries("workflow.interrupted", task=sl)] == [False]
              and not [p for p in processes_of(h.home, h) if "sleep" in p[1]],
              "a Workroom that starts again finds the task whose command it was running, runs nothing again and leaves it waiting for the person, with why", json.dumps(v["workflow"])[:400])
        check(vm["task"]["step"] == "build" and vm["task"]["state"] == "idle" and vm["workflow"]["needs_person"] and "restarted while a turn the workflow had started ran" in vm["workflow"]["why"]
              and len(vm["turns"]) == 1 and vm["turns"][0]["state"] == "interrupted" and h.entries("task.move", task=mid)[-1]["actor"] == "person",
              "the same for a turn the workflow had started: it is not started again, and no outcome is made up for it", json.dumps(vm["workflow"])[:400])
        s, _ = pick(sl, "ok")
        check(s == 200 and row(sl)["step"] == "end", "the person goes on from there by hand")

        # Writing to an item its workflow stopped, in a step with no `comment` list, is the person going on: the item
        # waits for them no more, so a message they queue while that turn runs goes when it ends.
        add(workflow_yaml("flagme", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("work", "Working", "active", on={"enter": ["use_outcome"]}, outcomes={"done": "fin"}),
            step_yaml("fin", "Finished", "done")))
        fl = new("Flagged", "flagme", "say first")
        h.ok("POST", f"/api/tasks/{fl}/start")
        h.wait(fl, idle)
        move(fl, "work")
        h.wait(fl, lambda v: rested(v) and v["workflow"]["needs_person"])
        h.prompt(fl, "sleep 3")
        h.wait(fl, lambda v: v["task"]["state"] == "working")
        q = h.prompt(fl, "say queued-after-flag")
        v = h.wait(fl, lambda v: idle(v) and not v["queued"] and "queued-after-flag" in says(v), secs=30)
        check(q.get("queued_now") and len(v["turns"]) == 3 and not v["workflow"]["waiting"] and not v["workflow"]["needs_person"]
              and v["task"]["step"] == "work" and any(e["kind"] == "note" and e["data"].get("workflow") == {"waiting": ""} for e in v["events"]),
              "a person's message to an item its workflow stopped, in a step that does not take messages, ends the wait: the one they queued during that turn goes after it",
              f"{v['queued']} {json.dumps(v['workflow'])[:300]} {len(v['turns'])}")

        # The built-in workflow is as it was: no action, no word to pick, nothing by itself.
        plain = h.new_task(pa, "say hi\noutcome done", title="Plain", start=True)
        h.wait(plain, idle)
        time.sleep(0.5)  # nothing may run by itself: give it the time it would take to show
        v = h.task(plain)
        s, said = pick(plain, "merge")
        check((v["task"]["workflow"], v["task"]["step"], v["task"]["state"]) == ("simple", "doing", "idle") and v["workflow"]["builtin"] and v["workflow"]["offered"] == []
              and not v["workflow"]["waiting"] and h.entries("workflow.action", task=plain) == [] and h.entries("task.move", task=plain) == [] and s == 409 and "built-in" in said.get("error", ""),
              "a task on the built-in workflow runs nothing by itself, whatever its agent says, and takes no outcome", f"{v['workflow']} {said}")

        # A message reopens a merged item in a final step: it goes back to where its work is done, and the agent the
        # message starts is not told the person's choice that took the item into the final step, a round ago.
        (root / "prompts" / "reopen.md").write_text("writenow r.txt r\n")
        def reopening(id):
            return workflow_yaml(id, "build",
                step_yaml("build", "Building", "active", agent="builder", prompt="prompts/reopen.md",
                          on={"enter": ["start_agent"], "comment": ["start_agent"]}, outcomes={"done": "shipped"}),
                step_yaml("shipped", "Shipped", "done"))
        add(reopening("reopens"))
        ro = new("Reopens", "reopens")
        h.wait(ro, lambda v: at("build")(v) and len(v["turns"]) == 1)
        s, _ = h.call("POST", f"/api/tasks/{ro}/outcome", {"word": "done", "message": "Ship it"})
        merged = h.finish(ro)
        h.prompt(ro, "writenow r2.txt again")
        v = h.wait(ro, lambda v: at("build")(v) and len(v["turns"]) == 2, secs=60)
        told = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"][-1]
        check(s == 200 and merged[0] == 200 and "writenow r2.txt again" in told and "Ship it" not in told and "chose" not in told
              and h.task(ro)["workflow"]["choice"] in (None, {}),
              "an item a message reopens goes back to its step, and the agent the message starts is not told the choice that took it into the final step",
              told[:600])

        # The move back cannot be made (the workflow's version is gone from the database): the reopen still ends, the
        # item is idle with its worktree back and says why it stays, and a second message does not reopen it again.
        add(reopening("reopens-lost"))
        rl = new("Reopens lost", "reopens-lost")
        h.wait(rl, lambda v: at("build")(v) and len(v["turns"]) == 1)
        pick(rl, "done")
        merged = h.finish(rl)
        import sqlite3
        con = sqlite3.connect(h.home / "workroom.db")
        con.execute("DELETE FROM workflow_versions WHERE sha = ?", (row(rl)["workflow_sha"],))
        con.commit(); con.close()
        first = h.call("POST", f"/api/tasks/{rl}/prompt", {"text": "writenow r3.txt more"})
        h.call("POST", f"/api/tasks/{rl}/prompt", {"text": "writenow r4.txt more"})
        t = row(rl)
        notes = [e["data"].get("text", "") for e in h.task(rl)["events"] if e["kind"] == "note"]
        check(merged[0] == 200 and t["state"] != "merged" and t["step"] == "shipped" and len(h.entries("task.reopen", task=rl)) == 1
              and any("could not move it back" in n for n in notes),
              "a reopen whose move in the workflow fails still takes the item up, once, and the item says why it stays in its step",
              json.dumps({"first": first, "state": t["state"], "step": t["step"], "notes": notes[-3:]})[:600])

        # Whatever a workflow's run wrote to the record names who or what set that run off.
        all_of = h.entries()
        by_workflow = [e for e in all_of if e["actor"].startswith("workflow:")]
        bare = sorted({e["action"] for e in by_workflow if not e["detail"].get("principal")})
        kinds = {e["action"] for e in by_workflow}
        principals = {e["detail"].get("principal", "").split(":")[0] for e in by_workflow}
        check(bare == [] and {"workflow.action", "workflow.flag", "workflow.prompt", "task.move", "task.start", "task.create", "prompt.send"} <= kinds
              and principals == {"person", "turn", "item", "children"}
              and all(e["detail"].get("principal") == "workroom" for e in all_of if e["action"] == "workflow.interrupted"),
              "every entry a workflow's run wrote (an action, a move, a start, a prompt sent, a prompt file kept, an item made) names the person or event that set the run off",
              f"{bare} {sorted(kinds)} {principals}")
        h.kill(signal.SIGTERM)
    except Exception as e:
        import traceback
        check(False, "the workflow action checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
