// The page's shell: the frame (#app), the side column, the top bar, a phone's tab bar, the toast strip, and which view
// shows. The frame, side column and top bar are built from the design kit and shadcn/ui (`.kit`); the views, a task and
// the dialogs are still page.css's own parts (`.legacy` islands) and are drawn into the frame here. Every view and
// dialog of the page is drawn from here.
import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type ComponentType, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  Bot, Building2, Check, ChevronsUpDown, Columns3, Gauge, KeyRound, Settings2, Timer, Workflow, Wrench, FolderGit2, FolderPlus, Inbox, LayoutDashboard, ListChecks, Menu, MessageSquare,
  LogOut, Moon, MoreHorizontal, Plus, Megaphone, Search, Settings as SettingsIcon, ShieldCheck, ShieldAlert, ScrollText, Sun, Target, Users, Wand2,
} from "lucide-react";
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarGroupAction, SidebarGroupLabel, SidebarHeader,
  SidebarMenu, SidebarMenuBadge, SidebarMenuButton, SidebarMenuItem, SidebarProvider, useSidebar,
} from "@/components/ui/sidebar";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { reloadSoon, useAppState } from "../lib/appState";
import { chooseOrg, useOrg } from "../lib/org";
import { go, place, useRoute, type View } from "../lib/route";
import { isDark, setTheme } from "../lib/theme";
import { stageOf } from "../lib/words";
import { clockTime } from "../lib/time";
import { live, type LiveStatus } from "../live";
import { TaskView, type Tab } from "../task/TaskView";
import { StatePill } from "../task/pills";
import { BellPhone, BellRow } from "./Bell";
import { openNews, WhatsNew } from "./WhatsNew";
import { useNoticeWaiting } from "./notify";
import { checkRecord, recordSoon, useVerified } from "./record";
import { Toast, toast } from "./toast";
import { api } from "../lib/api";
import { Overview, NeedsView, TasksView } from "../views/Overview";
import { RecordView, SandboxFacts, SandboxView } from "../views/Record";
import { AddProjectDialog, openProjectDialog, ProjectCheckDialog } from "../views/AddProject";
import { ConsentBanner, ConsentDialog } from "../views/Consent";
import { CHAT, newTask, NewTask } from "../views/NewTask";
import { placeName } from "../lib/chats";
import { openSettings, ProjectSettingsDialog, SettingsDialog } from "../views/Settings";
import { openSetup, Setup } from "../views/Setup";
import { KIT_PAGES } from "../pages/registry";
import { useRooms } from "../pages/Team";

type Task = any; // eslint-disable-line @typescript-eslint/no-explicit-any
type Icon = ComponentType<{ className?: string }>;
const STAGE_DOT: Record<string, string> = { asks: "bg-wb-s-amber", held: "bg-wb-s-amber", failed: "bg-wb-s-red", yours: "bg-wb-s-amber", finish: "bg-wb-s-green", ended: "bg-wb-dim", running: "bg-wb-bright wb-live", finished: "bg-wb-dim", new: "bg-wb-dim", other: "bg-wb-dim", chat: "bg-wb-dim", resting: "bg-wb-dim" };
const byId = (id: string) => document.getElementById(id);

// The page says when it has read Workroom's state the first time; until then no view is chosen.
let ready = false;
const readyFns = new Set<() => void>();
export function markReady() { ready = true; for (const fn of readyFns) fn(); }
const useReady = () => useSyncExternalStore((fn) => { readyFns.add(fn); return () => readyFns.delete(fn); }, () => ready);

// A tab asked for along with a task (a Needs-you card opens a task on its Changes tab). It is for that task only, and
// only until the page goes somewhere else: a task opened later opens on its conversation.
let want: { tab: Tab; n: number; id: number } | undefined;
let wantN = 0;
export function openTask(id: number, tab?: Tab) {
  want = tab ? { tab, n: ++wantN, id } : undefined;
  go(`task-${id}`);
}

// The menus and confirms that close on their own Escape. Only these: the sidebar's and a tooltip's parts are named
// "-content" too (as are tabs), and focus there must not keep Escape from closing a dialog.
const POPUP_SLOTS = ["popover", "dropdown-menu", "dropdown-menu-sub", "select", "alert-dialog", "dialog", "sheet"].map((s) => `[data-slot="${s}-content"]`);
const POPUPS = POPUP_SLOTS.join(","), OPEN_POPUPS = POPUP_SLOTS.map((s) => `${s}[data-open]`).join(",");

// An element the shell draws, kept once it is there, for the parts that are handed their own frame.
function usePlace(): [HTMLElement | null, (el: HTMLElement | null) => void] {
  const [el, setEl] = useState<HTMLElement | null>(null);
  return [el, setEl];
}

