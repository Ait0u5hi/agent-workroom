# Changelog

Notable changes, newest first. Versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

- The publishing checks: git hooks, CI, and the written path from a change to a release.
- The tamper-evident record, and `workroom record` to check one.
- The rules for the environment an agent starts with, and for starting one without a sandbox.
- Files in and out of an agent's work copy: no link followed, no git metadata back, nothing changed by a copy that fails.
- The sandbox: an agent's session behind bubblewrap, with no network unless a relay socket is given.
- How the parts fit, the decisions behind them, the roadmap, and instructions for coding agents.
- The network proxy: a sandboxed agent reaches the places on its list and nothing else.
- The git a task needs: its own worktree and branch, commits, the diff, and a merge that takes the commit that was read.
- The rules for the agent program: what it is shown, what it may do without asking, and a wall around its sign-in that is not proven yet.
- `workroom start`: tasks, agent sessions in the sandbox, questions, review and merge, through a local HTTP API. The page for it is not here yet.
