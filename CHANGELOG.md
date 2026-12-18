# Changelog

Notable changes, newest first. Versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

- Requests between goals (docs/requests.md): a task's Details have Ask a goal, which makes a task in another goal of
  the organization and links the asker as waiting on it; when that task ends, its summary comes back as the answer,
  in the asker's conversation and to its agent, which starts on it when idle. An agent proposes one with
  `propose_task`'s new `goal`, and the person's Start makes it. The Overview lists requests between goals. API:
  `POST|GET /api/tasks/N/requests`, `GET /api/requests`, `requests` in `/api/state`; record `request.make`,
  `request.answer`.
- `GET /api/accounts` no longer gives a model-server account (a local model) its agent program's install page as
  `install_docs`: it has nothing to install.
- Update main (the button on the note that a project's base is behind its remote) no longer refuses a base with
  commits of its own: where work was finished into main here and is not on the remote yet, and the remote moved on,
  it merges the remote branch into main with a merge commit, keeping those commits, and the task is updated from it.
  A conflict is taken back and named; a change not committed in the way is named. By itself (`base.check_remote =
  update`) Workroom still only fast-forwards, and the note now says the button merges. Record: `project.base_merge`.
  A base ahead of its remote with nothing to bring in counts as up to date instead of being refused.
- Pictures for agents, everywhere a person writes to one: New task, a task's reply box (quick chats too), a team chat
  and the board's card panel each take a pasted picture (a screenshot copied with the computer's own keys), a dropped
  file, the file chooser, and a Screenshot button that uses the browser's screen capture where the browser allows it
  (https or localhost; elsewhere it says which keys take one and paste it). A held picture shows as a picture that
  opens larger when pressed, with an × to take it off. A team chat's message takes files and pictures, and each agent
  it is for is given them with its turn. An agent whose model cannot read pictures gets each as a file in its work
  copy (`.workroom/attachments`), with where it is: a local-model server is asked whether its model reads pictures
  (llama.cpp's `GET /props` says `modalities.vision`; without its vision part it refuses a message with a picture, and
  the turn failed), and an ACP agent that says it takes none is no longer sent the words alone. Pasted pictures get a
  name from the time they were pasted instead of all being `image.png`.
