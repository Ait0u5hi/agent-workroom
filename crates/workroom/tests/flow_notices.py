"""The flow check's `notices` part, in a Workroom of its own: `flow.py WORKROOM --only notices` runs it alone.
What the parts share is in flowlib.py."""
import time
from flowlib import check, idle, new_repo, rested, step_yaml, until, workflow_yaml, Workroom


def notices(base, others):
    """The bell's notices: an item that waits for the person after its turn, an ask, a failed turn, a quick chat's
    answer and a team chat's round are each told once, newest first, with where each opens; an ask says whether it
    still waits. Read and cleared are marks on the notices alone. A notice changes nothing else."""
    home, repo = base / "h-notices", new_repo(base / "repo-notices")
    h = Workroom(home)
    h.start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def listed():
        return h.ok("GET", "/api/notices")

    def wait_notice(pred, what, secs=40):
        return until(lambda: [n for n in listed()["notices"] if pred(n)], f"a notice: {what}", secs)[0]

    def after_turn(tid, text):
        n = len(h.task(tid)["turns"])
        h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": text})
        return h.wait(tid, lambda v: idle(v) and len(v["turns"]) > n)

    check(listed() == {"notices": [], "unread": 0}, "a new Workroom has no notices")

    # An item whose turn ends with nothing more to run waits for the person: one notice, unread, opening the item.
    tid = h.new_task(project, "say First line of the answer.\nsay more", title="Draft the letter", start=True)
    v = h.wait(tid, idle)
    turn = v["turns"][-1]["id"]
    ready = wait_notice(lambda n: n["kind"] == "ready", "the item is ready")
    check(ready.get("key") == f"ready-{turn}" and ready["title"] == "Draft the letter is ready for you" and ready["open"] == f"task-{tid}"
          and ready["read"] is False and ready["task_id"] == tid and ready["waiting"] is None and listed()["unread"] == 1,
          "an item that waits for the person after its turn is one unread notice that opens the item", str(ready))
    check(ready["body"] == "more", "the notice says what the agent said last, in its first line", ready.get("body", ""))

    # An ask: told when it is asked, and the notice says whether it still waits.
    h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": "bash echo needs a yes"})
    ask = wait_notice(lambda n: n["kind"] == "asks", "the ask")
    check(ask["title"] == "Draft the letter asks to use Bash" and "echo needs a yes" in ask["body"] and ask["waiting"] is True,
          "an agent's ask is a notice that names the tool and what it would do, and says it waits", str(ask))
    perm = h.task(tid)["permissions"][0]["id"]
    h.ok("POST", f"/api/permissions/{perm}/answer", {"decision": "allow"})
    h.wait(tid, idle)
    ask = [n for n in listed()["notices"] if n["kind"] == "asks"][0]
    check(ask["waiting"] is False and ask["key"] == f"ask-{perm}", "once answered, the ask's notice says it no longer waits", str(ask))
    # What is settled waits for nobody, so the bell does not count it: the ask answered, and the item told ready before
    # the person's follow-up set it to work again.
    first = [n for n in listed()["notices"] if n["id"] == ready["id"]][0]
    check(ask["read"] is True and first["read"] is True, "an answered ask, and a ready item the person wrote to since, are read by themselves",
          str([ask, first]))
    kinds = [n["kind"] for n in listed()["notices"]]
    check(kinds[:2] == ["ready", "asks"] and kinds.count("ready") == 2, "the newest notice comes first, and each turn that waits tells once", str(kinds))
    # An ask cancelled by a Stop is read too: nothing waits on it any more.
    h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": "bash echo stopped before an answer"})
    stopped_ask = wait_notice(lambda n: n["kind"] == "asks" and "stopped before" in n["body"], "the ask to stop")
    h.ok("POST", f"/api/tasks/{tid}/stop")
    h.wait(tid, idle)
    stopped_ask = until(lambda: [n for n in listed()["notices"] if n["id"] == stopped_ask["id"] and n["read"]], "the stopped ask to be read", 20)[0]
    check(stopped_ask["waiting"] is False, "an ask a Stop cancelled is read by itself, and says it no longer waits", str(stopped_ask))

    # A failed turn tells that it failed, and why.
    after_turn(tid, "fail")
    failed = wait_notice(lambda n: n["kind"] == "failed", "the failed turn")
    check(failed["title"] == "Draft the letter: the turn failed" and failed["body"] != "" and failed["open"] == f"task-{tid}",
          "a failed turn is a notice that says why", str(failed))

    # A quick chat says that the agent answered.
    chat = h.ok("POST", "/api/chats", {"prompt": "say chat answer"})["id"]
    h.wait(chat, idle)
    answered = wait_notice(lambda n: n["task_id"] == chat, "the chat's answer")
    check(answered["title"].endswith(": the agent answered") and answered["body"] == "chat answer",
          "a quick chat's answer is a notice that the agent answered", str(answered))

    # A team chat tells of its round, not of each of its agents' chats.
    for name in ("Ann", "Bo"):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude"})
    room = h.ok("POST", "/api/rooms", {"agents": ["ann", "bo"], "name": "Plans"})
    rid = room["room"]["id"]
    h.ok("POST", f"/api/rooms/{rid}/say", {"text": "say ok"})
    settled = wait_notice(lambda n: n["kind"] == "room", "the team chat's round")
    members = {a["task"] for a in room["agents"]}
    check(settled["title"] == "Team chat “Plans”: settled" and settled["open"] == f"team/{rid}" and settled["room_id"] == rid
          and not any(n["task_id"] in members for n in listed()["notices"]),
          "a team chat's round is one notice that opens the team chat; its agents' chats tell nothing of their own", str(settled))

    # Read and clear: the marks change the count and the list, and nothing else.
    before = listed()
    unread = before["unread"]
    one = before["notices"][0]["id"]
    after = h.ok("POST", "/api/notices/read", {"ids": [one]})
    check(after["unread"] == unread - 1 and [n for n in after["notices"] if n["id"] == one][0]["read"] is True
          and len(after["notices"]) == len(before["notices"]), "a notice read is still listed, and no longer counted unread")
    h.ok("POST", "/api/notices/read", {"ids": [one]})
    check(listed()["unread"] == unread - 1, "reading it again changes nothing")
    after = h.ok("POST", "/api/notices/clear", {"ids": [one]})
    check(one not in [n["id"] for n in after["notices"]] and len(after["notices"]) == len(before["notices"]) - 1,
          "a notice cleared is gone from the list")
    check(h.ok("POST", "/api/notices/read", {"all": True})["unread"] == 0, "Mark all read reads them all")
    statuses = [h.call("POST", "/api/notices/read", body)[0] for body in ({}, {"ids": ["x"]})] + [h.call("POST", "/api/notices/drop", {"all": True})[0]]
    check(statuses == [400, 400, 404], "a mark that names no notice, or is not read or clear, is refused", str(statuses))
    state = h.task(tid)["task"]["state"]
    check(h.ok("POST", "/api/notices/clear", {"all": True})["notices"] == [] and h.task(tid)["task"]["state"] == state
          and listed()["unread"] == 0, "Clear all empties the list and changes no item")

    # A notice is written once: after a restart nothing that was told is told again.
    h.kill(); h.start()
    time.sleep(1)  # nothing may be told again: give the start the time it would take to tell it
    check(listed()["notices"] == [], "a restart tells nothing again")

    # A workflow that ends in a final step of the done kind leaves the person's Finish to do, and every place says so.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("ship", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("build", "Building", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]},
                  outcomes={"done": "approve", "ship": "finished"}),
        step_yaml("approve", "Waiting for me", "waiting", on={"enter": ["wait_for_person"]},
                  outcomes={"approve": "finished", "changes": "build"}),
        step_yaml("finished", "Done", "done"))})
    at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
    in_state = lambda tid: [t for t in h.ok("GET", "/api/state")["tasks"] if t["id"] == tid][0]
    # By the person's choice: the notice that said it waits for them says, once Done, that Finish is left.
    chosen = h.new_task(project, "writenow p.txt fixed\nsay OUTCOME: done", title="Fix the parser", workflow="ship")
    h.ok("POST", f"/api/tasks/{chosen}/move", {"step": "build"})
    h.wait(chosen, at("approve"))
    told = wait_notice(lambda n: n["task_id"] == chosen and n["kind"] == "ready", "the item waits for the person's choice")
    check(told["title"] == "Fix the parser is ready for you" and told["now"] is None and in_state(chosen)["ended_in"] is None,
          "an item that waits in a step that is not final is ready for the person, nothing more", str(told))
    h.ok("POST", f"/api/tasks/{chosen}/outcome", {"word": "approve"})
    h.wait(chosen, at("finished"))
    told = [n for n in listed()["notices"] if n["id"] == told["id"]][0]
    check(told["now"] == "finish" and told["into"] == "main", "once its workflow ends in Done, the item's notice says Finish is left, and into which branch", str(told))
    check(in_state(chosen)["ended_in"] == {"step": "finished", "name": "Done", "category": "done", "changed": True} and in_state(chosen)["state"] == "idle",
          "the state says which final step the item's workflow ended in, while its work is not merged", str(in_state(chosen)))
    check(h.task(chosen)["task"]["ended_in"] == in_state(chosen)["ended_in"],
          "the item's own view says the same, so the page does not work it out a second time", str(h.task(chosen)["task"].get("ended_in")))
    check(h.finish(chosen)[0] == 200, "Finish merges it")
    told = [n for n in listed()["notices"] if n["id"] == told["id"]][0]
    check(told["now"] == "merged" and in_state(chosen)["ended_in"] is None, "once merged, the notice says so, and nothing is left to finish", str(told))
    check(all(n["read"] for n in listed()["notices"] if n["task_id"] == chosen), "once merged, every notice of the item is read by itself",
          str([n for n in listed()["notices"] if n["task_id"] == chosen]))
    # By the workflow itself: the notice of the turn says it is done in its workflow, and what is left.
    shipped = h.new_task(project, "writenow q.txt shipped\nsay OUTCOME: ship", title="Ship the parser", workflow="ship")
    h.ok("POST", f"/api/tasks/{shipped}/move", {"step": "build"})
    h.wait(shipped, at("finished"))
    done = wait_notice(lambda n: n["task_id"] == shipped and n["kind"] == "ready", "the item is done in its workflow")
    check(done["title"] == "Ship the parser is done in its workflow" and done["body"] == "Finish it to merge its work into main." and done["now"] == "finish",
          "an item its workflow brings to Done is told as done in its workflow, with Finish left to do", str(done))
    h.ok("POST", f"/api/tasks/{shipped}/discard")
    done = [n for n in listed()["notices"] if n["id"] == done["id"]][0]
    check(done["now"] == "discarded", "a discarded item's notice says it was discarded", str(done))
    # With nothing on its branch, there is nothing to finish, and the notice says that instead.
    empty = h.new_task(project, "say OUTCOME: ship", title="Look at the parser", workflow="ship")
    h.ok("POST", f"/api/tasks/{empty}/move", {"step": "build"})
    h.wait(empty, at("finished"))
    told = wait_notice(lambda n: n["task_id"] == empty and n["kind"] == "ready", "the item with no change is done in its workflow")
    check(told["title"] == "Look at the parser is done in its workflow" and told["body"] == "Its branch has no change to merge." and told["now"] is None
          and in_state(empty)["ended_in"]["changed"] is False, "an item done in its workflow with no change on its branch has nothing to finish, and is told so", str(told))
