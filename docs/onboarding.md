# First run: a design

**Status: phases 1 to 3 are built** (`workroom doctor`, "Before you start", the settings file, and `workroom setup`).
The later phases are a design. Each lands with tests and changes its heading here from planned to built.

## Why

Today a first run is `git clone` and `make run`. That builds from source, needs Rust, and serves the page on
`http://127.0.0.1:7480/`. It asks nothing and checks little:

- It uses the `claude` it finds on PATH and the sign-in already on the machine, without saying so.
- It makes `~/.local/share/workroom` without saying so.
- It does not check for `bwrap`, `socat` or `git` before a task needs them. On a stock Ubuntu 24.04 the sandbox cannot
  start at all until a kernel setting is changed, and the first sign of that is a failed task.
- It never says what an agent can and cannot reach, or that the wall around the agent's sign-in is not proven.
- Its only settings are environment variables, which are easy to lose between runs.
- It stops when the terminal closes, and there is no installed program, only a build in the clone.
- A task commits every file the agent left in the work copy. In a project with no `.gitignore`, that includes
  `__pycache__` and other build output.

This page compares how eleven similar programs handle a first run, then proposes one for this program: screen by screen,
the commands, what the consent step covers, and the order to build it in.

## How others do it

Read from each program's public documentation in December 2026. Where a page did not say, the table says "not stated"
rather than guess. Kandev is AGPL-licensed, so only its README and user docs were read, never its source.

### Install, first run, checks and sign-in

| Program | Install | First run | Checks before work | Sign-in to the model |
|---|---|---|---|---|
| [Hermes Agent][hermes-install] (Nous Research) | Desktop packages, or `curl … install.sh \| bash`. The installer brings its own pinned Python, Node.js and tools, and asks for `sudo` once for one system package | `hermes setup` asks one question, "How do you want to power Hermes?", with five answers from "Free, start now" to "Full Setup". The quick answers skip the sandbox, messaging and service screens, which have their own `hermes setup …` later | `hermes doctor`, first in its recovery list. `hermes config check` | `hermes model` picks a provider, or OAuth to its own portal, or a key set with `hermes config set` |
| [Paperclip][paperclip-readme] | `npx paperclipai@latest onboard --yes`. Needs Node.js 24. `npx paperclipai test-drive` runs a throwaway instance in the foreground | [`onboard`][paperclip-onboard]: Quickstart or Advanced. Quickstart picks local defaults and starts. Advanced asks about database, model, server, storage and secrets. Prints a summary and the next commands | `paperclipai doctor`, suggested afterwards | Not needed to start. A key is checked if given in Advanced | <!-- leak-gate: allow npm package@version, not an address -->
| [Kandev][kandev-readme] | Homebrew, Scoop, `npx`, or `npm -g`. The packaged builds need no Node.js | Not stated | `make bootstrap` installs the build tools for a source build | Each agent's own CLI and sign-in |
| [agent-swarm][swarm-readme] | `curl … install.sh \| bash`, or Docker Compose by hand. Needs 4 CPUs, 8 GB and 40 GB of disk | The installer runs `onboard --yes --preset full`, then the dashboard opens at `/setup`: providers, agents, memory, integrations, first task | The installer checks Docker and Compose, and adds Bun | A provider credential in `.env`. The API and dashboard need `API_KEY` |
| [OpenHands Agent Canvas][openhands-canvas] | `npm install -g @openhands/agent-canvas`, Docker, or a desktop installer. Needs Node.js 24 and `uv` | Open the page, check the backend shows as connected, set a model in Settings, open a folder, start | The setup page lists `node --version`, `uv --version`, `docker ps` for the reader to run | A provider key in Settings, plus a session key between page and backend |
| [Claude Code][claude-quickstart] | `curl … install.sh \| bash`, Homebrew, WinGet, apt/dnf/apk. The native install updates itself | `claude` in a project asks for a browser sign-in, then a [trust prompt][claude-security] for a folder not trusted before | `/sandbox` shows a [Dependencies tab][claude-sandbox] naming missing `bubblewrap`, `socat` or seccomp, and recognises Ubuntu's AppArmor restriction | Claude subscription, Console key, or a cloud provider. An `ANTHROPIC_API_KEY` is used only after you approve it |
| [Codex CLI][codex-cli] | `curl … install.sh \| sh`, npm, Homebrew | "Sign in with ChatGPT" or another method, then a welcome listing `/init`, `/permissions`, `/model` | On Linux it sandboxes with `bwrap` and seccomp. [A folder without version control starts read-only][codex-security] until you trust it | ChatGPT account or other methods |
| [Goose][goose-install] | Desktop (Homebrew, deb, rpm, Windows installer) or a CLI script. `CONFIGURE=false` skips setup | Desktop welcome offers five ways to connect a model. The CLI asks for a provider on first use; `goose configure` later | Not stated | API key, ChatGPT subscription, or a router. Keys go in the OS keyring |
| [Cline Kanban][cline-kanban] (preview) | `npx kanban` in a repository. Needs Node.js 18 | Starts a local server and opens the board in the browser | Not stated | Each agent's own CLI |
| [Conductor][conductor-install] (macOS) | Download the app | On first open it [checks the tools and sign-ins it needs][conductor-install] and walks you through what is missing: `gh auth status`, `claude /login`, `codex login` | The same first-open check | Each agent's own sign-in |
| [Vibe Kanban][vibe-start] | `npx vibe-kanban` | One step: choose your agent, your editor and notifications. No account needed | Not stated | Each agent's own CLI |