- Agents can be kept ready between turns: `agent.warm_minutes` (Settings, Agent, "Keep agents ready between turns
  for"; off by default, an hour at most) keeps the program of a turn that went well for the task's next message, so a
  follow-up no longer waits for the sandbox's program to start, Claude Code to resume or an ACP agent's `initialize`
  and `session/load`. Between turns every process of its sandbox is held still with `SIGSTOP` (`fence::pause`), so
  nothing runs, writes or reaches the network while the work is read back, checked and committed, or while it waits.
  It is ended when the next turn would start it differently (model, thinking level, mode, rules, account, sandbox
  settings, conversation), with its sandbox (`Update from main`, Finish, discard, a restart, the branch moved by hand),
  when its turn failed after all, after the minutes set unused, and past four kept at once. The record has
  `agent.kept_ready`, and `turn.end` says `kept_ready`.
- Links between tasks in any projects: one blocks another, uses it, or relates to it (docs/links.md). A task's
  Details list its links and make new ones; the Overview lists what waits on other tasks and the board marks it. A
  blocked task is told as each blocker ends, and workflows get the trigger `unblocked`, which runs once every task
  that blocks an item has ended. A loop of tasks that would wait on each other is refused. API: `GET|POST
  /api/tasks/N/links`, `POST /api/links/ID/remove`, `links` in `/api/state`; record `link.add`, `link.remove`.
  A task's Details also say the goal it is in.
- Workroom serves its page over HTTPS itself when it listens beyond this machine (`https.serve`, default `auto`), so
  the microphone, the clipboard and the page password work safely from another computer or a phone with no proxy or VPN.
  The certificate is signed by a local authority Workroom makes the first time (in `https/` beside the settings file);
  each device trusts it once from the page `/https`, which serves its certificate and the steps for iPhone, Android,
  Windows, Mac and Linux. Or give a certificate of your own (`https.cert`, `https.key`). Plain HTTP still answers this
  machine's own browser at `127.0.0.1`; from elsewhere it is sent to the HTTPS address. This reverses the earlier
  choice that Workroom brings no HTTPS of its own.
- Dictation: a microphone beside every box you write to an agent in (New task, the reply box of a task or quick chat,
  a team chat, a board card's message). Press it and speak: what is heard shows above it, and the words go into the
  box, after what is there, to read over and send; press it again to stop, and sending stops it too. The words come
  from the browser's own speech engine, asked to work on this computer where the browser can (Chrome fetches a speech
  pack once, when you say so); where it can only send your voice to its maker's speech service, it asks once in that
  browser first. Workroom sends the sound nowhere. Browsers give the microphone only to an https page or one at this
  computer's own address, so on a plain-http address the button says so. A page check (`pages-dictation.mjs`) uses it
  with a stand-in speech engine.
- A page sign-in now outlives a restart of Workroom (an update or a deploy): sessions are kept in `page-sessions`,
  beside the password and readable by its owner alone, as a SHA-256 of each token, never the token. Before, every
  restart signed every browser on another machine out. This reverses "a session ends when the program stops".
  Setting or clearing the password still signs every browser out.
- Sign in, update and install agent programs from Accounts. "Sign in here" runs the program's own sign-in (`claude
  auth login`, `agy login --no-browser`, `copilot login --device-code`) in a terminal Workroom runs on its machine: a
  dialog shows the link and code it prints, and takes what it asks back (a code to paste, Copilot's yes to keep the
  token in its file). A login's menu has Update (the program's own updater), and a program not on the machine has
  Install (its maker's one-line installer) or a link to its maker's page. Only these fixed commands run; what they
  print is kept in memory, not in the record, which has that a run started and how it ended.

- A command for after Finish that did not end well has Run it again in the task's conversation: once the cause is
  fixed, the project's command runs again on the merge of the task's last Finish, without finishing anything again.
  Agents are now told that git reads the task's history read-only there (and not to commit, branch or push), and what
  Finish does: it merges and runs the project's command for after Finish, and runs no check of its own.
- Goals: what work across an organization's projects is for, one file each in its `goals/` folder (`name`, `about`,
  `status` and notes; docs/goals.md). A task is put in a goal when it is made (`"goal"` in `POST /api/tasks`) or
  later (`POST /api/tasks/N/goal`); an item a workflow made is in its maker's goal. Its agent is told the goal and its
  notes as they were then. `GET /api/goals` lists every goal with how many of its tasks are open and finished. The new
  `messages.reach` word `goal` lets an agent message the items of its goal in the organization's other projects too;
  "Before you start" names it. The record has `goal.add`, `goal.change`, `goal.remove` and `task.goal`.
- The page has a Goals page (Organization in the side column): each goal of the organization with what waits on you,
  what runs, what is open and finished, in how many projects, and its open tasks; make, edit and remove goals there.
  New task has a Goal menu with the active goals of the project's organization, and the Overview a Goals list.
- Accounts and Agents say that GitHub Copilot CLI is signed in when `copilot login` kept its token in Copilot's own
  `config.json` (a machine with no keyring); before, the row said "Sign-in not known" whatever the file held. Only the
  file's shape is read: whether it names a signed-in account and whether a token entry for it is there. The token is
  skipped over, never kept, and the account's name is dropped. A file that names the account but keeps no token says
  the token is in the system keyring, which a task's sandbox cannot reach.
- Accounts opens at once: what each program said (its version, its sign-in, `agy usage --json`, a model server's
  `/v1/models`) is kept a short while and asked again in the background, where every visit waited some 2 seconds for
  the programs. "Check again" on Accounts and Agents asks every program again now.
- The page no longer draws things on top of each other at some window sizes. Its pages laid themselves out by the
  window's width, which counts the left column too: a window 900 px wide (or a larger one zoomed in) showed Accounts'
  five-column table in about 600 px, so its headings, badges and switches ran over the account names, and the top bar's
  buttons ran off the right edge between 641 and 900 px. Now the pages lay out by the width beside the left column
  (a CSS container, `main`; also right when the column is closed with Ctrl+B): Accounts, Tools, budgets and schedules
  are tables only where the table fits and one row under another below that, cards fill a row by the room there is,
  and the top bar's chips keep their icon and hide their words where it is narrow. On a phone the Record's rows no
  longer print their number, time and who on top of each other. A page check (`pages-layout.mjs`) opens every place at
  17 sizes, from 320 to 1920 px wide and with the column closed, and fails on words, controls or icons that overlap,
  words cut off at the window's edge, and a box that hides part of what it holds.

- Prevented `drop_task_copies` from deleting a task's check copy while a check is running for that task (fixes
  `os error 2` during `fence.hand_in` when a reopened finished task ends a no-change turn or is discarded/tidied
  mid-check).
- Removed the unused `shell/ErrorBoundary.tsx` (superseded by `@/components/workbench/error-boundary`), applied
  `composer::pin_models` in `probe.rs`'s legacy `agent_report` backfill, and split `engine/composer.rs` into
  `engine/composer/{mod,attachments,offers,queue}.rs` with no behaviour changes.
- Clarified the "Update from main" vs. "Update main" notes and tooltip: when a task already matches the project's local
  base branch while that base is behind its remote, the note now says so instead of claiming the update brought in an
  older copy or telling the person to update the task again after pressing `Update main`.
- Pasting or attaching files in New task or the reply box no longer crashes the page on plain-HTTP non-localhost
  addresses (fallback id generator when `crypto.randomUUID` is unavailable), a top-level error boundary prevents blank
  screens on unexpected UI errors, and the signed-in HTTP body limit is raised from 2 MB to 12 MB so multiple allowed
  attachments fit.
- New task now blocks submitting attached images after switching to an agent that does not accept images, moves the
  attachment-limit toast out of the state updater, closes decoded `ImageBitmap` instances, and matches image MIME types
  case-insensitively on the server.
- Agent replies and results are kept up to 100 KB (was 20 KB) so long replies with links are not cut mid-Markdown.
- Rule settings now say "stricter now, looser next turn" instead of "used now", matching the gate's behaviour.
- Faster database reads: added missing indexes (including `sessions`, `turns`, `permissions`, `rules`,
  `project_rules`, `tasks`, `frames`, `notices`, and `events(kind, task_id, id)`), ran `GET /api/state` and
  `task_view` each in a single DB snapshot (eliminating per-task event queries, linear scans, and redundant
  `agent_report` blobs on `/api/state`), cached `PRAGMA table_info` lookups per table inside a migration transaction,
  replaced a JSON `LIKE` check with `json_extract`, wrapped task+attachment inserts in one transaction, scoped
  `read_settled_notices` to `task_id`, and avoided re-parsing every broadcast SSE event per subscriber.
- Rich pastes in New task keep plain text when files are also on the clipboard, `Shell` shares one task-matching
  helper between Jump and mobile search, and the agent note / edit-tool hint no longer claim every shell command waits
  for approval when `rules.commands` is set to allow.
- The live event stream reconnects with exponential backoff and jitter instead of retrying every 1.5 s and only
  re-reads state once connected again.
- Toast live-region setup moved out of render into an effect with cleanup.
- The page works when it is opened at a plain-http address that is not this machine's own name (another computer on
  the network, a Tailscale name, a host name, after the page password). There the browser leaves out
  `crypto.randomUUID` and the Clipboard API, and attaching a file in New task or the reply box blanked the whole page;
  Copy buttons did nothing. Attachments now get their ids from the kit's `newId()` and Copy uses its `copyText()`, and
  a part of the page that fails to draw shows a panel with Try again and Reload the page instead of an empty page.
  `make design` runs the kit's guard, which refuses a bare `crypto.randomUUID` or `navigator.clipboard`, a React root
  with no error boundary, and a kit file changed here. A page check (`pages-plain-http.mjs`) uses the page from such an
  address.
- For contributors: the push hook no longer refuses an updated branch for commits the remote already has (a branch
  brought up to date with `main`). It refuses a push that rewrites a branch, except an agent's own (`claude/`,
  `workroom/`), and does not repeat the text check where the shared push check of gh-workflows has run it.
- After Finish: a project's settings take one command of the person's own (a build and a restart, a deploy) that
  Workroom runs in the project folder, outside the sandbox, once a task of that project is finished. Finish's confirm
  names it before anything is merged; it is given `WORKROOM_TASK`, `WORKROOM_BRANCH`, `WORKROOM_BASE`,
  `WORKROOM_MERGE_COMMIT` and `WORKROOM_PROJECT`; it runs outside Workroom's own process (a systemd user unit where
  there is one), so a command that restarts Workroom is not cut off, and the Workroom running when it ends says how it
  ended in the task's conversation. Ended after an hour. Empty for every project until set. The record has
  `project.after_finish`, `task.after_finish_start` and `task.after_finish`.
- `workroom doctor` and the checks of a new project's folder no longer leave out a tool they found but cannot show
  to agents (a Node.js inside a private folder such as one holding an agent's sign-in): they say it was found, why the
  sandbox cannot be shown it, and how to install it in a folder of its own instead.
- Git works inside the sandbox, read-only: an agent's commands (and a project's check) can run `git status`, `git
  diff`, `git log`, `git ls-files` and `git blame` on the task's work, with the repository's branches, history and
  tags. They read a view Workroom lays out at the task's commit before each turn; nothing in it can be written, the
  repository's own settings (its remotes) are not in it, and Workroom still commits the work. A quick chat gets none.
  "Before you start" says so (version 8, so it asks once more). The record has `session.git_view` when a view could
  not be made.
- A task that started on an old copy is brought up to date where it is, without stopping it or starting a new task:
  Update from main is offered while a turn runs too, waits for the turn to end and is made then, before a message
  written meanwhile goes (also after a restart of Workroom). Update main on the "behind" note does the same for a task
  whose turn runs, and notes written by an older Workroom have the button too. The record has `task.update_waits`.
- The note that a project's base is behind its remote branch ("main is 218 changes behind origin's main") has an
  Update main button: Workroom fetches again, moves main forward only as a fast-forward (as `git pull --ff-only`: never
  when main has commits of its own or a change not committed would be overwritten), and updates the task from it when
  its turn has ended. `base.check_remote = "update"` (Settings, Look at the base's remote: Bring it up to date) does
  it by itself before a task starts, and says why where it cannot. The record has `project.base_update`.
- Works with git 2.34 (Ubuntu 22.04) again: deleting a merged task's branch and the worktree crate's own checks
  asked `git worktree list -z`, which git before 2.36 refuses. CI now runs the worktree crate's tests on Ubuntu
  22.04's git.
- Saying no to an ACP agent (Antigravity CLI, Copilot CLI) with words: the protocol carries only the no, so the agent
  never heard them. The words now go to it as your next message, naming the request ("Say no, and why" says so). An
  agent that stops on the no without a reply, as Antigravity CLI does, no longer shows as a failed turn, and the calls
  it dropped read "not run" instead of "failed".
- README: a project's packages may come from a package cache shown read-only, and files a build makes that the project
  commits are built by the agent in its sandbox, with the build's tools shown there (#239).
- A project's check can run only when you ask (Run the check on a task) instead of after each turn that commits:
  the "only when asked" switch beside the check command (`project.check_when` in the record). A task's first check
  no longer builds from nothing: it starts from the build output of the project's last merged task's check, kept at
  that merge, linked and never copied or written through (#236).
- `workroom doctor`, the Setup page and adding a project name the toolchains and package caches this machine has that
  agents and checks are not shown (rustup's toolchain, cargo's packages, Node.js, npm's cache, Playwright's browsers;
  a browser that is a snap is said not to start in the sandbox), with the exact `workroom config set` line that shows
  them read-only; nothing the sandbox rules refuse is offered. For an agent other than Claude Code it says which binds
  in `/tmp/home` its tools find (`HOME` is its own folder), and Workroom now also sets `npm_config_cache` and
  `PLAYWRIGHT_BROWSERS_PATH` for binds there. A check whose output says it wanted the network, or that ended with 127,
  says what that means in the sandbox (#215, #240, #262).
- Starting a turn on a large project is quicker on Btrfs, XFS and other file systems that can clone a file's blocks:
  the work copy's files are cloned copy-on-write instead of read and written. Each is still a file of its own; other
  file systems copy the bytes as before (#259).
- Contributors: `make ci` runs its quick checks (public text, design copy, the checks' tests, licences) first and
  four at a time (`CI_JOBS`), so a refused word is said in seconds, before the long builds (#259).
- Contributors: `make web` runs `npm ci` only when `package-lock.json` or Node's version changed since the last one
  in that clone, and `make test-web` builds the page again only when its source, the design's theme or the built
  files changed; CI still installs and builds every time (#227, #259).
- Contributors: `make hooks` says what to run (`make setup`, once per clone; its worktrees share it), and in a copy
  in no git repository, such as a sandbox's, it says NOT RUN instead of failing; the public-text check's tests make
  their own repositories there too, with `GIT_DIR` pointing nowhere (#264).
- A turn ends as soon as its agent program does: it no longer waits up to two seconds for the threads that watch its
  quiet time and its sign-in to take their next look (#234).
- Adding a project by its address, and the fetch of a base's remote branch, no longer wait for an SSH connection kept
  open for later (`ControlPersist`) once git has ended; asking a program on this machine (its version, whether it is
  signed in) likewise answers once the time is up even when it left something running on its output (#231).
- The page checks wait for what they need (an element, a text, the page settled) instead of fixed sleeps, so they run
  faster and fail less on a busy machine (#229).
- New task takes attachments as the reply box does (Attach files, a paste, a drop), and they go with the task's
  prompt. A file that is neither text nor a picture (a PDF, a spreadsheet) is no longer refused: it is saved in the
  agent's work copy as `.workroom/attachments/NAME`, kept out of commits, and the message tells the agent its path.
- An agent can propose a follow-up task with Workroom's `propose_task` tool: it waits in Needs you until you start
  it or dismiss it, and nothing starts by itself (#256).
- An ACP agent (Antigravity CLI, Copilot CLI, Hermes Agent, any other) can ask you a question mid-turn with Workroom's
  `ask_user` tool: it shows on the same card as Claude Code's questions, and your answer goes back into the same turn
  (#214).
- A project can set its own `agent.program` and `agent.args`, so two projects run two different ACP programs; "Before
  you start" names them and asks again when they change, as for `agent.kind` (#220).
- Settings shows "More agents to choose for a task" (`agent.kinds`) as one switch for each agent program and account,
  each saying whether its program is installed on this machine, in place of a list to type into (#220).
- At start, every agent of the settings is asked what it offers at the same time, each in a scratch folder of its own,
  so the menus wait for the slowest agent rather than for all of them one after another (#258).
- What each agent offers (models, thinking levels, commands) is kept in an `agent_offers` table by the agent's id,
  program and start words, so it survives a restart (an Antigravity or Copilot agent's models stay in New task's menu
  after its last turn), is never shown for a changed program, and `GET /api/state` no longer reads 200 task rows (#219).
- Named ACP profiles: an account of an open ACP agent (`kind = "acp"`) can now name its own start words (`args`),
  network list (`egress`) and sign-in file (`login_file`), so several ACP programs, or one program on different models,
  run side by side, each under its own id in `agent.kinds` and New task's Agent menu, asked at start under that id, and
  named with its words in "Before you start". The Accounts page's Add dialog takes them for "Another ACP agent" (#212).
- Review & finish previews a changed file as what it is: Markdown drawn (HTML in it stays text, as in the
  conversation), a CSV or TSV file as a table with its new rows marked, a picture as it was and as it is. Changes shows
  its diff, as before. `GET /api/tasks/N/file?path=P&side=old|new` reads a file from the commits the diff compares.
- Adding a folder of everyday files: tracking it leaves out what the system and office programs leave beside the
  files (`.DS_Store`, `Thumbs.db`, `~$` lock files, iCloud stand-ins), the check names files of 50 MB or more, and a
  folder in Dropbox, iCloud Drive, OneDrive or Google Drive gets a note before git starts tracking it there.
- Settings' network list says a site can be typed without a port (it is kept at 443), and offers common places (npm,
  Python packages, Rust crates, GitHub, Wikipedia) to add with one press. More read-only folders has Add a folder…, a
  picker that adds the folder seen at the same path; SOURCE=WHERE can still be typed.
- Plainer words where Finish, Update and Discard are offered: Finish says "add to main" and asks "Add this task's work
  to main?", Discard says the work copy is removed and the work stays; the git words (merge, branch, worktree) are in
  each one's help and in the confirm's second sentence.
- Finishing a task of the project Workroom itself was built from (the running program lies in its folder) says that
  the running program and page are not changed by the merge, and what to do: build it again, then Restart Workroom.
- A project's check command, prepare step and carried folders are changed in the project's settings, under Check
  after each turn, beside the rest it sets of its own; the Projects table under Tasks shows the check in short, with
  Change.
- A task's details show its work copy's folder with a Copy button. Review & finish says in one line what Update from
  the base and Finish each do, and Finish says when files edited by hand in the work copy are not part of it. For a
  project with a remote, Push branch and Open draft PR show their exact `git push` / `gh pr create --draft` command,
  run it only when pressed (in the project folder, with your own sign-in and hooks), and write it to the record.
- `docs/finding-bugs.md` sets how bugs are looked for and handed on: reviews read the newest `main`, agents write one
  sorted list and never open issues, page tests do what a person does, stand-in agents learn real agents' habits, and a
  real agent drives the page before a deploy. `AGENTS.md` points at it.
- `@` in the reply box shows your five newest other tasks first, under Recent tasks, above the work copy's files, so
  a repository with many files no longer pushes them out of sight; a word after `@` still looks through more.
- New workflow offers a second example, "Example: Bug review": one agent that only reads looks over the project as it
  is and writes one sorted list of findings (where, what goes wrong, how to see it, how sure; grouped by cause,
  duplicates marked, a ranked top 5), then the item waits for you. It files nothing and contacts nobody. Its files are
  `docs/examples/workflows/bug-review.yaml`, `prompts/bug-review.md` and `agents/bug-reviewer.md`.
- A task says when its project's base branch is behind the remote branch it follows: when its worktree is made, and
  again at Update from the base, Workroom fetches that one branch (`origin/main` for `main`, say) on a thread of its
  own, with a 10-second limit, and a note in the conversation names how many changes behind it is. Only the
  remote-tracking ref is written; your branches are never moved. A fetch that fails is a quiet `task.base_fetch_failed`
  record entry; `task.base_behind` records the note. `base.check_remote = "off"` turns it off.
- @ a past task: typing `@` in a task's reply box lists your other tasks, of every project, under Tasks, after the
  files. One picked goes with the message as its summary (`task-N-its-title.md`), which Workroom builds from the task
  (`GET /api/tasks/N/summary`): title, project, state, first prompt, the agent's last reply and the files it changed.
  Agents still never reach another project; the record says you referred to the task (`task.referred`).
- A read-only bind of cargo's packages at `/tmp/home/.cargo/...` (`agent.extra_ro`) now reaches Antigravity's,
  Copilot's and any other ACP agent's commands: their `HOME` is their own folder, so Workroom sets
  `CARGO_HOME=/tmp/home/.cargo` (and `RUSTUP_HOME` for a bind in `/tmp/home/.rustup`) when such a bind is there (#260).
- A project's `AGENTS.md` is passed to the agent as its `CLAUDE.md` is: alone, or after `CLAUDE.md` when it has both,
  each named, within the same size limit, and as it was at the base commit for a turn that only reads (#261). Adding a
  project says whether each is committed.
- The empty `.gemini/config/mcp_config.json` Antigravity writes each time it starts is still removed before every
  turn and written to the record (`session.settings_removed`, now with `empty`), but no longer shows a red note in the
  conversation each turn (#235). A settings file with anything in it still does.
- An ACP agent's turn (Antigravity, Copilot) now refreshes what the agent offers to tasks that have not run: the New
  task form and their reply boxes get its models, thinking levels and commands, and lose the "Authentication required"
  left from the ask at start. An update of one part (only its commands) no longer empties the others.
- Make it a task (from a quick chat) no longer makes a task that only retells the chat: with nothing written after
  "What to do now, in this project:", Create task says what is missing and puts the cursor there.
- A picture pasted into the reply box (Ctrl+V of a screenshot) is attached to the message, as the + menu says it can be.
- Attaching from the reply box's + menu works: a file picked in the file chooser was dropped, both because every
  file was refused before Workroom saw it (its list of accepted files matched none) and because the chooser's field
  went away with the menu. The field now stays in the box, and a refused file says why.
- A sandbox whose network bridge does not come up (its `socat` ended, or the port did not answer within a second) now
  stops the command with exit 70 and says why, instead of starting it with no way out to the places it may reach.
- `scripts/check_licences.py` reads `cargo metadata` offline first, so `make licences` runs without a network when
  the registry is cached, and asks online only when the cache lacks something.
- A scan for repositories no longer takes a `.git` link to a folder elsewhere for a repository; the folders note says
  what is followed (a listing follows a link to a folder, a scan never does).
- Security: words of your own that start an ACP agent (`agent.args`), which can turn off the program's own sandbox or
  questions, are named in "Before you start", and a change to them asks again.
- Security: "always allow" given for a program alone (`make`, `git`) no longer covers an option before what it
  runs (`make -f other.mk`, `git -c alias.x=!sh`), and one given for `find`, `sort` or `sed` covers only the uses that
  read (`find -exec` asks).
- Installing is one line: `scripts/install.sh` puts `workroom` and `workroom-fence` side by side in `~/.local/bin`,
  from the newest release checked against its `SHA256SUMS`, or, while there is no release, built from the source,
  saying first what is missing (Rust, a C compiler). It never runs `sudo` and edits no shell file; `--dry-run`,
  `--uninstall`, `--version`, `--dir` and `--archive` are there. `make install` does the same from a clone.
- `workroom service install` runs Workroom as a systemd user service: it checks the machine first, writes
  `~/.config/systemd/user/workroom.service` with your PATH and `WORKROOM_*` variables, starts it, waits for the page
  and prints its address and the `loginctl enable-linger` line when lingering is off. `status`, `logs`, `restart`,
  `stop`, `start` and `uninstall` go with it. A crash restarts it after five seconds.
- `workroom doctor` says when `workroom` is not on PATH (and the line to add), whether the service runs and lingers,
  and that a port taken by the service is no problem; a missing `workroom-fence` says to keep it beside `workroom`.
  Its names line up in one column. `workroom setup` ends with the command as you would type it, and the service.
- The README starts with a quick start, and names everything a build from source needs (a C compiler and `make`
  were missing).
- An ACP agent's command sent as `bash -lc LINE` is judged by its line, part by part, as Claude Code's commands are,
  so "always allow" works for it.
- Security: "Always allow" no longer offers words that end at a wrapper or an interpreter (`nohup python3`, `sudo bash`,
  `timeout 10`); it looks through sudo, env, nohup, timeout and the like to the program they start.
- Security: words that let any code through (`bash -lc`, `python3 -c`, `node -e`, `sudo bash`, `env python3`, a quoted
  `'bash'`) are refused when typed for "always allow", and such a grant covers no command.
- Security: saved "always allow" grants whose words let any code through (`python3`, `bash`, `sudo bash`...) are taken
  out at start, each with a `permission.rule_dropped` record entry and a note in its task.
- Security: the check for commands that only read no longer takes `>&1x` as a joined output (bash writes a file `1x`).
- Security: "Always allow" also knows ash, csh, tcsh, mksh, ipython, ts-node, tsx, time, command and builtin, and the
  package runners (uv run, npm exec, pnpm dlx, yarn dlx, poetry run...), which are never offered or taken alone.
- Security: one address (an IPv6 one by its /64) holds at most 32 of the page's 256 connections, and 32 are kept for
  this user's own browser on this machine; a body too large for a hook is dropped for 10 seconds in all.
- Security: the 2 MB body allowance goes only to a request let in without a password by the full rule; only a hook
  that exists takes a 256 KB body.
- Security: wrong page passwords and setup codes from one IPv6 network are counted together, by its /64.
- Security: a page started on every address (0.0.0.0, [::]) is recognised on this machine's network address too.
- Security: the proxy refuses fd20:ce::254 for a listed name; a `localhost` name reaches loopback addresses only; an
  API-key account's provider name is joined as a listed name is (refused with 403 when it resolves to this machine).
- Security: a read-only bind (`agent.extra_ro`) is refused when it meets any kind's default sign-in, a home folder that
  holds keys, or the data folder, and is checked again before every turn. A folder of downloaded packages in one
  (`~/.cargo/registry`, `~/.cargo/git`, `~/.gradle/caches`, `~/.m2/repository`) may still be shown.
- Security: a removed account's id cannot be taken by a new account while items or named agents still use it; account
  checks refuse instead of passing when the database cannot be read.
- Security: an ACP agent's sandbox opens only the remote tool places it was built with.
- Security: a tool changed in the settings file by hand drops its "always allow" answers
  (`settings.mcp.grants_dropped`); an "always" answer asked before a change is refused; a tool taken out mid-turn makes
  every later request of that turn be refused.
- Security: a folder holding any sign-in file (`agent.login_file`, an account's, a kind's default) is not made a project.
- Security: a message's end word is taken out until no copy is left; sender names and titles in message headers are put
  on one line with quotes and brackets changed.
- Security: a Hermes install entry whose type cannot be read is refused rather than passed over.
- The record's repair after a power loss anchors a whole entry left with zero bytes after it, and cuts a torn line only
  when it follows the line the entry chains to; an append that fails after its line is written takes the line back; a
  cut-short line is kept in a file of its own (`.cut-N.2` and on).
- Backups compare the settings and data folders by their real paths (a relative `WORKROOM_CONFIG` no longer copies keys
  and earlier backups into a backup), no longer hold up record writes while copying the database, are not stopped by
  one dated in the future, say what they left out, and are not begun without room for the database's copy.
- Fixed: `agent.quiet_minutes` ends the turn's whole scope, as a stop does, timed on a monotonic clock; an MCP program
  in `/usr/local/bin` is bound by its file or refused with why; a hook's new key forgets the webhook-ids of the old one.
- An agent that answers a message the asker waits for in a call is always told the call takes it. When the call took
  the answer first, it was told "the message is delivered".
- `workroom record verify` with no database beside the record says it checked the chain alone (`RESULT: INTACT, BY
  THE CHAIN ALONE`), not that the entries match an anchor copy it never read; its JSON adds `anchor_copy`.
- "Always allow" no longer offers a program alone when an option comes before its subcommand (`git -c ...`,
  `make -C ...`, `npm --prefix ...`): the program alone would let every option through. `stdbuf`, `setsid`, `flock`,
  `watch`, `script` and a few more are taken as programs that run what they are handed.
- Security: a listed name whose DNS answer is one of this machine's own addresses on its network (not only
  127.0.0.1), Alibaba Cloud's metadata address, or an inner address in the old IPv4-compatible IPv6 form is no
  longer joined, as the architecture promised. A place on this machine is listed by its address or `localhost`.
- Security: the page's server lets go of a request that does not arrive in time (408), so slow senders cannot hold
  all its connections; page-password sign-ins are counted before they are checked and checked one at a time, so many
  at once cannot pass the limits or take the machine's memory; and a request of the API that another site's page sent
  (an image pointed at it) is refused.
- Security: no text goes into the record with a sign-in token or key in it, whoever wrote it (an agent's message to
  another, your own words), and a token in an agent's message is taken out before it is kept or given. More kinds of
  keys are known by their shape (OpenAI project keys, GitHub server tokens, GitLab, Slack and Google API keys).
- Security: in a team chat, each line an agent is told is between markers with a word drawn for that telling, so
  a teammate's answer can no longer end early and go on as yours or as another teammate's.
- Security: an ACP agent's request to change its mode is yours to answer each time (no rule or "always allow"
  passes it), a conversation left in a mode Workroom does not choose is put back before the next prompt, and an agent
  that switches itself to such a mode during a turn is stopped at once (`agent.mode_refused` in the record).
- Security: `sort` with a shortened long option (`--co=sh`, which GNU sort reads as `--compress-program`) or `-T`
  is no longer taken as a command that only reads, so it is asked about under your rules for commands.
- Security: a link an agent leaves in its own folder (its home folder in the sandbox) is removed before the next
  turn, never followed. Before, Workroom's cleaning there between turns followed such a link and could remove or
  change files of yours where it led (an ACP or Hermes agent could point `.hermes` or `.copilot` at your own).
- "Account added" offers Done alone, and a tool saved that asks "Before you start" again offers Read it now or Later:
  neither offers Cancel for what is already saved.
- A note in the strip at the bottom no longer follows you: one whose answer comes after you went to another view is
  not shown there, a note slides in once (not again when Discard takes you to the Overview), and a note put away does
  not come back.
- A browser signed in with the page password has Sign out in the ··· menu beside Settings. It ends the browser's
  session and shows the sign-in page again. This user's own browser on the machine, which never signs in, has none.
- A notification of an ask names a file from the top of the task's work (`notes.py`), not by the sandbox's long
  folder in front of it.
- The bell no longer keeps settled things unread: an ask answered, or cancelled by a Stop or a restart, and an item
  told ready, failed or interrupted that has since been merged, discarded or set to work again count as read by
  themselves.
- A project that names a workflow for its new tasks can be moved to another organization from the Organizations page:
  the move asks which of that organization's workflows its new tasks get, or none (its default), instead of being
  refused with a command to type.
- A turn cut by a restart of Workroom or by a Stop no longer reads "ready for you": the item's head, its note and its
  Needs you card say "interrupted by a restart" or "stopped", and that a follow-up goes on. Finish is still offered,
  but not as the main button, with a line that the last turn did not finish. The bell tells of a turn a restart cut
  ("Interrupted"); a turn you stopped yourself still tells it nothing.
- A request to run a command says what the command reaches: under Claude Code no network at all (its command sandbox
  takes the network from commands), beside what the agent itself reaches, such as a model server of your own. In a
  team chat it says the agent works in its own scratch folder in that team chat.
- Giving a project another schedule word in its settings asks first, as the Schedules page does, since the word it
  carries now is taken away.
- A board card's panel says an item is done in its workflow in the same words as the item's page and the Overview.
- A finished item on a workflow of your own that you message, whose turn then changes nothing, stays finished and
  goes back to its final step; before, it stayed in the step where work is done, and that step's next actions
  could run on it.
- The first-project check tells you about build output your ignore rules miss even when other build output is
  committed already (a committed `__pycache__/` no longer hides an unignored `node_modules/`).
- A task's Runtime in its details counts up with the working line under the conversation, by the same clock, instead
  of keeping the time it had when the panel was last drawn. The details' Network takes the whole row and keeps each
  address whole, so a host and its port are no longer split across lines.
- A note is about the view it was said in: going to another view puts it away however soon you go, so "Moved to
  Planning." no longer follows you to the next page. Only an action that moves the page itself keeps its note there
  (Discard, then the Overview).
- A refusal said while a sheet or dialog is open (a Finish refused from a board card's panel) is read above it, not
  under its blurred backdrop: sheets and dialogs end where the note strip begins, the strip is cut out of their
  backdrops, and its × puts it away without closing the panel. The room kept for the strip had not been measured
  since the strip moved into the page's program.
- An item opened again by a link within the page shows where it is now: one whose workflow stopped for you while its
  page was not open no longer says its agent is working with no choices until a reload. Every event of a task marks
  what the page read of it out of date, and the item's page reads its workflow's events too.
- Accounts no longer says "Every project runs it" of the default login when new work runs as another account: the row
  says the default login runs only where a task or project chooses it, and "Default login, offered always" when new
  work runs as it. An offered account that cannot run a turn yet says why beside "Offered for new tasks" ("though not
  signed in", "though not answering").
- The picture in "Before you start" draws where new work connects: with new work on a model server of your own, its
  door goes to that server, not to the program's own network list (api.anthropic.com), and each other account a task
  can run is named under it with the places it reaches, as the text says. The consent text adds `picture`; it is not
  part of the hash, so nobody is asked again.
- A request for permission says where the asking agent works and what it reaches from that agent's own account: a
  team chat's agent on a model server of your own reaches that server, not api.anthropic.com, and a chat (a quick
  chat, or a team chat agent's) works in its scratch folder, not on "this task's own copy of the project". A team
  chat shows an agent's plan request as the plan card, as its own chat does.
- A step that only reads the work (`access: read`) no longer starts its agent in plan mode: there is nothing it could
  carry out there, so it reads and reports, and the task keeps plan mode for the next step that writes. A plan request
  that comes in such a step all the same says the agent can only read here ("Go on, reading only"), not that it will
  make changes, and letting it go on switches no mode.
- An item whose step names an agent of an account that reached its usage limit stays on the account `agent.fallback`
  moved it to, in its conversation: its follow-ups no longer each start a new conversation with no memory.
- A turn cut by its account's usage limit starts again after a restart even when another agent asked the item something
  meanwhile; the question no longer takes its place at the start, losing the cut request.
- At a start, a message you queued for an item goes before another agent's waiting question wakes it, as after a turn,
  and a queued message left from before the stop goes by itself.
- An item that waits for you (its workflow stopped, as after a restart mid-run, or a step asked you) no longer runs
  its `children_done` list by itself when its made items end; it runs once you go on.
- Another agent's question that arrives while an item's workflow acts on it (a command, a list of actions) starts the
  item's agent when that run ends, instead of waiting for its next turn.
- An item whose made items all ended during its turn runs its `children_done` list when that turn fails on a fault of
  Workroom's own or its second try is refused, instead of waiting for good.
- Writing to an item its workflow stopped or asked you about, in a step with no `comment` list, ends the wait for you:
  a message you queue during that turn is sent when it ends, instead of staying in the line for good.
- A message that woke an item whose turn then could not start is not given twice when another turn took it meanwhile.
- A message sent to an item that ends just as it is sent is closed at once, and its sender told, instead of waiting
  until the next restart.
- A turn whose thread could not be started no longer uses up a turn you allowed past a budget, and no longer leaves
  on the item the agent its workflow's step put there for it.
- An agent that takes a workflow item over is told what it takes over for the message that is sent, as the person
  last changed it while it waited, not as it was when it was picked to go.
- A message written while an item's account rests after its usage limit goes by itself after the reset as promised,
  also when the item's last turn failed or was stopped, and 15 seconds after the reset, as the cut turn does, rather
  than at the first look after it.
- An item that `agent.fallback` would move to an account that then refuses the turn (its budget is used up) is no
  longer moved halfway: the record, its account and its conversation stay as they were, and the cut turn starts again
  at its own account's reset. An item moved to another kind of agent leaves the first program's model and thinking
  level to the new program's own.
- A turn its account's usage limit cut starts again once, as promised: a start again that is cut too is not started a
  third time (nor bounced between the accounts of `agent.fallback`), and asks the request as it was first asked, not
  wrapped twice. It is in the record as asked by whoever asked the cut turn, and goes on along its chain of messages
  between agents. When another item's limit moved the account's reset later, or the start is refused at the reset
  (a budget), it waits or is tried again instead of being dropped. The note on a cut item says that a message you
  send waits for the reset, and that giving the item another account goes on sooner.
- An account resting for days (a seven-day limit) keeps that rest when a later turn on it is cut with no time given,
  instead of being taken as free again after an hour.
- A usage limit that Claude Code says was lifted again later in the turn (allowed again, or on paid overage) no longer
  rests the account when the turn then fails for another reason.
- Another program's "Rate limit reached for requests" or "context length limit reached" no longer rests its account
  for an hour and starts the turn again by itself: only Claude Code's own words for its usage limit are read so.
- An example workflow's agents run only as a login a task of its organization may choose: a login that only a
  project of another organization runs is refused, as the example's own words say.
- New workflow > Copy of a workflow whose `schedules:` list is written at the key's own column, or as a flow list
  over several lines, comments the whole list out; before, only part of it was, and the copy was refused.
- The Usage page shows the usage when the machine's time zone database does not know the browser's zone: `GET
  /api/usage` counts in the machine's zone then, says it in `tz` and names the unknown one in `tz_unknown`, where it
  answered 400 before.
- Adding an organization takes over only a real folder of its id in the settings folder's `orgs/`: a link to a
  folder elsewhere (whose workflows would then run as the organization's own) and a plain file of that name are
  refused with 409, saying which, instead of being used or failing with 500.
- `GET /api/health`'s `clock:looked` warns when a look of the clock thread stops with an error, and fails after
  three in a row, instead of passing; a slow look that gets on (the daily tidy) passes for up to 30 minutes instead
  of failing after two, so a monitor does not restart Workroom in the middle of it; and a slow start no longer
  fails it before the first look.
- Merge, Discard and the daily tidy take a task's worktree out at once and delete its files afterwards, so a
  worktree of gigabytes of build output no longer holds up every turn start, reopen and merge meanwhile. A message
  to a task whose worktree folder a removal left half done makes the worktree again instead of failing each time.
- The tidy of merged tasks loses nothing it did not mean to: a worktree that holds a file the ignore rules leave
  out of every commit (a `.env` copied in by hand) stays, and the task names the file; build output and the folders
  the project's check carries in do not keep it. The daily look forgets only the missing worktrees in Workroom's
  own folder, no longer a worktree of yours whose disk is not plugged in. A task merged before Workroom kept its
  last commit still shows its change after its branch is deleted.
- New workflow > Example: Build and review starts its test command field from a project's check command only when
  that is one line, and takes a command with a tab; before, a project's command of several lines showed as one
  line and "Make it" was refused.
- Build and review with a check command: the Checking step takes an item at most three times, as the build does,
  and then the item comes to you; before, a build moved back by hand after three rounds left the item flagged in
  Building. The example in docs/workflows.md says so too.
- A message to a finished item of your own workflow whose move back to its work step cannot be made still reopens
  it, once, and the item says why it stays in its step; before, it stayed finished and each message rebuilt its
  worktree again. The agent the message starts is no longer told the choice that took the item into its final step.
- What a program prints when Workroom asks it something (its version, whether it is signed in) is no longer lost
  when it is not UTF-8 or is cut at 64 KiB in the middle of a character.
- A named agent on an account (an ACP program of its own, say) can be saved with a thinking level that account's
  program offers; it was checked against the kind's own login only, and refused.
- "Before you start" tells accounts apart by their ids: two accounts with the same label are each said (with their
  ids), and one whose label is the new-work account's is no longer left out, its billing to an API key included.
- `workroom doctor` says no sign-in is needed only when new work runs as an account on a model server or with an
  API key everywhere it is made: a default that is not offered, or a project that runs its own agent, no longer
  passes the check while every turn there would fail to sign in.
- `workroom setup` lists as choices for new work only the accounts `agent.kinds` offers, and names the others as
  to be offered first: `workroom config set agent.default` refuses those.
- New work nobody chose an agent for (a webhook's, a schedule's or another item's item, a quick chat) is refused,
  and says why, while `agent.default` names an agent that is not offered for its project now (its program is gone,
  or the project's own `agent.kinds` leaves it out), instead of running as the project's own login, which may be
  a paid sign-in. A project with its own `agent.kind` runs that, whatever `agent.default` says.
- A word a setting does not take (an old `messages.reach` word written by hand, or set in WORKROOM_MESSAGES_REACH)
  no longer makes every save of any other setting fail, nor a restart from the page, nor keeps agents on the
  wider value from before when the file is read again: it reads as its narrowest (`off`, `wait`), and Settings
  and Accounts say so. It is still refused when that setting itself is saved.
- A removed account's models and modes are no longer offered from a report one of its tasks kept, nor put back by
  an answer of its program that came in after it was removed or changed.
- Workroom starts again when a project it knows holds an account's login folder (one added before that was
  refused): the account is not used, and the settings say why, until its login is moved or the account removed.
  Before, the start was refused, and nothing could be changed.
- Offering accounts on the Accounts page several at once no longer loses a switch: each reads agent.kinds where
  it writes it. With agent.kinds set by WORKROOM_AGENT_KINDS, offering an account or no longer offering it (on the
  page, or when adding one) is refused and says where the list is, instead of changing only the file and saying it
  was done.
- A team chat no longer waits forever for an agent whose answer cannot come: a turn whose retry after a lost sign-in
  cannot start, or that Workroom gave up, is said to have ended without an answer, and the next in line goes on. A
  turn stopped from the agent's own chat is no answer and asks no teammate. An agent whose own chat was discarded
  leaves the line (nothing is made for it), and a team chat waiting for an agent busy in its own chat goes on after
  a restart.
- A team chat message is refused when any @handle in it names nobody in the team chat, and the refusal names each
  one (`@writer and @nobdy` no longer goes to the writer alone). An @word that goes on as a path or a dotted name
  (`@types/node`, `@example.org`), or that is in `code`, is no handle and is sent as it is. `@qa-` names an agent
  whose id ends in a dash.
- A team chat's Stop that cannot be written to the record now stops nothing and says so, instead of clearing the
  room while the agent went on answering. A team chat that fails part way while it is made leaves nothing behind,
  whichever step failed, so trying again makes it once.
- Team chats on a wider screen: an open room takes the window's height under the page's head, so what was said scrolls
  on its own and the message box and Send stay at the bottom, in view, as on a phone; before, a room with more said
  than fitted pushed the box below the window on a laptop.
- The quiet status fills (the green, amber, red, blue and purple backgrounds of badges and notes) show again: the page
  used them by name, but the built style sheet had no rule for them, so they were drawn without a background.
- The workflow graph fits a changed set of steps in view even when the change lands while the graph's box is being
  measured, instead of leaving the new steps out of view until the next change.
- A browser that has chosen no organization works out where the work is once when the page opens: a turn that ends in
  another organization's project no longer switches the organization pages under you and closes a half-written new
  agent (or workflow, schedule or team chat).
- An item on a workflow of your own that the workflow flagged, or that asked you, and that you then merged or discarded
  by hand leaves Needs you and the count in the side column, as the board already showed.
- A page check that cannot start (the program does not say where it is, a first call is refused, the browser does not
  open) stops the program it started and removes its folder in /var/tmp, instead of leaving them behind.
- Settings: "Accounts to go on with at a usage limit" (`agent.fallback`) can be set on the page. Its default no longer
  shows as an item of the list that every Add saved with it (and the server refused), and a list of one account is
  kept, so the list can be written one name at a time; one alone moves nothing until a second is named.
- Adding an account while new work runs as one that cannot run a turn (no key yet, a server that does not answer, no
  sign-in for agents) starts with "Use it for new work" on, and says why in the words of the account's row, as setup
  does; a key or server account no longer counts as ready just because it has no sign-in.
- Accounts: a login that a project's own settings run is labelled so, and its "Offered for new tasks" switch shows
  whether `agent.kinds` names it, so switching it no longer answers "is not offered" and flips back; an ACP agent's
  login has no switch. `GET /api/accounts` adds `in_agent_kinds` and `offer_switch`.
- New workflow from an example: Make it pressed while your accounts are still being read waits for them, so the agents
  it adds run as the login the dialog picks instead of Claude Code's own; accounts that cannot be read are said, with
  Try again, instead of "No account is offered", and nothing is made until they are.
- The What's new window reads its list again each time it opens, so a tab left open across an update shows the new
  entries.
- An install updated from before the What's new list is told what is new even when it has made no item yet: a
  project, team chat, account, setting or organization of your own shows it is not a new install.
- The bell's notification of a message held for you says it is no longer held as soon as the message is let go or
  dropped elsewhere, instead of saying it waits for you until something else happens.
- A board card's panel offers no plain Start for a new item on a workflow of your own: as on the item's page, it offers
  "Run the agent here" (outside the workflow's steps) and says that a move to a step that starts its agent starts it.
- A board card's side panel follows the item itself: its step and whether something runs come from the item's own
  view, read again on each of its events and every few seconds while something runs, so it no longer shows a step
  and "running" the workflow has moved the item on from when the board's read lags.
- A board card can be dragged by its title with a mouse, and a long press on it on a phone picks it up instead of
  opening the link's menu.
- `GET /api/tasks/N` has `task.ended_in`, as the state's tasks do: the final step a task's workflow ended in, and
  whether there is work to finish.
- `cargo test` leaves no folders behind in the temp folder.

- A finished task asked something stays finished when its turn leaves only build output that commits leave out (a
  `__pycache__` a test run wrote); it no longer waits on you with nothing to merge.
- A project's folder can be typed from your home folder (`~/code/app`) in Add a project and in setup, as the folder
  list already took it. When two folders are checked one after the other, the answer for the last one is the one
  shown, however slowly the first comes back.
- The first-project check's command for taking committed build output out of git puts `--` before the folder, so a
  folder whose name starts with a dash is not read as an option.
- A second step or workflow with a long name gets an id of at most 40 characters, which the program takes, instead
  of one it refused on saving.
- Setup's first task follows the project's own rule on file edits, where it has one, as New task does.
- A model server that answers with an impossible chunk size no longer stops the reading of its model list.

- A schedule can be finished on the page: a schedule whose word no project of its organization carries offers to
  give the word to one of its projects (Schedules page), and a project's settings show and change its word under
  Schedules. Each schedule's row says where its items are made and whether that step starts on them, waits for you,
  or does nothing (so the item waits there). A schedule may name the step its items are made in (`step:`), whose
  `enter` list then runs; `POST /api/tasks` takes `"step"` too. A step that ends the work or that only the
  workflow's own moves lead to is refused. `GET /api/schedules` adds `lands` and `needs_project`.
- A budget in dollars for an account on a model server of your own is refused, on the page and over the API, since
  no cost is kept for its turns: count its turns or tokens. The form starts on turns for such an account and says why
  dollars cannot count it; `GET /api/budgets` adds `cannot`, per account.
- New workflow > Example: Build and review asks for the command that tests the work. Given one, the workflow gets a
  Checking step between the build and the review that runs it: the reviewer is shown its output, and a failure goes
  back to the builder with what it printed. Review & finish shows the last command a step of the workflow ran on the
  item under "How it was tested", and no longer says nothing tested the work when one did. The item's view adds
  `workflow.command`.
- A browser that has not chosen an organization opens the one of the project you worked on last, not an empty
  Default; Agents and Workflows say when other organizations have more, with a switch to each.
- A held message between agents tells you why in your words ("so this one is held for you: let it go or drop it"),
  not in the words sent to the agent.
- An account with a program of its own is signed in with that program: "Sign it in" names it, not the usual one.
- Accounts says when a limit resets as a date and time, not as raw ISO text.
- Turning schedules or webhooks on names them as what changed in "Before you start", and Settings says when such a
  switch is used (the next schedule due, the next webhook item, the next daily backup), not "the next turn".
- The new-agent form shows the file the agent will get as you type its name, and a field you move to is no longer
  hidden under the Cancel and Add agent buttons.
- Setup's settings card wraps the file's path after its slashes, not in the middle of a name.
- Setup marks the folder you picked for your first project and says "Added" once it is.
- A chat whose last turn you stopped shows "stopped", not "answered".
- A permission card counts how long it has waited while it is shown, and marks every line of an edit's old and new
  text.
- An item its workflow stopped on says why it waits in its step and to run the step again or move it, not "Move it to
  a step".
- A note at the bottom of the page goes after 4 seconds, a refusal after 15, and both go when you move to another
  page; they no longer stay for minutes and follow you.
- New task says how a choice reaches its model: a model server of your own is "on your model server, with no
  sign-in", an account with a key "with an API key you stored".
- A task is named after what it runs as: a turn on a model server of your own is "Qwen 4 on this machine", not
  "Claude", in the conversation, the reply box, the permission cards and the record; "Before you start" and the
  usage-limit note name an account by its label, not its id; a turn that waits for its model server to answer says so.
- The words on a workflow graph's arrows no longer lie over one another: each is put at the first place along its own
  arrow, from the middle out, where it covers no other word and no box, and arrows back to an earlier step each run a
  little further out than the one before instead of along one line.
- Adding a model-server account (or changing its server or model) asks the server's `/v1/models` whether it lists the
  model typed. When it does not, the account is saved with a warning that names the models the server offers, and its
  row on Accounts says "Model not listed". Until now only the answer's status was read, and a mistyped model name
  was found at the first turn.
- An agent program that cannot start shows a short reason on Agents ("Hermes Agent could not start: a file it needs is
  missing"), with what it printed folded away under "What it printed" and the home folder written as `~`. It showed the
  program's raw first line of errors, home path and all. `GET /api/agent-programs` and `GET /api/accounts` have
  `version_output` beside `version_error`.
- Review & finish shows the base branch where it is now, which is where a finish merges the work, and the commit the
  task started from when the branch has moved on since (`→ main @ 6f50652, where it is now (the task started from
  2af0499)`). It showed only the commit the task started from. `GET /api/tasks/N/diff` has `base_tip` for an open
  task.
- A merged task's worktree is removed even when a test run left build output in it (`__pycache__`, `.pytest_cache`,
  `node_modules` and the other folders a task's commits leave out). Until now such a folder kept the worktree, with
  "files in it are not committed". Anything else not committed still keeps it, and the task says why.
- A follow-up to a merged or discarded task of a workflow of your own takes it out of its final step, back to the step
  where its work is done (the final step's `reopen` word, else the last step it was in whose agent changes the work,
  else the first such step), so the steps after it run on the new change. The move is in the record as `task.move`
  with `"by": "reopen"`.
- The commits of a merged task that a follow-up reopened are named after that follow-up, not the task's old title.
- Contributors: a task's states are one type, `TaskState` (`crates/workroom/src/task_state.rs`: `as_str`, `parse`,
  `closed`, `step`), in place of the words written out in a dozen files; `workflows::builtin_step` is gone
  (`TaskState::step`), and the database's move of tasks from before workflows is tested against it for every state.
  The page names the states once (`TASK_STATES` in `lib/words.ts`, held to the type by a test), and its tab
  notifications read the ready state from there. Stored and sent values do not change.
- The page says every entry of the record in words, from the server's list of actions (`GET /api/record/actions`)
  where it has no sentence of its own: about 70 actions it showed as their bare names until now (budgets, hooks,
  schedules, workflows, team chats, queued messages, account keys, accounts, tools and more) read as sentences on the
  Record page, a task's Record tab, the Overview's "What just happened", and the record list of a task's review, which
  showed bare names only.
- The record's actions are one list, `crates/workroom/src/record_actions.rs`: each action's name, its words, and
  who writes it. It is printed in the new [docs/record.md](docs/record.md) and served at `GET /api/record/actions`
  (new). A test fails when the program writes an action that is not in the list, when the list has one that nothing
  writes (unless kept for the entries of earlier versions), or when a document names one that is not there; a debug
  build also stops on an unlisted action at the moment it is written.
- API change: `GET /api/agent-programs` gives `kinds`, and the `kinds` of `GET /api/accounts` (which had `kind`, `name`
  and `login_dir_variable`) carry the same facts of each kind from `AgentKind` alone: `ways` an account of it reaches
  its model (`signin`, `key`, `server`), `movable_login`, its usual `login_dir`, `needs_model_server` and its usual
  `program`. The Accounts page reads them for which programs take a sign-in, a login folder or a model server, in
  place of lists of its own; its Program menu now lists them in Workroom's order (Claude Code, Antigravity CLI,
  Copilot CLI, then any ACP agent). Contributors: `AgentKind::ways`, `takes` and `movable_login`, and a test that the
  account table of docs/agents.md names the same kinds.
- The Agents page and Accounts work out each kind's own login once (`agents_page::kind_logins`, `probe`): the same
  program, sign-in file and sign-in question, in the same words. On the Agents page a program's sign-in file is now
  its own login's, not that of an account that happens to run it, and "the settings give agents no sign-in" is said
  of the login every project runs, as Accounts says it; Accounts finds an account's program as the Agents page does
  (`agent.program` for its kind before the one on PATH).
- API change: `GET /api/agents` (and an organization's agents) names the words each choice of a named agent may take,
  `messages` and `efforts` beside `modes`, and the Agents page builds its menus from them instead of lists of its own.
  Saving a named agent now checks its `effort`, which Workroom took as any text until now: one of `low`, `medium`,
  `high`, `xhigh`, `max`, a level its program has said it offers, or the level its file already names; another is
  refused with 400. A file is still read with whatever level it names.
- API change: every list of checks gives each check as one item, `{"name", "status", "words", "fix"}`, with `status`
  `pass`, `warn` or `fail` and `fix` only when there is something to do. `GET /api/doctor`, `workroom doctor --json`
  and `POST /api/projects/check` gave `{"name", "level", "said", "fix"}` with `level` `ok`, `warn` or `fail`; they now
  give the new item, and the list also has its worst `status` beside `ok`. `GET /api/health` keeps the IETF draft's
  shape (its `observedValue`, `observedUnit`, `time`, and `output` where it is not `pass`), and each of its checks now
  also carries the same `name`, `words` and `fix`, `words` on a passing check too. `GET /api/record/verify` adds
  `check`, the record's check in the same words as the health answer's `record:intact`. The terminal output of
  `workroom doctor` is unchanged.
- A team chat shows what an agent waits on you for (a request to use a tool, or a question) with the same answers as
  its own chat, and says the agent waits for you, not that it is answering. The room also follows a new request as it
  comes: it listened for an event name Workroom does not send.
- On a phone, an open team chat fills the screen above the tab bar as a task does: what was said scrolls on its own and
  the message box is docked under it. Until now the box sat under the tab bar, out of reach.
- Overview's Running now: a row no longer puts the title in a column 30 pixels wide, which cut it to its first letter
  and wrapped the project and agent one word a line on a phone. Each part keeps one line and ends in … when long.
- In the workflow graph, a step removed in the Text tab leaves the address, and a workflow too long to show whole at
  a readable size is shown from its start, not from its middle with the start out of sight.
- A workflow built in the graph editor runs as drawn: an agent or a prompt picked for a step with no actions also
  writes `on: enter: [start_agent]` and `turn_end: [use_outcome]`, shown as two switches in the step's panel that
  turn either off. Until now such a step was saved with no `on:` and started nothing, with no word. Save asks before
  it writes a step whose agent nothing starts.
- In the workflow graph, a new step takes its id from the name you give it (Planning is `planning`, not `new-step`)
  until the workflow is saved; a saved step keeps its id when it is renamed.
- An item waiting in a step that starts no agent says why (the step names an agent its workflow does not start, or
  the step starts nothing), instead of telling you to move it to the step it is in; Start offers only a step that
  starts its agent.
- A workflow step that is not final, names an agent or a prompt and has no `start_agent` in any list is a warning of
  its file: an item that comes into it waits there until you write to it. An item's view says, for its step and each
  step, whether it starts its agent when an item comes in (`starts`).
- The page reads again what it shows when an event does not come (the next one skips a number), as it does after a lost
  connection; and an event the task's conversation cannot show leaves the rest of it as it is.
- The live stream no longer loses events while several turns run at once. An event could be sent after a later one,
  and the stream dropped it as already sent, so an open task page could miss its agent's steps or a request until it
  was read again.
- An agent that starts by planning (Claude Code's plan mode) can write its plan again: the wall lets its file tools
  write `plans/NAME.md` in the session's settings folder, and still nothing else there. Until now the plan was refused
  ("1 failed") and the request to start work came with no plan.
- The request to start work on a plan shows the plan: "wants to start work on this plan", drawn as Markdown, with Start
  work and Keep planning, in place of "asks to use ExitPlanMode {}" with Allow, Always and Deny. Needs you, the bell
  and the record say it the same way. No rule or "always allow" answers it, and the plan file's write counts as
  planning, not as a changed file.
- Start work on a plan takes the task out of plan mode (to "asks before edits"), as the agent program leaves its own:
  until now every change the agent then tried in that turn was refused, because the task was still in plan mode.
- A board card's panel offers the choices of a step that waits for you as buttons, starts its move picker at the
  step the item is in (it showed the first other step, so a Move went there), and offers Finish, asked first, once
  the item's workflow has ended in a `done` step. A merged item's panel says "Merged into BRANCH" instead of a second
  "Done" beside its step.
- Finish asks first, wherever it is offered, naming the branch, the commit, the base branch and how many commits and
  files it brings (`GET /api/tasks/N/diff` has `commits`). An item whose workflow ended in a `done` step with work
  not merged reads "done: finish to merge" in its head and the task list, is listed in Needs you as done in its
  workflow with Finish beside it, and its workflow bar offers Finish; it no longer reads "ready for you" as before
  the person's choice.
- The bell: an item its workflow brings to a `done` step is told as "done in its workflow" with Finish left to do,
  and a "ready for you" notification says afterwards when its item was merged or discarded, or that Finish is left
  (`GET /api/notices` has `now` and `into`; `GET /api/state` has each item's `ended_in`).
- Adding a project says when build output (`__pycache__`, `node_modules` and the like) is committed already, and how to
  take it out of git (`git rm -r --cached FOLDER` and a `.gitignore` line); the check no longer promises that a task
  leaves such output out of its commits, which is true only while nothing in the folder is committed.
- Finish refused because the project folder has edits in no commit to files the merge would change now says which
  files, and what to do (`git restore --staged --worktree -- FILES` there, or commit them), in place of git's own
  words. It is still refused (409), before anything is tried.
- `workroom doctor` and setup's checks: with no sign-in found, the fix says that an account with no sign-in (a model
  server of your own or an API key) will do as well as signing in, and it is no warning once new work runs as one.
- Settings: the row for `agent.kind` is called "Default login's program" and, when new work runs as another account,
  says so.
- A note at the foot of the page goes after its time also when it came in under a pointer at rest; a note that says
  something is under way (a start, a check) goes when it is over or when you open another page. "Update from main"
  says it is done when it is.
- Setup's last step, "Start the task", starts the task it makes, as what new work runs as; until now it only made it.
- An account that fixes its model (a model server, or a key that names one) offers that model alone, with no prices, in
  New task's model menu and the reply box's, in place of Claude Code's own list; a model a program lists twice is offered
  once.
- Where agents reach is said from the account they run as: setup's network step, Settings' Network section, "Before
  you start", `workroom setup` and a task's side panel name a model server's own address for an account on one, in place
  of the default login's network list. With new work on another account (`agent.default`), "Before you start" says that
  account first; it asks nothing again, since no agent reaches more.
- Setup's side panel shows the settings file as it is while the add-account dialog is open, and a number as the file
  writes it (`port = 7480`, not `port = "7480"`).
- The page's setup has an account step, "Your accounts", after the machine's checks: it lists the logins, API keys and
  model servers agents can run as, says whether each can run a turn now, adds one with the Accounts page's own form, and
  picks what new work runs as (offering the account first when it is not offered). `workroom setup` says what new work
  runs as and lists the accounts of the file.
- Contributors: the account form and the key form are in `web-app/src/pages/account-dialog.tsx`, and "Use for new
  work" is `runNewWorkAs` in `lib/accounts.ts`, for Accounts and setup alike.
- API: one rule for refusals, written in docs/architecture.md ("The HTTP API's answers"). Every refusal is
  `{"error": WORDS}`; a thing the path names that is not there is 404 and said one way, `there is no task 5` (before:
  `no such entry in tasks: 5`), `there is no organization "news"`; a thing the body names that is not there is 400.
  Changed: an id in the path that is not a number is 400 (was 404, `not an id: "nine"`); `POST /api/tasks` with a
  `project_id` that is not there, a hook's or a budget allowance's `project_id` or `item`, the organization or
  workflow given to a project, and `POST /api/orgs/ORG/prompts/remove` with a `path` that is not there are 400 (were
  404); the account given to a workflow example says `there is no account "x"` as everywhere else. Whether an
  organization is missing (404) or cannot be used (409) is no longer told from the words of its error. Every change
  (a POST) answers `ok: true` beside what it changed: the settings requests (`POST /api/settings`,
  `POST /api/projects/N/settings`, `POST /api/accounts/ID/offer`), sign-in, setup and sign-out among them, which did
  not before. A named agent's id is still made from its name with `-2` when taken; every other id that is taken is
  409.
- API: a project's organization, workflow and intake word are keys of `POST /api/projects/N/settings`, which takes
  `{"key", "value"}` or `{"key", "unset": true}` as for every project setting: `POST /api/projects/N/org` `{"org"}` is
  now `{"key": "org", "value": ...}`, and `POST /api/projects/N/workflow` `{"workflow"}` is now
  `{"key": "workflow", "value": ...}` (or `"unset": true` for the organization's default). Both old routes are gone;
  this reverses the earlier choice of a route of their own for each, which wrote the same table of the settings file.
  `intake` had no request at all and is new; its change is recorded as `project.intake`, the others keep
  `project.org` and `project.workflow`. `GET /api/projects/N/settings` gives `intake` beside `org` and `workflow`.
  `POST /api/settings` and the project's request read their body with one function, so both refuse a wrong body
  with the same words.
- API: named agents are read and written only under their organization, `/api/orgs/ORG/agents...` (`default` for the
  built-in one). The alias `/api/agents`, `/api/agents/ID` and `/api/agents/ID/remove` is gone, and
  `GET /api/agents?project=N` is now `GET /api/projects/N/agents`. This reverses the earlier choice of a short path
  for the built-in organization: no other resource of an organization had one, and the page had to choose between
  the two.
- Contributors: the engine takes its locks through `engine::lock` everywhere, and the turn's clock is the record's.
- Contributors: the ids of accounts, tools, named agents, organizations, workflows, hooks and budgets are checked by
  one function, `agent::slug::slug_ok`, with each kind's rule as before.
- `workroom doctor` reads at most 64 KiB of what each program it asks prints, as the Agents page does; and neither
  leaves a program that prints more waiting until its time runs out.
- Contributors: hashes and random marks are written in hexadecimal by `ledger::hex` (`hex`, `sha256_hex`) and
  `password::random_hex`, in place of a dozen hand-written loops. <!-- leak-gate: allow a function name in prose, no key -->
- Contributors: `workroom config account ID key` and the Accounts page set and remove a key through the same two
  functions (`keys_cli::set_recorded`, `keys_cli::remove_recorded`).
- Removing a named agent is written to the record before its file goes, as every other removal is: when the record
  cannot take it, nothing is removed. A change the record could not take is put back whole. Record format: the
  `file` of `named_agent.add`, `.change` and `.remove` entries is now the file's place in the settings folder
  (`agents/NAME.md`, `orgs/ORG/agents/NAME.md`), as for organizations and workflows, not an absolute path.
- Contributors: the page's changes to the settings file (settings, a project's settings, budgets, MCP tools, accounts,
  hooks, a project's organization and workflow) are saved, recorded and taken back by one function,
  `Engine::save_settings`.
- `workroom setup` and `workroom consent` take an empty `HOME` for no home folder, as `workroom start` does, so they
  work out the same "Before you start" as the page. Until now they could accept a text the page then refused.
  Every command now gives the same words when no data folder can be found.
- The sandbox's settings file (`wall/managed-settings.json`) is made readable by its owner alone from the moment it is
  written, not after; every file Workroom writes whole now goes through one function, and every private folder through
  another.
- The README's table of settings has all 22 and says which a project may set (`agent.kind` too); it is made from the
  program's own table, and a test fails when the two differ. docs/first-run.md points to it.
- Settings reads each setting's section, label, help and choices from the server instead of a copy of its own, so
  `agent.quiet_minutes` has a label and help of its own ("Quiet turns end after"), and the kinds of agent are named as
  everywhere else (Antigravity CLI, GitHub Copilot CLI).
- Every setting is one row of one table (`SETTINGS` in `settings.rs`): its key, variable, default, the kind of value,
  what it touches and its words on the page. `check_all` checks every setting with words or a number to choose from
  it, the accessors read their defaults from it, and `GET /api/settings` gives each setting's section, label, help,
  default and its choices' labels.
- `workroom config` and the Settings page say where the data folder is by default as Workroom looks for it:
  `$XDG_DATA_HOME/workroom`, else `~/.local/share/workroom`.
- `messages.reach` takes only `project`, `family` or `off`: `workroom config set` and the Settings page refuse another
  word, as they do for the other settings with words to choose. Until now such a word was saved, and read as `off`.
- docs/first-run.md shows what `workroom doctor` and `workroom setup` print now. It named a `--fix-text` flag that
  does not exist.
- The page checks share their helpers for the kit's menus and dialogs, for waiting and for a page that fits the
  window (kitpage.mjs), instead of a copy in each file.
- `make test-page` makes its throwaway repositories as the flow check does, without the git settings of whoever runs
  it (signing, hooks, a template), which could stop it. page.mjs and phone.mjs start Workroom as the kit pages'
  checks do (`bootWorkroom` in kitpage.mjs), and phone.mjs looks for a browser in the same order as the others.
- The flow check's parts wait with one helper, `flowlib.until`, which fails naming what it waited for, in place of
  a dozen loops of their own. Some of those went on with their last answer when the time was up, so the check after
  them failed far from the cause, or not at all.
- The flow check reads the record of a task whole (`Workroom.entries`, `Workroom.acted`, `record_of`). Most of its
  reads asked for the API's default, the newest 500 entries, so an older entry a check looked for could be missed
  without a word.
- Restart Workroom, refused while an agent or a check is at work, names those tasks by their titles ("an agent is
  working in “Fix the login”"). It named them by numbers such as T3, which the page no longer shows.
- Workroom's unit tests write a program they then run through a child process, as the sandbox's tests do. Written
  and made runnable by the test itself, the file could still be open in a process another test was starting at that
  moment, and running it failed now and then with "Text file busy".
- The setup steps no longer add a network place that is already on the list, as Settings already did not.
- The Overview, Tasks and Projects views say they are empty with the same card as the other pages: an icon, "No tasks
  yet" or "No project yet", a line of what one is, and the one button.
- "Before you start" asking again reads the same on Settings, a project's settings, Accounts and Tools: "What agents
  may do has changed, so “Before you start” asks you again before the next agent starts.", with "Read it now"; the
  banner shown before it was ever read says "Read it now" too.
- An account's state reads the same on Accounts, on an agent's card and panel, and in New workflow's choice of what
  an example's agents run as: "Signed in", "Not signed in", "Sign-in not known" (Accounts said "Can't tell"),
  "Key set ··1234", "Key not usable", "No key yet" (Agents said "No key"), the model server's answer, "Not installed"
  (Accounts said "Program not found"), "Resting until …". An agent's card said "Ready" for any of the good ones.
- A rest that ends on another day says the day ("resting until Fri, Dec 18 9:00 AM") on an item, its details and the
  lists, as Accounts and Agents already did. A cost is written as Usage writes it ($0.12; four decimals under ten
  cents). An agent's budget lines on Agents read like Usage's ("$5.00 a day for organization Newsroom"), and Add a
  project says when a folder was last worked on as Triggers says times ("3 h 20 min ago").
- A held item's Details say "waits to be let in", as its head does, not "not started". The state pills of Accounts,
  Agents, Usage and budgets, Tools, Triggers and an item's messages are drawn alike, in the theme's status colours.
- Every copy button (a sign-in or install command, a webhook's address or key) says "Copied the …" in a toast, and
  says so when the browser refuses to copy; on Agents a refusal was silent.
- The dialogs for a new organization, a new team chat, a new workflow, using a workflow for a project and a step's
  prompt are drawn like the Accounts and Tools dialogs: the same field labels, the same Cancel, and a refusal said
  inside the dialog as well as in a toast. A missing name reads "Give it a name first." everywhere.
- An agent added, changed or removed on Agents shows at once in a workflow step's choice of agent and on the board,
  with no reload: the page read the built-in organization's agents under two names and refreshed only one of them.
- `agent.default` says what new work runs as when nobody chooses: a task, a quick chat, a webhook's, a schedule's or
  another item's new item, a new named agent, an example workflow's agents. Until now every one of them ran as the
  program's own login, a paid plan on most machines, even after a model server of your own was added. The Accounts
  page marks it and has "Use for new work"; adding an account offers "Use it for new work", on when what runs now
  cannot (no sign-in, or `agent.login_file = none`). A carried chat keeps the agent it ran as.
- With `agent.login_file = none` the Accounts and Agents pages no longer call the program's own login signed in.
- The item's side panel says which account a message goes to ("Messages go to the item's agent, as Claude Code"),
  since a step with no agent gives the turn to the item's own, which can be another account than the step that ran.
- "Before you start" follows a change made anywhere (an account added, a setting, the terminal): the banner shows at
  the page's next reading of the state, with no reload. Moving an item to a step that starts its agent is refused,
  with the dialog, while it waits to be read, instead of moving and leaving the item flagged. An item its workflow
  flagged, or one waiting on the person, is in Needs you even before its first turn.
- A turn cut by its account's usage limit shows "resting until HH:MM" on the item, its panel and the lists, not
  "turn failed" with a retry; it is not in Needs you, as Workroom starts it again by itself.
- "Always allow" no longer offers a program that runs any code (python3, node, bash, npx ...) alone: it offers what it
  runs (`python3 -m unittest`, `bash scripts/ci.sh`), nothing for code given on the line (`python3 -c ...`), and such
  a program's name alone is refused as a prefix. This reverses offering the bare program, which let every script
  through.
- New task: picking a named agent shows the account it runs as in the Agent menu, with that account's models.

- The Cockpit is called the Overview, everywhere on the page: the left column, the phone's tab bar, the jump box,
  a task's way back and the last setup step. Its address is `#overview`; a kept `#cockpit` link still opens it. Its
  Overview/Board switch reads Summary/Board.
- Workroom backs up its own data once a day, soon after a start when no backup is a day old: its database (a
  consistent copy, `VACUUM INTO`), the record (taken at the same moment) and the settings folder (not keys, each of
  which stays in one file only),
  into `backups/YYYYMMDD-HHMMSS` of the data folder, readable by you only. The newest 7 are kept; `backup.keep` says
  how many, and `0` turns them off. A backup is a data folder of its own, so `workroom record verify --home` checks it.
  It is on the same disk: copy the folder elsewhere to guard against losing the disk. `GET /api/health` warns
  (`backup:recent`) when the newest backup is more than two days old.
- `GET /api/health`: whether Workroom can go on with its work (database, record, free space, the clock thread,
  "Before you start"), as `pass`, `warn` or `fail` with each check, and HTTP 503 on `fail`, for a deploy script or a
  monitor on the machine. It is answered to the same callers as the rest of the API.
- A merged task no longer keeps its worktree and branch on disk. At the merge the worktree is removed, with whatever
  build output the agent made in it, and the branch is deleted when the base branch holds its last commit; a
  worktree with something in it that is not committed stays, and the task says why. Tasks merged before are cleared
  the same way after the next start, and once a day (`workroom.tidy` in the record). The merged change is still
  shown, read in the project folder, and a message to the task makes its worktree and branch again, as before.
- The raw lines that went to and came from agents' programs (the `frames` table, read by nothing in Workroom) are
  kept for 30 days, then forgotten by the same daily look; the database no longer grows with every turn forever.
  What each turn said, its events, stays.
- The page's record check, every 20 seconds, works out only the entries added since the last check that found the
  record intact, when every earlier byte and anchor is unchanged; otherwise it checks everything, as before. Its answer
  is the same either way. At 100,000 entries a check took about a second and held writes back meanwhile.
- `agent.fallback` lists accounts in order. An item whose account reaches its usage limit goes on at once with the
  next account of the list that does not rest, in a new conversation in the same work, and the record and the item
  say so. Off by default, when an item waits for its account's reset. This reverses "Workroom never moves work
  between accounts" for that one case, which you set up.
- Workflows and Agents: a workflow made or removed, or an agent saved or removed, after you went to another page
  while it was being done, no longer takes you back to it, nor writes over the address you went to.
- A link to a workflow or agent of another organization keeps it open when the organization this browser had chosen
  was removed since. The page took the built-in one being shown, once the organizations were read, for a choice in
  the left column, and went back to the list.
- An item's step links to its workflow in the organization the item was made in. It linked to the one its project is
  in now, so after the project moved the link opened another organization's workflow, or none.
- Workflows: Copy keeps the copied workflow's schedules as comments, and its dialog says so. Every workflow file's
  schedules fire, so a copy that kept them made each scheduled item twice.
- Workflows: Save is over the version your change was made from. When someone else saved the file while you were
  changing it, and the page had read their version, Save wrote over theirs; it is now refused, as the prompt
  editor's is.
- Workflows: New workflow no longer writes `default.yaml` when the name is Default (it becomes `default-2.yaml`, and
  the dialog says why). That file is what every project naming no workflow gets, so making it from the dialog
  switched all of them without a word.
- Workflows: removing a step that another step's only `turn_end` (or other trigger) action moved to takes the
  trigger away with the action, and `on:` when nothing is left under it. The trigger was left empty, which the
  program refuses, so the workflow could not be saved.
- Workflows: a value set from the graph on a line that had no value but a comment (`name:   # later`) is kept
  apart from the comment. It was written against it (`Checking# later`), which reads as one value.
- Workflows: renaming an outcome in a step's panel takes the words the program takes: a lower-case letter, then
  lower-case letters, digits and dashes, 40 at most. It took `_` and any length, and the file was then refused.
- Workflows: a check of the text that comes back after a later change is dropped. It put back the steps as they
  were before that change, so a step you had just added left the graph, and the next one added could take the same
  id and be refused on Save.
- Usage and budgets: the grouping by model is called "by last model" on the page and in `workroom usage --by model`,
  which says under its table what it is. Each turn is counted whole under the model of its last answer; a turn whose
  answers used more than one model is not split between them, as the label "by model" had let one think.
- Usage and budgets: the days of the page are counted in the browser's time zone, by the server too. The page drew
  its days from the browser's calendar while the server counted the machine's, so "today" and each day's bar could
  hold another day's turns. `GET /api/usage` takes `tz=ZONE` for this; without it, the machine's zone as before.
- Usage and budgets: "Allow more turns" on a budget of each item asks which item, and sends nothing until one is
  chosen; a budget of each item that has counted no item yet does not offer it. It had sent item 0, which the server
  refused.
- Usage and budgets: when turns ran but their programs reported no cost or tokens above 0, the days say so and how
  many turns ran. They said "No usage yet", as if no agent had run.
- Tools: an edit sends only what you changed, and arguments are kept as you typed them, one per line, empty lines and
  spaces included. Every edit had sent the arguments and variables back from the form, which dropped an empty
  argument and trimmed spaces, so changing only a tool's program changed its arguments too.
- Agents: an agent opened from another organization's address while one of the same id was open shows its own
  values. The panel kept the first one's draft, and Save wrote it into the other organization's agent. A new
  agent's draft now closes when you pick another organization in the side column.
- Agents: a new agent opened before the page has heard from this machine's agent programs now takes the machine's
  default program once they answer, unless you chose one. It stayed on Claude Code, and was added as such.
- Schedules and webhooks: editing a webhook whose project is gone or in another organization leaves its project to
  choose, and says why. It showed the first project of the organization instead, and Save moved the hook there
  without a word.
- Schedules and webhooks: a webhook with no key whose project is gone or in another organization now says so on its
  row. It said only "No key yet", which hid the problem a key would not mend.
- A message held or waiting for an item that has already ended (it ended while Workroom was stopped, or under an
  earlier version that left its messages open) is closed as dropped, with why, at the next start. It stayed in
  Needs you and in the counts, where Release was refused.
- Open its messages (a held message in Needs you) opens only that item on its Messages tab. Every item opened after
  it opened there too, and a quick chat, which has no Messages tab, showed an empty page.
- A note in the strip at the bottom goes by itself again after the strip was closed with its × button. Where the
  browser sent no word that focus had left the hidden strip, every later note stayed until it was closed by hand.
- Escape closes a dialog again while focus is in the left column (on its + button, say). The page took the
  left column's own parts for an open menu, which keeps its Escape, and the dialog stayed.
- Finish (`POST /api/tasks/N/merge`) now needs `head`, the commit you looked at, and answers 400 naming it when
  it is left out. Without it, whatever the branch held at that moment was merged, which may not be the change you
  read. The page always sends it.
- What's new: a window that lists the changes you will notice, newest first, where things you knew have moved, and a
  way to open each. After an update, one notification behind the bell tells what is new since the last start; the
  window also opens from the ··· menu beside Settings. A new install is told nothing. API `GET /api/news`
  (docs/notices.md).
- Notifications: a bell above Settings (and in a phone's top bar) lists what happened, newest first, with a count of
  what is unread: an item ready for you, an ask, a failed turn, a held message, a budget warning, an item a schedule
  or webhook made, a team chat's round. Each opens what it tells of and stays until you clear it; what you have open
  counts as read. API `/api/notices` (docs/notices.md).
- Team chats: talk with two to six agents of an organization in one conversation. A message goes to the agents it
  @mentions, or to all of them in turn; each answers in a quick chat of its own, told what was said since it last
  spoke, and can ask a teammate by @mentioning it. A round ends when nobody else was asked, when you press Stop,
  or after 12 answers. On the page under Team chats in the left column; API `/api/rooms` (docs/team-chats.md).
- "Before you start" names the folders of Hermes Agent's install that a Hermes account shows to its agent, and asks
  again when they change (after `hermes update` made another environment, say). It named only the launcher.
- A settings file with an account named `hermes` of another kind is read again. Since Workroom knew Hermes Agent, the
  whole file was refused, saying `hermes` was Hermes Agent's own default login, which it does not have.
- Hermes Agent's install folders are checked for key files, and its Python for being there, before every turn. They
  were checked only when the settings were read, so a `.env` written into a shown folder later was shown to every
  turn after it.
- Hermes Agent's install folders are now looked through whole for a `.env` or an `auth.json` before they are shown
  to the agent (down to 40 folders and through 300,000 entries; a folder past that is refused). Only the top of
  each folder was looked at, while the whole folder was shown.
- A Hermes Agent install that cannot be used (gone, half updated, or with a key file among its folders) now leaves
  out its account alone, with why. It had refused the whole settings, so no agent's settings could be read.
- An agent that a step puts on an item at its first start by hand is no longer told that another agent worked on
  the item before it, and an agent that takes an item over is no longer given the item's prompt twice when the
  message is that prompt.
- A message that a budget or a resting account refuses no longer puts the step's agent on the item. That agent had
  been put on it, its conversation cleared and "takes this turn" said before the refusal, so the turn that did start
  later was not told what it took over. The switch is now made good only when the turn starts; a retry after a lost
  sign-in that starts a new conversation is told again. A waiting message you took back meanwhile changes nothing,
  and a turn cut by its account's limit is given up only once the turn that takes over from it is there.
- A waiting message whose turn could not be started (its thread could not be made) is given back to you, as other
  failed starts give it back. It was lost.
- A waiting message you edit just as it is picked to go now goes with your edit. It had gone with the words it had
  before, while the edit was answered as made and written to the record.
- A turn's start is now written to the database in one transaction. A failure part-way through had left the session
  running with no turn behind it, so every later message to the item was refused as if a turn ran.
- A card on the board opens beside the board instead of leaving it: its step, its agent, what the agent said last and
  what happened to it, a box to message the agent (while it works the message waits, and Send now gives it to the
  running agent), and a move to another step with a note. The note is told to the next agent the workflow starts on
  the item, once, as the person's words (API: `"message"` on `POST /api/tasks/N/move`). Ctrl or Cmd and click, or
  Open the item, still opens the whole item. The board's project, workflow and open card are in its address.
- A turn you allowed past a budget's stop is given back when the turn's program never starts (its sandbox refused
  it), with `budget.return` in the record and a note on the item. Such a turn was not counted by the budget, but it
  used up the allowed turn.
- That note is no longer lost when the turn after the one with the files put back never started (its sandbox
  refused the program): it is given at the next turn that runs.
- A turn you allowed past a budget's stop is given back when the turn's program never starts (its sandbox refused
  it), with `budget.return` in the record and a note on the item. Such a turn was not counted by the budget, but it
  used up the allowed turn.
- The note that tells an agent which files of its last turn were put back for holding something shaped like a
  sign-in token is no longer lost when the turn after that one never started (its sandbox refused the program): it
  is given at the next turn that runs.
- An agent whose turn you stopped is told at its next turn which files were put back for holding something shaped
  like a sign-in token, as it is after a turn that failed for it. It was told only after a failed turn, and went on
  as if its change to those files were there.
- The change a step shows its agent (`show: [diff]`) is now in a block that nothing in the change can end: its fence
  is longer than any run of backticks in the diff, and ends on a line of its own. A diff of a file with its own
  fenced blocks had ended the block early, so the rest of it read as the prompt's own text.
- A turn after a commit you made by hand in an item's worktree now gets a new sandbox with that commit in it. It had
  gone on in the sandbox of the agent's last turn, which did not have the commit, while the turn was said to start
  on it, so an outcome was followed for work the agent never saw.
- A turn that only reads the work (`access: read`) and was cut off by a stop of Workroom no longer has anything
  brought back and committed at the next start. Before, the start's recovery copied out its work copy and committed
  whatever was uncommitted in the worktree, in the agent's name.
- Messages: when a workflow's step puts an agent that is not messaged (`send` or `off`) on an item, the messages
  waiting for it are kept for the next agent there that is, instead of given to that agent; and an agent whose file
  says `off` is told so, not that messages are off on this machine.
- Agents: `POST /api/agents/ID` with `"messages": null` keeps the agent's word, as leaving the key out does; it
  had widened an agent whose file said `off` to `both`. A value that is not a word is refused.
- Messages: a message that asks for an answer from an agent whose file says `messages: receive` is refused: that
  agent sends nothing, so it was started on a question it could not answer. `list_peers` says which agents can
  answer (`answers`).
- Messages: an agent that answers a waiting call is no longer told its answer "is given it now" before anything
  was given; and the other messages waiting for the asking agent still go into its turn.
- Messages: an answer to a `send_message` call that its program had given up on (its own time ran out, or you
  stopped the tool call) is no longer lost in that call; it goes into the agent's turn, or starts its next one.
- Messages: a `send_message` call that waits for an answer no longer gives up at once on an agent that has just ended
  a turn and is about to start on the question; it waits up to 3 seconds from when that agent went idle.
- Messages: two agents that ask each other with `wait_seconds` at the same moment, or three or more that ask round
  in a ring, no longer all wait to the end of their waits; the call that would close the ring comes back at once.
- Messages: two `send_message` calls of one agent that wait for answers side by side no longer undo each other; the
  first to end left the other's answer to go into the turn instead of to its call.
- An item's conversation keeps showing a stop of its workflow as failed after you write to the item: your message made
  the group's line plain again although the workflow had not gone on.
- An item's workflow bar no longer offers its step's outcomes while its agent works on a message you sent: choosing
  one was always refused then.
- Workflows page: "Write it" for a prompt a saved workflow names whose file is gone writes the file again; it said
  there was a prompt of that name already.
- Workflows page: saving a step's prompt is refused when someone else saved the file after you opened it, instead of
  writing over their change; a file that could not be read shows why, with Try again, and is not saved over.
- A workflow example that fails part way (a prompt that cannot be written, a name taken meanwhile) takes back the
  agents and prompt files it had written, instead of leaving them in the organization. The record has both.
- Starting a workflow from an example no longer leaves some of its files behind when one of yours is in the way: an
  agent of the same name that cannot be used, or a prompt of the same name that is a folder or a link out of the
  organization's folder, is refused before anything is written, and the answer says which.
- A workflow made from an example keeps the name you give it as written: "Ship #2" was saved as "Ship", and "Fix:
  crash", "2025" or "true" were refused. A name with a line break is refused.
- An item that came in by a webhook and waits to be let in can no longer be run with "Run this step again" (a move
  with `"again": true`): that ran its step on the request's text without Let it in. Its page did not offer the button,
  but the API took it.
- A prompt file is not removed while an open item follows a version of a workflow that names it: the item reads the
  prompt again at each start of a step, and would have stopped there. The refusal names the items.
- A prompt file that is there is no longer written over by a `POST /api/orgs/ORG/prompts` that names no version it was
  read at: send the `sha` you read as `base_sha`, or `"new": true` for a file that is not there yet.
- The flow check's `intake` part takes seconds instead of about three minutes. A debug build can be told to move
  the schedules' clock (`WORKROOM_TEST_CLOCK_FILE` names a file holding the seconds it is ahead), so the part jumps
  to just before a whole minute instead of waiting for one; its checks are the same. A release build has no such
  code, and `make dist` checks that.
- Agent pull requests merge on their own when green up to 60 files and 4000 changed lines (was 5 files and 100
  lines). Workflows, the Makefile, dependency and lock files, and security-named paths still wait for a person.
- A message to an item whose account rests after its usage limit waits in the item's line and goes by itself once
  the limit has reset, instead of being refused.
- An account that reaches its usage limit rests until the limit resets, instead of failing turn after turn. The turn
  Claude Code's limit cut says so and when the limit resets; the account shows until when it rests; another turn on
  it is refused with that time; and the cut turn starts again by itself after the reset, in the same conversation.
- A stop while Workroom writes to the record (a crash, a kill, the power going) no longer leaves the record reading as
  tampered with for good. Each entry is put down in the database as intended before its line is written, and the next
  write finishes it (its hash copied to the anchor) or, when only part of the line reached the file, cuts that part
  and keeps it beside the record as `ledger.ndjson.cut-N`; a `record.repair` entry says which. Nothing else is ever
  repaired: this reverses, for that one line only, "appending never repairs a damaged file".
- An account added on the Accounts page is offered for new tasks at once, as most tools list a login once it is added;
  "Offer it for new tasks" in the Add dialog turns that off, and each row has an "Offered for new tasks" switch (both
  write `agent.kinds`, and "Before you start" asks again when it widens what runs). A model server you add is no
  longer left unusable with nothing on its row saying so. API: `"offer": true` on `POST /api/accounts`, and
  `POST /api/accounts/ID/offer`.
- New workflow asks what an example's agents run as, among the logins offered for tasks, with the first ready one
  chosen. Its agents were always Claude Code on its own login, which on a machine with only a model server is a login
  that is not there. API: `"account"` on `POST /api/orgs/ORG/workflow-examples/EXAMPLE`.

- The flow check is split by part, as the page checks are: `crates/workroom/tests/flow_PART.py` for each part, with
  what they share (`check()` and its count, the `Workroom` class, git helpers) in `flowlib.py`. `flow.py` keeps the
  command line, so `make test-flow` and `--only PART` are as they were, and the count of checks is the same.
- An item that came in by a webhook can no longer be started while it waits to be let in. Start had run the
  request's text on an agent with the item still held, which the docs allowed; that is reversed. Held items are in
  Needs you and its count, and the item's page shows the request's data to read before Let it in.
- An item on a workflow of your own starts by moving it to a step: its bar offers "Start: move to" the first step
  with an agent, and the plain start, which runs the agent on the item's text outside the workflow's steps, is now
  "Run the agent here" in the item's details instead of the main button.
- A message that waits for an item that is then merged, discarded or moved into a final step is closed as dropped,
  with why, instead of waiting for good.
- Settings: "More agents to choose for a task" can be added to when nothing is set; it showed "none" as an item and
  saving refused it.
- A refusal shown while a dialog is open is shown above the dialog, not blurred behind it.
- A webhook made for a project of another organization stays in view: the page shows every organization.
- Choosing an example in New workflow fills in its name, so Make it works in one click.
- On a phone, a task's long title stays on one line again, so the reply box is not pushed under the tab bar.
- Bringing main into a branch stops on fewer conflicts. `CHANGELOG.md` merges by union (`.gitattributes`), so two
  pull requests' new lines are both kept, and `scripts/merge_main.sh` builds the page's `ui.js`, `ui.css` and
  `ui-licences.txt` again from the merged source when they are all that conflicts. GitHub folds those built files in
  a pull request's diff. GitHub's own merge buttons do not read `.gitattributes`; the union applies to merges made
  with git.
- CI takes about half as long. Its one job is split in four that run at once (lint and unit tests, the flow check,
  the page checks, the phone checks), and the `checks` job the branch rules ask for passes when all four did. The flow
  check runs its later parts side by side, each with a Workroom of its own (`make test-flow FLOW_JOBS=4`, the default;
  `FLOW_JOBS=1` for one after another), and the page checks run three at a time (`PAGE_JOBS`). A pull request's title
  and body are checked first, so a refused word is said in seconds. Only main writes the Rust cache.
- A turn's work is committed whatever the length of the task's title. The commit message, which holds the whole
  title, went to git as one argument, and a title over 128 KiB made it too long for the system: the work was left
  staged and not committed. Git now reads the message from its input.
- An ACP agent's `execute` call that gives its command as a list of words is judged as the one program it runs.
  Before, the words were joined with spaces and read as a shell line, so a `;` given as a word looked like the end of
  a command: `["find", ".", ";", "ls", "-delete"]` went ahead as only reading, and `["find", ".", ";", "cargo",
  "test", "-exec", "rm", "{}", "+"]` as covered by "cargo test", while what ran was `find` deleting files. Each word
  is now quoted where the shell would read more into it, so the rules see `find . ';' ls -delete`, and ask.
- "Always allow" by a command's words holds for what it was offered on. One command with a redirection this check
  reads through (`cargo test 2>&1`, `cargo test >/dev/null`, `make < in`) is now covered by the words it starts with;
  before, they were offered but the command asked again every time. Words are offered only when, allowed, they let
  that very line through under the task's rules and what it already allows: with `rules.read_commands` at `ask`,
  `cd x && cargo test | tail` is offered no words, where "cargo test" was offered and never applied. A command with
  a brace, a quote or a carriage return after its second word (`cargo run -- '{}'`) no longer stops Workroom when a
  request to run it is shown.
- Upgrading: a tool of your own named `workroom` (`[mcp.workroom]`) must be renamed, since Workroom's message tools
  take that name. The settings file is refused until it is, and the refusal now says how: rename the table (as
  `[mcp.workroom-tools]`) and the id in the `tools` list of each agent file that names it.
- The sandbox listens on `127.0.0.1:8081` only when its agent has the message tools, which are reached there. Before,
  every sandbox with a way out took the port, so a program the agent ran could not listen on it even with messages
  off. `workroom-fence` has `--workroom-port` for it.
- With messages between agents on (the default), a place of this machine on the network list (a model server at
  `localhost:11434`, say) is reached again through the proxy. The sandbox's `NO_PROXY` had `127.0.0.1` and
  `localhost` added, so programs went straight to such a place, where nothing listens inside the sandbox, and got
  "connection refused". Now only the message tools' own address, `127.0.0.1:8081`, is named there.
- Messages from other agents that a turn was to be given wait again when its thread cannot be started, as a wake's
  already did, and `message.deliver` is written only once the turn has started. Before, they were marked given, and
  recorded as given, to a turn that never ran.
- A turn a message started takes that message's chain on before its agent can act. Before, it was written only
  after the turn had started, so an agent that answered at once started a new chain at its first hop, and a chain of
  agents starting each other could go past the four messages after which the next is held for you.
- `messages.reach = family` reaches what it says: the item that made the agent's item, the items it made, and the
  items made beside it. Before, every item under the same first item counted, so an agent could message a
  grandparent, an aunt or a cousin item, and five or more levels down an item and the one that made it could not
  reach each other.
- A turn you allowed past a used-up budget is used only by a turn that starts. Before, a turn the budget let
  through that then could not start (its sandbox refused, the message it was to send gone) used up the allowance and
  wrote `budget.pass`, and a warning, for a turn that never ran.
- A local-model account's plain HTTP server is joined as a listed place is: its name is never joined to an address
  of this machine unless the name is an address or `localhost`. Before, a `base_url` whose name resolved to
  127.0.0.1 on the page's port passed the check that a server is not Workroom's page, which compared names as text,
  and the agent's requests reached the page. That check now also looks the name up, and so do the same checks of a
  network list and of a tool's url.
- A task on a local-model account (or a key account that names its model) is no longer started with the task's or
  its named agent's model as `--model`. Claude Code puts that over the account's model, so a full model name, or a
  word it has no variable for, was sent to your server as it was, though the docs say the server is asked for its
  one model whatever the Model menu says.
- An account's `base_url` with a comma in its host (`http://a:1,127.0.0.1:8010`) is refused. It was read as a list
  of places and the first was kept, so the address named more than the one place it was taken for.
- A webhook request that says it is larger than a hook takes no longer uses up the hook's thirty requests a minute.
  Such requests are not read, so nobody knows they are signed: thirty of them from anyone kept the real sender out
  for a minute. They are counted as refused, like every other request without the hook's key.
- `workroom doctor` warns when `SSL_CERT_FILE` or `SSL_CERT_DIR` is set: a key account's place is then checked
  against the certificate authorities they name, in place of this machine's own store.
- When a running task's key account has no usable key (it was removed, or its file cannot be used), the agent is
  told only "no usable key for PLACE; see `workroom doctor`". Before, it was told why, which named the key file's
  full path on this machine. `workroom doctor` and the page still say why.
- The proxy of a key account refuses more requests whose framing a server could read another way: a header's name
  with `_` (CGI and WSGI servers read `Content_Length` as `Content-Length`), `Transfer-Encoding` on HTTP/1.0, a
  version other than HTTP/1.1 and 1.0, a chunk's line with a carriage return, a NUL or a space in it, and any
  trailer after the last chunk. Before, these passed as they were, and a server that read them another way could
  take the next request, with the key the proxy added to it, as part of a body the model reads.
- A key account's answer no longer waits behind a long request that its place stopped reading. The proxy held the
  connection's TLS state while it wrote to the place, and the thread that reads the answer needs that state, so a
  place that answered early (an error before the end of a large upload) was not heard until the write gave up a
  minute later. The state is now held only to move bytes in and out of it.
- An organization removed while its folder held other files (its workflows, notes of your own) can be added again
  with the same id: it is made in that folder, and has those files again. Before, the folder was listed as a broken
  organization and the id was refused as taken. The list says what to do with such a folder.
- A project that names a workflow for its new tasks is no longer put in an organization without that workflow.
  Before, the move was saved and every new task of the project was then refused. `POST /api/projects/N/org` and
  `workroom config project DIR set org ID` (and `unset org`) now refuse it, and say to name another workflow first.
- A step of the built-in organization's workflow can no longer read another organization's prompt through a link
  (`prompts -> orgs/other/prompts`): a prompt whose real place is under `orgs/` is refused, as one written with that
  path already was.
- A merged task no longer leaves behind the copy of its files its workflow's commands ran on. Only a discarded
  task's was removed; a merged one's stayed in the data folder.
- A step's agent that cannot start (its prompt file is gone, "Before you start" is not accepted, the turn is
  refused) no longer stays on the item. Before, the item named that agent, with its model and mode, and its own
  agent's conversation was dropped, though no turn had run.
- A message you write while a workflow's agent is at work goes, when the turn ends, the way one written then would:
  through the step's `comment` list where it has one, not while the workflow's actions still run, and not by itself
  into an item that waits for you, where it stays in the line until you send it. Before, it always started a plain
  turn of the item's agent, in a step that waited for you too, and that turn's end set the step's `turn_end` off
  again.
- An item moved into a step whose `children_done` list waits for the items it made runs that list when those items
  have all ended already. Before, a step with no `enter` list let the item go without looking, and it waited there
  for ever.
- A step's `children_done` list waits for a turn that runs in the item, and runs when the turn has ended. Before,
  items that ended while the item's agent was at work set the list off at once: its `start_agent` was refused over
  the running turn and the item was left waiting for you, its command ran while the agent wrote, and the list never
  came again.
- An ACP agent that does not take remote tools (MCP servers over HTTPS) no longer reaches their places. Before,
  the place of every remote tool its named agent lists was on its sandbox's network list although the tool was not
  given to it, so its commands could reach that host. The place is now opened only once the program says at
  `initialize` that it takes remote tools, the conversation says so, and the record has `session.network_opened`.
- A turn of an ACP agent whose tools cannot be given to it when its conversation opens (a tool taken out of the
  settings just then) ends with the reason. Before, the conversation was opened with no tools at all.
- A task whose tool (MCP server) is gone from the settings, or whose tool's program is missing, no longer loses
  who its agent is: its mode can still be changed, checks run, and the record and commits name its own agent, not
  the default one. Only its turns stay refused until the tool is back.
- A tool (MCP server) the sandbox could not run stops its task with the reason, as the agent program does: a
  bare name whose file is a link into a home folder (an npm or nvm install linked into `/usr/local/bin`), or a script
  whose runner (`#!/usr/bin/env node`) is in neither `/usr` nor a tool folder. Before, the task started and the tool
  failed inside the sandbox without a word. The agent program's own check follows links the same way.
- "Before you start" writes a tool's word or variable in quotes when it holds a space, a comma or another sign, so
  a change that only moved words between arguments, or between variables, asks again instead of reading the same.
- Changing or removing a tool (MCP server) takes out every "Always allow" answer for its tools, in tasks and
  projects: such an answer was given for what the tool was, and held for a new program or address under the same id.
  The record of the change says how many were taken out.
- A tool (MCP server) changed from a program to a remote one in Settings is saved. The page sends the program's
  field empty with the address, and the change was refused because the program's words and variables were kept.
- `agent.extra_ro` is refused when a folder it shows holds or lies in an account's login folder or sign-in file, as
  `agent.tools` already was: such a bind showed another account's sign-in to every agent.
- Removing an account that `WORKROOM_AGENT_KINDS` in Workroom's environment names says so, instead of failing with
  "agent.kinds: ... (got ID)": the environment wins over the file, and Workroom does not change it.
- An account changed to another program shows that program's models and modes in the reply box, not the old one's,
  and a removed account's menus are forgotten.
- An account's kind, or an ACP account's program, is no longer changed while an item runs as it or a named agent names
  it: the new program would have been handed the old one's conversations to resume. Add another account instead.
- An account of an open ACP agent (`kind = "acp"`) no longer runs its program with the words, sign-in file and
  network list set for `agent.kind = "acp"`, which belong to another program. It gets none of them until an
  account can name its own.
- A folder that holds an account's login folder, or lies in one, is no longer added as a project or started with
  git: its first commit would have taken the account's sign-in, and tasks' work copies would have shown it to agents.
  The folder check on the page says why. An account written by hand into a project Workroom knows leaves the settings
  file unused, as one in a project of the file did, and Workroom does not start with one.
- The network proxy no longer joins a listed name to an address of this machine, a link-local address (a cloud's
  metadata service) or a multicast one. Before, a listed domain whose DNS answer became 127.0.0.1 opened a tunnel to
  this machine, Workroom's own page included, which trusts this user's programs without a password. An address
  written in the list, or `localhost`, still reaches what it names. A network list that names the page's own port is
  refused when a task would start, as a model server on it already was.
- A message from another agent ends at a line with a word drawn for it, which its sender never sees. Before, the
  sender could write the fixed end line, `[End of message N]`, itself and go on in words that read as the person's.
- Wrong page passwords are counted for each address, so one address guessing no longer locks every browser out (300
  an hour from all addresses together still stops a wide guess). A browser that has not signed in may send at most 16
  KB, checked before the body is read, and the page serves at most 256 connections at once.
- A webhook's `webhook-id` is remembered for three days, not five minutes. A sender that tried again after five
  minutes or more (Standard Webhooks senders do, for over a day) made a second item.
- A turn whose agent program sends nothing for 30 minutes, while it waits for no answer of yours, is ended and says
  why. Before, a hung turn (a model server that stopped answering) held its sandbox and its item for good, and a
  schedule that skips while its last item runs never fired again. The new setting `agent.quiet_minutes` changes the
  limit, or turns it off with `0`.
- What would have followed while Workroom was stopped now follows when it starts: an item whose items all ended gets
  its `children_done`, and an idle item with a waiting question from another agent is started on it. Before, the
  first waited forever and the second until the item's next turn.
- New workflow can start from an example. "Example: Build and review" (one agent builds, a second reads the change
  and approves or sends it back, then you decide) writes the workflow under the name you give it, with the named
  agents Builder and Reviewer and the prompt files `prompts/build.md` and `prompts/review.md` it names, the same files
  as `docs/examples/workflows`. An agent or a prompt file the organization already has of that name is kept and used,
  never written over, and the dialog says which it adds and which of yours it uses. Each file is made the way the
  page makes one by hand, so each is checked and in the record. API: `GET /api/workflow-examples` and
  `POST /api/orgs/ORG/workflow-examples/EXAMPLE` with `{"id", "name"}`.
- A step that waits for your answer says what it asks to do ("Asks to write sub.py"), not that it was done ("Wrote
  sub.py") before you allowed it.
- The Overview counts every project, so a project just added is no longer "0 projects" until it has a task.
- "Before you start" opens at its top. Focusing its button had scrolled the text away to the end.
- The page's address says where you are on the Workflows and Agents pages, so a link opens it there and a reload
  keeps it: `#workflows/ORG/ID` is one workflow of one organization, with `?step=STEP` for a step picked and
  `view=text` for its Text tab, and `#agents/ORG/ID` is one agent. What you pick there is written over the address
  before, so Back leaves the page rather than stepping through each pick. An item's step on its page, a column of
  the Board, the Board's workflow and a schedule's Open workflow link to the workflow (at the step), and an
  organization's Open goes to `#agents/ORG`. Another organization picked in the left column goes back to the page's
  list.
- A waiting message no longer shows as gone while its turn starts: it leaves the line in the same step that writes
  its turn and makes the task working, and a task's view reads the task, its turns and its waiting messages at once.
  Before, a page or a client could read the task as idle, with nothing waiting and the message's turn already
  running; this was the flow check of waiting messages that failed now and then.
- The docs say what the page shows today. The roadmap's Here lists the Accounts, Organizations, Agents, Tools,
  Workflows, Board, Schedules and webhooks, and Usage and budgets views, an item's workflow bar and Messages tab,
  and the choice of agent and model per task, and no longer says the page does not show them; Next drops the
  workflows page, which is built, and Later names the real-model turn still missing (Copilot CLI). The README says
  who Workroom is for and links the docs of each part. `docs/workflows.md` no longer says the page does not show
  workflows, and `docs/agents.md` notes the first real run of a local model.
- A step's prompt is written on the Workflows page. A step's panel has a Prompt part: pick one of the organization's
  prompt files (or none), see its first lines, write a new one named for the step, or edit the one it names. A
  prompt file is saved at once; which file a step names is saved with the workflow. The API has the same:
  `GET /api/orgs/ORG/prompts` (with `?path=` for one), `POST /api/orgs/ORG/prompts` and `.../prompts/remove`, only
  under the organization's `prompts/` folder and never through a link, each change in the record (`prompt.write`,
  `prompt.remove`), and a prompt a step names is not removed.
- An item on a workflow of your own shows where it is, on its page: the step it is in, and why the workflow waits
  for you or stopped (the agent reported no outcome, a command failed, an item from outside is held). From there you
  choose one of the step's outcomes (with a reason the next agent is told, if you like), run the step again when its
  agent could not start or ended with no outcome, move the item to another step, or let in a held item. The task's
  view in the API gives the workflow's `steps` and `can_run_again`. In the conversation, a group of Workroom's notes
  is marked by its latest note, so a move after an error no longer shows as failed.
- "Always allow" by a command's first words covers a line of several commands: a line joined by `|`, `;`, `&&` or
  `||` goes ahead when each command in it is one a person allowed by its words or one that only reads (where
  `rules.read_commands` lets reading go ahead), so `cd crates/x && cargo test 2>&1 | tail` no longer asks after
  "cargo test" was allowed. A line with a variable, a command inside it, a group, a background job or output to a
  file still asks, as does a line with any command that is neither. When such a line asks, the words offered are
  those of its one command that does more than read. This reverses PR 54's choice that a prefix never covers a line
  of more than one command.
- A commit Workroom makes of a turn's work, and a quick chat's name, cut a long title between words, not inside one;
  a commit whose title was cut has the whole title in its body.
- The New task form offers the named agents of the organization the chosen project is in, not only the built-in
  organization's, and New task on an agent's card works in every organization: it picks a project of the agent's own
  organization.
- The page shows messages between agents. Each item has a Messages tab: what its agent sent and was sent (from and
  to whom, with a link to that item, the words, whether it waits, was given, is held or was dropped, and whether it
  asks for an answer), and the items it can message. A held message shows why, in the item's head, on its item in the
  side column and the board, and in Needs you, each with Release and Drop (Drop asks first). A turn a message
  started shows as one line in the conversation, with a link to the sender's item. Settings names `messages.reach`
  in words, and an agent's page offers what it may do with messages (sends and is messaged, sends only, is messaged
  only, or none). The page is 626 KB gzipped, from 620.
  `/api/state` gives `held_messages` and each task's `messages_held`.
