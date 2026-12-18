- Changelog notes are files now: a pull request adds `docs/changes/SHORT-NAME.md` (one list item) instead of a line at
  the top of `CHANGELOG.md`, so two pull requests no longer conflict over the changelog and neither has to merge
  `main` in again for it. `scripts/changelog.py fold` moves the notes into `CHANGELOG.md` before a release; `check`
  says what is wrong with one.
