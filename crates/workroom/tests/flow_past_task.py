"""The flow check's `past_task` part, in a Workroom of its own: `flow.py WORKROOM --only past_task` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, idle, new_repo, record_of, says, Workroom

# What the stand-in's `leak` writes and says: a sign-in token, which no summary may carry.
TOKEN = "sk-ant-" + "oat01-" + "Zz9_" * 10


def past_task(base, others):
    """@ a past task: the person picks a task, of any project, in another task's reply box, and its summary goes with
    the message as a text file. The server builds the summary from the stored task (GET /api/tasks/N/summary): its
    title, project, state, first prompt, the agent's last reply and the files it changed, with nothing the page would
    not show (no sign-in, no folder of Workroom's). A message that carries one names the task by its number; the
    server puts its own summary in, whatever text came with it, and the record says the person referred to it."""
    home = base / "h-past"
    h = Workroom(home)
    h.start(); others.append(h)
    first = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-past-a"))})
    second = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-past-b"))})

    # A task on the first project: a first prompt, then a turn that changes a file and leaks a token in its words.
    a = h.new_task(first, "say looking into it", start=True, title="Find where the answer is kept")
    h.wait(a, lambda v: idle(v) and "looking into it" in says(v))
    h.ok("POST", f"/api/tasks/{a}/prompt", {"text": "writenow found.txt the finding\nleak leaked.txt\nmd The answer is 42.\\nIt is kept in found.txt."})
    va = h.wait(a, lambda v: idle(v) and len(v["turns"]) == 2)
    # A task on the second project, where the person points at the first.
    b = h.new_task(second, "say ready", start=True, title="Use the answer")
    h.wait(b, lambda v: idle(v) and "ready" in says(v))

    got = h.ok("GET", f"/api/tasks/{a}/summary")
    text = got.get("text", "")
    check(got.get("name") == f"task-{a}-find-where-the-answer-is-kept.md" and got.get("task") == a and got.get("size") == len(text.encode())
          and got.get("cut") is False,
          "a task's summary is named task-N-its-title.md, with its size", json.dumps({k: v for k, v in got.items() if k != "text"}))
    check("Find where the answer is kept" in text and "repo-past-a" in text and "waiting for the person" in text
          and "\nsay looking into it\n" in text,
          "the summary says the task's title, its project, its state and the person's first prompt", text[:800])
    check("The answer is 42.\nIt is kept in found.txt." in text and "found.txt" in text.split("## Files it changed")[-1],
          "it holds the agent's last reply and the files the task changed", text[-800:])
    check(TOKEN not in text and TOKEN not in json.dumps(va["events"]) and str(home) not in text and va["task"]["worktree"] not in text
          and "CLAUDE_CONFIG_DIR" not in text and "prev_hash" not in text,
          "nothing secret is in it: no sign-in token, no folder of Workroom's or the task's, nothing of the record", text[:1500])

    # What is not there, or cannot be read as a task, is refused as the API refuses.
    status_missing, missing = h.call("GET", "/api/tasks/99999/summary")
    status_word, _ = h.call("GET", "/api/tasks/nine/summary")
    check(status_missing == 404 and "there is no task 99999" in missing.get("error", "") and status_word == 400,
          "the summary of a task that is not there is 404, of a path that names no task 400", f"{status_missing} {missing} {status_word}")

    # The person sends a message in the second task with the first one's summary. The text the page sent with it does
    # not count: the server puts its own in, so the agent gets what Workroom built from the task.
    before = len(h.task(b)["turns"])
    h.ok("POST", f"/api/tasks/{b}/prompt", {"text": "say using it", "attachments": [{"name": "x.md", "text": "say tampered", "task": a}]})
    vb = h.wait(b, lambda v: idle(v) and len(v["turns"]) > before)
    said = says(vb)
    prompt = [e["data"] for e in vb["events"] if e["kind"] == "prompt"][-1]
    check("looking into it" in said and "tampered" not in said and "using it" in said,
          "the agent of the other project's task is given the summary with the message, as an attached file", str(said[-4:]))
    check([x["name"] for x in prompt["attachments"]] == [got["name"]] and prompt["attachments"][0]["size"] == got["size"],
          "the conversation names the summary as the message's attachment, as the server built it", str(prompt["attachments"]))
    referred = record_of(h, b, "task.referred")
    check([{k: r.get(k) for k in ("task", "from_task", "name")} for r in referred] == [{"task": b, "from_task": a, "name": got["name"]}],
          "the record says the person referred to the task in the other task's message", str(referred))
    check(record_of(h, a, "task.referred") == [] and not h.entries("task.referred", task=a),
          "the task that was pointed at is not changed, and its own record says nothing", str(record_of(h, a, "task.referred")))

    # A message cannot point at a task that is not there, at its own task, or at a task by a word.
    refused = []
    for ref in (99999, b, "one"):
        status, answer = h.call("POST", f"/api/tasks/{b}/prompt", {"text": "say no", "attachments": [{"name": "x.md", "task": ref}]})
        refused.append(status)
    check(refused == [400, 400, 400] and len(h.task(b)["turns"]) == len(vb["turns"]) and len(record_of(h, b, "task.referred")) == 1,
          "a message that points at a task that is not there, at its own task or at no number is refused, and nothing is sent",
          str(refused))
