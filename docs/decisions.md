# Decisions

The choices that shape this program, why they were made, and what would change them. To change one, edit its entry in
the pull request that changes the code.

## 1. The first version runs on your machine, for one person

There is no server, account or telemetry. The page listens on 127.0.0.1 unless it is told another address, where
every other browser needs a page password (entry 12).

- **Why:** the agent programs, their sign-ins and the code are already there, and nothing has to be sent elsewhere.
- **Not chosen for now:** a hosted service, which would hold other people's code and credentials.
- **Would change it:** use by a team, which first needs a real sign-in.

## 2. Rust, in one program

- **Why:** the program starts untrusted processes and handles their files, where memory errors and unchecked failures
  cost most. One binary is easy to install, and the sandbox needs close access to system calls.
- **Not chosen:** Go, which was also tried in a trial build of the process supervisor. Node.js, which the first
  prototype used and which needs a runtime and packages on the user's machine.
- **Would change it:** nothing expected.

## 3. bubblewrap makes the sandbox

The system's `bwrap` is run as a separate program, with an argument list built here.

- **Why:** it is small, widely packaged and gets its security fixes from the distribution, and very little
  boundary-setting code is ours. `make test-fence` starts it and checks the result from outside.
- **Not chosen:** a library that sets up namespaces inside this process, or our own namespace code, both of which put
  more of the boundary in this repository. Containers, which need a daemon or an image. Virtual machines, which are a
  stronger boundary at a much higher cost in setup and in what a machine must support.
- **Would change it:** a fault in bubblewrap that this profile cannot avoid, or a need to run code that is hostile rather
  than merely mistaken. The session interface lets another backend be added.

## 4. An agent works on a copy

The agent never gets the git worktree. Files are copied in, and what changed is copied out against a list kept outside
the sandbox.

- **Why:** git runs programs named in its metadata. If an agent could write there, your next `git status` could run its
  code outside the sandbox.
- **Not chosen:** giving the agent the worktree itself, for that reason. A patch made inside the sandbox, which git
  outside it would then have to apply as untrusted input.
- **Would change it:** repositories so large that copying is too slow. A copy-on-write file system would be tried first.

## 5. The network is an allowlist on a socket

The proxy passes `CONNECT host:port` to listed places and refuses everything else. It does not decrypt what passes.

- **Why:** the agent program makes its own encrypted connection with its own sign-in, and this program has no reason to
  see either.
- **Not chosen:** sharing the machine's network, which also exposes every local service. A proxy that decrypts, which
  would hold the user's credentials.
- **Would change it:** keeping an API key out of the sandbox altogether, which needs a relay that adds the key outside.
  That can be added beside the proxy.

## 6. The unmodified agent program, with its own sign-in

The first supported agent is Claude Code, started as published and driven through its own command-line stream. This
program does not offer a sign-in and does not collect or store one.

