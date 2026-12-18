// New task: a prompt plus a project, with the agent, the model and the choice on file edits the person's rules leave them. The
// project can be none: a quick chat, which starts at once in a scratch folder of its own. A chat carried into a task
// opens the dialog on the person's projects with what was said in the chat.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState, type DragEvent } from "react";
import { act, api } from "../lib/api";
import { queryClient } from "../lib/query";
import { loadState, useAppState } from "../lib/appState";
import { byId, hide, show, useOpen } from "../lib/overlay";
import { Bot, Cpu, FolderGit2, MessageSquare, Paperclip, ShieldCheck, Target, Users } from "lucide-react";
import { Choose, type Option } from "../lib/Choose";
import { go } from "../lib/route";
import { useAllGoals } from "../lib/goals";
import { modelsOf } from "../task/chatView";
import { attachWords, chipLetters, filesIn, MAX_ATTACH, readAttachment, wireOf, type Picked } from "../chat/attach";
import { joinSpoken, stopDictation } from "../chat/dictation";
import { MIC_ROUND, MicButton } from "../chat/MicButton";
import { toast } from "../shell/toast";
import { newId } from "@/components/workbench/id";

// The choices on file edits for a new task, as the person's rules leave them.
export const editsOptions = (rule: string): Option[] => (rule === "allow" ? [["accept-edits", "Allowed by your rules", "Your rules let agents change files without asking"]]
  : rule === "deny" ? [["ask", "Refused by your rules", "Your rules refuse every change to a file"]]
  : [["ask", "Ask me each time", "Every edit waits for you in Needs you"], ["accept-edits", "Allow in the sandbox", "Edits its copy freely; you still review before anything is finished"]]);
// The model a task's agent uses. The empty value leaves it to the agent program. These are Claude Code's usual ones, for
// before it has said which it offers.
const MODEL_OPTIONS: Option[] = [["", "Agent's default", "Whatever the agent program is set to use"], ["haiku", "Haiku", "Fastest and cheapest"], ["sonnet", "Sonnet", "Balanced, for everyday work"], ["opus", "Opus", "Most capable, slowest"]];
// The rule on edits for a task of this project: its own, when it has one, else the one every project has.
export const editsRuleOf = (st: any, projectId: string) => st?.projects?.find((p: any) => String(p.id) === projectId)?.agent?.rules?.edits ?? st?.agent?.rules?.edits ?? "ask";
// The agents a task on this project can run: what it runs when nobody chooses first (agent.default, else the project's
// own), then the others agent.kinds adds. An agent's id is its kind's word or an account's id.
function kindsOf(st: any, projectId: string): { word: string; name: string; default?: boolean; own?: boolean; server?: boolean; way?: string; model?: string | null }[] {
  if (projectId === CHAT && st?.chat_kinds?.length) return st.chat_kinds;
  const p = st?.projects?.find((x: any) => String(x.id) === projectId);
  if (p?.kinds?.length) return p.kinds;
  const a = p?.agent ?? st?.agent;
  return a ? [{ word: a.id ?? "", name: a.kind ?? "" }] : [];
}
// The agent menu: what runs when nobody chooses first, then the others, each said for what it is. A model server of
// the person's own has no sign-in to speak of, nor has an API key.
const WAY_WORDS: Record<string, string> = { server: ", on your model server, with no sign-in", key: ", with an API key you stored", signin: ", with its own sign-in and network list" };
const kindOptionsFor = (st: any, projectId: string): Option[] => kindsOf(st, projectId).map((k, i): Option =>
  [k.word, k.name || k.word, i === 0 ? (k.own === false ? "New work runs this unless you choose another" : "What this project runs")
    : `Instead, for this task only${WAY_WORDS[k.way ?? (k.server ? "server" : "signin")] ?? WAY_WORDS.signin}`]);
