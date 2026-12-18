// One task: its head, the next steps, the Conversation / Review & finish / Record tabs, and the details beside them
// (behind Info on a phone). It reads the task from /api/tasks/:id and follows it on the live connection.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChatBox, type Bridge, type View } from "../chat/Composer";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { live, type LiveEvent } from "../live";
import { queryClient } from "../lib/query";
import { later, reread } from "../lib/soon";
import { hm, spentWords, timeSpent, useNow } from "../lib/time";
import { agentName, CUT_FINISH, cutWords, failWords, finishLabel, finishLeft, finishTitle, finishWords, isResting, short, seconds, stageOf, turnCut, turnFailed } from "../lib/words";
import { CheckPill } from "./pills";
import { TaskStatePill, useFinish } from "./finish";
import { cost } from "../lib/figures";
import { AskCard } from "./Asks";
import { chatView, pastTasks, reportOf, steersIn } from "./chatView";
import { AttachedChip, BlockView } from "./Conversation";
import { buildConversation, nowDoing, STREAM_KINDS, type Ev } from "./conversation";
import { Details } from "./Details";
import { FlowBar } from "./FlowBar";
import { parsePatch, ReviewPane } from "./Review";
import { RecordPane } from "./RecordPane";
import { MessagesPane, useMessages } from "./Messages";
import { Icon } from "../lib/icons";
import { carry, progress, settle, toast } from "../shell/toast";
import { go } from "../lib/route";
import { CHAT_WORDS, carryChat } from "../lib/chats";
import { useConfirm } from "@/components/workbench/confirm";

export type Tab = "session" | "changes" | "record" | "messages";

// The task, and every event of it the page has seen: what /api/tasks/:id said, and what came live since.
function useTask(id: number) {
  // The workflow lets go of an item without an event (its claim just ends), so while it says it is acting the page
  // asks again each second, or it would keep showing the item as busy and offer no outcome until something else moved.
  const q = useQuery({
    queryKey: ["task", id], queryFn: () => api("GET", `/api/tasks/${id}`),
    refetchInterval: (query) => ((query.state.data as any)?.workflow?.busy ? 1000 : false), // eslint-disable-line @typescript-eslint/no-explicit-any -- the task's shape is untyped here
  });
  const [extra, setExtra] = useState<Ev[]>([]);
  const [textBack, setTextBack] = useState<View["textBack"]>(null);
  useEffect(() => {
    const again = later(reread([["task", id]]), { ms: 100, mode: "debounce" });
    const soon = again.soon;
    const off = live.listen({
      event: (e: LiveEvent) => {
        if (e.kind === "agent_offer") return; // the state's reports change; the page's state comes again
        if (e.task_id !== id) return;
        const cached: any = queryClient.getQueryData(["task", id]);
        if (cached) {
          // The event holds what changed in the agent's report (a turn changes how full the conversation is, not
          // the list of commands): it goes over the report the page has.
          if (e.kind === "agent_report") {
            let had: any = {};
            try { had = cached.task.agent_report ? JSON.parse(cached.task.agent_report) : {}; } catch { /* an old row */ }
            queryClient.setQueryData(["task", id], { ...cached, task: { ...cached.task, agent_report: JSON.stringify({ ...had, ...e.data }) } });
          }
          if (e.kind === "queue") queryClient.setQueryData(["task", id], { ...cached, queued: e.data?.queued ?? [] });
          const roles = new Set((cached.sessions ?? []).map((s: any) => s.id));
          if (e.session_id && !roles.has(e.session_id)) soon();
        }
        if (e.kind === "note" && e.data?.text_back) setTextBack({ n: e.id, text: e.data.text_back });
        if (STREAM_KINDS.has(e.kind)) setExtra((xs) => [...xs, e as Ev]);
        if (["ask", "answer", "state", "result", "note", "check", "workflow"].includes(e.kind)) soon();
      },
      gap: again.now,
    });
    return () => { off(); again.cancel(); };
  }, [id]);
  const v: any = q.data;
  const events = useMemo(() => {
    const all = new Map<number, Ev>();
    for (const e of v?.events ?? []) all.set(e.id, e);
    for (const e of extra) all.set(e.id, e);
    return [...all.values()].sort((a, b) => a.id - b.id);
  }, [v?.events, extra]);
  return { v, events, error: q.error as Error | null, textBack };
}