### Consent, settings, background running and remote use

| Program | What it asks before acting | Settings | Runs in the background | Reached from another machine |
|---|---|---|---|---|
| Hermes Agent | [Dangerous commands][hermes-security] are judged by `approvals.mode`: `smart` (default), `manual` or `off`. The prompt offers once, session, always or deny, deny is the default, and no answer in 300 s denies. A fixed blocklist holds even with approvals off | `~/.hermes/config.yaml`, secrets apart in `~/.hermes/.env`, set through `hermes config set` | [`hermes gateway install`][hermes-gateway]: a systemd user service or launchd agent; `--system` for boot; `loginctl enable-linger` to survive logout | Messaging: deny by default, per-platform allowlists, and 8-character pairing codes that expire in an hour. The [web page][hermes-web] listens on 127.0.0.1:9119 and **refuses to start on any other address until a sign-in is set up**; the old `--insecure` flag no longer does anything |
| Paperclip | Approval stages, budgets with hard stops, and per-action "Allowed / Ask first / Off" rules, once or saved | `~/.paperclip/instances/default/config.json`; `paperclipai configure` | Its install guide covers a managed install (the README does not give the commands) | [`local_trusted`][paperclip-modes] by default, no sign-in, loopback. `--bind lan` or `--bind tailnet` switches to a mode with sign-in. Even locally, requests from agent processes do not get the person's own rights |
| Kandev | Review gates | Data in `~/.kandev` | [`kandev service install`][kandev-service]: user systemd or launchd, `--system` for boot; uninstall keeps the data | A guide for Tailscale, Cloudflare Tunnel or a VPN |
| agent-swarm | Review gates; roles on by default; extensions arrive switched off until someone trusted turns them on | `.env` and an `encryption_key` file at mode 600 | Docker Compose, `up -d` | **The API is exposed through a tunnel by default**, behind `API_KEY`; `--no-tunnel` keeps it local. Many chat and issue tools as inputs |
| OpenHands Agent Canvas | The page warns that the agent runs with your user's rights and is not isolated unless you use Docker | Settings page | None for npm; a Docker restart policy; the desktop app starts its backend | `--public` requires a backend key; `--backend-only` and `--frontend-only` split the two |
| Claude Code | Permission modes, switched with Shift+Tab. A new network host prompts. If the sandbox cannot start, **commands run without it** unless `sandbox.failIfUnavailable` is set | `settings.json` at user, project and managed levels | Not applicable | Not applicable to the CLI |
| Codex CLI | Sandbox mode and approval policy; `workspace-write` with `on-request` for a trusted repository; network off by default | `~/.codex/config.toml` and named profiles | Not applicable | Not applicable |
| Goose | [Four modes][goose-perms]: Autonomous (the default), Manual, Smart, Chat only | Shared by desktop and CLI; keys in the keyring | Not applicable | Not stated |
| Cline Kanban | Not stated | Settings page | Not stated | [127.0.0.1:3484][cline-remote]; `--host 0.0.0.0` opens it to the network **with no sign-in**; Tailscale recommended; warns it gives full access to the repository and terminal |
| Conductor | Some tool calls wait for approval in local workspaces. Local agents have your user's rights | Settings page; per-project setup scripts | It is a desktop app | An iOS app can drive local workspaces; a paid cloud runs agents in sandboxes |
| Vibe Kanban | Not stated | Settings dialog | Not stated | Needs a self-hosted server |

