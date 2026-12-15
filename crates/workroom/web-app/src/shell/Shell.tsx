// The page's shell: the top bar, the left column, a phone's tab bar and More sheet, the toast, and which view shows.
// Each part fills an element the page already has (index.html keeps their places in the frame and its dialogs), so the
// page's styles and checks read them as before. Every view and dialog of the page is drawn from here.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { reloadSoon, useAppState } from "../lib/appState";
import { Icon } from "../lib/icons";
import { go, useRoute, VIEWS, type View } from "../lib/route";
import { stageOf, when } from "../lib/words";
import { live, type LiveStatus } from "../live";
import { StatePill, TaskView, type Tab } from "../task/TaskView";
import { useNoticeWaiting } from "./notify";
import { checkRecord, recordSoon, useVerified } from "./record";
import { Toast } from "./toast";
import { Cockpit, NeedsView, TasksView } from "../views/Cockpit";
import { AgentsView } from "../views/Agents";
import { DecisionsView } from "../views/Decisions";
import { RecordView, SandboxFacts, SandboxView } from "../views/Record";
import { AddProjectDialog, openProjectDialog, ProjectCheckDialog } from "../views/AddProject";
import { ConsentBanner, ConsentDialog } from "../views/Consent";
import { CHAT, newTask, NewTask } from "../views/NewTask";
import { placeName } from "../lib/chats";
import { openSettings, ProjectSettingsDialog, SettingsDialog } from "../views/Settings";
import { openSetup, Setup } from "../views/Setup";

type Task = any; // eslint-disable-line @typescript-eslint/no-explicit-any
const STAGE_DOT: Record<string, string> = { asks: "warn", failed: "bad", yours: "warn", running: "info", reviewed: "ok", finished: "", new: "", other: "", chat: "" };
const byId = (id: string) => document.getElementById(id);

// The page says when it has read Workroom's state the first time; until then no view is chosen.
let ready = false;
const readyFns = new Set<() => void>();
export function markReady() { ready = true; for (const fn of readyFns) fn(); }
const useReady = () => useSyncExternalStore((fn) => { readyFns.add(fn); return () => readyFns.delete(fn); }, () => ready);

// A tab asked for along with a task (a Needs-you card opens a task on its Changes tab).
let want: { tab: Tab; n: number } | undefined;
let wantN = 0;
export function openTask(id: number, tab?: Tab) {
  if (tab) want = { tab, n: ++wantN };
  go(`task-${id}`);
}