// The diff of the task's branch, read again when the branch moves.
function useDiff(id: number, head: string | undefined, on: boolean) {
  return useQuery({ queryKey: ["diff", id, head ?? ""], queryFn: () => api("GET", `/api/tasks/${id}/diff`), enabled: on });
}

export function TaskView({ id, frame, want }: { id: number; frame: HTMLElement; want?: { tab: Tab; n: number } }) {
  const st = useAppState();
  const { v, events, error, textBack } = useTask(id);
  // One clock for the time worked, read again each second while the agent works: the working line and the details'
  // Runtime both count from it.
  const now = useNow(1000, v?.task?.state === "working") / 1000;
  const [tab, setTab] = useState<Tab>(want?.tab ?? "session");
  useEffect(() => { if (want) setTab(want.tab); }, [want?.n]);
  // A quick chat has no Messages tab: asked for it, the conversation shows.
  useEffect(() => { if (v?.chat && tab === "messages") setTab("session"); }, [v?.chat, tab]);
  const [info, setInfo] = useState(false);
  const [looked, setLooked] = useState<string | null>(null);
  const task = v?.task;
  const diff = useDiff(id, task?.head_sha, !!task);
  const files = useMemo(() => (diff.data ? parsePatch(diff.data.patch) : []), [diff.data]);
  const roles = useMemo(() => Object.fromEntries((v?.sessions ?? []).map((s: any) => [s.id, s.role])), [v?.sessions]);
  // An older note that the base is behind gets its button from the task's project (a quick chat has none).
  const whereProject = v?.task && !v.chat ? Number(v.task.project_id) : 0;
  const blocks = useMemo(() => buildConversation(events, roles, v?.task?.speaker, whereProject ? { project: whereProject, task: id } : undefined),
    [events, roles, v?.task?.speaker, whereProject, id]);
  const doing = useMemo(() => nowDoing(events), [events]);
  // Messages between agents: a quick chat's agent is given none. The count shows on the tab, a held one in the head too.
  const box = useMessages(id, !!task && !v?.chat).data;
  const heldN = box?.held ?? 0;

  // The frame around the task (#task) says which tab shows and whether the details are open over it (a phone).
  useEffect(() => { frame.classList.toggle("reviewing", tab === "changes"); }, [frame, tab]);
  useEffect(() => { frame.classList.toggle("info-open", info); }, [frame, info]);
  useEffect(() => {
    const close = (e: MouseEvent) => { if (e.target === frame) setInfo(false); };
    frame.addEventListener("click", close);
    return () => { frame.removeEventListener("click", close); frame.classList.remove("reviewing", "info-open"); };
  }, [frame]);

  // The reply box keeps one bridge for its life; each call goes to what this render knows.
  const latest = useRef<Bridge | null>(null);
  const bridge = useMemo<Bridge>(() => ({
    send: (t, a) => latest.current!.send(t, a), stop: () => latest.current!.stop(), queue: (q, a, b) => latest.current!.queue(q, a, b),
    config: (b, w) => latest.current!.config(b, w), files: (q) => latest.current!.files(q), ours: (n) => latest.current!.ours(n),
    tasks: (q) => latest.current!.tasks(q), summary: (n) => latest.current!.summary(n),
    usable: (n) => latest.current!.usable(n), toast: (t, b) => latest.current!.toast(t, b),
  }), []);
  // Discarding asks first, in the page's own dialog: the safe choice first, the one that removes in red.
  const [confirmDialog, confirm] = useConfirm();
  // Finish asks first too, naming the branch, the commit, the base branch and what it brings.
  const [finishDialog, finish] = useFinish();
  const taskAct = useCallback((path: string, body?: unknown, ok?: string | null) => act(() => api("POST", `/api/tasks/${id}/${path}`, body ?? {}), ok), [id]);
  // A note that says something is under way (a start, a check) goes once the task shows it began and ended: its work
  // was seen busy, and is not any more. It goes after its 4 seconds anyway, and when the person goes to another page.
  const under = useRef<{ id: number; busy: (v: any) => boolean; seen: boolean } | null>(null);
  useEffect(() => {
    const u = under.current;
    if (!u || !v) return;
    if (u.busy(v)) u.seen = true;
    else if (u.seen) { settle(u.id); under.current = null; }
  });
  const begin = async (r: Promise<unknown>, words: string, busy: (v: any) => boolean) => {
    const done = await r;
    if (done) under.current = { id: progress(words), busy, seen: false };
    return done;
  };
  const turnBusy = (x: any) => x.task?.state === "working";

  if (!v) return <div className="task-main"><div className="dim small">{error ? `The task could not be read: ${error.message}` : ""}</div></div>;
  const { project, sessions, permissions } = v;
  const running = task.state === "working";
  const ready = task.state === "idle";
  // Nothing to finish while the branch holds no change. Until the diff is read, the buttons stay as they were.
  const unchanged = !!diff.data && (diff.data.files?.length ?? 0) === 0;
  const failed = turnFailed(task);
  // The last turn was cut by a restart or a Stop: a follow-up goes on, and Finish, still offered, is not the first thing.
  const cut = turnCut(task);
  const check = v.check;
  // A quick chat: no project of the person's, so nothing to check, update or finish; it can become a task.
  const chat = !!v.chat;
  // An item on a workflow of the person's own starts by moving it to a step (the bar above says how): its plain start
  // runs the agent on the item's text where it is, outside the workflow's steps, so it is offered as that and no more.
  // A held item starts nothing until it is let in.
  const own = !!v.workflow && !v.workflow.builtin;
  const show = {
    start: task.state === "new" && !own, here: task.state === "new" && own && !v.workflow.held, stop: running, retry: failed,
    merge: !chat && ready && !unchanged,
    check: !chat && !!project.check_command && !!task.worktree && !["merged", "discarded"].includes(task.state) && check?.state !== "running",
    // While a turn runs, Update waits for it to end and happens then: no need to stop the agent or start a new task.
    update: !chat && !!task.worktree && (ready || running), discard: !running && !["merged", "discarded"].includes(task.state),
    carry: chat && task.state !== "new",
  };
  const words = {
    merge: finishLabel(project.base_branch),
    update: !running ? `Update from ${project.base_branch}`
      : task.update_after ? `Update from ${project.base_branch} waits for this turn` : `Update from ${project.base_branch} after this turn`,
    carry: "Make it a task",
  };
  // The commit the person read in Review & finish goes along, or the one this page knows of when they did not look: a merge of
  // anything else is refused.
  const merge = () => finish(id, project.base_branch, looked || task.head_sha || undefined);
  const retry = async () => {
    const last = [...(v.turns ?? [])].reverse().find((t: any) => roles[t.session_id] === "author");
    if (!last) return toast("There is no turn to try again. Send a follow-up instead.", true);
    return begin(act(() => api("POST", `/api/tasks/${id}/prompt`, { text: last.prompt })), "The turn is tried again.", turnBusy);
  };
  const actions = {
    start: () => begin(taskAct("start", {}, null), "The agent is starting in its sandbox.", turnBusy),
    here: () => begin(taskAct("start", {}, null), "The agent is starting in its sandbox, outside the workflow's steps.", turnBusy),
    stop: () => taskAct("stop", {}, "Stopped."),
    retry, merge,
    check: () => begin(taskAct("check", {}, null), "The check runs.", (x) => x.check?.state === "running"),
    // An update is done when its answer comes: the conversation says what it brought, or that the agent resolves what
    // clashed.
    update: () => taskAct("update", {}, running ? `Update from ${project.base_branch} happens when this turn ends.`
      : `Checked ${project.base_branch}: see the conversation for what changed.`),
    discard: async () => {
      const yes = await confirm({ name: chat ? "chat-discard" : "task-discard", danger: true, yes: chat ? "Discard chat" : "Discard task", no: "Keep it",
        title: chat ? "Discard this chat?" : "Discard this task?",
        body: chat ? "Its scratch folder is removed." : "Its work copy is removed. Its work stays in the project, on the task's branch (in git words), so it can still be found there." });
      if (!yes) return;
      if (await taskAct("discard", {}, chat ? "Chat discarded." : "Task discarded.")) { carry("overview"); go("overview"); }
    },
    carry: () => carryChat(id),
  };
  const button = (key: keyof typeof show, cls: string, label: string, title?: string) =>
    <button id={`act-${key}`} className={cls || undefined} type="button" hidden={!show[key]} title={title} onClick={() => void actions[key]()}>{label}</button>;
  const phoneButtons = (["start", "retry", "stop", "merge", "carry"] as const).filter((k) => show[k]);
  const phoneWords: Record<string, string> = { start: "Start the agent", retry: "Retry the turn", stop: "Stop", merge: words.merge, carry: words.carry };
  const phoneCls: Record<string, string> = { start: "primary", retry: "primary", stop: "", merge: cut ? "" : "primary", carry: "" };

  // Its own workflow ended in a final step with the work not merged: Finish is what is left, and the page says so.
  const ended = { ...task, chat };
  const toFinish = finishLeft(ended) && !failed;
  const usd = sessions.reduce((n: number, s: any) => n + (s.cost_usd || 0), 0);
  const note = isResting(task) ? `Its account reached its usage limit. Workroom starts the cut turn again by itself at ${hm(task.resumes_at)}; a message takes it over sooner.`
    : turnFailed(task) ? failWords(task.last_turn) : cut ? cutWords(task) : toFinish ? finishWords(ended, project.base_branch) : task.note && !["finished", "merged"].includes(task.note) ? task.note : "";
  const projectName = chat ? CHAT_WORDS : st?.projects?.find((p: any) => p.id === task.project_id)?.name ?? project.name;

  // The reply box: the page's own commands are the task's buttons.
  const SLASH: Record<string, keyof typeof show> = { finish: "merge", update: "update", stop: "stop", start: "start" };
  const ours = (name: string) => {
    const key = SLASH[name];
    if (!key || !show[key]) { toast(`/${name} cannot be used now.`, true); return false; }
    void actions[key](); return true;
  };
  const impl: Bridge = {
    async send(text, attachments) {
      if (!text.trim() && !attachments.length) return false;
      const slash = /^\/([\w:.-]+)\s*$/.exec(text.trim());
      if (slash && SLASH[slash[1]] && !attachments.length) return ours(slash[1]);
      const report = reportOf(st, task);
      const word = /^\/([\w:.-]+)/.exec(text.trim())?.[1];
      if (word && report?.commands && !report.commands.some((c: any) => c.name === word)) {
        toast(`There is no /${word}. Type / to see Workroom's commands and the agent's.`, true); return false;
      }
      const r: any = await taskAct("prompt", { text, attachments: attachments.length ? attachments : undefined }, null);
      if (!r) return false;
      if (r.queued_now) toast(steersIn(st, task) ? "It goes in when the agent's current step ends." : "Queued: it goes when this turn ends.");
      return true;
    },
    stop: () => void actions.stop(),
    async queue(qid, action, body) {
      const w = { now: steersIn(st, task) ? "It goes in as soon as the agent's current step ends." : running ? "Stopping this turn; your message goes next." : "Sent.", drop: "Removed.", edit: "Changed.", move: null }[action];
      return !!(await taskAct(`queued/${qid}/${action}`, body ?? {}, w));
    },
    // The model, thinking or mode picked shows at once on its button; a refusal puts the one before back and says why.
    config: async (body, w) => {
      const before: any = queryClient.getQueryData(["task", id]);
      if (before) queryClient.setQueryData(["task", id], { ...before, task: { ...before.task, ...body } });
      const r: any = await act(() => api("POST", `/api/tasks/${id}/config`, body), w);
      if (r) queryClient.setQueryData(["task", id], (old: any) => (old ? { ...old, ...r } : old));
      else if (before) queryClient.setQueryData(["task", id], (old: any) => (old ? { ...old, task: { ...old.task, ...Object.fromEntries(Object.keys(body).map((k) => [k, before.task[k]])) } } : old));
    },
    files: (q) => api("GET", `/api/tasks/${id}/files?q=${encodeURIComponent(q)}`).catch(() => null),
    tasks: (q) => pastTasks(st, id, q),
    // Built by the server from the task; a refusal says why in a toast.
    summary: (n) => api("GET", `/api/tasks/${n}/summary`).catch((e: Error) => { toast(e.message, true); return null; }),
    ours: (name) => { ours(name); },
    usable: (name) => !!SLASH[name] && show[SLASH[name]],
    toast: (text, bad) => toast(text, bad),
  };
  latest.current = impl;

  return (
    <>
      {confirmDialog}
      {finishDialog}
      <div className="task-main">
        <div className="task-head">
          <div className="crumbs"><button className="link" data-view="overview" type="button" aria-label="Overview" onClick={() => go("overview")}><span className="l-wide">Overview</span><span className="l-phone" aria-hidden="true">‹</span></button><span className="l-wide"> / </span><span id="t-key" data-id={task.id}>{projectName}</span></div>
          <h2 className="text-balance max-sm:text-nowrap" id="t-title">{task.title}</h2>
          <TaskStatePill id="t-state" task={{ ...ended, pending: permissions.length }} base={project.base_branch} />
          {heldN ? <button id="t-held" className="pill warn" type="button" title="A message between agents waits for you: release or drop it" onClick={() => setTab("messages")}>{heldN === 1 ? "message held" : `${heldN} messages held`}</button> : null}
          <button id="t-info" className="phone-only" type="button" aria-controls="details" aria-expanded={info} onClick={() => setInfo(!info)}><Icon name="info" />Info</button>
        </div>
        <div id="t-meta" className="dim small">{[projectName, usd ? `${cost(usd)} so far` : ""].filter(Boolean).join("  ·  ")}</div>
        <div id="t-note" className={`dim small${failed ? " bad" : ""}`}>{note}</div>
        <div id="t-check" className="dim small">{!project.check_command || !check ? null : <>
          <CheckPill c={check} title={`${check.command} on ${short(check.head).slice(0, 7)}`} />{check.state === "running" ? "" : ` · ${seconds(check.duration_ms)}`}{check.why ? `: ${check.why}` : ""}</>}</div>
        {chat ? null : <FlowBar id={id} task={task} flow={v.workflow} finish={toFinish && show.merge ? { words: words.merge, run: () => void actions.merge() } : undefined} />}
        <div id="t-actions" className="phone-actions" aria-label="What you can do with this task">
          {phoneButtons.map((k) => <button key={k} type="button" className={phoneCls[k] || undefined} data-for={`act-${k}`} onClick={() => void actions[k]()}>{phoneWords[k]}</button>)}
        </div>
        <div className="tabs" id="tabs">
          <button data-tab="session" className={tab === "session" ? "on" : undefined} type="button" onClick={() => setTab("session")}><span className="l-wide">Conversation</span><span className="l-phone">Chat</span></button>
          <button data-tab="changes" className={tab === "changes" ? "on" : undefined} type="button" onClick={() => setTab("changes")}><span className="l-wide">{chat ? "Files" : <>Review &amp; finish</>}</span><span className="l-phone">{chat ? "Files" : "Review"}</span> <span id="tab-changes-n" className="dim">{diff.data?.files?.length ? String(diff.data.files.length) : ""}</span></button>
          <button data-tab="record" className={tab === "record" ? "on" : undefined} type="button" onClick={() => setTab("record")}>Record</button>
          {chat ? null : <button data-tab="messages" className={tab === "messages" ? "on" : undefined} type="button" onClick={() => setTab("messages")}><span className="l-wide">Messages</span><span className="l-phone">Msgs</span> <span id="tab-messages-n" className={heldN ? "count warn" : "dim"}>{heldN ? String(heldN) : box?.messages.length ? String(box.messages.length) : ""}</span></button>}
        </div>
        <SessionPane hidden={tab !== "session"} v={v} st={st} events={events} blocks={blocks} doing={doing} projectName={projectName}
          view={chatView(st, v, textBack)} bridge={bridge} onStop={() => void actions.stop()} now={now} />
        {tab === "changes" ? <ReviewPane id={id} v={v} diff={diff.data} diffError={diff.error as Error | null} files={files} setLooked={setLooked}
          show={show} words={words} actions={actions} looked={looked} cut={!!cut} /> : <section id="pane-changes" className="review-screen" hidden />}
        {tab === "record" ? <RecordPane id={id} /> : <section id="pane-record" hidden />}
        {tab === "messages" && !chat ? <MessagesPane id={id} /> : <section id="pane-messages" hidden />}
      </div>
      <Details v={v} st={st} now={now} files={files} diffPending={diff.isPending} fileCount={diff.data?.files?.length ?? 0} onClose={() => setInfo(false)}>
        {button("start", "primary", "Start the agent")}
        {button("here", "", "Run the agent here", "Run the agent of the step the item is in on the item's own text, where it is: the step's prompt is not given. To start the workflow's work, move the item to a step that starts its agent.")}
        {button("merge", cut ? "" : "primary", words.merge, cut ? CUT_FINISH : finishTitle(project.base_branch))}
        {button("retry", "primary", "Retry the turn", "Send the failed turn's prompt again: the agent resumes its conversation")}
        {button("stop", "", "Stop")}
        {button("check", "", "Run the check", "Run the project's check command on this task's work now, in a sandbox of its own")}
        {button("update", "", words.update, running ? `When this turn ends, brings what changed in this project's local ${project.base_branch} branch since the task started into its work copy, before anything else goes to the agent. The turn is not stopped.` : `Brings what changed in this project's local ${project.base_branch} branch since the task started into its work copy (in git words: merges ${project.base_branch} into the task's branch), and checks if ${project.base_branch} is behind its remote. Where both changed the same lines, the agent is asked to resolve it.`)}
        {button("carry", "", words.carry, "Start a task on one of your projects with what was said in this chat")}
        {button("discard", "danger", "Discard", "Give this task up: its work copy is removed; its work stays in the project, on its branch.")}
      </Details>
    </>
  );
}


