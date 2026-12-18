"""The flow check's `tidy` part, in a Workroom of its own: `flow.py WORKROOM --only tidy` runs it alone.
What the parts share is in flowlib.py."""
import pathlib, signal, sqlite3, time
from flowlib import check, git, idle, new_repo, record_of, until, Workroom


def tidy(base, others):
    """A merged task's worktree and branch are cleared away where nothing is lost by it: at the merge, and for tasks
    merged before, at the look Workroom takes after a start and once a day. A message to the task makes them again."""
    try:
        home, repo = base / "h-tidy", new_repo(base / "repo-tidy")
        (repo / ".gitignore").write_text(".env\n")
        git(repo, "add", ".gitignore"); git(repo, "commit", "-q", "-m", "ignore .env")
        h = Workroom(home).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        def made(title, prompt):
            t = h.new_task(project, prompt, title=title, mode="accept-edits", start=True)
            return t, h.wait(t, lambda v: idle(v) and v["turns"])

        def notes(t):
            return [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]

        def has_branch(b):
            return git(repo, "branch", "--list", b).strip() != ""

        # The agent ran the tests too: a __pycache__ folder is left in the worktree, never committed.
        a, va = made("Cleared", "writenow a.txt a\nwritenow __pycache__/a.cpython-312.pyc x")
        wt_a, br_a = pathlib.Path(va["task"]["worktree"]), va["task"]["branch"]
        cache = (wt_a / "__pycache__").is_dir()
        status, _ = h.finish(a)
        merged = record_of(h, a, "task.merge")
        check(cache and status == 200 and not wt_a.exists() and not has_branch(br_a) and merged and merged[0]["worktree_removed"] and merged[0]["branch_removed"]
              and any("worktree is removed" in n and f"branch {br_a} is deleted" in n for n in notes(a)),
              "at the merge the task's worktree is removed, build output a test run left in it with it, and its branch, which the base branch now holds, deleted; the task says so",
              f"{status} {wt_a.exists()} {has_branch(br_a)} {merged} {notes(a)[-1:]}")
        d = h.ok("GET", f"/api/tasks/{a}/diff")
        check([f["path"] for f in d["files"]] == ["a.txt"] and d["head"] == merged[0]["head"] and "+a" in d["patch"],
              "the change of a merged task is still shown, read in the project folder", str(d)[:300])

        b, vb = made("Kept", "writenow b.txt b")
        wt_b, br_b = pathlib.Path(vb["task"]["worktree"]), vb["task"]["branch"]
        (wt_b / "by-hand.txt").write_text("mine\n")
        status, _ = h.finish(b)
        merged_b = record_of(h, b, "task.merge")
        check(status == 200 and (wt_b / "by-hand.txt").exists() and has_branch(br_b) and merged_b
              and not merged_b[0]["worktree_removed"] and not merged_b[0]["branch_removed"]
              and any("Its worktree stays: a file in it is not committed." in n for n in notes(b)),
              "a worktree with something in it that is not committed stays, with its branch, and the task says why", str(merged_b) + str(notes(b)[-1:]))

        # A file the ignore rules leave out (a .env copied in by hand) is in no commit: it keeps the worktree too.
        c, vc = made("Secret", "writenow c.txt c")
        wt_c, br_c = pathlib.Path(vc["task"]["worktree"]), vc["task"]["branch"]
        (wt_c / ".env").write_text("TOKEN=mine\n")
        status, _ = h.finish(c)
        merged_c = record_of(h, c, "task.merge")
        check(status == 200 and (wt_c / ".env").exists() and (wt_c / ".env").read_text() == "TOKEN=mine\n" and has_branch(br_c) and merged_c and not merged_c[0]["worktree_removed"]
              and any("Its worktree stays: .env in it is left out of every commit by the ignore rules" in n for n in notes(c)),
              "a worktree holding a file the ignore rules leave out of every commit stays, with its branch, and the task says which file",
              str(merged_c) + str(notes(c)[-1:]))

        h.ok("POST", f"/api/tasks/{a}/prompt", {"text": "writenow more.txt more"})
        v = h.wait(a, lambda v: idle(v) and len(v["turns"]) == 2)
        d = h.ok("GET", f"/api/tasks/{a}/diff")
        reopened = record_of(h, a, "task.reopen")
        check(wt_a.is_dir() and (wt_a / "a.txt").exists() and (wt_a / "more.txt").exists() and [f["path"] for f in d["files"]] == ["more.txt"]
              and reopened and reopened[0]["worktree_made_again"] and has_branch(br_a),
              "a message to the merged task makes its worktree and branch again from the base branch, and the work goes on", str(reopened) + str(d["files"]))

        # A removal left half done (by an earlier version: `git worktree remove` stopped part way) leaves a folder
        # whose .git points nowhere. A message to the task still reopens it: the folder is moved aside and the
        # worktree made again.
        status, _ = h.finish(a)
        check(status == 200 and not wt_a.exists(), "the reopened task is merged again, and its worktree removed again", str(status))
        (wt_a / "left").mkdir(parents=True)
        (wt_a / "left" / "half.txt").write_text("x")
        (wt_a / ".git").write_text(f"gitdir: {repo}/.git/worktrees/nowhere\n")
        s2, said = h.call("POST", f"/api/tasks/{a}/prompt", {"text": "writenow again.txt again"})
        v = h.wait(a, lambda v: idle(v) and len(v["turns"]) == 3) if s2 == 200 else h.task(a)
        check(s2 == 200 and (wt_a / "again.txt").exists() and (wt_a / "more.txt").exists() and not (wt_a / "left").exists()
              and git(wt_a, "rev-parse", "--show-toplevel").strip() == str(wt_a),
              "a message to a merged task whose worktree folder a removal left half done makes the worktree again, in place of that folder",
              f"{s2} {said} {[e['data'] for e in v['events'][-3:]]}"[:600])

        # Once the file is gone, the look after the next start clears what the merge kept. A task merged before
        # Workroom kept its last commit (head_sha) still shows its change once its branch is deleted.
        (wt_b / "by-hand.txt").unlink()
        h.kill(signal.SIGTERM)
        # Lines of an agent's program from 31 days ago, and from now.
        con = sqlite3.connect(home / "workroom.db")
        old_ts = int(time.time()) - 31 * 24 * 3600
        con.execute("INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?, 1, 1, 'in', 'old line')", (old_ts,))
        con.execute("INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?, 1, 1, 'in', 'new line')", (int(time.time()),))
        con.execute("UPDATE tasks SET head_sha = '' WHERE id = ?", (b,))
        before = con.execute("SELECT COUNT(*) FROM frames").fetchone()[0]
        con.commit(); con.close()
        h2 = Workroom(home).start(); others.append(h2)
        h.proc, h.url = h2.proc, h2.url
        swept = until(lambda: [e["detail"] for e in h.entries("workroom.tidy")], "the tidy after a start", 60, 0.5)
        check(swept and swept[0]["tasks"] == [{"task": b, "worktree_removed": True, "branch_removed": True}] and not wt_b.exists() and not has_branch(br_b)
              and wt_a.is_dir() and (wt_c / ".env").exists(),
              "after a start, Workroom clears a merged task's worktree and branch that were left, and writes what it cleared; an open task keeps its own, and an ignored file still keeps one",
              str(swept))
        d = h.ok("GET", f"/api/tasks/{b}/diff")
        check([f["path"] for f in d["files"]] == ["b.txt"] and d["head"],
              "a task merged before its last commit was kept still shows its change after the tidy deletes its branch", str(d)[:300])
        con = sqlite3.connect(home / "workroom.db")
        bodies = [r[0] for r in con.execute("SELECT body FROM frames")]
        con.close()
        check(swept and swept[0]["frames_removed"] >= 1 and "old line" not in bodies and "new line" in bodies and len(bodies) >= before - swept[0]["frames_removed"],
              "and it forgets the lines of agents' programs older than 30 days, keeping the newer ones", f"{swept} {len(bodies)} of {before}")
        h.kill(signal.SIGTERM)

        # The files of a removed worktree (gigabytes of build output, say) are deleted after it is taken out of the
        # repository, with nothing waiting for that: here their deleting is made to take 8 seconds (a debug build's
        # WORKROOM_TEST_SLOW_REMOVE), and the merge, and a turn of another task right after it, do not wait for it.
        slow_repo = new_repo(base / "repo-tidy-slow")
        hs = Workroom(base / "h-tidy-slow", {"WORKROOM_TEST_SLOW_REMOVE": "8000"}).start(); others.append(hs)
        ps = hs.ok("POST", "/api/projects", {"path": str(slow_repo)})["id"]
        x = hs.new_task(ps, "writenow x.txt x\nwritenow node_modules/p/index.js 1", title="Big", mode="accept-edits", start=True)
        y = hs.new_task(ps, "writenow y.txt y", title="Other", mode="accept-edits", start=True)
        vx = hs.wait(x, lambda v: idle(v) and v["turns"])
        hs.wait(y, lambda v: idle(v) and v["turns"])
        wt_x = pathlib.Path(vx["task"]["worktree"])
        aside = lambda: [p for p in wt_x.parent.iterdir() if p.name.startswith(f".{wt_x.name}.removing-")]
        t0 = time.time()
        status, _ = hs.finish(x)
        merge_secs = time.time() - t0
        hs.ok("POST", f"/api/tasks/{y}/prompt", {"text": "writenow y2.txt more"})
        hs.wait(y, lambda v: idle(v) and len(v["turns"]) == 2, secs=6)
        both_secs = time.time() - t0
        moved = aside()
        check(status == 200 and merge_secs < 4 and both_secs < 6 and not wt_x.exists() and moved and (moved[0] / "node_modules" / "p" / "index.js").exists()
              and record_of(hs, x, "task.merge")[0]["worktree_removed"],
              "a merge takes the worktree out at once and does not wait while its files are deleted, nor does another task's next turn",
              f"{status} merge {merge_secs:.1f}s, with the turn {both_secs:.1f}s, aside {moved}")
        until(lambda: not aside(), "the files moved aside to be deleted", 30, 0.5)
        check(True, "the files moved aside are deleted after")
        hs.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the tidy checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
