# How it fits together

Workroom runs coding agents on your own machine and leaves the decisions to you. An agent works in a sandbox on a
copy of your files. What it wrote comes back through one checked path, and you read the diff before it is merged.

## The path of a task

0. Once, before any agent starts: `workroom doctor` has found what the sandbox needs on this machine, and you have
   accepted "Before you start", which says what an agent can reach. Both are in [first-run.md](first-run.md).
1. You describe a task for one of your git repositories. It gets a branch and a git worktree.
2. The worktree's files are copied into an empty work copy, without git metadata.
3. The agent program starts in the sandbox. It sees the work copy and not the worktree or your home folder. It is
   Claude Code, driven through its own command-line stream, or another program that speaks the Agent Client Protocol
   itself, such as Antigravity CLI or Copilot CLI ([agents.md](agents.md)).
4. Its network is one socket. A proxy on the other side passes connections to listed places and refuses the rest.
5. The page shows what the agent says, and you answer what it asks.
6. The work copy is read back into the worktree, and the program commits it on the task's branch, leaving out build
   output such as `__pycache__` that the project does not track. If you gave the project a check command (`make test`,
   a linter, anything that ends with 0 when the work is fine), the program runs it on that commit, in a sandbox of its
   own with no network and no sign-in, and shows you the result. The check gets the commit's files, not the worktree:
   nothing the agent or a tool left there and did not commit, and none of the agent's build output. Only the build
   output of the task's earlier checks is kept beside them, so a build need not start from nothing each time. The same
   check runs on the base branch, so a task whose check fails shows whether it failed where the task started too. A
   prepare step that fails, or a program that is not there, means the check could not run: that is not a failure.
7. You read the diff, ask a second agent for a review if you want one, and merge it or send it back.

Each step goes into the record.

## The parts

| Where | What it does |
|---|---|
| `crates/ledger` | The record: one JSON entry per line, each holding the hash of the one before |
| `crates/store` | A second copy of those hashes in SQLite, so that a shortened or rebuilt record shows |
| `crates/fence` | The sandbox, files in and out, and the environment an agent starts with. Its program is `workroom-fence` |
| `crates/proxy` | The one way out to the network: tunnels to listed places, and a count of what passed and what was refused |
| `crates/worktree` | The git a task needs: its own worktree and branch, commits, the diff, and the merge |
| `crates/agent` | The agent program: which kinds there are and what each needs, how it is shown in the sandbox, what it may do without asking, and the wall around Claude Code's sign-in |
| `crates/workroom` | The command line, and `workroom start`: tasks, sessions, reviews, merges, and the page with its HTTP API. Also the first run: `setup`, `doctor`, `consent` and `config`, and the page password, `password` |

The top of each source file says what it promises and what it does not.

