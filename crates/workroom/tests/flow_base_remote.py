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

        # The note's button, Update main: the project's main moves forward to origin's (a fast-forward, files and
        # all), and the task, at rest, is updated from it. The note says so, and offers it no more.
        pid_behind = h.task(t_behind)["task"]["project_id"]
        h.wait(t_behind, idle, secs=60)
        upd = h.ok("POST", f"/api/projects/{pid_behind}/update-base", {"task": t_behind})
        origin_tip = git(origin, "rev-parse", "main").strip()
        check(upd.get("moved") is True and "Brought the project's main up to date with origin's main: 3 changes" in upd.get("said", "")
              and "The task was updated from main too" in upd["said"],
              "Update main moves the project's main forward to origin's, and updates the task from it", json.dumps(upd))
        check(git(behind, "rev-parse", "main").strip() == origin_tip and git(behind, "status", "--porcelain").strip() == ""
              and any(p.name.startswith("more") for p in behind.iterdir()),
              "the project folder's main is origin's now, with its files, and nothing is left changed",
              git(behind, "status", "--porcelain"))
        moved = h.entries("project.base_update", task=t_behind)
        check(len(moved) == 1 and moved[0]["actor"] == "person" and moved[0]["detail"].get("commits") == 3 and moved[0]["detail"].get("to") == origin_tip,
              "the record says who moved the base, from where to where", json.dumps(moved)[:600])
        told = [e["data"] for e in h.task(t_behind)["events"] if e["kind"] == "note" and e["data"].get("base_updated")]
        check(len(told) == 1 and "The task was updated from main too" in told[0]["text"],
              "the task's conversation says the base was brought up to date (the page then hides the button)", json.dumps(told))
        again = h.ok("POST", f"/api/projects/{pid_behind}/update-base", {})
        check(again.get("moved") is False and "already has everything" in again.get("said", ""), "a second press finds nothing to do", json.dumps(again))

        # Never where something would be lost: a main with a commit of its own is not moved, and says why.
        own = clone("br-own")
        push(1)
        (own / "own.txt").write_text("mine\n"); git(own, "add", "-A"); git(own, "commit", "-q", "-m", "own")
        own_main = git(own, "rev-parse", "main").strip()
        pid_own = h.ok("POST", "/api/projects", {"path": str(own)})["id"]
        status, refused = h.call("POST", f"/api/projects/{pid_own}/update-base", {})
        check(status == 409 and "has 1 commit of its own that origin/main does not have" in refused.get("error", "")
              and git(own, "rev-parse", "main").strip() == own_main,
              "a base with commits of its own is not moved, and the refusal says why", f"{status} {refused}")

        # base.check_remote = update: a task's start brings the base up to date by itself first, and starts from it.
        auto = clone("br-auto")
        push(2)
        pid_auto = h.ok("POST", "/api/projects", {"path": str(auto)})["id"]
        h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "update"})
        t_auto = h.new_task(pid_auto, "say hello", title="By itself", start=True)
        h.wait(t_auto, idle, secs=60)
        tip = git(origin, "rev-parse", "main").strip()
        auto_notes = [n.get("text", "") for n in notes(t_auto)]
        check(git(auto, "rev-parse", "main").strip() == tip and h.task(t_auto)["task"]["base_sha"] == tip
              and any("Brought the project's main up to date with origin's main first (2 changes" in n for n in auto_notes)
              and behind_notes(t_auto) == [],
              "with update, the base is moved forward before the worktree is made, and the task starts from the newest", json.dumps(auto_notes)[:800])
        by_itself = h.entries("project.base_update", task=t_auto)
        check(len(by_itself) == 1 and by_itself[0]["actor"] == "workroom", "the record has it as Workroom's, by the setting", json.dumps(by_itself)[:400])
        # Where it cannot be done by itself, the task says why, with the button.
        dirty = clone("br-dirty")
        push(1)
        changed = sorted(git(origin, "diff", "--name-only", "main~1", "main").split())[0]
        (dirty / changed).write_text("a change of the person's, not committed\n")
        pid_dirty = h.ok("POST", "/api/projects", {"path": str(dirty)})["id"]
        dirty_main = git(dirty, "rev-parse", "main").strip()
        t_dirty = h.new_task(pid_dirty, "say hello", title="Not by itself", start=True)
        h.wait(t_dirty, idle, secs=60)
        why = [n for n in notes(t_dirty) if n.get("base_behind")]
        check(len(why) == 1 and "could not be brought up to date by itself" in why[0].get("text", "") and why[0].get("warn") is True
              and git(dirty, "rev-parse", "main").strip() == dirty_main
              and (dirty / changed).read_text() == "a change of the person's, not committed\n",
              "a base that cannot move without overwriting a change of the person's stays, and the task says why, with the button",
              json.dumps(notes(t_dirty))[:800])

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