export function Shell() {
  const st = useAppState();
  const route = useRoute();
  const isReady = useReady();
  const [more, setMore] = useState(0);
  const els = useMemo(() => ({ top: byId("top"), side: byId("side"), tabbar: byId("tabbar"), more: byId("more"), toast: byId("toast"), task: byId("task"),
    cockpit: byId("view-cockpit"), needs: byId("view-needs"), tasks: byId("view-tasks"),
    decisions: byId("view-decisions"), agents: byId("view-agents"), record: byId("view-record"), sandbox: byId("view-sandbox"), main: byId("main"),
    taskDialog: byId("task-dialog"), projectDialog: byId("project-dialog"), projectCheck: byId("project-check"), consent: byId("consent"),
    consentBanner: byId("consent-banner"), settings: byId("settings"), projectSettings: byId("project-settings"), setup: byId("setup") }), []);
  const projectName = (id: number) => placeName(st, id);
  const openId = route.view === "task" ? route.task : null;
  useNoticeWaiting(st, openId);

  // The record is checked again a few seconds after a step that writes to it.
  useEffect(() => live.listen({ event: (e) => { if (["state", "ask", "answer", "check"].includes(e.kind)) recordSoon(); } }), []);

  // One view at a time beside the left column: the address says which. A task fills the main column.
  useLayoutEffect(() => {
    if (!isReady) return;
    for (const v of VIEWS) byId(`view-${v}`)?.toggleAttribute("hidden", v !== route.view);
    if (els.task) els.task.hidden = route.view !== "task";
    els.main?.classList.toggle("full", route.view === "task");
    if (els.more) els.more.hidden = true;
    if (route.view === "task") reloadSoon();
  }, [isReady, route, els]);

  // Escape closes the open dialogs, but not "Before you start" or the setup steps, which are closed by their buttons.
  useEffect(() => {
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      for (const o of document.querySelectorAll<HTMLElement>(".overlay:not([hidden])")) if (o.id !== "consent" && o.id !== "setup") o.hidden = true;
    };
    document.addEventListener("keydown", esc);
    return () => document.removeEventListener("keydown", esc);
  }, []);

  // Ctrl K (Cmd K) goes to the jump box from anywhere.
  useEffect(() => {
    const keys = (e: KeyboardEvent) => { if (e.key === "k" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); byId("jump")?.focus(); } };
    document.addEventListener("keydown", keys);
    return () => document.removeEventListener("keydown", keys);
  }, []);

  const openMore = () => { setMore((n) => n + 1); if (els.more) els.more.hidden = false; };
  const taskWant = want && route.view === "task" ? want : undefined;
  return (
    <>
      {els.top && createPortal(<Top st={st} projectName={projectName} />, els.top)}
      {els.side && createPortal(<Side st={st} view={route.view} openId={openId} />, els.side)}
      {els.tabbar && createPortal(<TabBar st={st} view={route.view} onMore={openMore} />, els.tabbar)}
      {els.more && createPortal(<More key={more} el={els.more} st={st} projectName={projectName} />, els.more)}
      {els.toast && createPortal(<Toast el={els.toast} />, els.toast)}
      {els.cockpit && createPortal(<Cockpit el={els.cockpit} />, els.cockpit)}
      {els.needs && createPortal(<NeedsView />, els.needs)}
      {els.tasks && createPortal(<TasksView />, els.tasks)}
      {/* These read afresh each time they are opened, so each opening draws them anew. */}
      {els.decisions && isReady && route.view === "decisions" && createPortal(<DecisionsView key={route.n} />, els.decisions)}
      {els.agents && isReady && route.view === "agents" && createPortal(<AgentsView key={route.n} />, els.agents)}
      {els.record && isReady && route.view === "record" && createPortal(<RecordView key={route.n} />, els.record)}
      {els.sandbox && isReady && route.view === "sandbox" && createPortal(<SandboxView />, els.sandbox)}
      {els.task && isReady && route.view === "task" && route.task !== null && createPortal(<TaskView key={route.task} id={route.task} frame={els.task} want={taskWant} />, els.task)}
      {els.consentBanner && createPortal(<ConsentBanner el={els.consentBanner} />, els.consentBanner)}
      {els.taskDialog && createPortal(<NewTask el={els.taskDialog} />, els.taskDialog)}
      {els.projectDialog && createPortal(<AddProjectDialog />, els.projectDialog)}
      {els.projectCheck && createPortal(<ProjectCheckDialog />, els.projectCheck)}
      {els.settings && createPortal(<SettingsDialog openSetup={() => openSetup()} />, els.settings)}
      {els.projectSettings && createPortal(<ProjectSettingsDialog />, els.projectSettings)}
      {els.consent && createPortal(<ConsentDialog />, els.consent)}
      {els.setup && createPortal(<Setup />, els.setup)}
    </>
  );
}

// ------------------------------------------------------------------ the top bar

function Top({ st, projectName }: { st: any; projectName: (id: number) => string }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  return (
    <>
      <div className="brand"><span className="logo"><Icon name="logo" /></span>Workroom</div>
      <Jump st={st} projectName={projectName} />
      <span className="grow"></span>
      <WallButton st={st} />
      <RecordButton />
      <LiveChip />
    </>
  );
}

// The small window under a button of the top bar, put under that button when it opens.
function usePlaced(id: string) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const pop = ref.current;
    if (!pop) return;
    const place = (e: Event) => {
      if ((e as ToggleEvent).newState !== "open") return;
      const r = document.querySelector(`[popovertarget="${id}"]`)!.getBoundingClientRect();
      pop.style.top = `${Math.round(r.bottom + 6)}px`;
      pop.style.left = `${Math.round(Math.max(8, Math.min(r.left, innerWidth - pop.offsetWidth - 8)))}px`;
    };
    pop.addEventListener("toggle", place);
    return () => pop.removeEventListener("toggle", place);
  }, [id]);
  return ref;
}

