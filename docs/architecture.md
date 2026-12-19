# How it fits together

Workroom runs coding agents on your own machine and leaves the decisions to you. An agent works in a sandbox on a
copy of your files. What it wrote comes back through one checked path, and you read the diff before it is merged.

## The path of a task

0. Once, before any agent starts: `workroom doctor` has found what the sandbox needs on this machine, and you have
   accepted "Before you start", which says what an agent can reach. Both are in [first-run.md](first-run.md).
1. You describe a task for one of your git repositories. It gets a branch and a git worktree.
   The worktree starts from the base branch as your repository has it, which may be older than its remote. So once
   the worktree is made, and again when Update from the base runs, Workroom fetches the one remote branch the base
   follows (its upstream, else `origin`'s branch of the same name) on a thread of its own, with your own git sign-in,
   no hook, no question and a 10-second limit (`engine/base_remote.rs`, `worktree::fetch_upstream`). When the base
   is behind it, the task says so in its conversation (`task.base_behind`). The fetch writes only that branch's
   remote-tracking ref (`refs/remotes/...`): no tag, no other branch, never one of your branches, and nothing is
   merged or reset by the look. The note has an Update button: pressed, Workroom fetches again and moves the base
   forward to the remote branch as a fast-forward (`worktree::fast_forward`, as `git pull --ff-only`): refused
   while a rebase or bisect is on it, or where a change not committed would be overwritten; moved in the worktree that
   has it checked out with `git merge --ff-only` and no hook, else as the branch only, from the commit just read
   (`project.base_update`). Where the base has commits of its own the remote lacks (work finished into it here, not
   pushed yet), the remote branch is merged into it instead, in the project folder, with a merge commit under the
   person's name and no hook (`worktree::bring_up_to_date`, as `git pull --no-rebase`; `project.base_merge`): its own
   commits stay; a conflict is taken back and named. Then the task is updated from it: at once when its
   work is at rest, else when its turn ends. Update from the base asked for while a turn runs waits the same way
   (`tasks.update_after`, `task.update_waits`, `engine/update_waits.rs`): it is made where a waiting message would go,
   before that message, and after a restart of Workroom. `base.check_remote = "update"` does that by itself before a task's worktree is made and before Update
   from the base merges, and says why where it cannot. A fetch that fails is a quiet record entry
   (`task.base_fetch_failed`) and holds up nothing. A repository whose base follows no remote does nothing;
   `base.check_remote = "off"` turns the look off.
2. The worktree's files are copied into an empty work copy, without git metadata. Where the file system can
   (Btrfs, XFS), a file's blocks are cloned copy-on-write instead of read and written: still a file of its own, which
   an edit on either side does not reach; elsewhere the bytes are copied.
   Git in the sandbox reads a view of the repository instead (`worktree::view`, `engine/git_view.rs`): a git folder
   of Workroom's own, outside every folder the sandbox can write, with no objects of its own (it reads the
   repository's object folder), the repository's branches, remote-tracking branches and tags, the task's branch at
   the commit the work copy holds, an index of that commit, and settings written by Workroom alone (the work tree is
   the work copy; no hook, monitor or other program; none of the repository's own settings, so not its remotes or a
   sign-in written in one). The sandbox is shown the view and the object folder read-only at their own paths, and
   `GIT_DIR` names the view, so `git status`, `diff`, `log`, `ls-files` and `blame` work there and a `git add`,
   `commit` or `config` fails with "Read-only file system". The view is brought to the task's commit before each
   turn, in place. A check gets the same view of the commit it checks, named by a `.git` file at the top of its work
   copy (written before anything runs there, and never taken back), so a test that makes a repository of its own is
   not sent to it. A quick chat gets none: its repository holds every other chat. The view shows the repository's
   whole history, as `git log` in the project folder would; "Before you start" says so. A test in
   `crates/workroom/tests/flow_git_view.py` holds it.
3. The agent program starts in the sandbox. It sees the work copy and not the worktree or your home folder. It is
   Claude Code, driven through its own command-line stream, or another program that speaks the Agent Client Protocol
   itself, such as Antigravity CLI, Copilot CLI or Hermes Agent ([agents.md](agents.md)). Claude Code's wall
   (`agent/src/wall.rs`: managed settings, and a hook asked before every tool call) keeps its file tools from its
   sign-in and keeps them from writing its own settings folder, so an agent cannot change its own rules. The one file
   they may write there is plan mode's plan: `plans/NAME.md` in the session's folder, a plain file with one name, from
   which the program reads nothing but the plan it shows the person.
   The agent's own folder (its home folder, or Claude Code's `CLAUDE_CONFIG_DIR`) is a folder of the session's that
   the sandbox shows writable. What Workroom does there between turns (removing settings files the agent wrote for
   itself, putting back the link to its sign-in, making Hermes' state folder) is done by handle, one name at a time:
   a link the agent left in place of a folder is removed, never followed (`engine/session.rs`, `login_folder`), so
   nothing outside that folder is removed or changed by it. A test in `crates/workroom/tests/flow_hermes_flow.py`
   holds it.
   A file the person attaches to a message that is neither text nor a picture (a PDF, a spreadsheet) is written by
   Workroom into the work copy, as `.workroom/attachments/NAME`, when the message's turn begins, and the message says
   that path. The same rule holds: each folder on the way is opened by handle without following a link, and the file
   is made new, never written through a link or over another file, so a link the agent left there makes the save fail
   and writes nothing elsewhere (`engine/composer.rs`, `save_docs`; a unit test holds it). Its name keeps only its last
   part. Nothing is converted or opened on the host. The folder holds an ignore file of its own, so the file is in no
   commit.
4. Its network is one socket. A proxy on the other side passes connections to listed places and refuses the rest:
   the list of the agent the task runs. An agent chosen for one task (`agent.kinds`) gets its own list, never the
   project's list for another agent. A listed name is never joined to an address of this machine, a link-local one
   (where a cloud answers metadata requests) or a multicast one, whatever DNS says the name is: only an address
   written in the list reaches those, and `localhost` (or a name under it) reaches loopback alone. A list that names
   this page's own port is refused when the session would start (409), as a model server on it is (below). Both have a test (`crates/proxy`, `crates/workroom/tests/flow_local_models.py`).
   A task chosen to run as an account, a second login of the same program
   ([agents.md](agents.md#accounts)), is shown that account's sign-in file and no other. A task that runs as a
   local-model account ([agents.md](agents.md#local-models)) reaches the person's own model server and no other
   place, and is shown no sign-in. A task that runs as an account with an API key
   ([agents.md](agents.md#api-keys)) reaches the one place the key is for, through the proxy, which adds the key
   outside the sandbox; the sandbox holds a placeholder.
5. The page shows what the agent says, and you answer what it asks. A request to use a tool is decided by one gate
   (`engine/gate.rs`), whether Claude Code's stream or an ACP agent asks it: a request that names the sign-in is
   refused first, then one the settings as they are now cannot be read for, an edit in plan mode and a change in a turn
   that may only read; the rules and your grants decide the rest, and what they leave is asked of you. Each decision
   is written to the record the same way for both (`permission.rule`, `permission.ask`). Tests in `engine/gate.rs` and
   `crates/workroom/tests/flow_acp_flow.py` hold that both protocols are refused and recorded alike.
6. The work copy is read back into the worktree, and the program commits it on the task's branch, leaving out build
   output such as `__pycache__` that the project does not track. If you gave the project a check command (`make test`,
   a linter, anything that ends with 0 when the work is fine), the program runs it on that commit, in a sandbox of its
   own with no network and no sign-in, and shows you the result (or only when you ask, if the project says so). The
   check gets the commit's files, not the worktree: nothing the agent or a tool left there and did not commit, and
   none of the agent's build output. Only the build output of the task's earlier checks is kept beside them, so a
   build need not start from nothing each time; a task's first check starts from the build output of the check copy
   of the project's task you merged last (kept at that merge, given as second names of its files, never written
   through: whatever made it is code you merged, which the new task starts from). What the check carries in from a
   worktree is never passed on. A prepare step that fails, or a program that is not there, means the check could
   not run: that is not a failure.
   The check runs on a task's work only, never on a branch of your own, and nothing is merged or refused because of
   its result.
   By default the agent program ends with its turn, so nothing of the agent runs between turns. With
   `agent.warm_minutes` set ([agents.md](agents.md#keeping-agents-ready-between-turns)), a program whose turn went
   well is kept for the next turn of the same session instead, held still: before the work copy is read back, every
   process of the sandbox is stopped with `SIGSTOP`, which no process can catch or ignore (`fence/src/pause.rs`).
   Behind bubblewrap the process tree is the whole sandbox (a process namespace of its own, and no namespace can be
   made inside it), so nothing there writes the work copy while it is read back, reaches the network, or runs at all
   until the next turn lets it go on. The rules are asked at every request as in any turn, and the sign-in is taken
   out between turns as it is after any turn (an ACP agent is not shown it again: its conversation is open). The
   program goes on only for a turn started with every same word, rules, model, thinking level and mode, in the same
   conversation, in the same sandbox; anything else ends it and starts one afresh. It also ends with its sandbox
   (a change of the settings it was made from, the branch moved by anything but the agent's own commit, `Update from
   main`, Finish, discard, a restart), when the turn that kept it failed after all, after the minutes set unused, and
   when more than four are kept (`engine/warm.rs`). A unit test in `fence/src/pause.rs` and
   `crates/workroom/tests/flow_warm_turns.py` hold that a held sandbox writes nothing.
7. You read the diff, and merge it or discard it. Workroom runs no review of its own: an agent that reviews is a step
   of a workflow the person writes ([workflows.md](workflows.md)), an agent like any other, with no boundary of its
   own.
   After a merge the task's worktree is removed, and its branch deleted only when the base branch holds its last
   commit and no worktree has it out (`engine/tidy.rs`); a worktree with anything not committed in it stays, but
   for build output that a task's commits leave out anyway (a `__pycache__` a test run wrote, say). Tasks
   merged earlier are looked at the same way after a start and once a day (`workroom.tidy`). The diff of a task
   whose worktree is gone is read in the project folder; a message to it makes worktree and branch again from the
   base branch. A discarded task's worktree is removed and its branch kept, since its work is nowhere else.
   For a project whose remote takes work by pull request, Review & finish also offers Push branch and Open draft PR
   (`engine/publish.rs`): `git push REMOTE BRANCH`, and for the second `gh pr create --draft` after it, run on this
   machine outside the sandbox, in the project folder, as the person would type them there, with their own git and gh
   sign-in and their own git hooks (a pre-push check is theirs and is not gone around; the worktree is never the
   folder they run in, so no hook is read from the agent's files). Only the person's press starts them: the page shows
   the exact lines first, and the server runs them only when the lines sent back are the ones it would run now. No
   workflow action or agent tool starts them, and an agent cannot reach the page. Each run is written to the record
   (`task.push`, `task.draft_pr`) with the commands, how they ended and the end of what they printed. Nothing asks a
   question (a sign-in that needs one fails), and a run is ended after 10 minutes.
   A project may have a command for after Finish (`engine/after_finish.rs`), which only the person sets, in the
   project's settings (`project.after_finish`): once a Finish has merged, Workroom runs it in the project folder, on
   this machine, outside the sandbox, as the person, with Workroom's own environment and the task, branch, base, merge
   commit and project in `WORKROOM_*` variables. Finish's confirm names it first; no workflow action or agent tool
   starts it or sets it. It runs the merged work as it is (a Makefile the task changed runs as changed), which the
   person read before pressing Finish. It runs outside Workroom's own processes (a `systemd-run --user` unit where the
   user manager is there, else a process group of its own), writes what it prints and how it ended into a folder of
   Workroom's data, and the Workroom running when it ends says it in the task's conversation and the record
   (`task.after_finish_start`, `task.after_finish`), also when the command restarted Workroom itself. It is ended
   after an hour. A test in `crates/workroom/tests/flow_after_finish.py` holds that it outlives a stop of Workroom.
   One that did not end well offers Run it again (`POST /api/tasks/N/after-finish`, the person's button only): the
   project's command as it is set now runs on the merge commit of the task's last Finish, read from the record's
   `task.merge`, and is refused while a run of the task has not ended.
   The same daily look forgets the raw lines to and from agents' programs (`frames`) older than 30 days; the
   events a task's conversation is read from stay.

Each step goes into the record. [record.md](record.md) lists every action an entry can name, with what the page says
for it.

A quick chat is a task with no project of the person's. Workroom keeps one repository of its own for them, `chats` in
its data folder, made on the first chat with one empty commit, and not listed among the projects. Each chat is a task
of it: steps 2 to 6 are the same, so the agent has the same sandbox, network and rules, on a work copy that starts
empty. Step 7 is not there: a chat is never checked, updated or merged. A chat that turns into work is carried
into a new task on one of the person's projects, whose prompt holds what was said in the chat; the files stay with
the chat.

A team chat is one conversation between the person and two to six named agents ([team-chats.md](team-chats.md)).
Each of its agents speaks in a quick chat of its own, so each runs with the same sandbox, network and rules as any
chat; the team chat only decides whose turn it is (the agents a message @mentions, in order) and tells each agent
what was said since it last spoke. It gives no agent anything a quick chat does not have.

## The parts

| Where | What it does |
|---|---|
| `crates/ledger` | The record: one JSON entry per line, each holding the hash of the one before |
| `crates/store` | A second copy of those hashes in SQLite, so that a shortened or rebuilt record shows |
| `crates/fence` | The sandbox, files in and out, and the environment an agent starts with. Its program is `workroom-fence` |
| `crates/proxy` | The one way out to the network: tunnels to listed places, for a local-model account the one model server, for an account with an API key the one place its key is for (over TLS the proxy speaks, with the key's header set), and a count of what passed and what was refused. One path, `/.workroom/`, goes to no place: the proxy answers it with Workroom's own function (messages between agents) |
| `crates/worktree` | The git a task needs: its own worktree and branch, commits, the diff, and the merge |
| `crates/agent` | The agent program: which kinds there are and what each needs, how it is shown in the sandbox, what it may do without asking, and the wall around Claude Code's sign-in |
| `crates/workroom` | The command line, and `workroom start`: tasks, sessions, workflows, merges, and the page with its HTTP API. Also the first run: `setup`, `doctor`, `consent` and `config`, and the page password, `password` |

The top of each source file says what it promises and what it does not.

### The HTTP API's answers

The page's HTTP API (`crates/workroom/src/api/`, which hands each request to the engine) answers JSON. A request
that is carried out answers 200; a change answers `ok: true` beside what it changed (the settings requests, with the
whole settings view). A refusal answers `{"error": WORDS}`, words for a person, sometimes with `api` beside them for
a program, and its status says what was wrong (`engine::not_found`, `bad_input`, `conflict`):

| Status | When |
|---|---|
| 400 | The request is wrong as sent: a body that cannot be read, an id in the path that is not a number, a value that is refused, or a thing the body names that is not there (`there is no project 9`) |
| 403 | It is not taken from where it came: another site (a change, or any request of the API that the browser says another site's page sent), or a setting the page does not change |
| 404 | The path is no request of the API, or the thing the path names is not there: `there is no task 5`, `there is no organization "news"` (a text id in quotes). A read that names its thing in the query, as `GET /api/orgs/ORG/prompts?path=P` does, counts it as the path |
| 408 | The request did not arrive in time: its head within 10 seconds of the connection, its body at some 16 KB a second (10 seconds at least), so that slow senders cannot hold every connection |
| 409 | The request is right but cannot be done as things are now: an id taken, a thing in use, a file that cannot be used |

Named agents are the one thing made with an id that is not refused when taken: their id is made from their name, so
a second agent of one name gets `-2` ([agents.md](agents.md#named-agents)).

Who the page answers without its password (`api/mod.rs`, `own`): a program of the user who started Workroom, by the
kernel's table of sockets, whose request is addressed to `127.0.0.1` or `localhost` at the page's port and carries
no header a proxy adds (`Forwarded`, `X-Forwarded-For`, `X-Forwarded-Host`, `X-Real-IP`). Every other request signs
in with the page password, or is refused when there is none. What holds the door before a request is let in:

- **A large body is for a request let in alone.** A request's body is read before it is answered, so one that is
  not this user's own by that same rule, and comes from no browser signed in now, may send at most 16 KB (a
  password or a setup code). A proxy of this user's, or a name made to point at 127.0.0.1, gets no more. A test in
  `api/tests.rs` holds it on the function `handle` uses.
- **No one address holds every connection.** At most 256 connections are served at once; one more is closed
  unanswered. An address other than this user's own programs on this machine holds at most 32 of them (an IPv6
  address is counted by its /64, the block one network is given), and all such addresses together at most 224, so
  32 are kept for the page on this machine. A request's head must arrive within 10 seconds and its body at a
  steady pace (the 408 above), so a slow sender gives its connection back. What this does not hold: a proxy in
  front of Workroom that runs as this user on this machine is counted as this user, so whoever it serves shares
  the room kept for this user; the proxy's own limits are what hold them apart. A test in `api/tests.rs` holds the
  shares.
- **Wrong passwords are checked only so often.** Each address gets 5 tries a minute and 30 an hour, all addresses
  together 300 an hour; past that a sign-in (or a setup code) is answered 429 unchecked. An IPv6 address is counted
  by its /64, so the many addresses of one network are one guesser. A right password is not counted. This user's
  own browser on this machine needs no password and is never stopped by any of it, so the person can always reach
  the page there (or run `workroom password set`). What this does not hold: behind a reverse proxy on this machine
  every browser it serves comes from the proxy's address, so they share one address's tries, and one stranger's
  wrong guesses make the others wait too. Workroom does not take the proxy's `X-Forwarded-For` as the address: it
  has no way to know which proxy to believe. Tests in `api/tests.rs` hold it.
- **A signed-in browser holds its key in a cookie the page's scripts cannot read** (`HttpOnly`, `SameSite=Strict`,
  for 7 days). What this does not hold: browsers keep cookies by host, not by port, so the browser also sends that
  cookie to any other web server on the same host name or address, at any port, and one run by someone else could
  keep it and use the page as the person until it ends. Reach the page from other devices only at a name or address
  that serves nothing else you do not trust, or through HTTPS on a name of its own.
- **The page is served over HTTPS when it listens beyond this machine** (`https.serve = auto`; `crate::https`,
  `api/conn.rs`). The same port takes both: a connection whose first byte starts a TLS handshake is answered over TLS
  (1.2 or 1.3, rustls), any other as plain HTTP. Plain HTTP is answered only to this user's own browser at
  `127.0.0.1`, to a hook, and for the pages that help a device trust the authority (`/https`, `/workroom-ca.crt` and
  their style sheets); a `GET` from anywhere else is sent to the same path over HTTPS (308) and any other method
  is refused (403), so a password is not sent in the clear by mistake. Over TLS the session cookie is `Secure`. The
  certificate is the person's own (`https.cert`, `https.key`) or one Workroom's local authority signs, made the
  first time in `https/` beside the settings file: a folder only this user may enter, the authority's key and the
  machine's key readable by this user alone. The authority may sign certificates and nothing below it may
  (`pathlen 0`); the machine's certificate is good for 397 days, for server use only, for `localhost`, the
  loopback addresses, the host name and `NAME.local`, the machine's own addresses and `https.names`, and is signed
  again at a start when those names change or fewer than 30 days are left. These settings are set from the terminal
  only and read at the start. What this does not hold: a device that trusts the authority believes any certificate
  signed with its key, for any name, so whoever can read `https/authority.key` (this user, or root) can pretend to
  be any site to that device; the authority is not limited to this machine's names (browsers do not all honour such
  limits). The certificate offered at `/workroom-ca.crt` comes over plain HTTP, so the person must compare its
  SHA-256 with the one `workroom start` printed before trusting it. The ring crypto provider is used, without the
  post-quantum key exchange rustls' other provider has. Tests in `https/tests.rs` and the flow part `https` hold it.

The record (`crates/ledger`, `crates/store`) is written one entry at a time under a lock: the entry is put down in the
database as intended, with its whole line; the line is written to the file and flushed to disk; then its hash is copied
to the anchor table, which ends the intent. An append that fails after its line was written (the flush, or the anchor
copy) cuts the file back to where it ended and ends the intent, so that the action the caller then gives up is not taken
in by the next write as one that happened. `workroom record verify` names every line that does not fit its hash, the one
before it, or the anchor copy. Workroom repairs one thing only, the entry it was writing itself when it was stopped (a
crash, a kill, the power going), and only on its next write, which is the `workroom.start` entry when it starts again: a
whole line that is the intended one gets its anchor row (zero bytes after it, which a power loss can leave where the
file grew but its end did not reach the disk, are cut), and a line cut short whose bytes are the start of the intended
one (and perhaps zero bytes after, or only zero bytes), right after the line the intended entry chains to, is cut from
the file and kept beside it as `ledger.ndjson.cut-N` (`.cut-N.2` and on when that name is taken, so an earlier cut is
never written over). Either way a `record.repair` entry says what was done. A line the database did not put down as
intended is never taken in or cut, so damage anywhere else, a line added by hand at the end included, stays for `verify`
to name. This is what databases and other logs do with a record cut short at the end (SQLite and PostgreSQL write-ahead
logs, etcd, Kafka, Redis, immudb), with the bytes kept as etcd keeps them. It does not guard against someone who can
change both the file and the database: the anchor copy never did.

Once a day (`backup.rs`, from the clock thread) Workroom backs up what it could not make again: the record copied while
the record's lock keeps appends out, and the database after, without the lock, with SQLite's `VACUUM INTO`; the anchor
rows of entries appended meanwhile are taken out of the copy (rows are only ever added), so the two agree as of one
moment, and appends are not held up for the database's copy. With them goes the settings folder; keys stay out, as each
is promised to be in one file only. The settings folder and the data folder are compared by their real paths, so a
settings folder that holds the data folder leaves it out however it is named (a relative `WORKROOM_CONFIG`, a link), and
when the settings file is in the data folder itself only it and the organizations, named agents, workflows and prompts
beside it are copied. Links are not followed, and a settings file over 16 MiB or a settings entry that cannot be read is
left out, the rest still backed up; the `workroom.backup` entry names what was left out and why. No backup is begun
without room on the disk for the database's copy. A backup is written as `.partial-NAME` (any left by a stop is removed
by the next) and renamed when whole, into `backups/` of the data folder, folders and files readable by their owner only;
it is a data folder of its own, which `workroom record verify --home` checks. The newest `backup.keep` (7) are kept, the
one just made always among them; a backup dated later than now (made while the clock was wrong) neither puts off the
next one nor counts as recent in `GET /api/health`. Projects are not in it: they are the person's repositories and hold
every task's branch.

The page checks the record every 20 seconds while it is open. That check goes on from the last one that found the
record intact (`report::verify_since`): when every byte that check read is still there unchanged (a SHA-256 of them,
read again each time) and the anchor copy holds the same entries up to there, only the entries added since are worked
out, from where the chain stood. Anything else, and every entry is worked out again. Either way the answer is the one
`workroom record verify` gives, so an edit anywhere, of any size, is still named at the next check; what is saved is
working every earlier entry out again (about a second for 100,000 entries, 45 MB, against some 60 ms to read and hash their bytes).
"Check it all again" on the page, and the command, always work out every entry.

The Agents page (`engine/agents_page.rs`) runs each agent program on the host, outside the sandbox, when the page asks:
its `--version`, and its own question "am I signed in?" where it has one (`claude auth status`, `agy login --status`).
Each runs with the person's own home folder, as the program would in their terminal, in the system's temporary folder,
with no input, for at most 15 seconds; no prompt is sent and no model is called. Of Claude Code's answer only whether it
is signed in, how, and until when are kept; its account is dropped. Copilot CLI has no such question, and keeps the
account it signed in, and on a machine with no keyring the token too, in its own state file (`config.json`, JSON with
comment lines): Workroom reads only that file's shape, whether it names a signed-in account and whether a token entry
for it is there and not empty (`engine/copilot_login.rs`). A token's characters are skipped over as the file is read,
never copied out or kept, the bytes read are overwritten with zeros before they are let go, and the account's name is
compared and dropped. No other sign-in file is opened. What each program said is kept in memory a short while
(`engine/said.rs`): a version until the program's file changes, a sign-in for 30 seconds or until its file changes,
what an account says of its use for a minute, shown while it is asked again in the background. "Check again" asks
everything again at once.

An account (`agent/src/accounts.rs`, `engine/accounts.rs`) is an agent program with the folder it keeps one login in,
written in the settings file; each kind's default login is one without being written. An account of an open ACP agent
(`acp`) is a named profile of a program Workroom does not know: its program, words, network list and sign-in file are
its own, and it is given nothing that the settings set for `agent.kind = "acp"`. Workroom keeps to four things
about them. It never copies, collects or passes on a sign-in: a person signs an account in with the program's
own command, in their own terminal or in one Workroom runs for them from Accounts (`engine/program_runs.rs`: the
program's fixed sign-in, update or install words only, on this machine, outside the sandbox, with no display so it
prints a link and a code; what it prints is kept in memory, not in the record or a file), and to ask "am I signed
in?" Workroom sets the account's folder
(`CLAUDE_CONFIG_DIR`, `COPILOT_HOME`) for that one run of the program. A task runs as the account it was made for or
not at all: its sandbox is shown that account's sign-in file, in the same place and behind the same wall as the default
login's, and a task whose account is gone does not start with another login. Every agent, whichever account it runs
as, is refused a tool folder or a read-only bind (`agent.extra_ro`) that holds or lies in any account's login folder,
any kind's default sign-in or a folder of the home folder that holds keys (a folder of downloaded packages in one, such as
`~/.cargo/registry`, may be shown), checked again before every turn. Such a bind lands in the sandbox's home folder
(`/tmp/home`), never in an agent's own folder, which the sandbox lets it write; an agent whose `HOME` is its own folder
is given the tool's variable for the place (`CARGO_HOME`, `RUSTUP_HOME`, `npm_config_cache`,
`PLAYWRIGHT_BROWSERS_PATH`), and only for a tool a bind is there for. And Workroom moves work between accounts only
where the person listed accounts to go on with when one reaches its usage limit (`agent.fallback`, off by default),
and spreads no work otherwise. A login folder is checked by its name and by where links lead (inside the home folder,
outside the data folder and every project), not by looking into it; the same holds the other way round, so a folder
that holds or lies in a login folder is not added as a project or started with git, and an account written by hand
into a project Workroom knows leaves the settings file unused. The same holds for every sign-in file: an account's,
one set by hand (`agent.login_file`), and each kind's default one. Found when Workroom starts (a project added
before the rule), an account whose login folder is in a project is not used, and the settings say why: no task runs as
it until its login is moved. Named agents (`agent_files.rs`) are Markdown files in
the `agents/` folder of their organization; they choose among what the settings already allow and widen nothing. A task started
as one keeps a copy of its instructions in its own row, so what its author agent is told cannot change under it; they
are the person's words.

An organization (`orgs.rs`, `engine/orgs.rs`, [agents.md](agents.md#organizations)) is a folder of plain files in the
settings folder: `org.md`, with a short header and the standing notes its author agents are given, and `agents/` with
its named agents. The settings folder itself is the built-in organization `default`, so a setup from before works with
nothing moved; others are in `orgs/ID/`. Workroom keeps to four things about them. The files hold nothing of the
machine and cannot widen what the settings allow: a header has a closed set of keys (`schema_version`, `name`,
`about`), none for a sign-in, a rule, the network or a folder, and a file with another key is refused whole. A file
that is wrong is said and not used, never half-used: a wrong `org.md` takes the whole organization out of use, a wrong
agent file that agent alone. A project is in one organization, by the key `org` of its table in the settings file,
which gives its agents nothing more to reach or do; a task is made in its project's organization, started only as one
of that organization's named agents, and keeps the organization's id, name and notes in its own row, so they cannot
change under it. And the record says where each step belongs:
from this version on, every entry about a task or a project, and every entry that changes an organization or its
agents, has the organization's id as `detail.org`; an agent at work outside the built-in organization is the actor
`agent:ORG/ID`. Earlier entries are not rewritten: an entry with no `detail.org` is from before, or is about the
machine. (Each entry's own top-level `org`, which the record has had from its first entry, is still `local` for
every entry of this machine: it names the installation, not one of the person's organizations.)

A goal (`goals.rs`, `engine/goals.rs`, [goals.md](goals.md)) is a file in an organization's `goals/` folder: what work
across its projects is for. It holds the same closed kind of header (`schema_version`, `name`, `about`, `status`) and
notes, and nothing of the machine. A task is put in a goal of its own organization by the person (made in it, or
moved), or by being made by an item that is in one; it keeps the goal's id, name and notes in its row, and its agent
is told them after the organization's. A goal gives a task nothing more to reach or do, except with
`messages.reach` `goal` (below), which "Before you start" names.

A workflow (`workflows/`, `engine/workflows.rs`, [workflows.md](workflows.md)) is one YAML file in the
`workflows/` folder of an organization: the steps a task goes through, written by the person. Workroom has no steps
of its own to add; with no file a task is on the built-in workflow `simple`, whose steps follow the task's state as
it was before. What is promised of them:

- **A workflow file holds nothing of the machine and cannot widen what the settings allow.** Its keys are a closed
  set, none for a sign-in, a rule, the network or a folder, and a file with another key is refused whole. A step
  names an agent by the id of a named agent of the same organization, and a prompt by a `.md` or `.txt` file whose
  real place, links followed, is inside the organization's folder (for the built-in one, whose folder is the
  settings folder, not under its `orgs/`). The file is read as a strict part of YAML
  (`yaml.rs`): an anchor, an alias, a tag or a second document refuses it, so what a file says is what it shows.
- **A file is used whole or not at all.** One that is wrong is said, with the line and the step, and no task is made
  on it; the organization's other workflows still load. A text sent over the API is checked before it is written,
  and written exactly as it was sent.
- **A task follows the version it was made with.** Its row holds the workflow's id and the SHA-256 of the file as it
  was then; the text and its parsed form are kept in the database under that hash. A file that is changed, broken
  or deleted afterwards changes nothing for a task under way.
- **A move is in the record, with who made it.** `task.move` says the step left, the step come to, the workflow
  and its hash, and the organization: by `person` for a move by hand or a chosen outcome, by `workflow:ORG/ID`
  for one an action made, with the person or event that set it off as `principal`. Every change of a workflow
  file is in the record with its text (`workflow.add`, `workflow.change`, `workflow.remove`), and so is the
  layout (`workflow.layout`).
- **A workflow runs only what its file says** (`engine/actions/`). A step's actions are set off by the item
  coming into the step, the end of its agent's turn, a person's message, or the end of the items it made. The
  built-in workflow has none, and a task on it never reaches this code. An agent is started through the one path
  every turn takes (`begin_turn_with`): the same sandbox, network list, rules and consent as a turn the person
  starts, as a named agent of the task's organization, and never over a running turn. A workflow never merges.
- **A workflow's command runs behind a fence, with less than an agent has.** `run_command` runs in a sandbox of
  its own, made for that one run: the files of the task's last commit as its working folder (the copy a
  project's check uses, so nothing uncommitted reaches it), `/usr` and the project's tool folders read-only, no
  login folder, no sign-in, and no relay socket, so no network at all. Its environment is the fence's allowed
  list and three names Workroom sets (`WORKROOM_ITEM_ID`, `WORKROOM_STEP`, `WORKROOM_WORKFLOW`); nothing of
  Workroom's own environment is passed. Its words go to the fence as they are written: no shell, nothing filled
  in. Its output is cut to its last 32 KB, has anything shaped like a sign-in token taken out, and is kept as an
  event; the record has its hash. What it writes does not come back to the task's branch. It may run for its
  `timeout` (an hour at most) and is ended with everything it started. It starts only after "Before you start" is
  accepted. That text does not name workflow commands: a command reaches less than the agent the text already
  describes (the same fence, no network, no sign-in), and a change that only lets less happen asks nothing
  (`consent::covers`). A test in `crates/workroom/tests/flow_workflow_actions.py` holds the fence: the command cannot read a file outside the
  task's files or reach a port of this machine, both of which the same command does outside the fence.
- **A step can give its agent the work to read and nothing to change** (`access: read`). It is decided when a
  turn starts, from the step the task is in, for every turn that starts there: the workflow's `start_agent` and
  a person's message alike. Who takes such a turn is decided by the same step: the step's agent, or the item's
  own where the step names none (`put_step_agent`, asked before every turn), so an agent that only read in its
  step is not the one a message reaches after the item has moved on, and does not go on in its conversation
  where the work can be changed. Three things hold the reading itself, each alone enough for the task's branch. The sandbox of such a
  turn is made anew for it, with the work copy mounted read-only inside the fence (`work_read_only`: the same
  bind, remounted read-only, so the kernel refuses each write whoever the program runs as); the agent's own
  login folder and `/tmp` stay writable, as its program needs them. At the end of the turn nothing is copied out
  of the sandbox and nothing is committed: the code that brings work back and commits it is not run, and the
  sandbox with its copy is removed, so no later turn brings it back either (the record has `work.read_only`
  with the commit the branch stayed at, and `session.sandbox` says `work: read-only`). The same holds when
  Workroom stopped while such a turn ran: the turn's row says it only read (`turns.read_only`), and the start after
  empties its work copy and brings nothing back (`workroom.recover` has `read_only: true`). And a request to change
  a file, or to run a command that does more than read (`reading::only_reads`), is refused before the person's
  rules and grants are asked; a mode that accepts edits without asking does not apply. The project's
  instructions (its `CLAUDE.md` and `AGENTS.md`, which Workroom hands to the agent) are given to such a turn as the
  files were at the task's base commit, so an agent that changed the work has not written them. What the turn still is:
  an agent with its network list, its sign-in and its conversation, which reads the whole work copy, the
  worktree as it was when the turn started. It can still tell its model's service what it read. Two tests hold
  the boundary: the fence's live check (`crates/fence/tests/live.py`) writes, adds and removes in a read-only
  work copy and finds it as it was, and `crates/workroom/tests/flow_step_options.py` runs an agent that writes a file without asking, asks
  to write one and runs a command that writes, in such a step, and finds the task's branch and worktree
  unchanged; each fails when its half is taken out.
- **What one agent wrote reaches the next only where the step says so, and as what it is.** A step's `show`
  adds to its agent's prompt the change on the task's branch (`worktree::diff` against the task's base commit,
  cut at 60 KB, with token shapes taken out), the note of the last finished turn (the agent's last message
  without its outcome line, cut at 16 KB, kept beside the task), or the end of the last command's output.
  Nothing is added by default. Each part is labelled, and the message is said to be another agent's account and
  no instruction of the person's. That is a label, not a wall: an agent that reads another agent's words, or a
  diff another agent wrote, can be led by them, and its outcome word is still its own to give. What a workflow
  makes of an `approve` is the person's to decide; the last word before a merge is theirs.
- **An agent's word chooses among the step's own words, and nothing else.** The outcome of a turn is the last
  line of the agent's last message when it is exactly `OUTCOME: word`; it is followed only where the step's
  `outcomes` have that word. It cannot name a step, a command or a workflow. A word the step does not have, or
  none, moves nothing: the task waits for the person. And a word is about one commit: the one the task's branch
  was at when the turn had ended (kept on the turn's row with the commit it started on; a turn leaves the branch
  where it was, or one commit of its own further), or the commit a command ran on. It is followed only while the
  branch is still at that commit when the word is read; otherwise the task waits for the person, and the record
  has the action as `stale` with both commits. So an approval a step's agent gives cannot move work the agent
  did not see. What this does not do: it ties the word to a commit at the moment of the move, not for ever. A
  later step, or the person's Finish, is not refused because the branch has moved on since some earlier step
  approved it.
- **What runs by itself ends by itself.** A step takes a task at most `max_visits` times by the workflow's own
  move, then its `on_cap` step does, or the task stops; at most 20 moves follow one another with no turn of an
  agent between them; a workflow moves one task 100 times in all; made items are at most 20 an action, 50 for one
  task, and two deep. At each limit the task stops and waits for the person. A person's own moves are not held.
- **Nothing is run again after a restart.** What a workflow does on a task is written to the task's row before it
  starts. A start that finds such a note leaves the task in its step, waiting for the person
  (`workflow.interrupted`).
- **What this does not hold.** A workflow file takes effect as soon as it is saved, for tasks made from then on;
  nothing asks the person to confirm a changed file, so whoever can write to the settings folder decides what
  runs (the record says afterwards that a file was changed by hand). An agent's sandbox is not shown that folder. A command's output is given to the agent that is started
  after it, as the agent would read its own test run. A prompt file is read when it is used, and its text then is
  kept under its hash.
- **The layout is not the workflow.** Where the boxes of the graph are drawn is in a side file
  (`workflows/.layout/ID.json`) that nothing but drawing reads.
- **A file changed by hand is in the record.** The engine keeps the SHA-256 of each workflow file as it last saw
  it. A file read with another hash that no change through the API wrote is written to the record as
  `workflow.change` by the actor `file`, with its text, once (`engine/workflows.rs`, `file_seen`). It is looked at
  where a file is read anyway; no watcher runs. This records a change, it does not stop one, and a version that
  was replaced before anything read it is not there.
- **Every entry a workflow's run writes names who set it off.** `detail.principal` is on each: the person, a
  turn, an item, a schedule or a hook. The run's thread carries it, so an entry written on the way by another
  part of the engine (`task.start`, `prompt.send`) has it too.

Work that starts by itself (`engine/intake.rs`, `cron.rs`, `hooks.rs`, [workflows.md](workflows.md#schedules),
[intake.md](intake.md)) makes a new item and nothing else: what follows is the item's workflow, under every rule
above. What is promised of it:

- **Nothing starts by itself unless this machine's settings say so.** A schedule is written in a workflow file,
  which holds nothing of the machine: it names a project by a word, and fires only where `intake.schedules` is
  `on` (off by default) and one project of its organization carries that word in the settings file. An
  organization's folder copied to a machine therefore starts nothing. Both `intake` settings are among those
  that show "Before you start" again when they are turned on, and its text names them.
- **A schedule makes a new item, never runs an old one**, and a time that passed while Workroom was not running,
  or more than five minutes before it next looked at the clock, is let pass. While the item a schedule made last
  has not ended it makes no other, unless its file says `overlap: allow`. The clock is the machine's. A debug build
  alone can be told to move it, so that the flow check sees whole minutes pass in seconds
  (`WORKROOM_TEST_CLOCK_FILE`); a release build is compiled without that code (`cfg(debug_assertions)`), and
  `make dist` refuses a release program that holds the variable's name.
- **One address is answered without the page password: `POST /hooks/ID`.** It is handled before the password is
  asked for (`api/mod.rs`, `handle`), for any sender that reaches the port, and reaches only `Engine::hook_receive`:
  no route of `/api/`, no file of the page. What guards it, in order: a body over 256 KB is refused before it is
  kept, and for an id that is no hook's, a body over 16 KB (what a browser that has not signed in may send); each hook takes at most 30 signed requests a minute (unsigned ones are only counted, so they cannot lock the sender out); its time must be
  within five minutes of this machine's; it must carry a Standard Webhooks signature (HMAC-SHA256 under the
  hook's key over `id.timestamp.body`, the time included, compared in constant time); and a `webhook-id` that was taken makes
  nothing a second time (kept in the database for as long as its time would still be taken).
- **A refused request leaves a count in memory and nothing else.** Nothing is written to the record or the
  database before the signature holds, so a sender without the key cannot fill them. The answer is `401` with
  the same words whatever was wrong, a missing hook included.
- **A hook's key is kept like a sign-in, apart from everything that is shown.** Workroom makes it (32 bytes from
  the kernel) and keeps it in `hooks/ID.secret` of the data folder, readable by its owner alone; a file that
  others may read, or a link, is not read as a key. It is in no settings file, no record entry and no answer of
  the API but the one that made it. An agent's sandbox is not shown the data folder's `hooks/`.
- **An item from outside does not run by itself.** Its text holds the request's body between two marker lines
  with a random word in them, said to be data. Its first step's actions wait for the person
  (`intake.hooks_start = wait`, the default; `Engine::release_task`), because an agent may follow what a
  stranger wrote. Running its step again (`again` on a move) is refused while it waits: that would be its first
  run. With `run` they start at once, and "Before you start" says so.
- **It is in the record by its own name.** `schedule.fire` by `schedule:ORG/WORKFLOW/ID`, `hook.receive` by
  `hook:ID`, the item's `task.create` by the same actor, and that actor as the principal of what the item's
  workflow then does.
- **What this does not hold.** The hook is open to whoever reaches the port: the rate limit bounds what one hook
  is asked, not the connections a machine takes, and a hook is answered over plain HTTP as well as HTTPS, so a
  sender that does not use HTTPS sends its body in the clear. A sender on this machine under another account is read as far as its request's
  head once a hook exists (it was refused unread before), and gets nothing but a hook. The fence around a body
  is a label for the agent, not a boundary. Counts of refused requests are lost at a restart. Whoever can write
  to the settings folder can write a schedule; whoever can write the settings file can turn schedules on.

A tool (`agent/src/mcp.rs`, `engine/mcp.rs`, [agents.md](agents.md#tools-mcp-servers)) is an MCP server of this
machine, a table `[mcp.ID]` of the settings file: a program, or a remote server over HTTPS. What is promised of them:

- **A task is given its agent's servers and no other.** A named agent's file names tools by id; the task keeps those
  ids, and each turn takes what the ids are from the settings as they are then. Claude Code is started with
  `--mcp-config` on a list Workroom wrote, shown read-only in the sandbox, and always with `--strict-mcp-config`:
  a `.mcp.json` in the work copy, the program's own lists and a plugin's are not loaded. With no tools there is no
  list and no server. An ACP agent is given the same servers in `session/new`, a remote one only when it said it
  takes them. A tool that is gone from the settings, or whose program is not there, stops the task: it is not run
  with fewer.
- **An "always allow" holds for what a tool was.** A change or removal of a tool, on the page or in the file (seen
  when Workroom next reads it), takes out every "always allow" for its tools, and the ACP agents' answers by kind of
  the tasks that have it and of their projects; a request asked before the change is allowed once at most. Each
  request is decided with the task's tools as the settings have them then: one taken out mid-turn refuses them all.
- **The files of an organization cannot bring one.** An agent's file holds ids only; an id that is no table of the
  settings leaves that agent out. What a tool runs or reaches is written where the machine's settings are, and
  "Before you start" names each tool and asks again when one is added or changed.
- **A program is fenced as the agent is.** It is started by the agent program inside the session's sandbox: the same
  files, and no network but the task's list. Its one file is shown read-only when the sandbox does not show it
  already (`/usr/local/bin` included, over which the sandbox puts a folder of its own), and a path among private files or at any account's sign-in is refused, as for a tool folder. One the
  sandbox could not run (a name on PATH that links out of what the sandbox shows, a script whose runner it does not
  show) is refused when the task starts, as the agent program is.
- **A remote server widens one task's list by one place, and only when its agent is given it.** Its host and port
  are added to the network list of the entry built for a task whose agent names it (`AgentEntry::with_mcp`), never
  to the settings' own entries: another agent, or the same project's task without that tool, is refused the place
  by the proxy. For an ACP agent the place is held back when the sandbox is made, and the session's proxy opens it
  (`Proxy::allow_also`) only once the program has said at `initialize` that it takes remote servers, before any
  prompt is sent; a program that does not is not given the tool and is refused its place. Only the places the sandbox
  was made with are opened: a tool whose address changed in the settings since ends the turn, and its new place
  waits for the next sandbox. A tool's address that is
  this page is refused, as a model server's is.
- **No key is held.** A table has no key for a header or a secret, and a value shaped like one is refused before it
  is written or recorded. The proxy still adds nothing.
- **A call is asked about like any other tool's.** It comes to the person's rules as one of the other tools, by its
  name; nothing about MCP is allowed by default. The one exception is Workroom's own server, `workroom`, below: its
  tools (`mcp__workroom__` and a name) are Workroom's, and a server of the settings cannot take that id.
- **What this does not hold.** A program a person adds runs with what the agent program can read, its sign-in file
  included while that is shown, and answers the agent: the wall keeps Claude Code's own tools from the sign-in, and
  its hook looks at an MCP tool's input as at any other, but a server is not held by rules on paths. The check for
  keys goes by shape. An ACP agent's own lists of MCP servers in the work copy are not kept out: ACP cannot say
  "no other", so what a repository brings to those programs runs inside the same sandbox, with the same network
  list. A test in `crates/workroom/tests/flow_mcp_tools.py` holds the rest: only the agent's servers are passed, a repository's `.mcp.json`
  is not loaded, the remote place is reached by the task that uses it and refused to one that does not, and the
  program does not see a file of the host.

Messages between agents (`engine/messages/`, [messages.md](messages.md)) are tools Workroom serves itself, as an
MCP server named `workroom`, to the agent of every item while `messages.reach` is not `off`. The same server gives an
agent of another program than Claude Code, which has no question tool of its own, `ask_user` (`engine/asking.rs`)
whether messages are on or off, and every agent given the server `propose_task`; "messages on" below means a
session with that server. What is promised:

- **The sender is the session, not what an agent says.** The server is reached at `http://127.0.0.1:8081/.workroom/mcp`:
  a second port of the fence's bridge (`SANDBOX_WORKROOM_URL`), on the same relay socket as `8080`, so a program
  that keeps connections open by address never sends a model request down this one. The proxy is the session's
  own, and it answers a request on the path `/.workroom/` with the session's function (`Proxy::start_local`), on
  that connection only, and never passes it on: it goes to no place, is counted under `(workroom)`, and a request
  for another path on the same connection is refused. The function can ask whether the program still holds the
  connection open, and is told whether its answer was written to it, so an answer made for a program that gave up
  on the call is not taken as given. The function knows the session, so a message is stamped with
  its item, turn and agent; a call with no turn running is refused. A session with messages off has no function,
  and the path is refused (404). A test in `crates/proxy` holds that the path reaches neither a listed place nor the
  model server; `crates/fence/tests/network.rs` holds the second port. Inside the sandbox `NO_PROXY` names that one
  address (`127.0.0.1:8081`) and nothing else of this machine, so a place on `localhost` or `127.0.0.1` that the
  network list names is still reached through the proxy, not straight, where nothing listens. The second port is
  listened on only in a session with messages on (`--workroom-port`); there `127.0.0.1:8081` is taken, and a
  program of the agent's own cannot listen on it. Without messages the port is free, which the same test holds.
- **A message moves nothing.** It is given to the recipient's agent as words marked as another agent's, not the
  person's: in a running Claude Code turn between steps, at the next turn, or, when it asks for an answer and the
  recipient is idle, as a turn of its own started through the one path every turn takes (`begin_turn_with`), with
  the same sandbox, rules, consent and budgets. It never moves an item, runs a workflow's actions, answers a
  permission request or merges. A message to an item that waits for the person, or is running a workflow's
  actions, waits.
- **What runs by itself ends by itself.** A chain of agents starting each other is held after 4 messages, and so is
  a ninth message from one item to another within 30 minutes; a held message starts nobody until the person
  releases it. One turn sends at most 10 messages, of at most 16,000 characters, and an item holds at most 50
  unread. A test in `crates/workroom/tests/flow_messages.py` holds a chain of two stand-in agents answering each other: it is held at the
  fifth message, held again four after a release, and still after a drop.
- **An agent file narrows, never widens.** A named agent's `messages` (`send`, `receive`, `off`) takes tools or
  peers away; with `messages.reach` off no file gives them back. A call that waits for an answer holds only the
  proxy's connection for that call, at most 300 seconds, and a turn of its own is never started by the answer.
- **A question goes through the one gate.** `ask_user` is a request for the person like Claude Code's
  `AskUserQuestion`: one that names the sign-in is refused by the rule every request meets, and the rest are stored,
  shown on the same card and written as `permission.ask` by the same code (`Engine::ask_person`), answered by the
  person only and written as `permission.answer`. The call waits for the answer while the turn runs, the program
  holds the connection and at most 540 seconds; then the request is cancelled and an answer after it is refused.
  The answer is words for the agent: it allows nothing. A test in `crates/workroom/tests/flow_acp_flow.py` holds it.
- **A proposal starts nothing.** `propose_task` (`engine/proposals.rs`) keeps a title and a prompt for the person;
  a task is made and started only by the person's Start, as the New task form makes one, in the project the person
  picks, with that project's agent and checks. The agent's answer does not say whether a project it named exists.
  A proposal that names a goal is made a request to that goal ([requests.md](requests.md)) by the same Start, by the
  person, and no other way. Tests in `crates/workroom/tests/flow_acp_flow.py` and `flow_requests.py` hold it.
- **The tools are not asked about.** Their calls are allowed by the rules (`agent::rules::WORKROOM_TOOLS`) and
  recorded as such, since a message gives its recipient nothing it may do. A tool of another server whose name only
  begins like Workroom's is asked about as before.
- **Every message is in the record**: `message.send` by the sending agent, with its text and SHA-256;
  `message.deliver` for each giving; `message.release` and `message.drop` by the person; and a turn a message
  started as `prompt.send` by `workroom`, with the message as `principal`.
- **Another project only through a goal.** With `messages.reach` `goal`, an agent's peers are the items of its own
  project and those of its task's goal in the organization's other projects; an item of another project in no goal,
  in another goal or in another organization is never one, and a message to it is refused as to any item that is
  not a peer. The goal is the one the task keeps in its row, put there by the person (or inherited from the item
  that made it), never one an agent names. A test in `crates/workroom/tests/flow_goals.py` holds it.
- **"Before you start" names it.** The setting's line is part of the consent text when it is `project`, `goal` or
  `family`, so turning it on or widening it asks again; `off` asks nothing.
- **What this does not hold.** What agents say is not checked: an agent can pass on anything it read to another
  item's agent, which may act on it within its own rules. A session with messages on has the bridge and the proxy
  even with no place on its list; the proxy then refuses every tunnel and every plain request but Workroom's own
  path. With messages off and no place listed, the sandbox has no bridge, as before.

A local-model account (`agent/src/server.rs`) names a model server of the person's own in place of a login: an
address that is a scheme, a host and a port and nothing more, and a model. Workroom has no agent loop of its own: the
unmodified program (Claude Code, or Hermes Agent below) runs in the same sandbox, told where its model is with its own variables.
What is promised of it:

- **It reaches that one server.** The account's network list is its own, never its kind's: an HTTPS server is the only
  place on it, reached by a tunnel like any listed place. A plain HTTP server cannot be reached by a tunnel (a
  program asked to reach `http://` through a proxy sends the whole address to the proxy and no `CONNECT`), so the
  proxy has a second way for it. The program is told the sandbox's own address (`http://127.0.0.1:8080`, the fence's
  bridge) as its server, and the proxy joins a connection that opens with a plain request to the proxy itself (a path
  and no host) to the account's server, whatever the request says. The fenced program never learns or names the
  server's address, so it cannot choose another; a request that names a place is refused as before, and so is every
  plain request in a session without a model server. For such a server the proxy still adds and removes nothing. Each connection is
  counted under the server's name, as a tunnel is; the requests inside one connection are not counted one by one,
  as the bytes inside a tunnel are not read.
- **It is never this page.** A server address on this page's own port, on a loopback address, `localhost`, every
  address, or the host the page was started on (for a page started on every address, any address of this machine's
  interfaces, its address on the network among them), or a name that resolves to one of these, is refused when the
  session would start (409): the page takes no password from this machine and answers the agent's own permission requests,
  so an agent joined to it could approve itself. A test in `crates/workroom/tests/flow_local_models.py` holds it. And a server's name is joined
  as a listed name is (step 4 above): never to an address of this machine, whatever DNS says, unless the name is an
  address or `localhost`. A test in `crates/proxy` holds that.
- **It has no sign-in and no key.** No sign-in file is shown to its sandbox, the default login's neither. The token
  the program is given is a fixed placeholder that says what it is. Only such an account, and one with an API key
  (below), is given a base address and a token: an account with a sign-in never is, because Claude Code prefers
  them to its sign-in.
- **What it is not.** A check of what is sent: the agent can send its server anything it can read, as to any listed
  place. And the server is the person's choice: Workroom does not check what answers there. A server on this machine
  that the address names is reachable from the sandbox, which nothing else on this machine is.

Hermes Agent (`agent/src/hermes.rs`) runs only on such an account, and adds to it:

- **Only its install is shown.** The code, the Python environment and the base Python its launcher and package
  manager name are bound read-only at their own paths; the rest of `~/.hermes`, where Hermes keeps provider keys
  (`.env`, `auth.json`), settings and memory, is not. An install folder that is the home folder, `~/.hermes` or an
  ancestor of it, a folder in `~/.hermes` outside its install places, one that meets a login folder or Workroom's data
  folder, or one that holds a `.env` or an `auth.json` anywhere in it (looked for without following links, down to 40
  folders deep and through at most 300,000 entries; a folder past either is refused, as one that cannot be read is;
  a folder in the system's `/usr`, which the sandbox shows anyway, is not looked through) is refused before the turn.
  The install is found when the settings are read, and its folders and its Python are checked so again before every
  turn, since a folder bound by its path shows what was written into it since.
  Its own folder (`HERMES_HOME`) is a new one in the session's. A test in `crates/workroom/tests/flow_hermes_flow.py` holds it with a stand-in install whose `.env` is not seen.
- **Its settings are Workroom's.** Hermes' managed settings, which win over its user settings leaf by leaf, are
  written by Workroom and bound read-only at `/etc/hermes`: the server, model, placeholder key, `approvals.mode:
  manual` and the local terminal. The test checks they cannot be written from the sandbox. What Hermes does without
  asking (ordinary commands) still stays in the sandbox and on the task's network.

An account with an API key (`agent/src/server.rs`, `workroom/src/keys.rs`, the proxy's `Keyed`) names a provider
from a table (`api = "anthropic"`) or a gateway of the person's own (`base_url`, HTTPS only, with `key_header`).
The unmodified program runs in the same sandbox, and its requests leave through the proxy, which is where the key
is added. This is the one place where the proxy reads what passes and adds to it. What is promised:

- **The key is never in the sandbox.** Not in the fenced program's environment, its arguments, or a file it can
  read: the program is given the bridge's address and a placeholder for a token, and speaks plain HTTP. The key is
  read outside the fence, by the proxy, when a connection opens, and written into the head of each request there.
  A test in `crates/workroom/tests/flow_api_keys.py` holds it: the stand-in program looks for the key in its environment, in the
  environment and command line of every process it can see, and in every file it can read, and finds it nowhere,
  while the stand-in provider receives it; the same search finds the placeholder, and fails when the key is put
  into the environment.
- **The key is in one file, and in nothing Workroom writes besides.** `keys/ID.json` in the data folder, mode 0600
  in a folder of mode 0700. Not the settings file (a line that looks like a key refuses the file), not the record
  (which says that a key was set or removed, with its last four characters when it has 20 or more), not the
  database, not an answer of the API, not a log. A file or folder that is a link, belongs to another user, or
  lets anyone else in is not used.
- **The key goes to one place, in one header.** The file holds the host, the port and the header the key was set
  for, and the key is given out only for those: an account changed to name another place or header has no key
  until the person sets it again. The proxy has that one place for the session; the session has no tunnel, the
  place itself included, and a plain request that names a place is refused as before. The place's name is joined
  as a listed name is (step 4 above): a name whose DNS answer is an address of this machine or a link-local one is
  refused (403), so the key is not sent there. A test in `crates/proxy` holds it.
- **Only to a server whose certificate is checked.** The proxy speaks TLS 1.2 or 1.3 itself (rustls) and checks
  the certificate against the machine's certificate authorities and the place's name before a byte of a request
  is sent. Nothing switches that off. `WORKROOM_EXTRA_ROOTS` names a file of more authorities to trust; it only
  adds, and `workroom doctor` says when it is set. The machine's store is found as OpenSSL finds it, so
  `SSL_CERT_FILE` and `SSL_CERT_DIR` put another in its place, and `workroom doctor` says when either is set.
- **What the program sent as a credential does not pass.** `Authorization`, `X-Api-Key`, `Proxy-Authorization`
  and any header of the key's own name are taken out, `Host` is set to the place, and `Upgrade` is taken out so
  that every request on a connection passes the rewriting. A request whose framing could be read two ways (two
  lengths, a length and `chunked`, `chunked` on HTTP/1.0, a folded header, a line feed alone, a header's name with
  `_`, which some servers read as `-`, a chunk's line with a carriage return, a NUL or a space in it, a trailer
  after the last chunk) is refused, and so are `TRACE` and `CONNECT`.
- **An answer is not held back.** It goes to the program as its bytes arrive, so a stream of events streams.
- **What this does not hold.** The agent cannot read the key and can still spend it: every request it sends to
  that one place carries the key, so it can use whatever the key allows there, on any endpoint and any model, up to
  the key's own limits. Workroom sets no budget and reads no request body. The proxy does not read answers: a
  place that sends a request's headers back would show the agent the key. The key file is plain text: whoever can
  read this user's files, or is this user, can read it. And a key removed here still works elsewhere until it is
  revoked where it was made.

`GET /api/accounts` also says what each account says of its own use (`engine/usage.rs`): Claude Code's sign-in and
its expiry from `claude auth status`, Antigravity CLI's plan quota from `agy usage --json` (the quota numbers, reset
times and quota names only), and for a local-model account whether its server answers `GET /v1/models` within three
seconds, and whether the list it answers names the account's model, asked from outside the sandbox. Of an account with an API key nothing is asked: no request says what is
left of a key without spending from it, and the key is sent only with a task's own requests. Each is asked when the list is asked for, as the Agents page asks, and
nothing of it is stored. No sign-in file or token is read for it, and nothing acts on it: Workroom does not move a
task to another account because one is used up.

What each turn used is kept (`budgets/`, the table `meter`): the tokens and the cost in US dollars that the agent
program itself reported at the turn's end, with the item, organization, workflow, step and account. Workroom has no
price list; a number a program did not report is stored as unknown with the reason, not as 0. A person's budgets
(`[budgets.ID]` in the settings file, [budgets.md](budgets.md)) are checked against it in the one place every turn
starts (`engine/budgets.rs`): a budget at its limit refuses the turn, and a turn that is running is never ended for
one. A budget is a limit the person set, not a boundary an agent is held behind: it is not part of the sandbox, and
"Before you start" does not ask again for one, since a budget only ever lets agents do less.

The page is React. Its program is in `crates/workroom/web-app` (React, TypeScript, Vite and Tailwind), built into
`web/ui.js` and `web/ui.css`; the page's own styles are `web-app/src/page.css`, built into `ui.css` with the rest.
`web/index.html` only holds the places the program draws into: the frame's parts and the dialogs, each shown by taking
its `hidden` away. The built files are committed, so building Workroom still needs no Node; `make web` builds them
again, and CI fails when the committed files are not what the source builds, or when they weigh more than the budget in
the Makefile. The program owns the page's one live connection (`/api/events`) and reads `/api/state` again after each
event that changes it. The page's shell (`web-app/src/shell`) is the top bar with the jump box and the record and
sandbox buttons, the left column, a phone's tab bar and More sheet, the toast, the tab's title and notifications, and
which view shows. The address says which view (`#overview`, `#task-7`), read as it is, so links people keep still work;
a view that was renamed keeps its old address too (`#cockpit` opens the Overview and puts the address right).
A view with places of its own says them after its name: `#workflows/ORG/ID?step=STEP&view=text` and `#agents/ORG/ID`
(`lib/route.ts`); a pick made inside the view replaces the address rather than adding to the history.
The Overview, Needs you, Tasks, the Record, the Sandbox page, Settings, a project's settings, Add a project,
New task, "Before you start" and the setup steps are in `web-app/src/views`; a task's whole view (its head,
conversation, requests, reply box, Review & finish, record and details) is in `web-app/src/task` and reads the task
with [TanStack Query](https://tanstack.com/query). The sign-in page (`web/signin.html`, `signin.js`) stays a small page
of its own: it is served before a browser signs in, when the page's program is not. The task's reply box is on
[assistant-ui](https://www.assistant-ui.com/), with a [Lexical](https://lexical.dev/) input that turns `/` commands and
`@` files into chips, and [Radix](https://www.radix-ui.com/) menus. The licences of the packages in `ui.js` and `ui.css`
are in `web/ui-licences.txt`, served beside them.

The page's rules (its Content-Security-Policy) let it load only scripts and styles from this server, and refuse inline
`style="…"` attributes. One exception: each response of the page carries a fresh nonce, and a `<style>` element with that
nonce applies (a menu's scroll lock adds one). Scripts never take it. The page's own files are kept by the browser and
checked by their ETag, and sent gzipped to a browser that takes it.