### What to take from them

1. **A fast first answer, and depth later.** Hermes asks one question; Paperclip offers Quickstart or Advanced. Both
   leave the rest to commands a person can run when they need them.
2. **A named check that prints fixes.** `hermes doctor`, `paperclipai doctor`, Claude Code's Dependencies tab and
   Conductor's first-open check all name what is missing and how to get it. Claude Code goes furthest for this
   program's case: it recognises Ubuntu's AppArmor restriction and gives the narrow fix first.
3. **Fail closed.** Claude Code runs commands unsandboxed when the sandbox is missing, unless told not to. Codex starts
   read-only in a folder it cannot vouch for. Hermes refuses to listen beyond loopback without a sign-in. This program
   should take the second and third and never the first.
4. **Nobody explains the boundary in plain words up front.** The closest are Codex's and Claude Code's trust prompts,
   which ask about a folder but not about what the agent can reach. A short, honest "what this can and cannot do" screen
   is a gap this program can fill, and it matches how the README already speaks.
5. **A practice run that costs nothing.** Paperclip's `test-drive` is isolated, in the foreground, and installs nothing.
   Hermes offers a free model. agent-swarm offers a one-hour hosted trial.
6. **Service install is one command with an undo.** Hermes and Kandev agree: a user unit by default, `--system` for a
   machine that should start at boot, linger explained, and uninstall that keeps the data.
7. **Settings through the program.** `hermes config set` writes the right file. Secrets, if any, live apart from
   settings.
8. **Remote use is opt-in.** The three that open the page to a network by flag (Cline Kanban, Paperclip, agent-swarm)
   differ on sign-in; the safe pattern is that a non-loopback address needs a sign-in first, and a private network
   (SSH tunnel, Tailscale) is the documented way.

## The proposed first run

### The shape of it

```
install ──► workroom setup (terminal) ──► workroom start ──► page: before you start ──► first project ──► practice run ──► first real task
              checks, fixes, consent,                          (only if consent was not
              settings, optional service                        given in the terminal)
```

The terminal does what needs the terminal: checks, and the fixes that need `sudo`. As built, `workroom setup` runs the
checks, then the settings, then the consent step, because a setting can change what the consent text says. The page does what is easier to read
on a page: the consent screen, the first project and the practice run. Each step can be run again on its own later.

The program never runs `sudo` itself and never changes a system setting. It prints the exact command and why, and
checks again afterwards. It never offers to sign anyone in to Claude and never reads the sign-in (decisions.md, entry 6).
It can start the unmodified `claude` in the same terminal so the person signs in there.

### Screen 1: checks (terminal, `workroom setup` or `workroom doctor`)

Each line is a result and, when it fails, the fix. A blocking failure stops `workroom start` with a pointer to this
command. A warning does not.

