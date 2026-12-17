// The record as sentences: who did a step ("You", "Workroom", the agent) and what ("allowed Bash", "finished into
// main"). The Record page, a task's Record tab and the Overview's "What just happened" read these.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { AUTONOMY_WORDS, CHOICE_WORDS, choiceLabel, settingWords } from "./settingWords";
import { agentName, capital, local, short } from "./words";
import { getAppState } from "./appState";
import { runsAsName } from "../task/chatView";

// A setting as a person names it in a sentence ("set commands to Deny"), and its value in the page's words.
const SETTING_NOUNS: Record<string, string> = { "rules.edits": "file edits", "rules.commands": "commands", "rules.other_tools": "other tools", "agent.egress": "the network list", "agent.tools": "the tool folders", "agent.extra_ro": "the read-only folders" };
const settingNoun = (key: string) => SETTING_NOUNS[key] ?? (settingWords(key)?.label ?? key ?? "a setting").toLowerCase();
function settingValue(key: string, value: any) {
  if (value === null || value === undefined) return "the default";
  if (CHOICE_WORDS[value]) return CHOICE_WORDS[value];
  if (key === "agent.egress") return value ? String(value).split(",").map((x) => x.trim().replace(/:443$/, "")).join(", ") : "nothing";
  const shown = choiceLabel(settingWords(key), value)[0];
  return shown.length > 60 ? `${shown.slice(0, 60)}…` : shown;
}
const folderName = (dir: unknown) => String(dir ?? "").split("/").filter(Boolean).pop() ?? "a project";

