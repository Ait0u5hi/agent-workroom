// The first run on the page, in steps: what Workroom is, the machine's checks, the accounts agents run as, the person's rules, the network an agent
// may reach, "Before you start", a first project and a first task. Each step uses what the rest of the page uses (the
// same endpoints, the same settings file, the same record), so skipping it loses nothing.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { Fragment, useEffect, useState, useSyncExternalStore } from "react";
import { act, api } from "../lib/api";
import { loadState, useAppState } from "../lib/appState";
import { acceptConsent, getConsent, loadConsent, showConsent, useConsent } from "../lib/consent";
import { Icon } from "../lib/icons";
import { hide, show } from "../lib/overlay";
import { FolderGit2, ShieldCheck } from "lucide-react";
import { Choose, type Option } from "../lib/Choose";
import { go } from "../lib/route";
import type { Check } from "../lib/queries";
import { CHOICE_WORDS, RULE_WORDS } from "../lib/settingWords";
import { carry, toast } from "../shell/toast";
import { ChecksTable, Picker } from "./AddProject";
import { ConsentBody } from "./Consent";
import { AgentModel, agentModelBody, editsOptions } from "./NewTask";
import { defaultOf, reachLines } from "./Settings";
import { AccountsStep } from "./SetupAccounts";

const STEPS: [string, string][] = [["welcome", "Welcome"], ["checks", "Check this machine"], ["accounts", "Your accounts"], ["rules", "Your rules"], ["network", "Network allow-list"], ["consent", "Before you start"], ["project", "First project"], ["task", "First task"]];
const IDEAS: [string, string, string][] = [
  ["Explain this project", "Read-only: a good first run, with no edits to approve.", "Explain how this project is laid out and how its main parts fit together, with file paths. Do not change any file."],
  ["Find one thing that fails", "Runs the project's own checks, then proposes a fix and asks first.", "Find the command this project uses to check itself, run it, and if something fails, propose the smallest fix."],
  ["Improve the README", "A small change, and an easy first review.", "Read the README and add one short section a new reader is missing. Keep the change small."],
];

export const setupDone = () => { try { return localStorage.getItem("workroom.setup") === "done"; } catch { return false; } };
// Which step shows, and a count of the times a step was gone to, so going to the same one again reads it afresh.
let at = { i: 0, n: 0 };
const fns = new Set<() => void>();
function stepTo(i: number) { at = { i, n: at.n + 1 }; for (const fn of fns) fn(); }
const useStep = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => at);
export function openSetup(i = 0) { hide("settings"); hide("consent"); show("setup"); stepTo(i); }
function closeSetup() {
  hide("setup");
  try { localStorage.setItem("workroom.setup", "done"); } catch { /* private mode */ }
}

type Settings = any;
type StepProps = { v: Settings; setV: (v: Settings) => void };

function Checks() {
  const [d, setD] = useState<any>(null);
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const run = async () => { setD(null); setD(await api("GET", "/api/doctor").catch((e) => ({ error: e.message }))); };
  useEffect(() => { void run(); }, []);
  const mark: Record<Check["status"], [string, string]> = { pass: ["✓", "ok"], warn: ["!", "warn"], fail: ["✕", "bad"] };
  return (
    <div id="su-checks" className="box su-checks">
      {!d ? <div className="dim">Checking…</div> : d.error ? <div className="banner bad">{d.error}</div> : <>
        {d.checks.map((c: Check) => {
          const [sign, cls] = mark[c.status] ?? ["?", ""];
          return (
            <div className="su-check" data-check={c.name} key={c.name}><span className={`sign ${cls}`}>{sign}</span>
              <div className="grow"><div><b>{c.name}</b></div><div className="dim small">{c.words}</div>{c.fix ? <pre className="pc-fix" hidden={!open[c.name]}>{c.fix.join("\n")}</pre> : null}</div>
              {c.fix ? <button type="button" onClick={() => setOpen((o) => ({ ...o, [c.name]: !o[c.name] }))}>How to fix</button> : null}</div>
          );
        })}
        <div className="row spaced"><span className={`pill ${d.ok ? "ok" : "bad"}`}>{d.ok ? "nothing blocks agents" : "something blocks agents: see the fixes"}</span>
          <button type="button" onClick={() => void run()}>Check again</button></div>
      </>}
    </div>
  );
}

