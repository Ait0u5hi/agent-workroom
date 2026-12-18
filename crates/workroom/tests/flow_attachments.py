"""The flow check's `attachments` part, in a Workroom of its own: `flow.py WORKROOM --only attachments` runs it alone.
What the parts share is in flowlib.py."""
import base64, json, pathlib, subprocess
from flowlib import check, idle, new_repo, record_of, says, Workroom

PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="


def b64(data):
    return base64.b64encode(data).decode()


def attachments(base, others):
    """Files attached to a new task's prompt, as New task sends them: a picture and a text file go with the prompt as
    the reply box sends them, and a file that is neither (a PDF) is saved in the agent's work copy, under
    .workroom/attachments, where its own tools open it; the prompt says where. The task keeps them until it starts,
    nothing of them is committed, the record has names and sizes and no contents, and a name cannot leave the folder."""
    home = base / "h-attach"
    h = Workroom(home)
    h.start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-attach"))})
    pdf = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n1 0 obj\n\x00\x01\x02 not text\nendobj\n%%EOF\n"

    t = h.new_task(project, "attached\nblocks", title="Read the report", attachments=[
        {"name": "shot.png", "type": "image/png", "data": PNG}, {"name": "notes.txt", "text": "remember this"},
        {"name": "report.pdf", "type": "application/pdf", "data": b64(pdf)}])
    v = h.task(t)
    kept = v["task"].get("prompt_attachments") or []
    check(v["task"]["state"] == "new" and not v["turns"] and [a["name"] for a in kept] == ["shot.png", "notes.txt", "report.pdf"]
          and kept[2]["size"] == len(pdf) and kept[2]["type"] == "application/pdf",
          "a task made with attachments keeps them with its prompt until it starts, by name, kind and size", json.dumps(kept))
    made = record_of(h, t, "task.create")[-1]
    check([a["name"] for a in made.get("attachments", [])] == ["shot.png", "notes.txt", "report.pdf"],
          "the record says what was attached when the task was made", json.dumps(made)[:400])

    h.ok("POST", f"/api/tasks/{t}/start")
    v = h.wait(t, lambda v: idle(v) and any(x.startswith("text parts") for x in says(v)))
    said = says(v)
    got = ([x for x in said if x.startswith("attached:")] or [""])[-1]
    check(f"report.pdf at .workroom/attachments/report.pdf: {len(pdf)} bytes" in got and "notes.txt in the message" in got,
          "the agent's first message names the saved file's path in its working folder, where the file is, whole; "
          "the text file is in the message", got)
    line = ([x for x in said if x.startswith("text parts")] or [""])[-1]
    check("images: image/png" in line, "the picture goes with the first message as a picture", line)
    prompt = [e["data"] for e in v["events"] if e["kind"] == "prompt"][0]
    check([a["name"] for a in prompt["attachments"]] == ["shot.png", "notes.txt", "report.pdf"]
          and prompt["attachments"][2].get("path") == ".workroom/attachments/report.pdf",
          "the conversation's first message shows the attachments, the saved one with its path", json.dumps(prompt)[:400])

    wt = v["task"]["worktree"]
    git = lambda *args: subprocess.run(["git", "-C", wt, *args], capture_output=True, text=True).stdout
    saved = pathlib.Path(wt) / ".workroom" / "attachments" / "report.pdf"
    check(saved.is_file() and saved.read_bytes() == pdf and ".workroom" not in git("ls-tree", "-r", "--name-only", "HEAD")
          and ".workroom" not in git("status", "--porcelain"),
          "the saved file comes back to the task's worktree with the turn, and is in no commit and not left as work",
          git("status", "--porcelain") + git("ls-tree", "-r", "--name-only", "HEAD"))
    record = json.dumps(h.entries(task=t))
    check(b64(pdf) not in record and "iVBOR" not in record and "remember this" not in record,
          "the record keeps no attached contents", "")

    # A follow-up's file goes the same way. A name that tries to leave the folder keeps only its last part.
    before = len(v["turns"])
    h.prompt(t, "attached\nwritenow found.txt the finding", attachments=[{"name": "../../escape.xlsx", "type": "application/vnd.ms-excel", "data": b64(b"PK\x03\x04\x00sheet")}])
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) > before)
    got = ([x for x in says(v) if x.startswith("attached:")] or [""])[-1]
    check("escape.xlsx at .workroom/attachments/escape.xlsx: 10 bytes" in got
          and not (pathlib.Path(wt) / "escape.xlsx").exists() and not (pathlib.Path(wt).parent / "escape.xlsx").exists(),
          "a file attached to a follow-up is saved in the same folder, and a name with ../ in it stays there", got)

    # Finished: the saved files are copies of what the person sent, so they do not keep the worktree.
    status, _ = h.finish(t)
    check(status == 200 and not pathlib.Path(wt).exists(),
          "a finished task's worktree is removed though it holds saved attachments", f"{status} {pathlib.Path(wt).exists()}")

    # Too large, or too many: refused before a task is made.
    count = len(h.ok("GET", "/api/state")["tasks"])
    status, said = h.call("POST", "/api/tasks", {"project_id": project["id"], "title": "Too big", "prompt": "x",
                                                 "attachments": [{"name": "big.pdf", "type": "application/pdf", "data": b64(b"\0" * (1024 * 1024 + 1))}]})
    status2, _ = h.call("POST", "/api/tasks", {"project_id": project["id"], "title": "Too many", "prompt": "x",
                                               "attachments": [{"name": f"{i}.txt", "text": "x"} for i in range(7)]})
    check(status == 400 and "larger than 1 MB" in said.get("error", "") and status2 == 400
          and len(h.ok("GET", "/api/state")["tasks"]) == count,
          "a file larger than 1 MB, or more than six files, is refused, and no task is made", f"{status} {said} {status2}")

    # Two ~900 KB PDFs exceed the old 2 MB HTTP body cap once base64-encoded, and now succeed.
    chunk = b64(b"\0" * (900 * 1024))
    multi_status, multi_task = h.call("POST", "/api/tasks", {
        "project_id": project["id"], "title": "Two large PDFs", "prompt": "read both",
        "attachments": [
            {"name": "one.pdf", "type": "application/pdf", "data": chunk},
            {"name": "two.pdf", "type": "application/pdf", "data": chunk},
        ]})
    check(multi_status == 200 and len(h.task(multi_task["id"])["task"].get("prompt_attachments") or []) == 2,
          "two 900 KB attachments (>2 MB JSON body) are accepted", f"{multi_status} {str(multi_task)[:200]}")
