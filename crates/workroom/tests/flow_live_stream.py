"""The flow check's `live_stream` part, in a Workroom of its own: `flow.py WORKROOM --only live_stream` runs it alone.
What the parts share is in flowlib.py."""
import threading, urllib.request
from flowlib import check, idle, new_repo, Workroom


def live_stream(base, others):
    """The page's live stream (/api/events) sends every event, in the order of their numbers, while several turns
    write events at once. It drops an event numbered at or below the last it sent, so an event overtaken on its way
    by a later one was lost to every open page until it read the task again (a task page could miss its agent's
    steps and requests)."""
    try:
        home, repo = base / "h-live", new_repo(base / "repo-live")
        h = Workroom(home).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        got, done = [], threading.Event()

        def listen():
            with urllib.request.urlopen(h.url + "/api/events?after=0", timeout=120) as r:
                for raw in r:
                    line = raw.decode().strip()
                    if line.startswith("id: "):
                        got.append(int(line[4:]))
                    if done.is_set():
                        return

        reader = threading.Thread(target=listen, daemon=True)
        reader.start()
        prompt = "quiet\n" + "\n".join(["read README.md"] * 80)
        tasks = [h.ok("POST", "/api/tasks", {"project_id": project, "title": f"Reads {i}", "prompt": prompt})["id"] for i in range(6)]
        starts = [threading.Thread(target=h.ok, args=("POST", f"/api/tasks/{t}/start")) for t in tasks]
        for s in starts: s.start()
        for s in starts: s.join()
        for t in tasks:
            h.wait(t, lambda v: idle(v) and v["turns"], secs=120)
        # One more event, after all of theirs, so the reader has read everything before it stops.
        last = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Last", "prompt": "say done"})["id"]
        h.ok("POST", f"/api/tasks/{last}/start")
        h.wait(last, lambda v: idle(v) and v["turns"])
        done.set()
        wanted = [e["id"] for t in tasks for e in h.task(t)["events"]]
        missed = sorted(set(wanted) - set(got))
        check(len(wanted) > 600 and not missed, "every event of six turns at once reaches the live stream",
              f"{len(missed)} of {len(wanted)} missed: {missed[:12]}")
        check(got == sorted(set(got)), "the live stream sends events in the order of their numbers, each once",
              str([(a, b) for a, b in zip(got, got[1:]) if b <= a][:8]))
    except Exception as e:
        check(False, "live_stream ran to the end", repr(e))
