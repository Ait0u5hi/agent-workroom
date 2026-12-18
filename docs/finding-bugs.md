# Finding bugs and handing them on

How bugs are looked for, written down and fixed here, so a review produces fixes and not a pile of issues. These rules
came from one long review session by an agent that read an old copy of the project: more than fifty issues were filed
in an hour, a third were already fixed on `main` or were duplicates, and the real bugs in them were ones the tests
could not see.

## 1. Check the copy before looking at it

A review, a bug hunt or a dogfood session starts by saying which commit it reads, and that commit is the newest `main`
(`git fetch` first). A copy that is behind is updated before the review starts, never after.

Workroom says in a task when its project's base is behind the remote it follows; take that note seriously.

## 2. Findings go in one list, and a person files them

- An agent never opens issues itself (no `gh issue create` or the API that does it). It writes one sorted list in its
  reply: one group per cause, duplicates marked, and a ranked top 5. The **Bug review** example workflow does this.
- Each finding says where it is, what goes wrong, how to see it, how sure the agent is, and **the commit it was checked
  on**.
- Before a finding becomes an issue, a person (or a session acting for one) checks it again on the newest `main`,
  searches open and closed issues for the same bug, and files only what is new. An issue found by an agent says so in
  its first line, with the agent and the commit.

## 3. Tests do what a person does

Most bugs that reach a person are in a step no test takes the way a person takes it: a test that calls the API or a
handler directly passes while the button, the menu or the paste does nothing.

- A change to something a person does on the page (click, type, pick from a menu, attach, paste, drag) comes with a page
  test that does it through the browser, with the events a person's browser sends, and checks what the person would
  see.
- When a bug is found by hand, the fix's test reproduces the person's steps, and fails without the fix.
- A step that uses something browsers keep for secure pages (the clipboard, random ids, the microphone, notifications)
  is also checked at a plain-http address that is not this machine's own name, as another computer on the network
  sees the page. Every other check opens the page at 127.0.0.1, which browsers count as secure, so they cannot see
  what breaks there.

The person actions covered so far, and their tests:

| Action | Test |
| --- | --- |
| Attach a file from the reply box's + menu | `crates/workroom/tests/page.mjs` (reply box attachments) |
| Paste a picture into the reply box | `crates/workroom/tests/page.mjs` (reply box attachments) |
| Attach, paste or drop files in New task | `crates/workroom/tests/pages-attach.mjs` |
| Make a task from a chat without saying what to do | `crates/workroom/tests/page.mjs` (carried chat) |
| Pick a model from the reply box for a local account | `crates/workroom/tests/pages-local-models.mjs` |
| Hand a past task on with @ | `crates/workroom/tests/pages-past-task.mjs` |
| Switch tasks quickly from the side column | `crates/workroom/tests/pages-task.mjs` |
| Copy a task's work copy folder; push its branch or open a draft PR | `crates/workroom/tests/pages-task.mjs` |
| Preview a changed Markdown, CSV or picture file in Review & finish | `crates/workroom/tests/pages-task.mjs` |
| Add a network place bare or from a preset; pick a read-only folder | `crates/workroom/tests/pages-network.mjs` |
| Add a folder of documents in a synced folder | `crates/workroom/tests/pages-folders.mjs` |
| Attach files and press Copy at a plain-http network address | `crates/workroom/tests/pages-plain-http.mjs` |
| Open the page from another computer over Workroom's own HTTPS, trust its authority at `/https` | `crates/workroom/tests/pages-https.mjs` |

Add a row when you add such a test.

## 4. Stand-in agents copy real agents' habits

The flow and page tests run stand-in agents (`fake_claude.py`, `fake_acp.py`) instead of real ones. When a real agent
turns out to behave differently (sends its model list late, writes an empty settings file, reads `AGENTS.md`), the fix
adds that behaviour to the stand-in, behind a flag, in the same pull request, with the test that uses it.

## 5. A real agent drives the page before a deploy

Tests with stand-ins do not prove the page works with real agents. Before an update goes to a machine people use,
someone drives the built page with at least one real agent (a local model costs nothing): a new task, a reply with an
attachment, a permission asked and answered, and a finish. The deploy note says what was driven and what was seen.

## 6. A different model reviews each week

Once a week, an agent of a different model family from the one that wrote most of that week's changes runs the Bug
review workflow on the newest `main`. Its list is sorted and handled in one sitting, under rule 2.

## 7. Fewer streams at once

At most three streams of code change run at once, each owning a part of the code. When the list of confirmed bugs is
long, new features wait until it is short again.

## 8. Workroom checks all of itself

When Workroom is used to work on this repository, the project's check command runs the whole workspace's tests and
clippy, not one crate, and commands the agent runs are asked about, not allowed by default.

## 9. A flaky check is a bug

A check that fails and then passes on a second run is a bug, most often in the server and not in the test: under four
jobs at once, several checks that looked flaky turned out to be races in the server (two writes not in one database
step, an event numbered outside its lock).

- Run a failed job again at most once. If it passes, add the check to the list below in the same pull request, with
  what it printed.
- Fix the cause, in the server or in what the test waits for. Never add a sleep, a retry or a longer timeout to hide
  it, and never take a check out of the run.
- Take a check off the list in the pull request that fixes it.

Flaky checks with no cause found yet:

| Check | What it printed | Seen |
| --- | --- | --- |
| `crates/workroom/tests/pages-bell.mjs` | `append failed: anchor copy: database is locked` | once, passed on a second run |
| `crates/workroom/tests/page.mjs`, the context ring | the ring's numbers missing or not yet `/ 400K` when read | several times; a wait was added, cause not found |
