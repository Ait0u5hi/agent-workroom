# Roadmap

There are no dates. The order is what the next piece needs.

## Here

- The publishing checks
- The tamper-evident record, and the command that checks one
- The sandbox, with files in and out and the environment rules
- The network proxy: a sandboxed agent reaches the places on its list and nothing else
- The page that runs agents: projects and tasks, a live session, answering an agent's requests, the diff, a review by a
  second agent, and the merge

## Next

- **The first real project**, in [first-real-project.md](first-real-project.md): one feature of a game, driven through
  Workroom from the task to the person's own push.
- **A first run that checks and explains**, designed in [onboarding.md](onboarding.md): `workroom doctor`, a consent
  screen, and a settings file first.
- **A first release**, made by the release workflow described in [publishing.md](publishing.md).

## Later

- A first real turn with Antigravity CLI and Copilot CLI (built, through the Agent Client Protocol, and tried so far
  with a stand-in), and a real turn with the sign-in taken out before the prompt
- Keeping an API key outside the sandbox, with a relay that adds it
- A final name

## Not in the first version, on purpose

- **A hosted version**, and accounts for several people.
- **Merging without a person.** An agent's review informs you. How much agents may decide alone, and who sets that, is
  open for later.
- **Pushing for you.** The merge is local.
- **Virtual machines as the sandbox.** The reason is in [decisions.md](decisions.md), entry 3.
- **macOS and Windows.** The sandbox is built on Linux namespaces.
