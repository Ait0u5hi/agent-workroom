# The first real project: what done looks like

**Status: planned.** This page holds the milestone and the steps to it. It changes as each step is done.

## The milestone

A person drives one real feature of a game from start to finish through Workroom, and keeps the result. The game is a
Roblox game whose code (Luau, synced into Roblox Studio) is in a git repository, and Studio runs on another machine.
Workroom has only been driven with a stand-in agent in its tests so far. This is the first time it does real work for
someone, on work that is not Workroom itself.

It is done when all of these hold, on the person's own machine:

1. Workroom runs there from `main`, and the person opens the page from their own computer.
2. The game's repository is a project, and its first-project check shows no failure.
3. The project has its own settings: the Luau tool folder, the network list and the rules it needs. Every other project
   keeps the defaults.
4. The project has a check command (a linter and a formatter check, at least), and it passes on the base branch.
5. One feature the person wanted anyway goes through one task: the agent writes it, the check passes, a second agent
   reviews it, the person reads the diff and finishes the task.
6. The person syncs the change into Studio, plays it, and it works. They push it themselves.
7. `workroom record verify` passes, and a short note says what the task cost, how many turns and questions it took, and
   what got in the way. Each thing that got in the way becomes an issue.

Not part of it: tests run inside Roblox, an agent that uses Studio, and pushing for the person. Those are the next
milestone (below).

## The steps

| # | Step | Who | Uses agent budget |
|---|---|---|---|
| 1 | Merge per-project settings | the person approves | no |
| 2 | Set up the machine: build, `workroom doctor`, the page reached from the person's computer | Claude or the person | no |
| 3 | Make the repository ready: packages committed, build output in `.gitignore`, `CLAUDE.md` with the game's conventions | Claude, as a pull request to the game | no |
| 4 | Add the project, give it its settings and its check command, and run the command by hand on the base branch | Claude or the person | no |
| 5 | Pick the feature and write the task | the person | no |
| 6 | Run the task, review, finish | the person, on the page | **yes** |
| 7 | Sync into Studio, play it, push, write the note | the person | no |

Steps 1 to 5 change nothing that cannot be undone and start no agent. Step 6 waits for the person's go-ahead on budget.

### Step 2: the machine

```
git clone https://github.com/Ait0u5hi/agent-workroom && cd agent-workroom
make run
```

The page listens on that machine only and has no password yet, so it is not put on the network. From the person's own
computer, a tunnel with the same port on both sides (the page checks the address it was asked for):

```
ssh -L 7480:127.0.0.1:7480 ${WORKROOM_HOST}
```

then `http://127.0.0.1:7480/`.

### Step 3: the repository

An agent's commands have no network. What a check or the agent needs must be in the copy it gets:

- **Packages:** the folder Wally installs into (`Packages/`, `ServerPackages/`) is committed, or the check does not
  need it.
- **Build output:** a built place file (`*.rbxl`, `*.rbxlx`) and any other generated file is in `.gitignore`, or the
  task's commits would carry it.
- **`CLAUDE.md`:** where the code lives, how it is synced, the style, and what the agent must not touch. Workroom
  passes it to the agent; the reviewer gets it as it was before the change.

### Step 4: the project's settings

With per-project settings, the game gets what it needs and nothing else does. In the settings file
(`workroom config project DIR set KEY VALUE` writes the same):

```toml
[projects."/srv/work/game"]
# The folder Rokit (or Aftman) installs selene, StyLua and luau-lsp into: shown read-only, put on PATH.
agent.tools = "/opt/rokit/bin"
# Only the model. apis.roblox.com is added when a check needs Open Cloud (next milestone).
agent.egress = "api.anthropic.com:443"
# Edits go ahead in the sandbox, commands ask: a first run is watched.
rules.edits = "allow"
rules.commands = "ask"
rules.finish_unreviewed = "deny"
```

The check command is set beside the project in the page's Tasks view, for example:

```
selene src && stylua --check src
```

It runs after each turn of the agent, in a sandbox of its own with no network and the project's tool folders. Before any
task, the same command run by hand in the repository must pass, so a failed check later means the change, not the
setup.

### Step 5: the task

A feature small enough to read in one diff, in code the person knows: one mechanic, one UI element or one fix. The
task says what done looks like for that feature, in the game's words, and which files it should touch.

## The next milestone

Testing inside Roblox and using Studio. Each needs a change here first:

- **Tests in Roblox:** build the place with Rojo and run tests through Open Cloud's Luau execution. The check needs
  `apis.roblox.com` and an API key that stays outside the sandbox, so a relay that adds the key (decision 5) comes
  first.
- **Studio from an agent:** Studio's MCP server runs beside Studio, on the other machine. Agents start with no MCP
  servers today. A project setting for MCP servers, and a bridge that Workroom starts outside the sandbox, come first,
  and its tools go through the project's rules like any other.
