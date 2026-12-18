// What the reply box shows, in the page's words. The menus are filled from what the task's agent said it offers (its
// models, thinking levels and commands), kept by the server with the task. A message written while the agent works
// waits, and goes when that turn ends (Claude Code takes it in after its current step).
/* eslint-disable @typescript-eslint/no-explicit-any */
import type { PastTask, View } from "../chat/Composer";
import { placeName } from "../lib/chats";
import { agentName, capital, kTokens, ordinal, plural, turnFailed } from "../lib/words";

const WORKROOM_COMMANDS: [string, string][] = [["finish", "Add the task's work to the base (a git merge)"],
  ["update", "Bring what changed in the base into the task's work copy"], ["stop", "Stop the agent's turn"], ["start", "Start the agent"]];
const MODE_WORDS: Record<string, [string, string]> = { ask: ["Asks before edits", "Every change to a file waits for you"], "accept-edits": ["Edits go ahead", "Changes its copy freely; commands still follow your rules"],
  plan: ["Plan first", "Reads and proposes; changes no file until you switch"] };
const MODE_ICON: Record<string, string> = { ask: "◐", "accept-edits": "●", plan: "◇" };
const MODE_SHORT: Record<string, string> = { "Asks before edits": "Asks first", "Edits go ahead": "Edits go", "Plan first": "Plan" };
const MAX_ATTACH = 6;

const projectAgent = (st: any, projectId: number) => st?.projects?.find((p: any) => p.id === projectId)?.agent ?? {};
// What the task's agent offers: its own last report, else the newest report of the same agent from another task. The
// agent is the one chosen for the task (agent.kinds), whose id is its kind's word, else its project's.
export function reportOf(st: any, task: any) {
  let own = null;
  try { own = task?.agent_report ? JSON.parse(task.agent_report) : null; } catch { /* an old row */ }
  return own ?? st?.agent_reports?.[task?.kind || (projectAgent(st, task?.project_id).id ?? st?.agent?.id)] ?? null;
}
// The name of the task's agent program: the one chosen for it, else its project's.
// The name of what a task on a project runs as, by the word a task names (a kind's word or an account's id): its
// project's list, the quick chats' for a chat, else any list that has it. The word itself only when none has.
export const runsAsName = (st: any, projectId: number, word: string): string => {
  const lists: any[][] = [st?.projects?.find((p: any) => p.id === projectId)?.kinds ?? [], st?.chats_project === projectId ? st?.chat_kinds ?? [] : [],
    ...(st?.projects ?? []).map((p: any) => p.kinds ?? []), st?.chat_kinds ?? []];
  for (const l of lists) { const k = l.find((x: any) => x.word === word); if (k?.name) return k.name; }
  return word;
};
// A task's own view says it in the server's words (`runs_as_name`, an account's label), which every list may not have.
export const taskAgentName = (st: any, task: any) => (task?.runs_as_name || (task?.kind ? runsAsName(st, task.project_id, task.kind) : null))
  ?? projectAgent(st, task?.project_id).kind ?? st?.agent?.kind;
// The models a menu offers. A model the agent calls "default" is the agent's default, shown once.
export const modelsOf = (report: any) => (report?.models ?? []).filter((m: any) => m.value && m.value !== "default");
const modelName = (report: any, value: string) => modelsOf(report).find((m: any) => m.value === value)?.name ?? capital(value);
function effortsOf(report: any, model: string) {
  if (report?.efforts) return report.efforts.map((e: any) => [e.value, e.name ?? e.value]);
  const m = (report?.models ?? []).find((x: any) => x.value === (model || "default")) ?? (report?.models ?? [])[0];
  return (m?.efforts ?? []).map((e: string) => [e, capital(e)]);
}
// Claude Code takes a message into the turn it is working on once its current step (a tool call) ends, as it does in
// a terminal; any other agent gets it when the turn ends.
export const steersIn = (st: any, task: any) => task?.state === "working" && reportOf(st, task)?.protocol === "claude";
// How full the conversation is, after the agent's last answer.
function contextOf(report: any) {
  const c = report?.context;
  if (!c || !Number.isFinite(c.used)) return null;
  const size = Number.isFinite(c.size) && c.size > 0 ? c.size : null;
  const pct = size ? Math.round((100 * c.used) / size) : null;
  return { used: c.used as number, size: size as number | null, pct, compactsAt: c.compacts && Number.isFinite(c.compacts_at) ? (c.compacts_at as number) : null, level: pct == null ? "" : pct >= 80 ? "full" : pct >= 60 ? "warn" : "" };
}

