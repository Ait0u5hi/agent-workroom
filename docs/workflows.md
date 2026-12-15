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
and its step, moving a task by hand, the board, and the running of a workflow: its triggers and actions are
carried out ([How a workflow runs](#how-a-workflow-runs)). **What is not built yet:** the page does not show
workflows; the API does.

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

## A review, as a step of your own

Workroom has no review of its own: no Review button, no reviewer and no task that is "under review". An agent that
reviews is a step like any other, and [`examples/workflows/build-and-review.yaml`](examples/workflows/build-and-review.yaml)
is one to copy and change, with its two prompt files and two named agents beside it
([`prompts/build.md`](examples/workflows/prompts/build.md), [`prompts/review.md`](examples/workflows/prompts/review.md),
[`agents/builder.md`](examples/workflows/agents/builder.md), [`agents/reviewer.md`](examples/workflows/agents/reviewer.md)):
an agent builds, a second agent reads the change and ends with `approve` or `changes`, `changes` goes back to the
builder with the reviewer's findings (three visits at most, then the task waits for you), and `approve` waits for
you to decide.

What the example's review step is, and is not:

- **It only reads.** The step says `access: read`, so the reviewing agent runs with the work read-only, nothing it
  writes is brought back or committed, and its requests to change a file are refused
  ([A step that only reads](#a-step-that-only-reads)). It is still an agent with its own network list and sign-in.
- **It sees the change, and what the builder said.** The step says `show: [diff, last_message]`: the reviewer is
  told the change on the item's branch against where the work started and the builder's last message, besides
  the step's prompt, the item and the outcome words ([What a step shows its agent](#what-a-step-shows-its-agent)).
  It reads the files too, as they are in the item's last commit and worktree.
- **Its findings are its reply.** The builder's step says `show: [last_message]`, so when the reviewer ends with
  `changes` the builder is given what the reviewer wrote. No file in the work carries the findings, and none is
  left there.
- **Its `approve` is about one commit.** The word moves the item only while the item's branch is still at the
  commit the reviewer was started on ([An outcome is about one commit](#how-a-workflow-runs)). It is still a word
  that moves an item to a step: nothing is merged or refused because of it, and Finish does not ask whether a
  review approved what it merges. Finishing a task is yours, as before; the item's note and its record say which
  commit was approved, to compare with the one you finish.
- **It is told what its step's prompt tells it.** What the person asked the builder along the way (follow-ups,
  answers to questions) is not passed on unless the builder says it in its last message.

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
| `access` | | `read` or `write`: what an agent that starts while an item is in this step may do with the item's work. `write` when not said. See [A step that only reads](#a-step-that-only-reads) |
| `show` | | a list of `diff`, `last_message` and `command_output`, each at most once: what is added to what the step's agent is told. Nothing when not said. See [What a step shows its agent](#what-a-step-shows-its-agent) |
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

## How a workflow runs

A workflow does what its file says and nothing else. A step with no `on` does nothing by itself: you move items
through it by hand. The built-in `simple` has no `on` anywhere, so a task on it behaves as it always did.

**What sets a list off.**

| `on:` | When |
|---|---|
| `enter` | the item comes into the step: you moved it, an action moved it, you chose an outcome, or it was made into the workflow's first step |
| `turn_end` | a turn of the item's agent ended in this step, whoever started the turn. A turn that failed or that you stopped sets nothing off: the item waits for you, with the reason |
| `comment` | you wrote to the item while it is in this step. The step's list is what happens with your message, and only that; a step with no `comment` list passes your message to the agent as a follow-up, as before. A message written while a turn runs waits and goes to the agent when the turn ends, as before |
| `children_done` | the items this one made have all ended: each is in a final step, or was merged or discarded |

The actions of a list run in the order written, one list at a time for an item. While a list runs, the item is
not moved, merged or discarded by hand (the answer is 409); stopping the item stops what runs.

**What each action does.**

- `start_agent` begins a turn of the step's `agent` on the item, through the same session, sandbox, rules and
  "Before you start" as a turn you start yourself: there is no second way to run an agent. The agent is told, in
  this order: the step's `prompt` file as it is now; that the step only reads, when it does; the item's title and
  text, when its conversation is new; how the item came to the step and the end of the last command's output,
  when a move or a command led here; what the step's `show` names; your message, when one set this off; and, when the step's `turn_end` list has `use_outcome`, one line that names the
  step's outcome words. The prompt file's text is kept under its SHA-256 the first time it is used (in the
  database, and in full in the record as `workflow.prompt`), and each start names that hash, so the record shows
  what an agent was told even after the file changed. A step with no `agent` runs as the agent the item was made
  to run as: its project's, unless you chose another when you made it. An agent other than the one that ran last
  starts a conversation of its own; the work is in the item's worktree either way. **If a turn is already running
  in the item, no second one is started**: the action is refused and the item waits for you. `start_agent` ends
  its list: what should follow the turn belongs under `turn_end`.
- `use_outcome` takes the word that was reported and goes where the step's `outcomes` say it leads. See below.
- `wait_for_person` marks the item as waiting for you and ends its list. The step's outcome words are your
  choices: `POST /api/tasks/N/outcome {"word": "approve"}`.
- `move_to: STEP` goes to the step and ends its list.
- `run_command` runs a program. It reports `ok` when the program ends with 0, and `failed` when it ends with
  anything else, is ended by a signal, or runs longer than its `timeout`. `failed` is followed at once, where the
  step's `outcomes` have it (else the item waits for you); `ok` lets the list go on, and is followed by a
  `use_outcome` after it or, when the list ends with the word unused, where the step's `outcomes` have `ok`. So
  two commands in one list are "the first, and then the second". A command that could not run at all (the
  sandbox could not be made or refused it) or that you stopped is neither `ok` nor `failed`: the item waits for
  you. A program that is not there to start ends with something other than 0, so it is `failed`.
- `create_items` makes items under this one, in the same project and organization, each on the workflow it names
  (else the one any new task of the project gets), in that workflow's first step, whose `enter` list then runs.
  An item with no `prompt` gets its title as its text.

<a id="what-a-step-shows-its-agent"></a>**What a step shows its agent.** An agent of a step starts in a
conversation of its own when another agent worked before it, and knows only what it is told and what it reads.
`show` on the step adds to what `start_agent` tells it, in the order the list names them:

| `show:` | What is added |
|---|---|
| `diff` | the change on the item's branch against the commit the branch started from, as a patch, with the two commits; at most 60 KB, and it says when it was cut. What is not committed is not in it |
| `last_message` | the last message of the agent whose turn ended last on this item, without its `OUTCOME:` line, with that agent's name and step; at most 16 KB. Nothing when no turn has ended yet |
| `command_output` | the end (4 KB) of what the last `run_command` on this item wrote, with its result and the commit it ran on, also when the command ran in an earlier step. A command that led straight to this step is told once, with or without this |

A step with no `show` is told none of these, as before. Each is said to be what it is: the work, another agent's
account, a command's output. None of it is your instruction, and the agent is told so of the message; still,
what one agent writes is read by the next, so a step's prompt should say what to make of it.

**The item's note.** When a turn ends, what the agent said last, without the `OUTCOME:` line, is kept with the
item as its note: the text, the step, the agent, the turn and the commit the turn ended on. `GET /api/tasks/N`
has it as `workflow.note`, and `show: [last_message]` gives it to the next agent. So one agent's findings reach
another with no file in the work to carry them, and nothing of them is left in the work. The next turn that ends
replaces the note; each message stays in the item's conversation.

<a id="a-step-that-only-reads"></a>**A step that only reads.** With `access: read` on a step, an agent that
starts while the item is in the step gets the item's work to read and nothing to change:

- Its sandbox is made for that one turn, with the working folder read-only in it: a write there fails, whichever
  tool or command tries. The folder is a copy of the item's worktree as it was when the turn started.
- Nothing comes back. When the turn ends, no file is copied out of the sandbox and nothing is committed, so the
  item's branch is where it was; the sandbox and its copy are removed. The step after it starts from the branch.
- A request to change a file is refused, and so is a command that does more than read (listing, reading,
  searching); a command that only reads, and every other tool, is decided by your rules as in any turn. A named
  agent whose mode accepts edits accepts none here.
- It holds for every turn that starts in the step: the one `start_agent` begins, and one your message begins.
- The project's own instructions (its `CLAUDE.md`) are given to it as they were before the item's changes, so the
  agent that changed the work has not written them. An agent program that reads instruction files from its
  working folder by itself reads them as the work has them.

The agent is told so. It still has its network list, its sign-in and its conversation, as in any turn: reading
only is about the work, not about what the agent may reach. `run_command` is for running something on the work:
a build or a test writes files, which a reading step's folder does not take.

**The outcome an agent reports** is the last line of its last message that is not empty, when that line is
exactly `OUTCOME: word`, with one of the step's own words, letter for letter:

```text
The tests pass and the change is small.

OUTCOME: done
```

A word in the middle of the message, in other letters, with a full stop after it or inside `**` is not an
outcome. A word the step does not have, or no such line, moves nothing: the item stays in its step and is shown
as needing you, with the reason, and you choose (an outcome, a move, or a message). Workroom never guesses. A
word can only choose among the step's `outcomes`; an agent cannot name a step, a command or a workflow. (Inside
Workroom an outcome is a word and where it came from, so a tool call of the agent's can report it later in place
of the last line.)

**An outcome is about one commit.** Workroom keeps the commit the item's branch was at when a turn started and
the one it was at when the turn had ended: the same commit, or the turn's own commit on it. The word the turn
reports is about that last commit, and it is followed only while the branch is still there when the word is
read. A branch that is somewhere else (you committed on it by hand, updated it from the base branch, or
something moved it while the agent worked) is work the agent did not look at: the word is not followed, the item
stays in its step and waits for you, and the reason starts with "the work changed after the agent looked at
it". The same holds for a command: `ok` and `failed` are about the commit the command ran on. Your own choice of
a word is not held by this: you see the work as it is.

**Where a command runs.** In a sandbox of its own, never on your machine: the same fence an agent runs behind,
with less in it.

- Its working folder holds the files of the item's last commit, as a project's check has them, and nothing else
  of your machine but `/usr` and the tool folders your settings show to agents, read-only. What an agent left
  uncommitted is not there, and what the command writes does not come back to the item's branch (build output is
  kept for the item's next command).
- It has **no network at all**: not even the places your agent may reach.
- It is shown no sign-in.
- Its environment is the fence's short list (`PATH`, `HOME`, `TMPDIR`, `LANG`) and three names that say what it
  runs for: `WORKROOM_ITEM_ID`, `WORKROOM_STEP`, `WORKROOM_WORKFLOW`. Nothing of the environment Workroom was
  started with is passed.
- Its words are passed as written: no shell reads them and nothing is filled in.
- The end of what it wrote (32 KB at most) is kept with the item and shown; the record holds its hash, its exit
  code and how long it ran.
- A command starts only after "Before you start" is accepted, as an agent does.

**Limits.** What runs by itself ends by itself:

- A step takes one item at most `max_visits` times by a workflow's own move. The next time, the item goes to the
  step's `on_cap` instead; with no `on_cap`, or when that step is at its own cap, it stays where it is and waits
  for you. Your own moves and choices are not held by this, and are counted as visits.
- At most 20 moves follow one another with no turn of an agent between them: steps whose `move_to` lead in a
  circle stop there.
- A workflow moves one item at most 100 moves in the item's whole life. After that it goes on by your hand only.
- `create_items` makes at most 20 items an action and 50 in all for one item, and items are made two deep: an
  item, the items it made, and the items those made, which make none. Past a limit nothing is made.

At each limit the item stops, waits for you, and says why.

**On a final step nothing runs.** An item in a `done` or `stopped` step sets nothing off; neither does one you
merged or discarded. A workflow never merges: finishing a task is still your button.

**After a restart nothing runs again.** What a workflow is doing on an item is written to the item before it
starts. A Workroom that starts and finds an item mid-turn or mid-command leaves it in its step, waiting for you,
and says so.

**In the record.** Everything a workflow does is there under the actor `workflow:ORG/ID`, with the person or the
event that set it off as `principal` (`person`, `turn:N`, `item:N`, `children`): each action as
`workflow.action` (the step, the trigger, the action and its result, and `head`, the commit the item's branch was
at; a followed or refused outcome also has `about`, the commit it was reported of), each move as `task.move`
(with the word followed, `head`, and `capped` when `on_cap` took it), each stop that needs you as `workflow.flag`, an item it made as
`task.create` with its `parent`, a kept note as `workflow.note` (its step, turn, commit and hash; the text is in
the item's conversation), and `workflow.interrupted` after a restart. A `start_agent` entry has `shown`: what
the step's `show` added, with the commits of a diff. Your own choices are yours:
`task.move` by `person` with `by: outcome`, `task.comment`, `workflow.stop`.

## A file that is wrong

A workflow is used whole or not at all. A file that cannot be used is listed with everything that is wrong with it,
each with its line and its step, and no task is made on it; the organization's other workflows still load. The same
goes for a workflow whose agent's file was removed, or whose prompt is gone.

Three things are said and do not refuse the file: a workflow in which no `done` or `stopped` step can be reached, a
step that nothing leads to and nobody may move an item into, and an action written after `start_agent`,
`wait_for_person` or `move_to` in the same list, which is never carried out.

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
| an agent is working; work waits for you | `doing` |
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
and its hash, and the organization. The task's count of visits to the new step goes up by one, a wait is over, and
the step's `enter` list runs.

Refused:

- a step the task's workflow (in the task's version) does not have;
- a step with `manual: false`, which is every step of `simple`;
- while an agent's turn is running in the task, or its workflow is acting on it: stop it first;
- out of a final step when the task itself is merged or discarded. Such a task is reopened as before, by a
  follow-up, which brings its worktree back. A task that only stands in a `done` or `stopped` column, and was
  neither merged nor discarded, can be moved back out;
- a quick chat.

A person's move is not held back by `max_visits`: the cap is for loops that run by themselves.

Merging and discarding stay the buttons they are: no step does either.

## Choosing an outcome

`POST /api/tasks/N/outcome {"word": "WORD"}` follows one of the words of the step the task is in, as its agent or a
command would have reported it: the task goes where the step's `outcomes` say the word leads, by your hand, and
that step's `enter` list runs. Only a word of the task's own step, as its version of the workflow has it, is
taken; any other is refused, and so is every word for a task on `simple`, a task that is merged or discarded, and
a task in which a turn or the workflow is running. A step's words are offered whenever the task rests in it, not
only after `wait_for_person`: that is how you go on from an item that needs you.

## A task's place in its workflow

`GET /api/tasks/N` has `workflow`: the workflow's `id` and `sha`, the `step` (id, name, category, final),
`waiting` (the item waits for you) and `needs_person` (it waits because the workflow could not go on), `why`,
`offered` (the step's words, each with the step it leads to), `busy` and `running` (what the workflow does on it
now), `moves` (how many moves the workflow made by itself), `last` (its last actions and their results),
`visits`, `parent` and `children` (each with its step and whether it has ended), and `note` (what the agent of
the last finished turn said). The board has the first eight of
these on each card as `status`.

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
| `POST /api/tasks/N/outcome` | `{"word": "WORD"}`: one of the words of the step the task is in |
| `POST /api/tasks/N/stop` | stops the task's running turn, or the command its workflow runs |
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
- Run anything on the machine itself. A command runs in a sandbox, on the files of the task's last commit, with no
  network, no sign-in and a short environment.
- Start an agent in any way but the one a person's start takes: the same sandbox, the same rules, the same
  "Before you start". A step can only give its agent less: `access: read`.
- Go on for ever by itself: see the limits above.
- Decide that work is merged without you. Merging is not an action of the format.

Not done yet, and known: a workflow file is not checked for text that looks like a key or a token. A prompt file
is read when it is used, not when the task was made: its text then is kept under its hash, so a task follows its
version of the workflow and the prompt files as they are. A changed workflow file takes effect for new tasks as
soon as it is saved, with no step in which you confirm it; who can write to an organization's folder can change
what its workflows run.
