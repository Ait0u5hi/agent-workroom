"""The flow check's `base_remote` part, in a Workroom of its own: `flow.py WORKROOM --only base_remote` runs it alone.
What the parts share is in flowlib.py."""
import json
import time
from flowlib import check, git, idle, new_repo, until, Workroom


def base_remote(base, others):
    """A task's first turn looks at the remote the project's base branch follows: Workroom fetches that one branch
    into its remote-tracking ref (never into the person's own branch) and, when the base is behind it, says so in the
    task's conversation and in the record. A project whose base is up to date, one with no remote, and one whose remote
    cannot be reached get no note, and their turn runs as before. Update from the base looks again."""
    h = Workroom(base / "h-br").start(); others.append(h)
    try:

        # The remote: a bare repository with one commit, and a clone of it that pushes more.
        origin = base / "br-origin.git"
        git(base, "init", "-q", "--bare", "-b", "main", str(origin))
        seed = new_repo(base / "br-seed")
        git(seed, "push", "-q", str(origin), "main")

        def clone(name):
            path = base / name
            git(base, "clone", "-q", str(origin), str(path))
            return path

        def push(n):
            for i in range(n):
                (seed / f"more{time.time_ns()}.txt").write_text(f"{i}\n")
                git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", f"more {i}")
            git(seed, "push", "-q", str(origin), "main")

        behind = clone("br-behind")          # cloned now, then origin gets 2 commits it has not fetched
        gone = clone("br-gone")              # its remote is then moved to a place that is not there
        git(gone, "remote", "set-url", "origin", str(base / "br-not-there.git"))
        push(2)
        equal = clone("br-equal")            # cloned after: the same as origin
        alone = new_repo(base / "br-alone")  # no remote at all
        origin_tip = git(origin, "rev-parse", "main").strip()
        behind_main = git(behind, "rev-parse", "main").strip()

        def task_on(repo, title):
            pid = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
            return h.new_task(pid, "say hello", title=title, start=True)

        def notes(tid):
            return [e["data"] for e in h.task(tid)["events"] if e["kind"] == "note"]

        def behind_notes(tid):
            return [n for n in notes(tid) if "fetched just now" in n.get("text", "")]

        started = time.time()
        t_behind = task_on(behind, "Behind")
        t_equal = task_on(equal, "Equal")
        t_alone = task_on(alone, "No remote")
        t_gone = task_on(gone, "Remote not there")
        for t in (t_behind, t_equal, t_alone, t_gone):
            h.wait(t, idle, secs=60)
        took = time.time() - started

        said = until(lambda: behind_notes(t_behind), "the note that the project's main is behind", secs=20)
        text = said[0].get("text", "")
        check(len(said) == 1 and "main is 2 changes behind origin's main" in text and "fetched just now" in text and said[0].get("warn") is True,
              "a task on a project whose main is 2 commits behind origin's main says so in its conversation, once", json.dumps(said))
        rec = until(lambda: h.entries("task.base_behind", task=t_behind), "the record entry of the base behind its remote", secs=10)
        check(len(rec) == 1 and rec[0]["detail"].get("behind") == 2 and rec[0]["detail"].get("upstream") == "origin/main" and rec[0]["detail"].get("base") == "main",
              "the record says how far the base is behind and of which remote branch", json.dumps(rec))
        check(git(behind, "rev-parse", "main").strip() == behind_main and git(behind, "rev-parse", "refs/remotes/origin/main").strip() == origin_tip,
              "the fetch moved only the remote-tracking branch: the project's own main is where it was",
              f"{git(behind, 'rev-parse', 'main').strip()} {git(behind, 'rev-parse', 'refs/remotes/origin/main').strip()} {origin_tip}")

        # The others: give their looks the time the one above took, then nothing loud may have come.
        time.sleep(2)
        for t, what in ((t_equal, "whose main is origin's"), (t_alone, "with no remote"), (t_gone, "whose remote is not there")):
            check(behind_notes(t) == [] and not any(n.get("error") or n.get("warn") for n in notes(t)),
                  f"a task on a project {what} gets no note about its base", json.dumps(notes(t))[:600])
        check(h.entries("task.base_behind", task=t_equal) == [] and h.entries("task.base_behind", task=t_alone) == []
              and h.entries("task.base_fetch_failed", task=t_alone) == [],
              "an up-to-date project and one with no remote write nothing about it to the record")
        failed = h.entries("task.base_fetch_failed", task=t_gone)
        check(len(failed) == 1 and failed[0]["detail"].get("upstream") == "origin/main" and failed[0]["detail"].get("why"),
              "a remote that cannot be reached is a quiet record entry, not a note", json.dumps(failed)[:600])
        check(took < 45, "the turns ran on without waiting for the remotes", f"{took:.1f} s")

        # Update from main looks again: origin is a commit further on now.
        push(1)
        h.ok("POST", f"/api/tasks/{t_behind}/update")
        again = until(lambda: len(behind_notes(t_behind)) >= 2 and behind_notes(t_behind), "the note after Update from main", secs=20)
        check("main is 3 changes behind origin's main" in again[-1].get("text", ""),
              "Update from main looks at the remote again, and says how far behind the base is now", json.dumps(again[-1]))

        # The setting turns the look off.
        off = clone("br-off")
        push(1)
        pid = h.ok("POST", "/api/projects", {"path": str(off)})["id"]
        h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "off"})
        t_off = h.new_task(pid, "say hello", title="Look off", start=True)
        h.wait(t_off, idle, secs=60)
        time.sleep(2)  # a look at the remote must NOT come: give it the time the one above took
        check(behind_notes(t_off) == [] and h.entries("task.base_behind", task=t_off) == [] and h.entries("task.base_fetch_failed", task=t_off) == []
              and git(off, "rev-parse", "refs/remotes/origin/main").strip() != git(origin, "rev-parse", "main").strip(),
              "with base.check_remote off, nothing is fetched and nothing said")
        check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
    except Exception as e:
        import traceback
        check(False, "the base_remote checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
