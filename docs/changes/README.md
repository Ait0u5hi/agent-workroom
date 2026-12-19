# Changes not yet in the changelog

Each pull request that a user or contributor would notice adds **one new file here**, instead of a line at the top
of `CHANGELOG.md`: `docs/changes/SHORT-NAME.md`, holding one Markdown list item (`- What changed, for whom, ...`),
wrapped as the changelog is. Two pull requests then never touch the same lines, so neither has to merge `main` in
again because of the other's note.

Before a release, `python3 scripts/changelog.py fold` moves every note here into the "Unreleased" section of
`CHANGELOG.md`, newest first (by the commit that added it), and removes the files; `python3 scripts/changelog.py
check` says what is wrong with a note. `make test-checks` runs the check's own tests.
