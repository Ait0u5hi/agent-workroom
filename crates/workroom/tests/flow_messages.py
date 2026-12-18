"""The flow check's `messages` part, in a Workroom of its own: `flow.py WORKROOM --only messages` runs it alone.
What the parts share is in flowlib.py."""
import json, sqlite3, subprocess, time
from flowlib import (answer_all, check, idle, new_repo, OWN_SERVER, record_of, says, step_yaml, until, workflow_yaml,
    Workroom, WORKROOM)


def messages(base, others):
    """Messages between agents: Workroom serves its own tools (list_peers, send_message, read_messages) to the agent
    of every item, through the sandbox's proxy, so the sender is the session's item and not what an agent says it is.
    A note waits for the recipient's next turn; a question starts an idle recipient. A chain of agents starting each
    other is held for the person after four messages; the person lets it go or drops it. Every message is in the
    record, and none is asked about as a permission."""
    home, repo, other_repo = base / "h-msg", new_repo(base / "repo-msg"), new_repo(base / "repo-msg-other")
    h = Workroom(home)
    h.start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    elsewhere = h.ok("POST", "/api/projects", {"path": str(other_repo)})["id"]

    def started(project_id, title, prompt="say ready"):
        tid = h.new_task(project_id, prompt, title=title, start=True)
        h.wait(tid, idle)
        return tid

    def turn(tid, prompt):
        before = len(h.task(tid)["turns"]) if "turns" in h.task(tid) else None
        h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": prompt})
        return h.wait(tid, lambda v: idle(v) and (before is None or len(v["turns"]) > before))

    def said_json(view, prefix="workroom said: "):
        line = next((x for x in reversed(says(view)) if x.startswith(prefix)), None)
        return json.loads(line[len(prefix):]) if line else {"missing": says(view)[-3:]}

    sec = started(project, "Security pass")
    qa = started(project, "QA pass")
    away = started(elsewhere, "Another project's item")

    # The tools are on the agent's list, as Workroom's own server, and the sandbox says so.
    v = turn(sec, "mcp\nargv")
    check("mcp servers: workroom (http http://127.0.0.1:8081/.workroom/mcp)" in says(v),
          "the agent is given Workroom's own server, at the sandbox's second port", str([x for x in says(v) if "mcp" in x]))
    sandbox = record_of(h, sec, "session.sandbox")[0]
    check(sandbox["messages"] is True and any(line.startswith("messages: ") for line in sandbox["fence"]),
          "the record says the session has the message tools", str(sandbox.get("fence"))[:500])

    # Only the message tools' own address goes past the proxy: a place of this machine on a network list (a model
    # server at localhost) is still reached through it, not straight, where nothing listens in the sandbox.
    v = turn(sec, "env NO_PROXY\nenv no_proxy")
    check("NO_PROXY=127.0.0.1:8081" in says(v) and "no_proxy=127.0.0.1:8081" in says(v),
          "the sandbox's NO_PROXY names the message tools' address and nothing else of this machine", str(says(v)[-2:]))

    # Peers: the open items of the same project, not this one and not another project's.
    v = turn(sec, "wr list_peers {}")
    peers = said_json(v).get("peers", [])
    check([p["item"] for p in peers] == [qa] and peers[0]["title"] == "QA pass",
          "list_peers shows the other item of the project, and no item of another project", str(peers))
    check(peers[0]["agent"].startswith("Agent on \u201cQA pass\u201d (") and peers[0]["waits_for_person"] is None,
          "an agent with no name of its own is told apart by its item", str(peers[0]))
    check(not record_of(h, sec, "permission.ask") and v["permissions"] == [],
          "Workroom's own tools are not asked about: the person is not asked to approve a message", str(record_of(h, sec, "permission.ask"))[:300])
    v = turn(sec, f'wr send_message {{"to": {away}, "text": "say hello"}}')
    check(any(x.startswith("workroom refused: ") and "not one you can message" in x for x in says(v)),
          "a message to another project's item is refused", str(says(v)[-2:]))
    v = turn(sec, f'wr send_message {{"to": {sec}, "text": "say hello"}}')
    check(any("your own item" in x for x in says(v)), "a message to the agent's own item is refused", str(says(v)[-2:]))

    # A note waits: the recipient is not started, and is given it at its next turn.
    v = turn(sec, f'wr send_message {{"to": {qa}, "text": "say the note came"}}')
    sent = said_json(v)
    note = sent.get("id")
    box = h.ok("GET", f"/api/tasks/{qa}/messages")
    check(sent.get("state") == "waiting" and box["waiting"] == 1 and idle(h.task(qa)) and box["messages"][0]["from_task"] == sec
          and box["messages"][0]["dir"] == "in", "a note waits for the recipient, which is not started by it", str(sent) + str(box)[:400])
    v = turn(qa, "say going on")
    check("the note came" in says(v), "the note is given to the recipient's next turn, as words it reads", str(says(v)[-3:]))
    given = [m for m in h.ok("GET", f"/api/tasks/{qa}/messages")["messages"] if m["id"] == note]
    check(given and given[0]["state"] == "delivered", "the note is marked given", str(given))
    entries = h.entries()
    send = [e for e in entries if e["action"] == "message.send" and e["detail"]["message"] == note]
    deliver = [e for e in entries if e["action"] == "message.deliver" and e["detail"].get("message") == note]
    check(send and send[0]["detail"]["from"]["item"] == sec and send[0]["detail"]["to"]["item"] == qa and send[0]["detail"]["text"] == "say the note came"
          and deliver, "the record has who sent the message, to whom, its words, and when it was given", str(send)[:400] + str(deliver)[:300])

    # A question starts an idle recipient's agent, by Workroom, not by the person.
    turns_before = len(h.task(qa)["events"])
    v = turn(sec, f'wr send_message {{"to": {qa}, "text": "say woken by a question", "needs_reply": true}}')
    check("started on your message" in json.dumps(said_json(v)) or said_json(v).get("state") == "delivered",
          "the sender is told that the idle recipient started on its question", str(said_json(v)))
    v = h.wait(qa, lambda v: idle(v) and "woken by a question" in says(v))
    check("woken by a question" in says(v) and len(v["events"]) > turns_before, "the question started the recipient's agent", str(says(v)[-3:]))

    # A recipient at work is given a message in the turn it is working on, between its steps.
    programs = lambda v: sum(1 for e in v["events"] if e["kind"] == "note" and e["data"].get("text", "").startswith("Agent started"))
    programs_before = programs(h.task(qa))
    h.ok("POST", f"/api/tasks/{qa}/prompt", {"text": "sleep 4"})
    # Its program has started and been given the turn's words: from then on a message goes into the turn.
    h.wait(qa, lambda v: v["task"]["state"] == "working" and programs(v) > programs_before)
    v = turn(sec, f'wr send_message {{"to": {qa}, "text": "while you work"}}')
    check("in the turn it is working on now" in said_json(v).get("said", ""), "the sender is told the working recipient was given it now", str(said_json(v)))
    v = h.wait(qa, lambda v: idle(v) and any("while you work" in x for x in says(v)))
    check(any(x.startswith("heard: [Message") and "while you work" in x for x in says(v)),
          "the working recipient reads the message as another agent's words, before its turn ends", str(says(v)[-2:])[:400])

    # Two agents that answer each other: after four in a row, the next is held for the person.
    turn(sec, f'wr send_message {{"to": {qa}, "text": "bounce", "needs_reply": true}}')
    def held_one():
        for tid in (sec, qa):
            for m in h.ok("GET", f"/api/tasks/{tid}/messages")["messages"]:
                if m["state"] == "held" and m["to_task"] == tid:
                    return m
        return None
    held = until(held_one, "a held message", 60)
    check(held is not None and held["hop"] == 4 and "held" in held["why"] and held["from_task"] == sec and held["to_task"] == qa,
          "a chain of agents starting each other is held at its fifth message", str(held))
    chain = [m for m in h.ok("GET", f"/api/tasks/{qa}/messages")["messages"] if held and m["chain"] == held["chain"]]
    check([m["hop"] for m in chain] == [0, 1, 2, 3, 4] and [m["state"] for m in chain] == ["delivered"] * 4 + ["held"],
          "the chain's earlier messages were given, one hop each", str([(m["id"], m["hop"], m["state"]) for m in chain]))
    h.wait(sec, idle); h.wait(qa, idle)
    box = h.ok("GET", f"/api/tasks/{qa}/messages")
    check(box["held"] == 1 and idle(h.task(qa)), "a held message starts nobody, and the item shows it waits for the person", str(box["held"]))
    state = h.ok("GET", "/api/state")
    on_qa = [t.get("messages_held") for t in state["tasks"] if t["id"] == qa]
    check([m["id"] for m in state.get("held_messages", [])] == [held["id"]] and on_qa == [1]
          and state["held_messages"][0]["to_title"] == "QA pass" and state["held_messages"][0]["why"] == held["why"],
          "the page's state lists the held message, with its item's title and why, and counts it on its item", str(state.get("held_messages"))[:400])

    # The person lets it go: it is given, and the chain counts again from it, so it is held again four later.
    let_go = h.ok("POST", f"/api/messages/{held['id']}/release")
    again = until(lambda: [m for m in [held_one()] if m and m["id"] != held["id"]], "the chain held again", 60)[0]
    check(again is not None and again["id"] != held["id"] and again["hop"] == 4 and again["chain"] == held["id"],
          "a message the person lets go is given, and its chain is held again after four more", str(let_go) + str(again))
    h.wait(sec, idle); h.wait(qa, idle)
    status, dropped = h.call("POST", f"/api/messages/{again['id']}/drop")
    status2, _ = h.call("POST", f"/api/messages/{again['id']}/release")
    time.sleep(1)  # the dropped message must NOT start a turn: give one the time it would take to show
    m = [x for x in h.ok("GET", f"/api/tasks/{again['to_task']}/messages")["messages"] if x["id"] == again["id"]][0]
    check(status == 200 and m["state"] == "dropped" and status2 != 200 and idle(h.task(sec)) and idle(h.task(qa)),
          "a message the person drops is given to nobody, and cannot be let go afterwards", f"{status} {dropped} {status2} {m['state']}")
    entries = h.entries()
    by_person = [(e["action"], e["detail"].get("message")) for e in entries if e["action"] in ("message.release", "message.drop")]
    check(by_person == [("message.release", held["id"]), ("message.drop", again["id"])]
          and all(e["actor"] == "person" for e in entries if e["action"] in ("message.release", "message.drop")),
          "the person's release and drop are in the record, as the person's", str(by_person))
    woke = [e for e in entries if e["action"] == "prompt.send" and str(e["detail"].get("principal", "")).startswith("message:")]
    check(len(woke) >= 8 and all(e["actor"] == "workroom" for e in woke),
          "each turn a message started is in the record as Workroom's, set off by that message", str(woke[:2])[:400])
    check(not record_of(h, qa, "permission.ask") and not record_of(h, sec, "permission.ask"),
          "no message was asked about as a permission, in all the chain", "")

    # Waiting for an answer inside the call: the answer comes back as the call's result, not as a turn. Two new
    # items, so the limits the chain above reached do not hold these messages.
    asker, answerer = started(project, "Asker"), started(project, "Answerer")
    before = len(h.task(asker)["turns"])
    v = turn(asker, f'wr send_message {{"to": {answerer}, "text": "answer here is the answer", "needs_reply": true, "wait_seconds": 60}}')
    got = said_json(v)
    check(got.get("reply") and "here is the answer" in got["reply"] and got["reply"].startswith("[Message ") and got["waited"].startswith("answered after"),
          "with wait_seconds, the answer comes back as the call's result, marked as another agent's words", str(got)[:500])
    told_answerer = said_json(h.wait(answerer, idle)).get("said", "")
    check("the call takes it" in told_answerer and "given it now" not in told_answerer,
          "the answering agent is told its answer goes to the waiting call, not that it was given already", told_answerer)
    time.sleep(1)  # the answer must NOT start a turn of the asker's: give one the time it would take to show
    v = h.wait(asker, idle)
    entries = h.entries()
    check(len(v["turns"]) == before + 1 and any(e["action"] == "message.deliver" and e["detail"].get("how") == "reply_wait" for e in entries),
          "the answer started no turn of its own, and the record says it was given to the waiting call", str(len(v["turns"]) - before))
    v = turn(asker, f'wr send_message {{"to": {answerer}, "text": "say not answering", "needs_reply": true, "wait_seconds": 60}}')
    got = said_json(v)
    check(got.get("reply") is None and "ended its turn without answering" in got.get("waited", ""),
          "a wait ends when the other agent ends its turn without answering", str(got)[:400])
    v = turn(asker, f'wr send_message {{"to": {answerer}, "text": "say a note", "wait_seconds": 5}}')
    check(any("wait_seconds goes with needs_reply" in x for x in says(v)), "a note has nothing to wait for", str(says(v)[-1:]))
    v = turn(asker, f'wr send_message {{"to": {answerer}, "text": "say long", "needs_reply": true, "wait_seconds": 301}}')
    check(any("wait_seconds is a whole number from 0 to 300" in x for x in says(v)), "a wait is at most five minutes", str(says(v)[-1:]))
    h.wait(answerer, idle)

    # A recipient that waits for the person: list_peers says so, and a wait comes back at once.
    h.ok("POST", f"/api/tasks/{answerer}/prompt", {"text": "bash echo needs a yes"})
    h.wait(answerer, lambda v: v["permissions"])
    v = turn(asker, "wr list_peers {}")
    peer = [p for p in said_json(v).get("peers", []) if p["item"] == answerer]
    check(peer and "permission request" in (peer[0]["waits_for_person"] or ""), "list_peers says the other agent waits for the person", str(peer))
    t0 = time.time()
    v = turn(asker, f'wr send_message {{"to": {answerer}, "text": "say later", "needs_reply": true, "wait_seconds": 60}}')
    got = said_json(v)
    check("permission request" in got.get("waited", "") and time.time() - t0 < 30,
          "a wait comes back at once when the other agent waits for the person", str(got)[:400])
    answer_all(h, answerer)
    h.wait(answerer, idle)

    # A call its program gives up on (the stand-in's own limit is 20 seconds, as Claude Code's is 60 when it is not
    # told more), while its turn goes on, is not given the answer that comes after: that answer would go into a call
    # nobody reads. It goes into the turn, as any message does.
    v = turn(asker, f'wr send_message {{"to": {answerer}, "text": "sleep 24\\nanswer the late answer came", "needs_reply": true, "wait_seconds": 60}}\nsleep 12')
    check(any("not reached" in x for x in says(v)), "the stand-in gives up on its waiting call at its own limit", str(says(v)[-3:]))
    v = h.wait(asker, lambda v: idle(v) and any("the late answer came" in x for x in says(v)), secs=90)
    late = [m for m in h.ok("GET", f"/api/tasks/{asker}/messages")["messages"] if m["dir"] == "in" and "the late answer came" in m["text"]]
    hows = [e["detail"].get("how") for e in h.entries()
            if late and e["action"] == "message.deliver" and e["detail"].get("message") == late[0]["id"]]
    check(any("the late answer came" in x for x in says(v)) and late and late[0]["state"] == "delivered" and hows and "reply_wait" not in hows,
          "an answer that comes after the program gave up on its call is not taken by that call: the asking agent reads it",
          str(hows) + str(late)[:300])
    h.wait(answerer, idle)

    # The agent file says what each agent may do: send, be messaged, both (the default) or neither.
    for name, word in (("Teller", "send"), ("Listener", "receive"), ("Quiet", "off")):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude", "messages": word})
    agents_files = {a["id"]: a for a in h.ok("GET", "/api/orgs/default/agents")["agents"]}
    check(agents_files["teller"]["messages"] == "send", "an agent file keeps what its agent may do with messages", str(agents_files.get("teller"))[:300])
    h.ok("POST", "/api/orgs/default/agents/quiet", {"name": "Quiet", "kind": "claude", "about": "changed by a page that does not know the key"})
    check({a["id"]: a for a in h.ok("GET", "/api/orgs/default/agents")["agents"]}["quiet"]["messages"] == "off",
          "a change that does not send the key keeps the agent's word: nothing is widened by leaving it out", "")
    h.ok("POST", "/api/orgs/default/agents/quiet", {"name": "Quiet", "kind": "claude", "about": "sent as null", "messages": None})
    status, said = h.call("POST", "/api/orgs/default/agents/quiet", {"name": "Quiet", "kind": "claude", "messages": 3})
    check({a["id"]: a for a in h.ok("GET", "/api/orgs/default/agents")["agents"]}["quiet"]["messages"] == "off" and status == 400,
          "a change that sends the key as null keeps the agent's word, and one that sends no word is refused: neither widens it", str(said))
    status, said = h.call("POST", "/api/orgs/default/agents", {"name": "Odd", "kind": "claude", "messages": "sometimes"})
    check(status == 400 and "messages is one of" in said.get("error", ""), "a word that is not one of the four is refused", str(said))
    made = {}
    for name, agent_id in (("Teller", "teller"), ("Listener", "listener"), ("Quiet", "quiet")):
        tid = h.new_task(project, "mcp", title=f"{name} item", agent=agent_id, start=True)
        made[name] = h.wait(tid, idle)
    check(f"mcp servers: none" in says(made["Quiet"]) and f"mcp servers: {OWN_SERVER}" in says(made["Teller"]),
          "an agent that neither sends nor is messaged is given no message tools", str(says(made["Quiet"])[-1:]))
    teller, listener, quiet = (made[n]["task"]["id"] for n in ("Teller", "Listener", "Quiet"))
    v = turn(sec, "wr list_peers {}")
    items = [p["item"] for p in said_json(v).get("peers", [])]
    check(listener in items and teller not in items and quiet not in items and qa in items,
          "an agent that is not messaged is in no one's list of peers", str(items))
    listed = {p["item"]: p for p in said_json(v).get("peers", [])}
    check(listed.get(listener, {}).get("answers") is False and listed.get(qa, {}).get("answers") is True,
          "list_peers says which agents can answer", str(listed.get(listener)))
    v = turn(sec, f'wr send_message {{"to": {teller}, "text": "say hi"}}')
    check(any("not one you can message" in x for x in says(v)), "a message to an agent that is not messaged is refused", str(says(v)[-1:]))
    v = turn(sec, f'wr send_message {{"to": {listener}, "text": "say can you answer", "needs_reply": true}}')
    kept = [m for m in h.ok("GET", f"/api/tasks/{listener}/messages")["messages"] if m["text"] == "say can you answer"]
    check(any(x.startswith("workroom refused: ") and "cannot answer" in x for x in says(v)) and not kept,
          "a question to an agent that sends nothing is refused, and nothing is kept: it could not answer", str(says(v)[-1:]))
    v = turn(teller, f'wr send_message {{"to": {qa}, "text": "say from the teller"}}\nwr send_message {{"to": {qa}, "text": "say asks", "needs_reply": true}}')
    check(said_json(v).get("missing") is None and any(x.startswith("workroom said: ") for x in says(v))
          and any("cannot ask for an answer" in x for x in says(v)),
          "an agent that sends but is not messaged sends notes, and cannot ask for an answer", str(says(v)[-2:]))
    v = turn(listener, f'wr send_message {{"to": {qa}, "text": "say from the listener"}}')
    check(any("does not send messages" in x for x in says(v)), "an agent that is messaged but does not send is refused, though it calls the tool", str(says(v)[-1:]))

    # An item whose agent becomes one that is not messaged, as a workflow's step can put one there: what waits for it
    # is kept, not given to that agent, and is given once an agent that is messaged is on the item again.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("hands", "talk",
        step_yaml("talk", "Talking", "active", on={"enter": ["start_agent"]}),
        step_yaml("hush", "Hushed", "active", agent="teller", on={"enter": ["start_agent"]}),
        step_yaml("done", "Done", "done"))})
    hand = h.new_task(project, "say ready", title="Changes hands", workflow="hands")
    h.wait(hand, lambda v: idle(v) and len(v["turns"]) == 1)
    v = turn(sec, f'wr send_message {{"to": {hand}, "text": "say kept for the next agent"}}')
    check(said_json(v).get("state") == "waiting", "a note waits for the item", str(said_json(v)))
    h.ok("POST", f"/api/tasks/{hand}/move", {"step": "hush"})
    v = h.wait(hand, lambda v: idle(v) and len(v["turns"]) == 2)
    kept = [m for m in h.ok("GET", f"/api/tasks/{hand}/messages")["messages"] if m["text"] == "say kept for the next agent"]
    check(h.task(hand)["task"]["step"] == "hush" and kept and kept[0]["state"] == "waiting"
          and not any("kept for the next agent" in x for x in says(v)),
          "a message that waits for an item whose agent is not messaged is kept, not given to that agent", str(kept)[:300] + str(says(v)[-2:]))
    v = turn(sec, f'wr send_message {{"to": {hand}, "text": "say hi"}}')
    check(any("not one you can message" in x for x in says(v)), "and that item is no one's peer meanwhile", str(says(v)[-1:]))
    h.ok("POST", f"/api/tasks/{hand}/move", {"step": "talk"})
    v = h.wait(hand, lambda v: idle(v) and len(v["turns"]) == 3)
    kept = [m for m in h.ok("GET", f"/api/tasks/{hand}/messages")["messages"] if m["text"] == "say kept for the next agent"]
    check(kept and kept[0]["state"] == "delivered" and "kept for the next agent" in says(v),
          "it is given once an agent that is messaged is on the item again", str(kept)[:300] + str(says(v)[-2:]))

    # An item that ends with a message still waiting for it: the message is closed, and the sender's item hears why.
    ends = started(project, "Ends unread")
    v = turn(sec, f'wr send_message {{"to": {ends}, "text": "say never read"}}')
    unread = said_json(v).get("id")
    h.ok("POST", f"/api/tasks/{ends}/discard")
    m = [x for x in h.ok("GET", f"/api/tasks/{sec}/messages")["messages"] if x["id"] == unread]
    closed = [e for e in h.entries("message.drop") if e["detail"].get("message") == unread]
    check(m and m[0]["state"] == "dropped" and "ended before" in m[0]["why"] and h.ok("GET", f"/api/tasks/{ends}/messages")["waiting"] == 0
          and closed and closed[0]["actor"] == "workroom",
          "a message that waits for an item that is discarded is closed as dropped, with why, in the record as Workroom's", str(m)[:300] + str(closed)[:300])

    # Family: the item that made the caller's, the ones it made and the ones made beside it; at any depth, and no
    # grandparent, aunt, niece or cousin. Made by: root -> b -> c -> x1 -> x2 -> x3 -> x4, and root -> d -> e.
    fam = {n: h.new_task(project, "say ready", title=f"Family {n}")
           for n in ("root", "b", "c", "x1", "x2", "x3", "x4", "d", "e")}
    con = sqlite3.connect(home / "workroom.db")
    for child, parent in (("b", "root"), ("c", "b"), ("x1", "c"), ("x2", "x1"), ("x3", "x2"), ("x4", "x3"), ("d", "root"), ("e", "d")):
        con.execute("UPDATE tasks SET parent_id = ? WHERE id = ?", (fam[parent], fam[child]))
    con.commit(); con.close()
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "family"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    for n in ("c", "x4"):
        h.ok("POST", f"/api/tasks/{fam[n]}/start"); h.wait(fam[n], idle)
    v = turn(fam["c"], "wr list_peers {}")
    seen = sorted((p["item"], p["relation"]) for p in said_json(v).get("peers", []))
    check(seen == sorted([(fam["b"], "made your item"), (fam["x1"], "made by your item")]),
          "with messages.reach family an agent reaches the item that made its own and the ones its own made, not a grandparent, aunt, cousin or grandchild",
          f"{seen} {fam}")
    v = turn(fam["x4"], "wr list_peers {}")
    seen = [p["item"] for p in said_json(v).get("peers", [])]
    check(seen == [fam["x3"]], "deep down, an item's agent still reaches the item that made its own", f"{seen} {fam}")
    v = turn(fam["c"], f'wr send_message {{"to": {fam["root"]}, "text": "say hi grandparent"}}')
    check(any("not one you can message" in x for x in says(v)), "a message to an item outside the family is refused", str(says(v)[-1:]))
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "project"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

    # A word that is not one of its own is refused, from the page and from `workroom config set`, as the other
    # settings with words to choose are: nothing is written, and agents reach as before.
    # A token in a message goes no further: not to the database, the record or the agent it is for.
    fake = "sk-ant-api03-" + "Ab1_Cd2-Ef" * 4
    turn(sec, f'wr send_message {{"to": {qa}, "text": "the key is {fake}"}}')
    kept = json.dumps(h.ok("GET", f"/api/tasks/{qa}/messages")) + json.dumps(h.entries())
    check(fake not in kept and "the key is [a sign-in token was here and was removed]" in kept,
          "a token in an agent's message is taken out before it is kept, recorded or given", kept[-300:])

    status, said = h.call("POST", "/api/settings", {"key": "messages.reach", "value": "everyone"})
    cli = subprocess.run([WORKROOM, "config", "set", "messages.reach", "everyone"], env=h.env, capture_output=True, text=True, timeout=30)
    rows = {r["key"]: r for r in h.ok("GET", "/api/settings")["settings"]}
    check(status == 400 and "messages.reach is project, goal, family or off" in said.get("error", "")
          and cli.returncode != 0 and "messages.reach is project, goal, family or off" in cli.stderr
          and rows["messages.reach"]["value"] == "project",
          "a messages.reach that is not project, goal, family or off is refused, from the page and from the terminal",
          f"{status} {said} {cli.stderr[-200:]} {rows['messages.reach'].get('value')}")

    # Off: no server, no tools.
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "off"})
    v = turn(sec, "mcp\nwr list_peers {}\nnet example.com 443")
    check("mcp servers: none" in says(v) and "no workroom server is loaded" in says(v),
          "with messages.reach off, the agent is given no message tools", str(says(v)[-3:]))
    check(any(x.startswith("no way out") for x in says(v)), "and with no place listed either, the sandbox has no network at all", str(says(v)[-2:]))
