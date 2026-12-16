<!-- visibility: public -->

# Roadmap

There are no dates. The order is what the next piece needs.

## Here

- The publishing checks
- The tamper-evident record, and the command that checks one
- The sandbox, with files in and out and the environment rules
- The network proxy: a sandboxed agent reaches the places on its list and nothing else
- The page that runs agents: projects and tasks, a live session, answering an agent's requests, the diff, and the
  merge
- Accounts: several logins of one agent program on this machine, each chosen for a task, in the settings file and
  over the API ([agents.md](agents.md#accounts)). The page for them is next
- Organizations: folders of plain files, each with standing notes and named agents; a project belongs to one, its
  tasks choose among that organization's agents, and the record says which organization each step belongs to
  ([agents.md](agents.md#organizations)). In files, on the command line and over the API; the page comes with its
  redesign
- Workflow files: an organization's steps as one YAML file each, checked, listed and changed over the API and on
  the command line; a task knows its workflow, the version it was made with and its step; a person moves it by
  hand; a board per project ([workflows.md](workflows.md)). The page does not show them yet
- Workflows that run: a step's triggers and actions carried out (start an agent, follow the outcome it reports,
  run a command in a sandbox with no network, wait for you, make items under an item), with limits on what runs by
  itself ([workflows.md](workflows.md#how-a-workflow-runs)). Workroom places none of these steps itself
- Work that starts by itself: schedules written in a workflow file, which fire only where the machine's settings
  turn them on and name a project for them ([workflows.md](workflows.md#schedules)), and webhooks, let in by a
  Standard Webhooks signature and no page password, whose items wait for you ([intake.md](intake.md)). A
  workflow file changed by hand is written to the record. Over the API and on the command line; the page does
  not show them yet
- Step options: a step whose agent only reads the work (`access: read`), what a step shows its agent (`show`: the
  diff, the last agent's message, the last command's output), an item's note, and outcomes tied to the commit
  they are about ([workflows.md](workflows.md#a-step-that-only-reads))
- Local models: an account that runs Claude Code on a model server of your own, which is the only place its tasks
  reach ([agents.md](agents.md#local-models)), and what each account says of its own use
- Budgets: what every turn used, as its agent program reported it (tokens, and a cost where the program names
  one; nothing is priced by Workroom), and limits of your own on it for an account, an organization, a workflow or
  each item, checked before a turn starts ([budgets.md](budgets.md)). In the settings file, over the API and in
  `workroom usage`; the page does not show them yet
- API keys: an account with a key for Anthropic's API, or for a gateway of your own that speaks it. The key is
  kept in a file only you can read, outside the sandbox, bound to one place and one header; the proxy adds it,
  over TLS it speaks itself, and the sandbox holds a placeholder ([agents.md](agents.md#api-keys)). Set from a
  terminal or over the API; checked with stand-ins, not yet with a real provider

- Tools: MCP servers of this machine in the settings file, named by a named agent's file, given to that agent's
  tasks and to no other; a program runs inside the sandbox, a remote server adds one place to one task's network
  ([agents.md](agents.md#tools-mcp-servers)). In files and over the API; no page yet, and no keys
- Messages between agents: the agent of one item tells or asks the agent of another, through tools Workroom
  serves itself; a question starts an idle agent, every message is in the record, and loops are held for you
  ([messages.md](messages.md)). Over the API; no page yet

## Next

- **Workflows, what is left**: an outcome reported by a tool call in place of the last line; a changed workflow
  file that takes effect only when you confirm it; secrets by name; a check of workflow files for text that looks
  like a key.
- **Workflows on the page**: the board, a graph whose boxes you place, and the text, as three views of one file;
  schedules and hooks beside them, and a held item's "let it go".
- **Intake, what is left**: a key for a hook that Workroom did not make (a sender that fixes its own), asymmetric
  signatures (`v1a`), and a list of addresses a hook takes requests from.
- **A first real project**: one feature of a real program, driven through Workroom from the task to the person's own
  push.
- **An installed program and a service**: a prebuilt release and a systemd user unit, so a first run needs no Rust.
  The first run itself is in [first-run.md](first-run.md).
- **A first release**, made by the release workflow described in [publishing.md](publishing.md).

## Later

- A first real turn with Antigravity CLI and Copilot CLI (built, through the Agent Client Protocol, and tried so far
  with a stand-in), and a real turn with the sign-in taken out before the prompt
- Tools, what is left: a page for them, a project that narrows the tools its tasks may be given, and keeping an
  ACP agent from loading MCP servers a repository names
- API keys, what is left: the key in the system's keyring in place of a file; providers whose API is not
  Anthropic's, each with a program that speaks it; a first real turn with a real key
- Messages, what is left: a workflow that starts on a message, messages to a team or a channel, an agent that
  asks you through the same tools, and an A2A endpoint so agents elsewhere can reach Workroom's items
- A final name

## Not in the first version, on purpose

- **A hosted version**, and several people on one Workroom. (An "account" in Workroom is one of your own logins to
  an agent program, not a person.)
- **Merging without a person.** A review step in your workflow informs you. How much agents may decide alone, and who sets that, is
  open for later.
- **Pushing for you.** The merge is local.
- **Virtual machines as the sandbox.** bubblewrap keeps the boundary small and leaves its fixes to the distribution.
- **macOS and Windows.** The sandbox is built on Linux namespaces.