```
workroom doctor

  ok    Linux, kernel 6.8
  ok    git 2.43
  FAIL  bubblewrap (bwrap) is not installed
          sudo apt-get install bubblewrap
  ok    socat 1.8
  FAIL  bubblewrap cannot make a user namespace: Ubuntu's AppArmor restriction is on
          The narrow fix lets only /usr/bin/bwrap do it (lasts across reboots):
            sudo tee /etc/apparmor.d/bwrap  …  (the full file is printed with --fix-text)
            sudo systemctl reload apparmor
          The broad fix lets every program do it, until the next reboot:
            sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
  ok    systemd user session (agents run in their own scopes)
  ok    claude 2.x found at /usr/local/bin/claude
  warn  no Claude sign-in found. Run `claude` once and sign in, or answer yes below to start it now
  ok    data folder ~/.local/share/workroom (will be made; 40 GB free)
  ok    port 7480 is free on 127.0.0.1

2 problems block the sandbox. Fix them and run `workroom doctor` again.
```

What is checked, in this order, and why each is blocking or not:

| Check | How | Blocking |
|---|---|---|
| Linux | `uname` | Yes. The sandbox is built on Linux namespaces |
| `git` present and new enough for worktrees | `git --version` | Yes |
| `bwrap` present, its version, and its features | `workroom-fence describe` | Yes if missing. A version before 0.8.0 is a warning that names the gap (architecture.md) |
| A sandbox actually starts | Start a fenced `true` with no network and read its exit status | Yes. This is the real test; the AppArmor check below only explains a failure |
| Ubuntu's user-namespace restriction | Read `/proc/sys/kernel/apparmor_restrict_unprivileged_userns` and check for a profile for the `bwrap` on PATH | Explains the failure above; prints the [narrow fix first][claude-sandbox], the [Ubuntu explanation][ubuntu-userns] linked |
| `socat` | `socat -V` | Yes. The agent's one socket to the proxy needs it |
| systemd user session | The user's systemd manager answers | A warning without one: agents then run without a scope, so no memory or process limit holds them. A failure when `XDG_RUNTIME_DIR` is set and the manager does not answer, because scopes would be tried and fail |
| The agent program | `WORKROOM_AGENT_PROGRAM` or `claude` on PATH, and `--version` | Yes |
| A sign-in exists | That the sign-in file exists, without opening it | Warning only. The person may use another way the program supports |
| Data folder | Can be made and written; free space | Yes if it cannot be written |
| Port | Free on 127.0.0.1 | Yes for `start`, with the flag to pick another |

`workroom doctor --json` prints the same as data, for the page and for scripts. The exit code is 0 when nothing blocks.

### Screen 2: before you start (consent)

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
- As built, every start of an agent asks first: a task's start, a follow-up, a review, an update and a retry.

### Screen 3: settings (terminal)

`workroom setup` shows what it found and asks only what it cannot guess:

```
Settings, saved to ~/.config/workroom/config.toml

  data folder       ~/.local/share/workroom        (Enter to keep)
  page              127.0.0.1:7480                 (Enter to keep)
  agent program     /usr/local/bin/claude          (found on PATH)
  tool folders      none   Agents get /usr/bin only. Add a Node.js or Rust folder? (path, or Enter for none)
  network list      api.anthropic.com:443

Start `claude` now to sign in? [y/N]
Install as a service that starts when you log in? [y/N]
```

- The file is `$WORKROOM_CONFIG`, else `$XDG_CONFIG_HOME/workroom/config.toml`, else `~/.config/workroom/config.toml`. Its keys are the
  environment variables of today, under plain names: `home`, `port`, `agent.program`, `agent.login_file`,
  `agent.egress`, `agent.tools`, `agent.extra_ro`.
- Order of precedence: a flag, then an environment variable, then the file, then the default. Today's variables keep
  working, so nothing that already runs breaks.
- `workroom config path | list | get KEY | set KEY VALUE | unset KEY`. `set` checks the value the same way `start`
  would, so a typo is caught at once and not on the next task. A file with a key the program does not know, or a value
  that is not a plain string (or a number, for the port), is refused as a whole.
