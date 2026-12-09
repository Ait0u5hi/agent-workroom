# Roadmap

There are no dates. The order is what the next piece needs.

## Here

- The publishing checks
- The tamper-evident record, and the command that checks one
- The sandbox, with files in and out and the environment rules

## Next, in this order

1. **The network proxy**: a sandboxed agent reaches the places on its list and nothing else.
2. **The page that runs agents**: projects and tasks, a live session, answering an agent's requests, the diff, a review by
   a second agent, and the merge. This is the first version worth installing.
3. **The release workflow** described in [publishing.md](publishing.md), and a first release.

## Later

- Agents other than Claude Code, through the Agent Client Protocol
- Keeping an API key outside the sandbox, with a relay that adds it
- A final name

## Not in the first version, on purpose

- **A hosted version**, and accounts for several people.
- **Merging without a person.** An agent's review informs you. How much agents may decide alone, and who sets that, is
  open for later.
- **Pushing for you.** The merge is local.
- **Virtual machines as the sandbox.** The reason is in [decisions.md](decisions.md), entry 3.
- **macOS and Windows.** The sandbox is built on Linux namespaces.
