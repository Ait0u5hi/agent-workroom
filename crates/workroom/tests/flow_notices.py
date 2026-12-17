"""The flow check's `notices` part, in a Workroom of its own: `flow.py WORKROOM --only notices` runs it alone.
What the parts share is in flowlib.py."""
import time
from flowlib import check, idle, new_repo, Workroom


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
        end = time.time() + secs
        got = None
        while time.time() < end:
            got = listed()
            hit = [n for n in got["notices"] if pred(n)]
            if hit:
                return hit[0]
            time.sleep(0.2)
        check(False, f"a notice came: {what}", str(got)[:500])
        return {}

    def after_turn(tid, text):
        n = len(h.task(tid)["turns"])
        h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": text})
        return h.wait(tid, lambda v: idle(v) and len(v["turns"]) > n)

    check(listed() == {"notices": [], "unread": 0}, "a new Workroom has no notices")

    # An item whose turn ends with nothing more to run waits for the person: one notice, unread, opening the item.
    tid = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Draft the letter", "prompt": "say First line of the answer.\nsay more"})["id"]
    h.ok("POST", f"/api/tasks/{tid}/start")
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
    kinds = [n["kind"] for n in listed()["notices"]]
    check(kinds[:2] == ["ready", "asks"] and kinds.count("ready") == 2, "the newest notice comes first, and each turn that waits tells once", str(kinds))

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
        h.ok("POST", "/api/agents", {"name": name, "kind": "claude"})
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
    time.sleep(1)
    check(listed()["notices"] == [], "a restart tells nothing again")