- As built, `setup` asks two things only: tool folders, when none are set, and whether to start the agent program to
  sign in, when no sign-in is found. The other values are shown, and `workroom config set` changes them. The service
  question waits for phase 5.
- The file holds no secrets. The program has none to hold yet. When it does (a page password, later an API key for the
  relay in the roadmap), they go in a separate file at mode 600, as Hermes does.
- A setting that widens what an agent can reach (a tool folder, a read-only bind, a network place) is marked as such
  when it is set, and changes a fact on the consent screen, which then asks again.
- Reading TOML needs a small library. It needs a licence that `make licences` accepts and a reason in its pull request.

### Screen 4: the first project (page)

Adding a project already checks that it is a git repository with a commit. The first-run version also says what will
go wrong before it does:

| Check | What the page says |
|---|---|
| No `.gitignore`, or one that misses common build output | "A task commits every file the agent leaves. Build output such as `__pycache__`, `node_modules` or `target` would be committed. Add a `.gitignore`?" The page shows a starting file for the languages it sees and commits it on its own branch only when asked |
| Uncommitted changes | "Tasks start from your last commit. Your uncommitted changes are not in the copy" |
| Size | "Each task copies the project's files, about 1.2 GB here, once per task" |
| The project needs tools the agent lacks | Seeing `package.json`, `Cargo.toml`, `pyproject.toml` and the like, it names the tool and how to add its folder |
| Packages not in the repository | "The agent's commands have no network, so they cannot install packages" |
| A `CLAUDE.md` | "Passed to the agent" when present; nothing when absent |

The `.gitignore` gap is also a bug apart from onboarding. The copy back already refuses links and git metadata; it
should also leave out, by default, the folders that a fresh `.gitignore` for the project's language would ignore, and
say so in its report. That fix belongs in its own pull request with a test, whatever happens to this design.

### Screen 5: a practice run (page, free)

A practice task on a small sample repository that the program makes in its data folder, with the stand-in agent that
`make test-flow` already uses. It costs nothing and needs no sign-in. It walks through the parts that are new to people:

1. The task starts, and the page points out the sandbox and the network list.
2. The stand-in asks to use a tool. The page explains the card, and the person answers it.
3. The stand-in writes a change. The page opens the Changes tab.
4. The person asks for a review, then merges into the sample, or sends it back.
5. The page shows that step in the record, and `workroom record verify` passing.

It can be skipped, and run again from the help menu. The sample repository is deleted with it.

### Screen 6: the first real task

On the person's own project, with suggested first tasks that read more than they write, as Claude Code's and Codex's
quickstarts do: "Tell me about this project", "Find the tests and say how to run them". The first real task is where
the first real usage cost happens, and the page says so once.

## Commands

| Command | What it does | Phase |
|---|---|---|
| `workroom doctor [--json]` | The checks, and the fix for each failure. Changes nothing | 1 |
| `workroom setup` | Checks, then settings, then consent (later also the optional service). Safe to run again: it keeps what is set | 1 to 3 |
| `workroom setup --accept VERSION` | Accept the consent text of that version without a prompt | 2 |
| `workroom consent show / accept VERSION / withdraw` | Read, accept, or take back the acceptance | 2 |
| `workroom config path / list / get / set / unset` | Read and change the settings file | 3 |
| `workroom start` | As today, but refuses to start when `doctor` finds a blocking failure, and names it | 1 |
| `workroom service install [--system] / uninstall / status / logs` | A systemd user unit; `--system` for a machine that starts at boot. Uninstall keeps the data | 5 |
| `workroom password set / clear` | A password for the page | 7 |
| `workroom start --host ADDRESS` | Listen on an address other than loopback. Refused without a password | 7 |

## Phases

Steps 1 to 3 come first, in this order. Each later phase needs its own yes before it starts.

### 1. Checks: `workroom doctor`, and `start` refusing when a check blocks (built)

