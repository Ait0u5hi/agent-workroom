# Requests between goals

A request asks another goal for work. It is a task made in the goal asked, in one of the organization's projects,
that runs through that project's own workflow like any other task; when it ends, what it did comes back to the task
that asked, as the answer. It is how work in one goal ([goals.md](goals.md)) gets something from another without you
carrying words between them.

## Making one

On a task's page, Details has **Requests** and **Ask a goal**: pick an active goal of the task's organization, the
project its task goes in, a title and what you ask, and whether this task **waits for the answer** (the default) or
**goes on meanwhile**. **Ask it** makes the task in that goal and starts it.

An agent never asks a goal by itself. `propose_task` takes a `goal` (and `wait`, true by default)
([messages.md](messages.md#a-follow-up-task-propose_task)): the proposal says on its card which goal it asks, and your
**Start it** makes the request, by you. The goal is found by its id or its name; one that is not an active goal of the
organization is refused then.

Refused: a quick chat (make it a task first), a task that has ended, no goal, a goal that is not there or not active,
and what a new task refuses (no title, no prompt, a project of another organization).

## What a request does

- The task that asks is linked to the request's task ([links.md](links.md)): as **blocked by** it when it waits, so
  the Overview lists it under what waits and its workflow can go on with `unblocked`; as **uses** when it does not.
- Its conversation says the request was made, and, when it ends, that it was answered or declined.
- When the request's task ends (merged, or in a final step of its workflow), its summary is the answer: the agent's
  last reply and the files it changed, as `@` hands a task on, at most 12 KB. It is kept with the request and given to
  the asking task's agent as a message from Workroom. One that waited starts the agent's next turn when it is idle;
  one that did not waits for its next turn.
- A request whose task is discarded is declined: the asking task is told, and its agent is given that.

A request's state comes from its task: `open` (not started), `working`, `needs_input` (it waits on you), `done`, or
`declined`. The Overview lists **Requests between goals**: open ones and those answered in the last day.

## The API

| Call | What it does |
|---|---|
| `POST /api/tasks/N/requests` | Ask from task N: `{"goal": ID, "project_id": M, "title": "...", "prompt": "...", "wait": true, "start": true}`; answers the request's `id`, its `task`, `started` (true, or why not) and `linked` (null, or why the link was not made) |
| `GET /api/tasks/N/requests` | The requests task N made or was made for, each with `status` and, once answered, `outcome` and `answer` |
| `GET /api/requests` | Open requests and those answered in the last day, with both tasks' titles and goal names, without the answers |

`GET /api/state` has `requests`, as `GET /api/requests` gives them.

## The record

`request.make` by whoever asked (you; an agent's proposal is made a request by your Start), with both tasks, both
goals, the project and whether it waits. `request.answer` by Workroom, with the outcome (`done` or `declined`) and the
answer's SHA-256; the answer itself is kept with the request and given as a message, in the record as messages are.