The page is HTML, CSS and JavaScript in `crates/workroom/web`, built into the program, with no build step of its own,
except for one part. The task's reply box (`web/chat.js`) is a small React program on
[assistant-ui](https://www.assistant-ui.com/), with a [Lexical](https://lexical.dev/) input that turns `/` commands and
`@` files into chips, and [Radix](https://www.radix-ui.com/) menus: the parts most agent workbenches build their reply
box from. Its source is `crates/workroom/web-chat`. The built file is committed, so building Workroom still needs no
Node; `make chat` builds it again, and CI fails when the committed file is not what the source builds. The page stays the
source of truth: it hands the box a view of the task and the actions it may take, and draws the conversation itself.
The licences of the packages in `chat.js` are in `web/chat-licences.txt`, served beside it.

## What is trusted

Trusted: you, your user account, the kernel, bubblewrap, git, and this program. **Not** trusted: what an agent writes or
prints, and any file it has touched.

| An agent might | What stands against it |
|---|---|
| Read your files or keys | The sandbox shows `/usr`, a minimal `/etc`, the work copy and what the caller adds by name |
| Find a credential in its environment | It starts with a list of allowed variables, not a copy of yours |
| Send data away | The sandbox has no network of its own, only the socket it is given, and the proxy there passes listed places only |
| Plant a git hook or a link that acts on your side | No link is followed and no git metadata is taken back |
| Overwrite what you changed meanwhile | A file that changed on your side is left alone and named in the report |
| Add work after you read the diff | A merge takes the commit you read, not whatever the branch is at by then |
| Write its reviewer's instructions | A reviewer gets the project's `CLAUDE.md` as it was before the change |
| Say its work passes when it does not | Your check command is run by the program, not the agent, on the commit you will read, and a reviewer is shown that result |
| Keep running | It ends when its launcher ends, and stopping a session ends what is left in its scopes and its process group |

## What this does not protect against

- **A kernel fault.** The sandbox shares your kernel. It is not a virtual machine.
- **The agent program itself, when Workroom starts.** To fill the reply box's menus before a task's first turn,
  Workroom asks each agent program once, at its start, what it offers (Claude Code's `initialize` control request, an
  ACP agent's `initialize` and `session/new`). That run is outside the sandbox: no prompt, no sign-in, no project, an
  empty new home and working folder in the system's temporary folder that are removed afterwards, the same short list of
  variables a turn gets, and an end when Workroom ends. It trusts the program as installed, as `workroom doctor`'s
  `--version` does; it does not hold back what that program might do on its own at its start, such as reach the network.
- **An old bubblewrap.** Before 0.8.0, a sandboxed program can make user namespaces of its own, which exposes more of the
  kernel. `workroom-fence describe` says what your version offers.
- **An agent other than Claude Code, after its own sign-in.** Its sign-in file is shown only until the program has
  opened its conversation, and is taken out of the sandbox before the prompt ([agents.md](agents.md)). That rests on
  the program not reading the file again in the turn, which one real turn of Antigravity CLI 1.5.30 bore out. The
  program holds the sign-in in its memory, and its commands run in the same sandbox: where the kernel lets a program
  read another's memory (`kernel.yama.ptrace_scope` 0), a command could look for it there. Where the sign-in and
  Workroom's data folder are on two file systems, the file stays for the whole turn. Its commands reach its network
  list. It also reads settings and hooks from its work copy, so what it wrote there can change what it does without
  asking in the task's next turns, inside the sandbox. A tool call it makes without asking is shown as it is
  reported, not before.
- **An agent after its own sign-in.** The agent program needs its sign-in file, so the file is inside the sandbox,
  read-only. Claude Code's is shown through a folder of Workroom's, by a second name of the file (not a copy), so that
  a sign-in another of your Claude sessions renews during a turn is shown in its place; that name is in Workroom's data
  folder while a turn runs. The wall is meant to keep the agent's tools from it (`workroom wall-settings` prints it). It is built from
  the agent program's own features, and no test with the real program has tried to get past it. Do not count on it yet.
- **A command that looks like it only reads.** By default a command made only of programs that list, read or search
  files goes ahead without asking (`rules.read_commands`). It is judged by its shape: a list of programs, and for a
  few of them (`find`, `rg`, `sort`, `uniq`, `sed`) the options that would write a file or start another program. A
  program that reads its own settings from the work copy is not on the list, but one that does so where this check
  cannot see would run unasked. It runs in the sandbox like any other command. Set `rules.read_commands = "ask"` to be
  asked about every command.
- **Anything you give the agent.** It can read what it is shown and send it to any place on its network list.
- **Other programs you run.** `workroom start` answers on 127.0.0.1 and refuses other sites' pages. Any program that
  runs as you on this machine can use it without a password: the password guards every other way in (another account
  here, a proxy, another machine), not this one.
- **The network, when the page listens on it.** With `--host` and a page password, the page is plain HTTP: the password
  and the session cookie cross the network as they are. Put HTTPS in front of it (a reverse proxy, a VPN) on any
  network you do not trust. Sign-ins are written to the record; sessions live in memory and end when the program
  stops or the password changes.
- **The setup link, before there is a password.** `--host` with no password set starts anyway and prints a one-time
  link with a random code (128 bits) in the terminal; until the code is used, a browser elsewhere gets only the page
  that chooses the password, and nothing else. Whoever reads that terminal, or its log when Workroom runs as a
  service, can choose the password; anyone else is refused, with wrong codes limited as wrong passwords are. The code
  is never written to the record, sits after `#` so a browser does not send it in the address, and is gone once used
  or when the program stops. Over plain HTTP the code crosses the network once, as the password does.
- **Someone with your account.** They can rewrite the record and its second copy together. The record shows changes made
  to one of them, not a careful change to both.
- **Filters and merge drivers in the repository's own `.git/config`.** Those run, and an agent's `.gitattributes` file can
  choose which files they run on. Your global git settings and the repository's hooks are not used, with two
  exceptions you ask for: a merge carries your git name, and a clone uses your git sign-in (it runs no hook either).
- **What "Before you start" cannot do.** It makes sure a person was told what an agent can reach before one runs, and
  keeps when they accepted. It is not a boundary: anyone who can run this program as you can accept it.
- **A weak check.** A passed check says that your command ended with 0 on that commit, and no more. The command runs code
  the agent wrote, so it sees what the agent saw, though not the network or the agent's sign-in. That code also runs
  in the task's earlier checks, and can leave files in the build output they keep for later checks of the same task.
  A project whose check needs files that are ignored and not committed (installed packages, say) names their folders
  beside the check command, and the check carries those in from the task's worktree as the agent left them: the
  check's result then also rests on them.
- **Bad code.** The sandbox limits what an agent can do while it works. It says nothing about what it wrote, so read the
  diff before you merge or run it.