- Every check in the table above, as plain lines and as `--json`.
- `start` runs the blocking checks and stops with the same words.
- **Done when:** on a stock Ubuntu 24.04 with nothing installed, `doctor` names bubblewrap, socat and the AppArmor
  restriction with their fixes; after the fixes, it passes and a fenced `true` has run. Tests plant each failure
  (a PATH without `bwrap`, a `bwrap` that cannot make a namespace, a missing `claude`) and require the right line.
- **As built:** the checks look at the system's own programs by path (`/usr/bin/bwrap`, `/usr/bin/socat`,
  `/usr/bin/git`), as the sandbox does, not on PATH. Unit tests name stand-ins for missing programs and for a
  bubblewrap that fails with Ubuntu's "setting up uid map" error, and `make test-flow` runs `doctor` against the real
  machine. A real stock Ubuntu 24.04 with the restriction on has not been tried yet.

### 2. Consent (built)

- The text, its version and hash; the screen on the page and in the terminal; the record entry; `consent show` and
  `withdraw`; starting a task is refused before acceptance. Since version 2 the text lists the person's own rules
  (`rules.*` settings) instead of fixed lines on what an agent will and will not do, and a change of rule asks again.
- **Done when:** a task cannot start on a fresh data folder before acceptance (a test), the record holds the
  acceptance, and changing the network list puts the screen back (a test).

### 3. Settings file (built)

- `config.toml`, the precedence order, `workroom config`, and `setup` writing it. Since added: a Settings panel on the
  page that shows each setting with what decided it and changes the same file, used from the next start.
- **Done when:** every current environment variable still works and wins over the file (tests), `config set` refuses
  a value `start` would refuse, and a widening setting asks for consent again.

### 4. First project check, and the copy back leaving build output out (built)

- The checks in Screen 4, and the separate fix to the copy back.
- **Done when:** a task in a Python project with no `.gitignore` commits no `__pycache__` (a test), and the page
  explains why.
- **As built (the check):** "Add project" on the page checks the folder first and shows the result before anything
  is added: the repository and its branch, what is not committed, build output the ignore rules miss for the kinds of
  project it sees (Python, Node.js, Rust, Go, Ruby), the size of a task's copy, whether the agent has the program each
  kind needs (in `/usr/bin` or a tool folder, and where it is on this machine when it does not), whether its commands
  can reach the package registries, and whether a `CLAUDE.md` is committed. A check that fails keeps the Add button
  off; a warning does not. `POST /api/projects/check` gives the same checks and changes nothing. The checks of the
  folder as a git repository are all in one function (`first_project.rs`, `repository`), apart from the ones that read
  its files. Not built yet: offering to commit a starting `.gitignore` on a branch of its own (the page shows the lines
  to add instead), and the same checks in the terminal.
- **As built (build output):** left out where the task commits, not in the copy back: a task's commit skips new files
  in `__pycache__`, `node_modules`, `.pytest_cache` and `.mypy_cache` folders at any depth, and in `target` at the top
  of a project with a `Cargo.toml`, unless the project already tracks a file in that folder. The files stay in the
  task's worktree, so the agent's next turn still has its caches, but they are in no diff and no merge. The session
  names the folders this turn's work wrote into ("Not committed, as build output"), and the record holds a
  `work.left_out` entry. Tests: `worktree` unit tests, and a flow check that a task in a project with no `.gitignore`
  commits no `__pycache__`.

### 5. Installed program and service

- Releases of a prebuilt `workroom` and `workroom-fence` for Linux x86-64 and arm64, with checksums, from the release
  workflow in [publishing.md](publishing.md). An install script that downloads one, checks its checksum, puts it in
  `~/.local/bin`, and then runs `workroom doctor`. It never runs `sudo`.
- `workroom service install`: a systemd user unit, `loginctl enable-linger` explained, and `--system`. Stopping or
  restarting the service ends running agents, as stopping the program does today; the page says so before a restart.
- **Done when:** a fresh machine goes from the install line to the page without Rust, and `service uninstall` leaves
  the data in place.