export function Shell() {
  const st = useAppState();
  const route = useRoute();
  const isReady = useReady();
  const [overview, overviewRef] = usePlace();
  const [task, taskRef] = usePlace();
  const [toast, toastRef] = usePlace();
  const [banner, bannerRef] = usePlace();
  const els = useMemo(() => ({ taskDialog: byId("task-dialog"), projectDialog: byId("project-dialog"), projectCheck: byId("project-check"), consent: byId("consent"),
    settings: byId("settings"), projectSettings: byId("project-settings"), setup: byId("setup") }), []);
  const projectName = (id: number) => placeName(st, id);
  const openId = route.view === "task" ? route.task : null;
  useNoticeWaiting(st, openId);

  // The record is checked again a few seconds after a step that writes to it.
  useEffect(() => live.listen({ event: (e) => { if (["state", "ask", "answer", "check"].includes(e.kind)) recordSoon(); } }), []);
  useEffect(() => { if (isReady && route.view === "task") reloadSoon(); }, [isReady, route]);
  useEffect(() => { if (want && !(route.view === "task" && route.task === want.id)) want = undefined; }, [route]);

  // Escape closes the open dialogs, but not "Before you start" or the setup steps, which are closed by their buttons.
  // A menu or a confirm open over a dialog takes its own Escape: it closes, and the dialog under it stays.
  useEffect(() => {
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const from = e.target instanceof Element ? e.target : null;
      if (from?.closest(POPUPS) || document.querySelector(OPEN_POPUPS)) return;
      for (const o of document.querySelectorAll<HTMLElement>(".overlay:not([hidden])")) if (o.id !== "consent" && o.id !== "setup") o.hidden = true;
    };
    // Heard before the menus hear it (they close on it), so an open one is still seen as open.
    window.addEventListener("keydown", esc, true);
    return () => window.removeEventListener("keydown", esc, true);
  }, []);

  // Ctrl K (Cmd K) goes to the jump box from anywhere.
  useEffect(() => {
    const keys = (e: KeyboardEvent) => { if (e.key === "k" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); byId("jump")?.focus(); } };
    document.addEventListener("keydown", keys);
    return () => document.removeEventListener("keydown", keys);
  }, []);

  // A task, and on a phone an open team chat, fill the frame (#main.full in page.css): a conversation that scrolls on its
  // own, with its reply box docked under it and above the tab bar.
  const phone = useIsMobile();
  // One view at a time: the address says which. Until the state is read the first time, the Overview's place shows.
  const shows = (v: View) => (isReady ? route.view === v : v === "overview");
  const taskWant = want && route.view === "task" && route.task === want.id ? want : undefined;
  // An open team chat fills the frame, so its box stays docked under what was said (pages/Team.tsx): on a phone as a task
  // does, on a wider screen under the page's head.
  const teamRoom = route.view === "team" && !!route.path[0];
  return (
    <SidebarProvider className="min-h-0 flex-1">
      <Side st={st} view={route.view} openId={openId} />
      {/* The width beside the side column is what the pages lay themselves out by (container "main"), not the window's:
          with the column open, a window of 900 px leaves a page about 640. */}
      <div data-slot="sidebar-inset" className="@container/main relative flex min-h-0 min-w-0 flex-1 flex-col bg-background">
        <Top st={st} projectName={projectName} />
        <div id="consent-banner" ref={bannerRef} className="banner bad legacy" hidden></div>
        <main id="main" className={cn(isReady && (route.view === "task" || (phone && teamRoom)) && "full", isReady && !phone && teamRoom && "room")}>
          <section id="view-overview" ref={overviewRef} className="view legacy wb-enter fill-mode-backwards" hidden={!shows("overview")}>{overview && <Overview el={overview} />}</section>
          <section id="view-needs" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("needs")}><NeedsView /></section>
          <section id="view-tasks" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("tasks")}><TasksView /></section>
          {/* These read afresh each time they are opened, so each opening draws them anew. */}
          <section id="view-record" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("record")}>{isReady && route.view === "record" && <RecordView key={route.n} />}</section>
          <section id="view-sandbox" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("sandbox")}>{isReady && route.view === "sandbox" && <SandboxView />}</section>
          {/* The pages built from the kit: styled by its classes, not page.css. */}
          {Object.entries(KIT_PAGES).map(([v, P]) => (
            <section key={v} id={`view-${v}`} className="view kit wb-enter fill-mode-backwards" hidden={!shows(v as View)}>{isReady && route.view === v && <P key={route.n} />}</section>
          ))}
          <div id="task" ref={taskRef} className="view legacy wb-enter fill-mode-backwards" hidden={!shows("task")}>
            {task && isReady && route.view === "task" && route.task !== null && <TaskView key={route.task} id={route.task} frame={task} want={taskWant} />}
          </div>
        </main>
        <div id="toast" ref={toastRef} className="legacy" hidden>{toast && <Toast el={toast} />}</div>
        <TabBar st={st} view={route.view} />
      </div>
      {banner && createPortal(<ConsentBanner el={banner} />, banner)}
      {els.taskDialog && createPortal(<NewTask el={els.taskDialog} />, els.taskDialog)}
      {els.projectDialog && createPortal(<AddProjectDialog />, els.projectDialog)}
      {els.projectCheck && createPortal(<ProjectCheckDialog />, els.projectCheck)}
      {els.settings && createPortal(<SettingsDialog openSetup={() => openSetup()} />, els.settings)}
      {els.projectSettings && createPortal(<ProjectSettingsDialog />, els.projectSettings)}
      {els.consent && createPortal(<ConsentDialog />, els.consent)}
      {els.setup && createPortal(<Setup />, els.setup)}
      <WhatsNew />
    </SidebarProvider>
  );
}