// The models a new task can name: those its agent reported last, or Claude Code's usual ones before it has. The first
// choice is the agent's default, named by the model it stands for when the agent said so ("Default (Opus 5.5)"). An
// account that fixes its model (a model server, a key that names one) offers that one alone: another would change
// nothing. A model listed twice is offered once.
function modelOptionsFor(st: any, projectId: string, kind = ""): Option[] {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  const report = st?.agent_reports?.[k?.word ?? ""];
  if (k?.model) {
    const said = (report?.models ?? []).find((m: any) => m.value === "default")?.description;
    return [["", k.model, said || "The one model this account runs: no other can be chosen"]];
  }
  const models = modelsOf(report).filter((m: any, i: number, all: any[]) => all.findIndex((x: any) => x.value === m.value) === i);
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
  return <>
    <Choose id={`${idPrefix}-kind`} name={`${idPrefix}-kind`} label="Agent" icon={Bot} value={kindNow} disabled={one} onChange={onKind} options={kinds}
      title={one ? "The agent this project runs. Settings, Agent, More agents to choose adds Antigravity or Copilot." : "The agent program that does this task"} />
    <Choose id={`${idPrefix}-model`} name={`${idPrefix}-model`} label="Model" icon={Cpu} value={modelNow} onChange={onModel} options={models}
      title="The model the agent uses; it can be changed later in the task's reply box" />
  </>;
}
// Whether the agent a task form names takes pictures, as it last said: until it has said, it is taken to.
const takesImages = (st: any, projectId: string, kind: string) => {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  return st?.agent_reports?.[k?.word ?? ""]?.images !== false;
};
// What a task form sends for its agent and model: the empty kind is the project's own.
export function agentModelBody(st: any, projectId: string, kind: string, model: string) {
  const kinds = kindsOf(st, projectId);
  const k = kinds.some((x) => x.word === kind) ? kind : kinds[0]?.word ?? "";
  const models = modelOptionsFor(st, projectId, k);
  return { kind: k === kinds[0]?.word ? "" : k, model: models.some(([v]) => v === model) ? model : "" };
}

// The project menu's choices: each project by its name, with its folder.
export const projectOptions = (projects: any[]): Option[] => projects.map((p): Option => [String(p.id), p.name, p.path]);
// The file-edits choice a form sends: the one picked when the rules leave it, else the first the rules leave.
export const modeOf = (edits: Option[], mode: string) => (edits.some(([v]) => v === mode) ? mode : edits[0][0]);
// What a form sends to make a task on a project (POST /api/tasks): a title from the prompt's first line when none is
// given, the agent and model as the project offers them, and the file-edits choice its rules leave.
export function taskBody(st: any, projectId: string, f: { prompt: string; title?: string; kind: string; model: string; mode: string }) {
  return { project_id: Number(projectId), title: f.title?.trim() || f.prompt.trim().split("\n")[0].slice(0, 80), prompt: f.prompt,
    ...agentModelBody(st, projectId, f.kind, f.model), mode: modeOf(editsOptions(editsRuleOf(st, projectId)), f.mode) };
}

// The named agents a task can be started as: those of the project's organization whose files can be used. None for
// a quick chat.
export function useNamedAgents(projectId: string): any[] {
  const on = !!projectId && projectId !== CHAT;
  const q = useQuery({
    queryKey: ["named-agents", "project", projectId], enabled: on, staleTime: 10_000,
    queryFn: () => api("GET", `/api/projects/${encodeURIComponent(projectId)}/agents`),
  });
  return on ? (q.data?.agents ?? []).filter((a: any) => a.ok) : [];
}
// The named-agent menu's choices: none first, then each by its name, with what it is for.
const namedOptions = (agents: any[]): Option[] => [["", "None", "Choose the agent and model yourself"],
  ...agents.map((a): Option => [a.id, a.name, a.about || "A named agent from the Agents page"])];
// The edits menu with the named agent's own choice of planning first, when it has it.
const PLAN: Option = ["plan", "Plan first", "The named agent starts in plan mode: it says what it would do before changing anything"];

