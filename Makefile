# The one task surface. `make setup` once per clone, then `make ci` before a change goes up: CI runs the same command.
SHELL := /bin/bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := ci
PYTHON ?= python3

.PHONY: setup ci hooks public design test-checks test-chat chat rust test-fence test-flow test-page licences pr run dist

# Turn the git hooks on for this clone. A contributor needs nothing else. A maintainer passes the list of private
# names and the leak gate:  make setup PRIVATE_NAMES_FILE=/path/to/list LEAK_GATE=/path/to/gate
PRIVATE_NAMES_FILE ?= none
LEAK_GATE ?=
# A clone of a user whose hooks run from one global folder (`git config --global core.hooksPath`) keeps that folder:
# a local core.hooksPath would switch the global hooks off. There setup asks the global hooks to run this clone's
# .githooks after their own (`pushcheck.ownHooks`), and `make hooks` checks that the global hooks honour it.
# The global folder counts only when each of its commit-msg, pre-commit and pre-push hooks reads pushcheck.ownHooks;
# any other global folder (husky, a template) gets the local .githooks as before.
GLOBAL_HOOKS = $(shell git config --global --type=path --get core.hooksPath)
HONOURS_OWN = for h in commit-msg pre-commit pre-push; do grep -qs pushcheck.ownHooks "$(GLOBAL_HOOKS)/$$h" || exit 1; done
setup:
	@if [ -n "$(GLOBAL_HOOKS)" ] && ( $(HONOURS_OWN) ); then \
	  if git config --local --get core.hooksPath >/dev/null; then git config --unset core.hooksPath; fi; \
	  git config pushcheck.ownHooks true; \
	else git config core.hooksPath .githooks; fi
	git config publictext.names "$(PRIVATE_NAMES_FILE)"
	@if [ -n "$(LEAK_GATE)" ]; then git config leakgate.path "$(LEAK_GATE)"; fi
	@echo "setup: hooks are on for this clone"

ci: hooks public design test-checks test-chat rust test-fence test-flow test-page licences
	@echo "ci: every check passed"

# A clone without the hooks would push unchecked, so the local check refuses to pass there. CI has no hooks to run.
hooks:
	@[ -n "$${CI:-}" ] || [ "$$(git config --get core.hooksPath)" = .githooks ] \
	  || { [ -z "$$(git config --local --get core.hooksPath)" ] && [ "$$(git config --local --type=bool --get pushcheck.ownHooks)" = true ] \
	       && [ -n "$(GLOBAL_HOOKS)" ] && ( $(HONOURS_OWN) ); } \
	  || { echo "the git hooks are off in this clone: run make setup" >&2; exit 1; }

public:
	$(PYTHON) scripts/check_public_text.py .

# The page's design files (crates/workroom/web/design) are copies from the design source, pinned in DESIGN-SOURCE:
# a change made here instead of there is refused.
design:
	$(PYTHON) scripts/check_design_copy.py

# The checks' own tests: each rule must refuse a planted example.
test-checks:
	$(PYTHON) -m unittest discover -s tests/checks -p 'test_*.py'

# The task's reply box is a React program in crates/workroom/web-chat, built into web/chat.js and committed, so building
# Workroom needs no Node. After a change there, `make chat` builds it again; commit chat.js and chat-licences.txt with it.
CHAT = crates/workroom/web-chat
chat:
	cd $(CHAT) && npm ci --no-audit --no-fund && npx tsc -p . && npm run build

# The committed chat.js is what its source builds. Needs Node.js 22 and npm; without npm it says so and passes, but not in CI.
test-chat:
	@if ! command -v npm >/dev/null; then echo "test-chat: NOT RUN, there is no npm on this machine"; [ -z "$${CI:-}" ]; exit 0; fi
	$(MAKE) chat
	@git diff --exit-code --stat -- crates/workroom/web/chat.js crates/workroom/web/chat-licences.txt \
	  || { echo "test-chat: chat.js is not what $(CHAT) builds: run make chat and commit what it wrote" >&2; exit 1; }

rust:
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	cargo test --locked --workspace

# The sandbox, started for real and judged from outside it. Needs bubblewrap.
test-fence:
	cargo build --locked -p fence
	$(PYTHON) crates/fence/tests/live.py target/debug/workroom-fence

# What a person does with a task, from the start to the merge, with a stand-in for the agent program. Needs bubblewrap and
# socat.
test-flow:
	cargo build --locked --workspace
	$(PYTHON) crates/workroom/tests/flow.py target/debug/workroom

# The page in a real browser, with the same stand-in. Needs Node.js 22 and Chromium or Chrome; without a browser it says so
# and passes, but not in CI.
test-page:
	cargo build --locked --workspace
	node crates/workroom/tests/page.mjs target/debug/workroom

# Build the program and serve the page on this machine.
run:
	cargo build --locked --release --workspace
	target/release/workroom start

# The release archive for this machine's architecture, as the release workflow makes it: the two programs side by side
# (workroom finds workroom-fence beside itself), the licence, the notices, the README and the changelog, in one folder.
# The same commit gives the same archive: the files' times are the commit's, and owners, modes and order are fixed.
#   make dist          writes dist/workroom-VERSION-ARCH-linux.tar.gz and prints its path
VERSION = $(shell sed -n 's/^version = "\(.*\)"$$/\1/p' Cargo.toml | head -n 1)
ARCH = $(shell uname -m)
DIST = workroom-$(VERSION)-$(ARCH)-linux
dist:
	cargo build --locked --release --workspace
	mkdir -p dist
	tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@$$(git log -1 --format=%ct) \
	  --mode='u+rwX,go+rX,go-w' --transform 's,^,$(DIST)/,' -czf dist/$(DIST).tar.gz \
	  -C target/release workroom workroom-fence -C ../.. LICENSE NOTICE README.md CHANGELOG.md
	@echo dist/$(DIST).tar.gz

# Every dependency has a licence this project can ship with.
licences:
	$(PYTHON) scripts/check_licences.py

# Open a draft pull request for the current branch from a file (first line: title; rest: body). The text is checked
# first, because the edit history of a pull request stays public.   make pr TEXT=/tmp/pr.md
pr:
	$(PYTHON) scripts/check_public_text.py . --text "$(TEXT)"
	gh pr create --draft --title "$$(head -n 1 "$(TEXT)")" --body-file <(tail -n +2 "$(TEXT)")
