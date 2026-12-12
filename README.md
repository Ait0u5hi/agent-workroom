# agent-workroom

Run coding agents from a page in your browser, on your own machine. Each task gets its own git worktree and sandbox;
you watch the agent, answer what it asks, read the diff, have a second agent review it, and merge it or send it back.
Every step goes into a record that shows if anyone changed it.

**Status: early.** It runs on Linux (x86-64 and ARM64), with Claude Code as the agent. The name is a placeholder.

## Install it

Each release on GitHub has an archive for each architecture, a `SHA256SUMS` file, and a signed statement of how the
archives were built. For version `X.Y.Z` on x86-64 (`aarch64` for ARM64):

```
curl -LO https://github.com/Ait0u5hi/agent-workroom/releases/download/vX.Y.Z/workroom-X.Y.Z-x86_64-linux.tar.gz
curl -LO https://github.com/Ait0u5hi/agent-workroom/releases/download/vX.Y.Z/SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify workroom-X.Y.Z-x86_64-linux.tar.gz --repo Ait0u5hi/agent-workroom   # optional, needs gh
tar -xzf workroom-X.Y.Z-x86_64-linux.tar.gz
workroom-X.Y.Z-x86_64-linux/workroom setup
```

Keep `workroom` and `workroom-fence` in the same folder: the first starts the second from beside itself. To put them
on your PATH, copy both to `~/.local/bin`. Then `workroom start`, and open the address it prints.

## Or build it from source

```
make run
```

It builds on the first run (a Rust toolchain is needed), checks this machine, then prints an address such as
`http://127.0.0.1:7480/`. Open it in a browser on the same machine. End it with Ctrl-C.

## What it needs

- Linux with `bwrap` (bubblewrap), `socat` and `git`
- The `claude` program (Claude Code) on your PATH, signed in. Run `claude` yourself once to sign in. This program starts
  it as it is and never opens its sign-in file.

`workroom doctor` (`target/release/workroom doctor` in a build from source) checks all of that, starts a sandboxed program to be sure, and prints the fix for each
problem. On Ubuntu 24.04 that includes letting bubblewrap make user namespaces. It never runs `sudo` itself: you run
the fix, then the check again. `workroom start` will not start while a check of the machine fails.

`target/release/workroom setup` is the same check, then your settings, then "Before you start": a short page that says
what an agent can reach on this machine. No agent starts until it is accepted, in the terminal or on the page, and the
acceptance goes into the record. It asks again when a setting widens what an agent can reach.

### Settings

`workroom config set KEY VALUE` writes `~/.config/workroom/config.toml`; `workroom config list` shows every setting and
where it comes from. An environment variable of the same meaning wins over the file, and a flag wins over both.

| Setting | Variable | What it is |
|---|---|---|
| `home` | `WORKROOM_HOME` | The data folder (default `~/.local/share/workroom`) |
| `port` | `WORKROOM_PORT` | The page's port on 127.0.0.1 (default 7480) |
| `agent.program` | `WORKROOM_AGENT_PROGRAM` | The agent program (default: `claude` on PATH) |
| `agent.login_file` | `WORKROOM_AGENT_LOGIN_FILE` | Its sign-in file, or `none` |
| `agent.egress` | `WORKROOM_AGENT_EGRESS` | Where an agent may connect, `host:port,...` (default `api.anthropic.com:443`) |
| `agent.tools` | `WORKROOM_AGENT_TOOLS` | Folders of tools an agent may use, `DIR:DIR`, shown read-only |
| `agent.extra_ro` | `WORKROOM_AGENT_EXTRA_RO` | More read-only folders, `SRC=DST,...` |
| `rules.edits` | `WORKROOM_RULES_EDITS` | When an agent asks to change a file: `allow`, `ask` or `deny` (default `ask`) |
| `rules.commands` | `WORKROOM_RULES_COMMANDS` | When it asks to run a command: `allow`, `ask` or `deny` (default `ask`) |
| `rules.other_tools` | `WORKROOM_RULES_OTHER_TOOLS` | When it asks to use another tool: `allow`, `ask` or `deny` (default `ask`) |
| `rules.finish_unreviewed` | `WORKROOM_RULES_FINISH_UNREVIEWED` | Merging a task no review approved as it is: `allow` or `deny` (default `allow`) |