### 6. Practice run

- The sample repository, the stand-in agent, the guided steps.
- **Done when:** a person with no Claude sign-in can finish it, and `make test-page` drives it.

### 7. Password and other machines

Built (decisions.md, entry 12), with `--host` in place of `--listen`, the name most of the programs compared use.

- A password for the page, stored hashed in its own file beside the settings, and a session cookie. Without a
  password, a non-loopback `--host` prints a one-time setup link at start instead (it was refused at first, as Hermes
  refuses); there is no flag to go without a password.
- The documented ways to reach it from another machine are an SSH tunnel, or `--host` with the password behind
  whatever the person already uses for HTTPS and remote access (a reverse proxy, a load balancer, a VPN). Workroom
  brings none of its own.
- **Done when:** with one, a request without the cookie is refused (a test). Since December 2026, `--host` without a
  password no longer exits: it prints a one-time setup link, and the browser that opens it chooses the password
  (decisions.md, entry 12). architecture.md's line about other programs
  is updated in the same pull request.

## Decided, and still open

- **The program does not run fixes with `sudo` itself.** It prints the command and why, the person runs it, and the
  program checks again. Of the eleven programs surveyed, only the Hermes installer runs `sudo` on its own, for one
  system package and after asking. Claude Code prints the bubblewrap, socat and AppArmor commands and never runs them.
  Hermes and Kandev print `loginctl enable-linger` and leave `--system` service installs to a `sudo` the person types.
  The rest need no privilege to install.
- **Phase order after 3: the first-project check, then the installed program, then the practice run, then the
  password.** Nearly every program surveyed makes a prebuilt download its front door and leaves building from source to
  contributors, so the installed program comes before the practice run. Service install and remote access are
  separate commands a person runs later, never part of the first run, except agent-swarm, whose installer starts a
  background stack with a public tunnel by default. A practice run is rare (Paperclip's `test-drive`, Hermes' free
  model, agent-swarm's hosted trial), so it waits until a stranger's first run matters. The first-project check stays
  first because the `__pycache__` commits are a real harm today.
- **Open: the name in the commands.** Everything here says `workroom`; the final name is open (roadmap.md).

<!-- Sources -->
[hermes-install]: https://hermesagent.com/docs/getting-started/installation
[hermes-security]: https://hermesagent.com/docs/user-guide/security
[hermes-gateway]: https://hermesagent.com/docs/user-guide/messaging/
[hermes-web]: https://hermesagent.com/docs/user-guide/features/web-dashboard
[paperclip-readme]: https://github.com/paperclipai/paperclip
[paperclip-onboard]: https://www.mintlify.com/paperclipai/paperclip/cli/onboard
[paperclip-modes]: https://docs.paperclip.ing/deploy/deployment-modes
[kandev-readme]: https://github.com/kdlbs/kandev
[kandev-service]: https://github.com/kdlbs/kandev/blob/main/docs/run-as-a-service.md
[swarm-readme]: https://github.com/desplega-ai/agent-swarm
[openhands-canvas]: https://docs.openhands.dev/openhands/usage/agent-canvas/setup
[claude-quickstart]: https://code.claude.com/docs/en/quickstart
[claude-security]: https://code.claude.com/docs/en/security
[claude-sandbox]: https://code.claude.com/docs/en/sandboxing
[codex-cli]: https://developers.openai.com/codex/cli/
[codex-security]: https://developers.openai.com/codex/agent-approvals-security
[goose-install]: https://goose-docs.ai/docs/getting-started/installation
[goose-perms]: https://goose-docs.ai/docs/guides/goose-permissions
[cline-kanban]: https://docs.cline.bot/kanban/getting-started
[cline-remote]: https://docs.cline.bot/kanban/remote-access
[conductor-install]: https://www.conductor.build/docs/installation
[vibe-start]: https://www.vibekanban.com/docs/getting-started
[ubuntu-userns]: https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces
