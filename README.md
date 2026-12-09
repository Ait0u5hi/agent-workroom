# agent-workroom

Run coding agents from a page in your browser, on your own machine. Each task gets its own git worktree and sandbox;
you watch the agent, answer what it asks, read the diff, have a second agent review it, and merge it or send it back.
Every step goes into a record that shows if anyone changed it.

**Status: being moved in.** The program works in a private prototype and is arriving here piece by piece, each piece
through the checks in this repository. Nothing can be installed yet. The name is a placeholder.

Here so far: the tamper-evident record, the sandbox, its network proxy, the git a task needs, the rules for
the agent program, and the part that runs agents (`workroom start`), so far with an HTTP API and no page.
`cargo run -p workroom -- record verify --home DIR` checks a record and names every line that was changed, removed or
added by hand. `cargo run -p fence -- describe` says what the sandbox can do on your machine.

- [docs/architecture.md](docs/architecture.md): how the parts fit, and what they do and do not protect against
- [docs/decisions.md](docs/decisions.md): why it is built this way
- [docs/roadmap.md](docs/roadmap.md): what is next, and what the first version leaves out
- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up a clone and propose a change
- [docs/publishing.md](docs/publishing.md): how a change becomes public, and how a release is made
- [AGENTS.md](AGENTS.md): instructions for coding agents that work on this repository
- [SECURITY.md](SECURITY.md): how to report a vulnerability

Licensed under [Apache-2.0](LICENSE).
