# Agent programs

Workroom runs agent programs as their makers publish them, each signed in to the person's own account. It knows five
kinds. Four are chosen with `agent.kind` for every project or for one:

| `agent.kind` | Program | How Workroom speaks to it | Started as |
|---|---|---|---|
| `claude` (default) | Claude Code | Its own command-line stream | `claude -p --input-format stream-json --output-format stream-json ...` |
| `antigravity` | Google Antigravity CLI (`agy`), with Gemini and other models | [Agent Client Protocol][acp] version 1 | `agy acp --disable-telemetry` |
| `copilot` | GitHub Copilot CLI | Agent Client Protocol version 1 | `copilot --acp --stdio --no-auto-update` |
| `acp` | Any other program that speaks the Agent Client Protocol itself | Agent Client Protocol version 1 | `agent.program` with `agent.args` |
| `hermes` | Hermes Agent (Nous Research, open source), on a model server of your own | Agent Client Protocol version 1 | `hermes acp`, on its own Python ([below](#hermes-agent)) |

```
workroom config set agent.kind copilot                       # every project
workroom config project /srv/work/site set agent.kind antigravity   # one project
```

Hermes Agent is the fifth: it runs only as an [account](#accounts) on a model server of your own, so it is named by
that account in `agent.kinds`, not by `agent.kind`.

A project that runs another kind than the rest gets that kind's program as it is found on `PATH`, its sign-in file and
its network list, unless the project sets its own program, words or network list (`agent.program`, `agent.args`,
`agent.egress` of the project), so two projects can run two different ACP programs:

```
workroom config project /srv/work/site set agent.kind acp
workroom config project /srv/work/site set agent.program /opt/my-agent/bin/my-agent
workroom config project /srv/work/site set agent.args "acp --model fast"
```

`agent.program`, `agent.args`, `agent.login_file` and `agent.egress` at the top of the settings file are for the kind
set there. A project's own program or words are named in "Before you start" with the project, and, as every setting
that lets agents do more, ask it again when they change. Words of your own in `agent.args` (for
the main agent or one a task may choose) are named in "Before you start" with the program, which asks again when they
change, since they can take away the program's own sandbox or its questions; going back to the kind's own words asks
nothing.

## Choosing the agent for one task

`agent.kinds` names more agents a person may choose in the New task form, in place of the one the project runs. Each
name is a kind, which is that program with its own default login, or the id of an [account](#accounts):

```
workroom config set agent.kinds copilot,antigravity
workroom config set agent.kinds copilot,work        # Copilot CLI, and the account [accounts.work]
```

The form's Agent menu then offers them, with the project's own agent first; with nothing named, it shows the one agent
the project runs and cannot be opened. A task that chooses another runs that kind's
program as it is found on `PATH`, with that kind's sign-in file and network list, and the project's tool folders, other
folders and rules. A network list or sign-in set for one kind is never given to another. `acp` cannot be named here: it
needs a program of its own, which is set for `agent.kind` or in an account (a [named ACP profile](#accounts), with
its own words, network list and sign-in file). A name that is neither a kind nor an
account stops the start, so a typing mistake does not quietly take an agent away. The Model menu lists the models the chosen agent said
it offers when Workroom asked it at start (`initialize`), its default named by the model it stands for, such as
"Default (Opus 5.5)". An agent that says nothing before it is signed in (Antigravity and Copilot) offers its default
only in the form; its models are in the task's reply box from its first turn.

### What new work runs as

`agent.default` names which of them new work runs as when nobody chooses: a task made with the form's first choice, a
quick chat, an item a webhook, a schedule or another item makes, a chat carried into a task, a new named agent and the
agents an example workflow adds. It is the word of the program `agent.kind` runs or one that `agent.kinds` offers;
anything else is refused, as is taking that account out of the offer or removing it while it is the default. Empty, it
is what each project runs, and a project with an `agent.kind` of its own runs that whatever `agent.default` says: a
project's own setting wins over the one of every project. Where the default is not offered when the work is made (its
program is not found any more, or the project's own `agent.kinds` leaves it out), the work is refused and says why; it
is not run as the project's own login instead. A person with a paid sign-in and a model server of their own picks here which one runs
unless they choose, so a sign-in is never used for work nobody pointed at it. The New task form lists the default
first; the Accounts page marks it ("New work runs as it"), makes another offered one it ("Use for new work"), and the
Add dialog's "Use it for new work" does both in one write (`"default": true` with `"offer": true` on
`POST /api/accounts`). It is switched on there when what new work runs as now could not run: no sign-in, or one that
`agent.login_file = none` keeps from agents. Changing it widens nothing, so "Before you start" does not ask again.

```
workroom config set agent.default local    # the account [accounts.local], offered in agent.kinds
```

With `agent.login_file = none`, the Accounts and Agents pages say the program's own login gives agents no sign-in,
whatever the program says of this machine, and offer no sign-in command for it.

Every agent named is looked for when Workroom starts. One whose program is not installed is left out with a warning,
in the terminal and in `workroom doctor`: tasks are not offered it until it is installed and Workroom starts again.
Any other fault in its settings still stops the start. Each agent offered, with its program, sign-in and network
list, is in "Before you start", which asks again when the list grows. A task made to run an agent that is no longer
offered does not start, and its check does not run: neither is run with another agent's sign-in, network list or
folders instead.

## Accounts

An account is a login you already have: this machine, an agent program, and the folder that program keeps one login
in. Someone with a personal and a work subscription to the same program has two accounts of its kind, and chooses for
each task which one it runs as.

Each kind's own default login is an account without being written anywhere, named by the kind's word: `claude` is
Claude Code signed in at `~/.claude`, as before there were accounts. Settings and tasks from before keep working
unchanged. So no account has the id of such a kind (`claude`, `antigravity`, `copilot`, `acp`); `hermes` has no
default login (Hermes Agent runs only as an account), so an account may be named `hermes`. A second login is a table in the settings file, named by a short id (lower-case letters, digits and dashes):

```
[accounts.work]
kind = "claude"
label = "Work plan"
login_dir = "~/.claude-work"
```

| Key | What it is |
|---|---|
| `kind` | `claude`, `copilot`, `antigravity`, `acp` or `hermes` |
| `label` | What you call it, shown where a task chooses its agent. Without one: the program's name and the id |
| `login_dir` | The program's own folder for this login. Claude Code and Copilot CLI only (`claude`, `copilot`) |
| `program` | The program, when it is not the kind's own as found on `PATH`. An `acp` account needs it: such an account is a named profile of a program Workroom does not know (below) |
| `args` | For an `acp` account: the words after its program that start its ACP mode, split at spaces. Without it, none |
| `egress` | For an `acp` account: the places it may reach, `host:port,...`, as `agent.egress`. Without it, no network at all |
| `login_file` | For an `acp` account: the one file its program keeps its sign-in in, absolute or from your home folder (`~/NAME`), inside your home folder and outside Workroom's data folder and every project. Shown read-only as `agent.login_file` is, never opened by Workroom, and kept from every other agent's tool folders and binds. Without it, no sign-in is shown |
| `base_url` | For a [local-model account](#local-models): the address of your own model server. Claude Code and Hermes Agent (which needs it) only (`claude`, `hermes`), and never with `login_dir` |
| `model` | For a local-model account: the model's name as its server knows it |
| `context_tokens` | For a local-model account: how many tokens the model takes, as a number (`context_tokens = 131072`). Optional; from 1024 to 10000000 |
| `api` | For an [account with an API key](#api-keys): the provider, by name (`anthropic`). Never with `login_dir`, `base_url` or `key_header` |
| `key_header` | For an account with an API key at a gateway of your own: the header that takes the key, beside `base_url` |

**Named ACP profiles.** An `acp` account is a profile of an ACP program Workroom does not know: its program, its
words, its network list and its sign-in file, under an id of its own. Several can run side by side (two local agents on
different models, say), each offered by its id in `agent.kinds` and in New task's Agent menu, each asked what it offers
at start under its own id, and each named with its program and words in "Before you start". An account is never given
what `agent.args`, `agent.login_file` or `agent.egress` say for `agent.kind = "acp"`, which are another program's;
`args`, `egress` and `login_file` are refused for any other kind, whose program Workroom starts by its own words.
Two `acp` accounts of the same program, words, network list and sign-in file are the same login, and refused.

```
[accounts.fast]
kind = "acp"
label = "Fast local agent"
program = "~/bin/my-agent"
args = "acp --model fast"
egress = "llm.example.com:443"
login_file = "~/.my-agent/token.json"
```

The key itself is never one of these: a line named `key`, `api_key`, `token`, `secret` or `password` refuses the
file, with where a key goes instead.

How each program holds a second login:

| Program | A second login | Its sign-in file there | Sign it in with |
|---|---|---|---|
| Claude Code | One folder per login, named to the program with `CLAUDE_CONFIG_DIR` | `<login_dir>/.credentials.json` | `CLAUDE_CONFIG_DIR=<login_dir> claude auth login` |
| Copilot CLI | One folder per login, named with `COPILOT_HOME` | `<login_dir>/config.json`, when the machine has no keyring for it | `COPILOT_HOME=<login_dir> copilot login` |
| Antigravity CLI | None: it has no setting that moves its folder, so it has the one login of this machine. A `login_dir` for it is refused | | `agy login --no-browser` |

A login folder is given as an absolute path or from your home folder (`~/NAME`). It lies inside your home folder, is
not the home folder itself, and meets neither Workroom's data folder nor a project, by its name or by where a link
leads: a project of the settings file or one Workroom knows, and the other way round, a folder that holds or lies in
an account's login folder is not added as a project (nor started with git, whose first commit would take the sign-in); nor is one that holds a sign-in file set by hand (`agent.login_file`) or a kind's default one. It is not the kind's default folder, which is the kind's own account already, and two accounts cannot name the
same login. It need not be there yet: the program makes it when you sign in.

**Signing in is yours.** Accounts' "Sign in here" runs the program's own sign-in for that account in a terminal of
Workroom's (below); or run the command it shows, with the account's folder in it, in your own terminal on the machine
Workroom runs on. Workroom never copies, collects or passes on a sign-in, for an account as for the default login. Whether an account is signed in is asked as the Agents page asks it (below), with the account's
variable set for that one command: `claude auth status` for Claude Code, and for Copilot CLI the shape of the
account's own `config.json` (below).

**A task runs as one account or not at all.** Name the account in `agent.kinds` and the New task form offers it by
its label; "Before you start" asks again first, naming the account and its sign-in file. The task's sandbox is shown
that account's sign-in file, read-only, in the place where the default login's would be, and nothing of any other
login. What holds for the default sign-in holds for it: the wall and the rule that refuses a request naming the
sign-in, taking it out before the prompt for a program without a wall. No tool folder (`agent.tools`) and no
read-only bind (`agent.extra_ro`) may hold or lie in any account's login folder or sign-in file, whichever account an
agent runs as. A read-only bind may not hold or lie in any kind's default sign-in either (a Copilot agent is shown
nothing of `~/.claude`), nor in the home folder's places that hold keys (`~/.ssh`, `~/.config` and the like) or
Workroom's data folder, except a folder of downloaded packages in one (`~/.cargo/registry`, `~/.cargo/git`,
`~/.gradle/caches`, `~/.m2/repository`) by its real place; each bind is looked at again before every turn, so a link pointed elsewhere later is refused.
Such a folder is shown where tools look in the sandbox's home folder, `/tmp/home` (`~/.cargo/registry=/tmp/home/.cargo/registry`):
Claude Code's home folder there. Another agent's home folder is its own folder of the session, where no bind may go
because the agent writes it, so a tool that finds its folder by `HOME` is told the place with its own variable instead:
`CARGO_HOME=/tmp/home/.cargo` when a bind is in `/tmp/home/.cargo`, `RUSTUP_HOME=/tmp/home/.rustup` when one is in
`/tmp/home/.rustup`, `npm_config_cache=/tmp/home/.npm` when one is in `/tmp/home/.npm`,
`PLAYWRIGHT_BROWSERS_PATH=/tmp/home/.cache/ms-playwright` when one is in `/tmp/home/.cache/ms-playwright`, and none
otherwise. Java's tools (Gradle, Maven) go by the sandbox's user entry, whose home is
`/tmp/home`, and need none. `workroom doctor` (and the Setup page) says this when such an agent may run and a bind in
`/tmp/home` has no variable pointing at it. It also names the usual tools and package caches this machine has that
agents are not shown (a Rust toolchain of rustup, cargo's packages, a Node.js on Workroom's `PATH`, npm's cache,
Playwright's browsers, a browser that is a snap and cannot start in the sandbox), each judged by these rules first,
with the exact `workroom config set` line that shows them read-only; adding a project names the ones for its kind. An account whose sign-in file is not there runs
with no sign-in, and the program says so; it is never given the default login in its stead. Workroom moves a task
from one account to another in one case only, the one you set up: an account of `agent.fallback` that reached its
usage limit (below). It never does for a budget or any other reason, and spreads no work across accounts otherwise. A task made for an account that is no longer in the settings, or no longer named in
`agent.kinds`, does not start, and its check does not run. An account takes its kind's network list, and the
project's tool folders, other folders and rules.

A named agent (below) can name an account with `account: work`; the account must be there and of the agent's `kind`.

**An account that reaches its usage limit rests until the limit resets.** Claude Code says so while a turn runs
(a `rate_limit_event` whose status is `rejected`, with the window, such as `five_hour` or `seven_day`, and when it
resets; paid overage does not count). The turn ends, and Workroom:
- keeps the account resting until that time, says so on the item and in the record (`account.rest`), and shows it on
  the account (`resting_until` in `/api/accounts`); when the program gives no time, it rests for an hour;
- refuses to start another turn on the account while it rests, saying until when, as a used-up budget does, so no
  turn is sent only to be turned away. A message you write to an item that runs on it waits in the item's line
  instead, as it does while a turn runs, and goes by itself once the limit has reset;
- starts the cut turn again by itself 15 seconds after the reset, in the same conversation and on the same account,
  once: with the request as it was first asked, in the record as asked by whoever asked it, and on the chain of
  messages between agents the cut turn was on. A turn that was such a start already and is cut again is not started a
  third time. Until then nothing that follows a turn runs for it (the check, the workflow's outcome, a message that
  waits). A turn started on the item meanwhile, on another account, takes over from it. When the account rests again
  by then (another item's limit moved the reset later), the cut turn waits for that reset; when its start is refused
  for another reason (a budget is used up), Workroom tries again every 10 minutes, six times.

**Going on with another account (`agent.fallback`).** Off unless you list accounts, in order: `claude,work,b`.
An item whose account is in the list and rests goes on, before its next turn, with the next account of the list that
does not rest and that `agent.kinds` offers for its project, going round from its own. Its cut turn starts again at
once, not at the reset. The move is in the record (`task.account_fallback`, from and to) and on the item once the
turn on the new account has begun, and the item stays on the new account afterwards; when that turn is refused (the
new account's budget is used up, say), the item is not moved, and its cut turn starts again at its own account's
reset. To an account of another kind of agent, the item's model and thinking level, which named the first program's,
are left to the new program's own. A conversation is kept by the account it was had with, so the other
account starts a new one, in the same work copy and branch, and its agent is told it was moved and should look at
what is there first. With no list, or no account free, the item waits for its own account's reset, as above. A list
of one account is kept (the page's list is written one name at a time) but moves nothing until a second is named.

### Local models

A local-model account runs an agent program on a model server of your own in place of its maker's service. Workroom
has no agent loop of its own: the first supported way is Claude Code with a server that speaks Anthropic's Messages
API (`POST /v1/messages`), which llama.cpp's server does, and a LiteLLM proxy in front of other servers.

```
[accounts.local-qwen]
kind = "claude"
label = "Qwen on this machine"
base_url = "http://127.0.0.1:8010"
model = "qwen3-coder"
context_tokens = 131072
```

- `base_url` is `http://HOST[:PORT]` or `https://HOST[:PORT]` and nothing more. A name and password in it, a path, a
  question mark and an IPv6 address are refused; the host is a plain name or an IPv4 address. A server behind a path
  (`/anthropic`) is not supported yet. `model` is needed with it. A `login_dir` beside it is refused: such an
  account has no sign-in, and a sign-in is never sent to another server.
- A task on it reaches that server and no other place: not Anthropic's service and not your `agent.egress` list
  either. A plain HTTP server is reached through the sandbox's own address, which the proxy outside joins to your
  server; the agent is never told the server's address. An HTTPS server is the one place on the task's network list,
  and its certificate must be one Claude Code accepts (it carries its own list of authorities, so a self-signed
  certificate does not pass). A server on this machine is named by its address (`127.0.0.1`) or `localhost`:
  another name that resolves to this machine is not joined to it.
- No sign-in file is shown to it. Claude Code is started with `ANTHROPIC_BASE_URL`, a placeholder in
  `ANTHROPIC_AUTH_TOKEN` (`workroom-local-model-no-key`, which is no secret), and your model in `ANTHROPIC_MODEL`
  and in the names it maps its own model words to (`ANTHROPIC_DEFAULT_OPUS_MODEL`, `..._SONNET_MODEL`,
  `..._HAIKU_MODEL`, and `ANTHROPIC_SMALL_FAST_MODEL`), so the server is asked for the one model: a model a task or
  its named agent chooses is not passed to Claude Code (`--model`) on such an account. So the Model menus (New task's
  and the reply box's) offer that one model alone, as the default, said as free on your own server, and not Claude
  Code's own list with its prices; the same holds for a key account that names a model, billed to its key. None of
  these is set for an account with a sign-in.
- `context_tokens` says how many tokens your model takes, and is worth setting: Claude Code does not ask a server
  for that, and for a model it does not know it assumes a size of its own. Claude Code 2.1.346 assumed 1,000,000
  tokens for a model on a llama.cpp server that allowed 131,072, so it would send a long conversation whole, and
  the server would refuse it, where the program should have shortened it first. With `context_tokens = 131072`
  Workroom starts it with `CLAUDE_CODE_MAX_CONTEXT_TOKENS=131072`, and that version then reported 131,072 as its
  size (`CLAUDE_CODE_AUTO_COMPACT_WINDOW` did not change what it reported). Give the size your server was started
  with (llama.cpp: `--ctx-size`, per slot when it serves several at once), not the most the model could take.
  Workroom does not ask the server for it, and does not check the number against it. It is a whole number from
  1024 to 10000000, and only a local-model account has one: beside `login_dir`, `api` or `key_header` it is
  refused, since a program on its maker's service knows its models' sizes. Without it nothing is set, as before.
- MCP tools, Workroom's own [message tools](messages.md) included, are sent to your server whole with each request:
  Workroom sets `ENABLE_TOOL_SEARCH=false`. Claude Code otherwise holds MCP tools back and finds them with a tool
  search, whose answer is an Anthropic API feature (a `tool_reference` part). llama.cpp with the Qwen 4 template
  refused it (`500 ... Unexpected content part type tool_reference`, December 2026), so every turn that used an MCP
  tool failed after its retries. An account with an API key keeps the program's own choice.
- Your server sees the placeholder as a bearer token and a `Host` line that names the sandbox's address, not its
  own. For a server that wants a real key, see [API keys](#api-keys).
- Name it in `agent.kinds` to offer it for a task (the Accounts page does this when it is added, unless you switch
  "Offer it for new tasks" off); "Before you start" asks again and names the server.

What was tried: Claude Code 2.1.347, outside the sandbox, with these variables and a stand-in server, sent
`POST /v1/messages?beta=true` with the placeholder and the model, straight to the server when `NO_PROXY` names it,
and as a request that names the address (no `CONNECT`) when told to use a proxy. In the sandbox it is checked with a
stand-in program and a stand-in server (`make test-flow`). A real model has since answered tasks this way: Qwen 4
on a llama.cpp server, in a run of messages between agents (December 2026), which found the tool search problem
above.

### API keys

An account can have an API key in place of a login: a provider's, or the key of a gateway of your own that speaks
the same API. The agent program still runs in the sandbox, and the key never goes there.

```
[accounts.api]
kind = "claude"
label = "Claude API"
api = "anthropic"

[accounts.gateway]
kind = "claude"
base_url = "https://llm.example.org:8443"
key_header = "authorization"
model = "my-model"
```

| Provider (`api`) | Where requests go | The key's header | Program |
|---|---|---|---|
| `anthropic` | `https://api.anthropic.com:443` | `x-api-key` | Claude Code |

That table is the whole list for now. A provider with another API needs a program that speaks it, and is a new row
then. A place that speaks Anthropic's API under another address is `base_url` with `key_header`: HTTPS only, a host
and a port and nothing more, as for a local model. With `key_header = "authorization"` the key is sent as
`Bearer KEY`; any other header takes the key as it is. `model` is optional for both: without it Claude Code asks for
its own models.

Refused: `api` with `base_url` or `key_header` (one names the place, or the other two do); either with `login_dir`
(a sign-in is never sent beside a key); a plain `http://` address with `key_header`; a header that says how a
request is sent (`host`, `content-length`, and the like); a kind other than the provider's program. Two accounts
may name the same provider: each has a key of its own.

**Giving it the key.** Never in the settings file, and never as an argument of a command, where the shell's history
and the list of processes would hold it:

```
workroom config account api key            # asks, without showing what you type; or pipe the key in
workroom config account api key status     # whether one is set, when, for which place, its last four characters
workroom config account api key remove
```

or `POST /api/accounts/ID/key` with `{"key": "..."}` and `POST /api/accounts/ID/key/remove`. A key is one word of 8
to 512 printable characters.

**Where the key is.** In one file, `keys/ID.json` in Workroom's data folder, which is outside every sandbox and
which no tool folder may meet. The folder is yours alone (mode 0700) and so is the file (0600). Before each use both
are looked at: a link in place of either, another owner, or a mode that lets anyone else in, and the key is not
used; the list of accounts and `workroom doctor` say why. It is plain text on your disk, as a program's own sign-in
file is. The system's keyring is not used yet.

It is in no other place. Not in the settings file. Not in the record, which says that a key was set or removed
(`account.key.set`, `account.key.remove`), by you, for which place and header, with its last four characters. Not in
an answer of the API, the one that sets it included: `GET /api/accounts` gives `key` as `set`, `usable`, `set_at`,
`host`, `port`, `header` and `last4`. The last four characters are given only for a key of 20 characters or more.
Not in Workroom's database, a session's folder, or anything Workroom prints.

**The key is bound to one place and one header.** The file says which host, port and header the key was set for,
and the key is given out for exactly those. Change the account's `base_url`, `api` or `key_header`, by the page or
in the file, and the account has no usable key until you set it again: a changed address cannot send your key
somewhere else. "Before you start" asks again after such a change too.

**How a request gets it.** Claude Code is started as for a local model: `ANTHROPIC_BASE_URL` is the sandbox's own
address (`http://127.0.0.1:8080`), `ANTHROPIC_AUTH_TOKEN` is a placeholder that says what it is
(`workroom-placeholder-the-key-is-added-outside-the-sandbox`), and no key variable is set. The program speaks plain
HTTP to that address. Workroom's proxy, outside the sandbox, opens the TLS connection to the place itself, checks
its certificate, and rewrites the head of each request: `Host` names the place, the key's header is set, and what
the program sent as `Authorization`, `X-Api-Key`, `Proxy-Authorization`, `Upgrade` or under the key's own header is
taken out. The answer goes back as its bytes arrive, so a streamed answer streams.

- A task on it reaches that one place and no other: its network list is empty, there is no tunnel, not even to the
  place itself, and a request that names a place is refused as always.
- No sign-in file is shown to it, the default login's neither.
- The key is read when a connection opens. A key you change or remove is used, or gone, from the next connection
  of a task that is already running.
- A task of an account with no usable key does not start, and says how to set one.
- Certificates are checked against this machine's certificate authorities (the system's store). Nothing switches
  the check off. For a gateway signed by an authority of your own that the system does not know, start Workroom with
  `WORKROOM_EXTRA_ROOTS=/path/to/authorities.pem`: the certificates in that file are trusted as well. It only adds;
  it is a deliberate way in, also used by the tests, and `workroom doctor` says every time that it is set and which
  file it names. (The system's store is found as OpenSSL finds it, so `SSL_CERT_FILE` and `SSL_CERT_DIR` put
  another in its place; `workroom doctor` says when either is set.)
- Usage is `known: false` with why: no request says what is left of a key's budget without an administrator's key
  or spending from it, and Workroom sends the key only with a task's own requests. Look on the provider's own page.

**What this does not do.** The agent cannot read the key, and it can still use it: any request it sends to that one
place goes out with your key, so it can spend what the key allows there, on any model and any endpoint of that
place the key reaches. Give such an account a key with a spending limit, and one made for this use, which you can
revoke by itself. A place that sends a request's headers back in its answer (a debugging gateway, an echo service)
would show the agent the key: `TRACE` is refused, but answers are not read. And removing a key here does not end
it: revoke it where it was made.

What was tried: with a stand-in program and a stand-in provider over TLS (`make test-flow`), the provider receives
the key and not the placeholder, a streamed answer arrives event by event, and the stand-in program finds the key
nowhere in its environment, in any process it can see, or in any file it can read. No real provider has answered a
task yet, and Claude Code itself has not been run this way against Anthropic's service.

Accounts are listed and changed over the API, and each change is in the record, by the person:

| Request | What it does |
|---|---|
| `GET /api/accounts` | Every account, the default logins included: id, label, kind, whether the program is found and its version, the login folder written from the home folder, `signed_in` (`yes`, `no` or `unknown`; `none` for a local-model account and for one with an API key), `expires` where Claude Code gives it, the sign-in command, `base_url`, `model` and `context_tokens` (a number, or null when not set) of a local-model account, `api`, `key_header` and `key` (what is told of the key, never the key) of an account with an API key, `args` and `egress` of a named ACP profile (its sign-in file is `sign_in_file`), `usage` (below), whether it is a kind's default, and whether a task can choose it now. Beside them, `kinds`: what Workroom knows of each kind, as `GET /api/agent-programs` gives it too: `ways` (`signin`, `key`, `server`), `movable_login` with `login_dir_variable` and the usual `login_dir`, `needs_model_server`, and `program`, its usual name (null for `acp`) |
| `POST /api/accounts` | Add one: `{"id", "kind", "label", "login_dir", "program", "base_url", "model", "api", "key_header", "context_tokens", "args", "egress", "login_file"}`, `context_tokens` a number. A `key` sent here is not taken. An id that a removed account left in use (an item not merged or discarded, or a named agent, names it) is refused, whatever the kind: a new account under it could resume the old program's conversations |
| `POST /api/accounts/ID` | Change one; a key left out stays as it is. Its `kind` (and an `acp` account's `program`) is not changed while an item not merged or discarded runs as it or has a conversation of it, or a named agent names it: the new program would resume the old one's conversations. Add another account instead |
| `POST /api/accounts/ID/remove` | Take one out of the file, and out of `agent.kinds` there. The login folder is not touched; a key kept for it is removed. Refused while the environment's `WORKROOM_AGENT_KINDS` names it, which Workroom does not change |
| `POST /api/accounts/ID/key` | Keep the key of an account with an API key: `{"key": "..."}`. The answer says what is told of it, not the key |
| `POST /api/accounts/ID/key/remove` | Take the key away |

`POST /api/accounts` takes `"offer": true` as well: the account is then named in `agent.kinds` in the same write, as
the Accounts page's Add does unless "Offer it for new tasks" is switched off, the way most tools list a login once it
is added. `POST /api/accounts/ID/offer` with `{"offer": true}` or `{"offer": false}` puts a login in `agent.kinds` or
takes it out, as the page's "Offered for new tasks" switch: a kind's own login by the kind's word, an account by its
id. It is a change of the setting (`settings.set` in the record), and "Before you start" asks again when it widens
what runs. The agent every project runs is always offered, and is refused here (409). A task already made keeps its
account either way. The list of accounts says `always_offered` for that one. Its `offered` is true too where a
project's own settings run the login (its `agent.kind`, or its own `agent.kinds`); `in_agent_kinds` says whether
`agent.kinds` names it, which is what the switch shows and changes, and `offer_switch` whether there is a switch at all
(not for the agent every project runs, nor for an ACP agent's login, which the switch cannot name).

`usage` is what the account says of its own use, asked when the list is asked for and not stored. It always has
`known`; when that is false, `why` says so in words, and nothing is guessed.

| Account | Asked | Kept |
|---|---|---|
| Claude Code, with a sign-in | `claude auth status`, with the account's folder set | `signed_in`, `method`, `expires`. The program has no command that says how much of a plan is used |
| Antigravity CLI | `agy usage --json`, from version 1.5.22 on; an older one is not asked | `quotas`: for each, its numbers (`used`, `limit`, `remaining`, or the same as a share), `resets`, and its short `name`. The account and everything else in the answer are dropped. The answer's shape was not seen from a real program yet: the reader goes by the names of its fields |
| A local-model account | `GET /v1/models` on its server, from this machine, for at most 3 seconds | `server_answers`, and the `status` of the answer; from a list in an answer of 2xx, `models` (the names it lists, at most 50) and `model_listed` (whether the account's model is one of them). An HTTPS server is not asked (this check speaks no TLS): only `connects`, whether its port takes a connection |
| An account with an API key | Nothing: no request says what is left of a key without spending from it | |
| Copilot CLI, another ACP agent | Nothing: they have no such command | |

No sign-in file or token is read for this, and Workroom does nothing with it by itself: a task stays on its account
when a quota is used up.

The same list is asked for when a local-model account is added, or its server or model is changed. A model the server
does not list is said then, with the models it does list (`model_check` in the answer: `{"model", "listed": false,
"offers"}`), and the row says "Model not listed". The account is saved as typed all the same: llama.cpp's server
answers whatever model name it is asked for, and some servers load a model only when it is asked for.

What your own turns used is another thing: Workroom keeps what each program reported for every turn (tokens, and a
cost where the program names one), and you can set limits on it for an account, an organization, a workflow or
each item. That is in [budgets.md](budgets.md).

`workroom config` reads and checks these tables with the rest of the file, and changes the keys of an account that
is there already, one at a time:

    workroom config account local list
    workroom config account local get context_tokens
    workroom config account local set context_tokens 131072
    workroom config account local unset label

A change is saved only when the whole file passes the checks it is read with; a value they refuse (`context_tokens
= 10`, a `base_url` with a path) leaves the file as it was and ends with 1. An account's key is never written in
the file: `set key` and its other names are refused, pointing at `workroom config account ID key` (above). A new
account is made in a text editor (`workroom config path` says where the file is), over the API, or in the page's
Accounts view, which lists every account with its sign-in, key or server and what it reports, adds, changes and
removes them through the same requests, signs a login in (below) or shows its command to run in your own terminal (it
asks for no password), and sets or removes a key in a password field (the key is not shown again). A running
Workroom reads the file again when it changes.

**Sign in, update and install from the page.** A login's row has "Sign in here" while it is not signed in, and
"Sign in again" and "Update" in its menu; a program that is not on this machine has "Install", where its maker gives
a one-line installer, or a link to its maker's page. Each runs the program's own command, from a fixed list
(`POST /api/accounts/ID/run` with `what` = `sign_in`, `update` or `install`), never words from the page:

| Program | Sign in | Update | Install |
|---|---|---|---|
| Claude Code | `claude auth login` | `claude update` | `curl -fsSL https://claude.ai/install.sh \| bash` |
| Antigravity CLI | `agy login --no-browser` | `agy update` | none: a link to its install page |
| Copilot CLI | `copilot login --device-code` | `copilot update` | `curl -fsSL https://gh.io/copilot-install \| bash` |

It runs on the machine Workroom runs on, outside the sandbox, as you, with Workroom's environment and the account's
folder variable, in a terminal of its own with no display, so it signs in as over SSH: it prints a link and a code,
and you open the link in your own browser. A dialog shows what it prints (the terminal's colour codes taken out, the
link as a button) and a line to type back what it asks: the code the browser shows (Claude Code, Antigravity CLI), or
Copilot's "Store token in plaintext config file? (y/N)" on a machine with no keyring. Stop ends it; it is stopped
after 15 minutes. What it prints stays in Workroom's memory (the last 400 lines, for an hour), never in the record or a
file; the record has `account.program_run` (what ran, for which account) and `account.program_run_end` (its exit
code). `GET /api/program-runs` and `/api/program-runs/ID` show runs, `POST /api/program-runs/ID/input` (`text`) types
a line, `POST /api/program-runs/ID/stop` stops one. One run of an account's sign-in (or update) at a time: asking again
while it runs gives the same run.

Not there yet: a key in the system's
keyring, a provider whose API is not Anthropic's, an account as the agent a whole project runs (`agent.kind` names a kind), and
a second login of Copilot CLI on a machine where it keeps its sign-in in the keyring, where there is no file to show.
None of this has run with two real logins: it is checked with a stand-in program (`make test-flow`).

## The Agents page

The page's Agents view shows each named agent of the open organization as a card (who it is, how it thinks, what it can
use, how it works on its own; [below](#named-agents)), and under them each program above with whether it is installed (found on `PATH`, and what `--version`
says), whether it is signed in, and the command that signs it in, to run in a terminal on the machine Workroom runs on:

| Program | How Workroom knows it is signed in | Sign in with |
|---|---|---|
| Claude Code | It asks the program: `claude auth status`. Only `loggedIn`, `authMethod` and `loginExpiresAt` are kept. | `claude auth login` |
| Antigravity CLI | It asks the program: `agy login --status`, which ends with 0 when signed in and 1 when not. | `agy login --no-browser` (prints a link; paste back the code the browser shows) |
| Copilot CLI | It cannot ask: Copilot CLI (1.0.128) has no such command. It reads the shape of the program's own state file, `config.json` in its folder: signed in when the file names a signed-in account (`lastLoggedInUser`, `loggedInUsers`) and a token entry for it under `authTokens` is there and not empty ("token in Copilot's own config file"); signed in with the "token in the system keyring" when the account is named and no token is kept in the file (a task's sandbox cannot reach the keyring, so the page says a task may not be signed in); not signed in when the file is not there or names no account. | `copilot login` (a device code when the machine has no display) |

Copilot's file is the one sign-in file Workroom opens, and only for its shape: a token's characters are skipped over as
it is read and never kept, the bytes read are overwritten with zeros, and the account's name is dropped. Every other
sign-in file is only looked for: that reads the folder, not the file.

What each program said is kept a short while, so the page opens at once: a version until the program's file changes,
a sign-in for 30 seconds or until its file changes, and what an account says of its use (`agy usage --json`, a model
server's `/v1/models`) for a minute, shown while it is asked again in the background. "Check again", on Agents and on
Accounts, asks every program again and waits for the answers.

## Organizations

An organization is a set of your agents with standing notes they all work by: a software studio, a newsroom, a
research desk. You may have several. Workroom decides nothing about the work an organization does; it keeps the
agents and their notes together, and says in the record which organization each step belongs to.

An organization is a folder of plain files. You can read them, change them in a text editor, copy the folder to
another machine and keep it in git; the API changes the same files and keeps no copy of its own. They live in
Workroom's settings folder, where `config.toml` is (`workroom config path`):

```
config.toml              this machine: accounts, rules, network, folders, and which project is in which organization
org.md                   the built-in organization `default` (optional)
agents/                  its named agents: the folder named agents were always in
workflows/               its workflows, one YAML file each (workflows.md)
goals/                   its goals, one file each (goals.md)
orgs/
  newsroom/
    org.md               the organization: a header, then its standing notes
    agents/              its named agents, one file each, in the format below
    workflows/           its workflows
    goals/               its goals
```

The settings folder itself is the organization `default`. A setup from before there were organizations is that
organization, with nothing moved or rewritten: its named agents stay in `agents/`, its projects and tasks are in it,
and `org.md` beside the settings file is optional (without one it is named "Default" and has no notes). Every other
organization is a folder in `orgs/`, named by a short id (lower-case letters, digits and dashes), and needs its
`org.md`:

```
---
schema_version: 1
name: Newsroom
about: Drafts and checks the weekly letter
---
Write in plain words. Name a source for every figure.
```

| Key | What it is |
|---|---|
| `schema_version` | `1`. Another number is a file this Workroom does not read |
| `name` | What you call it, one line |
| `about` | One line on what it is for. Optional |

The rest of the file is the organization's standing notes. The header is read as `key: value` lines, one line each,
like a named agent's.

**What the files may not hold.** Nothing of the machine: no sign-in, key, host name, absolute path or secret. There
is no key that could hold one. An agent names an [account](#accounts) by its id only, and the account, with its
login folder, stays in the settings file of the machine it is on. An organization cannot widen what the settings
allow: it has no key for rules, network or folders, and a file that has one (`rules.commands: allow`, say) is refused.
When organizations get such keys, they will only narrow.

**A file that is wrong is said and not used, never half-used.**

- An `org.md` with a key that is not in the table, another `schema_version`, no name, or a value that is not one
  plain line: the whole organization is not used. Its agents are not offered, no project is put in it, and no task is
  made in it, with or without a named agent, until the file is mended. A task is never run with some of the notes.
  This holds for the built-in organization's optional `org.md` too.
- One named agent's file that is wrong, or that names an account this machine does not have: that agent is left out,
  with what is wrong; the organization and its other agents are used.
- A folder in `orgs/` with no `org.md`, or whose name is not a short id, is listed with that said. A folder with no
  `org.md` is what removing an organization leaves when you keep other files in it: adding an organization with that
  id makes it in that folder, with those files.

`GET /api/orgs` and `workroom config orgs` list every organization with each such file and what is wrong with it;
the command ends with 1 when there is one. A running Workroom reads the files each time it needs them, so a mended
file is used with no restart.

**A project belongs to one organization**: the built-in one, unless the project's table in the settings file says
another. This is a machine setting, because a project is named by its folder on this machine:

```
[projects."/srv/work/letter"]
org = "newsroom"
```

```
workroom config project /srv/work/letter set org newsroom    # refused when there is no such organization to use
workroom config project /srv/work/letter unset org           # back in the built-in one
```

A project that names a workflow for its new tasks (`workflow = "ID"`) is put only in an organization that has a
workflow of that id it can use: elsewhere no task of it could be made. The change is refused, from the page and the
command line, with the reason; name another workflow first, or none.

A task is made in its project's organization and can be started as one of that organization's named agents, not as
another's. A quick chat has no project of yours, so it is in the built-in organization, unless the request that
starts it names one (`"org": "newsroom"`). A task keeps the organization it was made in: putting its project in
another one later changes the next task, not this one.

**The notes reach the author.** The author agent of each task made in an organization is told that organization's
standing notes: with Workroom's own note, before its named agent's instructions and the project's `CLAUDE.md` and
`AGENTS.md`, the same way a named agent's instructions are given. A task with no named agent is told them too. The task keeps the
organization's name and notes as they were when it was made, in its own row, so a later change to `org.md` does not
reach a task that is already made; the record's `task.create` entry holds them in full.

**In the record.** From now on every entry about a task or a project carries the id of its organization as
`detail.org` (`default` for the built-in one), and so does every entry that makes, changes or removes an
organization or one of its named agents. Entries written before are not touched, and an entry about the machine
(settings, accounts, "Before you start") has none. An agent at work in an organization other than the built-in one
is the actor `agent:ORG/ID` (`agent:newsroom/claude`), where it is `agent:ID` in the built-in one as before: the id
is the account or kind the task runs as, so the same login at work for two organizations is two actors.

Over the API, each change in the record, by the person:

| Request | What it does |
|---|---|
| `GET /api/orgs` | Every organization: `id`, `name`, `about`, `notes`, its `agents` as `GET /api/orgs/ID/agents` gives them, each without a `file`, the ids of the `projects` in it, its `folder`, whether it is the built-in one, and `problems`: each file that is not used (`file`, from the settings folder, and `problem`) |
| `POST /api/orgs` | Make one: `{"id", "name", "about", "notes"}`. Without an id it is named after its name. Writes `orgs/ID/org.md` and makes `agents/` and `workflows/` beside it |
| `POST /api/orgs/ID` | Change `name`, `about` or `notes`; a key left out stays. For `default` this writes its `org.md` the first time |
| `POST /api/orgs/ID/remove` | Remove its `org.md` and its named agents' files; the record keeps what each said. Refused while a project is in it, and for `default`. Other files you keep in the folder are left, and the folder with them; `POST /api/orgs` with the same id makes the organization there again, with them |
| `GET /api/orgs/ID/agents`, `POST /api/orgs/ID/agents`, `POST /api/orgs/ID/agents/AGENT`, `POST /api/orgs/ID/agents/AGENT/remove` | The organization's named agents: the [requests below](#named-agents) |
| `GET /api/projects/N/agents` | The named agents a task on project N can be started as: those of its organization |
| `POST /api/projects/N/settings` | Put project N in an organization: `{"key": "org", "value": "newsroom"}`, or `default` (or `"unset": true`); recorded as `project.org`. Refused (409) when the project names a workflow that organization does not have or cannot use. `GET /api/projects/N/settings` gives it as `org` |

`workroom config` writes only which organization a project is in; to make or change an organization without the API,
make the folder and write the files. A change made in a text editor is not in the record; what a task was made with
is, whichever way the files were written.

An organization's workflows are files of its `workflows/` folder: [workflows.md](workflows.md).

The page's Organizations view (from the organization switcher, "Manage organizations") makes, changes, opens and
removes organizations and puts each project in one; its Agents view shows the named agents of the organization that is
open. The New task form offers the named agents of the organization the chosen project is in. Not there yet: moving an
agent or a project's past tasks from one organization to another.

## Named agents

A named agent is an agent program with choices made once and a name: its model, its thinking level, the mode a task
starts in (`ask`, `accept-edits` or `plan`), one line on what it is for, and standing instructions. Make, change and
remove them on the Agents page, or edit the files: each is a Markdown file in the `agents/` folder of its
[organization](#organizations), which for the built-in one is `agents/` beside the settings file
(`~/.config/workroom/agents/careful-reviewer.md`):

```
---
name: Careful reviewer
about: Reads a change for what could break
kind: claude
model: opus
effort: high
mode: ask
---
Look for what the change breaks before what it adds.
```

Only the keys shown are read, each one line, and three more: `account`, the id of an [account](#accounts) of the same
`kind`, whose login its tasks run with, `tools`, the ids of the [tools](#tools-mcp-servers) its tasks are given, and
`messages`, what its agent may do with [messages between agents](messages.md#each-agents-own-say): `both` (the
default), `send`, `receive` or `off`. A file with another key, a `kind` Workroom does not know, an account or a tool that is not in the settings file, or
a mode that is not one of the three is listed with what is wrong and not used. The thinking level (`effort`) is checked
when the page saves the agent, not when its file is read: one of `low`, `medium`, `high`, `xhigh` and `max`, or a level
its program has said it offers. A named agent holds no sign-in, key, machine name or
path, so the folder can be copied to another machine. It cannot widen what an agent may do: the person's rules and the
sandbox decide that, as for any task. Each change made from the page is in the record, with the whole file; a removed
agent's file is kept there.

A task can be started as a named agent: choose it in the New task form's "As" menu, or press New task on its card (the form then
picks the first project of the agent's organization). The
form takes its program, model and mode, which can still be changed (choosing another program drops the named agent);
a thinking level the form leaves unset comes from the file. The task keeps the named agent's name and instructions as
they were when it was made, and its agent is told them with Workroom's own note, before the project's `CLAUDE.md` and `AGENTS.md`
(Claude Code in its system prompt, an ACP agent ahead of the conversation's first prompt). A later change to the file
does not reach a task that is already made. The record's `task.create` entry holds them in full.

Over the API, each change in the record, by the person (`named_agent.add`, `named_agent.change`,
`named_agent.remove`):

| Request | What it does |
|---|---|
| `GET /api/orgs/ORG/agents` | The named agents of organization `ORG` (`default` for the built-in one): `agents`, each an agent as `id`, `name`, `about`, `kind`, `account`, `model`, `effort`, `mode`, `tools` and `instructions`, with its `file` and `ok: true`; one that cannot be used is there as only `id`, `file`, `ok: false` and `problem`, saying why; with the `org` whose agents these are, the `folder`, the `kinds` (each kind's word and name), and the words each choice may take: `modes`, `messages` and `efforts` (the thinking levels any program takes; a program that says which it offers adds its own, `efforts` of `GET /api/agent-programs`) |
| `GET /api/projects/N/agents` | The same of the named agents a task on project N can be started as: those of its [organization](#organizations) |
| `POST /api/orgs/ORG/agents` | Make one: `{"name", "about", "kind", "account", "model", "effort", "mode", "tools", "messages", "instructions"}`, `tools` a list of ids, `messages` one of `both`, `send`, `receive`, `off` (empty is `both`), `effort` one of `low`, `medium`, `high`, `xhigh`, `max` or a level its program has said it offers (a change may keep the level its file already names). `name` and `kind` are needed; the others may be left out and are then empty. A value that is not one of these is refused with 400 |
| `POST /api/orgs/ORG/agents/ID` | Change one, `ID` being its id; a key left out is emptied, except `account`, which stays while its `kind` stays, `tools`, which stays whatever the kind, and `messages`, which stays too when left out or `null`, so a page that does not know it widens nothing (a value that is not a word is refused). An `id` in the JSON is not read. The answer says `same` when the file would not change |
| `POST /api/orgs/ORG/agents/ID/remove` | Take one out: its file is removed and the record keeps its whole text |

A new agent's id is made from its `name`: lower-case letters, digits and dashes, at most 40 characters, and when a
file of that name is already there, `-2`, `-3` and so on. Every answer that gives an agent holds the whole of it
under `agent`, as `GET /api/orgs/ORG/agents` lists it, without `file` and `ok`; the change in the record is made beside that.
A `.md` file in the folder that cannot be used is listed too, with `ok: false` and the `problem`: one whose name is
not lower-case letters, digits and dashes, one too long to be a named agent, one that cannot be read, one that does
not parse, and one whose account or a tool is not in the settings file.

## Tools (MCP servers)

A tool is an [MCP](https://modelcontextprotocol.io) server: a program, or a remote service, that gives an agent more
tools to call (a search of your documents, a tracker, a database). Workroom gives a task exactly the servers its named
agent lists, and no other. A task with no named agent, and a named agent with no `tools`, gets none.
Besides these, every agent but a quick chat's is given Workroom's own server, `workroom`, for messages between
agents ([messages.md](messages.md)), unless `messages.reach` is `off`. An ACP agent is given it only when it says it
takes servers over HTTP, and its calls of these tools go by its rules like any tool's: ACP names a tool call by
its kind, not by its server, so the rule that lets Claude Code's calls of them pass does not reach them yet.

**The machine says what a tool is.** Each is a table of the settings file, named by a short id (lower-case letters,
digits and dashes):

```
[mcp.docs]
command = "/opt/mcp/docs-server"
args = ["--root", "/srv/docs"]
env = { DOCS_LANG = "en" }

[mcp.search]
url = "https://mcp.example.com/mcp"
```

| Key | What it is |
|---|---|
| `command` | A tool that is a program: an absolute path on this machine, or the bare name of a program on the agent's PATH (in a tool folder of `agent.tools`, or in `/usr/bin`, `/bin`). The sandbox puts an empty folder of its own over `/usr/local/bin`, so a program there is named by its path, and is then shown by its one file |
| `args` | The words after the program, a list of strings |
| `env` | Variables the program is started with, a table of plain values. A name that looks like a credential (`API_KEY`, `GITHUB_TOKEN`), or one Workroom sets itself (`WORKROOM_...`), is refused |
| `url` | A remote tool: `https://HOST[:PORT][/PATH]` and nothing more. Plain `http://`, a name and password, and a question mark are refused |

A table has `command` or `url`, not both.

**The agent's file says which it uses**, by id only:

```
---
name: Docs writer
kind: claude
tools: [docs, search]
---
```

The file holds nothing else of a tool: no program, no address. An id that is not a table of this machine's settings
leaves that agent out, with what is wrong said (`GET /api/orgs/ORG/agents`, `GET /api/mcp`, `workroom config orgs`), as a
missing account does. The task keeps the ids its agent had when it was made; what each id is comes from the settings
as they are when a turn starts. A task whose tool has gone from the settings, or whose program is not there, does not
start: it is not run with fewer tools than its agent names.

**No keys.** A tool's table has no place for a key, a token, a password or a header, and a value that looks like one
(in `args`, `env` or the address) is refused, so none is written in the settings file or the record. That check goes
by shape and catches the plain cases. A server that needs a token is not supported yet: it comes with the key store
planned for accounts ([above](#local-models)), where the proxy's side adds the key and the sandbox never holds it.

**A program runs inside the agent's sandbox.** The agent program starts it, so it is fenced as the agent is: it sees
the work copy, `/usr`, the tool folders, and its own file, which is shown read-only at
`/opt/workroom/mcp-programs/ID/NAME` when it lies in none of those. Only that one file is shown, not its folder: a
server made of several files belongs in a tool folder (`agent.tools`), named by its bare name. It has no network but
the task's own list, through the same proxy. `/usr/local/bin` is the one folder of `/usr` the sandbox does not show:
a program there is shown by its one file when named by its path, and refused, with why, when named by its bare name. A program whose path lies among private files (`~/.ssh`, `~/.config`,
Workroom's data folder, any account's login folder) is refused. So is one the sandbox could not run, as the agent
program is: a bare name whose file on PATH is a link to a place the sandbox does not show (a link in `/usr/local/bin`
into a home folder), and a script whose runner (`#!/usr/bin/env node`) is in neither `/usr` nor a tool folder.

**A remote tool adds one place to one task's network.** Its host and port join the network list of a task whose
agent names it, and of no other task: not of the same project's other agents, and not of an agent that does not list
it. For an ACP agent the place is opened only once the program has said that it takes remote tools (below), before
its first prompt; one that does not take them is not given the tool, and its sandbox does not reach the place. Only
the place the sandbox was made with is opened: a tool whose `url` changed while the turn started ends that turn, and
the next turn's sandbox is made for the new place. The
agent's commands and other tools can reach an opened place too, as any place on the list. Workroom sends the server
nothing itself and adds no header.

**No other server gets in.** Claude Code is started with `--mcp-config` naming a list Workroom wrote
(`/opt/workroom/mcp/servers.json`, read-only in the sandbox) and `--strict-mcp-config`, so it loads those servers
and none it would find itself: not a `.mcp.json` in the repository, not its own `.claude.json`, not a plugin's. With
no tools it gets `--strict-mcp-config` alone, and so no server. There is no setting that lets a repository's own
`.mcp.json` in: a server a project needs is added to the settings by the person, and named by an agent. An ACP agent
gets the servers as `mcpServers` of `session/new` and `session/load`: a program always, a remote one only when the
agent said at `initialize` that it takes them (`mcpCapabilities.http`); otherwise the task says that the tool is not
offered to that program.

**Every call asks first.** A call of an MCP tool comes to the same rules as any other tool. Claude Code names it
`mcp__ID__TOOL`, which is one of the "other tools" (`rules.other_tools`, `ask` by default): you are asked, with the
tool's name and its input; "Always allow" holds for that tool of that server, in the task or in every task of the
project, and can be taken back in the project's settings; `deny` refuses them all. Changing or removing a tool takes
out every "always allow" for its tools (`mcp__ID__...`), of every task and project, and the record's
`settings.mcp.change` or `.remove` says how many (`grants_dropped`): they were given for what the tool was. A change
made in a text editor or with `workroom config` takes them out too, when Workroom next reads the file
(`settings.mcp.grants_dropped`); one made while Workroom was not running is not seen. A request asked before its tool
changed can be allowed once, not always. A tool taken out of the settings while a turn runs is no longer the task's:
every request of the agent is refused by rule from then until the turn ends, and the next turn does not start without
it. An ACP agent's request comes by
the kind the agent gives it, usually `other`, so a change of a tool also takes out the ACP agents' "always allow"
answers (`acp:...`) of every task that has the tool, and of those tasks' projects. Under the wall, Claude Code's hook is asked before an MCP tool's call
as before any other, and a request that names the sign-in is refused by rule.

**"Before you start" names the tools.** Each tool is in the text, with its program and words or its address. Adding
one or changing one asks again before the next agent starts; taking one away asks nothing.

Over the API, each change in the record, by the person (`settings.mcp.add`, `settings.mcp.change`,
`settings.mcp.remove`):

| Request | What it does |
|---|---|
| `GET /api/mcp` | Every tool: `id`, `kind` (`stdio` or `http`), its `command`, `args` and `env` or its `url` and `place`, `in_sandbox` (where the sandbox shows a program), `ok` and `problem` (a program that is not found), and the named `agents` that use it. `problems` lists each agent file that names a tool this machine does not have |
| `POST /api/mcp` | Add one: `{"id", "command", "args", "env"}` or `{"id", "url"}` |
| `POST /api/mcp/ID` | Change one; a key left out stays as it is |
| `POST /api/mcp/ID/remove` | Take one out of the file. Refused while a named agent names it |

`workroom config` reads and checks these tables with the rest of the file, and has no command that writes them.

**What this does not hold.**

- A tool that is a program is code you chose, running where the agent program runs. It can read what that program
  can, the sign-in file included while it is shown, and it does what the agent asks of it: a server that reads any
  file it is asked for reads that one too. The wall's hook and the rule on requests that name the sign-in catch the
  plain cases. Add only a program you would run yourself.
- A remote tool is sent whatever the agent passes to it, as any place on the network list is. Workroom does not
  look at what is sent, and does not check who answers at the address.
- An ACP agent reads MCP lists of its own: Antigravity CLI `.agents/mcp_config.json` in the working folder, Copilot
  CLI `.mcp.json` and `.github/mcp.json` there (when it trusts the folder) and a GitHub server built into it. ACP has
  no word for "these and no other", so a repository can bring such a server to those programs. It would run inside
  the sandbox, with the task's network list and nothing more. The lists in the agent's own home folder are removed
  before each turn (the table under [What each needs](#what-each-needs)).
- What the tools of a server are is the server's to say, and can change between turns.

Checked so far: with the stand-in programs and a stand-in server, in the real sandbox (`make test-flow`). Claude Code
2.1.347, without a sign-in, started with a list in this format and `--strict-mcp-config`, connected to the stand-in
server and offered its tools as `mcp__echo__...`; no real model has called one through Workroom yet. That version
did not load a `.mcp.json` from a folder nobody had trusted even without the flag; its documentation says `claude -p`
loads one without asking, and the flag is what Workroom rests on.

The page's Tools view lists every tool with the named agents that may use it and what is wrong, and adds, changes and
removes tools through the same requests; saving one says that "Before you start" asks again. The Agents view gives a
named agent its tools (a switch for each tool of this machine), written to its file's `tools`.

Not there yet: a tool that needs a key, a project that narrows the tools its tasks may be given, and a tool
with several files outside a tool folder.

## What each needs

| | Antigravity CLI | Copilot CLI |
|---|---|---|
| Sign in first, in a terminal | Run `agy` once and sign in with Google | `copilot login` |
| Its sign-in file (shown read-only until the conversation is open) | `~/.gemini/antigravity-cli/antigravity-oauth-token`, where the program keeps it when the machine has no keyring | `~/.copilot/config.json`, where `copilot login` keeps the token when the machine has no keyring |
| Network list (default) | `daily-cloudcode-pa.googleapis.com:443`, `aicode.googleapis.com:443`, `oauth2.googleapis.com:443` | `api.github.com:443`, `api.githubcopilot.com:443`, `api.individual.githubcopilot.com:443` |
| Settings removed before each turn | `~/.gemini/antigravity-cli/settings.json`, `~/.gemini/config/hooks.json`, `~/.gemini/config/mcp_config.json` in its own home | `~/.copilot/settings.json`, `~/.copilot/mcp-config.json` in its own home |

The network lists come from each program's logs and its maker's documentation. They are a start, not a promise: a place
that is missing shows in the page's count of refused places after a turn, and is added with `agent.egress`. A Copilot
Business or Enterprise plan uses its own host (`api.business.githubcopilot.com`, `api.enterprise.githubcopilot.com`).

The sign-in stays where the program keeps it. Workroom never opens it: the file is shown read-only in the sandbox,
and a link to it is put where the program looks, under the agent's own home folder there. A program that renews its
sign-in during a turn cannot write the new one back; sign in again with the program itself when a turn says that the
agent is not signed in.

The file is shown only until the program has opened its conversation. Before each turn, Workroom gives the sign-in
file a second name (a hard link) in a folder of its own data folder, and that folder is what the sandbox shows. Once
the program answers `session/new` or `session/load`, which it does only after it has checked its sign-in, Workroom
removes that name, and only then sends the prompt. A tool call can only come after the prompt, so the agent's tools
and the commands it runs find no sign-in in the sandbox. A hard link needs the sign-in file and Workroom's data folder
on one file system; where they are not, the file is shown for the whole turn, as before, and the Sandbox tab says so.

These programs also see the system's list of trusted certificates (`/etc/ssl/certs`, and `/etc/pki` where the system
keeps it there): Antigravity CLI is a Go program and Copilot CLI uses the system's OpenSSL, and neither can check a
server, even to renew its sign-in, without it. Claude Code carries its own list.

The program must be a program the sandbox can run on its own. Copilot CLI installed with npm puts a node launcher on
`PATH`; Workroom runs the native program from the npm package for this machine instead
(`node_modules/@github/copilot-linux-ARCH/copilot`), so the sandbox needs no node. Another script whose interpreter the
sandbox does not show is refused before the turn, with its interpreter named.

## Hermes Agent

[Hermes Agent][hermes] (Nous Research, MIT licence) is an agent program with a loop of its own that speaks the Agent
Client Protocol (`hermes acp`). Workroom runs it on a model server of your own, as an account:

```
[accounts.hermes-qwen]
kind = "hermes"
label = "Hermes on Qwen"
base_url = "http://127.0.0.1:8010"
model = "qwen4-35b-a3b"
context_tokens = 131072
```

and `agent.kinds = "hermes-qwen"` offers it for a task. An account of it without `base_url` and `model` is refused,
and so is the bare word `hermes` in `agent.kinds`: Hermes keeps keys for other providers in its own folder, and a
task on it is given none of them. The server speaks the OpenAI chat API under `/v1` (llama.cpp's server does);
Hermes is told `base_url` with `/v1` added.

**Install it as its maker says** (`curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash`, version 1.0
or later). Workroom finds it from the launcher the installer puts on `PATH` (`~/.local/bin/hermes`), or from the
account's `program`, following it once to the launcher in Hermes' code folder (`.hermes/bin/hermes`) where it
hands on to one, as from version 1.0.4, and reads three places from it: the code (`~/.hermes/hermes-agent`), the Python environment its
package manager records for that code (`~/.hermes/installs/KEY/facts.json`), and the Python that environment was made
from. Only those folders are shown in the sandbox, read-only, at their own paths; nothing else of `~/.hermes` is,
so the keys and sign-ins Hermes keeps there (`.env`, `auth.json`), its settings and its memory stay outside. An
install whose folders are your home folder, `~/.hermes` itself, or hold or meet such a file (at any depth: each
folder is looked through whole, without following links, down to 40 folders and through 300,000 entries, and one
past that is refused), a login folder or Workroom's data folder is refused, as is a launcher Workroom cannot read.
Such an install leaves its account out, with why, in the terminal and in `workroom doctor`, as a program that is not
installed does; every other agent is offered as before. The folders are checked so again before every turn, and the
environment's Python must still be there: a turn is refused when a key file has been written into one since. Workroom
never runs the launcher: it starts the environment's Python with Hermes' own start-up and `acp` (`python -I -c ...
acp`).

**Its settings for the task come from Workroom.** Before each turn Workroom writes Hermes' managed settings (a
`config.yaml` that wins over any setting of the user's) into its data folder and shows them read-only at
`/etc/hermes`:

| Setting | Value |
|---|---|
| `model.provider`, `model.base_url`, `model.default`, `model.api_key` | `custom`, the sandbox's own address for your server (or the HTTPS address itself) with `/v1`, the account's model, the placeholder `workroom-local-model-no-key` |
| `model.context_length` | `context_tokens`, when the account sets it. Set it: Hermes 1.0 assumed a size too small for a long first prompt without it |
| `approvals.mode` | `manual`: Hermes' own approval of a dangerous command goes to the person, never to its model |
| `terminal.backend` | `local`: its commands run in the same sandbox as the program |

Hermes' own folder (`HERMES_HOME`) is a new one in the session's, so the conversation is kept across turns and a
task starts with none of your Hermes memory or skills. `HERMES_INSTALL_STATE_DIR` is set, which tells Hermes 1.0
it runs in a sandbox launcher: it then runs on the Python it was given and repairs, updates and builds nothing.

**What it asks.** In ACP, Hermes 1.0 asks before it edits a file (`edit`) and before a command its own rules call
dangerous (`execute`, such as a recursive delete); an ordinary command runs without asking, in the sandbox, with no
network but your server. Your rules answer what it asks, as for any ACP agent.

## How a turn goes

Each turn is one run of the program behind the session's fence, as with Claude Code:

1. `initialize`, version 1. Workroom offers the agent neither its file system nor a terminal: the agent works with its
   own tools, inside the sandbox, on the work copy.
2. `session/load` of the session's conversation, when there is one and the agent can load it, else `session/new` with
   the work copy as its working folder and the MCP servers of the task's agent ([tools](#tools-mcp-servers)), none
   when it names none. What the agent sends again while it loads is not shown again.
3. The task's choices, each one request, only when the agent offered it and it is not set already: the model and the
   thinking level (`session/set_config_option` on the option of category `model` or `thought_level`, or the older
   `session/set_model`), and plan mode (the option of category `mode`, or `session/set_mode`, to `plan` and back to
   `default`). No other mode of the agent's is ever chosen: one that acts without asking would take Workroom's rules
   out of the turn. A conversation found in any other mode (one the agent chose for itself) is put back the same way
   before the prompt. A choice the agent refuses or does not offer is said in the task.
   The agent's own request to change its mode (`acp:switch_mode`) is the person's to answer each time, as a plan is:
   no rule or "always allow" lets it through, and a rule that refuses other tools refuses it. An agent that changes its
   mode by itself during a turn, to one Workroom does not choose, is stopped at once (`agent.mode_refused`).
4. One `session/prompt`. The first prompt of a conversation is led by Workroom's note and the project's `CLAUDE.md` and
   `AGENTS.md` (each named, `CLAUDE.md` first), which Claude Code gets as its system prompt. Files attached as text
   follow the person's words; images go as image parts when the agent says it takes them
   (`promptCapabilities.image`), and a file pointed at with `@` as a `resource_link` to its place in the work copy.
5. What the agent sends becomes the same events as a Claude Code turn: its words (`say`), its thinking (`think`), its
   tool calls and their results, its plan, and the result.
6. A tool call it asks about (`session/request_permission`) goes to the person's rules by the kind the agent gives it:
   `edit`, `delete` and `move` are file changes, `execute` is a command, `read`, `search` and `think` only read, and the
   rest are other tools. The rules answer, or the person does in the page, and Workroom picks the agent's option that
   allows or refuses once. "Always allow" in the page is remembered for that kind of call in the task, or in every
   task of the project; on `execute` it can hold only for commands that start with the same words, and never for
   words that would let any code through (`bash -lc`, `python3 -c`, `sudo bash`). An `execute` call that gives its
   command as a list of words is one program run with those words, and is judged so: a `;` or `|` among them is a
   word the program gets, never the start of another command. The one exception is a list of exactly a shell (`bash`,
   `sh`, `zsh`, `dash`), `-c` or `-lc`, and a line, which is how most ACP agents send every command: that shell runs
   the line, so the line is judged as Claude Code's commands are, part by part.
7. When the prompt ends, Workroom closes the program's input, brings the work back and commits it.

Workroom's note says where the agent runs and how its work comes back. It does not ask an agent to report its
decisions, and it reads nothing out of what an agent says but a workflow step's `OUTCOME:` line
([workflows.md](workflows.md#how-a-workflow-runs)). A line that starts with `DECISION:` is words like any other: it is
shown as the agent said it and written nowhere else. Decision entries that an earlier version wrote to the record stay
there as they are, and `workroom record decisions` still counts them; `workroom record decide` still writes one of
your own.

A turn whose program sends nothing for `agent.quiet_minutes` (30 unless you set it; `0` for never), while no request
of its waits for your answer, is ended, and the turn says so: a model server that stopped answering, or a program
stuck on its own, would otherwise hold its sandbox and its item for good. What it wrote is kept, and a message to the
task goes on from there. A build or a test run that prints nothing for that long counts as quiet too: raise the
setting for such work. The time is counted on a clock that only goes forward, so a change of the machine's clock
does not end a turn early or keep a hung one; time the machine sleeps does not count. A turn is ended as a stop ends
it: the program, what it started, and its whole systemd scope where it has one.

### Keeping agents ready between turns

Every turn starts the agent program afresh by default: the sandbox's program is started, Claude Code resumes its
conversation (`--resume`), an ACP agent is asked `initialize` and loads its conversation (`session/load`), and the
program ends after its answer. That takes a few seconds on every follow-up. Set `agent.warm_minutes` (Settings, Agent,
"Keep agents ready between turns for"; `0`, the default, is off; an hour at most) and a program whose turn went well
is kept for the task's next message instead: that turn sends the message to it at once, and the page says "The agent
was kept ready from the last turn".

Between turns a kept program is held still: every process in its sandbox is stopped, so it runs nothing, writes
nothing and reaches nothing until your next message. A server or watcher the agent left running is held with it and
goes on in the next turn. The work is still read back, checked for tokens and committed after every turn, as without
the setting.

A kept program is ended, and the next turn starts one afresh, when:

- the next turn would start it differently: another model, thinking level or mode, other rules, another account or
  agent, other settings for its sandbox, network or tools, or a conversation it does not hold;
- the task's branch moved by anything but the agent's own commit (`Update from main`, a commit by hand), or the task
  is finished, discarded or reopened;
- the turn that kept it failed after all (its work could not be brought out or committed), or the agent wrote a
  settings file for itself that Workroom removed;
- it was not used for `agent.warm_minutes`, more than four programs are kept (the one kept longest goes), or
  Workroom stops.

A turn that fails, is stopped, ends on a usage limit or leaves a request waiting never keeps its program.

No agent is a reviewer to Workroom. An agent that reviews is a named agent on a step of your workflow, under the same
rules, sandbox and network as any other. It is held to reading only when its step says `access: read`
([workflows.md](workflows.md#a-step-that-only-reads)), or when your rules refuse file changes.

## The reply box's menus

The page's model, thinking and command menus show what the task's agent said it offers, kept with the task
(`tasks.agent_report`). An `agent_report` event of the task holds only what changed in it (after a turn, how
full the conversation is), so the list of commands is not repeated with every turn. For a task that has not run yet they
show what the agent offers to every task of it, kept in the database's `agent_offers` table by the agent's id, its
program as named and the words it is started with: each agent of the settings is asked once at Workroom's start, all
at the same time (the menus wait for the slowest, not for the sum), each with
no prompt and no sign-in, in an empty folder (see "The agent program itself, when Workroom starts" in
[architecture.md](architecture.md)), and each turn's report puts what it says of models, thinking levels and commands
over that. What a program said is kept across restarts; an agent whose program or words change is another row, so the
old program's models are never offered for the new one. The page's state reads it from memory, not from task rows.
Claude Code answers without a sign-in. Antigravity CLI and Copilot CLI want their sign-in before they open a
conversation, so for them only what `initialize` says is known before their first turn, and what their last turn said
is kept beside it.

- **Claude Code** answers an `initialize` control request, sent before the prompt and costing no call to the model,
  with its models (each with its effort levels) and its commands, the project's own included. Its account, which the
  same answer holds, is not kept. A task's model and effort go on the next start as `--model` and `--effort`, and
  plan mode as `--permission-mode plan`. Claude Code 2.1.346 was checked with control requests alone: `initialize`
  listed Default, Opus, Fable, Sonnet and Haiku with effort low to max, and `set_model` switched a running
  conversation's model; Workroom starts the program once a turn, so a switch takes effect from the next turn. A new
  model reads the conversation again without the prompt cache, so that turn costs more.
- **An ACP agent** sends its config options (or its models and modes the older way) with `session/new` and
  `session/load`, and its commands in `available_commands_update`; changes come as `config_option_update` and
  `current_mode_update`.

How full the conversation is shows as a ring with numbers beside the model menu ("131K / 400K"), orange from 60%
and red from 80%, with the agent's `/compact` in its menu when the agent offers one. Claude Code is asked after its
answer with a `get_context_usage` control request (`detail: "summary"`, which makes no call to the model), and its
own count is shown: `totalTokens` of `rawMaxTokens`, the window it measures against. That is the point where it
compacts the conversation by itself, not the model's whole window: on a model with a 1M window it compacts near 400K
by default. A program that does not answer within 3 seconds shows what its last answer read and wrote (`usage` of its
last `assistant` message, subagents left out) of the model's window (`modelUsage[...].contextWindow` in its
`result`). An ACP agent's number is its `usage_update` (`used` of `size`). An agent that reports neither shows no
ring.

### @ files and tasks

`@` in the reply box lists the files of the work copy, found by a part of their name: one picked goes as a chip,
`@path`, and the agent is told where it is; nothing is copied. Above them, **Recent tasks** lists your five newest
other tasks, of every project and your quick chats (not the chats of a team chat's agents), each with its project and
where it stands, so a long list of files never hides them; a word after `@` looks through more and finds one by its
title (`@find-where` finds "Find where…"). One picked goes with the
message as a text file, `task-N-its-title.md`: its summary, which Workroom builds from the task. That is how what one
task found reaches another, of any project, by your own pick and never by an agent's; what goes in it, and what the
record keeps, is in [messages.md](messages.md#what-crosses-projects-only-your-own-pick).

### Attached files

The reply box's **+** menu, a paste and a drop attach files and pictures to a message; New task takes them the same
way, and they go with the task's prompt (they are kept with the task until it starts, and go again whenever an agent
is told the task's text in a new conversation). At most six go with one message.

- A picture (PNG, JPEG, GIF or WebP) goes as a picture, made no larger than models read, to an agent that takes
  pictures.
- A text file up to 200 KB goes as its words, after the message.
- Any other file, up to 1 MB (a PDF, a spreadsheet, an archive, a text file too large to put in the message), is saved
  in the agent's work copy as `.workroom/attachments/NAME`, and the message names that path, its size and its kind:
  the agent opens it with its own tools, in the sandbox, as Claude Code and other agents open a file dropped into
  their terminal. Nothing is converted on the host. A name used before with other bytes gets `-2`, `-3`; the same
  file sent again is used as it is. The folder holds an ignore file, so nothing in it is committed, and it does not
  keep a finished task's worktree.

The conversation and the record show each attachment's name, kind and size (and where a saved one is), never its
contents.

## Messages written while the agent works

They wait above the box, in an order the person can change, and can be changed in place, sent now or taken back.
Claude Code gets them in the turn it is working on, as it does in a terminal: once a tool call ends, Workroom writes
each waiting message to the program's input as a `user` message, and the program reads it in before it asks the model
again. Send now writes it at once; it goes in when the current tool call ends, and the turn is not stopped. A message
that comes while the last answer is being written is answered after it in the same turn: the `result` then says
`queued_turn_count` above 0, and Workroom keeps the program's input open until a `result` says 0. Each answer is
charged once (the difference from the one before). An ACP agent's turn takes no message until it ends, so for it the
messages go one a turn, and Send now stops the turn first.

In plan mode Workroom refuses every request to change a file (`Write`, `Edit` and an ACP `edit`, `delete` or `move`)
before the rules and grants are read, whatever the agent's own mode. Commands follow the rules as in any mode.
Claude Code writes its plan without asking, to `plans/NAME.md` in its own settings folder (the one file the wall lets
its tools write there), and then asks with `ExitPlanMode` to start work on it. That request carries the plan (`plan`,
the file's text, and `planFilePath`), and the page shows it as "wants to start work on this plan", drawn as Markdown,
with Start work and Keep planning; Needs you shows its first lines and opens the task to read it. No rule or "always
allow" answers it: like a question, it is the person's every time. A request without a plan says that no plan text
was sent. Start work takes the task out of plan mode, to "asks before edits", as the program leaves its own plan mode:
the rest of the turn's requests to change files go to the rules and grants, and the next turns start out of plan mode.
Keep planning leaves the mode as it is.

A turn that only reads the work (its step says `access: read`) does not start in plan mode: plan mode holds changes
back until a plan is approved, and in such a turn no change can be made, so there would be nothing to start on. Its
agent reads and reports, as the step asks; the task keeps plan mode for the next step that changes the work. A request
to start on a plan that comes in such a turn all the same says that the agent can only read there, and its Go on lets
the agent go on reading: it switches no mode, and every change the agent tries is still refused by the step.

## What is different from Claude Code

- **A different wall.** Claude Code's managed settings keep its tools away from its sign-in file while it is there. The
  other programs have no such settings that Workroom can make binding (Copilot CLI takes its policy files only when
  they belong to the system's administrator, and a project's own settings can switch a user's hooks off), so their
  sign-in is taken out of the sandbox before the prompt instead. That rests on the program not reading its sign-in
  file again during the turn. A program that does says it is not signed in; Antigravity CLI 1.5.30 did not, in one
  real turn. The program still holds the sign-in in its memory: on a machine where any program may read the memory
  of another of the same user (`kernel.yama.ptrace_scope` 0), a command could look for it there, and the Sandbox tab
  says so.
- **Its commands reach the network list.** Claude Code's own command sandbox takes the network from its commands; the
  other programs' commands run in the same sandbox as the program, with the same network list.
- **Calls it does not ask about are not seen first.** Workroom sees a tool call before it runs only when the agent asks.
  What a program does without asking (reading files, and more in its own "accept edits" or "auto" modes) is shown as it
  is reported, and stays inside the sandbox.
- **Its settings in the work copy are read.** Claude Code is started with its user settings only. The other programs
  read settings, hooks and instructions from their working folder (`.agents/`, `.gemini/`, `.github/copilot/`, and
  others). One the agent writes there is named after the turn, as it shows in the diff, and it can change what the
  program does in the task's next turns.
- **No question tool, no refusal message.** ACP version 1 has no question for the person, and a refusal carries no
  reason; an agent says what it needs in its reply.
- **Model choice only where offered.** A task's model and thinking level reach the program only through the choices
  the program itself offers over ACP; one that offers none uses the model in its own settings, and the task says so.

## Terms

Each program's maker sets what it may be used for. As read on 2026-12-13:

- **Antigravity:** its [terms][agy-terms] allow "running the unmodified Antigravity harness through its supported
  interfaces", for example "wrapping it with a third-party user interface (e.g., via agent client protocol)". They do not
  allow using its OAuth tokens outside its own runtime, or making it a raw model proxy. Workroom starts the unmodified
  program and never reads its token.
- **Copilot CLI:** GitHub's [documentation][copilot-cli] says ACP lets Copilot CLI work "as an agent in any third-party
  tools, IDEs, or automation systems", and that it is in every Copilot plan. Workroom tells it at `initialize` that a
  person is there (`_meta["github.com/copilot"].interactive`), since every turn is started by one.
- **Hermes Agent** is open source under the MIT licence, and runs on your own model server; no maker's service or
  account is involved.
- **Gemini CLI** is not offered. Its [terms][gemini-cli-tos] warn that using it from third-party software may be grounds
  for suspending the account, and Google replaced it with Antigravity CLI for most accounts on 2026-06-18. Gemini models
  are reached through Antigravity.

## Checked so far

- Each kind's start, sign-in link, permission requests, resume, a workflow's review step and settings removal, with a
  stand-in ACP agent
  in the real sandbox (`make test-flow`, `crates/workroom/tests/fake_acp.py`).
- Copilot CLI 1.0.125, unmodified, started by Workroom in the sandbox: it answers `initialize` with version 1 and, with
  no sign-in, refuses `session/new` with "Authentication required", which the page shows as a sign-in to do.
- Antigravity CLI 1.5.30 and Copilot CLI 1.0.121 (npm install), unmodified, on an arm64 machine, before the two fixes
  above: Antigravity answered `initialize` and found its sign-in, but could not renew it without the certificate list;
  Copilot's node launcher could not start without node. No prompt reached either model.
- After the fixes, the same programs, one prompt each ("read README.md and reply with its first line"):
  - Antigravity CLI read the file with its own tool and answered with the line, in about 8 seconds. It renewed its
    expired sign-in in memory and did not try to write it back; the file was not changed. It also asked for
    `www.googleapis.com` (its profile lookup), which was refused without harm.
  - Copilot CLI reached GitHub, which answered that the account's monthly quota was used up. Copilot sends that as its
    reply (one line, `Error: You have exceeded your monthly quota (Request ID: ...)`, and stop reason `end_turn`).
    Workroom now counts such a reply as a failed turn: a reply from Copilot CLI that is one line led by `Error: `, in
    a turn that called no tool, fails the turn with the program's words. It also asked for `exp.` and `telemetry.`
    `individual.githubcopilot.com`, which were refused.
- Copilot's native program in the npm package can be older than what `copilot --version` reports through the
  launcher (1.0.117 inside 1.0.121 here): `initialize` names the one that runs.
- With the stand-in: the sign-in is there when the conversation opens and gone before the prompt, in a first turn and
  in one that loads the conversation; no second name is left after the turn; Copilot's error reply fails the turn.
- Antigravity CLI 1.5.30, one real prompt with the sign-in taken out before it ("read README.md and reply with its
  first line, then list `/run/workroom-login/`"): the record shows the sign-in taken out as the conversation opened,
  and the program then read the file with its own tool and reached its model service, so it did not need its sign-in
  file again in that turn. Its request to list the folder named the sign-in's place and was refused by Workroom's rule
  before it reached the person; afterwards the folder on the host was empty and the sign-in file unchanged. The agent
  then ended its turn without a reply, which showed as finished; such a turn now fails, saying so.
- Hermes Agent 1.0 (commit 066a7c17, installed by its own package manager), unmodified, in the sandbox, with a
  stand-in server that speaks the OpenAI chat API and calls a tool when asked: its first turn ran `head -1 README.md`
  without asking and answered with the line; the server saw the sandbox's address and the placeholder token. A follow-up
  that wrote a file asked first (`edit`) and the file came back in the commit; one that ran `rm -rf ./build` asked
  first (`execute`, "recursive delete"). Asked to read `~/.hermes/.env`, it found no such file, and `~/.hermes` in the
  sandbox held only the install's folders; `/etc/hermes/config.yaml` could be read and not written, and `curl` to
  another host failed. The conversation was resumed across four turns.
- Hermes Agent 1.0.4, installed by its own installer, on a 35B Qwen model on a llama.cpp server of the person's own
  (arm64, bubblewrap 0.6.1): it read `README.md` without asking, asked before it wrote `notes.txt`, and the file came
  back in the commit; a turn took 40 to 60 seconds, about 25 of them Hermes starting before its first request. Its
  `curl` to another host ran without asking and could not resolve the host. Asked to list `~/.hermes` and write
  `/etc/hermes`, the model declined; seen from outside, the session's Hermes folder had no `.env` or `auth.json`
  and `/etc/hermes` was read-only. The first request of each turn was refused by that server, whose template
  takes no `reasoning_effort` of `medium`, and Hermes sent it again without one at once. Its gateway started with
  each turn and ended with it. That run found that 1.0.4's launcher on `PATH` hands on to a second one, which
  Workroom now follows.
  A stand-in install (`make test-flow`) checks how it is found, started and shown.
- Not yet: a full turn of a real model with Copilot CLI, and a command of a real agent's own that looks for the
  sign-in inside the sandbox.

[acp]: https://agentclientprotocol.com
[agy-terms]: https://antigravity.google/terms
[copilot-cli]: https://docs.github.com/en/copilot/concepts/agents/about-copilot-cli
[gemini-cli-tos]: https://geminicli.com/docs/resources/tos-privacy/
[hermes]: https://hermes-agent.nousresearch.com/docs
