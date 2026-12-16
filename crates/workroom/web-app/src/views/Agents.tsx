// Agents: the person's named agents (an agent program with its choices made once and a name), and every agent program
// Workroom knows, with whether it is on this machine, whether it is signed in, and how to fix what is missing. Signing
// in stays each program's own: the page shows the command to run in a terminal on this machine.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { newTask } from "./NewTask";
import { queryClient } from "../lib/query";
import { local } from "../lib/words";

const MODE_WORDS: Record<string, string> = { "": "Asks first (default)", ask: "Asks first", "accept-edits": "Edits without asking", plan: "Plans only" };
const EFFORTS = ["low", "medium", "high", "xhigh", "max"];
const again = () => queryClient.invalidateQueries({ queryKey: ["named-agents"] });

function Copy({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return (
    <span className="ag-cmd"><code>{text}</code>
      <button type="button" className="link small" onClick={() => { void navigator.clipboard?.writeText(text).then(() => { setDone(true); setTimeout(() => setDone(false), 1500); }); }}>{done ? "Copied" : "Copy"}</button>
    </span>
  );
}

// ------------------------------------------------------------------ named agents

type Named = { id?: string; name: string; about: string; kind: string; model: string; effort: string; mode: string; instructions: string };
const BLANK: Named = { name: "", about: "", kind: "claude", model: "", effort: "", mode: "", instructions: "" };

function Editor({ start, kinds, programs, onDone }: { start: Named; kinds: any[]; programs: any[]; onDone: () => void }) {
  const [a, setA] = useState<Named>(start);
  const [busy, setBusy] = useState(false);
  const set = (k: keyof Named) => (e: { target: { value: string } }) => setA({ ...a, [k]: e.target.value });
  const models: { value: string; name: string }[] = programs.find((p) => p.kind === a.kind)?.models ?? [];
  const efforts: string[] = programs.find((p) => p.kind === a.kind)?.efforts?.length ? programs.find((p) => p.kind === a.kind).efforts : EFFORTS;
  const save = async () => {
    if (busy) return;
    if (!a.name.trim()) { document.getElementById("ag-name")?.focus(); return; }
    setBusy(true);
    const r = await act(() => api("POST", start.id ? `/api/agents/${start.id}` : "/api/agents", a), start.id ? `Saved ${a.name}.` : `Added ${a.name}.`);
    setBusy(false);
    if (r) { void again(); onDone(); }
  };
  return (
    <form className="ag-edit panel" onSubmit={(e) => { e.preventDefault(); void save(); }} aria-label={start.id ? `Change ${start.name}` : "New agent"}>
      <h3>{start.id ? `Change ${start.name}` : "New agent"}</h3>
      <div className="row ap-two">
        <label className="field">Name<input id="ag-name" type="text" required maxLength={60} value={a.name} onChange={set("name")} placeholder="e.g. Careful reviewer" autoComplete="off" /></label>
        <label className="field">Agent program<select id="ag-kind" value={a.kind} onChange={set("kind")}>
          {kinds.map((k) => <option key={k.kind} value={k.kind}>{k.name}</option>)}
        </select></label>
      </div>
      <label className="field">What it is for<input id="ag-about" type="text" maxLength={300} value={a.about} onChange={set("about")} placeholder="One line: when to pick this agent" autoComplete="off" /></label>
      <div className="row ap-two">
        <label className="field">Model<input id="ag-model" type="text" list="ag-models" value={a.model} onChange={set("model")} placeholder="The program's default" autoComplete="off" />
          <datalist id="ag-models">{models.map((m) => <option key={m.value} value={m.value}>{m.name}</option>)}</datalist></label>
        <label className="field">Thinking<input id="ag-effort" type="text" list="ag-efforts" value={a.effort} onChange={set("effort")} placeholder="The program's default" autoComplete="off" />
          <datalist id="ag-efforts">{efforts.map((m) => <option key={m} value={m} />)}</datalist></label>
        <label className="field">Starts in<select id="ag-mode" value={a.mode} onChange={set("mode")}>
          {Object.entries(MODE_WORDS).filter(([k]) => k !== "ask").map(([k, w]) => <option key={k} value={k}>{w}</option>)}
        </select></label>
      </div>
      <label className="field">Instructions<textarea id="ag-instructions" rows={8} value={a.instructions} onChange={set("instructions")}
        placeholder="Standing instructions in your own words, given to the agent with every task it starts. Your rules still decide what it may do." /></label>
      <div className="row"><span className="grow"></span>
        <button type="button" onClick={onDone}>Cancel</button>
        <button id="ag-save" type="submit" className="primary">{busy ? "Saving…" : start.id ? "Save" : "Add agent"}</button>
      </div>
    </form>
  );
}

function NamedCard({ a, kinds, programs, onEdit }: { a: any; kinds: any[]; programs: any[]; onEdit: () => void }) {
  const [sure, setSure] = useState(false);
  const hasProjects = !!useAppState()?.projects?.length;
  const kindName = kinds.find((k) => k.kind === a.kind)?.name ?? a.kind;
  const prog = programs.find((p) => p.kind === a.kind);
  const remove = async () => { if (await act(() => api("POST", `/api/agents/${a.id}/remove`), `Removed ${a.name}.`)) void again(); };
  if (!a.ok) {
    return (
      <div className="ag-card bad" data-agent={a.id}>
        <div className="row"><b>{a.id}</b><span className="grow"></span><span className="chip bad">Cannot be used</span></div>
        <p className="small">{a.problem}</p>
        <p className="dim small mono">{local(a.file)}</p>
      </div>
    );
  }
  const facts = [a.model && `model ${a.model}`, a.effort && `thinking ${a.effort}`, a.mode && MODE_WORDS[a.mode]].filter(Boolean).join(" · ");
  return (
    <div className="ag-card" data-agent={a.id}>
      <div className="row"><b className="ag-title">{a.name}</b><span className="grow"></span>
        <span className={`chip ${prog && !prog.found ? "bad" : ""}`} title={prog && !prog.found ? `${kindName} is not installed on this machine` : ""}>{kindName}</span></div>
      {a.about ? <p className="ag-about">{a.about}</p> : null}
      <p className="dim small">{facts || "The program's own model and thinking; asks first."}</p>
      {a.instructions ? <details className="ag-instr"><summary className="small">Instructions</summary><pre>{a.instructions}</pre></details> : null}
      <div className="row ag-actions"><span className="dim small mono grow" title={a.file}>{local(a.file).split("/").slice(-2).join("/")}</span>
        <button type="button" className="ag-task" disabled={!hasProjects} title={hasProjects ? `A new task, started as ${a.name}` : "Add a project first"} onClick={() => newTask(undefined, undefined, a.id)}>New task</button>
        <button type="button" className="ag-change" onClick={onEdit}>Change</button>
        {sure ? <><button type="button" onClick={() => setSure(false)}>Keep</button><button type="button" className="danger ag-remove-sure" onClick={() => void remove()}>Remove for good</button></>
          : <button type="button" className="ag-remove" onClick={() => setSure(true)}>Remove</button>}
      </div>
    </div>
  );
}

function NamedAgents({ programs }: { programs: any[] }) {
  const q = useQuery({ queryKey: ["named-agents"], refetchOnMount: "always", queryFn: () => api("GET", "/api/agents") });
  const [editing, setEditing] = useState<Named | null>(null);
  const v: any = q.data;
  if (q.isError) return <div className="banner bad">{(q.error as Error).message}</div>;
  if (!v) return <p className="dim">Reading your agents…</p>;
  const list: any[] = v.agents;
  return (
    <section id="named-agents">
      <div className="row"><h2>Your agents</h2><span className="grow"></span>
        {editing ? null : <button id="ag-new" type="button" className="primary" onClick={() => setEditing({ ...BLANK, kind: programs.find((p) => p.default)?.kind ?? "claude" })}>New agent</button>}</div>
      <p className="dim small">A named agent is an agent program with its model, thinking, starting mode and standing instructions chosen once. Each is a file in <span className="mono">{local(v.folder)}</span>, which you can also edit by hand or copy to another machine; every change made here is in the record. A named agent never widens your rules: what it may do is still decided by them.</p>
      {editing ? <Editor start={editing} kinds={v.kinds} programs={programs} onDone={() => setEditing(null)} /> : null}
      {list.length ? <div className="ag-grid">{list.map((a) => editing?.id === a.id ? null
        : <NamedCard key={a.id} a={a} kinds={v.kinds} programs={programs} onEdit={() => setEditing({ ...BLANK, ...a })} />)}</div>
        : editing ? null : <div className="empty-note">No named agents yet. Make one for each way you like to work: a careful reviewer, a quick fixer, a writer that plans first.</div>}
    </section>
  );
}

// ------------------------------------------------------------------ agent programs

function signInChip(p: any) {
  if (!p.found) return <span className="chip bad">Not installed</span>;
  const s = p.sign_in ?? {};
  if (s.known) return s.signed_in ? <span className="chip ok">Signed in</span> : <span className="chip bad">Not signed in</span>;
  if (p.sign_in_file_there === true) return <span className="chip" title="The program cannot be asked; its sign-in file is there. A turn says if the sign-in no longer works.">Sign-in file there</span>;
  if (p.sign_in_file_there === false) return <span className="chip bad">Not signed in</span>;
  return <span className="chip">Sign-in not known</span>;
}

function ProgramCard({ p }: { p: any }) {
  const s = p.sign_in ?? {};
  const needsSignIn = p.found && ((s.known && !s.signed_in) || (!s.known && p.sign_in_file_there === false));
  const used = [p.default ? "the default for every project" : "", p.projects?.length ? `used by ${p.projects.join(", ")}` : ""].filter(Boolean).join("; ");
  return (
    <div className={`ag-card ${p.found && !needsSignIn ? "" : "warn"}`} data-program={p.kind}>
      <div className="row"><b className="ag-title">{p.name}</b><span className="grow"></span>{signInChip(p)}</div>
      <p className="dim small">{p.found ? `${p.version ?? p.version_error ?? ""}${used ? ` · ${used}` : ""}` : "Not found on this machine's PATH."}</p>
      {!p.found ? <div className="ag-steps"><div className="small">Install it:</div>{p.install.map((x: string) => (/^(curl|npm|or:)/.test(x) ? <Copy key={x} text={x.replace(/^or: /, "")} />
        : <p key={x} className="small">{x.split(/(https:\/\/\S+)/).map((part, i) => (i % 2 ? <a key={i} href={part} target="_blank" rel="noreferrer">{part}</a> : part))}</p>))}</div> : null}
      {needsSignIn && p.sign_in_command ? <div className="ag-steps"><div className="small">Sign in: run this in a terminal on this machine, then check again.</div><Copy text={p.sign_in_command} /></div> : null}
      {p.found && s.known && s.signed_in && (s.method || s.until) ? <p className="dim small">{[s.method && `Signed in with ${s.method}`, s.until && `until ${new Date(s.until).toLocaleDateString()}`].filter(Boolean).join(", ")}</p> : null}
      {s.why ? <p className="dim small">{s.why}</p> : null}
      <details className="ag-more"><summary className="small">Details</summary>
        <ul className="small">
          {p.program ? <li>Program: <span className="mono">{local(p.program)}</span></li> : null}
          {p.sign_in_file ? <li>Its sign-in: <span className="mono">{p.sign_in_file}</span>. Workroom never opens it.</li> : null}
          {p.found && p.sign_in_command && !needsSignIn ? <li>Sign in again: <Copy text={p.sign_in_command} /></li> : null}
          <li>Work counts against {p.account}.</li>
          {p.network?.length ? <li>Reaches: {p.network.map((x: string) => x.replace(/:443$/, "")).join(", ")}</li> : null}
          {p.models?.length ? <li>Models it offered: {p.models.map((m: any) => m.name).join(", ")}</li> : null}
          {p.docs ? <li><a href={p.docs} target="_blank" rel="noreferrer">The maker's page</a></li> : null}
        </ul>
      </details>
    </div>
  );
}

export function AgentsView() {
  const q = useQuery({ queryKey: ["agent-programs"], refetchOnMount: "always", queryFn: () => api("GET", "/api/agent-programs") });
  const programs: any[] = (q.data as any)?.agents ?? [];
  return (
    <>
      <div className="view-head"><div><h1>Agents</h1><p className="dim">The agents you have named, and the agent programs on this machine with their sign-in.</p></div></div>
      <NamedAgents programs={programs} />
      <section id="agent-programs">
        <div className="row"><h2>Agent programs</h2><span className="grow"></span>
          <button id="ag-check" type="button" disabled={q.isFetching} onClick={() => void q.refetch()}>{q.isFetching ? "Checking…" : "Check again"}</button></div>
        <p className="dim small">Each program signs in to your own account, in a terminal, with its own command; Workroom never sees or keeps a sign-in. Programs that can say whether they are signed in are asked; for the others, Workroom only looks whether the sign-in file is there.</p>
        {q.isError ? <div className="banner bad">{(q.error as Error).message}</div>
          : !q.data ? <p className="dim">Asking each program for its version and sign-in…</p>
          : <div className="ag-grid">{programs.map((p) => <ProgramCard key={p.kind} p={p} />)}</div>}
      </section>
    </>
  );
}