// ------------------------------------------------------------------ the top bar

function Top({ st, projectName }: { st: any; projectName: (id: number) => string }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  return (
    <header id="top" className="kit @container/top flex h-13 flex-none items-center gap-2 border-b border-border/70 bg-background/80 px-3 backdrop-blur-md max-[640px]:pt-[env(safe-area-inset-top)] min-[641px]:px-5">
      <MenuButton />
      <Jump st={st} projectName={projectName} />
      <span className="flex-1"></span>
      <WallButton st={st} />
      <RecordButton />
      <LiveChip />
      <BellPhone />
    </header>
  );
}

// A phone opens the side column from the top bar too.
function MenuButton() {
  const { setOpenMobile } = useSidebar();
  return (
    <Button variant="ghost" size="icon" className="min-[641px]:hidden" aria-label="Open the side column" onClick={() => { logAction("nav.toggle"); setOpenMobile(true); }}>
      <Menu />
    </Button>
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
      pop.style.left = `${Math.round(Math.max(8, Math.min(r.right - pop.offsetWidth, innerWidth - pop.offsetWidth - 8)))}px`;
    };
    pop.addEventListener("toggle", place);
    return () => pop.removeEventListener("toggle", place);
  }, [id]);
  return ref;
}

// Where the top bar is narrow, a chip keeps its icon and puts its words where a screen reader still reads them (WORDS).
const CHIP = "wb-press inline-flex h-8 flex-none items-center gap-1.5 rounded-full border px-3 font-mono text-[11.5px] whitespace-nowrap transition-colors duration-(--wb-dur-micro) hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring max-[640px]:hidden";
const WORDS = "@max-3xl/top:sr-only";
const POP = "wb-float m-0 w-[min(380px,calc(100vw-16px))] rounded-2xl border bg-popover p-4 text-popover-foreground text-sm [inset:auto] fixed";

// Where agents run, in a few words, with the detail in its popover.
function wallWords(st: any) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const a = st?.agent, net = a?.network ?? [];
  const fenced = !!a?.sandbox && a.sandbox !== "not fenced";
  return { fenced, words: !a ? "Sandbox" : `${fenced ? "Sandboxed" : "Not sandboxed"}, ${net.length ? `reaches ${net.length} place${net.length === 1 ? "" : "s"}` : "no network"}` };
}
function WallButton({ st }: { st: any }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const pop = usePlaced("wall-pop");
  const { fenced, words } = wallWords(st);
  const Ic = !st || fenced ? ShieldCheck : ShieldAlert;
  return (
    <>
      <button id="agent-line" className={cn(CHIP, !st || fenced ? "border-border text-muted-foreground" : "border-wb-s-red/40 bg-wb-s-red-bg text-wb-s-red")} type="button" popoverTarget="wall-pop" aria-haspopup="dialog" title={words}>
        {st ? <Ic className="size-3.5" /> : null}<span className={cn(st && WORDS)}>{words}</span>
      </button>
      <div id="wall-pop" className={POP} popover="auto" aria-label="Where agents run" ref={pop}>
        <h4 className="mb-2 font-display text-base font-bold tracking-tight">Where agents run</h4>
        {st ? <div className="legacy"><SandboxFacts /></div> : null}
        <div className="mt-3 flex justify-end">
          <Button variant="outline" onClick={() => { pop.current?.hidePopover(); go("sandbox"); }}>Open the Sandbox page</Button>
        </div>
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
      <button id="record-pill" className={cn(CHIP, ok === null ? "border-border text-muted-foreground" : ok ? "border-wb-s-green/30 bg-wb-s-green-bg text-wb-s-green" : "border-wb-s-red/40 bg-wb-s-red-bg text-wb-s-red")}
        type="button" popoverTarget="record-pop" aria-haspopup="dialog" title={words}>{ok === null ? <ScrollText className="size-3.5" /> : ok ? <Check className="size-3.5" /> : <ShieldAlert className="size-3.5" />}<span className={cn(ok !== null && WORDS)}>{words}</span></button>
      <div id="record-pop" className={POP} popover="auto" aria-label="The record" ref={pop}>
        <h4 className="mb-2 font-display text-base font-bold tracking-tight">The record of every step</h4>
        <p className="text-muted-foreground">{q.isError ? `It cannot be read: ${(q.error as Error).message}` : !v ? "Not checked yet."
          : v.ok ? `${v.entries} entries, each chained to the one before${v.anchored ? `, all ${v.anchored} matched against the second copy` : ""}. It checks out.`
          : `It does NOT check out: ${(v.problems ?? []).map((p) => p.problem).join("; ")}`}</p>
        {v?.checked_ts ? <p className="mt-1 font-mono text-xs text-muted-foreground">{`Last checked ${clockTime(v.checked_ts)}.`}</p> : null}
        <div className="mt-3 flex flex-wrap justify-end gap-2">
          <Button variant="outline" className="rec-check" onClick={() => void checkRecord(true)}>Check it all again</Button>
          <Button className="rec-open wb-glow" onClick={() => { pop.current?.hidePopover(); go("record"); }}>Open the record</Button>
        </div>
      </div>
    </>
  );
}