// The Conversation tab: the conversation, what the agent does now, what it waits on, and the reply box.
// Why an item on a workflow of the person's own has not started, as its workflow says: only a step that starts its agent
// when an item comes in (`starts`, a start_agent under on: enter) starts anything.
type FlowStepSeen = { id: string; name?: string; agent?: string | null; starts?: boolean; manual?: boolean; final?: boolean };
function waitsWords(flow: any): string {
  const step: FlowStepSeen = flow.step ?? { id: "" };
  const here = step.name || step.id || "its first step";
  const who = flow.reply_to?.name || step.agent || "";
  if (step.starts) return flow.busy ? `It is in ${here}, and its agent is starting.` : `It waits in ${here}, and its agent has not started: run the step again, or move it.`;
  if (step.agent) {
    return `It waits in ${here}. That step names ${who}, but its workflow does not start ${who} when an item comes in, so nothing runs here by itself. `
      + `Turn on “Start ${who} when an item comes in” for the step in the workflow, or run the agent here.`;
  }
  const next = ((flow.steps ?? []) as FlowStepSeen[]).find((s) => s.starts && s.manual && !s.final && s.id !== step.id);
  return next
    ? `It waits in ${here}, which starts nothing by itself. Move it to a step that starts its agent, such as ${next.name || next.id}, and that step's prompt and agent take it from there.`
    : `It waits in ${here}. No step of its workflow starts an agent by itself: move it by hand, or run the agent here.`;
}

