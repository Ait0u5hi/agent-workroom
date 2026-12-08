# agent-workroom

Run coding agents from a page in your browser, on your own machine. Each task gets its own git worktree and sandbox;
you watch the agent, answer what it asks, read the diff, have a second agent review it, and merge it or send it back.
Every step goes into a record that shows if anyone changed it.

**Status: early.** It runs from source on Linux, with Claude Code as the agent. There is no release yet, and the name is a
placeholder.

## Start it

```
make run
```

It builds on the first run, then prints an address such as `http://127.0.0.1:7480/`. Open it in a browser on the same
machine. End it with Ctrl-C. You need:

- Linux with `bwrap` (bubblewrap), `socat` and `git`
- A Rust toolchain
- The `claude` program (Claude Code) on your PATH, signed in. Run `claude` yourself once to sign in. This program starts
  it as it is and never opens its sign-in file.

`target/release/workroom start --port N --home DIR` picks the port and the folder for its data (default
`~/.local/share/workroom`).

## Use it

1. **Add a project:** the absolute path of a git repository on this machine, with at least one commit.
2. **Make a task and start the agent.** It gets a branch and a worktree of its own, and works on a copy in a sandbox.
3. **Answer it.** When the agent wants to use a tool or asks something, a card appears under its output.
4. **Read the diff** in the Changes tab. You can send a follow-up, or have a second agent review the change. The second
   agent may only read.
5. **Merge it or send it back.** The merge is a local `git merge` into the branch that is checked out in your project
   folder. If the branch conflicts, "Update from" brings the base branch in and the agent resolves it.

You can run several tasks at once. If the program is stopped or killed, its agents end with it. At the next start, what
they had written is brought back, and a follow-up resumes the conversation.

An agent has the programs in `/usr/bin` and nothing from your home folder. To give it more, such as a Node.js or Rust
installation, name the tool's own folder: `WORKROOM_AGENT_TOOLS=/path/to/node make run`, with a colon between two folders.
Agents can read everything in such a folder.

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
- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up a clone and propose a change
- [docs/publishing.md](docs/publishing.md): how a change becomes public, and how a release is made
- [AGENTS.md](AGENTS.md): instructions for coding agents that work on this repository
- [SECURITY.md](SECURITY.md): how to report a vulnerability

Licensed under [Apache-2.0](LICENSE).
