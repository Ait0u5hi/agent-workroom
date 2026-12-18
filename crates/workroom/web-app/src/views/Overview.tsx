// The Overview (what runs, what waits on the person, what just happened, a board of all work), Needs you (every agent
// that waits, oldest first) and Tasks (every task, and the projects' table under it, views/Projects.tsx).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { isChatProject, placeName } from "../lib/chats";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { later, reread } from "../lib/soon";
import { go, place } from "../lib/route";
import { rollUp, tasksOfGoal, useAllGoals, useGoalsLive } from "../lib/goals";
// A row or card that opens its task: a link to the pointer and to the keyboard (Enter), as the task's own link would be.
const opens = (id: number) => ({ role: "link", tabIndex: 0, onClick: () => go(`task-${id}`), onKeyDown: (e: { key: string }) => { if (e.key === "Enter") go(`task-${id}`); } });
import { cutWords, failWords, finishLabel, finishWords, flowOf, local, stageOf, turnCut } from "../lib/words";
import { ago, clockTime } from "../lib/time";
import { actionWords, useRecordActions, whoWords } from "../lib/recordWords";
import { useSettingWords } from "../lib/settingWords";
import { AskNew, AskWrites, COMMAND_TOOLS, PLAN_TOOL, planOf, useAnswer } from "../task/Asks";
import { taskAgentName } from "../task/chatView";
import { stepWords } from "../task/conversation";
import { CheckPill } from "../task/pills";
import { TaskStatePill, useFinish } from "../task/finish";
import { toast } from "../shell/toast";
import { openTask } from "../shell/Shell";
import { openProjectDialog } from "./AddProject";
import { useConfirm } from "@/components/workbench/confirm";
import { NothingYet } from "@/components/app/nothing-yet";
import { FolderGit2, ListTodo } from "lucide-react";
import { HeldCard } from "../task/Messages";
import { ProposalCards, proposalsOf } from "../task/Proposals";
import { CHAT, newTask } from "./NewTask";
import { ProjectTable } from "./Projects";
import { openSetup } from "./Setup";

type Task = any;
const NEED_STAGES = ["asks", "held", "failed", "yours", "finish"];
const ORDER: Record<string, number> = { asks: 0, held: 1, failed: 2, yours: 3, finish: 4 };
const baseOf = (st: any, projectId: number): string => st?.projects?.find((p: any) => p.id === projectId)?.base_branch ?? "";
const projectNameOf = placeName;
// A task is called by its title; a discarded one is not in the list any more.
const taskTitleOf = (st: any, id: number) => st?.tasks?.find((t: any) => t.id === id)?.title ?? "";

// What waits on the person: questions first, oldest wait first; then what is ready to finish; then the rest.
function needsOf(st: any): Task[] {
  return (st?.tasks ?? []).filter((t: Task) => NEED_STAGES.includes(stageOf(t)))
    .sort((a: Task, b: Task) => ORDER[stageOf(a)] - ORDER[stageOf(b)] || (a.state_ts ?? 0) - (b.state_ts ?? 0));
}

// What each waiting task asks, read once per set of open requests: the Overview shows the command or the question
// itself, so it can be answered without opening the task. The set is known by the requests' ids, not by how many there
// are: an agent that asks again right after an answer still has one request open, but a new one, and a card that kept
// the old one would offer an Allow that answers nothing.
function useAsks(st: any, needs: Task[]) {
  const ids: Record<number, number[]> = {};
  for (const w of st?.waiting ?? []) (ids[w.task_id] ??= []).push(w.permission_id);
  const asking = needs.filter((t) => t.pending > 0);
  const qs = useQueries({
    queries: asking.map((t) => ({ queryKey: ["asks", t.id, (ids[t.id] ?? []).join(",") || `n${t.pending}`], queryFn: () => api("GET", `/api/tasks/${t.id}`) })),
  });
  const out: Record<number, any[] | undefined> = {};
  asking.forEach((t, i) => (out[t.id] = qs[i].data?.permissions));
  return out;
}