The `rules.*` settings are yours: Workroom ships no rules of its own beyond the defaults above, which ask you about
everything. A rule that refuses a kind of request wins over "always allow" given in a task. Two things are not rules
and do not change: a question an agent puts to you is yours to answer, and a reviewing agent may only read. An agent
cannot change your rules, since the settings file is outside its sandbox, and a change of rule shows "Before you start"
again at the next start.

A project can have its own `agent.egress`, `agent.tools`, `agent.extra_ro` and `rules.*`, used for its agents in place
of the ones above, whatever decided those. They go in the same file, under the project's folder:

```
[projects."/srv/work/game"]
agent.egress = "api.anthropic.com:443,apis.roblox.com:443"
agent.tools = "/opt/rokit/bin"
rules.commands = "allow"
```

`workroom config project DIR set KEY VALUE` writes them, `workroom config project DIR list` shows them beside what every
project has, and the **settings** button beside a project on the page does both. What a project does not set is as every
project has it. The agent program, its sign-in, the data folder and the port are the same for every project. "Before you
start" names each project that has settings of its own.

`config set` checks a value as `start` would and saves nothing it would refuse. A file with a key it does not know is
refused as a whole, so a typo never leaves a setting at its default without a word.

The **settings** button on the page shows the same list and changes the same file, with the same checks; each change
made there is written to the record. The data folder is changed in a terminal only. A saved setting is used from the
next start of Workroom, and one that widens what an agent can reach puts "Before you start" back at that start.

## Use it

1. **Add a project:** the absolute path of a git repository on this machine, with at least one commit.
2. **Make a task and start the agent.** It gets a branch and a worktree of its own, and works on a copy in a sandbox.
3. **Answer it.** When the agent wants to use a tool or asks something, a card appears under its output. Your rules
   (below) can let a kind of request through or refuse it without asking you.
4. **Read the diff** in the Changes tab. You can send a follow-up, or have a second agent review the change. The second
   agent may only read. If you gave the project a check command, such as `make test`, the task also shows whether it
   passed on that commit: the program runs it after each turn, in a sandbox with no network, and tells the reviewer.
5. **Merge it or send it back.** The merge is a local `git merge` into the branch that is checked out in your project
   folder. If the branch conflicts, "Update from" brings the base branch in and the agent resolves it.

You can run several tasks at once. If the program is stopped or killed, its agents end with it. At the next start, what
they had written is brought back, and a follow-up resumes the conversation.

An agent has the programs in `/usr/bin` and nothing from your home folder. To give it more, such as a Node.js or Rust
installation, name the tool's own folder: `workroom config set agent.tools /path/to/node`, with a colon between two
folders. Agents can read everything in such a folder.

## What to know first

- The agent's only way to the network is `api.anthropic.com:443`. Its commands have no network at all, so a project's
  packages must already be in the repository.
- The agent's own sign-in file is inside its sandbox, read-only, because the `claude` program needs it. Settings are
  switched on to keep it from the agent's tools, and **they are not proven**: nothing has tried to get past them.
- Any program that runs as you can use the page, because it has no sign-in of its own.
- A project's `CLAUDE.md` is passed to the agent. Its `.claude/settings` files are not used.
- Nothing is pushed for you, and the commits are not signed.

`target/release/workroom record verify` checks the record of every step and names each line that was changed, removed or
added by hand.

## Read more

- [docs/architecture.md](docs/architecture.md): how the parts fit, and what they do and do not protect against
- [docs/decisions.md](docs/decisions.md): why it is built this way
- [docs/roadmap.md](docs/roadmap.md): what is next, and what the first version leaves out
- [docs/first-real-project.md](docs/first-real-project.md): the first milestone on real work, and the steps to it
- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up a clone and propose a change
- [docs/publishing.md](docs/publishing.md): how a change becomes public, and how a release is made
- [AGENTS.md](AGENTS.md): instructions for coding agents that work on this repository
- [SECURITY.md](SECURITY.md): how to report a vulnerability

Licensed under [Apache-2.0](LICENSE).
