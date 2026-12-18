# Links between tasks

A link says how two tasks go together, in one project or two: one **blocks** another (that one cannot go on until
this one has ended), one **uses** what another makes, or the two are only **related**. Links are records Workroom
keeps, not an agent's words: any task's links can be read and changed by you, and none needs an agent to work.

## What a link does

Only `blocks` changes anything. A task that others block:

- is told in its conversation as each of them ends, and how many still block it;
- shows on the Overview under **Waiting on other tasks**, with what it waits on, and its board card says "waits on a
  task";
- on a workflow of your own, runs its step's `unblocked` list once every task that blocks it has ended
  ([workflows.md](workflows.md)). A task has ended when it is in a final step of its own
  workflow, or was merged or discarded.

Nothing is held back by a link on its own: a blocked task can still be started, moved and finished by you. A workflow
says what waiting means for its items, for example a step with `unblocked: [move_to: build]`.

## Making and removing links

On a task's page, Details has **Links**: each link from that task's side (Waits on, Blocks, Related to, Uses, Used
by), the other task opening from its title, and × to take a link away. Two menus and **Link** make a new one, to any
task in any project.

Refused: a task linked to itself, the same link twice (`relates` is one link whichever side makes it), a quick chat,
a discarded task, more than 50 links on one task, and a `blocks` that would close a loop, so that a task would wait
on itself through others.

## The API

| Call | What it does |
|---|---|
| `GET /api/tasks/N/links` | The task's links, each from its side (`as`: `blocks`, `blocked_by`, `relates`, `uses`, `used_by`) with the other task (`task`: `id`, `title`, `state`, `step`, `project_id`, `project`, `ended`); `blocked` is whether a task that blocks it has not ended |
| `POST /api/tasks/N/links` | Make one: `{"task": M, "as": "blocked_by"}`, from task N's side |
| `POST /api/links/ID/remove` | Take one away |

`GET /api/state` has `links`: every link between tasks that are not discarded (`id`, `from`, `to`, `kind`), each
`blocks` link with whether its blocker has ended (`ended`). A link is stored as `from` blocks, relates to, or uses
`to`.

## The record

`link.add` and `link.remove`, with the link's tasks and kind. A workflow's `unblocked` list is recorded as every
workflow action is, with `principal` `links`.
