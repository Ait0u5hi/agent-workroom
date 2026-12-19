# agent-workroom

Run coding agents from a page in your browser, on your own machine. It is for someone with several logins,
subscriptions and local models: you set them up as accounts, gather named agents into organizations, give each task to
one of them, and pick its model. Each task gets its own git worktree and sandbox; you watch the agent, answer what it
asks, read the diff, and merge it or discard it.

The steps work goes through are yours: a workflow is a YAML file you write, or draw on the page as a graph, and
Workroom adds no step of its own. A review by a second agent is a step you put in a workflow, if you want one. Agents
can message each other, budgets you set are checked before each turn, and every step goes into a record that shows if
anyone changed it.

**Status: early.** It runs on Linux (x86-64 and ARM64). Claude Code is the agent tried most; Antigravity CLI, Copilot
CLI, Hermes Agent and other programs that speak the Agent Client Protocol can be chosen too
([docs/agents.md](docs/agents.md)). The page has views for tasks and quick chats, accounts, organizations and their
agents, tools, workflows and their boards, schedules and webhooks, and usage and budgets.
The name is a placeholder.

## Quick start

On Linux (x86-64 or ARM64), as yourself, not root:

```
sudo apt-get install bubblewrap socat git          # Fedora: sudo dnf install bubblewrap socat git
curl -fsSL https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh | sh
workroom setup
workroom start
```

Then open `http://127.0.0.1:7480/` in a browser on the same machine. That is all when the machine has the
`claude` program (Claude Code) signed in; `workroom setup` says what is missing and how to fix it.