// The goals a task of this project can be put in: the active ones of the project's organization, none first. A goal
// spans projects, but only of one organization (docs/goals.md).
export function useGoalOptions(st: any, projectId: string): Option[] {
  const on = !!projectId && projectId !== CHAT;
  const all = useAllGoals({ enabled: on }).data?.goals ?? [];
  if (!on) return [];
  const org = st?.projects?.find((p: any) => String(p.id) === projectId)?.org || "default";
  const mine = all.filter((g) => g.ok && g.org === org && g.status === "active");
  return mine.length ? [["", "No goal", "This task stands on its own"], ...mine.map((g): Option => [g.id, g.name, g.about || "A goal from the Goals page"])] : [];
}

// The project picker's value for "no project": a quick chat.
export const CHAT = "chat";
const CHAT_OPTION: Option = [CHAT, "No project: quick chat", "A scratch folder of its own, nothing to review or finish"];
type Carry = { from: number; title: string; prompt: string; kind?: string };

// What is missing before a task carried from a chat can be made, in words for the person, or null. Its prompt ends by
// asking what to do now (the carried prompt's last line): with nothing written after it, the agent would be told what
// was said and nothing to do. (An empty prompt is the server's to refuse, in a toast, as for every task.)
export function promptMissing(prompt: string, carried?: string): string | null {
  const ask = carried?.trimEnd().split("\n").pop()?.trim();
  if (ask && prompt.trimEnd().endsWith(ask)) return `Say what to do now: write it after “${ask}”, at the end of the prompt.`;
  return null;
}