function LiveChip() {
  const [s, setS] = useState<LiveStatus>("offline");
  useEffect(() => live.listen({ status: (x) => { if (x !== "connecting") setS(x); } }), []);
  return (
    <span id="live" className={cn("inline-flex flex-none items-center gap-1.5 font-mono text-[11px]", s === "live" ? "on text-wb-s-green" : "off text-wb-s-red")} title="The live connection to Workroom">
      <span className={cn("size-2 rounded-full", s === "live" ? "wb-live bg-wb-s-green" : "bg-wb-s-red")}></span><span className="min-[641px]:@max-3xl/top:sr-only">{s}</span>
    </span>
  );
}

// Jump: a command menu under the box. Typing narrows a list of tasks (by number, title or project) and of things to
// do or go to; the arrow keys move in it, Enter takes the marked one, Escape closes it. With nothing typed it shows
// the open tasks, newest first, and every command.
type Cmd = [icon: Icon, words: string, help: string, run: () => void, when?: () => boolean];
function commands(st: any): Cmd[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  return [
    [Plus, "New task", "A prompt and a project", () => newTask(), () => !!st?.projects?.length],
    [MessageSquare, "New quick chat", "Ask an agent anything, with no project", () => newTask(CHAT)],
    [FolderPlus, "Add a project", "A folder agents work in", () => openProjectDialog()],
    [LayoutDashboard, "Overview", "What runs, what waits, what just happened", () => go("overview")],
    [Inbox, "Needs you", "Every agent that waits on you", () => go("needs")],
    [ListChecks, "Tasks", "Every task, and the projects' check commands", () => go("tasks")],
    [Bot, "Agents", "Your named agents, and each agent program's sign-in", () => go("agents")],
    [ScrollText, "Record", "Every step, and whether it checks out", () => go("record")],
    [ShieldCheck, "Sandbox", "Where agents run and what they reach", () => go("sandbox")],
    [SettingsIcon, "Settings", "Rules, network, agent, this browser", () => void openSettings()],
    [Wand2, "Run setup again", "The first-run steps", () => openSetup()],
  ];
}
function matchTasks(st: any, raw: string, projectName: (id: number) => string, openOnly = false): Task[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  const q = raw.trim().toLowerCase();
  const n = Number(/^t?(\d+)$/.exec(q)?.[1]);
  const all: Task[] = st?.tasks ?? [];
  const filtered = q
    ? all.filter((t) => t.id === n || `t${t.id} ${t.title} ${projectName(t.project_id)}`.toLowerCase().includes(q))
    : openOnly ? all.filter((t) => !["merged", "discarded"].includes(t.state)) : [];
  return filtered.sort((a, b) => Number(b.id === n) - Number(a.id === n) || Number(a.state === "merged") - Number(b.state === "merged") || b.id - a.id);
}
type Item = { task?: Task; cmd?: Cmd };
function jumpResults(st: any, raw: string, projectName: (id: number) => string): Item[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  const q = raw.trim().toLowerCase();
  const tasks = matchTasks(st, raw, projectName, true).slice(0, q ? 8 : 6);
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
  useEffect(() => { if (open) menu.current?.querySelector(`#jump-${on}`)?.scrollIntoView({ block: "nearest" }); }, [open, on]);
  const run = (i: number) => {
    const it = items[i];
    if (!it) return;
    setOpen(false); setText(""); setAt(0); input.current?.blur();
    logAction("jump.run", it.task ? { task: it.task.id } : { command: it.cmd![1] });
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
    const attrs = { id: `jump-${i}`, key: `jump-${i}`, role: "option", "aria-selected": i === on,
      className: cn("jump-item grid cursor-pointer grid-cols-[28px_minmax(0,1fr)_auto] items-center gap-2 rounded-lg px-2.5 py-2", i === on && "on bg-muted"),
      onMouseDown: (e: React.MouseEvent) => e.preventDefault(), onMouseMove: () => { if (at !== i) setAt(i); }, onClick: () => run(i) };
    const body = (Ic: Icon, words: string, help: string) => <>
      <span className="grid size-7 place-items-center rounded-md bg-muted text-muted-foreground"><Ic className="size-4" /></span>
      <span className="flex min-w-0 flex-col"><b className="truncate font-semibold">{words}</b><span className="truncate text-xs text-muted-foreground">{help}</span></span>
    </>;
    if (it.task) { const t = it.task; return <div {...attrs} data-task={t.id}>{body(MessageSquare, t.title, projectName(t.project_id))}<span className="legacy"><StatePill task={t} /></span></div>; }
    const [ic, words, help] = it.cmd!;
    return <div {...attrs} data-command={words}>{body(ic, words, help)}</div>;
  };
  const tasks = items.filter((x) => x.task), cmds = items.filter((x) => x.cmd);
  const head = "px-2.5 pb-1 pt-2 font-mono text-[11px] text-muted-foreground";
  return (
    <div className="relative min-w-36 max-w-[420px] flex-1 max-[640px]:hidden">
      <label className="flex h-9 items-center gap-2 rounded-full border bg-card px-3.5 text-muted-foreground transition-colors duration-(--wb-dur-micro) focus-within:border-ring">
        <Search className="size-4 flex-none" />
        <input id="jump" ref={input} type="search" placeholder="Jump to a task or a command" autoComplete="off" spellCheck={false} aria-label="Jump to a task or a command"
          className="min-w-0 flex-1 text-sm text-foreground focus-visible:outline-none placeholder:text-muted-foreground"
          role="combobox" aria-expanded={open} aria-controls="jump-menu" aria-autocomplete="list" aria-activedescendant={open && items.length ? `jump-${on}` : undefined}
          value={text} onFocus={() => setOpen(true)} onInput={() => { setAt(0); setOpen(true); }} onBlur={() => setOpen(false)} onChange={(e) => { setText(e.target.value); setAt(0); setOpen(true); }} onKeyDown={keys} />
        <kbd className="rounded border bg-muted px-1.5 font-mono text-[11px] @max-xl/top:hidden">Ctrl K</kbd>
      </label>
      <div id="jump-menu" ref={menu} className="wb-float wb-enter absolute left-0 top-[calc(100%+6px)] z-30 max-h-[min(70vh,540px)] w-[max(100%,460px)] overflow-y-auto rounded-2xl border bg-popover p-1.5 text-sm text-popover-foreground" role="listbox" aria-label="Tasks and commands" hidden={!open}>
        {!open ? null : items.length ? <>
          {tasks.length ? <div className={head}>{text.trim() ? "Tasks" : "Open tasks"}</div> : null}
          {tasks.map((it) => row(it, items.indexOf(it)))}
          {cmds.length ? <div className={head}>Go to or do</div> : null}
          {cmds.map((it) => row(it, items.indexOf(it)))}
        </> : <div className="p-3 text-muted-foreground">{`No task or command matches "${text.trim()}".`}</div>}
      </div>
    </div>
  );
}