// The last thing an agent did, in one line.
function activityWords(a: any) {
  if (!a) return "";
  const d = a.data ?? {};
  if (a.kind === "tool") return stepWords(d.name, d.input, d.kind).done;
  if (a.kind === "ask") return d.question ? `asks you: ${d.input?.questions?.[0]?.question ?? ""}` : `asks: ${stepWords(d.tool, d.input, d.tool?.startsWith("acp:") ? d.tool : null).done}`;
  return String(d.text ?? "").split("\n")[0];
}
function askWhat(p: any): [string, ReactNode] {
  const i = p.input ?? {};
  if (p.tool === "AskUserQuestion") return ["has a question", <div className="what">{`“${i.questions?.[0]?.question ?? "a question"}”`}</div>];
  if (p.tool === PLAN_TOOL) {
    const plan = planOf(p);
    return ["wants to start on its plan", <div className="what plan-what">{plan ? plan.split("\n").filter((l) => l.trim()).slice(0, 4).join("\n") : "No plan text was sent with this request."}</div>];
  }
  if (p.tool === "Bash") return ["asks to run", <pre>{`$ ${local(i.command ?? "")}`}</pre>];
  if (i.file_path) return [`asks to ${p.tool === "Read" ? "read" : "edit"}`, <pre>{local(i.file_path)}</pre>];
  return [`asks to use ${p.tool}`, <pre>{JSON.stringify(i).slice(0, 300)}</pre>];
}
// A failed turn is tried again by sending its prompt once more: the agent resumes its conversation and the work so far.
async function retryTurn(id: number) {
  const v = await api("GET", `/api/tasks/${id}`).catch((e) => (toast(e.message, true), null));
  if (!v) return;
  const roles = Object.fromEntries(v.sessions.map((s: any) => [s.id, s.role]));
  const last = [...(v.turns ?? [])].reverse().find((t: any) => roles[t.session_id] === "author");
  if (!last) return toast("There is no turn to try again. Send a follow-up instead.", true);
  return act(() => api("POST", `/api/tasks/${id}/prompt`, { text: last.prompt }), "The turn is tried again.");
}