function Rules({ v, setV }: StepProps) {
  const rows = v.settings.filter((r: any) => r.key.startsWith("rules.") && r.choices);
  const save = async (r: any, value: string, def: string) => {
    // The default chosen again takes the rule out of the file, as it was.
    const body = value === def && r.file_value === null ? null : value === def ? { key: r.key, unset: true } : { key: r.key, value };
    if (!body) return;
    const next = await act(() => api("POST", "/api/settings", body));
    if (next) setV(next);
  };
  return (
    <div id="su-rules" className="box su-rules">
      {rows.map((r: any) => {
        const [title, means] = RULE_WORDS[r.key] ?? [r.key, {} as Record<string, string>];
        const def = defaultOf(r) ?? r.value;
        const value = r.file_value ?? def;
        const options = r.choices.map((c: string): Option => [c, `${CHOICE_WORDS[c] ?? c}${c === def ? " (default)" : ""}`, `${title} ${means[c] ?? ""}`]);
        return (
          <div className="su-rule" data-key={r.key} key={r.key}>
            <div className="grow"><b>{title}</b><div><span className="dim small">{means[value] ?? ""}</span></div>
              {["environment", "flag"].includes(r.by) && r.file_value !== null ? <div className="small warn-text">{`${r.variable ?? "a flag"} wins over the file here.`}</div> : null}</div>
            <Choose name="su-rule" variant="field" label={title} options={options} value={value} onChange={(x) => void save(r, x, def)} />
          </div>
        );
      })}
      {v.said ? <div className="banner info spaced" id="su-rules-said">Saved. Agents use a rule at once. "Before you start", a step further on, shows it.</div> : null}
      <div className="dim small spaced">A question an agent asks you is always yours to answer.</div>
    </div>
  );
}

