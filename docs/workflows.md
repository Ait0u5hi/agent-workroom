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
carried out ([How a workflow runs](#how-a-workflow-runs)), and schedules, which make an item at a time
([Schedules](#schedules)). On the page, the Workflows view lists an organization's workflows and opens each as a
graph whose boxes you place and as its text, with a panel per step for its name, kind, agent, outcomes and prompt
file, and two switches for the actions that make its agent work (`start_agent` when an item comes in, `use_outcome`
when its turn ends: an agent or a prompt given in the panel to a step with no `on` turns both on, and either can be
turned off; any other list is changed in the text); the Board view shows a project's items in the columns of its
workflow; an item's page shows its step, why it waits, and its outcomes; and the Schedules and webhooks view lists
both. **What is not built yet:** an outcome reported by a tool call in place of the last line, a changed file that
takes effect only when you confirm it, and secrets by name.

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
    max_visits: 3                  # as often as build: a build moved back by hand comes here once more
    on_cap: needs-me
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
is one to copy and change, with its two prompt files and two named agents beside it (New workflow on the page offers
it as "Example: Build and review", and writes all five files into the organization, keeping any agent or prompt of
the same name it has already)
([`prompts/build.md`](examples/workflows/prompts/build.md), [`prompts/review.md`](examples/workflows/prompts/review.md),
[`agents/builder.md`](examples/workflows/agents/builder.md), [`agents/reviewer.md`](examples/workflows/agents/reviewer.md)):
an agent builds, a second agent reads the change and ends with `approve` or `changes`, `changes` goes back to the
builder with the reviewer's findings (three visits at most, then the task waits for you), and `approve` waits for
you to decide.

What the example's review step is, and is not:

- **It only reads.** The step says `access: read`, so the reviewing agent runs with the work read-only, nothing it
  writes is brought back or committed, and its requests to change a file are refused
  ([A step that only reads](#a-step-that-only-reads)). It is still an agent with its own network list and sign-in.
- **It sees the change, and what the builder said.** The step says `show: [diff, last_message, command_output]`:
  the reviewer is told the change on the item's branch against where the work started and the builder's last
  message, besides the step's prompt, the item and the outcome words
  ([What a step shows its agent](#what-a-step-shows-its-agent)). It reads the files too, as they are in the
  item's last commit and worktree.
- **It runs nothing, so test results are shown to it.** A step that only reads refuses every command that does
  more than read, the tests included, and the example's prompt tells the reviewer not to try. `command_output`
  gives it the end of the output of the last `run_command` on the item, with its result. The example's
  file has no such command, because which one it is depends on your project. New workflow on the page asks for
  it ("Command that tests the work"; `"check": "make test"` in `POST /api/orgs/ORG/workflow-examples/ID`): given
  one, the workflow it writes has a step `check` ("Checking") between `build` and `review` that runs it with
  `sh -c`, goes on to the review when it passes and back to the builder, who is then shown its output, when it
  fails; like the build, it takes an item at most three times, and then the item comes to you. Without one, put such a step in yourself, as in the workflow above. Review & finish shows the last
  command a step ran on the item under "How it was tested", beside the project's own check.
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

### A bug review of the project as it is

[`examples/workflows/bug-review.yaml`](examples/workflows/bug-review.yaml) has one agent step and no build: a named
agent that only reads ([`agents/bug-reviewer.md`](examples/workflows/agents/bug-reviewer.md), `access: read`)
looks over the project as it is, or the part the item names, and writes one sorted list of findings in its reply;
then the item waits for you in "Findings for me", where `done` ends it and `again` asks for another look. New
workflow offers it as "Example: Bug review" (it takes no check command). Its prompt
([`prompts/bug-review.md`](examples/workflows/prompts/bug-review.md)) asks for what makes such a list usable: say
which copy was reviewed, since the item's copy is the project's base and may be behind its remote (Workroom says
so in the item when it is); for each finding where it is, what goes wrong, how to see it and how sure the agent is;
each finding checked against the work as it is before it is listed; findings grouped by cause, with duplicates
marked; and a short ranked top 5 at the end. The agent files no issue and contacts nobody: what to file, fix or
drop is yours. It works for any work the agent can read, code or not.

### A check against a rubric, for work that is not code

A project's check command is a program that ends with 0 when the work is fine; prose, research or a design has no
such program. Workroom has no second kind of check for it, because a step already is one: give the review step above
an agent that only reads (`access: read`) and a prompt that is the rubric (the style guide, the brief's must-haves,
"every figure has a source"), and have it end with `approve` or `changes`. `changes` sends the item back to the
agent that writes, with the rubric's findings as its reply; `approve` moves it on. Like the review, it decides
nothing about Finish: with no such step, or with no workflow of your own, Finish is the plain next thing to do, with
no warning and no review asked for (`engine/tasks.rs`, `merge`).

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
| `schedules` | | a list of schedules, at most 20: times at which the workflow gets a new item by itself. See [Schedules](#schedules) |

A step's keys:

| Key | | |
|---|---|---|
| `id` | needed | fixed: tasks, the record and the arrows name a step by it, so a step can be renamed freely |
| `name` | needed | free text, one line: the column's title |
| `category` | needed | one of `backlog`, `active`, `waiting`, `done`, `stopped`. It decides where the column stands on the board and what the step means: `done` and `stopped` are final |
| `agent` | | a named agent of the same organization, by its file's name. It must be there |
| `prompt` | | a `.md` or `.txt` file inside the organization's folder, written from that folder (`prompts/build.md`). No absolute path, no `..`, no hidden file, and no link that leads out of the folder. In the built-in organization, whose folder holds `orgs/`, nothing under `orgs/`, by its name or through a link |
| `access` | | `read` or `write`: what an agent that starts while an item is in this step may do with the item's work. `write` when not said. See [A step that only reads](#a-step-that-only-reads) |
| `show` | | a list of `diff`, `last_message` and `command_output`, each at most once: what is added to what the step's agent is told. Nothing when not said. See [What a step shows its agent](#what-a-step-shows-its-agent) |
| `max_visits` | | how often one item may come into this step: 1 to 50, 3 when not said |
| `on_cap` | | the step an item goes to when it has been here that often |
| `manual` | | `false`: a person may not move an item into this step by hand. `true` when not said |
| `on` | | actions, by what sets them off |
| `outcomes` | | words, each with the step it leads to |

What sets actions off (`on`): `enter` (an item comes into the step), `turn_end` (its agent's turn ended), `comment`
(a person wrote to it), `children_done` (the items it made are all finished) and `unblocked` (every task that
blocks it, in any project, has ended; [links.md](links.md)).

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
# yaml-language-server: $schema=https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/docs/workflow.schema.json
```

## How a workflow runs

A workflow does what its file says and nothing else. A step with no `on` does nothing by itself: you move items
through it by hand. The built-in `simple` has no `on` anywhere, so a task on it behaves as it always did.

**What sets a list off.**

| `on:` | When |
|---|---|
| `enter` | the item comes into the step: you moved it, an action moved it, you chose an outcome, or it was made into the workflow's first step |
| `turn_end` | a turn of the item's agent ended in this step, whoever started the turn. A turn that failed or that you stopped sets nothing off: the item waits for you, with the reason |
| `comment` | you wrote to the item while it is in this step. The step's list is what happens with your message, and only that; a step with no `comment` list passes your message to the step's agent as a follow-up ([Who gets your message](#who-gets-your-message)). A message written while a turn runs waits and goes when the turn ends, by the same rule, or when the workflow's actions that follow the turn have ended. It does not go by itself into an item that then waits for you (a `wait_for_person`, or a stop): it stays in the line, shown, until you send it. A message you send to an item that waits for you, in a step with no `comment` list, is your answer: the item waits for you no more, and what you queue during that turn goes when it ends |
| `children_done` | the items this one made have all ended: each is in a final step, or was merged or discarded. While a turn of the item's agent runs, the list waits, and runs when that turn has ended. While the item waits for you (its workflow stopped, a step asked you, or it waits to be let in), the list waits too, and runs once you go on: a move, an outcome or a message of yours. An item that comes into the step after its items have all ended runs the list then |
| `unblocked` | every task linked as blocking this one ([links.md](links.md)), in any project, has ended: each is in a final step of its own workflow, or was merged or discarded. It waits as `children_done` does (for a turn, for you), and runs once for each set of blockers: a blocker linked later that has not ended makes the item wait again, and its end runs the list again. An item that comes into the step after its blockers have all ended runs the list then |

The actions of a list run in the order written, one list at a time for an item. While a list runs, the item is
not moved, merged or discarded by hand (the answer is 409); stopping the item stops what runs.

**What each action does.**

- `start_agent` begins a turn of the step's `agent` on the item, through the same session, sandbox, rules and
  "Before you start" as a turn you start yourself: there is no second way to run an agent. The agent is told, in
  this order: the step's `prompt` file as it is now; that the step only reads, when it does; the item's title and
  text, when its conversation is new; how the item came to the step and the end of the last command's output,
  when a move or a command led here; what the step's `show` names; the reason you gave with an outcome you
  chose, when no agent was told it yet; your message, when one set this off; and, when the step's `turn_end` list has `use_outcome`, one line that names the
  step's outcome words. The prompt file's text is kept under its SHA-256 the first time it is used (in the
  database, and in full in the record as `workflow.prompt`), and each start names that hash, so the record shows
  what an agent was told even after the file changed. A step with no `agent` runs as the agent the item was made
  to run as: its project's, unless you chose another when you made it. An agent other than the one that ran last
  starts a conversation of its own; the work is in the item's worktree either way. **If a turn is already running
  in the item, no second one is started**: the action is refused and the item waits for you. A start that fails
  (the prompt file cannot be read, "Before you start" is not accepted, the turn is refused) leaves the item with
  the agent, model and conversation it had. `start_agent` ends
  its list: what should follow the turn belongs under `turn_end`.
- `use_outcome` takes the word that was reported and goes where the step's `outcomes` say it leads. See below.
- `wait_for_person` marks the item as waiting for you and ends its list. The step's outcome words are your
  choices: `POST /api/tasks/N/outcome {"word": "approve"}`. You can say why:
  `{"word": "changes", "message": "The second test is missing."}` (at most 4000 characters). The message is in
  the record with the move (`task.move`, `message`), in the item's conversation, and is told to the next agent
  that a step starts on the item, once, as `The person chose changes: The second test is missing.`, whatever
  that step's `show` says. Until then the item's view has it as `workflow.choice`.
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

<a id="who-gets-your-message"></a>**Who gets your message.** An agent belongs to a step, not to the item it
worked on last. A message you write to an item goes to **the agent of the step the item is in**: the step's
`agent` when it names one, else the item's own agent, which is the one the item was made to run as (its
project's, unless you chose another when you made it). The same rule decides who `start_agent` starts, so there
is one answer for a step, whoever starts the turn. What follows from it:

- The agent of a step the item has left never takes your message. After a review step has moved the item on to
  a step that waits for you, a message goes to the item's own agent, not to the reviewer. When that is another
  agent than the one that ran last, it starts a conversation of its own and is told first what the item is and
  that another agent worked on it; the record has it as `task.agent`, with what it was told.
- What the turn may do with the work is the step's `access`, as for every turn that starts in the step. An
  agent that only read in its own step does not get the work to change in the next one, because it is not the
  agent of the next one.
- `GET /api/tasks/N` says who it would be before you write, as `workflow.reply_to`: `agent` (a named agent's id,
  empty for the project's own), `name`, `account`, `of` (`step`, `item`, or `workflow` when the step's `comment`
  list starts no agent), `access` (`read` or `write`), `step`, and `by` (`comment` when the step's `comment` list
  takes the message, else `message`). The page names the agent in the reply box and in the item's details.
- An item's `named_agent` and `agent_name` are its own agent, in every view and on the board, also after other
  agents worked on it. The agent a step put on it last, when that is another one, is beside them as `agent_on`.
- To send an item back with your reason, choose the outcome with a message
  ([`POST /api/tasks/N/outcome`](#how-a-workflow-runs)): the word decides the step, and that step's agent is
  given your words.

<a id="what-a-step-shows-its-agent"></a>**What a step shows its agent.** An agent of a step starts in a
conversation of its own when another agent worked before it, and knows only what it is told and what it reads.
`show` on the step adds to what `start_agent` tells it, in the order the list names them:

| `show:` | What is added |
|---|---|
| `diff` | the change on the item's branch against the commit the branch started from, as a patch, with the two commits; at most 60 KB, and it says when it was cut. What is not committed is not in it |
| `last_message` | the last message of the agent whose turn ended last on this item, without its `OUTCOME:` line, with that agent's name and step; at most 16 KB. Nothing when no turn has ended yet |
| `command_output` | the end (4 KB each) of what the last `run_command` on this item wrote, with its result and the commit it ran on, also when the command ran in an earlier step. When that step ran several commands one after another on the same commit (the tests, then a linter), each one's is told, in order. A command that led straight to this step is told once, with or without this |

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
  The same when Workroom is stopped while the turn runs: at the next start its copy is removed, and nothing of it
  is brought back.
- A request to change a file is refused, and so is a command that does more than read (listing, reading,
  searching); a command that only reads, and every other tool, is decided by your rules as in any turn. A named
  agent whose mode accepts edits accepts none here, and one that plans first does not plan here: with nothing it
  could change, there is no plan to approve, so it reads and reports ([agents.md](agents.md)).
- It holds for every turn that starts in the step: the one `start_agent` begins, and one your message begins.
- The project's own instructions (its `CLAUDE.md` and `AGENTS.md`) are given to it as they were before the item's
  changes, so the agent that changed the work has not written them. An agent program that reads instruction files from its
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

**An outcome is about one commit.** Workroom keeps the commit a turn started on, which is the one its agent's
work copy holds, and the one the branch was at when the turn had ended: the same commit, or the turn's own commit
on it. A work copy kept from the agent's last turn is used again only while the branch is where that turn left
it; after a commit by hand the turn gets a new copy, of that commit. The word the turn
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
merged or discarded. A workflow never merges: finishing a task is still your button. The format has no way to say
that coming to a final step should merge the work, and Workroom does not guess it.

**What is left after a final step is said.** An item whose workflow ended in a `done` step with work on its branch
that is not merged is not "ready for you" as before: its head, the task list and its card read "done: finish to
merge", Needs you lists it as done in its workflow with Finish beside it, and the bell's notification of it says
that Finish is left, and into which branch. With no change on its branch it reads "done in its workflow", with
nothing to finish. `GET /api/state` gives each such item `ended_in`: the step's `step`, `name` and `category`, and
`changed` (its branch holds work since it left the base). Finish, wherever it is offered, asks first: the branch,
the commit, the base branch, and how many commits and files it brings.

**After a restart nothing runs again.** What a workflow is doing on an item is written to the item before it
starts. A Workroom that starts and finds an item mid-turn or mid-command leaves it in its step, waiting for you,
and says so. What never ran is not held back: an item whose items all ended while Workroom was stopped, or just
before it stopped, gets its `children_done` at the start, and an item whose blockers all ended meanwhile its `unblocked`.

**In the record** (every action it can hold is listed in [record.md](record.md)). Everything a workflow does is there under the actor `workflow:ORG/ID`, with the person or the
event that set it off as `principal` (`person`, `turn:N`, `item:N`, `children`, and for an item that was not made
by hand `schedule:ORG/WORKFLOW/ID` or `hook:ID`). Every entry a run of actions writes names it, the ones written
on the way too: the start of the task (`task.start`), the prompt sent (`prompt.send`), a prompt file kept
(`workflow.prompt`). Each action is there as
`workflow.action` (the step, the trigger, the action and its result, and `head`, the commit the item's branch was
at; a followed or refused outcome also has `about`, the commit it was reported of), each move as `task.move`
(with the word followed, `head`, and `capped` when `on_cap` took it), each stop that needs you as `workflow.flag`, an item it made as
`task.create` with its `parent`, a kept note as `workflow.note` (its step, turn, commit and hash; the text is in
the item's conversation), and `workflow.interrupted` after a restart. A `start_agent` entry has `shown`: what
the step's `show` added, with the commits of a diff. Your own choices are yours:
`task.move` by `person` with `by: outcome`, `task.comment`, `workflow.stop`. An item's `task.create` names the
account its own agent runs as (`account`) and, for each step of its workflow that names an agent, the account
that agent runs as when the item is made (`step_agents`: `step`, `agent`, `account`); each turn's `turn.end` says
the account it did run as. A turn that no action started and
that another agent than the last one takes is there as `task.agent` (the step, the agent, the account it runs
with, and what it was told first).

## Schedules

A workflow may say when it gets a new item by itself:

```yaml
schedules:
  - id: morning
    cron: "0 9 * * 1-5"            # minute hour day-of-month month day-of-week
    tz: Europe/Berlin              # UTC when not said
    title: Morning look at the inbox
    prompt: Read what came in overnight and sort it.
    project: letters               # a word, never a folder: see below
    agent: builder                 # a named agent of this organization; the project's own when not said
    overlap: skip                  # or allow
    step: build                    # the step its items are made in; the workflow's start when not said
```

| Key | | |
|---|---|---|
| `id` | needed | fixed: the record and the items name the schedule by it |
| `cron` | needed | five fields. Each is `*`, a number, a range `a-b`, a step `*/n` or `a-b/n`, or several split at commas. Months and days of the week may be `jan` to `dec` and `sun` to `sat`; Sunday is 0 or 7. When the day of the month and the day of the week are both narrowed, a day that matches either counts. No seconds, no `@daily` |
| `tz` | | the time zone the line is in, by its name (`Europe/Berlin`). `UTC` when not said |
| `title` | needed | the title of each item |
| `prompt` | | the item's text; its title when not said |
| `project` | needed | the word a project carries in the settings of the machine |
| `agent` | | a named agent of the same organization the item is made to run as |
| `overlap` | | `skip` (when not said): nothing is made while the item this schedule made last has not ended. `allow`: an item each time |
| `step` | | the step each item is made in, whose `enter` list then runs: a step an item may be moved into by hand (not `manual: false`, not a `done` or `stopped` step). The workflow's `start` when not said |

**Each firing makes a new item**, in this workflow as its file is then, in the workflow's first step (or the
schedule's `step`), whose `enter` list runs as for an item you make. An item that was made before is never run
again by a schedule. A first step with no `enter` list (a `To do` column, say) starts nothing, so the items wait
there until someone moves them: the Schedules page says so on the schedule's row. To have a schedule's items start
at once, name the step that does the work with `step:`. Workroom decides neither for you.

**Nothing fires until this machine says so.** A workflow file holds nothing of the machine, so two things that are
not in it decide whether a schedule fires here:

```sh
workroom config set intake.schedules on                       # off when not set
workroom config project /srv/work/letter set intake letters   # this project carries the word "letters"
```

`intake.schedules` is a setting of the machine (`WORKROOM_INTAKE_SCHEDULES`), off by default: an organization's
folder that you copy from somewhere starts nothing by being there. Turning it on is named in "Before you start",
which asks you again. The word is one more key of the project's table in the settings file (`intake = "letters"`),
set on the page (the Schedules page offers it beside a schedule whose word no project carries, and a project's
settings show it under Schedules), on the command line, in a text editor, or over the API
(`POST /api/projects/N/settings` with `{"key": "intake", "value": "letters"}`, recorded as `project.intake`); exactly one project of the workflow's organization must carry it, or
the schedule makes nothing and says why. With schedules off no schedule makes an item, at its time or by your
hand.

Every workflow file's schedules fire, so Copy on the page keeps a copied workflow's `schedules:` as comments: each
would otherwise make its item twice, once from each file. Take the `#` off in the copy (and out of the other file)
to fire them from the copy instead.

**A time that passed is not caught up.** Workroom looks at the clock every few seconds while it runs. A time that
passed while it was not running is let pass, and so is one that is more than five minutes old when it next looks
(the machine was asleep): however long it was away, nothing is made for the times in between. A schedule that
Workroom sees for the first time, or whose line you changed, owes nothing from before.

**Clock changes.** In a named zone, a time that a clock change skips (02:30 on the night the clocks go forward)
happens at the first moment after it; a time that comes twice happens the first time only. A zone the machine
does not know (its names are those of `/usr/share/zoneinfo`) makes nothing, and the list says so.

**Overlap.** With `skip`, a schedule whose last item is not yet in a `done` or `stopped` step (nor merged or
discarded) makes no other. The first skip of a run of skips is in the record (`schedule.skip`); the next ones are
not, so a schedule that fires every minute does not fill it.

**In the record.** A firing is `schedule.fire` by the actor `schedule:ORG/WORKFLOW/ID`, with the item it made, the
time it was due and the version of the workflow; the item is `task.create` by the same actor, and the task keeps
that name as its `source`. `principal` is the schedule itself for the clock and `person` when you fired it.

| | |
|---|---|
| `GET /api/schedules` | every schedule as the files are now: whether schedules are on, when each fires next (UTC), the project it would make its item in (`needs_project` when none of its organization carries the word), why it would make none, the item it made last, and where its items are made (`lands`: the step, and `then`: `starts`, `asks` when the step only waits for you, or `nothing`) |
| `POST /api/schedules/ORG/WORKFLOW/ID/fire` | fire it now: the same as at its time, with you as the principal. Refused while schedules are off |
| `workroom config schedules` | the same list in a terminal; ends with 1 when one would make nothing |

What a schedule is not: a way to run a command at a time (it makes an item; what happens then is the workflow's
steps), and not a promise that something ran while the machine was off. Items can also be made from outside, by
a signed request: see [intake.md](intake.md).

## A file that is wrong

A workflow is used whole or not at all. A file that cannot be used is listed with everything that is wrong with it,
each with its line and its step, and no task is made on it; the organization's other workflows still load. The same
goes for a workflow whose agent's file was removed, or whose prompt is gone.

Four things are said and do not refuse the file: a workflow in which no `done` or `stopped` step can be reached, a
step that nothing leads to and nobody may move an item into, an action written after `start_agent`,
`wait_for_person` or `move_to` in the same list, which is never carried out, and a step that is not final, names an
`agent` or a `prompt` and has no `start_agent` in any list, so that an item that comes in waits there until you write
to it. The page's Save asks before it writes a workflow with such a step.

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
   (`workroom config project DIR set workflow ID`, or `POST /api/projects/N/settings` with
   `{"key": "workflow", "value": "ID"}`).
3. Else the organization's `default.yaml`, when it is there.
4. Else `simple`.

New workflow on the page never writes `default.yaml`: a workflow named Default there becomes `default-2.yaml`, so
making one does not change what every project that names no workflow gets. To make a workflow the default, name
its file `default.yaml` in the organization's `workflows` folder.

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

A follow-up to a merged or discarded task reopens it, and on a workflow of your own it also takes the task out of the
final step it stands in, so the steps after the one where work is done run again on the new change (as an issue that
is reopened goes back to an open state). It goes:

1. where the final step's `reopen` word leads, when the step has one (`outcomes: {reopen: build}`), as in `simple`;
2. else to the last step it was in where work is done: an `active` step whose agent may change the work (not
   `access: read`);
3. else to the first such step in the file.

A workflow with none of these leaves the task where it is, and says so. The move is the person's, in the record as
`task.move` with `"by": "reopen"`; the step's `enter` list does not run, because the follow-up is the work: it goes to
the step as a message does (its `comment` list, or the step's agent). Workroom adds no step of its own: a review, a
check or a wait happens again only when your workflow leads there from the step the task went back to.

The commits of a merged task that a follow-up reopened are named after that follow-up's first line, not the task's
title, with the title in the body (`More work on "TITLE", after it was merged.`).

A person's move is not held back by `max_visits`: the cap is for loops that run by themselves.

A move can carry a note for the agent: `{"step": "ID", "message": "Keep it under a page."}` (text, at most 4000
characters). It is in the record with the move, said in the item's conversation, and kept with the item until an
agent is started on it by its workflow: that agent is told `The person moved the item from "A" to "B": ...` (or
`ran the step "B" again: ...`), once, as the person's words, as a chosen outcome's message is. A later move or
outcome with no note replaces it.

A move to the step the task is in changes nothing, unless it says `"again": true`: then the step is entered again,
as if the task had just come into it. It is the way to run a step once more whose agent could not start (its model
server failed, say) or whose command failed. A message to the task does not do that: it goes to the step's agent
as a message, and sets off neither the step's prompt nor its `enter` list. Running it again is a move like any
other in the record (`task.move` with `"again": true`, the same step as `from` and `to`), adds a visit, and is
refused while a turn is running, out of a final step of a merged or discarded task, and for an item from outside
that waits to be let in (Let it in runs its step). It is allowed in a step with `manual: false`, which the task
reached by itself. `again` with another step than the task's is refused.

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
`visits`, `parent` and `children` (each with its step and whether it has ended), `note` (what the agent of
the last finished turn said), `steps` (each step of its version of the workflow, with `manual` and `final`) and
`can_run_again` (a move with `"again": true` would be taken now). The board has the first eight of
these on each card as `status`.

The item's page shows the same above its conversation: the step, why it waits, a button for each offered word
(choosing one asks for an optional reason, which the next agent is told), Run this step again, Move to (the steps
that take an item by hand), Let it in for a held item, and Finish once its workflow has ended in a `done` step.
Each is the request above or the item's own Finish; none adds a step.

## The board

`GET /api/board?project=N` gives the project's board: the steps of its workflow in the board's order (by category:
backlog, active, waiting, done, stopped; inside one category as the file has them), each with its tasks. It shows the
workflow new tasks of the project get; `&workflow=ID` shows another. `elsewhere` counts the project's tasks on other
workflows, so a page can offer those boards. A task that follows an older version of the workflow stands in the
column of the same id; when its step is not in the file any more, it is listed under `strays` with the step's name
from its own version.

On the page, a card opens beside the board: its step, its agent, what the agent said last and what happened to it,
a box to message the agent (while a turn runs the message waits, and Send now gives it to the running agent), the
offered words of the step it is in as buttons (each asks for an optional reason, as on the item's page), a move with
a note (its picker starts at the step the item is in), and Finish once its workflow has ended in a `done` step with
work to merge. Its address keeps where the board is: `#board?project=N&workflow=ID&card=N`.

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
| `GET /api/orgs/ORG/prompts` | the organization's prompts: each file under `prompts/` and each path a step names, with `used_by` (the workflow and step of each), its `sha`, and `problem` when a step could not read it |
| `GET /api/orgs/ORG/prompts?path=P` | one prompt's `text`, `sha` and `used_by`, as a step that names it would read it now; 404 when there is no such file |
| `POST /api/orgs/ORG/prompts` | `{"path": "prompts/NAME.md", "text": "..."}` writes one whole. A file that is there is changed only with `"base_sha"`, the `sha` it was read at, and refused when the file is not that version any more; with `"new": true`, refused when there is a file there |
| `POST /api/orgs/ORG/prompts/remove` | `{"path": "prompts/NAME.md"}`. Refused while a step of the organization's workflows names it, and while an open item follows a version of a workflow whose step names it |
| `GET /api/workflow-examples` | the examples a workflow can start from, each with the named agents and prompt files it names |
| `POST /api/orgs/ORG/workflow-examples/EXAMPLE` | `{"id": "ID", "name": "NAME", "account": "LOGIN"}` (all optional): writes the example's named agents and prompt files where the organization has none of that name, then the workflow under that id and name. `account` is what the agents it makes run as: a kind's word for that kind's own login, or an account's id, and only one a task of the organization may choose now (the agent every project runs, one `agent.kinds` offers, or the one a project of this organization runs by its own settings); left out, they are Claude Code on its own login, as their files say. New workflow asks it, with the first ready login chosen. The answer lists each agent and prompt with `made` true or false. Refused when a workflow of that id is there, the login is not offered, the name is not one line, or the organization has an agent or a prompt of the example's name that a step could not use; written whole or not at all, so the files of one refused part way are taken back |
| `POST /api/projects/N/settings` | `{"key": "workflow", "value": "ID"}`, or `{"key": "workflow", "unset": true}` for the organization's default; recorded as `project.workflow`. `GET /api/projects/N/settings` gives it as `workflow`, and the one new tasks get as `workflow_now` |
| `POST /api/tasks/N/move` | `{"step": "ID"}`; `{"step": "ID", "again": true}` runs the step the task is in once more; `"message"` adds a note the next agent is told |
| `POST /api/tasks/N/outcome` | `{"word": "WORD"}`: one of the words of the step the task is in |
| `POST /api/tasks/N/stop` | stops the task's running turn, or the command its workflow runs |
| `GET /api/board?project=N` | the board |

A text is checked before it is written, and written exactly as it was sent, comments and spacing included, whole
or not at all. Each change is in the record: `workflow.add`, `workflow.change` and `workflow.remove` with the text,
and `workflow.layout`; for prompts, `prompt.write` (with the text, and the hash of the one it replaced as `was`) and
`prompt.remove` (with the text). A prompt is written or removed from the API only under the organization's
`prompts/` folder, and never through a link: its other files (`org.md`, its named agents, and the settings file of
the built-in one) are changed in their own ways, with their own checks. A prompt can be read wherever a step could
name it. An edge's `kind` is `outcome` (with its `word`), `move_to` or `on_cap`; `back` is true for an
arrow to its own step or to one written earlier in the file.

A file changed by hand, in an editor or by git, is read as it is the next time it is asked for; there is nothing to
reload. The record gets it too: when Workroom reads a workflow file that is not the version it last saw, it writes
`workflow.change` with the actor `file`, the new text, its hash and the hash before (`was`, empty for a file that
was put there), once for each version it sees. No watcher runs for this: the file is looked at where it is read
anyway (a list, a view, a new task, and every few seconds while schedules are on). So every version a task was
made on is in the record; a version that was written and replaced before anything read it is not. The first time
a Workroom with this reads files it has never seen, each is written once.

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

- Start anything at a time, or name a folder to start it in, without the machine's settings saying so: see
  [Schedules](#schedules).

A workflow file is checked for text that looks like a key, a token or a password, wherever it is in the file: a
word of a command, a step's name, a comment. Each such line is said with the line it is on, and the value itself is
never repeated; a text with one is refused, and no task is made on the file. It goes by shape (a vendor's known
beginning, a long run of letters and digits, a PEM block), so a long hash in a comment is refused too, and a
password that looks like a word is not found. The words "basic" and "bearer" alone are read as prose.

Not done yet, and known: a prompt file is read when it is used, not when the task was made: its text then is kept
under its hash, so a task follows its version of the workflow and the prompt files as they are. A changed workflow
file takes effect for new tasks as soon as it is saved, with no step in which you confirm it; who can write to an
organization's folder can change what its workflows run. The record says afterwards what was changed by hand; it
does not stop it.