// One card for one task that waits on the person, with the buttons that answer it.
function NeedCard({ t, st, perms }: { t: Task; st: any; perms?: any[] }) {
  const stage = stageOf(t);
  const head = (tag: string, cls = "warn") => <div className="top"><span>{projectNameOf(st, t.project_id)}</span><span className={`pill ${cls} tag`}>{tag}</span><span className="age">{ago(t.state_ts)}</span></div>;
  const open = (label = "Open", tab?: "changes") => <button type="button" onClick={() => openTask(t.id, tab)}>{label}</button>;
  if (stage === "asks") {
    const p = perms?.[0];
    if (!p) return <div className="need" data-task={t.id}>{head("asks you")}<h3 className="text-balance">{t.title}</h3><div className="row">{open("Answer")}</div></div>;
    return <AskCard t={t} p={p} head={head} open={open} />;
  }
  if (stage === "held") {
    return (
      <div className="need" data-task={t.id}>{head("let it in?")}<h3 className="text-balance">{t.title}</h3>
        <div className="what">{flowOf(t).why || "It came from outside. Nothing of it runs until you have read it and let it in."}</div>
        <div className="row">{open("Read it")}</div>
      </div>
    );
  }
  if (stage === "finish") return <FinishCard t={t} st={st} head={head} open={open} />;
  if (stage === "failed") {
    return (
      <div className="need changes" data-task={t.id}>{head("turn failed", "bad")}<h3 className="text-balance">{t.title}</h3>
        <div className="what">{failWords(t.last_turn)}</div>
        <div className="row"><button className="primary need-retry" type="button" onClick={() => void retryTurn(t.id)}>Retry the turn</button>{open("Open")}</div>
      </div>
    );
  }
  // A turn a restart or a Stop cut: what it last did may be an ask already answered; what is left is a follow-up.
  const cut = turnCut(t);
  return (
    <div className="need" data-task={t.id} data-cut={cut ?? undefined}>{head(cut === "interrupted" ? "interrupted" : cut === "stopped" ? "stopped" : "your turn")}<h3 className="text-balance">{t.title}</h3>
      <div className="what">{cut ? cutWords(t) : activityWords(t.activity) || "The agent's turn ended."}</div>
      <div className="row">
        {open("Open")}
      </div>
    </div>
  );
}
// An item whose own workflow ended in a final step, its work not merged: Finish is left, and it is offered here, asked
// first as everywhere.
function FinishCard({ t, st, head, open }: { t: Task; st: any; head: (tag: string, cls?: string) => ReactNode; open: (label?: string, tab?: "changes") => ReactNode }) {
  const [dialog, finish] = useFinish();
  const base = baseOf(st, t.project_id);
  return (
    <div className="need" data-task={t.id} data-finish-left>{dialog}{head("finish it", "ok")}<h3 className="text-balance">{t.title}</h3>
      <div className="what">{finishWords(t, base)}</div>
      <div className="row">
        <button className="primary need-finish" type="button" onClick={() => void finish(t.id, base)}>{finishLabel(base)}</button>
        {open("Review", "changes")}
      </div>
    </div>
  );
}
function AskCard({ t, p, head, open }: { t: Task; p: any; head: (tag: string, cls?: string) => ReactNode; open: (label?: string, tab?: "changes") => ReactNode }) {
  const [busy, ans] = useAnswer(p.id);
  const [tag, what] = askWhat(p);
  const more = t.pending > 1 ? <div className="dim small">{`and ${t.pending - 1} more`}</div> : null;
  if (p.tool === "AskUserQuestion") return <div className="need" data-task={t.id} data-perm={p.id}>{head(tag)}<h3 className="text-balance">{t.title}</h3>{what}{more}<div className="row">{open("Answer")}</div></div>;
  // A plan is read whole, on the task's page, before work starts on it: no answer from here.
  if (p.tool === PLAN_TOOL) return <div className="need" data-task={t.id} data-perm={p.id}>{head(tag)}<h3 className="text-balance">{t.title}</h3>{what}{more}<div className="row">{open("Read the plan")}</div></div>;
  return (
    <div className="need" data-task={t.id} data-perm={p.id}>{head(tag)}<h3 className="text-balance">{t.title}</h3><AskNew p={p} />{what}<AskWrites p={p} busy={busy} ans={ans} />{more}
      <div className="row">
        <button className="primary need-allow" type="button" disabled={busy} onClick={() => ans({ decision: "allow" })}>Allow</button>
        {COMMAND_TOOLS.includes(p.tool) && !p.prefix ? null
          : <button className="need-always" type="button" disabled={busy} title={p.prefix ? `Allow commands that start with "${p.prefix}" for the rest of this task` : `Allow ${p.tool} for the rest of this task`}
            onClick={() => ans({ decision: "allow_always", ...(p.prefix ? { prefix: p.prefix } : {}) })}>{p.prefix ? `Always "${p.prefix}" here` : "Always in this task"}</button>}
        {open("Deny…")}
      </div>
    </div>
  );
}
const Empty = ({ text }: { text: string }) => <div className="empty-note">{text}</div>;
// Messages between agents held for the person (docs/messages.md), oldest first, each waiting for Release or Drop, and
// the tasks agents proposed, each waiting for Start or Dismiss.
const heldOf = (st: any): any[] => [...(st?.held_messages ?? []), ...proposalsOf(st)];
function HeldCards({ st, confirm }: { st: any; confirm: ReturnType<typeof useConfirm>[1] }) {
  return <><ProposalCards st={st} />{(st?.held_messages ?? []).map((m: any) => <HeldCard key={`m${m.id}`} m={m} confirm={confirm} onOpen={() => openTask(m.to_task, "messages")} />)}</>;
}
const startOfToday = () => { const d = new Date(); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };

// The last few entries of the record, in words, read again at most once every few seconds while the state changes.
function useHappened(st: any) {
  const q = useQuery({ queryKey: ["happened"], queryFn: () => api("GET", "/api/record?limit=8") });
  const [again] = useState(() => later(reread([["happened"]]), { ms: 3000, min: 300, mode: "throttle" }));
  useEffect(() => { if (st) again.soon(); }, [st, again]);
  useEffect(() => again.cancel, [again]);
  return q.data?.entries as any[] | undefined;
}
function Happened({ st }: { st: any }) {
  useSettingWords();
  useRecordActions();
  const entries = useHappened(st);
  return (
    <div id="happened" className="happened">
      {!entries ? null : entries.length ? [...entries].reverse().map((e) => {
        const task = /^task\/(\d+)$/.exec(e.subject ?? "")?.[1];
        const you = e.actor === "person";
        const title = task ? taskTitleOf(st, Number(task)) : "";
        const who = you ? "you" : whoWords(e);
        const words = local(actionWords(e));
        return [<span key={`t${e.seq}`} className="ts">{clockTime(e.ts)}</span>,
          <span key={`w${e.seq}`} className={`who ${you ? "you" : task ? "task" : ""} ${/problem|refus|deny/.test(e.action) ? "bad" : ""}`}>{who}</span>,
          <span key={`x${e.seq}`} className="what" title={words}>{task && title ? `${words} · ${title}` : words}</span>];
      }) : <span className="empty-note">Nothing yet.</span>}
    </div>
  );
}

// Each active goal of every organization, with where its work stands across projects: what waits on the person, what
// runs, what is open and finished, in how many projects. A row opens the goal's organization on the Goals page. None
// is shown until a goal is made.
function GoalRows({ st }: { st: any }) {
  const all = useAllGoals().data?.goals;
  useGoalsLive();
  const active = (all ?? []).filter((g) => g.ok && g.status === "active");
  if (!active.length) return null;
  const orgs = new Set(active.map((g) => g.org)).size;
  return (
    <div id="overview-goals" className="box mt-[22px]">
      <h4 className="sec">Goals · <span id="goals-n">{String(active.length)}</span></h4>
      <div className="mini-list max-w-none">{active.map((g) => {
        const r = rollUp(tasksOfGoal(st, g.org, g.id));
        const parts = [r.needs ? `${r.needs} need${r.needs === 1 ? "s" : ""} you` : "", r.running ? `${r.running} running` : "", `${r.open} open`, `${r.finished} finished`,
          `${r.projects} project${r.projects === 1 ? "" : "s"}`].filter(Boolean);
        return (
          <button key={`${g.org}/${g.id}`} type="button" className="mini" data-goal={g.id} data-org={g.org} onClick={() => go(place("goals", [g.org]))}>
            <span className={`dot ${r.needs ? "warn" : r.running ? "info" : r.open ? "" : "ok"}`}></span>
            <span className="t">{g.name}{orgs > 1 ? <span className="dim">{` · ${g.org_name}`}</span> : null}</span>
            <span className="dim goal-figures">{parts.join(" · ")}</span>
          </button>
        );
      })}</div>
    </div>
  );
}

