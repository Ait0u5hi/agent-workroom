# Goals

A goal is what your work is for when it spans projects: a product, a push to tidy things up, a design system that
every page should use. A project is a folder where tasks run; a goal groups tasks across the projects of one
organization, tells their agents what the work is for, and lets the Overview show how each goal stands.

Workroom decides nothing about how a goal's work is done. A goal has no steps, no lead and no review of its own: those
are the [workflows](workflows.md) and [named agents](agents.md#named-agents) you write.

## The file

A goal is a plain file in its organization's `goals/` folder, beside its `agents/` and `workflows/` (the built-in
organization's are in `goals/` beside the settings file, `workroom config path`):

```
---
schema_version: 1
name: Front-end design
about: One design system for every page
status: active
---
Use the shared design tokens. Never write a colour by hand.
```

| Key | What it is |
|---|---|
| `schema_version` | `1`. Another number is a file this Workroom does not read |
| `name` | What the goal is called, one line |
| `about` | One line on what it is for (optional) |
| `status` | `active` (the default), `paused` or `done`. Only an active goal takes new tasks; a paused or done one keeps the tasks it has |

The rest of the file is the goal's notes. The file is named after the goal (`front-end-design.md`); its name without
`.md` is its id. A file with any other key, or a value that is not one line of plain text, is shown with what is
wrong and takes no task. A goal holds nothing of the machine: no key names an account, a folder, a rule or a place
on the network.

## On the page

The Goals page (Organization, in the side column) shows the open organization's goals, each with what waits on you,
what runs, what is open and what is finished, in how many projects, and its open tasks. New goal, Edit and Remove
write the files above; New task in it opens New task with the goal chosen. New task has a Goal menu whenever the
project's organization has an active goal, and the Overview lists every active goal of every organization the same
way, each row opening its organization's Goals page.

## A task's goal

A task is in at most one goal, of its own organization:

- **Made in it.** `"goal": "ID"` in `POST /api/tasks`. The goal must be active.
- **Moved in or out.** `POST /api/tasks/N/goal` with `{"goal": "ID"}`, or `{"goal": ""}` to take it out.
- **Made by an item that is in one.** An item a workflow's `create_items` made is in its maker's goal, with the
  notes its maker was given.

A quick chat is in no goal. The task keeps the goal's id, name and notes as they were when it was put in it, as it
keeps its organization's: a later change of the file does not change what its agent is told. Its agent is told that
the task is part of the goal, which other tasks in this project and others work toward too, and the goal's notes,
after the organization's notes and before its named agent's own. (An agent spoken to over ACP is told at the start of
a conversation.)

A goal that is removed leaves its tasks as they are: each keeps the goal's name.

## Agents of one goal

With `messages.reach` set to `goal` ([messages.md](messages.md#who-can-be-reached)), an agent at work may message the
agents of its own project's items, as with `project`, and those of its goal's items in the organization's other
projects. No other project's item is reached. "Before you start" names the setting, so turning it on asks again.

## Asking another goal

A task asks another goal for work with a request ([requests.md](requests.md)): a task made in that goal, whose
answer comes back to the task that asked. You make one from a task's Details (Ask a goal); an agent proposes one and
your Start makes it.

## The API

| Call | What it does |
|---|---|
| `GET /api/goals` | Every goal of every organization that can be used, with its organization (`org`, `org_name`), whether its file can be used (`ok`, else `problem`), and how many of its tasks are open and finished (`open`, `finished`) |
| `GET /api/orgs/ORG/goals` | One organization's goals, the same way, with the folder they are in and the words `status` may be |
| `POST /api/orgs/ORG/goals` | Make one: `{"name": "...", "about": "...", "status": "...", "notes": "..."}`. Its id is made from its name; a taken one gets `-2`, `-3` |
| `POST /api/orgs/ORG/goals/ID` | Write it again with what is sent |
| `POST /api/orgs/ORG/goals/ID/remove` | Remove its file |
| `POST /api/tasks/N/goal` | Put a task in a goal, or take it out (above) |

## The record

`goal.add`, `goal.change` and `goal.remove` by the person, with what the file says and where it is; `task.create`
holds a task's goal and the notes its agent is given; `task.goal` is a task moved into a goal or out of it, with the
goal it was in before.
