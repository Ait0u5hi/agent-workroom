// New task: a prompt plus a project, with the model and the choice on file edits the person's rules leave them. The
// project can be none: a quick chat, which starts at once in a scratch folder of its own. A chat carried into a task
// opens the dialog on the person's projects with what was said in the chat.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { act, api } from "../lib/api";
import { loadState, useAppState } from "../lib/appState";
import { Icon } from "../lib/icons";
import { byId, hide, show, useOpen } from "../lib/overlay";
import { Pick, type Option } from "../lib/Pick";
import { go } from "../lib/route";

// The choices on file edits for a new task, as the person's rules leave them.
export const editsOptions = (rule: string): Option[] => (rule === "allow" ? [["accept-edits", "Allowed by your rules", "Your rules let agents change files without asking"]]
  : rule === "deny" ? [["ask", "Refused by your rules", "Your rules refuse every change to a file"]]
  : [["ask", "Ask me each time", "Every edit waits for you in Needs you"], ["accept-edits", "Allow in the sandbox", "Edits its copy freely; you still review before anything is finished"]]);
// The model a task's agent uses. The empty value leaves it to the agent program.
export const MODEL_OPTIONS: Option[] = [["", "Agent's default", "Whatever the agent program is set to use"], ["haiku", "Haiku", "Fastest and cheapest"], ["sonnet", "Sonnet", "Balanced, for everyday work"], ["opus", "Opus", "Most capable, slowest"]];
const modelsOf = (report: any) => (report?.models ?? []).filter((m: any) => m.value && m.value !== "default");
// The rule on edits for a task of this project: its own, when it has one, else the one every project has.
export const editsRuleOf = (st: any, projectId: string) => st?.projects?.find((p: any) => String(p.id) === projectId)?.agent?.rules?.edits ?? st?.agent?.rules?.edits ?? "ask";
// The models a new task can name: those the project's agent reported last, or Claude Code's usual ones before it has.
export function modelOptionsFor(st: any, projectId: string): Option[] {
  const agent = st?.projects?.find((p: any) => String(p.id) === projectId)?.agent ?? st?.agent ?? {};
  const models = modelsOf(st?.agent_reports?.[agent.id]);
  if (models.length) return [MODEL_OPTIONS[0], ...models.map((m: any): Option => [m.value, m.name ?? m.value, m.description ?? ""])];
  return agent.kind && agent.kind !== "Claude Code" ? [MODEL_OPTIONS[0]] : MODEL_OPTIONS;
}

// The project picker's value for "no project": a quick chat.
export const CHAT = "chat";
const CHAT_OPTION: Option = [CHAT, "No project: quick chat", "A scratch folder of its own, nothing to review or finish"];
type Carry = { from: number; title: string; prompt: string };

// Letting an agent edit without asking is chosen for one task: the form never carries it over to the next one.
let asked: { project?: string; carry?: Carry; n: number } = { n: 0 };
const askFns = new Set<() => void>();
export function newTask(projectId?: number | typeof CHAT, carry?: Carry) {
  const el = byId("task-dialog");
  asked = { project: projectId === undefined ? undefined : String(projectId), carry, n: el?.hidden || carry ? asked.n + 1 : asked.n };
  for (const fn of askFns) fn();
  show("task-dialog");
  setTimeout(() => byId("task-prompt")?.focus());
}

export function NewTask({ el }: { el: HTMLElement }) {
  const st = useAppState();
  const open = useOpen(el);
  const [prompt, setPrompt] = useState("");
  const [title, setTitle] = useState("");
  const [project, setProject] = useState("");
  const [model, setModel] = useState("");
  const [mode, setMode] = useState("");
  const [carry, setCarry] = useState<Carry | null>(null);
  const seen = useRef(-1);
  const projects: any[] = st?.projects ?? [];
  const options: Option[] = [...(carry ? [] : [CHAT_OPTION]), ...projects.map((p): Option => [String(p.id), p.name, p.path])];
  const chosen = options.some(([v]) => v === project) ? project : String(projects[0]?.id ?? CHAT);
  const chat = chosen === CHAT;
  const rule = editsRuleOf(st, chosen);
  const edits = editsOptions(rule);
  const models = modelOptionsFor(st, chosen);
  // Opened afresh: the file-edits choice starts at the first; a project asked for is chosen.
  useEffect(() => {
    const take = () => {
      if (asked.project) setProject(asked.project);
      if (asked.n !== seen.current) {
        seen.current = asked.n; setMode(""); setCarry(asked.carry ?? null);
        if (asked.carry) { setPrompt(asked.carry.prompt); setTitle(asked.carry.title); }
      }
    };
    take();
    askFns.add(take);
    return () => { askFns.delete(take); };
  }, []);
  const modeNow = edits.some(([v]) => v === mode) ? mode : edits[0][0];
  const modelNow = models.some(([v]) => v === model) ? model : "";
  const create = async () => {
    const body = chat ? { title: title.trim(), prompt, model: modelNow, mode: modeNow }
      : { project_id: Number(chosen), title: title.trim() || prompt.trim().split("\n")[0].slice(0, 80), prompt, model: modelNow, mode: modeNow, from_chat: carry?.from };
    const t = await act(() => api("POST", chat ? "/api/chats" : "/api/tasks", body), null);
    if (!t) return;
    setTitle(""); setPrompt(""); setCarry(null); hide("task-dialog");
    await loadState().catch(() => {});
    go(`task-${t.id}`);
  };
  return (
    <div className="panel narrow" role="dialog" aria-modal="true" aria-labelledby="task-dialog-title">
      <div className="row"><h2 id="task-dialog-title">{carry ? "Make a task from this chat" : chat ? "New quick chat" : "New task"}</h2></div>
      <p id="task-dialog-help" className="dim small">{carry ? "Pick the project. The prompt holds what was said in the chat: say what to do now at its end."
        : chat ? "Ask an agent anything, with no project. It works in a scratch folder of its own, in the sandbox. A chat that turns into work can become a task on a project later."
        : "A task is a prompt plus a project. You watch it, answer what it asks, then read the change."}</p>
      <div id="task-form" className="stack">
        <label className="field">{chat ? "What do you want to ask?" : "What should the agent do?"}<textarea id="task-prompt" placeholder={chat ? "Ask or describe anything" : "Describe the work"} value={prompt} onChange={(e) => setPrompt(e.target.value)} /></label>
        <label className="field">{chat ? "Title (optional)" : "Title"}<input id="task-title" type="text" placeholder="A few words for the list" autoComplete="off" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
        <div className="row chips">
          <label className="chip-select" title="Project"><Icon name={chat ? "chat" : "branch"} /><Pick id="task-project" aria-label="Project" value={chosen} onChange={(e) => setProject(e.target.value)} options={options} /></label>
          <label className="chip-select" title="Model">Model <Pick id="task-model" aria-label="Model" value={modelNow} onChange={(e) => setModel(e.target.value)} options={models} /></label>
          <label className="chip-select" title="File edits"><Icon name="shield" />File edits <Pick id="task-mode" aria-label="File edits" value={modeNow} disabled={rule !== "ask"} onChange={(e) => setMode(e.target.value)} options={edits} /></label>
        </div>
        <div className="row spaced">
          <button id="task-create" className="primary" type="button" disabled={!open || (carry !== null && !projects.length)} onClick={() => void create()}>{chat ? "Start chat" : "Create task"}</button>
          <button id="task-cancel" type="button" onClick={() => hide("task-dialog")}>Cancel</button>
        </div>
      </div>
    </div>
  );
}