// What waits on other tasks, in any project: each task a link says another blocks, while that one has not ended, with
// the tasks it waits on. Shown only while something waits.
export function waitsOn(st: any): Map<number, number[]> {
  const open = new Set((st?.tasks ?? []).filter((t: any) => t.state !== "merged").map((t: any) => t.id));
  const out = new Map<number, number[]>();
  for (const l of st?.links ?? []) {
    if (l.kind !== "blocks" || l.ended || !open.has(l.to)) continue;
    out.set(l.to, [...(out.get(l.to) ?? []), l.from]);
  }
  return out;
}
function Waiting({ st }: { st: any }) {
  const waits = waitsOn(st);
  if (!waits.size) return null;
  const title = (id: number) => taskTitleOf(st, id) || `task ${id}`;
  const projectOf = (id: number) => st?.tasks?.find((t: any) => t.id === id)?.project_id;
  return (
    <div id="overview-waiting" className="box mt-[22px]">
      <h4 className="sec warn">Waiting on other tasks · <span id="waiting-n">{String(waits.size)}</span></h4>
      <div className="mini-list max-w-none">{[...waits].map(([id, on]) => (
        <button key={id} type="button" className="mini" data-task={id} onClick={() => go(`task-${id}`)}>
          <span className="dot warn"></span>
          <span className="t">{title(id)}<span className="dim">{` · ${projectNameOf(st, projectOf(id))}`}</span></span>
          <span className="dim waits-on">{`waits on ${on.map((b) => `“${title(b)}”${projectOf(b) !== projectOf(id) ? ` (${projectNameOf(st, projectOf(b))})` : ""}`).join(", ")}`}</span>
        </button>
      ))}</div>
    </div>
  );
}

// Requests between goals (docs/requests.md): open ones, and those answered in the last day, each with the goal asked
// and where it stands. Shown only while there is one.
const REQ_DOT: Record<string, string> = { open: "", working: "info", needs_input: "warn", done: "ok", declined: "bad" };
const REQ_WORD: Record<string, string> = { open: "not started", working: "working", needs_input: "waits on you", done: "answered", declined: "declined" };
function Requests({ st }: { st: any }) {
  const list: any[] = st?.requests ?? [];
  if (!list.length) return null;
  return (
    <div id="overview-requests" className="box mt-[22px]">
      <h4 className="sec">Requests between goals · <span id="requests-n">{String(list.length)}</span></h4>
      <div className="mini-list max-w-none">{list.map((r) => (
        <button key={r.id} type="button" className="mini" data-request={r.id} data-task={r.to_task} data-status={r.status} onClick={() => go(`task-${r.to_task}`)}>
          <span className={`dot ${REQ_DOT[r.status] ?? ""}`}></span>
          <span className="t">{r.to_title || `task ${r.to_task}`}<span className="dim">{` · ${r.to_goal_name || r.to_goal}`}</span></span>
          <span className="dim">{`${REQ_WORD[r.status] ?? r.status} · asked by “${r.from_title || `task ${r.from_task}`}”${r.from_goal_name ? ` (${r.from_goal_name})` : ""}`}</span>
        </button>
      ))}</div>
    </div>
  );
}

