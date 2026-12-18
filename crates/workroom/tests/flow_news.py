"""The flow check's `news` part, in a Workroom of its own: `flow.py WORKROOM --only news` runs it alone.
What the parts share is in flowlib.py."""
import json
import pathlib
import signal
import sqlite3
from flowlib import check, new_repo, Workroom

NEWS = json.loads((pathlib.Path(__file__).resolve().parent.parent / "src" / "news.json").read_text())


def news(base, others):
    """What's new: a new install tells nothing (all of it is new to the person); after an update the first start tells
    what is new since the last one with one notice behind the bell, which opens the What's new window; a start with
    nothing new tells nothing; and GET /api/news lists every entry, newest first."""
    home, repo = base / "h-news", new_repo(base / "repo-news")
    h = Workroom(home)
    h.start(); others.append(h)

    def news_notices():
        return [n for n in h.ok("GET", "/api/notices")["notices"] if n["kind"] == "news"]

    def restart(forget=()):
        """Stop, forget that some entries were told (as an older Workroom that never had them would), start again."""
        h.kill(signal.SIGTERM)
        con = sqlite3.connect(home / "workroom.db")
        for i in forget:
            con.execute("DELETE FROM news_told WHERE id = ?", (i,))
        con.commit(); con.close()
        h.start()

    got = h.ok("GET", "/api/news")["entries"]
    check([e["id"] for e in got] == [e["id"] for e in NEWS] and all(e["title"] and e["body"] and e["date"] for e in got)
          and [e["date"] for e in got] == sorted((e["date"] for e in got), reverse=True),
          "GET /api/news lists every entry of the program's list, each with a date, a title and words, newest first", str(got)[:300])
    check(news_notices() == [], "a new install tells nothing as news: what is there is all new to the person")

    # An install in use: something made, then an update brings one entry it has not told.
    h.ok("POST", "/api/projects", {"path": str(repo)})
    h.ok("POST", "/api/chats", {"prompt": "say hello"})
    restart(forget=[NEWS[0]["id"]])
    told = news_notices()
    check(len(told) == 1 and told[0]["title"] == f"What's new: {NEWS[0]['title']}" and told[0]["body"] == NEWS[0]["body"]
          and told[0]["open"] == "news" and told[0]["read"] is False and told[0]["key"] == f"news-{NEWS[0]['id']}",
          "after an update, the first start tells the one new entry with one unread notice that opens What's new", str(told))

    restart()
    check(len(news_notices()) == 1, "a start with nothing new tells nothing more", str(news_notices()))

    # Several entries since the last look are one notice that names them all, not one each.
    h.ok("POST", "/api/notices/read", {"all": True})
    restart(forget=[e["id"] for e in NEWS[:2]])
    told = news_notices()
    check(len(told) == 2 and told[0]["title"] == "What's new: 2 changes since you last looked"
          and told[0]["body"] == " · ".join(e["title"] for e in NEWS[:2]) and told[0]["read"] is False and told[1]["read"] is True,
          "several new entries are one notice that names each, newest first", str(told))

    # An install from before the list (nothing told, items there) hears of all of it once.
    restart(forget=[e["id"] for e in NEWS])
    told = news_notices()
    check(len(told) == 3 and told[0]["title"] == f"What's new: {len(NEWS)} changes since you last looked",
          "an install from before the list hears of every entry once", str(told[:1]))
    restart()
    check(len(news_notices()) == 3, "and is not told again at the next start")

    # An install from before the list that made no item yet, but was set up (a project, an organization of its own):
    # it is not a new install, and hears of every entry once too.
    for name, what, setup in (("project", "a project", lambda u: u.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-news-used"))})),
                              ("organization", "an organization", lambda u: u.ok("POST", "/api/orgs", {"name": "Newsroom"}))):
        uhome = base / f"h-news-{name}"
        u = Workroom(uhome, extra_env={"WORKROOM_CONFIG": str(base / f"news-{name}" / "settings.toml")})
        u.start(); others.append(u)
        setup(u)
        check(u.ok("GET", "/api/state")["tasks"] == [], f"the install with {what} has made no item")
        u.kill(signal.SIGTERM)
        con = sqlite3.connect(uhome / "workroom.db")
        con.execute("DELETE FROM news_told")
        con.commit(); con.close()
        u.start()
        told = [n for n in u.ok("GET", "/api/notices")["notices"] if n["kind"] == "news"]
        check(len(told) == 1 and told[0]["title"] == f"What's new: {len(NEWS)} changes since you last looked",
              f"an install from before the list with {what} and no item hears of every entry once", str(told[:1]))