- Messages between agents, the gaps from the first real run: a named agent's file says what its agent may do with
  messages (`messages: both | send | receive | off`); `send_message` can wait for the answer (`wait_seconds`, at
  most 300 for Claude Code) and give it back in the same turn; `list_peers` says when an agent waits for you, and a
  wait ends at once then; and an agent with no name of its own is called by its item (`Agent on “QA pass” (Qwen 4
  on this machine)`), so two agents of the same program are told apart. Claude Code is told to give Workroom's
  server 330 seconds for a call, where its own limit for a server over HTTP is 60.
- The named-agent requests of the API (`GET /api/agents` and `?project=N`, `POST /api/agents`,
  `POST /api/agents/ID` and `POST /api/agents/ID/remove`) are written out in [agents.md](docs/agents.md), with
  the JSON a POST takes, how a new agent's id is chosen and what an answer holds. The requests themselves do not
  change.
- A failed turn's long error is cut in its middle, not its end, wherever it is shown short (the item's note, a
  workflow's reason, the record): a model server's own words come last in what Claude Code says, and were the part
  cut off. On a local-model account, where Claude Code says to check "your inference gateway (127.0.0.1:8080)", the
  note adds that this is the sandbox's bridge and names the account's real server.
- A local-model account starts Claude Code with `ENABLE_TOOL_SEARCH=false`, so MCP tools are sent to the server
  whole. With tool search on, the program's search answered with a `tool_reference` part that a llama.cpp server
  (Qwen 4's template) refused with a 500, and every turn that used an MCP tool, the message tools included,
  failed. Found in the first real run of messages between agents on Qwen 4, which then worked end to end.
- A person can run the step an item is in again: `POST /api/tasks/N/move {"step": "ID", "again": true}` enters
  it once more, with its prompt and its `enter` actions. Before, an item whose step's agent could not start (a
  model server's error, say) could only be moved away and back; a message to it reached the agent without the
  step's prompt.
- A session whose next turn ran a different sandbox (a step that only reads after one that builds, or back) lost
  its network: the last turn's proxy, ending after the new one had started at the same path, removed the new
  one's socket, so every later turn failed with "relay.sock: No such file or directory" until a restart. A proxy
  now removes only the socket it made.
- "Before you start" says why no sign-in file is shown. With `agent.login_file = "none"` the details row reads
  "none: your settings say none (agent.login_file)" and the text says no sign-in file is shown because the
  settings say none, instead of "none found" and "none was found, or your settings say none", which read as
  something being wrong when a person turned the sign-in off on purpose. With nothing set and no file there, the
  text is as it was. An empty `login_file = ""` counts as none too, as the agent program's settings already read
  it. The text stays version 7: what an earlier acceptance covers is unchanged, and it is not shown again.
- A workflow file is refused when its text has something that looks like a key, a token or a password, wherever it
  is in the file: a word of a command, a step's name, a comment. Each such line is named and the value itself is not
  repeated, so a key pasted into a workflow of an organization's folder no longer travels with it. A text with one is
  refused by `POST /api/orgs/ORG/workflows`, said as NOT USED by `workroom config workflows`, and no task is made on
  the file. The words "basic" and "bearer" in a workflow's own prose are not taken for a key.
- `workroom config account ID list | get KEY | set KEY VALUE | unset KEY` changes the keys of an account that is
  in the settings file already (`kind`, `label`, `login_dir`, `program`, `base_url`, `model`, `api`, `key_header`,
  `context_tokens`). A change is saved only when the whole file passes the checks it is read with; a value they
  refuse leaves the file as it was and ends with 1. `set key` and the other names of a key are refused, pointing at
  `workroom config account ID key`, which keeps the key out of the file. Before, an account's keys could only be
  changed over the API or by hand in the file.
- A file that was put back for holding something shaped like a sign-in token is taken again when the agent writes
  it anew. Its sandbox kept the refused version, so every later take-back read the agent's fix as "changed on the
  host" and left it out, one line among many, while the turns went on and a check passed on a commit without it.
  After such a turn the sandbox is now made anew from the worktree (anything else it left out is set aside, as
  after a failed take-back), and the agent's next prompt starts with which files were not kept and why: it saw
  the token's text replaced wherever it printed it, so it could not tell.
- A step that runs several commands one after another (the tests, then a linter) tells the next agent each one's
  end, in order, and so does `show: [command_output]` in a later step. Only the last one was told, so a reviewer
  after a check step that ran `cargo test` then `cargo clippy` saw clippy's output and never the tests'.
- The note of what came out of the sandbox says what was left out first, then the files of the work, then one line
  for each build-output folder with a count ("wrote 312 files in target/ (build output, not committed)"). It
  listed up to 40 "wrote target/..." lines a turn first, which hid the one file that was left out.
- A turn whose program never started (the sandbox refused it, or ended before it) is not counted by any budget,
  one in turns included: its meter row has the state `not_started`. In a real run, five of 22 turns were such
  failures, with no tokens, and each used up a turn of a budget in turns.
- Agents can message each other. The agent of every item is given three tools Workroom serves itself
  (`list_peers`, `send_message`, `read_messages`) and can tell or ask the agent of another item of the same
  project. A question starts an idle agent; a note waits for its next turn; a working Claude Code agent is given it
  between steps. The sender is stamped from the sandbox the call came out of, every message is in the record, and
  a chain of agents starting each other is held for you after four messages (also eight from one item to another
  in 30 minutes), to release or drop over the API. `messages.reach` = `project` (default), `family` or `off`;
  "Before you start" names it, so it asks again. The sandbox gets a second bridge port, `127.0.0.1:8081`, whose
  path `/.workroom/` the proxy answers itself and passes nowhere; with messages on, a session has the proxy even
  with no place listed, and the proxy refuses every place. See [messages.md](docs/messages.md).
- Hermes Agent 1.0.4 is found from the `hermes` its installer puts on `PATH`. That launcher now hands on to a second
  one in Hermes' code folder (`.hermes/bin/hermes`), and Workroom refused it as "not the launcher of Hermes Agent
  1.0 or later"; it now follows that one hand-on. Seen in a real run on a local Qwen model, which is now in
  [agents.md](docs/agents.md#checked-so-far).
- The page has a Schedules and webhooks view. Schedules shows whether they fire on this machine (and, when they do
  not, the setting that turns them on, with Settings one click away), then each schedule of the workflow files with
  when it fires next in your own time and how far off that is, what it makes, what is wrong with it, a time it let
  pass, the item it made last, Run now and Open workflow. Webhooks shows whether their items wait for you, the limits
  in words, and each hook with its full address to copy, project, workflow, title pointer, whether it has a key and
  its requests taken and refused; New webhook, Edit, Make key or Replace key (the key shown once, in a dialog) and
  Remove. Items a hook made that wait for you are listed with Let go. Settings now names `intake.schedules` and
  `intake.hooks_start` in words, and a page reads what it shows again when a setting is saved.
- The page has one menu. Every choice in New task, the setup steps and Settings is the design kit's Picker (a line of
  help under each choice, a check by the chosen one, search once a list is long) instead of the browser's own select;
  a choice that cannot be changed is a plain chip that says what is chosen. The reply box's menus (+, mode, model,
  context) are shadcn/ui's DropdownMenu on Base UI, like the rest of the page, instead of Radix's; this reverses the
  earlier choice of Radix menus for the reply box, and `@radix-ui/react-dropdown-menu` is no longer a dependency. The
  model menu has favourites (a star per model, kept in this browser, starred ones first), and how hard the model thinks
  is a small menu of its own beside it. Discard asks in the page's own dialog, not the browser's confirm. Toasts are
  drawn in the theme's colours (a note, or a refusal in the destructive tint), slide in, go after 4 seconds (a refusal
  stays until closed), wait while pointed at, and are read out by screen readers; a model, thinking level or mode
  picked shows at once and goes back if refused. Motion is one set of rules: 120 ms for hover and press, 180 ms for
  menus and dialogs, 240 ms for a view or a new block of the conversation coming in, none with reduced motion.
  Headings wrap balanced. A highlighted row of the kit's menu is the only one drawn so (every row was), and the
  reply box's context ring lost a square that a utility of the same name drew around it. The page's program is
  smaller: 620 KB gzipped, from 627.