const BOARD: [string, string, string][] = [["new", "Not started", ""], ["needs", "Needs you", "warn"], ["running", "Running", "info"], ["finished", "Finished today", "dim"]];
export function Overview({ el }: { el: HTMLElement }) {
  const st = useAppState();
  const [mode, setMode] = useState<"summary" | "board">("summary");
  useEffect(() => { el.classList.toggle("board-only", mode === "board"); }, [el, mode]);
  const tasks: Task[] = st?.tasks ?? [];
  const needs = useMemo(() => needsOf(st), [st]);
  const asks = useAsks(st, needs);
  const [confirmDialog, confirm] = useConfirm();
  const held = heldOf(st).length;
  const running = tasks.filter((t) => stageOf(t) === "running");
  // Every project of the person's, with tasks or not: one just added counts.
  const projects = (st?.projects ?? []).filter((p: { id: number }) => !isChatProject(st, p.id)).length;
  const hasProjects = (st?.projects ?? []).length > 0;
  const today = startOfToday();
  const col: Record<string, Task[]> = {
    new: tasks.filter((t) => stageOf(t) === "new"), needs, running,
    finished: tasks.filter((t) => t.state === "merged" && (t.state_ts ?? 0) >= today),
  };
  const name = (id: number) => projectNameOf(st, id);
  const waits = waitsOn(st);
  // Where a running item runs and as what: its project, its agent and its model, on one line.
  const sub = (t: Task) => [name(t.project_id), t.kind ? taskAgentName(st, t) : "", t.model].filter(Boolean).join(" · ");
  return (
    <>
      <div className="view-head">
        <div><h1 className="text-balance">Overview</h1><p id="overview-sum" className="dim">{st ? `${tasks.length} task${tasks.length === 1 ? "" : "s"} across ${projects} project${projects === 1 ? "" : "s"} · ${running.length} running · ${needs.length + held} need${needs.length + held === 1 ? "s" : ""} you` : ""}</p></div>
        <div className="seg" id="overview-mode" role="tablist">
          <button data-mode="summary" className={mode === "summary" ? "on" : ""} type="button" onClick={() => setMode("summary")}>Summary</button>
          <button data-mode="board" className={mode === "board" ? "on" : ""} type="button" onClick={() => setMode("board")}>Board</button>
        </div>
      </div>
      <div id="empty" className="panel welcome" hidden={!st || hasProjects}>
        <h2 className="text-balance">Your agents work, you decide</h2>
        <p className="dim">Add a project, make a task in it, and start the agent. Each task gets a git worktree and a branch of its own. The agent runs in a sandbox: it sees a copy of the worktree, and reaches the network only where the Sandbox page says.</p>
        <div className="tiles">
          <div className="tile"><b>Agents work behind a wall</b><span className="dim">Each task runs in a sandbox on a copy of your project. Its only network is a proxy you control.</span></div>
          <div className="tile"><b>You decide</b><span className="dim">Permission asks, questions and finishing come to you. Your rules say what passes without asking.</span></div>
          <div className="tile"><b>Every step is recorded</b><span className="dim">A hash-chained record you can check at any time.</span></div>
        </div>
        <div className="row"><button id="empty-add" className="primary" type="button" onClick={() => openProjectDialog()}>Add your first project</button><button id="empty-chat" type="button" onClick={() => newTask(CHAT)}>Or just ask an agent: quick chat</button><button id="empty-setup" type="button" onClick={() => openSetup()}>Go through setup</button></div>
      </div>
      <div id="no-tasks" className="mb-4 max-w-[860px]" hidden={!hasProjects || tasks.length > 0}>
        <NothingYet icon={ListTodo} title="No tasks yet" body="A task is a prompt plus a project: the agent works on a copy, you decide." label="New task" run={() => newTask()} />
      </div>
      <div id="overview-summary" hidden={!!st && !hasProjects}>
        <div id="needs-section">
          {confirmDialog}
          <h4 className="sec warn">Needs you · <span id="needs-n">{String(needs.length + held)}</span></h4>
          <div id="needs-cards" className="needs-cards">{needs.length || held ? <><HeldCards st={st} confirm={confirm} />{needs.map((t) => <NeedCard key={t.id} t={t} st={st} perms={asks[t.id]} />)}</> : <Empty text="Nothing waits on you." />}</div>
        </div>
        <GoalRows st={st} />
        <Waiting st={st} />
        <Requests st={st} />
        <div className="split">
          <div className="box">
            <h4 className="sec info">Running now · <span id="running-n">{String(running.length)}</span></h4>
            <div id="running">{running.length ? running.map((t) => (
              <div key={t.id} className="run" data-task={t.id} {...opens(t.id)}>
                <div><div className="t" title={t.title}>{t.title}</div><div className="sub" title={sub(t)}>{sub(t)}</div></div>
                <div className="act">{activityWords(t.activity) || "starting…"}</div>
                <div className="el">{ago(t.state_ts)}</div>
              </div>
            )) : <Empty text="No agent is working." />}</div>
          </div>
          <div className="box">
            <h4 className="sec">What just happened</h4>
            <Happened st={st} />
          </div>
        </div>
      </div>
      <div id="board-section" hidden={!!st && !hasProjects}>
        <h4 className="sec">All work · board view</h4>
        <div id="board" className="board">{BOARD.map(([key, title, cls]) => (
          <div key={key} className="col" data-col={key}>
            <h5 className={`sec ${cls}`}>{`${title} · ${col[key].length}`}</h5>
            {col[key].length ? col[key].map((t) => (
              <div key={t.id} className="bcard" data-task={t.id} data-stage={stageOf(t)} title={stageOf(t) === "failed" ? failWords(t.last_turn) : undefined} {...opens(t.id)}>
                <span className="k">{`${name(t.project_id)}${stageOf(t) === "failed" ? " · turn failed" : ""}${t.messages_held ? " · message held" : ""}${waits.has(t.id) ? " · waits on a task" : ""}`}</span>{t.title}
              </div>
            )) : <div className="col-empty">Nothing here</div>}
          </div>
        ))}</div>
      </div>
    </>
  );
}

