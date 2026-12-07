# agent-workroom

Run coding agents from a page in your browser, on your own machine. Each task gets its own git worktree and sandbox;
you watch the agent, answer what it asks, read the diff, have a second agent review it, and merge it or send it back.
Every step goes into a record that shows if anyone changed it.

**Status: being moved in.** The program works in a private prototype and is arriving here piece by piece, each piece
through the checks in this repository. Nothing can be installed yet. The name is a placeholder.

Here so far: the tamper-evident record. `cargo run -- record verify --home DIR` checks one and names every line that
was changed, removed or added by hand.

- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up a clone and propose a change
- [docs/publishing.md](docs/publishing.md): how a change becomes public, and how a release is made
- [SECURITY.md](SECURITY.md): how to report a vulnerability

Licensed under [Apache-2.0](LICENSE).