function Network({ v, setV }: StepProps) {
  const st = useAppState();
  const [text, setText] = useState("");
  const r = v.settings.find((x: any) => x.key === "agent.egress");
  if (!r) return <div id="su-network" className="box stack"><div className="dim">This setting is not on this version.</div></div>;
  // Nothing set: the agent kind's own list, which is the one in force.
  const list: string[] = (r.file_value ?? r.value ?? (st?.agent?.network ?? []).join(",")).split(",").map((x: string) => x.trim()).filter(Boolean);
  const save = async (next: string[]) => {
    const saved = await act(() => api("POST", "/api/settings", { key: "agent.egress", value: next.join(",") }));
    if (saved) setV(saved);
  };
  // As Settings' list does: a port is :443 unless one is given, and a place already on the list is not added again.
  const add = () => { const x = text.trim(); if (!x) return; setText(""); const h = /:\d+$/.test(x) ? x : `${x}:443`; if (!list.includes(h)) void save([...list, h]); };
  // What each account reaches now, what new work runs as first: an account on a model server reaches its server
  // whatever this list says.
  const reach = reachLines(st);
  const now: string[] = st?.agent?.network ?? [];
  return (
    <div id="su-network" className="box stack">
      <div className="row su-hosts">{list.length ? list.map((x, i) => (
        <span className="chip host" data-host={x} key={x}>{x}
          <button className="x" type="button" title={`Take ${x} off the list`} aria-label={`Take ${x} off the list`} onClick={() => void save(list.filter((_, j) => j !== i))}>×</button></span>
      )) : <span className="dim">Nothing: agents reach no network at all, not even the model's own service.</span>}</div>
      <div className="row"><input type="text" id="su-egress" className="grow" placeholder="host:port, for example registry.npmjs.org:443" autoComplete="off" spellCheck={false}
        value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") add(); }} />
        <button className="primary" id="su-egress-add" type="button" onClick={add}>Add</button></div>
      <div id="su-reach" className="dim small">{reach.length ? <>{reach.map((l) => <div key={l.word} data-word={l.word}>{l.text}</div>)}
        <div>The list above is for an account with no server of its own. An account on a model server reaches only that server, and one with an API key only the key's place.</div></>
        : `Agents reach now: ${now.length ? now.join(", ") : "nothing"}.`}
        {r.file_value === null ? <div>The list above is the default; adding to it writes it to the file.</div> : null}</div>
      {r.by === "environment" ? <div className="small warn-text">{`${r.variable} is set where Workroom runs, and it wins over the file.`}</div> : null}
      {v.said && r.by !== "environment" ? <div className="banner info">Saved. Agents use it from their next turn. "Before you start", the next step, shows it.</div> : null}
    </div>
  );
}

// A path that wraps after its slashes, not in the middle of a folder's name: a break is offered after each "/".
function pathBreaks(path: string) {
  return path.split("/").map((part, i, all) => <Fragment key={i}>{part}{i < all.length - 1 ? <>/<wbr /></> : null}</Fragment>);
}

function ProjectStep({ n }: { n: number }) {
  const st = useAppState();
  const [path, setPath] = useState("");
  const [checked, setChecked] = useState<any>(null);
  // The folder picked in the list, marked there while it is checked; and the project just added, said as added.
  const [picked, setPicked] = useState("");
  const [added, setAdded] = useState<string | null>(null);
  const have: any[] = st?.projects ?? [];
  const check = async (p = path) => {
    const typed = p.trim();
    if (!typed) { toast("Give a folder's path, or pick one above.", true); return; }
    try { setChecked(await api("POST", "/api/projects/check", { path: typed })); } catch (e) { toast((e as Error).message, true); return; }
    setTimeout(() => document.getElementById("su-project")?.scrollIntoView({ block: "nearest" }));
  };
  const add = async () => {
    const p = await act(() => api("POST", "/api/projects", { path: checked.path, start_tracking: !!checked.track }), checked.track ? "Tracking started, and the project added." : "Project added.");
    if (p) { await loadState().catch(() => {}); setPath(""); setChecked(null); setPicked(""); setAdded(p.name ?? checked.path); }
  };
  return (
    <>
      <Picker id="su-picker" className="picker box" open={n} picked={picked} onPick={(p) => { setPath(p); setPicked(p); setAdded(null); void check(p); }} />
      <label className="field ap-typed" htmlFor="su-path">Or type a folder's path</label>
      <div className="row"><input id="su-path" type="text" className="grow mono" placeholder="/absolute/path/to/a/folder" autoComplete="off" spellCheck={false}
        value={path} onChange={(e) => setPath(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") void check(); }} />
        <button id="su-check" type="button" onClick={() => void check()}>Check this folder</button></div>
      <div id="su-project" className="spaced">
        {checked ? <>
          <div className="pc-path mono">{checked.path}</div><ChecksTable v={checked} />
          <div className="row spaced"><button className="primary" id="su-add" type="button" disabled={!checked.ok || checked.already} onClick={() => void add()}>
            {checked.already ? "Already a project" : checked.track ? "Start tracking and add" : "Add project"}</button></div>
        </> : added ? <div className="banner ok" id="su-added">{`Added ${added}. You can add another or continue.`}</div>
          : have.length ? <div className="banner ok">{`Already added: ${have.map((p) => p.name).join(", ")}. You can add another or continue.`}</div> : null}
      </div>
    </>
  );
}

type TaskForm = { prompt: string; project: string; kind: string; model: string; mode: string };
function TaskStep({ form, setForm }: { form: TaskForm; setForm: (f: TaskForm) => void }) {
  const st = useAppState();
  const projects: any[] = st?.projects ?? [];
  const rule = st?.agent?.rules?.edits ?? "ask";
  const edits = editsOptions(rule);
  const project = projects.some((p) => String(p.id) === form.project) ? form.project : String(projects[0]?.id ?? "");
  const mode = edits.some(([x]) => x === form.mode) ? form.mode : edits[0][0];
  return (
    <>
      <div className="box stack">
        <label className="field">What should the agent do?<textarea id="su-prompt" placeholder="Describe the work" value={form.prompt} onChange={(e) => setForm({ ...form, prompt: e.target.value })} /></label>
        <div className="row chips">
          <Choose id="su-task-project" name="su-task-project" label="Project" icon={FolderGit2} value={project} options={projects.map((p): Option => [String(p.id), p.name, p.path])} onChange={(x) => setForm({ ...form, project: x })} />
          <AgentModel idPrefix="su" st={st} projectId={project} kind={form.kind} model={form.model} onKind={(kind) => setForm({ ...form, kind })} onModel={(model) => setForm({ ...form, model })} />
          <Choose id="su-mode" name="su-mode" label="File edits" icon={ShieldCheck} value={mode} disabled={rule !== "ask"} options={edits} onChange={(x) => setForm({ ...form, mode: x })} />
        </div>
      </div>
      <h4 className="sec spaced">Or start from an idea</h4>
      <div id="su-ideas" className="su-ideas">
        {IDEAS.map(([title, what, prompt]) => <button key={title} className="box su-idea" type="button" onClick={() => setForm({ ...form, prompt })}><b>{title}</b><span className="dim small">{what}</span></button>)}
      </div>
    </>
  );
}

export function Setup() {
  const { i, n } = useStep();
  const st = useAppState();
  const consent = useConsent();
  const [v, setV] = useState<Settings>(null);
  const [agree, setAgree] = useState(false);
  const [form, setForm] = useState<TaskForm>({ prompt: "", project: "", kind: "", model: "", mode: "" });
  const [projectN, setProjectN] = useState(0);
  const [key] = STEPS[i];
  // Each step reads the settings file afresh (and "Before you start", and the project picker's list).
  useEffect(() => {
    if (!n) return;
    api("GET", "/api/settings").then(setV).catch(() => {});
    if (key === "consent") loadConsent(false).catch((e) => toast(e.message, true));
    if (key === "project") setProjectN((x) => x + 1);
  }, [n]); // eslint-disable-line react-hooks/exhaustive-deps

  const next = async () => {
    if (key === "consent" && consent && !consent.accepted) {
      if (!agree) { toast("Tick the box to say you have read it, or skip setup for now.", true); return; }
      if (!(await acceptConsent())) return;
    }
    if (key === "task") {
      const prompt = form.prompt.trim();
      closeSetup();
      if (!prompt || !st?.projects?.length) { go("overview"); return; }
      const rule = st?.agent?.rules?.edits ?? "ask";
      const edits = editsOptions(rule);
      const projectId = String(st.projects.some((p: any) => String(p.id) === form.project) ? form.project : st.projects[0].id);
      const body = { project_id: Number(projectId), title: prompt.split("\n")[0].slice(0, 80), prompt,
        ...agentModelBody(st, projectId, form.kind, form.model), mode: edits.some(([x]) => x === form.mode) ? form.mode : edits[0][0] };
      // "Start the task" starts it: made, then its agent started as what new work runs as (or the agent picked
      // above), as Start the agent does on the task's page. A start that is refused leaves the task made, and says why.
      const t = await act(() => api("POST", "/api/tasks", body), null);
      if (t) {
        await act(() => api("POST", `/api/tasks/${t.id}/start`, {}), "Task created, and the agent is starting in its sandbox.");
        await loadState().catch(() => {});
        carry();
        go(`task-${t.id}`);
      }
      return;
    }
    stepTo(i + 1);
  };
  const nextWords = i === 0 ? "Start setup" : key === "consent" ? (consent && !consent.accepted ? "I agree, continue" : "Continue")
    : key === "task" ? (st?.projects?.length && form.prompt.trim() ? "Start the task" : "Open the Overview") : "Continue";
  const mark = ({ accounts: "agent.default", network: "agent.egress", rules: "rules." } as Record<string, string>)[key];
  const marked = (k: string) => !!mark && (mark.endsWith(".") ? k.startsWith(mark) : k === mark);
  const fileRows = (v?.settings ?? []).filter((r: any) => r.file_value !== null);
  const props = v ? { v, setV } : null;
  return (
    <>
      <div className="su-top"><div className="brand"><span className="logo"><Icon name="logo" /></span>Workroom <span className="dim">· setup</span></div><span id="su-stepno" className="dim small">{`Step ${i + 1} of ${STEPS.length}`}</span></div>
      <div className="su-progress"><div id="su-bar" style={{ width: `${Math.round(((i + 1) / STEPS.length) * 100)}%` }}></div></div>
      <div className="su-body">
        <ol id="su-steps" className="su-steps">
          {STEPS.map(([k, words], j) => <li key={k} className={j < i ? "done" : j === i ? "on" : undefined} data-step={k}><span className="n">{j < i ? "✓" : String(j + 1)}</span>{words}</li>)}
        </ol>
        <div className="su-main">
          <section data-step="welcome" hidden={key !== "welcome"}>
            <h1 className="text-balance">Your agents work, you decide</h1>
            <p className="dim">Setup takes a few minutes. Everything stays on this machine.</p>
            <div className="tiles">
              <div className="tile"><b>Agents work behind a wall</b><span className="dim">Each task runs in a sandbox on a copy of your project. Its only network is a proxy you control.</span></div>
              <div className="tile"><b>You decide</b><span className="dim">Requests, questions and finishing come to you. Your rules say what passes without asking.</span></div>
              <div className="tile"><b>Every step is recorded</b><span className="dim">A hash-chained record you can check at any time.</span></div>
            </div>
            <div className="box su-terminal"><div><b>Prefer the terminal?</b><div className="dim small">The same steps, the same settings file.</div></div><code>$ workroom setup</code></div>
          </section>
          <section data-step="checks" hidden={key !== "checks"}>
            <h1 className="text-balance">Check this machine</h1>
            <p className="dim">Checked just now, and again each time Workroom starts. Nothing is changed.</p>
            {key === "checks" ? <Checks key={n} /> : null}
          </section>
          <section data-step="accounts" hidden={key !== "accounts"}>
            <h1 className="text-balance">What your agents run as</h1>
            <p className="dim">An account is a login you already have (Claude Code, Copilot, Antigravity), an API key, or a model server on this machine, such as llama.cpp's. Pick the one new work runs as when nobody chooses, or add one.</p>
            {key === "accounts" ? <AccountsStep key={n} onSaved={() => void api("GET", "/api/settings").then(setV).catch(() => {})} /> : null}
          </section>
          <section data-step="consent" hidden={key !== "consent"}>
            <h1 className="text-balance">Before you start</h1>
            <p id="su-consent-intro" className="dim">{consent?.text?.intro ?? ""}</p>
            <div id="su-consent-later" className="banner info" hidden={!consent?.covered}>You changed settings in these steps, and agents can do no more now than when you accepted this: what you accepted still holds.</div>
            <div id="su-consent">{key === "consent" && consent ? <>{consent.accepted ? <div className="banner ok">You have accepted this. It is in the record.</div> : null}<ConsentBody t={consent.text} /></> : null}</div>
            <label className="su-agree" hidden={!!consent?.accepted}><input id="su-agree" type="checkbox" checked={agree} onChange={(e) => setAgree(e.target.checked)} /> I understand what agents can reach and do on this machine.</label>
          </section>
          <section data-step="rules" hidden={key !== "rules"}>
            <h1 className="text-balance">Your rules</h1>
            <p className="dim">What an agent may do without asking you. You can change these at any time in Settings; an agent can never change them itself, and every change is written to the record.</p>
            {key === "rules" && props ? <Rules {...props} /> : null}
          </section>
          <section data-step="network" hidden={key !== "network"}>
            <h1 className="text-balance">Network allow-list</h1>
            <p className="dim">The only places an agent may reach, through a proxy run for each session. Anything else is refused.</p>
            {key === "network" && props ? <Network {...props} /> : null}
          </section>
          <section data-step="project" hidden={key !== "project"}>
            <h1 className="text-balance">Your first project</h1>
            <p className="dim">A project is a folder on this machine that agents work in: a program, a book, research, a design, any work that is files. Pick one Workroom found, browse to one, clone one, or start a new one. Workroom checks it first.</p>
            <ProjectStep key={projectN} n={projectN} />
          </section>
          <section data-step="task" hidden={key !== "task"}>
            <h1 className="text-balance">Start your first task</h1>
            <p className="dim">A task is a prompt plus a project. You watch it, answer what it asks, then read the change.</p>
            <TaskStep form={form} setForm={setForm} />
          </section>
          <div className="row su-nav">
            <button id="su-back" type="button" hidden={i === 0} onClick={() => stepTo(Math.max(0, i - 1))}>Back</button>
            <button id="su-next" className="primary" type="button" onClick={() => void next()}>{nextWords}</button>
            <span className="grow"></span>
            <button id="setup-skip" className="link" type="button" onClick={() => { closeSetup(); const c = getConsent(); if (c && !c.accepted) showConsent(); }}>Skip setup and use the page</button>
          </div>
        </div>
        <aside className="box su-file">
          <div className="row"><b id="su-file-name" className="mono small">{v ? (v.file ? pathBreaks(v.file) : "no settings file") : ""}</b><span className="grow"></span><span className="dim small">live</span></div>
          <pre id="su-file" className="mono small">
            {fileRows.length ? fileRows.map((r: any) => <div key={r.key} className={marked(r.key) ? "mark" : undefined}>{`${r.key} = ${r.file_text ?? JSON.stringify(r.file_value)}`}</div>)
              : <div className="dim"># nothing set yet: every setting has its default</div>}
            {mark && !fileRows.some((r: any) => marked(r.key)) ? <div className="mark dim">{`# ${mark.replace(/\.$/, ".*")}: not in the file, the defaults`}</div> : null}
          </pre>
          <p className="dim small">Settings saved here go to this file, the same one <code>workroom setup</code> and <code>workroom config</code> write.</p>
        </aside>
      </div>
    </>
  );
}
