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
  "rules.finish_unreviewed": ["rules", "Finishing without an approving review", "Finishing a change that no review approved as it is."],
  home: ["advanced", "Data folder", "Workroom's own data, one folder for all projects in the usual place on Linux: each task's working copy, the record of what happened, and its database."],
  "agent.kind": ["agent", "Kind of agent", "Which agent program runs, and how Workroom talks to it."],
  "agent.kinds": ["agent", "More agents to choose for a task", "Each one a person may pick in a new task instead, with its own sign-in and network list. Its program must be installed."],
  "agent.args": ["agent", "Words that start its ACP mode", "For an agent that speaks ACP. Split at spaces."],
};
// The words to show for a setting's choices, with a line of help each, where the file's own word would say little.
export const CHOICE_LABELS: Record<string, Record<string, [string, string]>> = {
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
  "rules.finish_unreviewed": ["Finishing a change no review approved", { allow: "you may, with a warning", deny: "is refused: a review must approve it first" }],
};
// How much agents decide alone in an area of a project.
export const AUTONOMY_WORDS: Record<string, string> = { ask: "Ask first", report: "Decide and report", alone: "Decide alone" };
export const AUTONOMY_HELP: Record<string, string> = {
  ask: "The agent asks you before it decides anything in this area.", report: "The agent decides, and each decision shows in the task as it is made.",
  alone: "The agent decides; its decisions are kept and counted, and show here, but not in the task as they are made, unless one may not be undone easily.",
};
