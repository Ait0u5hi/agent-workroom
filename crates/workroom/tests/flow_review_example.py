"""The flow check's `review_example` part, in a Workroom of its own: `flow.py WORKROOM --only review_example` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, shutil, signal, time
from flowlib import check, git, idle, new_repo, rested, says, Workroom


def review_example(base, others):
    """A review is a workflow the person writes, not a part of Workroom. The example in docs/examples/workflows is
    copied into an organization's folder as a person would copy it: it is read whole and found right, and it runs:
    one agent builds, a second one reviews in a conversation of its own, its word decides where the item goes, the
    loop between them ends at max_visits, and the last word is the person's."""
    try:
        example = pathlib.Path(__file__).resolve().parents[3] / "docs" / "examples" / "workflows"
        cfg = base / "rv-settings" / "config.toml"
        root = cfg.parent
        root.mkdir(parents=True)
        # The files the workflow names; the folder holds other examples' too.
        for folder, names in (("agents", ("builder.md", "reviewer.md")), ("prompts", ("build.md", "review.md"))):
            (root / folder).mkdir(parents=True)
            for name in names:
                shutil.copy(example / folder / name, root / folder / name)
        (root / "workflows").mkdir()
        text = (example / "build-and-review.yaml").read_text()
        (root / "workflows" / "build-and-review.yaml").write_text(text)
        h = Workroom(base / "h-rv", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-rv"))})["id"]
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        new = lambda title: h.new_task(pa, "Add the file.", title=title, workflow="build-and-review")

        # The files as they are shipped: read whole, nothing wrong, nothing to warn of.
        listed = {w["id"]: w for w in h.ok("GET", "/api/orgs/default/workflows")["workflows"]}
        got = h.ok("GET", "/api/orgs/default/workflows/build-and-review")
        steps = {s["id"]: s for s in got["workflow"]["steps"]}
        edges = {(e["from"], e["to"], e["word"], e["kind"]) for e in got["edges"]}
        check(listed["build-and-review"]["ok"] and not listed["build-and-review"].get("problems") and listed["build-and-review"]["warnings"] == [] and got["text"] == text
              and [a["id"] for a in h.ok("GET", "/api/orgs/default/agents")["agents"]] == ["builder", "reviewer"]
              and (steps["build"]["agent"], steps["build"]["prompt"], steps["review"]["agent"], steps["review"]["prompt"]) == ("builder", "prompts/build.md", "reviewer", "prompts/review.md")
              and (steps["review"]["access"], steps["review"]["show"], steps["build"]["access"], steps["build"]["show"]) == ("read", ["diff", "last_message", "command_output"], "write", ["last_message"])
              and "cannot run commands" in (root / "prompts" / "review.md").read_text() and "test results" in (root / "prompts" / "review.md").read_text()
              and "REVIEW.md" not in text + (root / "prompts" / "build.md").read_text() + (root / "prompts" / "review.md").read_text()
              and steps["review"]["max_visits"] == 3 and steps["build"]["max_visits"] == 3 and steps["review"]["on_cap"] == "needs-me" and steps["review"]["manual"] is False
              and {("build", "review", "done", "outcome"), ("review", "approval", "approve", "outcome"), ("review", "build", "changes", "outcome"),
                   ("approval", "finished", "approve", "outcome"), ("approval", "build", "changes", "outcome"), ("review", "needs-me", "", "on_cap")} <= edges,
              "the example review workflow, copied into an organization's folder with its prompts and agents, is read whole with nothing wrong and nothing to warn of",
              json.dumps({"listed": listed.get("build-and-review"), "edges": sorted(edges)})[:900])
        simple = h.new_task(pa, "writenow plain.txt x", title="No review", start=True)
        h.wait(simple, idle)
        time.sleep(0.5)
        v = h.task(simple)
        check(len(v["sessions"]) == 1 and len(v["turns"]) == 1 and v["task"]["state"] == "idle" and h.entries("workflow.action", task=simple) == []
              and h.call("POST", f"/api/tasks/{simple}/review")[0] == 404 and h.call("POST", f"/api/tasks/{simple}/sendback", {"text": "x"})[0] == 404
              and h.finish(simple)[0] == 200 and h.task(simple)["task"]["state"] == "merged",
              "with the example in the folder, a task that is not on it gets no review: one agent, one turn, no request for a review to send, and Finish asks for none",
              json.dumps({"sessions": len(v["sessions"]), "turns": len(v["turns"])}))

        # The stand-in agent does what its prompt's lines say, so the two prompt files are written for it here; the
        # workflow file stays the shipped one.
        (root / "prompts" / "build.md").write_text("writenow work.txt built\nmd I built work.txt.\noutcome done\n")
        (root / "prompts" / "review.md").write_text("read work.txt\nwritenow REVIEW.md findings\nsay the reviewer read it\noutcome approve\n")
        a = new("Approved")
        h.ok("POST", f"/api/tasks/{a}/move", {"step": "build"})
        v = h.wait(a, at("approval"), secs=90)
        starts = h.acted(a, "start_agent")
        prompts = [e["data"] for e in v["events"] if e["kind"] == "prompt"]
        who = "workflow:default/build-and-review"
        mv = [(e["actor"], e["detail"]["from"], e["detail"]["to"], e["detail"].get("word", "")) for e in h.entries("task.move", task=a)]
        check(mv == [("person", "todo", "build", ""), (who, "build", "review", "done"), (who, "review", "approval", "approve")]
              and [(e["detail"]["agent"], e["detail"]["new_conversation"], e["detail"]["prompt"]["path"]) for e in starts] == [("builder", True, "prompts/build.md"), ("reviewer", True, "prompts/review.md")]
              and len(v["turns"]) == 2 and all(p["by"] == who for p in prompts) and "The item: Approved" in prompts[1]["text"]
              and '`OUTCOME: word`, where the word is one of: approve, changes' in prompts[1]["text"] and v["task"]["agent_on"] == {"agent": "reviewer", "name": "Reviewer"}
              and "the reviewer read it" in says(v) and v["task"]["state"] == "idle" and v["task"]["merge_sha"] == "",
              "on the example, the build's outcome starts the reviewer, a second named agent in a conversation of its own, told its own prompt and the step's words; its word moves the item on",
              json.dumps({"moves": mv, "starts": [e["detail"] for e in starts]})[:900])
        wt = pathlib.Path(v["task"]["worktree"])
        built = v["turns"][0]["commit_sha"]
        use = h.acted(a, "use_outcome")[-1]["detail"]
        check("```diff" in prompts[1]["text"] and "+built" in prompts[1]["text"] and '(Builder in the step "Building")' in prompts[1]["text"] and "I built work.txt." in prompts[1]["text"]
              and "```diff" not in prompts[0]["text"] and "The last message of the agent" not in prompts[0]["text"],
              "the example's reviewer is shown the change as a diff and what the builder said last; the builder, with nothing before it, is shown neither", prompts[1]["text"][:900])
        check("could not write REVIEW.md" in " ".join(says(v)) and v["turns"][1]["commit_sha"] == "" and not (wt / "REVIEW.md").exists()
              and git(wt, "rev-parse", "HEAD").strip() == built and "REVIEW.md" not in git(wt, "ls-tree", "-r", "--name-only", "HEAD").split()
              and (use["word"], use["about"], v["workflow"]["note"]["head"], v["workflow"]["note"]["text"]) == ("approve", built, built, "the reviewer read it"),
              "the example's reviewer only reads: a file it writes is refused and the branch stays at the builder's commit, which is the commit its approve is about",
              json.dumps({"use": use, "note": v["workflow"]["note"]})[:600])
        # The merged item's worktree is gone (tidy.rs): its commit is read in the project folder.
        subjects = [git(wt, "log", "--format=%s", "-1").strip(), git(base / "repo-rv", "log", "--format=%s", "-1", "--no-merges", h.task(simple)["task"]["head_sha"]).strip()]
        check(subjects == ["Approved (Building, turn 1)", "No review (turn 1)"] and f"Workroom item T{a}, turn 1." in git(wt, "log", "--format=%b", "-1"),
              "a turn's commit is named after the item and the step it ran in, not after the first line of the step's prompt", str(subjects))
        w = v["workflow"]
        s_bad, said_bad = h.call("POST", f"/api/tasks/{a}/outcome", {"word": "done"})
        check(w["waiting"] and not w["needs_person"] and [o["word"] for o in w["offered"]] == ["approve", "changes"] and s_bad == 400 and len(h.acted(a, "start_agent")) == 2,
              "an approving review does not finish anything: the item waits for the person, who is offered the step's two words and no other", f"{json.dumps(w)[:300]} {said_bad}")
        # A message the person writes now is not the reviewer's to take: the step the item waits in names no agent,
        # so it goes to the item's own agent, in a conversation of its own. The item's view says so beforehand.
        to = w["reply_to"]
        reviewers = v["sessions"][0]["agent_session"]
        check(to == {"agent": "", "name": "", "account": "claude", "of": "item", "access": "write", "step": "approval", "by": "message"}
              and (v["task"]["named_agent"], v["task"]["agent_name"]) == ("", ""),
              "after a review the item's agent is still the one it was made with, and its view says a message goes to that agent, not to the reviewer", json.dumps([to, v["task"].get("agent_on")]))
        h.ok("POST", f"/api/tasks/{a}/prompt", {"text": "writenow mine.txt asked\nsay the item's own agent answered"})
        v = h.wait(a, lambda v: idle(v) and len(v["turns"]) == 3, secs=60)
        told = [e["data"] for e in v["events"] if e["kind"] == "prompt"][-1]
        took = h.entries("task.agent", task=a)
        check(len(took) == 1 and (took[0]["detail"]["agent"], took[0]["detail"]["of"], took[0]["detail"]["new_conversation"], took[0]["detail"]["step"]) == ("", "item", True, "approval")
              and v["sessions"][0]["agent_session"] not in ("", reviewers) and "the item's own agent answered" in says(v)
              and "The item: Approved\n\nAdd the file." in took[0]["detail"]["told"] and told["by"] == "person" and v["task"]["agent_on"] is None
              and v["turns"][2]["commit_sha"] != "" and (wt / "mine.txt").read_text().strip() == "asked" and v["task"]["step"] == "approval",
              "a person's message after a review goes to the item's own agent in a new conversation, told what the item is; the reviewer's conversation is not resumed where it could write",
              json.dumps({"took": [e["detail"] for e in took], "told": told["text"][:300], "turn": v["turns"][2]})[:900])
        s, done = h.call("POST", f"/api/tasks/{a}/outcome", {"word": "approve"})
        v = h.task(a)
        last = h.entries("task.move", task=a)[-1]
        merged = h.finish(a)
        check(s == 200 and done["step"] == "finished" and (last["actor"], last["detail"]["by"], last["detail"]["word"]) == ("person", "outcome", "approve")
              and v["task"]["merge_sha"] == "" and merged[0] == 200 and h.task(a)["task"]["state"] == "merged"
              and git(base / "repo-rv", "show", "main:work.txt").strip() == "built",
              "the person's word ends it; the workflow merges nothing, and Finish is still the person's button", f"{done.get('step')} {merged}")
        listed_a = next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == a)
        card = next(c for col in h.ok("GET", f"/api/board?project={pa}&workflow=build-and-review")["steps"] for c in col["tasks"] if c["id"] == a)
        check((listed_a["named_agent"], listed_a["agent_name"], card["named_agent"], card["agent_name"]) == ("", "", "", "") and "own_agent" not in card,
              "a merged item that a reviewer worked on does not list the reviewer as its agent", json.dumps([listed_a.get("agent_name"), card])[:400])

        # A message reopens the merged item. It goes back to the step where its work is done as its workflow has it
        # (the last one it was in whose agent changes the work: not the reviewer's, which only reads), so the steps
        # after that one run again on the new change; and the new commit is named after the new work.
        n_moves = len(h.entries("task.move", task=a))
        h.ok("POST", f"/api/tasks/{a}/prompt", {"text": "Add the notes file\nwritenow notes.txt more"})
        v = h.wait(a, at("approval"), secs=120)
        mv = [(e["actor"], e["detail"]["from"], e["detail"]["to"], e["detail"].get("by", "")) for e in h.entries("task.move", task=a)][n_moves:]
        starts = [e["detail"]["agent"] for e in h.acted(a, "start_agent")][2:]
        built = v["turns"][3]["commit_sha"] if len(v["turns"]) > 3 else ""
        log = git(wt, "log", "--format=%s%n%b", "-1", built).strip() if built else ""
        check(mv == [("person", "finished", "build", "reopen"), (who, "build", "review", "turn_end"), (who, "review", "approval", "turn_end")]
              and starts == ["builder", "reviewer"] and len(v["turns"]) == 5 and (wt / "notes.txt").read_text().strip() == "more"
              and any("back to Building" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note") and v["task"]["state"] == "idle",
              "a message to a merged item of a workflow goes back to the step where its work is done, as a move in the record, and the steps after it run on the new change",
              json.dumps({"moves": mv, "starts": starts, "turns": len(v["turns"])})[:900])
        check(log.startswith("Add the notes file (Building, turn ") and 'More work on "Approved", after it was merged.' in log,
              "the reopened item's new commit is named after the message that reopened it, not the item's old title", log)

        # Finished again, a message that changes nothing leaves it finished: the builder takes the message, and then
        # the item is back in the step the message took it from, as a move in the record, and no review follows.
        h.ok("POST", f"/api/tasks/{a}/outcome", {"word": "approve"})
        merged = h.finish(a)
        n_moves, n_starts = len(h.entries("task.move", task=a)), len(h.acted(a, "start_agent"))
        h.ok("POST", f"/api/tasks/{a}/prompt", {"text": "say there is nothing to change"})
        v = h.wait(a, lambda v: v["task"]["state"] == "merged" and len(v["turns"]) == 6 and rested(v), secs=60)
        time.sleep(0.5)
        v = h.task(a)
        mv = [(e["detail"]["from"], e["detail"]["to"], e["detail"].get("by", "")) for e in h.entries("task.move", task=a)][n_moves:]
        check(merged[0] == 200 and v["task"]["state"] == "merged" and v["task"]["step"] == "finished"
              and mv == [("finished", "build", "reopen"), ("build", "finished", "unchanged")] and [e["detail"]["agent"] for e in h.acted(a, "start_agent")][n_starts:] == ["builder"]
              and any("Back in Done from Building" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
              "a message to a finished item of a workflow that changes nothing leaves it finished, back in its final step, and the steps after its work do not run",
              json.dumps({"state": v["task"]["state"], "step": v["task"]["step"], "moves": mv, "merged": merged[0], "starts": [e["detail"]["agent"] for e in h.acted(a, "start_agent")][n_starts:],
                          "notes": [e["data"].get("text", "")[:80] for e in v["events"] if e["kind"] == "note"][-4:]})[:900])

        # A review that reports no word leaves the item in the reading step: there a message goes to the step's
        # agent, the reviewer, and its turn only reads, as the view says.
        (root / "prompts" / "review.md").write_text("say the reviewer is not sure\n")
        c = new("Unsure")
        h.ok("POST", f"/api/tasks/{c}/move", {"step": "build"})
        v = h.wait(c, lambda v: v["task"]["step"] == "review" and rested(v) and v["workflow"]["needs_person"], secs=90)
        to = v["workflow"]["reply_to"]
        reviewers = v["sessions"][0]["agent_session"]
        h.ok("POST", f"/api/tasks/{c}/prompt", {"text": "writenow sneak.txt x\nsay the reviewer answered"})
        v = h.wait(c, lambda v: idle(v) and len(v["turns"]) == 3, secs=60)
        check(to == {"agent": "reviewer", "name": "Reviewer", "account": "claude", "of": "step", "access": "read", "step": "review", "by": "message"}
              and v["sessions"][0]["agent_session"] == reviewers and h.entries("task.agent", task=c) == [] and "could not write sneak.txt" in " ".join(says(v))
              and v["turns"][2]["commit_sha"] == "" and not (pathlib.Path(v["task"]["worktree"]) / "sneak.txt").exists(),
              "in a step that only reads, a person's message goes to that step's agent, whose turn only reads: the restriction is the step's, with the agent that receives the message",
              json.dumps({"to": to, "says": says(v)[-3:], "turn": v["turns"][2]})[:900])

        # A reviewer that asks for changes every time: the loop between the two agents ends at max_visits.
        (root / "prompts" / "review.md").write_text("md Not yet: work.txt needs a second line.\noutcome changes\n")
        b = new("Sent back")
        h.ok("POST", f"/api/tasks/{b}/move", {"step": "build"})
        v = h.wait(b, at("needs-me"), secs=180)
        visits = json.loads(v["task"]["visits"])
        w = v["workflow"]
        capped = h.entries("task.move", task=b)[-1]["detail"]
        agents = [e["detail"]["agent"] for e in h.acted(b, "start_agent")]
        check(visits == {"todo": 1, "build": 3, "review": 3, "needs-me": 1} and agents == ["builder", "reviewer"] * 3 and len(v["turns"]) == 6
              and capped.get("capped") == {"wanted": "build", "visits": 3, "max_visits": 3} and capped["word"] == "changes"
              and w["waiting"] and [o["word"] for o in w["offered"]] == ["retry", "stop"] and v["task"]["state"] == "idle",
              "a review that asks for changes sends the item back to the builder, and the loop ends at the steps' max_visits: after three builds and three reviews the item waits for the person",
              json.dumps({"visits": visits, "agents": agents, "last": capped})[:600])
        told = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        check(len(told) == 6 and all('(Reviewer in the step "In review")' in t and "Not yet: work.txt needs a second line." in t for t in (told[2], told[4]))
              and not (pathlib.Path(v["task"]["worktree"]) / "REVIEW.md").exists() and "REVIEW.md" not in git(pathlib.Path(v["task"]["worktree"]), "log", "--name-only", "--format=").split(),
              "a review that asks for changes reaches the builder as the reviewer's last message: no REVIEW.md is written, and none is in the work when the visits run out", told[2][:700] if len(told) > 2 else "")

        # An outcome chosen by hand can carry the person's reason: it is in the record with the move, and the agent
        # of the step the word leads to is told it, once.
        refused = [h.call("POST", f"/api/tasks/{b}/outcome", {"word": "retry", "message": m}) for m in (7, ["why"], "x" * 4001)]
        n_before = len(h.task(b)["turns"])
        s, chose = h.call("POST", f"/api/tasks/{b}/outcome", {"word": "retry", "message": "  Add the second line, then stop.  "})
        v = h.wait(b, lambda v: rested(v) and len(v["turns"]) == n_before + 1 and v["task"]["step"] == "needs-me", secs=90)
        start = h.acted(b, "start_agent")[n_before]["detail"]
        h.ok("POST", f"/api/tasks/{b}/outcome", {"word": "retry"})
        v = h.wait(b, lambda v: rested(v) and len(v["turns"]) == n_before + 2 and v["task"]["step"] == "needs-me", secs=90)
        told = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"][n_before:]
        move, plain = [e for e in h.entries("task.move", task=b) if e["detail"].get("by") == "outcome"][-2:]
        moved = [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("moved", {}).get("word") == "retry"][-2]
        check(all(st == 400 and "message" in said.get("error", "") for st, said in refused) and s == 200 and chose["message"] == "Add the second line, then stop."
              and (move["actor"], move["detail"]["word"], move["detail"]["message"]) == ("person", "retry", "Add the second line, then stop.")
              and "The person chose retry: Add the second line, then stop." in told[0] and {"what": "choice", "word": "retry", "chars": 31} in start["shown"]
              and len(told) == 2 and "The person chose" not in told[1] and v["workflow"]["choice"] is None and "message" not in plain["detail"]
              and moved["text"].endswith("(retry): Add the second line, then stop."),
              "an outcome chosen by hand takes an optional message: it is recorded with the move and told to the next step's agent once, as the person's choice",
              json.dumps({"refused": refused, "move": move["detail"], "told": [t[-300:] for t in told], "shown": start["shown"]})[:1200])
        h.kill(signal.SIGTERM)
    except Exception as e:
        import traceback
        check(False, "the review example checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
