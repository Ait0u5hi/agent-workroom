# Instructions for coding agents

This repository is public from the first push, and it is being filled piece by piece. Read these first:

- [docs/architecture.md](docs/architecture.md): the parts, how they fit, and what each protects against
- [docs/roadmap.md](docs/roadmap.md): what is here, what is next, and what the first version leaves out
- [docs/publishing.md](docs/publishing.md): the path from a change to a release
- [docs/finding-bugs.md](docs/finding-bugs.md): how bugs are looked for, written down and handed on

## Commands

- `make setup` once in a clone: it turns the git hooks on.
- `make ci` before every push. CI runs the same targets, in four jobs at once. Each part of the flow check is a file
  of its own, `crates/workroom/tests/flow_PART.py` (the first walk is `flow_walk.py`), beside what they share in
  `flowlib.py`. To run one part: `python3 crates/workroom/tests/flow.py target/debug/workroom --only PART`.
- `make pr TEXT=FILE` opens a draft pull request after checking its text (first line: title; rest: body).
- `scripts/merge_main.sh` brings the newest `main` into your branch (the rules for `main` want branches up to date).
  The changelog merges by union (new notes go in `docs/changes/`, which never conflicts), and the page's built files
  are built again instead of merged by hand.

## Rules

- Work on a branch, one logical change per commit. `main` takes pull requests only.
- Never go around a hook (`--no-verify`) or weaken a check to get a change through. If a check is wrong, fix it in its
  own change, with a test.
- Write for a reader who has only this repository. No private names, home paths, private addresses, chat ids or tokens,
  in files, commit messages or pull requests.
- Do not bring in code under a copyleft licence (GPL, AGPL), or code written from reading such code.
- A new dependency needs a reason in the pull request and a licence that `make licences` accepts.
- A change to a security boundary (the sandbox, the proxy, the environment rules, the record) needs a test that fails
  without it, and a matching change in `docs/architecture.md` if what is promised changes.
- Reverse an earlier design choice openly: say so in the pull request, not silently in code.
- Never open issues yourself. Write findings as one sorted list, each with the commit it was checked on, read on the
  newest `main` (docs/finding-bugs.md).
- A change to something a person does on the page comes with a page test that does it the way a person does, through
  the browser. A fix for a real agent's habit teaches the stand-in agent that habit too.
- Say what was run and what it printed. A check that was not run is reported as not run.
- For a change a user or contributor would notice, add a note as a new file `docs/changes/SHORT-NAME.md` (one Markdown
  list item, as in `CHANGELOG.md`; docs/changes/README.md), not a line in `CHANGELOG.md`: two pull requests then never
  conflict over it. `python3 scripts/changelog.py fold` moves the notes into the changelog before a release.
- A change someone who used Workroom yesterday would notice on the page today (a new place, something that moved) also
  gets an entry, newest first, in `crates/workroom/src/news.json`: the What's new window and its one notification
  after an update read it (docs/notices.md).
- For any change to the page, follow `crates/workroom/web/design/AI_RULES.md`: build from the kit in
  `web-app/src/components/workbench` and shadcn/ui, style with semantic classes, no literal colours. The theme and the
  kit are copies from the design source; change them there and export again (`crates/workroom/web/design/README.md`).
