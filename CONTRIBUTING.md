# Contributing

1. Clone the repository and run `make setup` once. It turns on the git hooks for that clone, and for every worktree
   of it (they share the clone's settings); `make ci` refuses a clone without them and says so. You need `git`, `make`,
   a C compiler, Python 3.10 or newer, and Rust through `rustup` (the version is in `rust-toolchain.toml`).
   The sandbox and its tests need Linux with `bubblewrap`, `socat` and a systemd user session. On Ubuntu 24.04, programs
   may not make user namespaces by default, which bubblewrap needs; `scripts/ci_install_sandbox.sh` shows the setting.
2. Work on a branch, one logical change per commit.
3. Run `make ci`. CI runs the same targets, split in four jobs that run at once (`.github/workflows/ci.yml`).
4. Open a pull request against `main`.

The hooks refuse text that should not be public, such as a path in your home folder, a private network address, or the
id of a chat with an agent. The message names the file, the line and the rule. If a line is meant to contain such
text, for example a test of address rules, end it with `public-text: allow` and say why in the pull request.

Write for a reader who has only this repository: cite public sources, and explain a decision by its reasons.

Do not submit code that is under a copyleft licence (GPL, AGPL), or code derived from reading such code.
By contributing you agree that your contribution is licensed under Apache-2.0.
