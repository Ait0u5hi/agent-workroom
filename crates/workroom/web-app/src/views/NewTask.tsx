// New task: a prompt plus a project, with the agent, the model and the choice on file edits the person's rules leave them.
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
// The model a task's agent uses. The empty value leaves it to the agent program. These are Claude Code's usual ones, for
// before it has said which it offers.
export const MODEL_OPTIONS: Option[] = [["", "Agent's default", "Whatever the agent program is set to use"], ["haiku", "Haiku", "Fastest and cheapest"], ["sonnet", "Sonnet", "Balanced, for everyday work"], ["opus", "Opus", "Most capable, slowest"]];
const modelsOf = (report: any) => (report?.models ?? []).filter((m: any) => m.value && m.value !== "default");
// The rule on edits for a task of this project: its own, when it has one, else the one every project has.
export const editsRuleOf = (st: any, projectId: string) => st?.projects?.find((p: any) => String(p.id) === projectId)?.agent?.rules?.edits ?? st?.agent?.rules?.edits ?? "ask";
// The agents a task on this project can run: the one the project runs first, then those agent.kinds adds. An agent's
// id is its kind's word.
export function kindsOf(st: any, projectId: string): { word: string; name: string }[] {
  const p = st?.projects?.find((x: any) => String(x.id) === projectId);
  if (p?.kinds?.length) return p.kinds;
  const a = p?.agent ?? st?.agent;
  return a ? [{ word: a.id ?? "", name: a.kind ?? "" }] : [];
}
// The agent menu: the project's own first, then the others, each said for what it is.
export const kindOptionsFor = (st: any, projectId: string): Option[] => kindsOf(st, projectId).map((k, i): Option =>
  [k.word, k.name || k.word, i === 0 ? "What this project runs" : "Instead, for this task only, with its own sign-in and network list"]);
// The models a new task can name: those its agent reported last, or Claude Code's usual ones before it has. The first
// choice is the agent's default, named by the model it stands for when the agent said so ("Default (Opus 5.5)").
export function modelOptionsFor(st: any, projectId: string, kind = ""): Option[] {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  const report = st?.agent_reports?.[k?.word ?? ""];
  const models = modelsOf(report);
  const claude = !k || k.word === "claude" || k.name === "Claude Code";
  const dflt = (report?.models ?? []).find((m: any) => m.value === "default");
  const first: Option = dflt ? ["", dflt.name ?? "Default", dflt.description || "What the agent uses when no model is named"]
    : claude || models.length ? MODEL_OPTIONS[0] : ["", "Agent's default", `${k?.name || "This agent"} says which models it has at its first turn; switch in the task's reply box`];
  if (models.length) return [first, ...models.map((m: any): Option => [m.value, m.name ?? m.value, m.description ?? ""])];
  return claude ? MODEL_OPTIONS : [first];
}

// The agent and model chips of a task form. The agent menu is there even with one agent, to say which one runs; with
// one it cannot be opened, and its title says where more come from.
export function AgentModel({ idPrefix, st, projectId, kind, model, onKind, onModel }: { idPrefix: string; st: any; projectId: string; kind: string; model: string; onKind: (k: string) => void; onModel: (m: string) => void }) {
  const kinds = kindOptionsFor(st, projectId);
  const kindNow = kinds.some(([v]) => v === kind) ? kind : kinds[0]?.[0] ?? "";
  const models = modelOptionsFor(st, projectId, kindNow);
  const modelNow = models.some(([v]) => v === model) ? model : "";
  const one = kinds.length < 2;
  // Keyed by its choices: the browser's drawn list keeps the chosen choice's old words when a list changes under it
  // (the agent's report arriving), so a new list is a new menu.
  return <>
    <label className="chip-select" title={one ? "The agent this project runs. Settings, Agent, More agents to choose adds Antigravity or Copilot." : "The agent program that does this task"}>
      Agent <Pick key={kinds.map((o) => o.join("|")).join()} id={`${idPrefix}-kind`} aria-label="Agent" value={kindNow} disabled={one} onChange={(e) => onKind(e.target.value)} options={kinds} /></label>
    <label className="chip-select" title="The model the agent uses; it can be changed later in the task's reply box">
      Model <Pick key={models.map((o) => o.join("|")).join()} id={`${idPrefix}-model`} aria-label="Model" value={modelNow} onChange={(e) => onModel(e.target.value)} options={models} /></label>
  </>;
}
// What a task form sends for its agent and model: the empty kind is the project's own.
export function agentModelBody(st: any, projectId: string, kind: string, model: string) {
  const kinds = kindsOf(st, projectId);
  const k = kinds.some((x) => x.word === kind) ? kind : kinds[0]?.word ?? "";
  const models = modelOptionsFor(st, projectId, k);
  return { kind: k === kinds[0]?.word ? "" : k, model: models.some(([v]) => v === model) ? model : "" };
}

