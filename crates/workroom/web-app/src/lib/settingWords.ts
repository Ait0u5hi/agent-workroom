// The settings and rules in the page's words: each setting's section, label and help, the words for its choices, and
// each rule as a sentence. The record's sentences, the Sandbox page, Settings and the setup steps all read these.

export const SECTIONS: [string, string][] = [["general", "General"], ["agent", "Agent"], ["network", "Network"], ["rules", "Rules"], ["advanced", "Files and projects"]];
// Each setting's section, label and help. A setting this page does not know yet goes by its key's first word.
export const SETTING_WORDS: Record<string, [string, string, string]> = {
  host: ["general", "Page address", "Where the page listens. Any address other than this computer's own asks other browsers for the page password."],
  port: ["general", "Port", "The port of the page."],
  "agent.program": ["agent", "Agent program", "The program each agent runs."],
  "agent.login_file": ["agent", "Sign-in file", "The agent program's sign-in, shown to it read-only. none: no sign-in."],
  "agent.tools": ["agent", "Tool folders", "Folders of tools every agent may use, read-only."],
  "agent.extra_ro": ["agent", "More read-only folders", "Other folders an agent sees, read-only, each as SOURCE=WHERE IT SEES IT."],
  "agent.egress": ["network", "Places agents may reach", "Through a proxy run for each session. Everything else is refused."],
  "rules.edits": ["rules", "Changing a file", "When an agent wants to change a file in its copy of the project."],
  "rules.commands": ["rules", "Running a command", "Tests, installs and scripts, inside the sandbox."],
  "rules.read_commands": ["rules", "A command that only reads", "Listing, reading and searching files (ls, cat, grep and the like). Ask: these follow the rule on commands."],
  "rules.other_tools": ["rules", "Other tools", "Anything else an agent asks to use."],
  home: ["advanced", "Data folder", "Workroom's own data, one folder for all projects in the usual place on Linux: each task's working copy, the record of what happened, and its database."],
  "agent.kind": ["agent", "Kind of agent", "Which agent program runs, and how Workroom talks to it."],
  "agent.fallback": ["agent", "Accounts to go on with at a usage limit", "In order. An item whose account reached its usage limit goes on with the next one that is free, in a new conversation in the same work. None: it waits for the reset."],
  "agent.kinds": ["agent", "More agents to choose for a task", "Each one a person may pick in a new task instead, with its own sign-in and network list. Its program must be installed."],
  "agent.default": ["agent", "New work runs as", "What a task, quick chat, webhook or schedule item runs as when nobody chooses: the kind of agent above, or one of the more agents, by its word or account id. Empty: the kind of agent above. Accounts has a button for it."],
  "agent.args": ["agent", "Words that start its ACP mode", "For an agent that speaks ACP. Split at spaces."],
  "intake.schedules": ["general", "Schedules", "Whether the schedules written in workflow files make items by themselves on this machine."],
  "intake.hooks_start": ["general", "Items from webhooks", "Whether an item a webhook made waits for you to let it go, or runs its first step by itself."],
  "backup.keep": ["advanced", "Daily backups kept", "How many daily backups of Workroom's own data (its database, the record and settings; not keys) stay in the backups folder of the data folder. 0: none are made."],
  "messages.reach": ["agent", "Messages between agents", "Which other items' agents an agent at work may message. A message that asks for an answer starts that agent's turn; limits hold long chains for you. Widening it asks for your consent again."],
};
// The words to show for a setting's choices, with a line of help each, where the file's own word would say little.
export const CHOICE_LABELS: Record<string, Record<string, [string, string]>> = {
  "intake.schedules": { off: ["Off", "No schedule makes an item, at its time or by your hand"], on: ["On", "Each schedule makes its item at its time"] },
  "messages.reach": {
    project: ["Same project", "The agent of every other open item of the same project"],
    family: ["Same family", "Only the item that made this one, the items it made, and the items made beside it"],
    off: ["Off", "No agent is given the message tools"],
  },
  "intake.hooks_start": { wait: ["Wait for me", "Its first step runs when you let it go"], run: ["Run", "Its first step runs at once, agents included"] },
  "agent.kind": { claude: ["Claude Code", "The claude program, in its stream mode"], antigravity: ["Antigravity", "The agy program, through ACP"], copilot: ["GitHub Copilot", "The copilot program, through ACP"], acp: ["Another ACP agent", "Any program that speaks the Agent Client Protocol"] },
};
export const choiceLabel = (key: string, c: string): [string, string] => CHOICE_LABELS[key]?.[c] ?? [c, ""];
export const sectionOf = (key: string) => SETTING_WORDS[key]?.[0] ?? (key.startsWith("rules.") ? "rules" : key.startsWith("agent.") ? "agent" : "general");
export const CHOICE_WORDS: Record<string, string> = { allow: "Allow", ask: "Ask", deny: "Deny" };
// Each rule in words, and what each answer means. The words to choose are the settings file's own.
export const RULE_WORDS: Record<string, [string, Record<string, string>]> = {
  "rules.edits": ["Changing a file", { allow: "goes ahead, inside the task's copy", ask: "asks you first", deny: "is refused" }],
  "rules.commands": ["Running a command", { allow: "goes ahead, inside the sandbox", ask: "asks you first", deny: "is refused" }],
  "rules.read_commands": ["Running a command that only reads files (ls, cat, grep)", { allow: "goes ahead, inside the sandbox", ask: "follows the rule above" }],
  "rules.other_tools": ["Using any other tool", { allow: "goes ahead", ask: "asks you first", deny: "is refused" }],
};
// How much agents decided alone in an area of a project, in a version that kept their decisions: the record's entries
// about it still say these words.
export const AUTONOMY_WORDS: Record<string, string> = { ask: "Ask first", report: "Decide and report", alone: "Decide alone" };