// ------------------------------------------------------------------ the side column and a phone's tab bar

function needsOf(st: any): number { // eslint-disable-line @typescript-eslint/no-explicit-any
  return (st?.tasks ?? []).filter((t: Task) => ["asks", "held", "failed", "yours", "finish"].includes(stageOf(t))).length + (st?.held_messages?.length ?? 0) + (st?.proposals?.length ?? 0);
}

// A place in the side column. On a phone, going there also closes the column.
function NavItem({ view, now, icon: Ic, words, count, countId, warn }: { view: View; now: View; icon: Icon; words: string; count?: number | string; countId?: string; warn?: boolean }) {
  const { setOpenMobile } = useSidebar();
  return (
    // Its count sits on the button's row, over the button's own background when it is the open view: meant so.
    <SidebarMenuItem data-may-overlap>
      <SidebarMenuButton isActive={view === now} data-view={view} className={cn("nav-item h-9", view === now && "on")}
        onClick={() => { logAction("nav.open", { id: view }); setOpenMobile(false); go(view); }}>
        <Ic className={cn(view === now && "text-primary")} /><span>{words}</span>
      </SidebarMenuButton>
      {count !== undefined && <SidebarMenuBadge id={countId} hidden={warn && !count}
        className={cn("font-mono text-[11px] wb-num", warn && "rounded-full bg-wb-s-amber-bg px-1.5 text-wb-s-amber")}>{String(count)}</SidebarMenuBadge>}
    </SidebarMenuItem>
  );
}
function TaskLink({ t, openId }: { t: Task; openId: number | null }) {
  const { setOpenMobile } = useSidebar();
  return (
    <SidebarMenuItem>
      <SidebarMenuButton size="sm" isActive={t.id === openId} className={cn("tnav pl-3", t.id === openId && "open")} data-task={t.id}
        onClick={() => { logAction("nav.task", { id: t.id }); setOpenMobile(false); go(`task-${t.id}`); }}>
        <span className={cn("dot size-1.5 flex-none rounded-full", STAGE_DOT[stageOf(t)])}></span><span className="t truncate">{t.title}</span>
        {t.messages_held ? <span className="held-mark ml-auto flex-none rounded-full bg-wb-s-amber-bg px-1.5 font-mono text-[10px] text-wb-s-amber wb-num" title="Messages between agents held for you">{`${t.messages_held} held`}</span> : null}
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
}

// The organization this browser looks at, and the others to switch to.
function OrgSwitcher() {
  const { org, orgs } = useOrg();
  const { setOpenMobile } = useSidebar();
  if (!orgs.length) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger id="org-switch" className="wb-press mt-3 flex w-full items-center gap-2 rounded-xl border bg-background/60 px-2.5 py-2 text-left text-sm transition-colors duration-(--wb-dur-micro) hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <span className="grid size-6 flex-none place-items-center rounded-md bg-primary/10 text-primary"><Building2 className="size-3.5" /></span>
        <span className="min-w-0 flex-1 leading-tight">
          <span className="block font-mono text-[10.5px] text-muted-foreground">Organization</span>
          <span className="block truncate font-semibold">{org?.name ?? "Default"}</span>
        </span>
        <ChevronsUpDown className="size-4 text-muted-foreground" />
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-60">
        <DropdownMenuGroup>
          <DropdownMenuLabel>Organizations</DropdownMenuLabel>
          {orgs.map((o) => (
            <DropdownMenuItem key={o.id} data-org={o.id} onClick={() => { logAction("org.switch", { id: o.id }); chooseOrg(o.id); }}>
              <Building2 className="size-4" /><span className="flex-1 truncate">{o.name}</span>{o.id === org?.id ? <Check className="size-4 text-primary" /> : null}
            </DropdownMenuItem>
          ))}
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuItem id="orgs-open" onClick={() => { logAction("nav.open", { id: "orgs" }); setOpenMobile(false); go("orgs"); }}>
          <Settings2 className="size-4" />Manage organizations
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

// The side column: what to do first (a new task, a quick chat), where to go, the quick chats and every task under its
// project, with a dot for where each stands; Settings and the rest at the bottom left. On a phone it is a sheet.
function Side({ st, view, openId }: { st: any; view: View; openId: number | null }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const { setOpenMobile, isMobile } = useSidebar();
  const needs = needsOf(st);
  const projects: any[] = st?.projects ?? []; // eslint-disable-line @typescript-eslint/no-explicit-any
  const tasks: Task[] = st?.tasks ?? [];
  // A team chat's agents speak in quick chats of their own: those are the team chat's, listed with it, not here.
  const chats = tasks.filter((t) => t.chat && !t.room).slice(0, 8);
  const close = () => setOpenMobile(false);
  return (
    <Sidebar id="side" aria-label="Workroom" className="border-r-0">
      <div className="kit flex h-full min-h-0 flex-col">
        <SidebarHeader className="px-3 pb-1 pt-4">
          <div className="flex items-center gap-2.5 px-1">
            <span className="wb-glow grid size-8 place-items-center rounded-lg bg-primary text-primary-foreground"><Logo /></span>
            <div className="leading-tight">
              <div className="font-display text-lg font-bold tracking-tight">Workroom</div>
              <div className="font-mono text-[11px] text-muted-foreground">{st ? `version ${st.version}` : "connecting…"}</div>
            </div>
          </div>
          <OrgSwitcher />
          {isMobile && <PhoneFind st={st} />}
          <div className="flex gap-2 pt-3">
            <Button id="task-new" className="wb-glow wb-press h-9 flex-1 rounded-full" onClick={() => { close(); newTask(); }}><Plus />New task</Button>
            <Button id="chat-new" variant="outline" className="wb-press h-9 rounded-full" title="New quick chat, with no project" aria-label="New quick chat" onClick={() => { close(); newTask(CHAT); }}><MessageSquare />Chat</Button>
          </div>
        </SidebarHeader>
        <SidebarContent className="px-1">
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Work</SidebarGroupLabel>
            <SidebarMenu className="nav">
              <NavItem view="overview" now={view} icon={LayoutDashboard} words="Overview" />
              <NavItem view="needs" now={view} icon={Inbox} words="Needs you" count={needs} countId="needs-count" warn />
              <NavItem view="tasks" now={view} icon={ListChecks} words="Tasks" count={st ? tasks.length : ""} countId="tasks-count" />
              <NavItem view="board" now={view} icon={Columns3} words="Board" />
            </SidebarMenu>
          </SidebarGroup>
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Organization</SidebarGroupLabel>
            <SidebarMenu>
              <NavItem view="goals" now={view} icon={Target} words="Goals" />
              <NavItem view="agents" now={view} icon={Bot} words="Agents" />
              <NavItem view="workflows" now={view} icon={Workflow} words="Workflows" />
              <NavItem view="triggers" now={view} icon={Timer} words="Schedules and webhooks" />
            </SidebarMenu>
          </SidebarGroup>
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Connections</SidebarGroupLabel>
            <SidebarMenu>
              <NavItem view="accounts" now={view} icon={KeyRound} words="Accounts" />
              <NavItem view="usage" now={view} icon={Gauge} words="Usage and budgets" />
              <NavItem view="tools" now={view} icon={Wrench} words="Tools" />
            </SidebarMenu>
          </SidebarGroup>
          <SidebarGroup id="chats">
            <SidebarGroupLabel className="font-mono text-[11px]">Quick chats</SidebarGroupLabel>
            <SidebarMenu>
              {chats.length ? chats.map((t) => <TaskLink key={t.id} t={t} openId={openId} />)
                : <li className="px-2 py-1 text-xs text-muted-foreground">None yet. Chat starts one.</li>}
            </SidebarMenu>
          </SidebarGroup>
          <TeamChats view={view} close={close} />
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Projects</SidebarGroupLabel>
            <SidebarGroupAction id="project-new" title="Add a project" aria-label="Add a project" onClick={() => { close(); openProjectDialog(); }}><Plus /></SidebarGroupAction>
            <div id="projects" className="flex flex-col gap-2">
              {!st ? null : projects.length ? projects.map((p) => (
                <div className="project" data-project={p.id} key={p.id}>
                  <div className="pname group/p flex items-center gap-2 px-2 py-1 text-[13px] font-semibold" title={p.path}>
                    <FolderGit2 className="size-4 text-muted-foreground" /><span className="min-w-0 flex-1 truncate">{p.name}</span>
                    <button className="add grid size-6 place-items-center rounded-md text-muted-foreground opacity-60 transition-opacity duration-(--wb-dur-micro) hover:bg-muted hover:text-foreground hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" type="button"
                      title={`New task in ${p.name}`} aria-label={`New task in ${p.name}`} onClick={() => { close(); newTask(p.id); }}><Plus className="size-3.5" /></button>
                  </div>
                  <SidebarMenu>
                    {tasks.filter((t) => t.project_id === p.id && t.state !== "merged").map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
                    {tasks.filter((t) => t.project_id === p.id && t.state === "merged").slice(0, 3).map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
                  </SidebarMenu>
                </div>
              )) : <div className="empty-note px-2 text-xs text-muted-foreground">No project yet. The + beside Projects adds one.</div>}
            </div>
          </SidebarGroup>
        </SidebarContent>
        <SidebarFooter className="gap-0.5 border-t border-border/60 p-2">
          <BellRow />
          <Corner view={view} />
        </SidebarFooter>
      </div>
    </Sidebar>
  );
}

// The team chats, newest first, with a dot on one where an agent is answering; + makes a new one.
function TeamChats({ view, close }: { view: View; close: () => void }) {
  const rooms = useRooms().data?.rooms ?? [];
  const route = useRoute();
  const open = view === "team" ? Number(route.path[0] ?? 0) : 0;
  return (
    <SidebarGroup id="team-chats">
      <SidebarGroupLabel className="font-mono text-[11px]">Team chats</SidebarGroupLabel>
      <SidebarGroupAction id="team-new-side" title="New team chat" aria-label="New team chat" onClick={() => { close(); go(place("team", [], { new: "1" })); }}><Plus /></SidebarGroupAction>
      <SidebarMenu>
        {rooms.length ? rooms.slice(0, 6).map((r) => (
          <SidebarMenuItem key={r.id}>
            <SidebarMenuButton isActive={r.id === open} data-room={r.id} onClick={() => { close(); go(place("team", [String(r.id)])); }}>
              <Users className="size-4" /><span className="truncate">{r.name}</span>
              {r.busy ? <span className="wb-live ml-auto size-2 flex-none rounded-full bg-primary" aria-label="An agent is answering" /> : null}
            </SidebarMenuButton>
          </SidebarMenuItem>
        )) : (
          <SidebarMenuItem>
            <SidebarMenuButton isActive={view === "team"} onClick={() => { close(); go("team"); }} className="text-muted-foreground">
              <Users className="size-4" /><span className="truncate">Talk with several agents</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        )}
      </SidebarMenu>
    </SidebarGroup>
  );
}

// On a phone, where the top bar has no room for the jump box: find a task by its words.
function PhoneFind({ st }: { st: any }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const { setOpenMobile } = useSidebar();
  const [find, setFind] = useState("");
  const q = find.trim();
  const hits = q ? matchTasks(st, q, (id) => placeName(st, id)).slice(0, 8) : [];
  return (
    <div className="pt-3">
      <label className="flex h-10 items-center gap-2 rounded-full border bg-background px-3.5 text-muted-foreground focus-within:border-ring">
        <Search className="size-4 flex-none" />
        <input id="more-find" type="search" placeholder="Find a task by its words" autoComplete="off" spellCheck={false} aria-label="Find a task"
          className="min-w-0 flex-1 text-foreground focus-visible:outline-none placeholder:text-muted-foreground" value={find} onChange={(e) => setFind(e.target.value)} />
      </label>
      {q ? <div id="more-found" className="mt-2 flex flex-col gap-0.5">
        {hits.length ? hits.map((t) => (
          <button key={t.id} type="button" data-task={t.id} className="flex items-center gap-2 rounded-lg px-2 py-2 text-left text-sm hover:bg-muted"
            onClick={() => { logAction("find.task", { id: t.id }); setFind(""); setOpenMobile(false); go(`task-${t.id}`); }}>
            <span className={cn("size-1.5 flex-none rounded-full", STAGE_DOT[stageOf(t)])}></span><span className="min-w-0 flex-1 truncate">{t.title}</span>
            <span className="truncate text-xs text-muted-foreground">{placeName(st, t.project_id)}</span>
          </button>
        )) : <div className="px-2 py-2 text-sm text-muted-foreground">{`No task matches "${find.trim()}".`}</div>}
      </div> : null}
    </div>
  );
}

// A browser that signed in with the page password (the sign-in page marks it: the session cookie is out of the page's
// reach, and this user's own browser on the machine never signs in) is offered Sign out. It ends the session on the
// server (POST /api/signout); the page then loads again, which shows the sign-in page.
const SIGNED_IN = "workroom.signed-in";
const signedIn = () => { try { return localStorage.getItem(SIGNED_IN) === "1"; } catch { return false; } };
async function signOut() {
  try { await api("POST", "/api/signout"); } catch (e) { return toast((e as Error).message, true); }
  try { localStorage.removeItem(SIGNED_IN); } catch { /* nothing kept */ }
  location.reload();
}

// The bottom-left corner: Settings, where it is easy to find, and a menu of the rest (the record, the sandbox, light
// or dark, the setup steps).
function Corner({ view }: { view: View }) {
  const { setOpenMobile } = useSidebar();
  const [dark, setDark] = useState(isDark);
  const to = (v: View) => () => { logAction("nav.open", { id: v }); setOpenMobile(false); go(v); };
  return (
    <div className="flex items-center gap-1">
      <button id="settings-open" type="button" title="The settings file: see and change it"
        className="wb-press flex h-9 flex-1 items-center gap-2 rounded-lg px-2 text-sm font-medium transition-colors duration-(--wb-dur-micro) hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => { logAction("account.settings"); setOpenMobile(false); void openSettings(); }}>
        <SettingsIcon className="size-4 text-muted-foreground" />Settings
      </button>
      <DropdownMenu>
        <DropdownMenuTrigger id="corner-more" aria-label="More" className="grid size-9 place-items-center rounded-lg text-muted-foreground hover:bg-background hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <MoreHorizontal className="size-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent side="top" align="end" className="w-56">
          <DropdownMenuItem data-view="record" onClick={to("record")}><ScrollText className="size-4" />Record{view === "record" ? <Check className="ml-auto size-4 text-primary" /> : null}</DropdownMenuItem>
          <DropdownMenuItem data-view="sandbox" onClick={to("sandbox")}><ShieldCheck className="size-4" />Sandbox{view === "sandbox" ? <Check className="ml-auto size-4 text-primary" /> : null}</DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem id="theme-toggle" onClick={() => { const next = isDark() ? "light" : "dark"; logAction("theme.toggle", { to: next }); setTheme(next); setDark(next === "dark"); }}>
            {dark ? <Sun className="size-4" /> : <Moon className="size-4" />}{dark ? "Light" : "Dark"}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => { logAction("account.setup"); setOpenMobile(false); openSetup(); }}><Wand2 className="size-4" />Run setup again</DropdownMenuItem>
          <DropdownMenuItem id="news-open" onClick={() => { setOpenMobile(false); openNews(); }}><Megaphone className="size-4" />What’s new</DropdownMenuItem>
          {signedIn() ? <>
            <DropdownMenuSeparator />
            <DropdownMenuItem id="sign-out" onClick={() => { logAction("page.sign_out"); void signOut(); }}><LogOut className="size-4" />Sign out</DropdownMenuItem>
          </> : null}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

function Logo() {
  return (
    <svg viewBox="0 0 24 24" className="size-4" fill="none" stroke="currentColor" strokeWidth={2.2} strokeLinecap="round" aria-hidden="true">
      <path d="M12 3v4M12 17v4M3 12h4M17 12h4" /><circle cx="12" cy="12" r="4" />
    </svg>
  );
}

// A phone's tab bar: what needs you, the Overview, a new task, the tasks, and More, which opens the side column.
function TabBar({ st, view }: { st: any; view: View }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const { setOpenMobile, openMobile } = useSidebar();
  const needs = needsOf(st);
  const tab = (v: View, Ic: Icon, words: string, extra?: ReactNode) =>
    <button className={v === view ? "on" : ""} data-view={v} type="button" onClick={() => { logAction("tab.open", { id: v }); go(v); }}><Ic className="size-5" />{words}{extra}</button>;
  return (
    <nav id="tabbar" className="legacy" aria-label="Workroom on a phone">
      {tab("needs", Inbox, "Needs you", <span id="tab-needs-n" className="count warn" hidden={!needs}>{String(needs)}</span>)}
      {tab("overview", LayoutDashboard, "Overview")}
      <button id="tab-new" className="tab-new" type="button" onClick={() => newTask()}><Plus className="size-5" />New task</button>
      {tab("tasks", ListChecks, "Tasks")}
      <button id="tab-more" className={!["needs", "overview", "tasks", "task"].includes(view) || openMobile ? "on" : ""} type="button" aria-haspopup="dialog"
        onClick={() => { logAction("tab.more"); setOpenMobile(true); }}><MoreHorizontal className="size-5" />More</button>
    </nav>
  );
}
