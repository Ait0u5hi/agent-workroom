"""The flow check's `git_view` part, in a Workroom of its own: `flow.py WORKROOM --only git_view` runs it alone.
What the parts share is in flowlib.py."""
import pathlib, signal, subprocess
from flowlib import answer_all, check, git, idle, new_repo, says, Workroom


def git_view(base, others):
    """In the sandbox git reads the task's repository, read-only: an agent's command sees its change against the commit
    it started on, the history and the base branch, and cannot write the view, the repository's settings or a commit;
    the next turn's view is at the commit Workroom made; a check gets the same view through a `.git` file, and a quick
    chat gets none."""
    try:
        home, repo = base / "h-gitview", new_repo(base / "repo-gitview")
        (repo / "src").mkdir()
        (repo / "src" / "b.txt").write_text("b\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "second")
        git(repo, "config", "remote.origin.url", "https://someone:hunter2@example.invalid/r.git")
        h = Workroom(home, {"WORKROOM_RULES_COMMANDS": "allow", "WORKROOM_RULES_EDITS": "allow"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        t = h.new_task(project, "\n".join([
            "writenow src/b.txt b-changed",
            "writenow new.txt new",
            "bash cd src && git status --short && echo BRANCH=$(git rev-parse --abbrev-ref HEAD)",
            "bash git log --format=LOG:%s",
            "bash git diff --name-only main && echo FILES=$(git ls-files | wc -l)",
            "bash git config --get remote.origin.url; echo REMOTE=$?",
            "bash git add new.txt; echo ADD=$?; git -c user.name=a -c user.email=a@example.invalid commit -qm sneaky; echo COMMIT=$?",
            "bash git config core.fsmonitor 'touch /tmp/x'; echo CONFIG=$?; printf 'x' > \"$GIT_DIR/HEAD\"; echo HEADWRITE=$?",
        ]), title="Git view", start=True)
        v = answer_all(h, t)
        said = "\n".join(says(v)) + "\n" + "\n".join(str(e["data"]) for e in v["events"] if e["kind"] in ("tool_result", "tool"))
        check("'M b.txt\\n?? ../new.txt" in said and "BRANCH=" + v["task"]["branch"] in said,
              "git status in the sandbox shows the agent's change against the commit it started on, from a folder of the work copy",
              said[-800:])
        check("LOG:second" in said and "LOG:first" in said, "git log shows the repository's history", said[-600:])
        check("src/b.txt" in said and "FILES=2" in said, "git diff against the base branch and git ls-files work", said[-600:])
        check("REMOTE=1" in said and "hunter2" not in said, "the repository's own settings (its remote and the sign-in in it) are not shown", said[-600:])
        check("ADD=128" in said and "COMMIT=128" in said and "CONFIG=255" in said and "HEADWRITE=0" not in said,
              "nothing in the view can be written: no add, no commit, no setting, no file", said[-800:])
        wt = pathlib.Path(v["task"]["worktree"])
        log = git(wt, "log", "--format=%s")
        check("sneaky" not in log, "the repository has no commit the agent tried to make", log)
        fsmonitor = subprocess.run(["git", "-C", str(repo), "config", "--get", "core.fsmonitor"], capture_output=True, text=True).stdout
        check(fsmonitor == "", "and no setting the agent tried to write", fsmonitor)
        status = git(wt, "status", "--porcelain")
        check(status == "", "Workroom committed the work as before", status)

        # The next turn starts from the commit Workroom made: the view is there, with nothing left to show.
        h.prompt(t, "bash git status --short; echo CLEAN=$?; git log -1 --format=LAST:%s")
        v = answer_all(h, t)
        said = "\n".join(says(v)) + "\n" + "\n".join(str(e["data"]) for e in v["events"] if e["kind"] in ("tool_result", "tool"))
        last = git(wt, "log", "-1", "--format=%s").strip()
        check(f"LAST:{last}" in said.split("CLEAN=0")[-1], "the next turn's view is at the commit Workroom made after the last turn", said[-600:])

        # A check gets the view through a `.git` file, at the commit it checks.
        h.ok("POST", f"/api/projects/{project}/check-command",
             {"command": "test -f .git && git log -1 --format=CHECKED:%H && git status --short && echo CHECK-STATUS-DONE"})
        h.ok("POST", f"/api/tasks/{t}/check")
        v = h.wait(t, lambda v: v.get("check") and v["check"]["by"] == "person" and v["check"]["state"] not in ("running",), secs=60)
        head = git(wt, "rev-parse", "HEAD").strip()
        out = v["check"]["output"]
        check(v["check"]["state"] == "passed" and f"CHECKED:{head}" in out and "CHECK-STATUS-DONE" in out,
              "a check reads the repository at the commit it checks", str(v["check"])[:600])
        check(not (wt / ".git").is_file() or (wt / ".git").read_text().startswith("gitdir: ") and "git-views" not in (wt / ".git").read_text(),
              "the check's .git file stays in its sandbox")

        # A quick chat has no view: its repository holds the other chats.
        c = h.ok("POST", "/api/chats", {"prompt": "bash git log --format=%s; echo CHATGIT=$?"})["id"]
        v = answer_all(h, c)
        said = "\n".join(says(v)) + "\n" + "\n".join(str(e["data"]) for e in v["events"] if e["kind"] in ("tool_result", "tool"))
        check("CHATGIT=128" in said, "a quick chat's sandbox has no repository to read", said[-400:])
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the git view checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