// Where agents run, in a few words, with the detail in its popover.
export function wallWords(st: any) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const a = st?.agent, net = a?.network ?? [];
  const fenced = !!a?.sandbox && a.sandbox !== "not fenced";
  return { fenced, words: !a ? "Sandbox" : `${fenced ? "Sandboxed" : "Not sandboxed"}, ${net.length ? `reaches ${net.length} place${net.length === 1 ? "" : "s"}` : "no network"}` };
}
function WallButton({ st }: { st: any }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const pop = usePlaced("wall-pop");
  const { fenced, words } = wallWords(st);
  return (
    <>
      <button id="agent-line" className={`chip ${!st || fenced ? "" : "bad"}`} type="button" popoverTarget="wall-pop" aria-haspopup="dialog">{st ? <Icon name="shield" /> : null}{words}</button>
      <div id="wall-pop" className="pop" popover="auto" aria-label="Where agents run" ref={pop}>
        <h4>Where agents run</h4>
        {st ? <SandboxFacts /> : null}
        <div className="row spaced"><button type="button" onClick={() => { pop.current?.hidePopover(); go("sandbox"); }}>Open the Sandbox page</button></div>
      </div>
    </>
  );
}

export function recordWords(q: ReturnType<typeof useVerified>) {
  if (q.isError) return { ok: false, words: "Record cannot be read" };
  if (!q.data) return { ok: null, words: "Record" };
  return { ok: q.data.ok, words: q.data.ok ? "Record verified" : "Record does not check out" };
}
function RecordButton() {
  const pop = usePlaced("record-pop");
  const q = useVerified();
  const v = q.data;
  const { ok, words } = recordWords(q);
  return (
    <>
      <button id="record-pill" className={`chip ${ok === null ? "" : ok ? "ok" : "bad"}`} type="button" popoverTarget="record-pop" aria-haspopup="dialog">{ok === null ? null : <Icon name={ok ? "yes" : "no"} />}{words}</button>
      <div id="record-pop" className="pop" popover="auto" aria-label="The record" ref={pop}>
        <h4>The record of every step</h4>
        <p className="small">{q.isError ? `It cannot be read: ${(q.error as Error).message}` : !v ? "Not checked yet."
          : v.ok ? `${v.entries} entries, each chained to the one before${v.anchored ? `, all ${v.anchored} matched against the second copy` : ""}. It checks out.`
          : `It does NOT check out: ${(v.problems ?? []).map((p) => p.problem).join("; ")}`}</p>
        {v?.checked_ts ? <p className="dim small">{`Last checked ${when(v.checked_ts)}.`}</p> : null}
        <div className="row">
          <button type="button" className="rec-check" onClick={() => void checkRecord(true)}>Check it all again</button>
          <button type="button" className="primary rec-open" onClick={() => { pop.current?.hidePopover(); go("record"); }}>Open the record</button>
        </div>
      </div>
    </>
  );
}

function LiveChip() {
  const [s, setS] = useState<LiveStatus>("offline");
  useEffect(() => live.listen({ status: (x) => { if (x !== "connecting") setS(x); } }), []);
  return <span id="live" className={`chip ${s === "live" ? "on" : "off"}`} title="The live connection to Workroom">{s}</span>;
}

