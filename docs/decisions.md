# Decisions

The choices that shape this program, why they were made, and what would change them. To change one, edit its entry in
the pull request that changes the code.

## 1. The first version runs on your machine, for one person

There is no server, account or telemetry. The page will listen on 127.0.0.1 only.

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
