"""The flow check's `orgs` part, in a Workroom of its own: `flow.py WORKROOM --only orgs` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, subprocess
from flowlib import answer_all, check, idle, new_repo, says, until, Workroom, WORKROOM


def orgs(base, others):
    """Organizations: folders of files beside the settings file. A project offers its organization's named agents and
    no other's, the organization's notes reach the author as they were when the task was made, a wrong file is said
    and not used, and the record says which organization each entry belongs to."""
    try:
        cfg = base / "org-settings" / "config.toml"
        root = cfg.parent
        # A setup from before organizations: a named agent in agents/, and nothing else.
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "writer.md").write_text("---\nname: Writer\nkind: claude\n---\ndefault-agent-rule\n")
        h = Workroom(base / "h-orgs", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-org-a"))})["id"]
        pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-org-b"))})["id"]
        listed = h.ok("GET", "/api/orgs")["orgs"]
        check(len(listed) == 1 and listed[0]["id"] == "default" and listed[0]["builtin"] and listed[0]["ok"] and listed[0]["name"] == "Default"
              and [a["id"] for a in listed[0]["agents"]] == ["writer"] and listed[0]["projects"] == [pa, pb] and listed[0]["problems"] == []
              and not (root / "orgs").exists() and not (root / "org.md").exists(),
              "a setup from before organizations is the built-in organization, with its agents and projects and nothing moved", json.dumps(listed)[:500])

        # Making one: a folder with org.md, and the places for its agents and workflows.
        refused = []
        for body, status, why in (({"id": "default", "name": "Again"}, 409, "already"), ({"id": "News Room", "name": "x"}, 400, "folder name"),
                                  ({"id": "x", "name": ""}, 400, "needs a name"), ({"id": "x", "name": "a\nb"}, 400, "one line")):
            got, said = h.call("POST", "/api/orgs", body)
            refused.append((got == status and why in said.get("error", "")) or (body, got, said))
        check(all(r is True for r in refused) and not (root / "orgs").exists(), "an organization that cannot be is refused, and nothing is written",
              str([r for r in refused if r is not True])[:500])
        made = h.ok("POST", "/api/orgs", {"name": "Newsroom", "about": "Writes the weekly letter", "notes": "org-note-one\r\n"})
        folder = root / "orgs" / "newsroom"
        check(made["org"]["id"] == "newsroom" and (folder / "org.md").read_text() == "---\nschema_version: 1\nname: Newsroom\nabout: Writes the weekly letter\n---\n\norg-note-one\n"
              and (folder / "agents").is_dir() and (folder / "workflows").is_dir() and not any((folder / "workflows").iterdir()),
              "a new organization is a folder with an org.md, and empty places for its agents and its workflows", (folder / "org.md").read_text() if folder.exists() else str(made))
        check(h.call("POST", "/api/orgs", {"name": "Newsroom"})[0] == 409, "a second with the same id is refused")
        h.ok("POST", "/api/orgs/newsroom/agents", {"name": "Editor", "kind": "claude", "instructions": "editor-rule"})
        check((folder / "agents" / "editor.md").exists() and not (root / "agents" / "editor.md").exists()
              and h.call("POST", "/api/orgs/nobody/agents", {"name": "x", "kind": "claude"})[0] == 404
              and h.call("POST", "/api/orgs/..%2F..%2Fx/agents", {"name": "x", "kind": "claude"})[0] == 404,
              "its named agents are files of its own folder; an organization that is not there takes none")

        # A project belongs to one organization, by the settings file.
        status, said = h.call("POST", f"/api/projects/{pb}/settings", {"key": "org", "value": "nobody"})
        check(status == 400 and said.get("error") == 'there is no organization "nobody"' and not cfg.exists(),
              "a project is not put in an organization that is not there: one named in the body is a wrong request (400)", str(said))
        v = h.ok("POST", f"/api/projects/{pb}/settings", {"key": "org", "value": "newsroom"})
        state = {p["id"]: p for p in h.ok("GET", "/api/state")["projects"]}
        check(v["org"] == "newsroom" and 'org = "newsroom"' in cfg.read_text() and state[pb]["org"] == "newsroom" and state[pa]["org"] == "default"
              and state[pb]["own_settings"] == [],
              "a project is put in an organization with one key of its table in the settings file, and has no settings of its own for it", cfg.read_text())
        offered = lambda project: [a["id"] for a in h.ok("GET", f"/api/projects/{project}/agents")["agents"]]
        check(offered(pb) == ["editor"] and offered(pa) == ["writer"] and [a["id"] for a in h.ok("GET", "/api/orgs/default/agents")["agents"]] == ["writer"],
              "a project offers the named agents of its own organization and not another's", f"{offered(pa)} {offered(pb)}")
        check(h.call("GET", "/api/agents")[0] == 404 and h.call("GET", f"/api/agents?project={pa}")[0] == 404
              and h.call("POST", "/api/agents", {"name": "Stray", "kind": "claude"})[0] == 404,
              "named agents are read and written only under their organization's path; the old /api/agents alias is gone")
        check(h.call("POST", f"/api/projects/{pb}/org", {"org": "newsroom"})[0] == 404 and h.call("POST", f"/api/projects/{pb}/workflow", {"workflow": ""})[0] == 404
              and h.ok("GET", f"/api/projects/{pb}/settings")["org"] == "newsroom",
              "a project's organization and workflow are keys of POST /api/projects/N/settings, which has no routes of their own beside it")
        # One envelope, one wording, one status rule: 404 for what the path names, 400 for what the body names.
        answers = [h.call("GET", "/api/tasks/999999"), h.call("GET", "/api/tasks/nine"), h.call("GET", "/api/projects/nine/agents"),
                   h.call("POST", "/api/tasks", {"project_id": 999999, "title": "x", "prompt": "x"}), h.call("GET", "/api/orgs/nobody/agents"),
                   h.call("POST", "/api/projects/999999/settings", {"key": "org", "value": "default"})]
        check([(s, d) for s, d in answers] == [(404, {"error": "there is no task 999999"}), (400, {"error": 'not an id: "nine"'}), (400, {"error": 'not an id: "nine"'}),
                                               (400, {"error": "there is no project 999999"}), (404, {"error": 'there is no organization "nobody"'}),
                                               (404, {"error": "there is no project 999999"})],
              "a refusal is {\"error\": WORDS}: a thing the path names that is not there is 404 \"there is no KIND ID\", an id that is not a number 400, a thing the body names 400", str(answers))
        check(h.ok("POST", f"/api/projects/{pb}/settings", {"key": "org", "value": "newsroom"})["ok"] is True
              and h.ok("POST", f"/api/projects/{pb}/settings", {"key": "agent.egress", "unset": True})["ok"] is True
              and h.ok("POST", "/api/settings", {"key": "agent.egress", "unset": True})["ok"] is True,
              "a settings change answers ok: true with the settings view, also when nothing needed writing")
        s1, d1 = h.call("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x", "agent": "writer"})
        s2, d2 = h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x", "agent": "editor"})
        check(s1 == 400 and "no named agent" in d1.get("error", "") and "newsroom" in d1.get("error", "") and s2 == 400 and "no named agent" in d2.get("error", ""),
              "a task cannot be started as another organization's agent", f"{d1} {d2}")

        # The organization's notes reach the author as they were when the task was made.
        t = h.ok("POST", "/api/tasks", {"project_id": pb, "title": "Letter", "prompt": "argv\nwrite letter.txt hi", "agent": "editor"})
        check(t["org"] == "newsroom" and t["org_name"] == "Newsroom" and t["org_notes"] == "org-note-one" and t["agent_notes"] == "editor-rule",
              "a task keeps its organization and that organization's notes in its own row", json.dumps({k: t.get(k) for k in ("org", "org_name", "org_notes")}))
        changed = h.ok("POST", "/api/orgs/newsroom", {"notes": "org-note-two"})
        check(changed["org"]["name"] == "Newsroom" and "org-note-two" in (folder / "org.md").read_text() and "about: Writes the weekly letter" in (folder / "org.md").read_text(),
              "a change writes org.md again, and what the change leaves out stays", (folder / "org.md").read_text())
        h.ok("POST", f"/api/tasks/{t['id']}/start"); v = answer_all(h, t["id"])
        args = [x for x in says(v) if x.startswith("args: ")]
        check(len(args) == 1 and "org-note-one" in args[0] and "org-note-two" not in args[0] and "Newsroom" in args[0] and "editor-rule" in args[0]
              and args[0].index("org-note-one") < args[0].index("editor-rule"),
              "the author is told its organization's notes as they were when the task was made, before its named agent's own", str(args)[-400:])
        plain = h.ok("POST", "/api/tasks", {"project_id": pb, "title": "Plain", "prompt": "argv"})["id"]
        h.ok("POST", f"/api/tasks/{plain}/start"); v = h.wait(plain, idle)
        check(any("org-note-two" in x for x in says(v)), "a task of the organization's project with no named agent is told the notes too", str(says(v))[-300:])
        other = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Elsewhere", "prompt": "argv\nwrite a.txt hi", "agent": "writer"})["id"]
        h.ok("POST", f"/api/tasks/{other}/start"); v = answer_all(h, other)
        check(not any("org-note" in x or "editor-rule" in x for x in says(v)) and any("default-agent-rule" in x for x in says(v)),
              "a task of another organization is told none of them", str(says(v))[-300:])

        # The record: which organization, and an agent's name with its organization outside the built-in one.
        entries = h.entries()
        mine = [e for e in entries if e["subject"] == f"task/{t['id']}"]
        theirs = [e for e in entries if e["subject"] == f"task/{other}"]
        create = [e for e in mine if e["action"] == "task.create"][0]
        check(len(mine) > 3 and all(e["detail"].get("org") == "newsroom" for e in mine) and len(theirs) > 3 and all(e["detail"].get("org") == "default" for e in theirs)
              and create["actor"] == "person" and create["detail"]["org_notes"] == {"name": "Newsroom", "notes": "org-note-one"},
              "every record entry of a task carries its organization, and task.create holds the notes in full",
              str([(e["action"], e["detail"].get("org")) for e in mine + theirs])[:600])
        actors = lambda es: sorted({e["actor"] for e in es if e["actor"].startswith("agent:")})
        check(actors(mine) == ["agent:newsroom/claude"] and actors(theirs) == ["agent:claude"],
              "an agent is named with its organization in the record, and as before in the built-in one", f"{actors(mine)} {actors(theirs)}")
        acts = [(e["action"], e["actor"], e["subject"], e["detail"].get("org")) for e in entries if e["action"].startswith(("org.", "named_agent.", "project.org", "project.add"))]
        check(acts == [("project.add", "person", f"project/{pa}", "default"), ("project.add", "person", f"project/{pb}", "default"),
                       ("org.add", "person", "org/newsroom", "newsroom"), ("named_agent.add", "person", "agents", "newsroom"),
                       ("project.org", "person", f"project/{pb}", "newsroom"), ("org.change", "person", "org/newsroom", "newsroom")],
              "making and changing an organization, its agents and its projects is in the record, by the person, with the organization", str(acts))
        check(h.ok("GET", "/api/record/verify?fresh=1").get("ok") is True, "and the record still checks from its first entry", str(h.ok("GET", "/api/record/verify?fresh=1"))[:300])

        # A quick chat is in the built-in organization unless it names one.
        c1 = h.ok("POST", "/api/chats", {"prompt": "argv"})
        c2 = h.ok("POST", "/api/chats", {"prompt": "argv", "org": "newsroom", "agent": "editor"})
        check(c1["org"] == "default" and c1["org_notes"] == "" and c2["org"] == "newsroom" and c2["org_notes"] == "org-note-two" and c2["named_agent"] == "editor"
              and h.call("POST", "/api/chats", {"prompt": "argv", "org": "nobody"})[0] == 400,
              "a quick chat is in the built-in organization unless it names another, which must be there", json.dumps({k: (c1.get(k), c2.get(k)) for k in ("org", "org_notes")}))
        h.wait(c1["id"], idle); h.wait(c2["id"], idle)

        # Files written by hand: one wrong agent is left out alone; a wrong org.md refuses the organization.
        (folder / "agents" / "by-hand.md").write_text("---\nname: By hand\nkind: claude\negress: example.com:443\n---\n")
        (folder / "agents" / "elsewhere.md").write_text("---\nname: Elsewhere\nkind: claude\naccount: nobody\n---\n")
        research = root / "orgs" / "research"; research.mkdir()
        (research / "org.md").write_text("---\nschema_version: 1\nname: Research\nrules.commands: allow\n---\nnotes\n")
        (root / "orgs" / "later").mkdir()
        (root / "orgs" / "later" / "org.md").write_text("---\nschema_version: 2\nname: Later\n---\n")
        by = {o["id"]: o for o in h.ok("GET", "/api/orgs")["orgs"]}
        probs = {p["file"]: p["problem"] for p in by["newsroom"]["problems"]}
        check(by["newsroom"]["ok"] and set(probs) == {"orgs/newsroom/agents/by-hand.md", "orgs/newsroom/agents/elsewhere.md"}
              and "egress" in probs["orgs/newsroom/agents/by-hand.md"] and "not in the settings file" in probs["orgs/newsroom/agents/elsewhere.md"]
              and {a["id"]: a["ok"] for a in by["newsroom"]["agents"]} == {"by-hand": False, "editor": True, "elsewhere": False},
              "a named agent's file with a key Workroom does not know, or an account this machine does not have, is said and left out; the rest still load", json.dumps(by["newsroom"])[:700])
        check(h.call("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x", "agent": "by-hand"})[0] == 400
              and h.call("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x", "agent": "editor"})[0] == 200,
              "a task is not started as the wrong one, and still is as its neighbour")
        check(by["research"]["ok"] is False and "rules.commands" in by["research"]["problem"] and by["research"]["problems"][0]["file"] == "orgs/research/org.md"
              and by["later"]["ok"] is False and "schema_version" in by["later"]["problem"],
              "an org.md with a key that could widen the rules, or of a version this program does not read, is said and the organization is not used", json.dumps([by["research"], by["later"]])[:500])
        s1, d1 = h.call("POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "research"})
        s2, d2 = h.call("GET", "/api/orgs/research/agents")
        check(s1 == 409 and "cannot be used" in d1.get("error", "") and s2 == 409 and 'org = "research"' not in cfg.read_text(),
              "no project is put in it and it offers no agents", f"{d1} {d2}")
        good = (folder / "org.md").read_text()
        (folder / "org.md").write_text(good.replace("name: Newsroom\n", "name: Newsroom\ntools: /opt/tools\n"))
        s1, d1 = h.call("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x"})
        s2, _ = h.call("GET", f"/api/projects/{pb}/agents")
        check(s1 == 400 and "cannot be used" in d1.get("error", "") and "tools" in d1.get("error", "") and s2 == 409
              and h.call("POST", "/api/tasks", {"project_id": pa, "title": "x", "prompt": "x"})[0] == 200,
              "while an organization's org.md is wrong no task is made in it, with or without a named agent; other organizations go on", str(d1))
        (folder / "org.md").write_text(good)
        check(h.call("POST", "/api/tasks", {"project_id": pb, "title": "x", "prompt": "x"})[0] == 200, "mended, it is used again with no restart")

        # The command line reads the same files.
        r = subprocess.run([WORKROOM, "config", "orgs"], env=h.env, capture_output=True, text=True)
        check(r.returncode == 1 and "newsroom   Newsroom" in r.stdout and "research   NOT USED" in r.stdout and "agent by-hand   NOT USED" in r.stdout and "agent editor   Editor (claude)" in r.stdout,
              "workroom config orgs lists every organization and what is wrong with any file, and ends with 1 when one is", r.stdout + r.stderr)
        repo_a = str((base / "repo-org-a").resolve())
        r1 = subprocess.run([WORKROOM, "config", "project", repo_a, "set", "org", "research"], env=h.env, capture_output=True, text=True)
        r2 = subprocess.run([WORKROOM, "config", "project", repo_a, "set", "org", "newsroom"], env=h.env, capture_output=True, text=True)
        r3 = subprocess.run([WORKROOM, "config", "project", repo_a, "get", "org"], env=h.env, capture_output=True, text=True)
        check(r1.returncode != 0 and "cannot be used" in r1.stderr and r2.returncode == 0 and r3.stdout.strip() == "newsroom",
              "workroom config project DIR set org puts a project in an organization that can be used, and no other", r1.stderr + r2.stdout + r2.stderr + r3.stdout)
        until(lambda: "editor" in offered(pa), "the running Workroom to follow the settings file", 10, 0.1)
        check("editor" in offered(pa) and "writer" not in offered(pa), "a running Workroom follows the settings file", str(offered(pa)))
        r4 = subprocess.run([WORKROOM, "config", "project", repo_a, "unset", "org"], env=h.env, capture_output=True, text=True)
        check(r4.returncode == 0 and repo_a not in cfg.read_text(), "and unset puts it back in the built-in one, leaving no empty table", cfg.read_text())

        # Removing: refused while a project is in it; the record keeps the files.
        status, said = h.call("POST", "/api/orgs/newsroom/remove")
        check(status == 409 and "repo-org-b" in said.get("error", "") and (folder / "org.md").exists(), "an organization is not removed while a project is in it", str(said))
        check(h.call("POST", "/api/orgs/default/remove")[0] == 409 and h.call("POST", "/api/orgs/nobody/remove")[0] == 404, "nor is the built-in one, or one that is not there")
        h.ok("POST", f"/api/projects/{pb}/settings", {"key": "org", "value": "default"})
        (folder / "workflows" / "mine.md").write_text("a person's own file\n")
        gone = h.ok("POST", "/api/orgs/newsroom/remove")
        check(gone["left"] is True and not (folder / "org.md").exists() and not (folder / "agents").exists() and (folder / "workflows" / "mine.md").exists(),
              "removing takes its org.md and its named agents, and leaves what else the person keeps in the folder", str(gone))
        removed = h.entries("org.remove")[0]
        files = {f["file"]: f["text"] for f in removed["detail"]["files"]}
        check(removed["actor"] == "person" and removed["detail"]["org"] == "newsroom" and files.get("orgs/newsroom/org.md") == good
              and "editor-rule" in files.get("orgs/newsroom/agents/editor.md", ""),
              "the record keeps what its files said", str(removed["detail"])[:400])
        h.ok("POST", "/api/orgs/research/remove")
        check(not research.exists(), "an organization whose org.md is wrong can still be removed, and an empty folder goes with it")
        done = h.task(t["id"])["task"]
        check(done["org"] == "newsroom" and done["org_notes"] == "org-note-one", "a task made in an organization keeps what it was made with after the organization is gone")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the organization checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
