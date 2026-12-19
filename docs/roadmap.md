<!-- visibility: public -->

# Roadmap

There are no dates. The order is what the next piece needs.

## Here

- The publishing checks
- The tamper-evident record, and the command that checks one
- The sandbox, with files in and out and the environment rules
- The network proxy: a sandboxed agent reaches the places on its list and nothing else
- The page that runs agents: projects and tasks, a live session, answering an agent's requests, the diff, and the
  merge. A task chooses its agent, account and model in the New task form, and the reply box has menus for the
  model, its thinking and the mode. Quick chats ask an agent anything without a project
- Accounts: several logins of one agent program on this machine, each chosen for a task, in the settings file,
  over the API and on the page's Accounts view ([agents.md](agents.md#accounts))
- Organizations: folders of plain files, each with standing notes and named agents; a project belongs to one, its
  tasks choose among that organization's agents, and the record says which organization each step belongs to
  ([agents.md](agents.md#organizations)). In files, on the command line, over the API, and on the page's
  Organizations and Agents views
- Links between tasks in any projects (blocks, relates, uses), with the `unblocked` workflow trigger and the
  Overview's list of work that waits on other tasks (docs/links.md).
- Requests between goals: a task asks another goal for work, which runs as a task of that goal and answers back
  (docs/requests.md).
- Goals: what work across an organization's projects is for, one file each; a task is in one, its agent is told
  the goal's notes, and agents of one goal may message across projects with `messages.reach` `goal`
  ([goals.md](goals.md)). Over the API and in files
- Workflow files: an organization's steps as one YAML file each, checked, listed and changed over the API and on
  the command line; a task knows its workflow, the version it was made with and its step; a board per project
  ([workflows.md](workflows.md)). On the page, the Workflows view shows each workflow as a graph whose boxes you
  place and as its text, and a step's panel sets its agent, outcomes and prompt file; the Board view moves items
  between columns, and a card opens in a panel beside the board, with what its agent said last, a box to message
  it, and a move to another step with a note for the next agent
- Workflows that run: a step's triggers and actions carried out (start an agent, follow the outcome it reports,
  run a command in a sandbox with no network, wait for you, make items under an item), with limits on what runs by
  itself ([workflows.md](workflows.md#how-a-workflow-runs)). Workroom places none of these steps itself. An item's
  page shows the step it is in and why it waits, and from there you choose an outcome, run the step again, move
  the item to another step, or let in a held item
- Work that starts by itself: schedules written in a workflow file, which fire only where the machine's settings
  turn them on and name a project for them ([workflows.md](workflows.md#schedules)), and webhooks, let in by a
  Standard Webhooks signature and no page password, whose items wait for you ([intake.md](intake.md)). A
  workflow file changed by hand is written to the record. Over the API, on the command line, and on the page's
  Schedules and webhooks view
- Step options: a step whose agent only reads the work (`access: read`), what a step shows its agent (`show`: the
  diff, the last agent's message, the last command's output), an item's note, and outcomes tied to the commit
  they are about ([workflows.md](workflows.md#a-step-that-only-reads))
- Local models: an account that runs Claude Code or Hermes Agent on a model server of your own, which is the only
  place its tasks reach ([agents.md](agents.md#local-models)), and what each account says of its own use
- Budgets: what every turn used, as its agent program reported it (tokens, and a cost where the program names
  one; nothing is priced by Workroom), and limits of your own on it for an account, an organization, a workflow or
  each item, checked before a turn starts ([budgets.md](budgets.md)). In the settings file, over the API, in
  `workroom usage`, and on the page's Usage and budgets view
- API keys: an account with a key for Anthropic's API, or for a gateway of your own that speaks it. The key is
  kept in a file only you can read, outside the sandbox, bound to one place and one header; the proxy adds it,
  over TLS it speaks itself, and the sandbox holds a placeholder ([agents.md](agents.md#api-keys)). Set from a
  terminal, over the API or on the Accounts view; checked with stand-ins, not yet with a real provider
- Tools: MCP servers of this machine in the settings file, named by a named agent's file, given to that agent's
  tasks and to no other; a program runs inside the sandbox, a remote server adds one place to one task's network
  ([agents.md](agents.md#tools-mcp-servers)). In files, over the API, and on the page's Tools view; no keys yet
- Messages between agents: the agent of one item tells or asks the agent of another, through tools Workroom
  serves itself; a question starts an idle agent, every message is in the record, and loops are held for you
  ([messages.md](messages.md)). Over the API, and on the page: each item's Messages tab, and held messages in
  Needs you
- Team chats: you and two to six agents of an organization in one conversation, each answering in turn and asking a
  teammate by @mentioning it ([team-chats.md](team-chats.md)). Over the API, and on the page under Team chats
- Notifications and What's new: a bell that lists what happened (an item ready, an ask, a failed turn, a held
  message, a budget warning, an item a schedule or webhook made, a team chat's round), and a window of the changes
  you will notice after an update ([notices.md](notices.md))
- Looking after its own data: a backup of the database, the record and the settings once a day, the newest seven
  kept (`backup.keep`); `GET /api/health` for a deploy script or a monitor on the machine; a merged task's worktree
  and branch cleared, and agents' raw lines forgotten after 30 days
- The Overview, called the Cockpit before, with its Summary and Board switch
- A release workflow and `make dist`: an archive of both programs for each architecture, with checksums and a signed
  statement of how it was built, and README's steps to install from one
- Installing in one line: `scripts/install.sh` puts both programs in `~/.local/bin`, from a release checked against
  its sums or, while there is none, built from the source (`make install` in a clone); `workroom service` runs
  Workroom as a systemd user service that starts with your login and comes back after a crash

## Next

- **Workflows, what is left**: an outcome reported by a tool call in place of the last line; a changed workflow
  file that takes effect only when you confirm it; secrets by name.
- **Intake, what is left**: a key for a hook that Workroom did not make (a sender that fixes its own), asymmetric
  signatures (`v1a`), and a list of addresses a hook takes requests from.
- **A first real project**: one feature of a real program, driven through Workroom from the task to the person's own
  push.
- **A first release**, made by the release workflow described in [publishing.md](publishing.md). There is none yet,
  so a first install still builds the program, which needs Rust and a C compiler.

## Later

- A first full turn of a real model with Copilot CLI (its first try reached GitHub, which said the account's quota
  was used up), and a command of a real agent's own that looks for the sign-in inside the sandbox. Antigravity CLI
  and Hermes Agent have run real turns ([agents.md](agents.md#checked-so-far))
- Tools, what is left: a tool that needs a key, a project that narrows the tools its tasks may be given, and
  keeping an ACP agent from loading MCP servers a repository names
- API keys, what is left: the key in the system's keyring in place of a file; providers whose API is not
  Anthropic's, each with a program that speaks it; a first real turn with a real key
- Messages, what is left: a workflow that starts on a message, messages from an item's agent to a team chat or a
  channel (team chats themselves are here), an agent that asks you through the same tools, and an A2A endpoint so
  agents elsewhere can reach Workroom's items
- A final name

## Not in the first version, on purpose

- **A hosted version**, and several people on one Workroom. (An "account" in Workroom is one of your own logins to
  an agent program, not a person.)
- **Merging without a person.** A review step in your workflow informs you. How much agents may decide alone, and who sets that, is
  open for later.
- **Pushing for you.** The merge is local.
- **Virtual machines as the sandbox.** bubblewrap keeps the boundary small and leaves its fixes to the distribution.
- **macOS and Windows.** The sandbox is built on Linux namespaces.