// Jump: a command menu under the box. Typing narrows a list of tasks (by number, title or project) and of things to
// do or go to; the arrow keys move in it, Enter takes the marked one, Escape closes it. With nothing typed it shows
// the open tasks, newest first, and every command.
type Cmd = [icon: string, words: string, help: string, run: () => void, when?: () => boolean];
function commands(st: any): Cmd[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  return [
    ["plus", "New task", "A prompt and a project", () => newTask(), () => !!st?.projects?.length],
    ["chat", "New quick chat", "Ask an agent anything, with no project", () => newTask(CHAT)],
    ["plus", "Add a project", "A folder agents work in", () => openProjectDialog()],
    ["grid", "Cockpit", "What runs, what waits, what just happened", () => go("cockpit")],
    ["inbox", "Needs you", "Every agent that waits on you", () => go("needs")],
    ["check", "Tasks", "Every task, and the projects' check commands", () => go("tasks")],
    ["people", "Agents", "Your named agents, and each agent program's sign-in", () => go("agents")],
    ["compass", "Decisions", "What agents decided, one-way ones first", () => go("decisions")],
    ["link", "Record", "Every step, and whether it checks out", () => go("record")],
    ["shield", "Sandbox", "Where agents run and what they reach", () => go("sandbox")],
    ["gear", "Settings", "Rules, network, agent, this browser", () => void openSettings()],
    ["gear", "Run setup again", "The first-run steps", () => openSetup()],
  ];
}
type Item = { task?: Task; cmd?: Cmd };
function jumpResults(st: any, raw: string, projectName: (id: number) => string): Item[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  const q = raw.trim().toLowerCase();
  const n = Number(/^t?(\d+)$/.exec(q)?.[1]);
  const all: Task[] = st?.tasks ?? [];
  const tasks = (q ? all.filter((t) => t.id === n || `t${t.id} ${t.title} ${projectName(t.project_id)}`.toLowerCase().includes(q)) : all.filter((t) => !["merged", "discarded"].includes(t.state)))
    .sort((a, b) => Number(b.id === n) - Number(a.id === n) || Number(a.state === "merged") - Number(b.state === "merged") || b.id - a.id).slice(0, q ? 8 : 6);
  const cmds = commands(st).filter(([, words, help, , when]) => (when?.() ?? true) && (!q || `${words} ${help}`.toLowerCase().includes(q)));
  return [...tasks.map((t) => ({ task: t })), ...cmds.map((c) => ({ cmd: c }))];
}
function Jump({ st, projectName }: { st: any; projectName: (id: number) => string }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const items = useMemo(() => jumpResults(st, text, projectName), [st, text]); // eslint-disable-line react-hooks/exhaustive-deps
  const on = Math.max(0, Math.min(at, items.length - 1));
  useLayoutEffect(() => { if (open) menu.current?.querySelector(`#jump-${on}`)?.scrollIntoView({ block: "nearest" }); }, [open, on]);
  const run = (i: number) => {
    const it = items[i];
    if (!it) return;
    setOpen(false); setText(""); setAt(0); input.current?.blur();
    if (it.task) go(`task-${it.task.id}`); else it.cmd![3]();
  };
  const keys = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) return setOpen(true);
      const n = items.length; if (!n) return;
      setAt((on + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
    } else if (e.key === "Enter") { e.preventDefault(); run(on); }
    else if (e.key === "Escape") { e.stopPropagation(); if (text) { setText(""); setAt(0); } else { setOpen(false); input.current?.blur(); } }
  };
  const row = (it: Item, i: number) => {
    const attrs = { id: `jump-${i}`, key: `jump-${i}`, role: "option", className: `jump-item ${i === on ? "on" : ""}`, "aria-selected": i === on,
      onMouseDown: (e: React.MouseEvent) => e.preventDefault(), onMouseMove: () => { if (at !== i) setAt(i); }, onClick: () => run(i) };
    if (it.task) { const t = it.task; return <div {...attrs} data-task={t.id}><span className="k"><Icon name="inbox" /></span><span className="jt"><b>{t.title}</b><span className="dim">{projectName(t.project_id)}</span></span><StatePill task={t} /></div>; }
    const [ic, words, help] = it.cmd!;
    return <div {...attrs} data-command={words}><span className="k"><Icon name={ic} /></span><span className="jt"><b>{words}</b><span className="dim">{help}</span></span></div>;
  };
  const tasks = items.filter((x) => x.task), cmds = items.filter((x) => x.cmd);
  return (
    <div className="jump-wrap">
      <label className="jump"><Icon name="search" />
        <input id="jump" ref={input} type="search" placeholder="Jump to a task or a command" autoComplete="off" spellCheck={false} aria-label="Jump to a task or a command"
          role="combobox" aria-expanded={open} aria-controls="jump-menu" aria-autocomplete="list" aria-activedescendant={open && items.length ? `jump-${on}` : undefined}
          value={text} onFocus={() => setOpen(true)} onInput={() => { setAt(0); setOpen(true); }} onBlur={() => setOpen(false)} onChange={(e) => { setText(e.target.value); setAt(0); setOpen(true); }} onKeyDown={keys} />
        <kbd>Ctrl K</kbd></label>
      <div id="jump-menu" ref={menu} className="jump-menu" role="listbox" aria-label="Tasks and commands" hidden={!open}>
        {!open ? null : items.length ? <>
          {tasks.length ? <div className="jump-sec">{text.trim() ? "Tasks" : "Open tasks"}</div> : null}
          {tasks.map((it) => row(it, items.indexOf(it)))}
          {cmds.length ? <div className="jump-sec">Go to or do</div> : null}
          {cmds.map((it) => row(it, items.indexOf(it)))}
        </> : <div className="jump-none">{`No task or command matches "${text.trim()}".`}</div>}
      </div>
    </div>
  );
}