function SessionPane({ hidden, v, st, events, blocks, doing, projectName, view, bridge, onStop, now }: {
  hidden: boolean; v: any; st: any; events: Ev[]; blocks: ReturnType<typeof buildConversation>; doing: ReturnType<typeof nowDoing>; projectName: string;
  view: View; bridge: Bridge; onStop: () => void; now: number;
}) {
  const box = useRef<HTMLDivElement>(null);
  const asks = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const task = v.task;
  const perms: any[] = v.permissions ?? [];
  const working = task.state === "working" && !perms.length;
  // A conversation read to its end stays at its end as it grows and as its box gets smaller (the working row, waiting
  // messages or a longer reply under it, a phone's keyboard), so the last message is not hidden under them.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    // Only a person scrolling (wheel, touch, a key, the scroll bar) moves it away from its end. A scroll the page's own
    // layout makes (the frame settling as the page starts, a phone's column folding away) keeps it there.
    let byHand = 0;
    const hand = () => { byHand = Date.now(); };
    // A key scrolls the conversation only where nothing takes typing: writing in the reply box is no scroll.
    const SCROLL_KEYS = new Set(["PageUp", "PageDown", "Home", "End", "ArrowUp", "ArrowDown", " "]);
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (SCROLL_KEYS.has(e.key) && !t?.closest?.("input, textarea, select, [contenteditable=true], [contenteditable='']")) hand();
    };
    const onScroll = () => {
      if (Date.now() - byHand < 1000) atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
      else if (atEnd.current) el.scrollTop = el.scrollHeight;
    };
    const hands = ["wheel", "touchstart", "touchmove", "pointerdown"] as const;
    for (const h of hands) el.addEventListener(h, hand, { passive: true });
    window.addEventListener("keydown", key);
    el.addEventListener("scroll", onScroll, { passive: true });
    // The box getting smaller, and what is in it getting taller without a new block (a reply's text laid out late, a
    // font arriving, the frame around it settling as the page starts) both keep it at its end.
    const stick = () => { if (atEnd.current) el.scrollTop = el.scrollHeight; };
    const ro = new ResizeObserver(stick);
    const watch = () => { ro.observe(el); for (const c of el.children) ro.observe(c); };
    watch();
    const mo = new MutationObserver(() => { watch(); stick(); });
    mo.observe(el, { childList: true });
    return () => {
      el.removeEventListener("scroll", onScroll); ro.disconnect(); mo.disconnect();
      for (const h of hands) el.removeEventListener(h, hand); window.removeEventListener("keydown", key);
    };
  }, []);
  useLayoutEffect(() => { const el = box.current; if (el && atEnd.current) el.scrollTop = el.scrollHeight; }, [blocks]);
  useLayoutEffect(() => { if (!hidden && box.current) { box.current.scrollTop = box.current.scrollHeight; atEnd.current = true; } }, [hidden]);
  // A new request is brought into view: where the conversation has no scroll of its own (a phone), the cards are.
  const askKey = perms.map((p) => p.id).join(",");
  useLayoutEffect(() => {
    const el = box.current;
    if (!askKey || !el) return;
    if (el.scrollHeight <= el.clientHeight + 1) asks.current?.scrollIntoView({ block: "center" });
    else el.scrollTop = el.scrollHeight;
  }, [askKey]);
  const any = events.some((e) => STREAM_KINDS.has(e.kind));
  const s = timeSpent(v, now).current;
  const who = agentName("author", task.speaker);
  const what = doing?.words === "check" ? "Workroom is running the project's check" : `${who} is ${doing?.words ?? "working"}`;
  void st;
  return (
    <section id="pane-session" className="pane-chat" hidden={hidden}>
      <div id="stream" className="chat" aria-live="polite" ref={box}>
        {v.events_cut ? <div className="cutnote">Earlier output of this task is not shown here. The Record tab has every step.</div> : null}
        {!any || task.state === "new" ? <div className="chat-empty"><p>{v.chat ? "The chat has not started. Start the agent, and it gets a scratch folder of its own in a sandbox. It will be asked:"
          : v.workflow?.held ? "It came from outside and waits for you to let it in. Nothing of it runs until you do. Read what it brought first:"
          : v.workflow?.needs_person ? `It is in ${v.workflow.step?.name || "its step"} and waits for you: ${String(v.workflow.why || "the workflow could not go on by itself").replace(/\.$/, "")}. Run the step again, or move it to another step. Its text:`
          : v.workflow && !v.workflow.builtin ? `${waitsWords(v.workflow)} Its text:`
          : "The agent has not started. Start the agent, and it gets its own branch, a copy of the project and a sandbox. It will be asked:"}</p>
          {task.prompt_attachments?.length ? <div className="sent-with" id="prompt-attachments">{task.prompt_attachments.map((a: any, i: number) => <AttachedChip key={`${i}-${a.name}`} a={a} />)}</div> : null}
          <div className="say prompt-preview">{task.prompt ?? ""}</div></div> : null}
        {blocks.map((b) => <BlockView key={b.key} b={b} />)}
      </div>
      <div id="working" className="working" role="status" hidden={!working}>
        <span className="spin" aria-hidden="true" /><span className="w-what" title={what}>{what}</span>
        <span className="w-time mono">{spentWords(s)}</span>
        <button id="working-stop" type="button" onClick={onStop}>Stop</button>
      </div>
      <div id="asks" ref={asks}>{perms.map((p) => <AskCard key={p.id} p={p} v={v} projectName={projectName} speaker={task.speaker} />)}</div>
      <div className="composer" id="composer"><ChatBox key={task.id} view={view} bridge={bridge} /></div>
      <div className="cm-hint dim small"><span><kbd>Enter</kbd> send</span><span><kbd>Shift</kbd>+<kbd>Enter</kbd> new line</span><span><kbd>/</kbd> commands</span><span><kbd>@</kbd> files and tasks</span>
        <span id="cm-hint-run">{task.state === "working" ? <><kbd>Esc</kbd> stop</> : null}</span></div>
    </section>
  );
}

export { stageOf };