export function NeedsView() {
  const st = useAppState();
  const needs = useMemo(() => needsOf(st), [st]);
  const asks = useAsks(st, needs);
  const [confirmDialog, confirm] = useConfirm();
  const held = heldOf(st).length;
  const running: Task[] = (st?.tasks ?? []).filter((t: Task) => stageOf(t) === "running");
  return (
    <>
      {confirmDialog}
      <div className="view-head"><div><h1 className="text-balance">Needs you <span id="needs-h-n" className="count warn" hidden={!needs.length && !held}>{String(needs.length + held)}</span></h1><p className="dim">Every agent that waits on you, every message between agents held for you, and every task an agent proposed, oldest first.</p></div></div>
      <div id="needs-list" className="needs-cards column">{needs.length || held ? <><HeldCards st={st} confirm={confirm} />{needs.map((t) => <NeedCard key={t.id} t={t} st={st} perms={asks[t.id]} />)}</> : <Empty text="Nothing waits on you." />}</div>
      <h4 className="sec info spaced">Running · <span id="needs-running-n">{String(running.length)}</span></h4>
      <div id="needs-running" className="mini-list">{running.length ? running.map((t) => (
        <button key={t.id} className="mini" type="button" data-task={t.id} onClick={() => go(`task-${t.id}`)}>
          <span className="dot info"></span><span className="t">{t.title}</span><span className="dim">{ago(t.state_ts)}</span>
        </button>
      )) : <Empty text="No agent is working." />}</div>
    </>
  );
}

export function TasksView() {
  const st = useAppState();
  const tasks: Task[] = st?.tasks ?? [];
  return (
    <>
      <div className="view-head"><div><h1 className="text-balance">Tasks</h1><p className="dim">Every task that is not discarded.</p></div></div>
      <div id="task-table">{!st ? null : !tasks.length ? (st.projects.length ? <NothingYet icon={ListTodo} title="No tasks yet" body="A task is a prompt plus a project: the agent works on a copy, you decide." label="New task" run={() => newTask()} />
        : <NothingYet icon={FolderGit2} title="No tasks yet" body="A task needs a project first: the folder its agent works in." label="Add a project" run={() => openProjectDialog()} />)
        : <table className="tasks">
          <thead><tr>{["task", "project", "state", "model", "check", "since"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
          <tbody>{tasks.map((t) => (
            <tr key={t.id} className="click" data-task={t.id} {...opens(t.id)}>
              <td className="t-title">{t.title}</td><td className="t-project">{projectNameOf(st, t.project_id)}</td><td className="t-state"><TaskStatePill task={t} base={baseOf(st, t.project_id)} /></td>
              <td className="t-model" data-label="model">{[t.kind ? taskAgentName(st, t) : "", t.model || "default"].filter(Boolean).join(" · ")}</td><td className="t-check"><CheckPill c={t.check} title={t.check?.current ? "on the commit the task is at" : "on an earlier commit"} /></td><td className="dim t-since">{ago(t.state_ts)}</td>
            </tr>
          ))}</tbody>
        </table>}</div>
      <h3 className="sec text-balance">Projects</h3>
      <p className="dim small">The check command is what Workroom runs itself on the files of a task's commit after each turn of the agent, in a sandbox with no network: any command that ends with 0 when the work is fine, such as tests, a linter or a build. Set or change it in the project's settings.</p>
      <div id="project-table"><ProjectTable st={st} /></div>
    </>
  );
}
