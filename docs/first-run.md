# First run

What happens the first time you run Workroom, and the commands that go with it. Every step can be run again later on
its own.

```
install ──► workroom setup (terminal) ──► workroom start ──► page: before you start ──► first project ──► first task
              checks, settings, consent                       (only if consent was not
                                                               given in the terminal)
```

The terminal does what needs the terminal: the checks, and the fixes that need `sudo`. `workroom setup` runs the
checks, then the settings, then the consent step, because a setting can change what the consent text says. The page
shows the consent screen if it was not given in the terminal, then the first project.

Installing is `scripts/install.sh` (or `make install` in a clone): the two programs side by side in `~/.local/bin`,
from a release checked against its `SHA256SUMS`, or built from the source while there is none
([README](../README.md#quick-start)).

Workroom never runs `sudo` itself and never changes a system setting. It prints the exact command and why, and checks
again afterwards. It never offers to sign anyone in to Claude and never reads the sign-in. It can start the unmodified
`claude` in the same terminal so you sign in there.

## 1. Checks (`workroom doctor`)

Each line is a result and, when it fails, the fix. A blocking failure stops `workroom start` with a pointer to this
command. A warning does not.

```
workroom doctor

  ok    linux          Linux, kernel 6.8.0-49-generic
  ok    git            git version 2.43.0
  ok    bubblewrap     bubblewrap 0.9.0
  FAIL  sandbox        a sandboxed program could not start: <what bubblewrap said>
          Ubuntu's AppArmor restriction on user namespaces is on, and bubblewrap needs one.
          The narrow fix lets only /usr/bin/bwrap make them, and lasts across reboots:
            sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'
            abi <abi/4.0>,
            include <tunables/global>

            profile bwrap /usr/bin/bwrap flags=(unconfined) {
              userns,
              include if exists <local/bwrap>
            }
            EOF
            sudo systemctl reload apparmor
          The broad fix lets every program make them, until the next reboot:
            sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
          More: https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces
  ok    socat          socat 1.8.0.0
  ok    systemd        systemd user manager: running
  ok    data folder    ~/.local/share/workroom (will be made), 40.0 GB free
  ok    agent program  /usr/local/bin/claude (2.x.y (Claude Code))
  warn  sign-in        no sign-in file for the agent program was found
          Either sign in: run `claude` once in a terminal. Workroom never asks for your sign-in and never reads it.
          Or add an account that needs no sign-in, a model server of your own or an API key, and run new work as it: on the page, setup's step Your accounts, or Accounts.
          If the agent signs in another way, this is not a problem. To say that no sign-in is meant: workroom config set agent.login_file none
  ok    certificate authorities a key's place is checked against this machine's 140 certificate authorities
  ok    port           127.0.0.1:7480 is free

1 problem blocks Workroom. Fix it and run `workroom doctor` again.
```

What is checked, in this order, and why each is blocking or not:

| Check | How | Blocking |
|---|---|---|
| Linux | `uname` | Yes. The sandbox is built on Linux namespaces |
| `git` present and new enough for worktrees | `git --version` | Yes |
| `bwrap` present, its version, and its features | `workroom-fence describe` | Yes if missing. A version before 0.8.0 is a warning that names the gap ([architecture.md](architecture.md)) |
| A sandbox actually starts | Start a fenced `true` with no network and read its exit status | Yes. This is the real test; the AppArmor check below only explains a failure |
| Ubuntu's user-namespace restriction | Read `/proc/sys/kernel/apparmor_restrict_unprivileged_userns` and check for a profile for the `bwrap` on PATH | Explains the failure above; prints the narrow fix first, with the [Ubuntu explanation](https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces) linked |
| `socat` | `socat -V` | Yes. The agent's one socket to the proxy needs it |
| systemd user session | The user's systemd manager answers | A warning without one: agents then run without a scope, so no memory or process limit holds them. A failure when `XDG_RUNTIME_DIR` is set and the manager does not answer, because scopes would be tried and fail |
| The agent program | `WORKROOM_AGENT_PROGRAM` or `claude` on PATH, and `--version` | Yes |
| A sign-in exists | That the sign-in file exists, without opening it | Warning only. The person may use another way the program supports, or an account that needs none, which the fix names beside signing in. No warning when the settings say that none is meant (`workroom config set agent.login_file none`), or when new work runs as an account on a model server of your own or with an API key (`agent.default`) |
| Data folder | Can be made and written; free space | Yes if it cannot be written |
| Port | Free on 127.0.0.1 | Yes for `start`, with the flag to pick another. Taken by Workroom's own service is no problem |
| Install (`doctor` only) | Whether `workroom` on PATH is this program, and the folder to add when PATH has none | Warning only |
| Service (`doctor` only, when there is one) | Whether the Workroom service runs, starts at login, and lingers | Warning only; the linger fix is printed |

`workroom doctor --json` prints the same as data, for the page and for scripts: `ok` (nothing fails), `status` (the
worst of `pass`, `warn` and `fail`; the terminal writes `pass` as `ok`) and `checks`, each `{"name", "status", "words",
"fix"}`, with `fix` (the lines shown under it) only when there is something to do. `GET /api/health`, the page's checks
of a folder before it is a project, and `GET /api/record/verify` (its `check`) give checks in the same shape. The exit
code is 0 when nothing blocks.

## 2. Before you start

Shown in the terminal by `workroom setup`, or as the first screen of the page if it was not given there. Nothing that
starts an agent works until it is accepted. It reads as a summary a person can take in at a glance, built from the
settings this program runs with; the paths and per-project settings it rests on are folded under "Read the details" on
the page (and printed at the end in the terminal). With the default settings (version 3 of the text):

> **Before you start**
>
> Workroom runs an AI agent for you, in a sandbox, on a copy of your project. Here is what that means on this machine.
> You only need to read this once.
>
> | Agents can | Agents can't |
> | --- | --- |
> | Work on a copy of a project you add, never on the original | See your home folder, your keys or your other projects |
> | Use your Claude sign-in: their work counts against your Claude plan or API account | Reach the network from a command they run |
> | Connect to api.anthropic.com, and nowhere else | Change your project's own files: that happens only when you finish a task |
> | | Push or send your work anywhere |
> | | Change your rules, or answer a question for you |
>
> **Your rules.** Change files: asks you first. Run commands: asks you first. Use other tools: asks you first. Finish
> a task: only when you press Finish. You can change these in Settings at any time; agents can't.
>
> **Good to know.** The sandbox shares this machine's kernel: a strong fence, not a virtual machine. Agents can read
> your Claude sign-in file, which the agent program needs; their tools are kept away from it, but nobody has yet
> tested that by trying to get past it. What an agent reads and writes goes to its model's provider; Workroom itself
> sends nothing. Any program running as you on this machine can use the page; other devices need the page password.
>
> ▸ Read the details (the agent program's path, the sign-in file, the network list with ports, the data folder, tool
> and other folders, and each project with settings of its own)
>
> [ I understand, continue ] [ Not now ]

The text above is the one a machine with a Claude sign-in and one place on the network list gets. It follows the
accounts that are there: with no sign-in shown, the line about your Claude plan is not there and the right
column says that no sign-in is shown; and each other account a task can run is said as what it is, a sign-in of
its own, a [model server of your own](agents.md#local-models) (no sign-in, no key, nothing billed to a plan), or
an API key (billed to that key's account). When new work runs as one of those accounts (`agent.default`), it is said
first, as what a task, quick chat or item that names no other runs as, with the one place it reaches; the program's own
sign-in and network list are then said as what a task gets when it is chosen for it. That changes the words, not what an
agent can reach, so picking another account that is already offered does not ask again: what was accepted still holds,
and the page says so. The picture above the text draws the same: its door goes to the places new work reaches (a model
server of your own: that server alone), and each other account a task can run is named under it with its own places.
The picture is drawn from what the details already say, so it is not part of the hash of the text.

How it is kept:

- Accepting writes one entry to the record: what was shown (its version and a hash of the text), when, and how
  (terminal or page). The record already shows if an entry is changed later.
- When the text changes in a way that matters (a new place on the network list, a new kind of access, a limit that
  goes away), its version goes up and the screen is shown again with the changes marked.
- The facts in the text are read from the running settings, not written once: the agent program's path, the network
  list and the data folder are the real ones. If a setting changes one of those facts, the screen is shown again.
- `workroom consent show` prints the text and when it was accepted. `workroom consent withdraw` puts the screen back
  and stops new tasks until it is accepted again. Neither deletes anything.
- A script can pass `workroom setup --accept VERSION` or `workroom consent accept VERSION`, which work only with the
  current version number, so nobody accepts text they have not seen. There is no "yes to everything" flag for this
  step.
- Every start of an agent asks first: a task's start, a follow-up, an update and a retry.

## 3. Settings

`workroom setup` shows what it found and asks only what it cannot guess:

```
2. Settings (~/.config/workroom/config.toml)

  data folder     ~/.local/share/workroom
  page            127.0.0.1:7480
  agent program   `claude` found on PATH
  new work as     the agent program above
  accounts        none besides the programs' own logins: add a login, API key or model server on the page (Accounts)
  network         api.anthropic.com:443
  tool folders    none: agents get the programs in /usr/bin only

Does your project need tools from outside /usr/bin, such as Node.js or Rust? Give their folders
(DIR:DIR), or press Enter for none:

No sign-in for the agent program was found. Start /usr/local/bin/claude now, here, to sign in? [y/N]
```

- The file is `$WORKROOM_CONFIG`, else `$XDG_CONFIG_HOME/workroom/config.toml`, else `~/.config/workroom/config.toml`. Its keys match the
  environment variables, under plain names: the [README's table](../README.md#settings) has every one, with its
  variable and default.
- Order of precedence: a flag, then an environment variable, then the file, then the default. The environment variables keep
  working.
- `workroom config path | list | get KEY | set KEY VALUE | unset KEY`. `set` checks the value the same way `start`
  would, so a typo is caught at once and not on the next task. A file with a key the program does not know, or a value
  that is not a plain string (or a number, for the port), is refused as a whole.
- A setting that widens what an agent can reach (a tool folder, a read-only bind, a network place, a rule that asks
  less) is marked as such when it is set, and changes a fact on the consent screen, which then asks again before the
  next agent starts, with no restart. A change that only takes away (a place off the list, a rule that asks more) is
  covered by what was accepted, and asks nothing.
- `setup` asks two things only: tool folders, when none are set, and whether to start the agent program to sign in,
  when no sign-in is found. The other values are shown, and `workroom config set` changes them.
- The page password is kept hashed in its own file beside the settings, never in this file.
- What agents run as: `new work as` is what a task, a quick chat or an item that names no agent runs as
  (`agent.default`), and `accounts` lists the other logins, API keys and model servers of the file. When new work runs
  as one of those accounts, a `new work` line under `network` says the places it reaches (a model server's own address
  only), since the `network` list is what the default login reaches. The page's setup
  has a step for this, "Your accounts", after the checks: it lists every account Accounts lists (the programs' own
  logins found on this machine, and the file's accounts) with whether each can run a turn now, in Accounts' words,
  and "Use for new work" on each. It adds one with Accounts' own form. Picking an account that is not offered for new
  tasks offers it first, since only an offered one can be the default, and so asks "Before you start" again. Nothing
  there calls a model: "Check again" asks each program for its sign-in and each server for its models.

## 4. The first project (page)

Adding a project checks that it is a git repository with a commit, and says what would go wrong before it does:

| Check | What the page says |
|---|---|
| No `.gitignore`, or one that misses common build output | "A task commits every file the agent leaves. Build output such as `__pycache__`, `node_modules` or `target` would be committed. Add a `.gitignore`?" The page shows a starting file for the languages it sees and commits it on its own branch only when asked |
| Build output that is committed already (`__pycache__/*.pyc` in the first commit, say) | "`__pycache__/` is committed already (12 files). A task commits its changes to them like any other file's, so they come with its Finish, and a Finish is refused while your own runs have changed the same files here", with `git rm -r --cached __pycache__` and the `.gitignore` line to add, for you to run. A task leaves build output out of its commits only while nothing in its folder is committed |
| Uncommitted changes | "Tasks start from your last commit. Your uncommitted changes are not in the copy" |
| Size | "Each task copies the project's files, about 1.2 GB here, once per task" |
| A `CLAUDE.md`, an `AGENTS.md` | For each: "committed: it is in the copy, and the agent is given it" when committed; a warning when it is there but not committed; nothing when absent |
| A folder git does not track yet | That adding it starts tracking it, and how many files the first commit takes. Build output and what the system and office programs leave beside the files (`.DS_Store`, `._` files, `Thumbs.db`, `desktop.ini`, `~$` and `.~lock.` lock files of open documents, iCloud's `.icloud` stand-ins, Dropbox's own files) are left out of it and of every later commit, through the repository's own exclude file, which is never committed |
| Files of 50 MB or more (a folder not tracked yet) | Names them with their sizes: each task's copy holds them, and git keeps every version for good. Nothing is left out by size: move them out or list them in a `.gitignore` first |
| A folder in Dropbox, iCloud Drive, OneDrive, Google Drive or under `Library/CloudStorage` (by its path) | A warning, before git starts tracking it: git's own `.git` folder would be synced too, and a sync while git writes can damage it. Tasks work in copies in Workroom's data folder; only the first commit and each Finish write there. Adding it still works |

It does not say which programs or packages the project's work needs, or whether an agent can reach them: what an
agent is shown and may reach is yours to set (`agent.tools`, `agent.egress`).

## Commands

| Command | What it does |
|---|---|
| `workroom doctor [--json]` | The checks, and the fix for each failure. Changes nothing |
| `workroom setup` | Checks, then settings, then consent. Safe to run again: it keeps what is set |
| `workroom setup --accept VERSION` | Accept the consent text of that version without a prompt |
| `workroom consent show / accept VERSION / withdraw` | Read, accept, or take back the acceptance |
| `workroom config path / list / get / set / unset` | Read and change the settings file |
| `workroom start` | Start the page; refuses when `doctor` finds a blocking failure, and names it |
| `workroom password set / clear / status` | A password for the page |
| `workroom start --host ADDRESS` | Listen on an address other than 127.0.0.1. Without a password it prints a one-time setup link where the first browser chooses one |
| `workroom service install / status / logs / restart / stop / start / uninstall` | Run it as a systemd user service ([README](../README.md#run-it-as-a-service)) |

To reach the page from another machine, use an SSH tunnel, or `--host` with the password. The page is then served
over HTTPS, signed by a local authority each device trusts once at `/https`, or with a certificate of your own
([README](../README.md#open-it-from-another-computer-or-phone)). A reverse proxy or a VPN in front works too.