// Letting an agent edit without asking is chosen for one task: the form never carries it over to the next one.
let asked: { project?: number; n: number } = { n: 0 };
const askFns = new Set<() => void>();
export function newTask(projectId?: number) {
  const el = byId("task-dialog");
  asked = { project: projectId, n: el?.hidden ? asked.n + 1 : asked.n };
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
  const [kind, setKind] = useState("");
  const [mode, setMode] = useState("");
  const seen = useRef(-1);
  const projects: any[] = st?.projects ?? [];
  const chosen = project && projects.some((p) => String(p.id) === project) ? project : String(projects[0]?.id ?? "");
  const rule = editsRuleOf(st, chosen);
  const edits = editsOptions(rule);
  // Opened afresh: the file-edits choice starts at the first; a project asked for is chosen.
  useEffect(() => {
    const take = () => {
      if (asked.project) setProject(String(asked.project));
      if (asked.n !== seen.current) { seen.current = asked.n; setMode(""); }
    };
    take();
    askFns.add(take);
    return () => { askFns.delete(take); };
  }, []);
  const modeNow = edits.some(([v]) => v === mode) ? mode : edits[0][0];
  const create = async () => {
    const body = { project_id: Number(chosen), title: title.trim() || prompt.trim().split("\n")[0].slice(0, 80), prompt, ...agentModelBody(st, chosen, kind, model), mode: modeNow };
    const t = await act(() => api("POST", "/api/tasks", body), null);
    if (!t) return;
    setTitle(""); setPrompt(""); hide("task-dialog");
    await loadState().catch(() => {});
    go(`task-${t.id}`);
  };
  return (
    <div className="panel narrow" role="dialog" aria-modal="true" aria-labelledby="task-dialog-title">
      <div className="row"><h2 id="task-dialog-title">New task</h2></div>
      <p className="dim small">A task is a prompt plus a project. You watch it, answer what it asks, then read the change.</p>
      <div id="task-form" className="stack">
        <label className="field">What should the agent do?<textarea id="task-prompt" placeholder="Describe the work" value={prompt} onChange={(e) => setPrompt(e.target.value)} /></label>
        <label className="field">Title<input id="task-title" type="text" placeholder="A few words for the list" autoComplete="off" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
        <div className="row chips">
          <label className="chip-select" title="Project"><Icon name="branch" /><Pick id="task-project" aria-label="Project" value={chosen} onChange={(e) => setProject(e.target.value)} options={projects.map((p): Option => [String(p.id), p.name, p.path])} /></label>
          <AgentModel idPrefix="task" st={st} projectId={chosen} kind={kind} model={model} onKind={setKind} onModel={setModel} />
          <label className="chip-select" title="File edits"><Icon name="shield" />File edits <Pick id="task-mode" aria-label="File edits" value={modeNow} disabled={rule !== "ask"} onChange={(e) => setMode(e.target.value)} options={edits} /></label>
        </div>
        <div className="row spaced">
          <button id="task-create" className="primary" type="button" disabled={!open} onClick={() => void create()}>Create task</button>
          <button id="task-cancel" type="button" onClick={() => hide("task-dialog")}>Cancel</button>
        </div>
      </div>
    </div>
  );
}