export function chatView(st: any, v: any, textBack: View["textBack"]): View {
  const { task } = v;
  const rules = projectAgent(st, task.project_id).rules ?? st?.agent?.rules ?? {};
  const report = reportOf(st, task);
  const running = task.state === "working";
  const steers = steersIn(st, task);
  // A finished or discarded task still takes a message: it reopens the task. Only one discarded before it ever ran is shut.
  const closed = task.state === "discarded" && !(v.turns ?? []).length;
  const base = v.project?.base_branch ?? "the base branch";
  const failed = turnFailed(task);
  const agent = taskAgentName(st, task) ?? "the agent";
  // Who a message written now goes to, as the server says it: the step's agent, else the item's own.
  const to = v.workflow?.reply_to;
  const toWords = `${to?.name || agentName("author", task.speaker)}${to?.access === "read" ? " (it only reads in this step)" : ""}`;
  const mode = rules.edits === "deny" && task.mode === "accept-edits" ? "ask" : task.mode;
  const modeWords = rules.edits === "allow" && mode !== "plan" ? "Edits go ahead" : rules.edits === "deny" && mode !== "plan" ? "No edits" : MODE_WORDS[mode]?.[0] ?? mode;
  const models = modelsOf(report);
  const dflt = (report?.models ?? []).find((m: any) => m.value === "default");
  const c = contextOf(report);
  const compact = report?.commands?.find((x: any) => x.name === "compact");
  const q: any[] = v.queued ?? [];
  const levels: [string, string][] = effortsOf(report, task.model);
  const efforts = levels.length ? [{ value: "", name: "Default", sub: "What the agent uses when no level is named", on: !task.effort },
    ...levels.map(([value, name]) => ({ value, name, on: task.effort === value }))] : [];
  const effortName = levels.find(([value]) => value === task.effort)?.[1] ?? capital(task.effort ?? "");
  const when = (x: any, i: number) => (x.now ? "goes now" : steers ? (i ? `goes in ${ordinal(i + 1)}` : "goes in after this step") : i ? `goes ${ordinal(i + 1)}` : running ? "goes when this turn ends" : failed ? "held: the last turn failed" : "waits");
  return {
    taskId: task.id,
    disabled: closed || task.state === "new", plusDisabled: closed || task.state === "new", closed, running, steers,
    placeholder: task.state === "new" ? (v.workflow?.held ? "Let it in first" : v.workflow?.needs_person ? "Run the step again, or move it, first" : v.workflow && !v.workflow.builtin ? (v.workflow.step?.starts ? "Its agent has not started: see above" : "This step starts no agent by itself: see above") : "Start the agent first") : task.state === "merged" ? `Finished. Write to keep going from ${base}`
      : task.state === "discarded" ? (closed ? "This task was discarded before it started" : "Discarded. A message brings it back, with its work")
      : steers ? "Write now: it goes in when the agent's current step ends" : running ? "Write now: it waits, and goes when this turn ends" : `Reply to ${toWords}, / for commands, @ for files`,
    sendTitle: steers ? "It goes in when the agent's current step ends" : running ? "Queue: it goes when this turn ends" : "Send",
    mode: { ico: MODE_ICON[mode] ?? "◐", words: modeWords, short: MODE_SHORT[modeWords] ?? "", cls: mode === "plan" ? "plan" : mode === "accept-edits" || rules.edits === "allow" ? "edits" : "",
      title: "How the agent works in this task. Your rules in Settings still win." },
    modeMenu: { head: "How the agent works · your rules in Settings still win", items: ["ask", "accept-edits", "plan"].map((m) => {
      const denied = m === "accept-edits" && rules.edits === "deny";
      return { value: m, ico: MODE_ICON[m], name: MODE_WORDS[m][0], on: task.mode === m, disabled: denied,
        sub: denied ? "Your rules refuse every change to a file" : m === "ask" && rules.edits === "allow" ? "Your rules let edits go ahead anyway" : MODE_WORDS[m][1] };
    }) },
    model: { main: task.model ? modelName(report, task.model) : "Default model", sub: task.effort && !efforts.length ? `· ${task.effort}` : "", short: task.model ? "" : "Default",
      title: efforts.length ? "The model, from the next turn" : "The model and how hard it thinks, from the next turn" },
    // How hard the model thinks: a small menu of its own beside the model, when the agent said which levels it has.
    effort: efforts.length ? { main: task.effort ? `Thinking: ${effortName}` : "Thinking", title: "How hard the model thinks, from the next turn" } : null,
    modelMenu: {
      head: report ? `${agent}'s models · as it reported them` : `${agent} has not said which models it offers yet`,
      items: [{ value: "", name: dflt?.name ?? "Agent's default", sub: dflt?.description || "Whatever the agent program is set to use", on: !task.model },
        ...models.map((m: any) => ({ value: m.value, name: m.name ?? m.value, sub: m.description ?? "", on: task.model === m.value, inUse: report?.model_now === m.value }))],
      note: !models.length && !report ? "Workroom asks the agent when it starts; an agent that wants its sign-in first fills this at its first turn." : "",
      efforts,
      foot: ["A change applies from the next turn. A new model reads the whole conversation again without the cache, so that turn costs more.", task.kind ? `Agent: ${agent}, chosen for this task.` : `Agent: ${agent}. It is the project's; a new task can choose another where Settings offer more.`],
    },
    ctx: !c || closed ? null : {
      cls: c.level, level: c.level, bar: c.size ? c.pct : null,
      words: c.size ? `${kTokens(c.used)} / ${kTokens(c.size)}` : `${kTokens(c.used)} tokens`, pct: c.pct != null ? `${c.pct}%` : "",
      title: c.size ? `The conversation holds about ${c.used.toLocaleString()} of ${c.size.toLocaleString()} tokens (${c.pct}%), after the agent's last answer`
        : `The conversation holds about ${c.used.toLocaleString()} tokens, after the agent's last answer`,
      head: "Context · after the agent's last answer",
      big: c.size ? `${c.used.toLocaleString()} of ${c.size.toLocaleString()} tokens` : `${c.used.toLocaleString()} tokens`, bigPct: c.pct != null ? ` · ${c.pct}%` : "",
      foot: [c.level === "full" ? "Nearly full: the agent will soon have to summarise the conversation, and may lose detail." : c.level === "warn" ? "Filling up: a summary now keeps what matters while there is room." : "Room to spare.",
        ...(c.compactsAt ? [`The agent summarises it by itself at about ${c.compactsAt.toLocaleString()} tokens, so this counts up to its own limit, not the model's whole window.`] : [])],
      compact: compact ? compact.description || "The agent summarises it to free room" : null,
    },
    plus: { attachSub: report?.images === false ? "Text files; this agent does not take images" : "Text files and pictures go with this message; nothing is written to the work copy" },
    queue: { head: steers ? `${q.length} waiting · they go in, in this order, when the agent's current step ends` : `${q.length} waiting · they go one at a time, in this order, as each turn ends`,
      items: q.map((x, i) => ({ id: x.id, text: x.text, when: when(x, i), label: `“${x.text}”${x.attachments?.length ? ` + ${plural(x.attachments.length, "attachment")}` : ""}` })) },
    slash: { ours: WORKROOM_COMMANDS.map(([name, desc]) => ({ name, desc })),
      theirs: (report?.commands ?? []).map((x: any) => ({ name: x.name, desc: [x.description, x.hint ? `(${x.hint})` : ""].filter(Boolean).join(" ") })),
      theirsHead: `${taskAgentName(st, task) ?? "The agent"} · as it reported them` },
    images: report?.images !== false, maxAttach: MAX_ATTACH,
    textBack,
  };
}

// The person's other tasks the reply box offers under @, newest first: of every project, and their quick chats, but not
// this task, nor the chats a team chat's agents answer in (their words are the team chat's). Words after the @ find a
// task whose title holds them; a word cannot hold a space, so "find-where" finds "Find where…" too.
const MAX_PAST_TASKS = 12;
const dashed = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-");
export function pastTasks(st: any, self: number, q: string): PastTask[] {
  const w = q.trim().toLowerCase();
  return (st?.tasks ?? [])
    .filter((t: any) => t.id !== self && !t.room && (!w || String(t.title ?? "").toLowerCase().includes(w) || dashed(String(t.title ?? "")).includes(w)))
    .slice(0, MAX_PAST_TASKS)
    .map((t: any) => ({ id: t.id, title: t.title || `Task ${t.id}`, project: placeName(st, t.project_id), task: t }));
}
