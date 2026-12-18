# Team chats

A team chat is one conversation between you and two to six named agents of one organization. You write to all of
them, or @mention the ones you want; they answer one at a time, and each can ask a teammate by @mentioning it.
Workroom decides nothing else for you: a team chat has no roles, no order of work, and no review. What the agents
do with each other's words is up to them and to you.

## How a round goes

1. You write a message. It goes to the agents it @mentions by their handle (`@writer`, the id of the agent's file),
   in the order it names them. A message that names nobody goes to every agent, in the order you picked them when
   you made the team chat. A message with an @handle that nobody in the team chat has is refused, and nothing is
   said; the refusal names every such handle. An @word reads as a handle when an agent's id could be it (lowercase
   letters, digits and `-`); one that goes on as a path or a dotted name (`@types/node`, `@example.org`), and
   anything in `code` between backticks, is no handle and is sent as it is. `@writer-` names the agent `writer-`
   when there is one, else `writer`.
2. The first agent in line answers. It is told who is in the team chat, everything said since it last spoke (by you
   and by its teammates; the newest 24,000 characters when that is more), and that it can ask a teammate by
   @mentioning it. Its answer goes into the team chat. Each line it is told is between marker lines with a word drawn
   for that telling, and it is told that only a line marked as yours is yours: a teammate that writes a line as
   yours, or as another teammate's, never saw the word, so its words stay inside its own markers. That is a label,
   not a wall: an agent that reads another agent's words can still be led by them.
3. Each teammate its answer @mentions joins the end of the line, once. The next in line answers, and so on. Only
   an answer that finished counts: a turn that failed, or that was stopped in the agent's own chat, is said in the
   team chat to have ended without an answer, and asks nobody. An agent whose own chat was discarded leaves the line,
   and the team chat says so.
4. The round ends when nobody else was asked ("Settled"), when you press **Stop** (the answer being written is
   stopped, and nobody else is asked), or after 12 answers to one message of yours. Write again to go on.

Only one agent of a team chat answers at a time, so each one reads what the one before it said.

## Where the agents run

Each agent of a team chat speaks in a quick chat of its own, which belongs to the team chat and is not listed with
the quick chats. So it runs as every quick chat does: in the same sandbox, behind the same proxy, under the same
rules, and its asks for permission come to Needs you. They show in the team chat too, with the same answers as in
the agent's own chat: while one waits, the team chat says that agent waits for you, not that it is answering. The
team chat's page links to each agent's own chat. You can
write to that chat directly; that is a conversation with that agent alone and adds nothing to the team chat. While
the agent is busy there, the team chat waits for it.

A team chat is made with agents that can be used now: one whose file has a problem, or whose account this machine
does not have, is refused, and nothing is made.

If Workroom stops while an agent answers, the team chat says that answer was lost when Workroom starts again, and
goes on with the next in line. A team chat that was waiting for an agent busy in its own chat goes on too.

## The record

Making a team chat (`room.make`: its name, organization, agents and their chats), each message of yours
(`room.say`), each answer (`room.turn`: which agent, which turn, how it ended, how long the answer was), and a stop
(`room.stop`) are entries of the record. The turns themselves are recorded as every turn is, in each agent's chat.

## The API

| Call | What it does |
|---|---|
| `GET /api/rooms` | The team chats, newest first: name, organization, agents, whether an agent answers now |
| `POST /api/rooms` | Make one: `{"agents": ["ID", ...], "org": "ORG", "name": "..."}` (name and organization optional) |
| `GET /api/rooms/ID` | One team chat: its agents (each with its chat, where it stands, whether it waits for you), what was said, who answers now and who is next |
| `POST /api/rooms/ID/say` | Write to it: `{"text": "..."}`, at most 16,000 characters |
| `POST /api/rooms/ID/stop` | Stop the round |

## How it compares

Group chats with several agents are common now. Most products give the conversation to a manager agent that picks
who speaks next (a "group chat manager" or a "supervisor"). Workroom keeps that choice with you and with the
agents' own @mentions, in the order they were made, so nothing about who speaks is decided by a model you did not
pick. A workflow you write is still the way to give work a fixed order ([workflows.md](workflows.md)).