- The page has its Accounts, Usage and budgets, and Tools views. Accounts lists every sign-in, API key and model
  server with whether it is signed in, its key or its server's answer, what it reports of its own use and which named
  agents run as it; you add one by choosing what it is (only the fields it needs are asked), see the command that
  signs it in, and set a key in a password field that is never shown back. Usage and budgets shows spend, tokens and
  turns for today, 7 or 30 days, a bar for each day, a breakdown by account, organization, model, item or day, and
  each budget with a meter, its warning point and "Allow more turns" when it has stopped. Tools lists the MCP
  servers with the agents that may use them, and adds, changes and removes them. `GET /api/usage` and `workroom
  usage` can now add up by `model`.
- The page has an Organizations view (the organization switcher's "Manage organizations"): each organization as a card
  with its agents, projects and workflows of its own counted and any file that is not used named in words; New, Edit,
  Open (switches to it) and Remove, and a menu per project that puts it in an organization. The Agents view is rebuilt
  from the design kit for the organization that is open: compact cards with the account and model each runs on and
  whether it is ready, and each agent opened beside the list (a sheet on a phone) in four parts, who it is, how it
  thinks (program, account, model, thinking), what it can use (its tools, now switched on and off there) and how it
  works on its own (starting mode, standing instructions, the budgets that count its turns). The kit's menu (cmdk,
  MIT, already a dependency) is now in the page's program: 514 KB gzipped with ui.css (from 506).