- **Why:** [Anthropic's terms](https://code.claude.com/docs/en/legal-and-compliance) let a person sign in to the
  unmodified program with their own subscription, and do not let a developer collect or pass on those credentials.
- **Not chosen:** the Agent SDK, for which the same page asks for API keys. Reading a terminal's screen, which gives no
  reliable way to answer a permission request.
- **Would change it:** a change in those terms. Other agents are expected through the
  [Agent Client Protocol](https://agentclientprotocol.com), so stored data keeps this program's own event shapes.

## 7. A record that shows changes

Every step is one line of JSON that holds the hash of the line before. The hashes are also kept in SQLite.

- **Why:** when several agents work and a person approves, "who did what, and who allowed it" needs an answer that can be
  checked. Plain lines can be read and checked without this program.
- **Not chosen:** a database table alone, where an edit leaves no trace. A signature on each entry, whose key would sit
  beside the record and protect little on a single account.
- **Would change it:** several people or machines, which makes signatures or an outside witness worthwhile.

## 8. Public from the start, under Apache-2.0

- **Why:** the licence is permissive, common, and includes a patent grant. Building in the open keeps the checks in
  [publishing.md](publishing.md) in daily use.
- **Not chosen:** MIT, which says nothing about patents. A copyleft licence, which limits who can build on it.
- **Would change it:** nothing expected. Changing a licence later needs every contributor's agreement.

## 9. A wall around the sign-in, made of the agent program's own features

The agent program gets managed settings that close its sign-in to its own tools: its command sandbox, its deny rules, and
a check by this program before every tool call. Text shaped like a sign-in token is also taken out of what is stored.

- **Why:** by entry 6 the unmodified program needs its own sign-in, so the file has to be where the program runs. Its
  tools do not need it.
- **Not chosen:** a relay that holds the sign-in outside the sandbox, which the terms in entry 6 do not allow for a
  subscription. A second sandbox for the tools alone, which is a stronger wall but means replacing the program's tools.
- **Would change it:** a test that gets past it. None has been tried with the real program, so it counts as not proven.

## 10. A first run that checks, tells, and asks once

`workroom doctor` checks the machine and starts a sandboxed program to be sure. "Before you start" says what an agent
can reach, built from the settings the program runs with, and no agent starts until it is accepted. Settings live in a
file, behind the environment variables of the same meaning.

- **Why:** a sandbox that cannot start used to show up as a failed task, and nothing said what an agent could reach.
  The programs compared in [onboarding.md](onboarding.md) either check and print fixes, or fail closed; none says
  plainly what its agent can reach.
- **Not chosen:** running fixes with `sudo` for the person, which only one of the programs compared does, for one
  package. Falling back to running agents without the sandbox when it cannot start, which one of them does by default.
  A "yes to everything" flag for the consent step: a script must name the text's version. A settings format of our own,
  which a person would have to learn: TOML is read with `toml_edit`, which keeps comments when a value is changed.
  Naming the agent program by its real path in the text: Claude Code's own install keeps each version in a file of
  its own, so every update would ask again. The text names the program as it was found or set, so a link moved to
  another program is not asked about.
- **Would change it:** a setting that holds a secret, which goes in a file of its own, or several people on one
  machine, where an acceptance is one person's.
- **The page's Settings panel** writes the same file with the same checks, and puts each change in the record. A
  change is used from the next start, not at once: an agent at work keeps the settings it started with, and a wider
  reach meets "Before you start" at that start instead of mid-task. The data folder is not changed from the page,
  which would come back empty. Not chosen: settings kept by the page alone, which `workroom config` and a hand-edited
  file would not see.
- **Restart from the page** (Settings' restart bar): the program starts itself again in the same process (`exec`),
  with the same command line and environment, which is what Ctrl+C and `workroom start` in its terminal would do. It
  is refused while an agent or a check is at work, since it would end it, and when the saved settings would stop the
  start; idle sandboxes are ended first, and the restart is written to the record. A start on any free port comes back
  on the port it had. Signed-in browsers elsewhere sign in again, as after any stop. Not chosen: applying settings to
  the running program, which would change an agent's reach under it.

## 11. Your rules, not ours

What an agent may do without asking is the person's to set: `rules.edits`, `rules.commands` and `rules.other_tools`
each say allow, ask or deny, and `rules.finish_unreviewed` says whether a task no review approved may be finished. They
are settings like the others, so the file, the variables, `workroom config` and the Settings panel all reach them.
"Before you start" lists them in place of fixed lines about what Workroom will and will not do.

- **Why:** Workroom is meant for any kind of work, not only code, and the people using it know what their work needs.
  A list of things the program refuses on their behalf ("will not merge") reads as the program's judgement, and some of
  it does not fit work that is not a git repository.
- **Kept fixed:** what keeps the rules honest, not what they allow. A question an agent puts to the person is theirs to
  answer. A reviewing agent only reads. An agent cannot change the rules: the settings file is outside its sandbox. A
  change of rule shows "Before you start" again, whose acceptance in the record holds the rules it was given with.
  The sandbox, the network list and the record are features, not rules.
- **The defaults** are what Workroom did before: every request asks, and a task may be merged without a review when
  the person presses for it. Nobody's setup changes behaviour; the text changes, so it is accepted once more.
- **Not chosen:** reading files as a rule: the agent program reads its own work copy without asking, so a rule could
  not hold. Presets ("careful", "hands-off"): later, once the rules have been used.
- **Per project, since:** one set of rules and reach did not fit two kinds of work on one machine, such as a game that
  needs its platform's API and a library that needs nothing. A project can have its own network list, tool folders,
  other read-only folders and rules (`[projects."DIR"]` in the same file), each in place of the setting every project
  has. They are settings like the others: kept outside the sandbox, checked as `start` checks them, written to the
  record when the page changes them, used from the next start, and named in "Before you start", which asks again when
  they change. A project is named by its folder, not by an id in the data folder, so the file means the same to a
  person reading it and survives a new data folder. The agent program, its sign-in, the data folder and the port stay
  the same for every project: they are this machine's, not the work's. The project table is where a later per-project
  setting goes too, such as the tool servers (MCP) an agent of that project may use, which today it may not.
- **"Always allow", since:** an answer to a request can stand for later ones, for the rest of the task or for every
  task of the project, and on a command for the words it starts with ("cargo test"), so allowing one test run no
  longer allows every command. A prefix covers only one simple command: a line with `;`, `&`, `|`, `` ` ``, `$`, a
  redirection, a group or a backslash is never covered and asks, since what follows such a character is a command of
  its own. These are answers, not settings: they hold at once, live in Workroom's database, are written to the record
  with what they cover and where, and a project's are listed in its settings with Take back. They do not change
  "Before you start", which names the rules they sit under. A rule that refuses a kind of request wins over them, and
  a question to the person or a reviewer's reading is never changed by them. Not chosen: patterns (`cargo *`), which
  read wider than they look; and allowing a prefix through `&&`, which would need a shell parser to be right.
- **Would change it:** work that is not a git repository, where "finishing" a task is a step other than a merge.

## 12. Reached from elsewhere: an address, a password, and nothing more

The page listens on 127.0.0.1 and needs no sign-in there, as before. `--host ADDRESS` (the setting `host`,
`WORKROOM_HOST`) makes it listen on another address. With no page password set yet, that start prints a one-time setup
link, and the browser that opens it chooses the password; `workroom password set` does the same from the terminal. A
browser that is not this user's own on this machine (another machine, another account here,
a proxy, a request addressed to another name) gets a sign-in page, and a session cookie once it signs in. HTTPS, single
sign-on and how a phone reaches the machine are left to what the person already uses in front of it: a reverse proxy,
a load balancer, a VPN.

- **Why:** the programs compared (Hermes Agent, Paperclip, Kandev, OpenHands, agent-swarm, code-server, Coder, Open
  WebUI) all start on localhost, and the ones that open to a network ask for a password or key first; Hermes refuses
  to start without one, with no flag to skip it. None embeds a web server, a certificate service or a particular VPN.
  Workroom is meant to fit whatever network a person or a company already has, not bring one.
- **The password:** an Argon2id hash in `page-password` beside the settings file, mode 600, outside every agent's
  sandbox. Sessions are random tokens kept in memory for a week at most; a changed or cleared password ends them all.
  Wrong passwords: 5 a minute and 30 an hour, then the page stops checking for a while. The cookie is `HttpOnly` and
  `SameSite=Strict`, and `Secure` when a proxy says the browser came over HTTPS. Changes still come only from the
  page's own origin.
- **The first password is chosen in the browser, from a link only the terminal shows**, as Jupyter's token link and
  Paperclip's board-claim link work. Compared (December 2026): Home Assistant, n8n, Open WebUI and Portainer let the
  first visitor make the admin account, which is easiest but lets whoever arrives first take the instance (Open WebUI
  lists it as an accepted risk; Portainer shuts down after 5 minutes without one). Hermes and Workroom before this
  asked for a command first; code-server writes a random password to its config file; OpenHands takes a key from the
  environment. The link is as easy as a first-visit page and safe on a network, because the code is in the terminal
  alone: one use, gone at the stop, never in the record.
- **A proxy is not trusted** to say who is asking: a request that carries a forwarding header, or names a host other
  than 127.0.0.1 or localhost, needs a sign-in even when the proxy runs as this user.
- **Not chosen:** an embedded reverse proxy such as Caddy, which is a second program in another language and whose
  automatic certificates need a public domain and open ports, which a home machine rarely has. A built-in tunnel or
  VPN (Tailscale, Cloudflare Tunnel), which would pick one network for everyone. A flag that listens on the network
  without a password. Accounts for several people: one password, one person, as in entry 1.
- **Would change it:** a team on one Workroom, which needs accounts and single sign-on; a release as a container
  image, which needs the password set from the environment (as Open WebUI's `WEBUI_ADMIN_PASSWORD` and n8n's owner variables do).

## 13. Any folder can be a project, and finding it is the program's job

A project used to be the typed path of a git repository with a commit. Now the Add a project dialog (and the setup
step) offers four more ways in: the git repositories found under the home folder, newest first; clicking through
folders; a clone from an `https://`, `ssh://` or `user@host:path` address; and a new empty folder. A folder git does
not track can be added too: the check says that adding it starts tracking it (`git init` and a first commit of its
files, build output left out through `.git/info/exclude`) and names files that look like secrets, and the button
says "Start tracking and add". Each way ends in the same first-project check; nothing is a project before its Add
button.

- **Why:** Workroom is meant for any work that is files (entry 11), and people should not have to know a path or
  run `git init` first. Compared (December 2026, from their documentation and pages): Vibe Kanban offers recent
  repositories, a folder browser that marks git repositories, and a new repository; Conductor offers a local
  repository, a GitHub repository, and a quick start; Zenflow offers a blank repository, a GitHub clone, a folder
  on the computer, and suggested recent folders. Kandev's local path, remote and scan are known from using it, not
  from its code (AGPL).
- **Git stays the way a task's copy is kept apart**, not something the person has to bring: a folder of chapters
  gets the same branch, copy, diff and finish as a program. What finishing means for work that is not code is still
  entry 11's open question.
- **A clone uses the person's own git sign-in** (their settings, SSH keys and agent, credential helper, proxy). It is
  the second place, after the merge's author name, where Workroom reads their git settings; it still runs no hook,
  asks nothing, takes no submodule, and speaks only HTTPS and SSH whatever the settings rewrite the address to. A
  token written into an address is taken out before it is shown or recorded.
- **Not tracked:** the top of the file system, the home folder itself, and any folder that holds Workroom's data or
  is inside it. A new folder is not made inside a repository.
- **Not chosen:** a scan of the whole disk (slow, and mostly other programs' files): the home folder, four folders
  down, skipping hidden and tool folders, for five seconds at most, with "look in" to point it elsewhere. Signing in
  to GitHub or another host from the page: a clone works with whatever git already reaches, and accounts are a later
  change. Excluding secret-looking files by itself: the person is told and decides.
- **Would change it:** people whose work lives somewhere a scan of the home folder does not reach (a second disk, a
  network share), which would want a saved list of places to look.

## 14. Other agents through the Agent Client Protocol, version 1

Antigravity CLI, Copilot CLI and any other program that speaks the [Agent Client Protocol](https://agentclientprotocol.com)
itself are started unmodified in their ACP mode, signed in to the person's own account, behind the same fence as
Claude Code (`agent.kind`, [agents.md](agents.md)). Their events are turned into Claude Code's event shapes, and their
permission requests go to the same rules, by the kind of tool call.

- **Why:** each maker's own ACP mode is the interface it supports for other programs to drive it: Antigravity's terms
  name "wrapping it with a third-party user interface (e.g., via agent client protocol)" as allowed, and GitHub's
  documentation names ACP for third-party tools. One protocol covers every such agent.
- **Version 1:** version 2 is still a preview. Antigravity CLI 1.5 and Copilot CLI 1.0 both answer version 1.
- **Not chosen:** Gemini CLI, whose terms warn that use from third-party software may cost the account. Driving a
  program's headless print mode (`agy -p`), which has no way to answer a permission request. An ACP adapter around
  Claude Code, which is an Agent SDK program and so would need an API key under Anthropic's terms. Offering the agent
  Workroom's file system or terminal over ACP: its own tools already work in the sandbox.
- **Their sign-in:** shown to the program only until its conversation is open, and taken out of the sandbox before the
  prompt ([agents.md](agents.md)). Not chosen: their own hooks and permission files as a wall like entry 9's. Copilot
  CLI takes policy files only when the system's administrator owns them, which a sandbox made without root cannot
  show; a project's own settings can switch a user's hooks off; and Antigravity CLI 1.5.25 lets a tool call through
  when a user's hook fails.
- **Would change it:** a stable version 2, which marks where a message ends and carries a question to the person; a
  program that must read its sign-in again during a turn; or a change in their makers' terms.