const ACTION_WORDS: Record<string, (d: any) => string> = {
  "task.create": (d) => `new task: ${d.title ?? ""}`, "task.start": () => "started", "task.merge": (d) => `finished into ${d.into ?? "the base"}`,
  "task.discard": () => "discarded", "task.sendback": () => "sent back to the author", "task.update": () => "updated from the base",
  "permission.ask": (d) => (d.tool === "AskUserQuestion" ? `asks: ${d.what ?? "a question"}` : `asks to use ${d.tool ?? "a tool"}${d.what ? `: ${d.what}` : ""}`),
  "permission.answer": (d) => (d.tool === "AskUserQuestion" ? (d.decision === "deny" ? "declined a question" : "answered a question") : `${d.decision === "deny" ? "denied" : d.decision === "allow_always" ? "always allowed" : "allowed"} ${d.prefix ? `commands that start with "${d.prefix}"` : d.tool ?? ""}${d.scope === "project" ? " in this project" : ""}`),
  // Entries of earlier versions, which kept agents' decisions and ran a review of their own: a record that has them
  // is still read in words (`decision`, `project.decision_*`, `review.*`, `task.sendback`).
  decision: (d) => `decided (${d.area}): ${d.choice}${(d.options ?? []).length > 1 ? ` over ${d.options.filter((o: string) => o !== d.choice).join(", ")}` : ""}${d.reversible === false ? ", which may not be undone easily" : ""}${d.reverses ? `, reversing entry ${d.reverses}` : ""}`,
  "project.decision_level": (d) => `set how much agents decide alone in ${d.area} (project ${d.project}) from ${AUTONOMY_WORDS[d.from] ?? d.from} to ${AUTONOMY_WORDS[d.to] ?? d.to}${d.because ? `: ${d.because}` : ""}`,
  "project.decision_proposal_put_off": (d) => `put off the proposal for ${d.area} (project ${d.project}) for 4 weeks`,
  "project.decision_areas": (d) => (d.areas ? `set the decision areas of project ${d.project} to ${d.areas}` : `cleared the decision areas of project ${d.project}`),
  "project.rule_removed": (d) => `took back "always allow" ${d.prefix ? `on commands that start with "${d.prefix}"` : `on ${d.tool}`} in project ${d.project}`,
  "permission.rule": (d) => `${d.decision === "deny" ? "refused" : "allowed"} by a rule: ${d.what ?? d.tool ?? ""}`,
  "review.start": () => "review started", "review.verdict": (d) => `review finished · ${d.verdict === "approve" ? "approve" : d.verdict === "request_changes" ? "changes asked" : "no verdict"}`,
  "prompt.steer": (d) => `sent while it worked: ${String(d.text ?? "").split("\n")[0]}`,
  "prompt.send": (d) => (d.role === "reviewer" ? "asked the reviewer" : `prompt: ${String(d.text ?? "").split("\n")[0]}`), "turn.end": (d) => `turn ended${d.state === "failed" ? " with an error" : ""}`,
  "work.commit": (d) => `committed ${short(d.commit).slice(0, 7)}`, "consent.accept": () => "accepted Before you start", "project.add": (d) => `added a project ${d.name ?? ""}`,
  "settings.set": (d) => `set ${settingNoun(d.key)} to ${settingValue(d.key, d.value)}`, "settings.unset": (d) => `set ${settingNoun(d.key)} back to the default`,
  "settings.project.set": (d) => `set ${settingNoun(d.key)} to ${settingValue(d.key, d.value)} in ${folderName(d.project)}`,
  "settings.project.unset": (d) => `set ${settingNoun(d.key)} in ${folderName(d.project)} back to every project's`,
  "named_agent.add": (d) => `added the agent ${d.name ?? d.id ?? ""}`, "named_agent.change": (d) => `changed the agent ${d.name ?? d.id ?? ""}`, "named_agent.remove": (d) => `removed the agent ${d.id ?? ""}`,
  "workroom.restart": () => "restarted Workroom", "project.check_command": (d) => (d.command ? `set the check command to ${d.command}` : "took the check command away"),
  "project.check_prepare": (d) => (d.prepare ? `set the check's prepare step to ${d.prepare}` : "took the check's prepare step away"),
  "project.check_carry": (d) => (d.carry ? `let the check carry in ${String(d.carry).split(",").join(", ")}` : "let the check carry nothing in"),
  "project.clone": (d) => `cloned ${d.url ?? "a repository"}`, "project.new_folder": (d) => `made a new folder ${folderName(d.path ?? d.folder)}`, "project.track": () => "started tracking a folder with git",
  "page.password_chosen": () => "chose the page password", "page.sign_in": () => "signed in to the page", "page.sign_out": () => "signed out of the page", "workroom.start": () => "Workroom started", "session.sandbox": () => "sandbox up", "session.stop": () => "stopped", "work.problem": (d) => `problem: ${d.what ?? ""}`,
  "work.takeback": (d) => `brought back ${d.written ?? 0} file${d.written === 1 ? "" : "s"}${d.removed ? `, ${d.removed} removed` : ""}`,
  "work.left_out": (d) => `left out of the commit as build output: ${(d.build_output ?? []).join(", ")}`,
  "check.run": (d) => `check ${d.state === "passed" ? "passed" : d.state === "failed" ? "failed" : "could not run"} on ${short(d.head).slice(0, 7)}`,
  "consent.withdraw": () => "took back Before you start", "workroom.recover": () => "picked up after a restart",
  "wall.unsure": () => "the wall may be weaker: the account's own settings outrank it", "task.start_failed": (d) => `the start failed: ${d.why ?? ""}`,
  "session.settings_removed": (d) => `removed a settings file the agent wrote: ${d.file ?? ""}`,
  "agent.sign_in_out": () => "took the agent's sign-in out of the sandbox before the prompt", "agent.sign_in_left": () => "could not take the agent's sign-in out of the sandbox",
  // Messages between agents (docs/messages.md).
  "message.send": (d) => `sent message #${d.message ?? ""} to item ${d.to?.item ?? ""}${d.needs_reply ? ", asking for an answer" : ""}${d.state === "held" ? ": held for you" : ""}`,
  "message.deliver": (d) => `gave message #${d.message ?? ""} to the agent${({ steer: " while it worked", wake: ", starting its turn", turn_start: " at its turn's start", read: " when it read its messages", reply_wait: " as the answer it waited for" } as Record<string, string>)[d.how] ?? ""}`,
  "message.release": (d) => `released held message #${d.message ?? ""}`, "message.drop": (d) => `dropped message #${d.message ?? ""}`,
  "agent.reply_error": (d) => `the agent's reply was an error: ${d.text ?? ""}`, "agent.no_reply": () => "the agent ended its turn without a reply",
};
// An action this page has no words for yet is still read as words, not as a key.
export const actionWords = (e: any): string => (ACTION_WORDS[e.action] ?? (() => String(e.action).replace(/[._]/g, " ")))(e.detail ?? {});

export function whoWords(e: any) {
  const [who, name] = String(e.actor ?? "").split(":");
  if (who === "person") return "You";
  if (who === "workroom") return "Workroom";
  if (who === "reviewer") return name ? `Reviewer (${capital(name)})` : "Reviewer";
  // `agent:ID` or `agent:ORG/ID`: the account or program by the name the person reads, not its id.
  if (who === "agent" || who === "author") {
    if (!name) return agentName("author");
    const id = name.split("/").pop() ?? name;
    const named = runsAsName(getAppState(), 0, id);
    return named === id ? capital(id) : named;
  }
  return capital(e.actor);
}
// A record entry's detail, one `name: value` per line, long values cut (the whole entry is in the record file).
export function detailWords(d: any) {
  if (!d || typeof d !== "object") return String(d ?? "");
  return Object.entries(d).filter(([, v]) => v !== "" && v !== null && !(typeof v === "object" && !Object.keys(v as object).length)).map(([k, v]) => {
    const t = local(typeof v === "string" ? v : JSON.stringify(v));
    return `${k}: ${t.length > 200 ? `${t.slice(0, 200)}…` : t}`;
  }).join("\n");
}