// Letting an agent edit without asking is chosen for one task: the form never carries it over to the next one.
let asked: { project?: string; carry?: Carry; agent?: string; goal?: string; n: number } = { n: 0 };
const askFns = new Set<() => void>();
// A goal asked for (from the Goals page) is chosen when the project picked is in its organization.
export function newTask(projectId?: number | typeof CHAT, carry?: Carry, agentId?: string, goal?: string) {
  const el = byId("task-dialog");
  asked = { project: projectId === undefined ? undefined : String(projectId), carry, agent: agentId, goal, n: el?.hidden || carry ? asked.n + 1 : asked.n };
  for (const fn of askFns) fn();
  // Agents are files a person may have just changed: the form reads each project's list afresh when it opens.
  void queryClient.invalidateQueries({ queryKey: ["named-agents", "project"] });
  void queryClient.invalidateQueries({ queryKey: ["goals"] });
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
  const [named, setNamed] = useState("");
  const [goal, setGoal] = useState("");
  const [carry, setCarry] = useState<Carry | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  // Files and pictures attached to the prompt, read as the reply box reads them (chat/attach.ts).
  const [files, setFiles] = useState<{ key: string; p: Picked }[]>([]);
  const picker = useRef<HTMLInputElement>(null);
  const projects: any[] = st?.projects ?? [];
  const options: Option[] = [...(carry ? [] : [CHAT_OPTION]), ...projectOptions(projects)];
  const chosen = options.some(([v]) => v === project) ? project : String(projects[0]?.id ?? CHAT);
  const chat = chosen === CHAT;
  // Another project may be in another organization, with other named agents.
  const agents = useNamedAgents(chosen);
  const namedNow = agents.find((a) => a.id === named);
  // Another project may be in another organization, with other goals: a goal it has not got is none.
  const goals = useGoalOptions(st, chosen);
  const goalNow = goals.some(([v]) => v === goal) ? goal : "";
  // Picking a named agent sets the form's choices to its own; they can still be changed before the task is made.
  const pickNamed = (id: string) => {
    setNamed(id);
    const a = agents.find((x) => x.id === id);
    if (!a) return;
    // The agent menu shows what it runs as: its account where it names one (a model server, a second plan), else its
    // program's own login.
    setKind(a.account || a.kind); setModel(a.model ?? ""); setMode(a.mode ?? "");
  };
  // A named agent asked for (from the Agents page) is picked once its file has been read.
  const [pending, setPending] = useState("");
  useEffect(() => {
    if (pending && agents.some((a) => a.id === pending)) { pickNamed(pending); setPending(""); }
  }, [pending, agents]); // eslint-disable-line react-hooks/exhaustive-deps
  const seen = useRef(-1);
  const rule = editsRuleOf(st, chosen);
  const edits = namedNow?.mode === "plan" && !chat ? [PLAN, ...editsOptions(rule)] : editsOptions(rule);
  // Opened afresh: the file-edits choice starts at the first; a project asked for is chosen.
  useEffect(() => {
    const take = () => {
      if (asked.project) setProject(asked.project);
      if (asked.n !== seen.current) {
        seen.current = asked.n; setMode(""); setNamed(""); setGoal(asked.goal ?? ""); setCarry(asked.carry ?? null); setMissing(null); setFiles([]);
        // A chat carried into a task keeps the agent it ran as, where the project offers it.
        if (asked.carry) { setPrompt(asked.carry.prompt); setTitle(asked.carry.title); setKind(asked.carry.kind ?? ""); }
      }
      if (asked.agent) setPending(asked.agent);
    };
    take();
    askFns.add(take);
    return () => { askFns.delete(take); };
  }, []);
  const modeNow = modeOf(edits, mode);
  const images = takesImages(st, chosen, namedNow ? (namedNow.account || namedNow.kind) : kind);
  // From the file chooser, a paste or a drop: each is read, and what cannot go is said in a toast.
  const take = async (list: File[]) => {
    let added = files.length;
    for (const file of list) {
      let p: Picked;
      try { p = await readAttachment(file, images); } catch (e) { toast((e as Error).message, true); continue; }
      // The key and limit toast stay outside the updater: StrictMode runs updaters twice, and newId works off secure origins too.
      if (added >= MAX_ATTACH) { toast(`A task's prompt takes at most ${MAX_ATTACH} files and pictures.`, true); continue; }
      added += 1;
      const key = newId();
      setFiles((now) => (now.length >= MAX_ATTACH ? now : [...now, { key, p }]));
    }
  };
  const dropping = (e: DragEvent) => { if ([...e.dataTransfer.types].includes("Files")) { e.preventDefault(); e.dataTransfer.dropEffect = "copy"; } };
  const create = async () => {
    stopDictation();
    // Refused here, before anything is made: the field is focused at its end, where the words go.
    const why = promptMissing(prompt, carry?.prompt);
    if (why) {
      setMissing(why);
      const box = byId("task-prompt") as HTMLTextAreaElement | null;
      box?.focus(); box?.setSelectionRange(box.value.length, box.value.length);
      return;
    }
    if (!images && files.some((f) => f.p.url)) {
      toast("This agent does not take images. Remove the attached picture or pick another agent.", true);
      return;
    }
    const body = chat ? { title: title.trim(), prompt, ...agentModelBody(st, chosen, kind, model), mode: modeNow }
      : { ...taskBody(st, chosen, { prompt, title, kind, model, mode: modeNow }), from_chat: carry?.from, ...(namedNow ? { agent: namedNow.id, kind: namedNow.kind } : {}), ...(goalNow ? { goal: goalNow } : {}) };
    const attachments = files.length ? { attachments: files.map((f) => wireOf(f.p)) } : {};
    const t = await act(() => api("POST", chat ? "/api/chats" : "/api/tasks", { ...body, ...attachments }), null);
    if (!t) return;
    setTitle(""); setPrompt(""); setCarry(null); setFiles([]); hide("task-dialog");
    await loadState().catch(() => {});
    go(`task-${t.id}`);
  };
  return (
    <div className="panel narrow" role="dialog" aria-modal="true" aria-labelledby="task-dialog-title">
      <div className="row"><h2 className="text-balance" id="task-dialog-title">{carry ? "Make a task from this chat" : chat ? "New quick chat" : "New task"}</h2></div>
      <p id="task-dialog-help" className="dim small">{carry ? "Pick the project. The prompt holds what was said in the chat: say what to do now at its end."
        : chat ? "Ask an agent anything, with no project. It works in a scratch folder of its own, in the sandbox. A chat that turns into work can become a task on a project later."
        : "A task is a prompt plus a project. You watch it, answer what it asks, then read the change."}</p>
      <div id="task-form" className="stack" onDragOver={dropping} onDrop={(e) => { const list = filesIn(e.dataTransfer); if (!list.length) return; e.preventDefault(); void take(list); }}>
        <label className="field">{chat ? "What do you want to ask?" : "What should the agent do?"}<textarea id="task-prompt" placeholder={chat ? "Ask or describe anything" : "Describe the work"} value={prompt}
          aria-invalid={missing ? true : undefined} aria-describedby={missing ? "task-prompt-missing" : undefined} onChange={(e) => { setPrompt(e.target.value); setMissing(null); }}
          onPaste={(e) => { const list = filesIn(e.clipboardData); if (!list.length) return; if (!e.clipboardData.getData("text/plain")) e.preventDefault(); void take(list); }} /></label>
        {missing ? <p id="task-prompt-missing" role="alert" className="text-xs font-medium text-destructive">{missing}</p> : null}
        <input ref={picker} id="task-file" type="file" multiple hidden tabIndex={-1} aria-label="Files or pictures to attach"
          onChange={(e) => { const list = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; void take(list); }} />
        <div className="row">
          <button id="task-attach" type="button" title={attachWords(images)} onClick={() => picker.current?.click()}><Paperclip className="size-4" aria-hidden="true" />Attach files</button>
          <MicButton id="task-mic" side="bottom" align="start" className={`${MIC_ROUND} border border-border`} onWords={(t) => { setPrompt((p) => joinSpoken(p, t)); setMissing(null); }} />
          <span className="dim small">{files.length ? attachWords(images) : "You can also paste or drop files here."}</span>
        </div>
        <div id="task-chips" className="cm-chips" hidden={!files.length}>
          {files.map(({ key, p }) => (
            <span key={key} className="cm-chip" title={p.name}>
              {p.url ? <img src={p.url} alt="" /> : <span className="ic">{chipLetters(p.name)}</span>}
              <span className="nm">{p.name}</span>
              <button type="button" aria-label={`Take ${p.name} off the prompt`} onClick={() => setFiles((now) => now.filter((f) => f.key !== key))}>×</button>
            </span>
          ))}
        </div>
        <label className="field">{chat ? "Title (optional)" : "Title"}<input id="task-title" type="text" placeholder="A few words for the list" autoComplete="off" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
        <div className="row chips">
          <Choose id="task-project" name="task-project" label="Project" icon={chat ? MessageSquare : FolderGit2} value={chosen} onChange={setProject} options={options} />
          {goals.length && !chat ? <Choose id="task-goal" name="task-goal" label="Goal" icon={Target} value={goalNow} onChange={setGoal} options={goals}
            title="A goal from the Goals page: the task counts toward it, and its agent is told the goal's notes" /> : null}
          {agents.length && !chat ? <Choose id="task-named" name="task-named" label="As" icon={Users} value={namedNow ? named : ""} onChange={pickNamed} options={namedOptions(agents)}
            title="A named agent from the Agents page: its program, model, mode and instructions" /> : null}
          <AgentModel idPrefix="task" st={st} projectId={chosen} kind={kind} model={model} onKind={(k) => { setKind(k); if (namedNow && k !== (namedNow.account || namedNow.kind)) setNamed(""); }} onModel={setModel} />
          <Choose id="task-mode" name="task-mode" label="File edits" icon={ShieldCheck} value={modeNow} disabled={edits.length < 2} onChange={setMode} options={edits} />
        </div>
        {namedNow?.instructions && !chat ? <p id="task-named-note" className="dim small">The agent is told {namedNow.name}'s instructions, as they are now. Change them on the Agents page.</p> : null}
        <div className="row spaced">
          <button id="task-create" className="primary" type="button" disabled={!open || (carry !== null && !projects.length)} onClick={() => void create()}>{chat ? "Start chat" : "Create task"}</button>
          <button id="task-cancel" type="button" onClick={() => hide("task-dialog")}>Cancel</button>
        </div>
      </div>
    </div>
  );
}