- The page shows workflows. **Workflows** lists the organization's workflows (steps, which projects use each, what
  is wrong with a file that cannot be used), makes one (blank with one step, or a copy), sets it as a project's
  workflow and removes it. A workflow opens as a graph: steps are boxes you drag anywhere (their places are saved to
  the layout side file), outcomes are arrows, and dragging from one box to another adds an outcome. A step's panel
  (a sheet on a phone) changes its name, kind, agent and outcomes, and says in words what its actions do; the Text
  tab is the file itself and can be edited. Save writes the text with your comments and spacing kept on every line
  it did not change, checked by the program as you go. **Board** shows a project's items in the columns of its
  workflow: drag a card to move it (put back, with the program's words, when the move is refused), empty columns
  fold to a thin strip, a running item shows how long it has run, and a held item can be let go. The graph is drawn
  with React Flow (MIT); the page's program is larger (620 KB gzipped, from 514), so its budget goes from 600 to 700 KB.
- Hermes Agent (Nous Research, MIT) is a fifth agent kind, `hermes`, run over the Agent Client Protocol on a model
  server of your own: an account with `kind = "hermes"`, `base_url` and `model`, named in `agent.kinds`. Workroom
  finds the install from its launcher, shows only its code and Python environment in the sandbox (never Hermes'
  `.env`, `auth.json`, settings or memory), starts it on that Python as a sandbox launcher, and gives it managed
  settings it cannot write: the server, the model, a placeholder key, and approvals that go to the person. Tried
  with Hermes 1.0 and a stand-in server; see [agents.md](docs/agents.md#hermes-agent).
- The page has a new frame, built from the design source's React kit and shadcn/ui with its theme (helm, whose accent
  is now one step darker, #2c71e6). The left column has a switcher for the organization you work in, New task and
  Chat side by side, the views grouped (Work, Organization), quick chats and projects, and **Settings in its bottom
  corner** with a menu beside it for Record, Sandbox, Light/Dark and running setup again; Record and Sandbox are no
  longer rows of their own. On a phone, More opens the same column as a sheet, with a box that finds a task by its
  words. The page follows the system's light or dark choice until you pick one. The page's program is larger (471 KB gzipped, from 396).
- A local-model account can say how many tokens its model takes: `context_tokens = 131072` in its table, or
  `context_tokens` to `POST /api/accounts`. Claude Code is then started with `CLAUDE_CODE_MAX_CONTEXT_TOKENS` set
  to it. Without it the program assumes a size of its own for a model it does not know (1,000,000 tokens in
  2.1.346, against the 131,072 a llama.cpp server allowed), so it did not shorten a long conversation before the
  server refused it. A whole number from 1024 to 10000000, for a local-model account only; not set, nothing
  changes. The list of accounts and the record of a session's sandbox show it.
- An item's `agent_report` events hold what changed in the agent's report, not the whole report each time. Every
  turn used to add two events with the full list of the agent program's slash commands and models, because how
  full the conversation is changes with every answer; the list is now in one event, when it is first reported or
  when it changes. The item's row (`task.agent_report`) still has the whole report.
- The record of an item's making (`task.create`) says which account each step's agent runs as (`step_agents`),
  beside `account`, which is the item's own agent's. Before, an item whose every step ran on a local-model
  account read in the record as made for the default one.
- A budget's refusal is worded for a person: what is used up, and that you can raise its limit or allow more
  turns. The requests that do it are no longer in the sentence: the 409 answer has them as `api`
  (`allow_more_turns`, `raise_limit`) beside `error`, and the item's note under `budget.api`. The answer to
  allowing more turns on a budget with no period no longer has a space before its full stop.
- "Before you start" follows the accounts that are there. It said "Use your Claude sign-in: their work counts
  against your Claude plan" with no sign-in shown, "with your sign-in" of an account on a model server of your
  own, and "they can't reach their model" while such an account was offered. Now a sign-in is named only where
  one is shown, and each other account a task can run is said as what it is: a sign-in, a model server of your
  own (no sign-in, no key, nothing billed to a plan), or an API key (billed to the key's account). **The text
  changed in what it says, so it is version 7 and is shown again**; the rule for what an earlier acceptance
  covers is unchanged. `workroom doctor` no longer warns of a missing sign-in when the settings say `none`
  (`agent.login_file`), and says how to set that.
- The commit Workroom makes of a turn's work is named after the item and the step the turn ran in:
  `Add a dark mode (Building, turn 2)`, with `Workroom item T7, turn 2.` under it. Before, it was the first line
  of what the agent was told (`T7 turn 2: ...`), which on a workflow is the step's prompt and so the same for
  every item.
- The example review workflow (`docs/examples/workflows`) shows its reviewer the output of the last command a
  step ran on the item (`show: [diff, last_message, command_output]`), and its prompt says that the step cannot
  run commands and that the results given are the ones to judge by. Before, a reviewer that only reads tried
  to run the tests and was refused each time.
- An outcome you choose by hand can carry your reason: `POST /api/tasks/N/outcome {"word": W, "message": "..."}`.
  The message is recorded with the move (`task.move`), shown in the item's conversation, and told once to the
  next agent a step starts on the item, as "The person chose W: ...". Without `message` nothing changes.
- A message you write to an item goes to the agent of the step the item is in: the step's `agent`, or the item's
  own agent where the step names none ([docs/workflows.md](docs/workflows.md#who-gets-your-message)). Before, it
  went to whichever agent a step had put on the item last: after a review step that only reads, a message
  written while the item waited for you resumed the reviewer's conversation in a step where it could change the
  work. Now another agent than the last starts a conversation of its own (`task.agent` in the record), and the
  turn's access is the step's. `GET /api/tasks/N` has `workflow.reply_to`, which says who a message would go to
  and whether it only reads; the page names that agent in the reply box and the details. **Changed:** an item's
  `named_agent` and `agent_name` are again the agent it was made with in every view and on the board, not the
  last step's; the last step's agent is `agent_on`.
- A turn on a local-model account shows no made-up cost. Claude Code's `total_cost_usd` is its own estimate from
  Anthropic's price list, which says nothing about a model server of your own; the meter already kept it as
  unknown, and now so do the turn's row, its session, the conversation's `result` event, `cost_usd` of the
  record's `turn.end` and the item's total: `null`, with a new `no_cost` beside it saying why. The same holds for
  any turn whose program reported no cost (before: 0). The page shows no amount and says "Cost: not known" in the
  item's details. Tokens are kept as reported.
- The public-text check is now a byte-for-byte copy of the one in gh-workflows, pinned by hash in
  `scripts/vendored.sha256` (`make test-checks` fails on a stale copy). It adds the rules for internal documents and
  for paths and names in other spellings. The list of files this repository may hold moved to
  `.github/public-text-files.txt`, and `docs/roadmap.md` says at its top that it is written for users.

- Budgets ([docs/budgets.md](docs/budgets.md)). Every turn of an agent is metered with what its program itself
  reported: tokens in, out and of the cache, the model, and a cost in US dollars where the program names one
  (Claude Code's `total_cost_usd`, which is its own estimate; an ACP agent's optional `cost` when it is in USD).
  Workroom has no price list: what was not reported is kept as unknown with the reason, never as 0. A turn's
  `turn.end` entry of the record has the same under `usage`. You set limits in the settings file,
  `[budgets.ID]` with `scope` (`account:ID`, `org:ID`, `workflow:ORG/ID` or `item`), `measure` (`usd`, `tokens`,
  `turns`), `limit`, `period` (`day`, `week`, `month` in a `tz`, or `total`) and `warn_at`. They are checked
  before a turn starts and only then: at its limit a budget refuses the turn with 409 and why (a workflow's item
  is flagged for you), past `warn_at` the item is told once in the period, and a running turn is never ended. A
  budget in dollars or tokens on an agent that reports none says that it cannot measure the turn, and does not
  stop it. New: `GET /api/budgets`, `POST /api/budgets`, `/api/budgets/ID`, `/api/budgets/ID/remove`,
  `POST /api/budgets/ID/allow {"turns": N}` to let more turns through in a period, `GET /api/usage?by=account|org|item|day`,
  the command `workroom usage`, a line for each budget in `workroom doctor`, and the record's
  `settings.budget.add|change|remove`, `budget.warn`, `budget.stop`, `budget.allow`, `budget.pass` and
  `budget.unmeasured`. A database from before gets the new tables empty; turns that ran before are not metered.
  New dependency: `jiff`, for calendar periods across time zones and clock changes.
- Work that starts by itself: schedules and webhooks. Each makes a new item in a workflow; neither runs unless
  this machine's settings say so.
  - **Schedules** ([docs/workflows.md](docs/workflows.md#schedules)): a workflow file may have `schedules:`, each
    with an `id`, a five-field `cron` line (UTC, or a named `tz`), a `title`, and a `project` named by a word, never
    a folder. They fire only where `intake.schedules` is `on` (a new setting, off by default) and a project
    carries the word (`workroom config project DIR set intake WORD`). A time that passed while Workroom was not
    running is not caught up; a schedule makes no second item while its last has not ended (`overlap: skip`,
    or `allow`). `GET /api/schedules`, `POST /api/schedules/ORG/WORKFLOW/ID/fire`, `workroom config schedules`.
  - **Webhooks** ([docs/intake.md](docs/intake.md)): `[hooks.ID]` in the settings file names a project and a
    workflow; `POST /hooks/ID` makes an item from a request signed as
    [Standard Webhooks](https://www.standardwebhooks.com/) sign. **This address is answered without the page
    password**, by the signature alone; a request that is unsigned, wrongly signed, more than five minutes old,
    over 256 KB or one of more than 30 a minute is refused and leaves only a count. The hook's key is made by
    Workroom (`POST /api/hooks/ID/secret`, shown once) and kept in a file of the data folder that only its owner
    reads. An item a hook made holds the request's body as fenced data and **waits for you**
    (`POST /api/tasks/N/release`); `intake.hooks_start = run` lets such items run by themselves.
    `GET`/`POST /api/hooks`, `workroom config hooks`.
  - "Before you start" names either setting when it is on, and asks again when one is turned on. Its text for
    a setup with both off is unchanged, so it is not shown again for this.
  - In the record: `schedule.fire`, `schedule.skip`, `hook.receive`, `hook.refuse`, `hook.add`, `hook.change`,
    `hook.remove`, `hook.secret`, `task.release`; a task made by a schedule or hook has that as its actor and its
    `source`.
- A workflow file changed by hand is written to the record: `workflow.change` by the actor `file`, with the new
  text, once for each version Workroom reads. The first time, each file it has not seen is written once.
- Every record entry a workflow's run writes has `detail.principal` (who or what set the run off), the ones
  written on the way too: `task.start`, `prompt.send`, `workflow.prompt`, `workflow.interrupted`.
- New dependencies: `jiff` (time zones and the calendar for schedules), `hmac` (the webhook signature) and
  `base64ct` (already built as a dependency of the password hash, now used directly).

- **Tools (MCP servers) for named agents.** A tool is a table `[mcp.ID]` of the settings file: a program that runs
  inside the agent's sandbox (`command`, `args`, `env`) or a remote server over HTTPS (`url`). A named agent's file
  lists the tools its tasks are given (`tools: [docs, search]`); an agent that lists none gets no MCP server at all.
  Claude Code is given exactly those servers (`--mcp-config` with `--strict-mcp-config`, so a repository's
  `.mcp.json` is not loaded), an ACP agent gets them in `session/new`. A remote tool's host and port are on the
  network list of the task that uses it and of no other. Each call of a tool asks first, under the rule for other
  tools. No key is taken: a value that looks like one is refused, and a server that needs a token is not supported
  yet. `GET /api/mcp` lists the tools with the agents that name them, `POST /api/mcp`, `/api/mcp/ID` and
  `/api/mcp/ID/remove` change them (`settings.mcp.add`, `.change`, `.remove` in the record), and "Before you
  start" names each tool and asks again when one is added or changed. Antigravity CLI's own `mcp_config.json` in
  its home folder is removed before each turn. See [docs/agents.md](docs/agents.md#tools-mcp-servers).
- Accounts with an API key ([docs/agents.md](docs/agents.md#api-keys)). An account can name a provider
  (`api = "anthropic"`) or a gateway of your own that speaks the same API (`base_url`, HTTPS only, with
  `key_header`) in place of a login. The key is never in the settings file or the sandbox: give it to
  `workroom config account ID key` (read from standard input) or `POST /api/accounts/ID/key`; it is kept in
  `keys/ID.json` of the data folder, readable by you alone, bound to that one place and header.
  `workroom config account ID key status | remove` and `POST /api/accounts/ID/key/remove` go with it, and
  `GET /api/accounts` says only whether a key is set, when, and its last four characters. The proxy opens the TLS
  connection itself, checks the certificate against the machine's certificate authorities, sets the key's header
  on each request and takes out what the program sent; a streamed answer is passed on as it arrives. The agent
  cannot read the key, and can still spend it at that one place. `WORKROOM_EXTRA_ROOTS` adds certificate
  authorities for a gateway of your own, and `workroom doctor` says when it is set. Usage of such an account is
  shown as unknown, with why.
  - New dependencies: `rustls` (with `ring`) and `rustls-native-certs`, for the proxy's TLS; `rcgen` for the
    tests' certificates.
  - A line named `key`, `api_key`, `token`, `secret` or `password` in an account's table now refuses the settings
    file with where a key goes instead (before: refused as an unknown key).
- The example review workflow (`docs/examples/workflows/build-and-review.yaml`) uses the new step options: its
  reviewer has `access: read` and `show: [diff, last_message]`, its builder `show: [last_message]`, and the
  findings go back as the reviewer's reply. The file `REVIEW.md` is gone from its prompts; a copy of the earlier
  example still works as it did.
- A workflow step can show its agent more than its prompt: `show: [diff, last_message, command_output]`
  ([docs/workflows.md](docs/workflows.md#what-a-step-shows-its-agent)) adds the change on the item's branch
  against its base, the last message of the agent before it, and the end of the last command's output. An
  agent's last message, without its `OUTCOME:` line, is kept as the item's note (`workflow.note` in
  `GET /api/tasks/N`), so findings pass from one agent to the next without a file in the work. A step with no
  `show` is told what it was told before.
- A workflow outcome is tied to a commit. Each turn keeps the commit it started on and the one it ended on, and
  the word an agent reports, or a command's `ok` or `failed`, is followed only while the item's branch is still
  at the commit that was looked at; otherwise the item waits for you with "the work changed after the agent
  looked at it". `workflow.action` and `task.move` entries of the record name the commit (`head`).
- A workflow step can give its agent the work to read and nothing to change: `access: read`
  ([docs/workflows.md](docs/workflows.md#a-step-that-only-reads)). An agent that starts while an item is in such
  a step runs in a sandbox of its own with the working folder read-only, nothing it wrote is brought back or
  committed, and its requests to change a file or to run a command that does more than read are refused. A step
  that does not say is `write`, as before. `workroom-fence run` takes `--work-read-only` for it.
- **Removed, reversing earlier choices on purpose:** the built-in review and the keeping of agents' decisions.
  Workroom is where you set up agents and write the steps they work in; whether a second agent reviews, and when,
  is yours to say, so it is a step of a workflow now and not a part of every task.
  - The review is gone: "Ask for review", `/review`, the reviewer and its read-only tools, its verdict, "Send back
    to the author", "Finish without a review", the task states `reviewing` and `reviewed`, the Reviewed column of
    the Overview, and `POST /api/tasks/N/review` and `/sendback` (both answer 404). Finish merges the commit you
    see; `anyway` in its body is read by nothing, and a `task.merge` entry no longer has `verdict`,
    `reviewed_head` or `merged_anyway`. A review as a step of your own:
    [docs/examples/workflows/build-and-review.yaml](docs/examples/workflows/build-and-review.yaml), described in
    [docs/workflows.md](docs/workflows.md#a-review-as-a-step-of-your-own). It is not the same thing: its
    `approve` moves an item to a step and gates nothing, and Finish asks for no review. The example's reviewer
    reads only, is shown the diff and gives its findings in its reply (`access: read`, `show`, below).
  - Decisions are no longer kept: a `DECISION:` line an agent writes is shown as it was said and written nowhere
    else. The Decisions page, a project's decision areas and levels, reversing a decision, and
    `/api/decisions` with the routes under it are gone.
  - What is kept: the diff, Finish, discard, update, and the project's check, which still runs after each turn. A
    task that an earlier version left under review or reviewed waits for you (`idle`), with its conversation,
    the review's text and its events as they were; a review's own conversation can be read and not continued. The
    record is not rewritten: its `task.review` and decision entries stay and read as before, and
    `workroom record decide` and `workroom record decisions` work as they did. A database from before keeps its
    `decisions` tables, untouched and unused; a new one has none. No setting belonged to either, so a settings
    file from before loads as it is.
  - "Before you start" no longer names a reviewer, so its text is version 6 and it is shown again.
- Workflows run. A step's `on` lists are carried out ([docs/workflows.md](docs/workflows.md#how-a-workflow-runs)):
  on `enter`, `turn_end`, `comment` and `children_done`, the actions `start_agent` (a turn of the step's named
  agent with the step's prompt file, through the same session and sandbox as any turn), `use_outcome` (the last
  line of the agent's message, exactly `OUTCOME: word`, with one of the step's own words), `wait_for_person`,
  `move_to`, `run_command` (in a sandbox of its own, on the task's last commit, with no network and no sign-in;
  `ok` for 0, else `failed`) and `create_items`. An outcome the step does not have, or none, moves nothing: the
  task waits for you with the reason. Limits: `max_visits` and `on_cap`, 20 moves in a row with no turn between
  them, 100 moves by a workflow for one task, 20 made items an action, 50 for one task, two deep. New:
  `POST /api/tasks/N/outcome {"word": W}` to choose one of the step's words yourself; `workflow` in a task's view
  and `status` on a board's card (waiting, why, the words offered, the last actions); stopping a task stops its
  workflow's command. Everything a workflow does is in the record as `workflow:ORG/ID`, with what set it off.
  After a restart nothing is run again. **Changed:** moving a task into a step now runs that step's `enter` list,
  and making a task runs its first step's. The built-in workflow `simple` has no actions and is as it was. The
  page does not show workflows yet.
- Workflows, first part: the files. A workflow is the steps a task goes through, written by you as one YAML file,
  `workflows/ID.yaml` in an organization's folder ([docs/workflows.md](docs/workflows.md), with a JSON Schema in
  `docs/workflow.schema.json`): steps with a fixed `id`, a free `name` and one of five categories (`backlog`,
  `active`, `waiting`, `done`, `stopped`), and the words that lead from one step to another. Workroom adds no step
  of its own. A file is read as a strict part of YAML (no anchors, aliases, tags or second document), checked whole
  (an unknown key, a step that is not there, an agent that is not a named agent of the organization, a prompt that
  leaves the organization's folder, a command written as one line for a shell), and one that is wrong is said with
  its line and not used. With no file a task is on the built-in workflow `simple` (to do, doing, done, stopped),
  whose steps follow the task as before: nothing changes for a setup from before, and tasks from before are on it.
  A project names the workflow of its new tasks (`workroom config project DIR set workflow ID`, or
  `POST /api/projects/N/workflow`); else they get the organization's `default.yaml`, else `simple`; a task can name
  one (`"workflow"` in `POST /api/tasks`). A task keeps the id and the SHA-256 of the file it was made with and
  follows that version, whatever happens to the file. `POST /api/tasks/N/move` moves a task to a step by hand,
  written to the record as `task.move`; `GET /api/board?project=N` is the project's board. `GET` and `POST
  /api/orgs/ORG/workflows...` list, read, make, change and remove workflows and keep the layout side file
  (`workflows/.layout/ID.json`), each change in the record; `workroom config workflows` lists and checks them.
  **Nothing in a workflow runs yet:** triggers and actions are checked and kept, a move changes the step only, and
  the page does not show workflows yet. New dependency: `yaml-rust2`, to read YAML.
- Organizations: sets of your agents, as folders of plain files you can edit, copy and keep in git. The settings
  folder itself is the built-in organization `default`, so a setup from before works with nothing moved; another is
  `orgs/ID/` beside the settings file, with `org.md` (a header with `schema_version: 1`, `name` and an optional
  `about`, then the standing notes) and `agents/` in the named-agent format. An organization's files hold nothing of
  the machine and cannot widen what the settings allow. A project is in one organization
  (`workroom config project DIR set org ID`, or `POST /api/projects/N/org`); its tasks are started as that
  organization's named agents and no other's, and their author is told the organization's notes as they were when
  the task was made. A wrong `org.md` is said and the organization is not used; one wrong agent file is left out
  alone. `GET /api/orgs` and `workroom config orgs` list organizations and every such file; `POST /api/orgs`,
  `/api/orgs/ID`, `/api/orgs/ID/remove` and `/api/orgs/ID/agents...` change them, each change in the record. New
  record entries about a task or a project carry `detail.org`, and an agent outside the built-in organization is the
  actor `agent:ORG/ID`; earlier entries are untouched. `workflows/` in each organization is kept for workflows,
  which are not built yet. The page does not show organizations yet.
- Local models: an account can name a model server of your own in place of a login (`base_url` and `model` in
  `[accounts.ID]`, for `kind = "claude"`). Claude Code then runs in the sandbox against that server, which must speak
  Anthropic's Messages API (llama.cpp's server, a LiteLLM proxy), with a placeholder for a token and no sign-in
  shown. A task on such an account reaches that one server and no other place. The proxy has a second way out for a
  plain HTTP server: a plain request to the sandbox's own address is joined to the account's server, and a request
  that names a place is refused as before. The address is a scheme, a host and a port only; a `login_dir` beside it
  is refused. A server address that is Workroom's own page (its port, on this machine) is refused when a task would
  start, since the page answers the agent's own requests. An account with an API key is not built yet: no key is taken
  anywhere.
- `GET /api/accounts` gains `usage`, what each account says of its own use: Claude Code's sign-in and its expiry,
  Antigravity CLI's plan quota and reset times (`agy usage --json`, version 1.5.22 or later), and whether a
  local-model account's server answers. Unknown is shown as unknown. Nothing is read from a sign-in, and no task is
  moved between accounts.

- Accounts: a second login of the same agent program on one machine. An account is a table of the settings file
  (`[accounts.work]` with `kind`, `label`, `login_dir` and, if needed, `program`); each kind's own default login stays
  an account named by the kind's word, so settings and tasks from before work unchanged. Claude Code takes a login
  folder per account (`CLAUDE_CONFIG_DIR`), Copilot CLI too (`COPILOT_HOME`); Antigravity CLI has one login per
  machine, and a login folder for it is refused. `agent.kinds` names accounts by their id beside kinds, a named agent
  can name one (`account: work`), and a task chosen to run as an account is shown that account's sign-in file and no
  other. A task whose account was removed does not run. No tool folder may hold any account's login. Workroom still
  opens no sign-in and signs nobody in: `GET /api/accounts` lists each account with whether it is signed in and the
  exact command to run in a terminal, and `POST /api/accounts`, `/api/accounts/ID` and `/api/accounts/ID/remove`
  change the file, each change in the record. Nothing moves work between accounts by itself. The page for accounts
  is not there yet.

- Four things Workroom decided for you are gone; review, checks and the merge are to become steps you place in your
  own workflows. This reverses earlier choices, on purpose.
  - The rule `rules.finish_unreviewed` is removed, with its row in Settings, in the setup steps and in "Before you
    start". Finishing works as it did under `allow`: a task no review approved is finished with "Finish without a
    review". The text of "Before you start" is version 5, so it is shown again. A settings file that still has the
    key is read as before and the line does nothing; setting it again is refused. The variable
    `WORKROOM_RULES_FINISH_UNREVIEWED` is read by nothing.
  - The check is no longer run on a project's base branch: no "Check main" beside the project, no
    `POST /api/projects/:id/check-base`, no `base_check` in the page's state or a task's, no line under a task's
    failing check or in a reviewer's prompt that compares it with the base, and no new `check.base` entries. The
    check command, its prepare step and the folders it carries in are as before, for a task's work. A start removes
    the base branch's earlier results and its check copy from the data folder; the record keeps its entries.
  - Add a project no longer says which programs a project needs (`cargo`, `node` and the like) or that its package
    registries are off the network list. The git and repository checks, the offer to start tracking a plain folder,
    build output that would be committed, and the size are as before.
  - Workroom's note to an author agent no longer asks it to write `DECISION:` lines, names the project's decision
    areas, or tells it to ask first in an area. Lines an agent writes because your own instructions ask for them are
    still read and kept, and the Decisions page and `workroom record decide` are unchanged. An area's "ask first"
    level is now only the tier its decisions are kept with.
- CI keeps Rust's downloaded crates and build output between runs (keyed on the toolchain and the lock file), so a
  run that changes no dependency skips most of the build.
- The page's colours now come from the shared design system, as a pinned copy in `crates/workroom/web/design`
  (`tokens.css` and `DESIGN-SOURCE`), built into `ui.css` in its lowest layer and loaded first by the sign-in page.
  `page.css` uses the system's role names (ground, panel, hairline, ink, muted, dim and the rest) and keeps only the
  shades they do not name; faces and sizes are unchanged. The look is the same except four text greys that move a step
  so each level of text stays apart from the next: in dark, secondary text #cfcfcf to #bbbbbb, quiet text #9a9a9a to
  #939393 and the faintest #6e6e6e to #707070; in light, secondary text #333333 to #3a3a3a. `make design` refuses a copy
  edited here.
- A task can be started as a named agent: the New task form's "As" menu, or New task on the agent's card on the Agents
  page, sets its program, model and mode, and the agent is told the named agent's instructions. The task keeps them as
  they were when it was made, its details say which named agent it was started as, and the record has them in full.
- Quick chats: ask an agent anything without a project. New task offers "No project: quick chat", and the left column
  has a Quick chats list with its own +. A chat starts at once and runs as a task does, in the same sandbox and under the
  same rules, in a scratch folder of its own that starts empty; it picks its agent, model and file edits like a task. Its
  files are kept after each turn and shown under Files. A chat has nothing to review, check or finish; when it turns
  into work, Make it a task opens New task on one of your projects with what was said in the chat. Chats live in a
  repository Workroom keeps in its data folder (`chats`), which is not listed among your projects. Before, the page
  could not start anything without a project.
- A task can run another agent than its project: name more agents in `agent.kinds` (`claude`, `antigravity`,
  `copilot`), and the New task form offers them in an Agent menu. The task's sandbox gets that agent's own program,
  sign-in and network list, with the project's tools and rules. "Before you start" lists each agent offered, so naming
  one asks again. The Model menu lists the models the chosen agent reported, and names the model its default stands
  for. An agent whose program is not installed is left out with a warning instead of stopping the start, and a task
  whose agent is no longer offered gets no check.
- Settings are used without a restart. A running Workroom reads the settings file again whenever it changes: a rule
  holds at once (a stricter one from the agent's next request, even mid-turn; a looser one from its next turn), and
  every other agent setting from the next turn, in a new sandbox. Only the data folder, the address and the port wait
  for a start. "Before you start" asks again only when a change lets agents do more than what was accepted; one that
  only takes away needs nothing. Before, every saved change waited for a restart, and the restart asked again.
- The Sandbox page says what agents can and can't do in the words of "Before you start", with whether it is accepted,
  buttons to change rules, network and folders, and each project that differs from the rest. Settings says that its
  settings are every project's, and its last section, now "Files and projects", says what the data folder and the
  settings file hold and where each project and its tasks' copies are.
- An Agents page. It lists every agent program Workroom knows (Claude Code, Antigravity CLI, Copilot CLI, and an ACP
  program the settings name): whether it is installed and its version, whether it is signed in, the command that signs
  it in and the one that installs it. A program that can say whether it is signed in is asked (`claude auth status`,
  `agy login --status`); Copilot CLI cannot, so the page says whether its sign-in file is there. Workroom still never
  opens a sign-in. The same page makes named agents: an agent program with its model, thinking level, starting mode
  and standing instructions chosen once. Each is a Markdown file in `agents/` beside the settings file, which a text
  editor can change too; each change from the page is in the record. Picking a named agent for a task comes next.
- What an agent says shows as formatted text, as chat programs show it: bold, `code`, lists (nested too), headings,
  tables, quotes and code blocks, in the conversation, its question to you and the Review screen. Before, the Markdown
  showed as written, with its stars and backticks. HTML in it shows as text, only http(s) and mailto links are links
  (they open in a new tab), pictures are not fetched (each is a link instead), and a wide table or code block scrolls in
  its own box. A single line break is kept. What you write still shows as you wrote it.
- A finished task keeps its conversation open. A message to it reopens it: its branch starts again from the tip of the
  base branch, which holds the earlier work, and the agent goes on in the same conversation, told what happened, so
  what it does now is a new change to review and finish. A question that changes nothing leaves the task finished. A
  discarded task takes a message too: its worktree comes back on its branch, with its work. Both are in the record as
  `task.reopen`. Before, the reply box locked once a task was finished or discarded.
- Tasks are called by their titles. The "T2" numbers are gone from the page: the Overview, the board, the left column,
  the task list, the jump box, notifications and the record name the task instead, and a task's header shows its
  project. Addresses (`#task-7`) and branch names keep the number.
- The whole page is now React: Settings, a project's settings, Add a project, New task, "Before you start" and the
  setup steps moved, the last steps of moving the page to React. They look and read as before. The page's hand-written
  `app.js` is gone and its styles are built with the rest into `ui.css`; the sign-in page stays a small page of its own.
- Decisions, the Record and the Sandbox page are drawn by the page's React program, the fifth step of moving the page
  to React. They look and read as before, and each reads afresh when it is opened.
- The Overview, Needs you and Tasks are drawn by the page's React program, the fourth step of moving the page to React.
  They look and read as before. A request card in the Overview reads what the agent asks once per set of open requests,
  and its buttons stay off while an answer is on its way, as in the task view.
- The page's shell (the top bar, the jump box, the left column, a phone's tab bar and More sheet, the toast, the tab's
  title and notifications) is drawn by the page's React program, the third step of moving the page to React. It looks
  and reads as before, and the page's addresses (`#overview`, `#task-7`) are unchanged.
- A task's view (its conversation, the agent's requests and questions, the reply box, Review & finish, the record and
  the details) is drawn by the page's React program, the second step of moving the page to React. It looks and reads as
  before.
- The page loads faster on a phone: its files are sent gzipped (the page's program goes from about 900 KB to about
  280 KB) and kept by the browser between visits. The page's React program now holds its live connection, the first
  step of moving the whole page to React (`crates/workroom/web-app`, built with `make web`).
- A new check, `make test-phone`, taps every tab, button and menu of the page as a finger does, at phone sizes, in
  Chromium and WebKit (Safari's engine).
- On a phone, tapping a task's Review or Chat tab opens it again. The tap landed on the tab's short name, which the page
  did not take as the tab.
- On a phone the page is one frame the size of what shows on the screen, and every bar is a row in it: the header,
  the view, the toast, the reply box and the tab bar. With a keyboard up, the frame gets shorter instead of the
  keyboard covering it, so the header stays and the reply box sits on the keyboard with Send in view; the tab bar steps
  aside while you type. Bars no longer keep room for each other by hand. A task's head on a phone is one line (back,
  number, title, state, Info), and its tabs read Chat, Review and Record. The page takes the screen's safe areas
  (`viewport-fit=cover`), and the sign-in field waits for a tap on a touch screen instead of pulling the keyboard up.
- On an iPhone the page no longer opens zoomed in. Safari zooms the whole page in when a field with text under 16px
  gets the focus, and keeps that zoom after a reload or a sign-in; on a phone every field, the sign-in included, is now
  16px. While you type, the reply box stays above Safari's keyboard instead of under it: the page follows the part of
  the window the keyboard leaves (`window.visualViewport`), and the task's head keeps only its title meanwhile. Chrome
  on Android is told to make the page shorter for its keyboard (`interactive-widget=resizes-content`).
- The check also runs on the project's base branch: when a task starts from (or is updated to) a commit not checked
  yet, when the check changes, and with Check main beside the project. A task whose check fails says whether the same
  check passed where it started, and a reviewer is told, so a base that was already broken is not blamed on the task.
- A check that could not run is told apart from one that failed: a project can set a prepare step (an install, a
  build) that runs first, and when it fails, or the check names a program that is not there (exit 126 or 127), the
  check "could not run" and says the work was not checked. The reviewer is told to judge the work by reading it.
- The reply box is now built on assistant-ui, a React library for chat boxes, with a Lexical input and Radix menus,
  as most agent workbenches build theirs, instead of code written for Workroom alone. `/` commands and `@` files show
  as chips in the message, the menus place themselves inside the window on any screen, and a message the page refuses
  comes back into the box. What it does is unchanged: the same model, thinking and mode menus, attachments, Stop,
  steering and the waiting messages. Its source is `crates/workroom/web-chat`; the built `chat.js` is committed, so
  building Workroom needs no Node, and `make ci` checks that it matches its source. This reverses the page's earlier
  rule of no build step, for the reply box only.
- A check runs on the files of the commit it is recorded with, not on the task's worktree. A file or folder an agent
  or a tool left in the worktree without committing it (an empty `crates/.claude` that broke a Cargo workspace), and
  the agent's own build output, no longer reach the check or change its result. The build output of the task's
  earlier checks is kept beside the commit's files, so a rebuild starts from there; it is removed when the task is
  merged or discarded. A check that needs ignored files it cannot make without the network (installed packages)
  names their folders beside the check command (`node_modules`, `.venv`), and the check carries those in from the
  task's worktree; Add a project says so for a Python, Node.js or Ruby project.
- On a short phone screen (a small phone, or the keyboard up) the reply box no longer slips under the tab bar: the tab
  bar steps aside while you write, the task's head drops its second line, and the box's menus are no taller than the
  room above the box. The page tests now open a running task on five phone sizes, with the keyboard going up and down,
  and fail when anything runs off the side, the box floats or hides, the chat is not at its end, or a menu leaves the
  screen.
- On a phone a task fills the screen above the tab bar: its conversation scrolls on its own with the reply box docked
  under it, so the box no longer floats mid-screen or covers the conversation, and a conversation read to its end
  stays there when the box or the working row grows. The same answer to an agent's request given twice (a double
  tap) is taken once, quietly, instead of showing "this request is allowed already"; a different answer after it is
  still refused.
- A message written while Claude Code works goes into that turn once a tool call ends, as Claude Code does in a
  terminal, instead of waiting for the turn to end; Send now no longer stops the turn. (Other agents still get it
  when the turn ends.) The context ring now shows Claude Code's own count, against the point where it compacts the
  conversation by itself (near 400K on a 1M model), not the model's whole window. On a phone the reply box keeps to
  one row and stays above the tab bar with nothing of the conversation showing under it, waiting messages no longer
  run past its edge, and the task's head is shorter.
- Several messages can wait while the agent works. They go one a turn, in their order, which their arrows or a drag
  changes; each can be changed in place, sent now or removed, and a move or change is in the record. Beside the model
  menu a ring says how full the conversation is ("131K / 200K"), orange from 60% and red from 80%, and its menu
  offers the agent's `/compact`. A turn's own list of models now also replaces the one asked for at start, so a
  program that updated itself shows its new models in every task.
- The model menu is full before a task's first turn: when Workroom starts it asks each agent what it offers, with no
  prompt and no sign-in (Claude Code answers so; Antigravity and Copilot want their sign-in first, so theirs fill at
  the first turn). An empty `.claude` folder that the agent program's command sandbox leaves below the top of the work
  copy (`crates/.claude`, which breaks a Cargo workspace) no longer comes back into the worktree. That includes one
  holding only the program's empty `.cc-writes` folder, and such a folder that came back before is removed at the next
  turn's end.
- The reply box is one box with menus. Model and thinking level are a menu filled from what the task's agent says it
  offers (Claude Code's models and effort levels, an ACP agent's config options), and a change applies from the next
  turn and is written to the record. The mode is a menu too: asks before edits, edits go ahead, or the new plan first,
  in which Workroom refuses every change to a file. `/` lists Workroom's commands and the agent's own, `@` finds files
  of the task's work copy, and text files and pictures (pasted, dropped or picked) go with a message. Enter sends and
  Shift+Enter starts a new line. While the agent works, Send becomes Stop and a message waits in the box until the turn
  ends; Send now stops the turn and sends it next, Edit takes it back. A turn that fails or is stopped holds what waits.
- A task reads as a conversation. What the agent says comes first; its steps between two replies fold into one line
  in words ("Read 3 files, searched once, ran 2 commands"), and open to one line a step ("Read AGENTS.md", "Ran cargo
  test"), with the command or the tool's output a click away. A request and its answer are that step's tag ("waiting
  for you", "you allowed it"), not three more lines. The request card says what the agent wants and why, in its own
  words, with Allow, Always allow… and Deny; the task's header names the project, and the branch and rules moved to
  the details column. The Summary / Normal / Verbose switch is gone.
- A command that only reads files (`ls`, `cat`, `grep`, `head` and the like, also in a pipe) goes ahead without asking
  by default, as the agent's own reading tools do. `rules.read_commands = "ask"` turns that off. "Before you start"
  says so, and its text is version 4, so it is shown again.

- Decisions can be reversed and each area has a level: on the Decisions page a person reverses an agent's decision
  (written to the record as their own decision, naming the agent's entry), and sets how much agents decide alone in
  each area of a project: ask first, decide and report, or decide alone. From the last four weeks' reversals Workroom
  proposes more or less room for an area; nothing changes until the person accepts, and each change is in the record.
- Decisions: an agent reports the choices it makes as it works (`DECISION:` lines with an area, the options weighed,
  the choice, the reason and whether it can be undone), and Workroom writes each to the record as a decision entry
  (tier 2, made and reported), which `workroom record decisions` counts. The new Decisions page shows the count of
  each area, every decision that may not be undone easily, and a random few of the rest, for a period and project you
  pick. A project names its own areas in its settings; with none, agents use their own words.
- A Claude turn keeps going when another Claude session renews the sign-in. The sign-in is shown to the agent through
  a folder of Workroom's, and a renewed one replaces it at once, instead of the turn failing and starting again.
- Build output no longer sets off the sign-in token alarm. Only files that would be committed fail a turn when they hold
  something shaped like a token. A text file that is ignored or build output is removed with a plain note, and a
  binary one is left alone: compiling a program whose tests hold made-up tokens put that text in its build output.
- A follow-up turn costs what it added. Claude Code reports a resumed conversation's cost from its start, and
  Workroom added that whole figure again for every turn after the first.
- Decision entries: `workroom record decide` writes a pick made during a task (area, the options weighed, the choice,
  the reason, a tier, whether it can be undone, and which earlier pick it reverses) into the same chained record as
  every other entry, and refuses a bad one before writing anything. `workroom record decisions [--json]` counts picks,
  reversals and tiers per area per week, and counts nothing when the record does not verify.
- Each release also carries `sbom.cdx.json`, a CycloneDX list of the Rust crates the archives are built from, with a
  signed statement binding it to the archives (`gh attestation verify ... --predicate-type https://cyclonedx.org/bom`).
- "Always allow" is finer and lasts longer. On a command it holds for the words the command starts with (`cargo test`,
  offered as the program and its subcommand, editable), never for a line that does more than run one program (`;`,
  `&&`, `|`, `$(...)` and the like ask again). It holds for the rest of the task or, new, for every task of the
  project. A project's settings list what it always allows, each with Take back. Your rules still win over it.
- The first-project check finds a tool in a tool folder's `bin`, where the agent's PATH looks, so it no longer warns
  that cargo (or another tool) is missing when the agent can run it.
- The jump box is a command menu: focused (or Ctrl K), it lists the open tasks and every place to go and thing to
  do (New task, Add a project, Settings, Record...). Typing narrows it by a task's number, title or project; the
  arrow keys move, Enter takes the marked one, Escape clears and closes, and it says when nothing matches.
- One name, Workroom, in the tab, the sign-in page and the docs. A light look beside the dark one: the page follows
  the system, or the choice made in Settings > General > This browser. The sign-in page uses the app's own colours
  and logo, light or dark as the system is.
- The top bar says "Sandboxed, no network" (or how many places agents reach) and "Record verified", each with a
  popover for the detail, instead of the program's own terms. Notifications are turned on in Settings, and offered
  once when an agent first waits on you.
- Running work looks alive: a pulse on running tasks, and a last row in the conversation with what the agent does
  now, for how long, and Stop. The tab's title and icon count what runs and what waits on you.
- "Before you start" opens with a picture: your machine, the sandbox in it, and the one door to the network. The
  record reads as sentences ("You set commands to Deny"), each entry folding out to what was written, as written.
- Empty views say so with one button (Overview, Tasks, the board's columns). A question with one answer to pick is
  answered with one click. On the board a failed turn is marked as failed.
- On a phone: a More tab with a task finder, the record, the sandbox, settings and Add project; a task's details are
  a sheet behind an Info button instead of a long scroll below the conversation.
- Antigravity CLI and Copilot CLI no longer keep their sign-in in the sandbox for the whole turn: it is shown to the
  program until its conversation is open, then taken out before the prompt is sent, so the agent's tools and commands
  do not find it. The Sandbox tab and "Before you start" say so, and say when it cannot be done (the sign-in on another
  file system than Workroom's data folder). Not yet tried with the real programs.
- An Antigravity, Copilot or other ACP agent that ends its turn without a word now fails the turn ("ended its turn
  without a reply"), instead of showing it as finished with nothing to read.
- A Copilot CLI reply that is only its own error line (such as "Error: You have exceeded your monthly quota") now
  fails the turn with those words, instead of showing as a finished answer.
- Starting and answering a task on a phone: the tab bar has New task, a task's next steps (Finish, Ask for review,
  Retry, Stop) are under its title, and the reply box stays at the bottom of the screen above the tab bar instead of
  after the whole conversation.
- Fixes on a phone: the record and the task list are one card a row instead of columns squeezed to a few letters a
  line, and the projects table stacks its fields; the settings' sections fit on one line; a toast during setup or in
  a dialog no longer shows the tab bar beneath it. Everywhere: "Before you start" no longer shows the word "null" when
  no project has settings of its own, and with no network list set, Settings and setup show the agent's own list
  (such as api.anthropic.com:443) instead of "the kind's", so adding a place keeps the model's host.
- Settings in sections (General, Agent, Network, Rules, Advanced), each setting with a plain label, a line of help and
  its key beneath. Rules are Allow / Ask / Deny buttons, places and folders are lists to add to and take from, and a
  change saves at once with "Saved" on its row; a refused value is said on its row. Project settings show what they
  inherit, with a way back to it. One bar gathers what waits for a restart, with a **Restart Workroom** button:
  `POST /api/restart` starts the program again in place (refused while an agent or a check works), and
  `workroom.restart` goes in the record.
- Lists to choose from (model, file edits, project, setup's rules) are the browser's own select with
  `appearance: base-select`: drawn in the page's colours, a check by the chosen one and a line of help under each
  choice, and no raw values. Browsers without it (Firefox today) show their plain list of the short names.
- Messages from the program are a strip at the bottom that pushes the page up instead of covering it: one line that
  goes after 4 seconds, and errors that stay, whole, with a close button. Dialogs end above it. Saving a setting or
  making a task no longer shows one.
- Other agents: `agent.kind` chooses the agent program, for every project or for one: `claude` (the default),
  `antigravity` (Google's Antigravity CLI, `agy acp`), `copilot` (GitHub Copilot CLI, `copilot --acp --stdio`) or `acp`
  (any program that speaks the Agent Client Protocol itself, with `agent.program` and `agent.args`). Each kind brings its
  program, its sign-in file (bound read-only, never opened) and its network list. Turns run behind the same fence, their
  events show as Claude Code's do, and their permission requests go to your rules by the kind of tool call. These
  agents see the system's certificate list; Copilot CLI installed with npm runs its native program, with no node; a
  script whose interpreter the sandbox does not show is refused before the turn. A first real turn ran with Antigravity
  CLI; Copilot CLI reached GitHub but the account had no quota left: see [docs/agents.md](docs/agents.md).
- Adding a project, made easier: the Add a project dialog and the setup step list the git repositories found under
  your home folder (newest first, with a filter and "look in"), let you click through folders, clone a repository from
  an `https://`, `ssh://` or `user@host:path` address with this machine's own git sign-in, or make a new empty folder. <!-- leak-gate: allow the user@host address form, no real address -->
  A folder git does not track can be added too: the check says adding it starts tracking it with git and names files
  that look like secrets, and the button reads "Start tracking and add". `POST /api/projects/scan`, `POST /api/folders`,
  `POST /api/projects/clone`, `POST /api/projects/new-folder`, and `start_tracking` on `POST /api/projects`;
  `project.clone`, `project.new_folder` and `project.track` in the record.
- "Before you start" reads as a summary instead of a wall of text: what agents can and can't do side by side, your
  rules with their answers, and a short "Good to know"; the paths, the network list with ports and each project's own
  settings are folded under "Show details". The line about the page password is true again now that the page has one.
  The text is version 3, so it is asked once more. `GET /api/consent` gives `text` (`intro`, `can`, `cannot`, `rules`,
  `rules_note`, `projects`, `good_to_know`, `details`) in place of `intro` and `sections`.
- A turn that fails no longer looks like one that finished: the task says "turn failed" in red with the reason, the
  Overview card offers "Retry the turn" (sends the turn's prompt again), and Finish and Ask for review are not offered
  while the task's branch holds no change. `/api/state` and `/api/tasks/ID` give each task's `last_turn` (`state`,
  `outcome`, `ended_ts` of the author's last turn).
- Choose the page password in the browser: `workroom start --host ADDRESS` with no password set no longer refuses to
  start. It prints a one-time setup link (`http://ADDRESS:PORT/#setup=CODE`); the browser that opens it chooses the
  password and is signed in, and the link is used up. Until then a browser elsewhere gets only that page.
  `POST /api/setup`, `GET /api/signin` (whether a password is set); `page.password_chosen` in the record.
- A page password, and a way to listen on the network: `workroom password set | clear | status` keeps an Argon2id hash
  beside the settings file, and `workroom start --host ADDRESS` (setting `host`, `WORKROOM_HOST`) listens on another
  address than 127.0.0.1 only once a password is set. A browser that is not your own on the machine signs in on a
  sign-in page and gets a session cookie; sign-ins go in the record. `POST /api/signin`, `POST /api/signout`.
- Setup on the page: a first run opens seven steps (welcome, the machine's checks, your rules, the network an agent
  may reach, "Before you start", a first project, a first task with ideas to start from), with the settings file
  shown beside them. Rules are chosen in words; the network is a list to add places to and take them off. Settings
  can open the steps again. `GET /api/doctor` gives the machine's checks to the page, as `workroom doctor --json`
  does. The page password is not a step yet.
- The page on a phone: it opens on Needs you, with big buttons to answer each request, what is running below, and a
  tab bar (Needs you, Overview, Tasks, Record) instead of the left column.
- A project's own settings: its network list, tool folders, other read-only folders and rules, in place of the ones
  every project has. They live in the same settings file under `[projects."/path/to/project"]`, are changed with
  `workroom config project DIR set KEY VALUE` or beside the project in the page's Tasks view, are written to the record,
  and are used from the next start. A project's check command runs with its tool folders. "Before you start" names each
  project that has settings of its own; with none, its text is as before and nobody is asked again.
- Review & finish: a task's change on one screen, as the person reads it before finishing: the files with their line
  counts, one file's diff (or all) with old and new line numbers, the second agent's review with a box to send it
  back, how it was tested (the project's check, and whether it ran on the commit that was read), the task's last
  record entries, and a bar whose Finish names the commit that was read.
- A task on the page is a conversation: what you sent under your name, what the agent said with its steps as rows,
  Workroom's setup steps in a box, and the agent's requests as cards with a reason box for a deny. Summary, Normal and
  Verbose say how much shows. A panel beside it shows the task's facts, where it stands, the files changed so far,
  the wall around the agent, and the task's buttons. `/stop`, `/review`, `/finish` and `/update` work in the
  follow-up box.
- The page has a new shell: a dark theme, a left column (Overview, Needs you, Tasks, Record, Sandbox, Settings, and
  every task under its project) and an Overview home: what each waiting agent asks, answered in place, what is running
  and what it did last, the last steps from the record, and a board. Finishing a task is called "Finish" on the page.
  `GET /api/state` now gives each task `state_ts` and `activity`. A project's check command is set in the Tasks view,
  under Projects; "notify me" sits in the top bar.
- README: the system packages to install, building from a fresh clone, and how to open the page from another computer
  through an SSH tunnel (same port on both sides).
- The release workflow: a tag `vX.Y.Z` on `main` builds and tests archives for Linux on x86-64 and ARM64, with
  `SHA256SUMS` and build provenance, into a draft release. `make dist` makes the same archive locally. The README says
  how to install one.
- A check command per project, set beside the project on the page. After each turn that moved the task's branch, the
  program runs it on the new commit in a sandbox of its own (no network, no sign-in, 15 minutes at most), shows the
  result on the task, tells a reviewer of that commit, and writes it to the record. "Run the check" runs it again.
- What waits on you: the tab's title counts the requests and questions that wait on you, and "notify me" in the header
  turns on a browser notification for each new one and for each task that becomes ready for you, while the page is not in
  view. `GET /api/state` lists them under `waiting`.
- Faster record: an entry is added by reading only the end of the record, so adding one costs the same however long
  the record is. The page's repeated record check is answered from the last check while nothing changed, and it is not
  asked while the page is hidden; the record button still checks the whole record.
- Stop ends a sandbox that was still being set up when it was pressed, also on a machine without a systemd user session.
- `workroom doctor`: checks the machine, starts a sandboxed program to be sure, and prints the fix for each problem,
  Ubuntu's AppArmor restriction on bubblewrap included. `workroom start` will not start while a check of the machine
  fails.
- "Before you start": what an agent can reach, in plain words, on the page and in `workroom setup`. No agent starts until
  it is accepted, the acceptance is in the record, and it is asked again when a setting widens what an agent reaches.
  `workroom consent show | accept VERSION | withdraw`.
- A settings file, `~/.config/workroom/config.toml`, behind the environment variables: `workroom config`.
- Your rules: `rules.edits`, `rules.commands`, `rules.other_tools` (allow, ask or deny) and
  `rules.finish_unreviewed`, in the settings file and the Settings panel. The defaults are what Workroom did before.
  "Before you start" (now version 2) lists your rules instead of fixed lines, and asks again when they change.
- A Settings panel on the page: every setting with what decided it, changed and saved to the same file, checked as
  `workroom config set` checks it, and written to the record. A change is used from the next start.
- A task's commits leave out build output (`__pycache__`, `node_modules`, `.pytest_cache`, `.mypy_cache`, and `target`
  in a Rust project) that the project does not track, and the session says which folders were left out.
- A first-project check on the page: before a folder is added as a project, Workroom shows what a task's copy will
  hold and what will go wrong in it (uncommitted changes, build output that would be committed, size, missing tools,
  unreachable package registries, `CLAUDE.md`). `POST /api/projects/check`.
- `workroom setup`: the checks, the settings and "Before you start", in a terminal.
- The publishing checks: git hooks, CI, and the written path from a change to a release.
- The tamper-evident record, and `workroom record` to check one.
- The rules for the environment an agent starts with, and for starting one without a sandbox.
- Files in and out of an agent's work copy: no link followed, no git metadata back, nothing changed by a copy that fails.
- The sandbox: an agent's session behind bubblewrap, with no network unless a relay socket is given.
- How the parts fit, the decisions behind them, the roadmap, and instructions for coding agents.
- The network proxy: a sandboxed agent reaches the places on its list and nothing else.
- The git a task needs: its own worktree and branch, commits, the diff, and a merge that takes the commit that was read.
- The rules for the agent program: what it is shown, what it may do without asking, and a wall around its sign-in that is not proven yet.
- `workroom start`: tasks, agent sessions in the sandbox, questions, review and merge, from a page in the browser.
