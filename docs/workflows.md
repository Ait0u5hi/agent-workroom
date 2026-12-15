# Workflows

A workflow is the steps a work item goes through: a small status machine that you write. Each step is a column on a
board and a box in a graph. Workroom adds no step of its own: there is no review, no check and no approval in a
workflow unless its file says so.

A workflow is one YAML file in the `workflows/` folder of an [organization](agents.md#organizations). The board, the
graph and the text are three views of that one file; none keeps a copy of its own.

```text
config.toml
workflows/                    the built-in organization's
  default.yaml
orgs/
  newsroom/
    org.md
    agents/
    prompts/
      draft.md
    workflows/
      default.yaml            what a new task of this organization gets
      draft-and-check.yaml
      .layout/
        draft-and-check.json  where you put each box; safe to delete
```

**What is built so far.** The files, their checking, the API, the layout side file, a task that knows its workflow
and its step, moving a task by hand, and the board. **What is not built yet:** nothing in a workflow runs. The
triggers and actions below are read and checked, and carried out by the next piece of work; until then a step's
`agent`, `prompt`, `on`, `outcomes`, `max_visits` and `on_cap` change nothing a task does.

## The smallest one

```yaml
schema: 1
id: default
name: Plain board
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: doing
    name: Doing
    category: active

  - id: done
    name: Done
    category: done

  - id: dropped
    name: Dropped
    category: stopped
```

Saved as `workflows/default.yaml`, this is what every new task of the organization gets: four columns that you move
items between by hand.

## One of your own, with a build and a check

Nothing here is built in. `check` and `approve` are this person's steps, with this person's names; another
organization's workflow has none of them, or others.

```yaml
schema: 1
id: build-and-check
name: Build and check
about: An agent builds, the tests run, then I decide
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: build
    name: Building
    category: active
    agent: builder                 # a named agent of this organization, never a login or a model
    prompt: prompts/build.md       # a file in the organization's folder
    max_visits: 3                  # how often one item may come back here
    on_cap: needs-me               # where it goes then
    on:
      enter:    [start_agent]
      turn_end: [use_outcome]
      comment:  [start_agent]
    outcomes:
      done:    check
      blocked: needs-me

  - id: check
    name: Checking
    category: active
    manual: false                  # nobody drags an item in here
    on:
      enter:
        - run_command: { run: ["make", "test"], timeout: 600 }
        - use_outcome
    outcomes:
      ok:     approve
      failed: build                # a loop; build's max_visits bounds it

  - id: approve
    name: Waiting for me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      approve: finished
      reject:  build

  - id: needs-me
    name: Needs me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      retry: build
      stop:  dropped

  - id: finished
    name: Done
    category: done

  - id: dropped
    name: Stopped
    category: stopped
```

## The format

The file's keys, all of them. A key that is not here refuses the file.

| Key | | |
|---|---|---|
| `schema` | needed | `1` |
| `id` | needed | the file's name without `.yaml`; a lower-case letter, then lower-case letters, digits and dashes. Not `simple` |
| `name` | needed | free text, one line |
| `about` | | one line about it |
| `start` | needed | the id of the step a new item is in |
| `steps` | needed | a list of steps, at most 50 |

A step's keys:

| Key | | |
|---|---|---|
| `id` | needed | fixed: tasks, the record and the arrows name a step by it, so a step can be renamed freely |
| `name` | needed | free text, one line: the column's title |
| `category` | needed | one of `backlog`, `active`, `waiting`, `done`, `stopped`. It decides where the column stands on the board and what the step means: `done` and `stopped` are final |
| `agent` | | a named agent of the same organization, by its file's name. It must be there |
| `prompt` | | a `.md` or `.txt` file inside the organization's folder, written from that folder (`prompts/build.md`). No absolute path, no `..`, no hidden file, and no link that leads out of the folder |
| `max_visits` | | how often one item may come into this step: 1 to 50, 3 when not said |
| `on_cap` | | the step an item goes to when it has been here that often |
| `manual` | | `false`: a person may not move an item into this step by hand. `true` when not said |
| `on` | | actions, by what sets them off |
| `outcomes` | | words, each with the step it leads to |

What sets actions off (`on`): `enter` (an item comes into the step), `turn_end` (its agent's turn ended), `comment`
(a person wrote to it) and `children_done` (the items it made are all finished).

The actions, each list carried out in the order written:

| Action | |
|---|---|
| `start_agent` | start the step's agent on the item |
| `use_outcome` | take the outcome word that was reported and follow it |
| `wait_for_person` | stop and wait for you; the step's outcome words are your choices |
| `move_to: STEP` | go on to a step |
| `run_command: {run: [...], timeout: N}` | run a program. `run` is a list of words, the program first; never one line for a shell. `timeout` is in seconds, at most 3600, 600 when not said |
| `create_items: [{title, prompt, workflow}]` | make new items under this one, each on a workflow of the same organization |

Rules of the format:

- **The arrows are written once**, on the step they start from: its `outcomes`, its `move_to` actions and its
  `on_cap`. The graph's arrows are worked out from these; there is no second list to keep in step.
- **Nothing is filled in.** There are no `{{...}}` and no expressions. A command's words are passed as they are
  written.
- **Nothing of the machine.** There is no key for a sign-in, a key, a rule, the network or a folder. A step names an
  agent by the id of a named agent, which itself only chooses among what your settings allow.
- **A strict part of YAML.** One document; no anchors (`&name`), aliases (`*name`) or tags (`!name`); no key twice.
  Plain values are read as YAML 1.2 reads them, so `on`, `yes` and `no` are text. A value that must be text and
  looks like a number goes in quotes.
- **No positions in this file.** Where a box is drawn is in the layout side file.

[workflow.schema.json](workflow.schema.json) is the same format as a JSON Schema, so an editor can complete keys and
mark mistakes as you type. With the YAML language server, the first line of a workflow file can name it:

```yaml
# yaml-language-server: $schema=https://raw.githubusercontent.com/Ait0u5hi/agent-workroom/main/docs/workflow.schema.json
```

## A file that is wrong

A workflow is used whole or not at all. A file that cannot be used is listed with everything that is wrong with it,
each with its line and its step, and no task is made on it; the organization's other workflows still load. The same
goes for a workflow whose agent's file was removed, or whose prompt is gone.

Two things are said and do not refuse the file: a workflow in which no `done` or `stopped` step can be reached, and a
step that nothing leads to and nobody may move an item into.

`workroom config workflows` lists every workflow of every organization as the files are now, and ends with 1 when one
cannot be used.

## With no file: `simple`

An organization with no workflow file has the built-in workflow `simple`, and a setup from before workflows works as
it did, with nothing to write. It is read from this text, as a file would be:

```yaml
schema: 1
id: simple
name: Simple
about: To do, doing, done. Its steps follow what you do with the task.
start: todo

steps:
  - id: todo
    name: To do
    category: backlog
    manual: false
    outcomes:
      start: doing
      discard: stopped

  - id: doing
    name: Doing
    category: active
    manual: false
    outcomes:
      merge: done
      discard: stopped

  - id: done
    name: Done
    category: done
    manual: false
    outcomes:
      reopen: doing

  - id: stopped
    name: Stopped
    category: stopped
    manual: false
    outcomes:
      reopen: doing
```

Its steps follow the task; a person does not drag an item between them (`manual: false`), because each of its moves
is something you do with the task, which has rules of its own:

| The task is | Its step |
|---|---|
| new, not started | `todo` |
| an agent is working; a review is running; work waits for you; reviewed | `doing` |
| merged | `done` |
| discarded | `stopped` |

So starting a task moves it to `doing`, merging it to `done`, discarding it to `stopped`, and a follow-up that reopens
a merged or discarded task moves it back to `doing`. These moves are in the record as they always were
(`task.start`, `task.merge`, `task.discard`, `task.reopen`); they write no `task.move`.

No file may be named `simple.yaml`. To start from it, copy the text above into a file with another `id`.

## Which workflow a task gets

1. The one named when the task is made (`"workflow": "ID"` in `POST /api/tasks`).
2. Else the project's own: `workflow = "ID"` in the project's table of the settings file, beside `org`
   (`workroom config project DIR set workflow ID`, or `POST /api/projects/N/workflow`).
3. Else the organization's `default.yaml`, when it is there.
4. Else `simple`.

A workflow is always one of the task's organization. One that is not there, or cannot be used, refuses the task with
the reason: a task is never quietly made on another workflow than the one that was meant. Quick chats are always on
`simple`.

## A task keeps the version it was made with

A task's row holds its workflow's id, the SHA-256 of the file as it was when the task was made, the step it is in,
and how often it has been in each step. The file's text and its parsed form are kept in the database under that hash.
So a file that is changed applies to tasks made from then on; a task that is under way keeps following the version it
started with, and a file that is edited into something wrong, or deleted, does not break it.

Tasks from before workflows are on `simple`, in the step their state gives them.

## Moving a task by hand

`POST /api/tasks/N/move {"step": "ID"}` moves a task to a step of its own workflow, as dragging its card on a board
will. It is the person's move: the record gets `task.move` with the step it left, the step it came to, the workflow
and its hash, and the organization. The task's count of visits to the new step goes up by one.

Refused:

- a step the task's workflow (in the task's version) does not have;
- a step with `manual: false`, which is every step of `simple`;
- while an agent's turn is running in the task: stop it first;
- out of a final step when the task itself is merged or discarded. Such a task is reopened as before, by a
  follow-up, which brings its worktree back. A task that only stands in a `done` or `stopped` column, and was
  neither merged nor discarded, can be moved back out;
- a quick chat.

A person's move is not held back by `max_visits`: the cap is for loops that run by themselves.

**No action runs yet.** A move changes the step and nothing else: no agent starts, no command runs, and merging and
discarding stay the buttons they are. Running `on` and `outcomes` is the next piece of work.

## The board

`GET /api/board?project=N` gives the project's board: the steps of its workflow in the board's order (by category:
backlog, active, waiting, done, stopped; inside one category as the file has them), each with its tasks. It shows the
workflow new tasks of the project get; `&workflow=ID` shows another. `elsewhere` counts the project's tasks on other
workflows, so a page can offer those boards. A task that follows an older version of the workflow stands in the
column of the same id; when its step is not in the file any more, it is listed under `strays` with the step's name
from its own version.

## The layout side file

`workflows/.layout/ID.json` holds where you put each box of the graph:

```json
{"schema": 1, "positions": {"todo": {"x": 0, "y": 0}, "build": {"x": 240, "y": 0}}}
```

It is optional and safe to delete. Nothing but drawing reads it: a wrong layout file is said and the boxes are laid
out by the page. A step it names that the workflow does not have is passed over.

## The API

| | |
|---|---|
| `GET /api/orgs/ORG/workflows` | every workflow of the organization, the built-in one first: each with `ok`, or `problem` and `problems` (line, step, text), its `warnings`, and which one new tasks get |
| `GET /api/orgs/ORG/workflows/ID` | one workflow: the parsed form, the raw `text`, its `sha`, the `layout`, and `edges`, a list of `{from, to, word, kind, back}` so that a graph needs no logic of its own |
| `POST /api/orgs/ORG/workflows` | make one from `{"text": "..."}`; its id is the `id` in the text |
| `POST /api/orgs/ORG/workflows/ID` | replace its text. With `"base_sha"`, refused when the file is not that version any more |
| `POST /api/orgs/ORG/workflows/ID/layout` | `{"positions": {...}}` |
| `POST /api/orgs/ORG/workflows/ID/remove` | remove the file and its layout. Refused while a project names it |
| `POST /api/projects/N/workflow` | `{"workflow": "ID"}`, or `""` for the organization's default |
| `POST /api/tasks/N/move` | `{"step": "ID"}` |
| `GET /api/board?project=N` | the board |

A text is checked before it is written, and written exactly as it was sent, comments and spacing included, whole
or not at all. Each change is in the record: `workflow.add`, `workflow.change` and `workflow.remove` with the text,
and `workflow.layout`. An edge's `kind` is `outcome` (with its `word`), `move_to` or `on_cap`; `back` is true for an
arrow to its own step or to one written earlier in the file.

A file changed by hand, in an editor or by git, is read as it is the next time it is asked for; there is nothing to
reload.

## What a workflow file cannot do

- Reach or allow anything your settings do not. It has no key for it, and the agents it names are named agents,
  which choose among what the settings allow.
- Read a file outside its organization's folder as a prompt.
- Run anything, yet. When commands run, they will run inside the sandbox, in the task's work copy, with the
  sandbox's network rules and an environment that is a short allowed list, never on the machine itself.
- Decide that work is merged without you. Merging is not an action of the format.

Not done yet, and known: a workflow file is not checked for text that looks like a key or a token, and a prompt
file's text is not kept with the task's version of the workflow (the file is read when it is used).