There is no release yet, so for now the install script builds Workroom from its source, which takes a few minutes
and needs Rust and a C compiler. When they are not there it stops before doing anything and prints the two commands
to run: `sudo apt-get install build-essential` (Fedora: `sudo dnf install gcc`) and the one from
[rustup.rs](https://rustup.rs). To read the script before running it, download it first:
`curl -fsSLO https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh`, then `sh install.sh`.

To keep Workroom running in the background, and after a reboot, see [Run it as a service](#run-it-as-a-service).

## What it needs

- Linux on x86-64 or ARM64, with `bwrap` (bubblewrap), `socat` and `git`. On Debian or Ubuntu:
  `sudo apt-get install bubblewrap socat git`; on Fedora: `sudo dnf install bubblewrap socat git`.
- The `claude` program (Claude Code) on your PATH, signed in. Run `claude` yourself once to sign in. This program starts
  it as it is and never opens its sign-in file. A model server of your own or an API key are added on the page, and
  run through the same program.
- To build from source: Rust through [rustup](https://rustup.rs), which fetches the version this repository names by
  itself, a C compiler, and `make` for the clone's commands (`build-essential` on Debian or Ubuntu, `gcc make` on
  Fedora).

`workroom doctor` checks all of that, starts a sandboxed program to be sure, and prints the fix for each problem. On
Ubuntu 24.04 that includes letting bubblewrap make user namespaces. It never runs `sudo` itself: you run the fix, then
the check again. `workroom start` will not start while a check of the machine fails.

`workroom setup` is the same check, then your settings, then "Before you start": a short page that says what an agent
can reach on this machine. No agent starts until it is accepted, in the terminal or on the page, and the acceptance goes
into the record. It asks again when a setting widens what an agent can reach.

## Install it

`scripts/install.sh` (the Quick start's second line) puts the two programs, `workroom` and `workroom-fence`, side by
side in `~/.local/bin`. It never runs `sudo`, changes no system setting and edits no shell file: when that folder is
not on your PATH it prints the line to add. Run it again to update; your data and settings stay. It takes these
options after `sh -s --` (or after `sh install.sh`):

| Option | What it does |
|---|---|
| `--dir DIR` | Install somewhere else (also `WORKROOM_INSTALL_DIR`) |
| `--version X.Y.Z` | That release, not the newest (also `WORKROOM_VERSION`) |
| `--from-source` | Build from the source even when there is a release; `--ref REF` picks the branch or tag |
| `--archive FILE --sha256sums FILE` | Install an archive you already downloaded, checked against its sums |
| `--service` | Afterwards, run Workroom as a service (`workroom service install`) |
| `--dry-run` | Say what it would do, and do nothing |
| `--uninstall` | Take the programs (and the service) out; your data and settings stay |

With a release, the script downloads this machine's archive and the release's `SHA256SUMS`, and installs nothing
unless they match. It builds the source only when the releases page says there is no release, or with
`--from-source`; when it cannot tell, it stops. It installs only into a folder that is yours and that nobody else can
write in. The same by hand, for version `X.Y.Z` on x86-64 (`aarch64` for ARM64), with the
[releases page](https://github.com/BitmancyLabs/agent-workroom/releases):

```
curl -LO https://github.com/BitmancyLabs/agent-workroom/releases/download/vX.Y.Z/workroom-X.Y.Z-x86_64-linux.tar.gz
curl -LO https://github.com/BitmancyLabs/agent-workroom/releases/download/vX.Y.Z/SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify workroom-X.Y.Z-x86_64-linux.tar.gz --repo BitmancyLabs/agent-workroom   # optional, needs gh
gh attestation verify workroom-X.Y.Z-x86_64-linux.tar.gz --repo BitmancyLabs/agent-workroom --predicate-type https://cyclonedx.org/bom   # optional: the signed list of crates
tar -xzf workroom-X.Y.Z-x86_64-linux.tar.gz
workroom-X.Y.Z-x86_64-linux/workroom setup
```

Keep `workroom` and `workroom-fence` in the same folder: the first starts the second from beside itself. A checksum
from the same place as the archive shows that the download is whole, not who made it; the signed statements
(`gh attestation verify`) show that GitHub's release workflow built it from this repository.

## Or build it from source

```
git clone https://github.com/BitmancyLabs/agent-workroom
cd agent-workroom
make install
```

`make install` builds the programs (a few minutes the first time) and copies them to `~/.local/bin`
(`make install BINDIR=DIR` for another folder), so that the next build in the clone does not change what runs. Then
`workroom setup` and `workroom start` as above. `make run` builds and starts in one step, from the clone itself
(`target/release/workroom`); end it with Ctrl-C.

## Run it as a service

`workroom start` runs until you press Ctrl-C or close the terminal. To keep the page there, start it with your login,
and have it come back by itself after a crash, make it a systemd user service:

```
workroom service install
```

It runs `workroom doctor`'s checks first and installs nothing that would not start, then writes
`~/.config/systemd/user/workroom.service`, starts it, waits until the page answers, and prints its address. The
service runs the program you installed it from, with your PATH (where the agent programs are found) and any
`WORKROOM_*` variable set in that shell; the settings file is read as usual. Run `workroom service install` again
after you change either: it writes the unit again and restarts the service.

A user service stops when you log out, unless lingering is on for you. To keep Workroom running while you are logged
out, and start it at boot, run once (Workroom never runs `sudo` itself; `service install` and `doctor` remind you):

```
sudo loginctl enable-linger $USER
```

| Command | What it does |
|---|---|
| `workroom service status` | Whether it runs, is started at login, lingers, and whether the page answers |
| `workroom service logs [-f]` | What it printed (from the journal) |
| `workroom service restart` | After an update. It ends any agent at work, as a stop would |
| `workroom service stop` / `start` | Stop it or start it, until the next login |
| `workroom service uninstall` | Stop it and remove the unit; your data and settings stay |
| `workroom service install --dry-run` | Print the unit it would write, and do nothing |

With `host` set to an address other machines reach, choose the page password first (`workroom password set`):
`service install` refuses until there is one, since a service would print the one-time setup link into the journal,
where you would not see it.

Each takes `--name NAME` for a second service, such as one with another data folder and port. Without systemd's user
manager (in most containers, and WSL without systemd), `service install` says so and changes nothing; run
`workroom start` in a terminal there, or in tmux or screen. The page's **Restart Workroom** button works the same in a
service: the program starts again in place.

## Open it from another computer or phone

The page listens on 127.0.0.1 and asks for no password there. To use it from elsewhere, pick one:

**Through SSH**, with nothing to set up. Leave this running and open `http://127.0.0.1:7480/` on the computer you typed
it on:

```
ssh -N -L 7480:127.0.0.1:7480 you@the-machine  # leak-gate: allow placeholder user and host
```

Use the same port on both sides: the page answers only requests addressed to its own port on `127.0.0.1` or
`localhost`, so `-L 9000:127.0.0.1:7480` is refused.

**On the network, with a page password.** Start with an address to listen on (`0.0.0.0` is every address of the
machine):

```
workroom start --host 0.0.0.0
```

The first time, there is no password yet, so it prints a one-time setup link:

```
  no page password yet: open this link once, in the browser you will use, to choose one
  (it works until it is used or Workroom stops; only this terminal shows it):
  http://192.0.2.20:7480/#setup=3f9c...
```

Open it on your phone or laptop, choose a password, and that browser is signed in. Every other browser then gets a
sign-in page; your own browser on the machine still does not. `workroom password set` chooses or changes it from the
terminal instead, `workroom password clear` removes it and signs every browser out, and `workroom password status` says
whether one is set. `workroom config set host 0.0.0.0` keeps the address for every start. The password is kept as a
hash in `page-password`, beside the settings file. A sign-in lasts a week and outlives a restart of Workroom (an update
or a deploy): `page-sessions`, beside it, keeps a SHA-256 of each session's token, never the token itself. Setting or
clearing the password signs every browser out.

Wrong passwords are counted for each address they come from: five in a minute or 30 in an hour, and that address
waits; 300 an hour from all addresses together, and every sign-in waits. Until a browser has signed in, a request may
carry at most 16 KB, and the page serves at most 256 connections at once. Behind a proxy every browser comes from the
proxy's address, so they share one count.

**HTTPS, served by Workroom itself.** A page that listens beyond this machine is served over HTTPS on the same port
(`https.serve`: `auto`, the default, `on` or `off`). Browsers give the microphone and the clipboard only to a secure
page, and a password sent over plain HTTP can be read by anyone on the network. Plain HTTP still answers your own
browser on the machine at `127.0.0.1`; from anywhere else it is sent on to the HTTPS address.

The certificate is signed by a local authority Workroom makes the first time, kept in `https/` beside the settings file
(its key readable by you alone). It covers `localhost`, the machine's host name and `NAME.local`, and its addresses;
add the names your router or DNS gives it with `workroom config set https.names workroom.lan`. Each device trusts the
authority once: open `http://ADDRESS:7480/https` on it, download the authority's certificate, and follow the steps for
that device there (iPhone and iPad, Android, Windows, Mac, Linux and Firefox). Check that the SHA-256 the device shows
is the one `workroom start` printed. The certificate for the machine is signed again by itself when a name changes or
fewer than 30 days are left; the authority stays, so devices need not trust it again.

To use a certificate of your own instead, such as one your company's authority signed or one from Let's Encrypt, give
it as PEM files: `workroom config set https.cert /path/to/fullchain.pem` and `workroom config set https.key
/path/to/key.pem`. These settings apply from the next start and are set only from the terminal.

**Or behind what you already use**: a reverse proxy (Caddy, nginx, a load balancer) or a VPN such as Tailscale. A
page that listens on `127.0.0.1` alone serves plain HTTP unless `https.serve` is `on`, which is what a proxy on the same
machine wants. Behind a proxy:

- Point it at `http://127.0.0.1:7480` and pass the browser's `Host` header on. Every request through it needs a
  sign-in, even from you: the proxy cannot vouch for who is asking.
- Send `X-Forwarded-Proto: https` when the browser came over HTTPS, so the session cookie is marked `Secure`.
- Do not buffer `/api/events`, the page's live stream (nginx: `proxy_buffering off`).

Single sign-on, if you want it, goes in the proxy too (oauth2-proxy, Cloudflare Access and the like), in front of the
page password.

## Settings

`workroom config set KEY VALUE` writes `~/.config/workroom/config.toml`; `workroom config list` shows every setting and
where it comes from. An environment variable of the same meaning wins over the file, and a flag wins over both.

<!-- settings: made from SETTINGS in crates/workroom/src/settings/table.rs; WORKROOM_WRITE_README=1 cargo test -p workroom readme_says writes it -->

| Setting | Variable | What it is | A project may set it |
|---|---|---|---|
| `home` | `WORKROOM_HOME` | The data folder (default $XDG_DATA_HOME/workroom, else ~/.local/share/workroom) | |
| `host` | `WORKROOM_HOST` | The address the page listens on (default 127.0.0.1); any other asks browsers for a page password | |
| `port` | `WORKROOM_PORT` | The port of the page (default 7480) | |
| `https.serve` | `WORKROOM_HTTPS` | Serve the page over HTTPS on its own port: auto (when it listens beyond this machine), on or off (default auto) | |
| `https.cert` | `WORKROOM_HTTPS_CERT` | A certificate of your own for HTTPS, a PEM file with its chain (with https.key); empty: one signed by Workroom's local authority | |
| `https.key` | `WORKROOM_HTTPS_KEY` | The private key of https.cert, a PEM file | |
| `https.names` | `WORKROOM_HTTPS_NAMES` | More names the local authority's certificate for this machine covers, split at commas, such as a name your router gives it (default: localhost, the host name and .local, its addresses) | |
| `agent.kind` | `WORKROOM_AGENT_KIND` | The agent program of the default login, which new work runs as unless agent.default names another: claude, antigravity, copilot or acp (default claude) | yes |
| `agent.kinds` | `WORKROOM_AGENT_KINDS` | More agent programs a person may choose for a task, in place of agent.kind: claude, antigravity, copilot, or the id of an account ([accounts.ID]), split at commas (default none) | |
| `agent.default` | `WORKROOM_AGENT_DEFAULT` | What new work runs as when nobody chooses (a task, a quick chat, an item a webhook, a schedule or another item makes): agent.kind's program, or one agent.kinds names, by its word or account id (default: agent.kind's) | |
| `agent.program` | `WORKROOM_AGENT_PROGRAM` | The agent program (default: the kind's program found on PATH: claude, agy or copilot) | yes |
| `agent.args` | `WORKROOM_AGENT_ARGS` | For an ACP agent, the words that start its ACP mode, split at spaces (default: the kind's, such as `acp`) | yes |
| `agent.login_file` | `WORKROOM_AGENT_LOGIN_FILE` | Its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json, when it is there) | |
| `agent.egress` | `WORKROOM_AGENT_EGRESS` | The places an agent may reach, host:port,... (default: the kind's, api.anthropic.com:443 for claude; empty: none) | yes |
| `agent.tools` | `WORKROOM_AGENT_TOOLS` | Folders with tools every agent may use, DIR:DIR..., shown read-only | yes |
| `agent.extra_ro` | `WORKROOM_AGENT_EXTRA_RO` | More read-only binds, SRC=DST,... | yes |
| `agent.fallback` | `WORKROOM_AGENT_FALLBACK` | Accounts in the order an item moves along when its account reaches its usage limit: an item on one of them goes on with the next that does not rest, in a new conversation in the same work; claude, antigravity, copilot or an account's id, split at commas. With none, or one alone, an item waits for the reset (default none) | |
| `agent.quiet_minutes` | `WORKROOM_AGENT_QUIET_MINUTES` | How many minutes an agent's turn may go without a word from its program before Workroom ends it; time it waits for your answer does not count (default 30; 0: never) | |
| `agent.warm_minutes` | `WORKROOM_AGENT_WARM_MINUTES` | How many minutes an agent's program is kept ready after its turn, held still in its sandbox, so that the next message in the same task goes on in it instead of starting it again; it is ended sooner when the task's settings, account, model or base change, or the task is finished (default 0: off) | |
| `backup.keep` | `WORKROOM_BACKUP_KEEP` | How many daily backups of Workroom's own data (its database, the record, the settings folder; not keys) to keep in the backups folder of the data folder (default 7; 0: none are made) | |
| `base.check_remote` | `WORKROOM_BASE_CHECK_REMOTE` | Whether a task's first turn and Update from the base fetch the one remote branch the project's base branch follows (origin's main for main, say) and say in the task when the base is behind it, with a button that moves it forward (on, the default); update moves the base forward by itself first, only as a fast-forward (never when the base has commits of its own, or a change not committed would be overwritten); off fetches nothing: on, update or off (default on) | |
| `rules.edits` | `WORKROOM_RULES_EDITS` | When an agent asks to change a file: allow, ask or deny (default ask) | yes |
| `rules.commands` | `WORKROOM_RULES_COMMANDS` | When an agent asks to run a command: allow, ask or deny (default ask) | yes |
| `rules.read_commands` | `WORKROOM_RULES_READ_COMMANDS` | A command that only lists, reads or searches files (ls, cat, grep and the like): allow, or ask as rules.commands says (default allow) | yes |
| `rules.other_tools` | `WORKROOM_RULES_OTHER_TOOLS` | When an agent asks to use another tool: allow, ask or deny (default ask) | yes |
| `intake.schedules` | `WORKROOM_INTAKE_SCHEDULES` | Whether the schedules written in workflow files make items by themselves: on or off (default off) | |
| `intake.hooks_start` | `WORKROOM_INTAKE_HOOKS_START` | An item a webhook made: wait (its first step's actions wait for you) or run (default wait) | |
| `messages.reach` | `WORKROOM_MESSAGES_REACH` | Which other items' agents an agent may message: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project) | |

<!-- end of settings -->

Each daily backup (`backup.keep`) is a data folder of its own: `workroom record verify --home` it checks it, and its
`README.txt` says how to go back to it.

The `rules.*` settings are yours: Workroom ships no rules of its own beyond the defaults above, which ask you about
everything but a command that only reads files, as the agent's own reading tools do not ask either. That command is
judged by its shape (each program in it, joined by `|`, `;`, `&&` or `||`, with no redirection but to `/dev/null`, no
`$`, no backquote) and it still runs in the sandbox; a refusal of commands refuses it too. "Always allow" on a
command holds for the commands that start with the words you give (`cargo test`, also `cargo test 2>&1`); a line of
several commands joined the same way goes ahead when each of them is one you allowed by its words or only reads (`cd
crates/x && cargo test 2>&1 | tail` does, `cargo test; curl ...` asks). The words offered are ones that, allowed, let
that very line through under your rules; when none would, none are offered. Words that would let any code through
are never offered and not taken when you type them: a program that runs the code it is handed (`python3`, `bash`,
`node`) needs the script or module it runs after it (`python3 -m unittest`, `bash scripts/ci.sh`), never an option
such as `-c` or `-lc`, and one that only starts another (`sudo`, `env`, `nohup`, `timeout 10`, `time`, and the
runners `uv run`, `npm exec`, `pnpm dlx`, `poetry run`) is looked through to the one it starts (`timeout 10 cargo
test`, but not `sudo bash`). Such words that an earlier version took are taken out at the next start, each with an
entry in the record and a note in the task it was given in. A program allowed by its name alone (`make`, offered for
`make` with nothing after it) does not cover an option before what it runs (`make -f other.mk`, `git -c ...`), and one
that reads with some options and writes with others (`find`, `sort`, `sed`) covers only the uses that read. A rule that refuses a kind of request wins over "always
allow" given in a task. One thing is not a rule
and does not change: a question an agent puts to you is yours to answer. An agent
cannot change your rules, since the settings file is outside its sandbox. A rule made stricter holds at once, from the
agent's next request, even in a turn that runs; a rule that lets agents do more is used from their next turn, and
"Before you start" asks you again first.

A project can have its own value of each setting the table marks, used for its agents in place of the one above,
whatever decided that. They go in the same file, under the project's folder:

```
[projects."/srv/work/game"]
agent.egress = "api.anthropic.com:443,apis.roblox.com:443"
agent.tools = "/opt/rokit/bin"
rules.commands = "allow"
```

`workroom config project DIR set KEY VALUE` writes them, `workroom config project DIR list` shows them beside what every
project has, and the project's row under Projects, in the page's Tasks view, does both. What a project does not set is as every
project has it. The agent program, its sign-in, the data folder and the port are the same for every project. "Before you
start" names each project that has settings of its own.

`config set` checks a value as `start` would and saves nothing it would refuse. A file with a key it does not know is
refused as a whole, so a typo never leaves a setting at its default without a word.

The **settings** button on the page shows the same list and changes the same file, with the same checks; each change
made there is written to the record. The data folder is changed in a terminal only. A running Workroom reads the
settings file again whenever it changes, from the page, `workroom config` or a text editor, so a saved setting needs no
restart: a rule is used at once (a stricter one from the agent's next request, a looser one from its next turn), and
every other setting from an agent's next turn, in a new sandbox. A change that lets agents do more than "Before you
start" said when you accepted it (a place on the network, a tool folder, a rule that asks less) shows that screen
again before the next agent starts; a change that only takes away does not. Only the data folder, the address and the
port are used from the next start: the Settings panel shows a change of them in one bar with a **Restart Workroom**
button, which starts the program again in place once no agent is at work. A settings file that cannot be used (a
typo) leaves agents with the settings from before, and the panel says why.

## Use it

1. **Add a project:** pick one of the git repositories Workroom finds in your home folder, browse to any folder, clone
   one from its address, or start a new folder. A folder git does not track yet is tracked from when you add it.
2. **Make a task and start the agent.** It gets a branch and a worktree of its own, and works on a copy in a sandbox.
3. **Answer it.** When the agent wants to use a tool or asks something, a card appears under its output. Your rules
   (below) can let a kind of request through or refuse it without asking you.
4. **Read the diff** in the Changes tab. You can send a follow-up. If you gave the project a check command (in its
   settings, under Check after each turn), such as `make test`, the task also shows whether it passed on that commit: the
   program runs it after each turn on the commit's files alone, in a sandbox with no network (or, when its settings say
   so, only when you ask with Run the check). Workroom has no review of its own: a second agent that
   reviews the work is a step of a workflow you write
   ([an example](docs/examples/workflows/build-and-review.yaml)).
5. **Merge it or discard it.** The merge is a local `git merge` into the branch that is checked out in your project
   folder. If the branch conflicts, "Update from" brings the base branch in and the agent resolves it. After the
   merge the task's worktree is removed and its branch deleted, since the base branch holds the work (a worktree
   with anything in it that is not committed stays; build output such as `__pycache__` does not count); a message to
   the task makes them again. A discarded task's branch stays.
   For a project whose remote takes work by pull request, Push branch and Open draft PR hand the branch on there
   instead: each shows its exact command (`git push`, `gh pr create --draft`) before it runs with your own sign-in,
   and the record keeps what ran. A task's details show its work copy's folder, to open in an editor or a terminal.
   When the project is Workroom's own source and the running program was built in it, the finish says the running
   program is unchanged: build it again your way, then Restart Workroom in Settings.

You can run several tasks at once. If the program is stopped or killed, its agents end with it. At the next start, what
they had written is brought back, and a follow-up resumes the conversation.

An agent has the programs in `/usr/bin` and nothing from your home folder. To give it more, such as a Node.js or Rust
installation, name the tool's own folder: `workroom config set agent.tools /path/to/node`, with a colon between two
folders. Agents can read everything in such a folder. Their commands and the project's check have no network, so a
build needs its packages there too: `workroom doctor`, and adding a project, name the toolchains and package caches
this machine has that agents are not shown (rustup's toolchain, cargo's packages, Node.js, npm's cache, Playwright's
browsers), with the exact `workroom config set` line that shows them read-only.

## What to know first

- The agent's only way to the network is `api.anthropic.com:443`. Its commands have no network at all, so a project's
  packages must already be in the repository, or in a package cache shown read-only (`workroom doctor` names the ones
  this machine has). Files a build makes that the project commits (a built page, generated code) are made by the
  agent in its sandbox like any other change, so the build's tools must be shown there too; a check that builds them
  and compares (`git diff --exit-code` does not work there: the check's copy has no git) is where a stale one shows.
- The agent's own sign-in file is inside its sandbox, read-only, because the `claude` program needs it. Settings are
  switched on to keep it from the agent's tools, and **they are not proven**: nothing has tried to get past them.
- Any program that runs as you on this machine can use the page without the password. The password guards the other
  ways in.
- A project's `CLAUDE.md` and `AGENTS.md` are passed to the agent (both when both are there, `CLAUDE.md` first). Its
  `.claude/settings` files are not used.
- Nothing is pushed for you, and the commits are not signed.

`workroom record verify` checks the record of every step and names each line that was changed, removed or
added by hand. [docs/record.md](docs/record.md) lists every action an entry can name.

`GET /api/health` says whether Workroom can go on with its work: the database answers, the record checks out, there is
room to write, the clock thread is looking, "Before you start" is accepted, and a backup was made in the last two days. Its `status` is `pass`, `warn` or
`fail`, with each check beside it, in the shape of the IETF health-check draft; a `fail` comes with HTTP 503. Each check
is the same item that `workroom doctor --json` and `GET /api/record/verify` give: its `name`, `status`, `words` and, when
there is something to do, `fix`. Like the
rest of `/api/`, it answers only you on this machine, or a browser signed in with the password, so a monitor runs here
as you: `curl -fsS http://127.0.0.1:7480/api/health`.

## Read more

- [docs/architecture.md](docs/architecture.md): how the parts fit, and what they do and do not protect against
- [docs/first-run.md](docs/first-run.md): what happens the first time you run it, and its commands
- [docs/agents.md](docs/agents.md): the agent programs, accounts, local models, organizations, named agents and tools
- [docs/workflows.md](docs/workflows.md): writing a workflow, how one runs, and schedules
- [docs/intake.md](docs/intake.md): webhooks, work that starts from outside
- [docs/messages.md](docs/messages.md): messages between agents
- [docs/team-chats.md](docs/team-chats.md): you and several agents in one conversation
- [docs/notices.md](docs/notices.md): the notifications behind the bell, and What's new
- [docs/budgets.md](docs/budgets.md): what agents use, and the limits you set on it
- [docs/record.md](docs/record.md): every action the record can hold, and what the page says for each
- [docs/roadmap.md](docs/roadmap.md): what is here, what is next, and what the first version leaves out
- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up a clone and propose a change
- [docs/publishing.md](docs/publishing.md): how a change becomes public, and how a release is made
- [AGENTS.md](AGENTS.md): instructions for coding agents that work on this repository
- [SECURITY.md](SECURITY.md): how to report a vulnerability

Licensed under [Apache-2.0](LICENSE).