// ------------------------------------------------------------------ the left column and a phone's tab bar

function needsOf(st: any): number { // eslint-disable-line @typescript-eslint/no-explicit-any
  return (st?.tasks ?? []).filter((t: Task) => ["asks", "failed", "yours", "reviewed"].includes(stageOf(t))).length;
}
function NavItem({ view, now, icon, words, children }: { view: View; now: View; icon: string; words: string; children?: React.ReactNode }) {
  return <button className={`nav-item ${view === now ? "on" : ""}`} data-view={view} type="button" onClick={() => go(view)}><Icon name={icon} />{words}{children}</button>;
}
function TaskLink({ t, openId }: { t: Task; openId: number | null }) {
  return (
    <button className={`tnav ${t.id === openId ? "open" : ""}`} type="button" data-task={t.id} onClick={() => go(`task-${t.id}`)}>
      <span className={`dot ${STAGE_DOT[stageOf(t)]}`}></span><span className="t">{t.title}</span>
    </button>
  );
}
// The left column: where to go, and every task under its project, with a dot for where it stands.
function Side({ st, view, openId }: { st: any; view: View; openId: number | null }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const needs = needsOf(st);
  const projects: any[] = st?.projects ?? []; // eslint-disable-line @typescript-eslint/no-explicit-any
  const tasks: Task[] = st?.tasks ?? [];
  return (
    <>
      <button id="task-new" className="primary wide" type="button" onClick={() => newTask()}><Icon name="plus" />New task</button>
      <div className="nav">
        <NavItem view="cockpit" now={view} icon="grid" words="Cockpit" />
        <NavItem view="needs" now={view} icon="inbox" words="Needs you"><span id="needs-count" className="count warn" hidden={!needs}>{String(needs)}</span></NavItem>
        <NavItem view="tasks" now={view} icon="check" words="Tasks"><span id="tasks-count" className="count">{st ? String(tasks.length) : ""}</span></NavItem>
        <NavItem view="agents" now={view} icon="people" words="Agents" />
        <NavItem view="decisions" now={view} icon="compass" words="Decisions" />
        <NavItem view="record" now={view} icon="link" words="Record" />
        <NavItem view="sandbox" now={view} icon="shield" words="Sandbox" />
        <button id="settings-open" className="nav-item" type="button" title="The settings file: see and change it" onClick={() => void openSettings()}><Icon name="gear" />Settings</button>
      </div>
      <QuickChats tasks={tasks} openId={openId} />
      <h3>Tasks by project</h3>
      <div id="projects">
        {!st ? null : projects.length ? projects.map((p) => (
          <div className="project" data-project={p.id} key={p.id}>
            <div className="pname" title={p.path}><Icon name="branch" /><span>{p.name}</span>
              <button className="add" type="button" title={`New task in ${p.name}`} aria-label={`New task in ${p.name}`} onClick={() => newTask(p.id)}>+</button></div>
            {tasks.filter((t) => t.project_id === p.id && t.state !== "merged").map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
            {tasks.filter((t) => t.project_id === p.id && t.state === "merged").slice(0, 3).map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
          </div>
        )) : <div className="empty-note">No project yet.</div>}
      </div>
      <button id="project-new" className="nav-item quiet-item" type="button" onClick={() => openProjectDialog()}><Icon name="plus" />Add project</button>
    </>
  );
}
// Quick chats: the newest few, under a head whose + starts one.
function QuickChats({ tasks, openId }: { tasks: Task[]; openId: number | null }) {
  const chats = tasks.filter((t) => t.chat).slice(0, 8);
  return (
    <div id="chats" className="project">
      <div className="pname"><Icon name="chat" /><span>Quick chats</span>
        <button id="chat-new" className="add" type="button" title="New quick chat, with no project" aria-label="New quick chat" onClick={() => newTask(CHAT)}>+</button></div>
      {chats.map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
    </div>
  );
}
function TabBar({ st, view, onMore }: { st: any; view: View; onMore: () => void }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const needs = needsOf(st);
  const tab = (v: View, icon: string, words: string, extra?: React.ReactNode) =>
    <button className={v === view ? "on" : ""} data-view={v} type="button" onClick={() => go(v)}><Icon name={icon} />{words}{extra}</button>;
  return (
    <>
      {tab("needs", "inbox", "Needs you", <span id="tab-needs-n" className="count warn" hidden={!needs}>{String(needs)}</span>)}
      {tab("cockpit", "grid", "Cockpit")}
      <button id="tab-new" className="tab-new" type="button" onClick={() => newTask()}><Icon name="plus" />New task</button>
      {tab("tasks", "check", "Tasks")}
      <button id="tab-more" className={["agents", "decisions", "record", "sandbox"].includes(view) ? "on" : ""} type="button" aria-haspopup="dialog" onClick={onMore}><Icon name="more" />More</button>
    </>
  );
}

// On a phone, what the tab bar has no room for is under More: finding a task, the record, the sandbox, settings. Each
// opening draws it afresh (an empty search, the open tasks).
function More({ el, st, projectName }: { el: HTMLElement; st: any; projectName: (id: number) => string }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const [find, setFind] = useState("");
  const record = recordWords(useVerified()).words;
  const close = () => (el.hidden = true);
  useEffect(() => {
    const backdrop = (e: MouseEvent) => { if (e.target === el) close(); };
    el.addEventListener("click", backdrop);
    return () => el.removeEventListener("click", backdrop);
  }, [el]); // eslint-disable-line react-hooks/exhaustive-deps
  const q = find.trim().toLowerCase();
  const n = Number(/^t?(\d+)$/.exec(q)?.[1]);
  const tasks: Task[] = st?.tasks ?? [];
  const hits = q ? tasks.filter((t) => t.id === n || `t${t.id} ${t.title} ${projectName(t.project_id)}`.toLowerCase().includes(q)) : tasks.filter((t) => t.state !== "merged").slice(0, 5);
  const to = (v: View) => { close(); go(v); };
  return (
    <div className="panel" role="dialog" aria-modal="true" aria-labelledby="more-title">
      <div className="row"><h2 id="more-title">More</h2><span className="grow"></span><button id="more-close" className="link" type="button" onClick={close}>Close</button></div>
      <input id="more-find" type="search" placeholder="Find a task by its words" autoComplete="off" spellCheck={false} aria-label="Find a task" value={find} onChange={(e) => setFind(e.target.value)} />
      <div id="more-found" className="more-found">
        {hits.length ? hits.slice(0, 8).map((t) => (
          <button key={t.id} className="mini" type="button" data-task={t.id} onClick={() => { close(); go(`task-${t.id}`); }}>
            <span className={`dot ${STAGE_DOT[stageOf(t)]}`}></span><span className="t">{t.title}</span><span className="dim small">{projectName(t.project_id)}</span>
          </button>
        )) : <div className="empty-note">{q ? `No task matches "${find.trim()}".` : "No open tasks."}</div>}
      </div>
      <div className="more-list">
        <button data-view="agents" type="button" onClick={() => to("agents")}><Icon name="people" /><span className="grow">Agents</span></button>
        <button data-view="decisions" type="button" onClick={() => to("decisions")}><Icon name="compass" /><span className="grow">Decisions</span></button>
        <button data-view="record" type="button" onClick={() => to("record")}><Icon name="link" /><span className="grow">Record</span><span id="more-record" className="dim small">{record}</span></button>
        <button data-view="sandbox" type="button" onClick={() => to("sandbox")}><Icon name="shield" /><span className="grow">Sandbox</span><span id="more-wall" className="dim small">{wallWords(st).words}</span></button>
        <button id="more-settings" type="button" onClick={() => { close(); void openSettings(); }}><Icon name="gear" /><span className="grow">Settings</span></button>
        <button id="more-project" type="button" onClick={() => { close(); openProjectDialog(); }}><Icon name="plus" /><span className="grow">Add project</span></button>
      </div>
    </div>
  );
}
