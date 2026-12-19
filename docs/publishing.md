# How a change becomes public, and how it ships

Everything in this repository is public from its first push: branches, commit messages, pull requests and build logs.
Deleting something later does not take it back. So the checks run by themselves, as early as they can.

## The path of a change

| Step | What runs | What it refuses |
|---|---|---|
| `git commit` | `.githooks/pre-commit`, `.githooks/commit-msg` | Private text in the staged files or the message |
| `git push` | `.githooks/pre-push` | The same in every commit the remote does not have yet and the whole tree; for maintainers also credentials and wrong commit identities; a push that rewrites a branch (see below) |
| Arriving at GitHub | Push protection | Credentials in a known format |
| `make pr` | The same text check | Private text in the pull request's title or body |
| Pull request | CI: `checks` and `secrets` | All of the above again, and a credential anywhere in history |
| Merge | The rules for `main` | A direct push, a force push, or a merge while a check is red |

The push hook is the one that matters most, because a pushed branch is public before CI starts. CI is there for a
clone that had no hooks. `make ci` fails in a clone where the hooks are off.

If your hooks run from one global folder (`git config --global core.hooksPath`) whose `commit-msg`, `pre-commit` and
`pre-push` read the setting `pushcheck.ownHooks`, `make setup` keeps that folder, because a local `core.hooksPath`
would switch it off. It sets `pushcheck.ownHooks` instead, which asks the global hooks to run this clone's
`.githooks` after their own. Any other global folder gets the local `.githooks`, as before.

The push hook lets any branch move forward. A push that rewrites a branch (a forced push) passes only on an agent's own
branch, `claude/` or `workroom/`, and never on the default branch.

Where the global hook is the push check of [gh-workflows](https://github.com/Ait0u5hi/gh-workflows)
(`scripts/push-check.py`), it has run the same text check on the push already, so `.githooks/pre-push` leaves that part
out. It keeps what the shared check does not do, the rule on rewriting and a configured leak gate, and does all of it in
a clone without the shared check. The shared check does not read a push to a private repository or to a folder on the
same machine, so with it those pushes get no text check.

## What is checked

`scripts/check_public_text.py` describes every rule at its top. A file that matches no line of
`.github/public-text-files.txt` is refused too, so a new kind of file is a decision and not an accident.

The check is a copy, byte for byte, of `scripts/check-public-text.py` in
[gh-workflows](https://github.com/Ait0u5hi/gh-workflows), which keeps the full tests of every rule.
`scripts/vendored.sha256` records the copy's hash and source commit, and `make test-checks` fails when the file
differs from it. To change the check, change it there and copy it here again.

The names of private machines, repositories and people are a special case: a list of them in this repository would
publish them. The list stays outside. A maintainer's clone reads it from a file, CI can read it from the secret
`PRIVATE_NAMES`, and a finding never prints the name.

The checks have tests that plant a violation of each rule and require a refusal (`make test-checks`).

## Bringing in existing code

Code from a private prototype comes in by files, never by history. Each piece is one pull request, builds and passes
its tests on its own, and has been read for private text as well as checked for it. Nothing derived from
copyleft-licensed code comes in.

## Releases

`.github/workflows/release.yml` does steps 3 and 4's first half; `make dist` makes the same archive on any machine, for
trying it.

1. A pull request runs `python3 scripts/changelog.py fold` (the notes in `docs/changes/`, one file per change, go into
   the "Unreleased" section of `CHANGELOG.md`), sets the version in `Cargo.toml` and moves the "Unreleased" notes
   under a heading `## X.Y.Z`.
2. After the merge, a maintainer pushes the tag `vX.Y.Z` on `main`.
3. CI builds that tag on GitHub's own machines, for Linux on x86-64 and ARM64 (on Ubuntu 22.04, so the programs also run
   on systems with an older C library). It refuses a tag that does not match the version, is not on `main`, or has no
   changelog section. On each machine it runs the Rust tests, the sandbox test and the flow test, builds the archive and
   starts both programs from it. Then it writes `SHA256SUMS`, a signed statement of how the archives were built (GitHub's
   build provenance), a list of the Rust crates they are built from (`sbom.cdx.json`, CycloneDX, read from `Cargo.lock`)
   with a signed statement binding it to the archives, and makes a *draft* release with the changelog section as its
   notes and the list attached.
4. A maintainer installs from the draft on a clean machine, following only the README, and then publishes it.

A pull request that changes the workflow or the `Makefile` runs the build half, without a release, so the workflow is
tried before a tag needs it.

No release is built on a personal machine, and no publishing key is stored on one. A published version is never
changed: a bad one is marked as such and followed by a new one.

The program runs on the user's own machine, so there is no server to deploy to. Going back means installing the
previous version. A change to stored data must say in the changelog whether the previous version can still read it.

## Repository settings

These cannot be set from a file, so a maintainer sets them once:

- Import `.github/rulesets/main.json` under Settings, Rules, Rulesets. It asks for GitHub's merge queue, which is only
  offered to a repository owned by an organization: each pull request is tested together with the ones queued ahead
  of it (CI runs on `merge_group`), so branches need not be brought up to date by hand. A copy owned by a personal
  account drops the `merge_queue` rule and sets `strict_required_status_checks_policy` back to true.
- Turn on private vulnerability reporting, secret scanning and push protection under Settings, Advanced Security.
- Optionally add the Actions secret `PRIVATE_NAMES`, one name per line.
