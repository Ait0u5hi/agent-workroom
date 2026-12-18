// The panel beside the conversation: what the task is, where it stands, what it changed, and the wall around it. On a
// phone it opens over the task from Info.
/* eslint-disable @typescript-eslint/no-explicit-any */
import type { ReactNode } from "react";
import { CHECK_WORDS, local, restWords, short, stageOf } from "../lib/words";
import { TaskStatePill } from "./finish";
import { cost } from "../lib/figures";
import { CHAT_WORDS } from "../lib/chats";
import { runsAsName, taskAgentName } from "./chatView";
import type { DiffFile } from "./Review";
import { spentWords, timeSpent } from "../lib/time";
import { CopyText } from "@/components/app/copy";
import { Links } from "./Links";
import { Requests } from "./Requests";

// What passes without a question in this task: the person's rules, the choice made with the task, and every "always
// allow" since.
function goesAhead(task: any, rules: any, granted?: string[]) {
  const byRule = [["edits", "file edits"], ["commands", "commands"], ["other_tools", "other tools"]].filter(([k]) => rules[k] === "allow").map(([, w]) => `${w} (your rules)`);
  const reading = rules.commands !== "allow" && rules.commands !== "deny" && rules.read_commands !== "ask" ? ["commands that only read"] : [];
  const free = [...(task.mode === "accept-edits" && rules.edits !== "allow" && rules.edits !== "deny" ? ["file edits"] : []), ...byRule, ...reading, ...(granted ?? [])];
  return free.length ? free.join(", ") : "nothing: it asks first";
}

type Pair = [string, ReactNode, string?] | null | false;
function KV({ id, className, pairs }: { id: string; className: string; pairs: Pair[] }) {
  return <dl id={id} className={className}>{pairs.filter(Boolean).flatMap((p) => { const [k, v, cls] = p as [string, ReactNode, string?]; return [<dt key={`${k}-t`}>{k}</dt>, <dd key={`${k}-d`} className={cls ?? ""}>{v}</dd>]; })}</dl>;
}

export function Details({ v, st, now, files, diffPending, fileCount, onClose, children }: {
  v: any; st: any; now: number; files: DiffFile[]; diffPending: boolean; fileCount: number; onClose: () => void; children: ReactNode;
}) {
  const { task, project, sessions } = v;
  const rules = st?.agent?.rules ?? {};
  // The same clock and the same count as the working line under the conversation.
  const spent = timeSpent(v, now).total;
  const usd = sessions.reduce((n: number, s: any) => n + (s.cost_usd || 0), 0);
  // A cost no program reported (a model server of your own, an agent that names none) is unknown, not $0: the
  // reason is the server's words.
  const replyTo = v.workflow?.reply_to;
  const noCost: string = sessions.map((s: any) => s.no_cost).filter(Boolean).pop() ?? "";
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0);
  const pending = v.permissions.length;
  const ended = { ...task, pending, chat: !!v.chat };
  const stage = stageOf(ended);
  const agentWords: [string, string] = ({ asks: ["waiting on you", "warn"], held: ["waits to be let in", "warn"], failed: ["turn failed", "bad"], resting: [restWords(task), ""], running: ["working", "ok"], yours: ["your turn", "warn"], finish: ["done in its workflow", ""], ended: ["done in its workflow", ""], finished: ["finished", ""], chat: ["answered", ""], new: ["not started", ""], other: [task.state, ""] } as Record<string, [string, string]>)[stage];
  const denied = v.events.filter((e: any) => e.kind === "answer" && e.data?.decision === "deny").length;
  const a = st?.agent ?? {};
  // The places this task's own account reaches, as the server makes its sandbox: a task on a model server of the
  // person's own reaches that server, not what the program's own login does. None when the settings no longer offer
  // what the task runs as: its next turn is refused, and nothing is reached.
  const network: string[] | null = v.network === undefined ? a.network ?? [] : v.network;
  const fence: string[] = [...v.events].reverse().find((e: any) => e.kind === "note" && /^Sandbox ready/.test(e.data?.text ?? ""))?.data?.lines ?? [];
  const sees = fence.find((l) => /sees/.test(l));
  const chat = !!v.chat;
  const pill = <TaskStatePill task={ended} base={project.base_branch} />;
  const c = v.check;
  return (
    <aside id="details" className="details" aria-label="Details of this task">
      <div className="phone-only details-head"><b>Details</b><span className="grow" /><button id="details-close" className="link" type="button" onClick={onClose}>Close</button></div>
      <KV id="d-facts" className="kv" pairs={[
        ["State", pill],
        ["Project", chat ? CHAT_WORDS : project.name],
        // The goal it counts toward, as it was when the task was put in it.
        !chat && task.goal ? ["Goal", <span id="d-goal">{task.goal_name || task.goal}</span>] : null,
        !chat && task.branch ? ["Branch", task.branch, "mono small"] : null,
        // Where the task's work is on this machine, to open in an editor or a terminal: its git worktree. Gone once the
        // task is finished or discarded.
        !chat && task.worktree && !["merged", "discarded"].includes(task.state) ? ["Work copy",
          <span className="grid gap-1"><CopyText id="d-worktree" text={task.worktree} what="work copy's folder" className="mt-0.5" />
            <span className="dim small" title="In git words: the task's worktree, its branch checked out in a folder of its own">Open it in your editor or a terminal. What you change there is committed at the end of the agent's next turn; a finish takes only what is committed.</span></span>] : null,
        !chat && ["Base", `${project.base_branch}${task.base_sha ? ` @ ${short(task.base_sha).slice(0, 7)}` : ""}`, "mono small"],
        ["Agent", `${taskAgentName(st, task) ?? "the project's"}${task.kind ? " (chosen for this task)" : ""}`],
        task.agent_name ? ["Started as", task.agent_name] : null,
        // On a workflow of your own: the agent a step put on the item, and who a message written now goes to.
        task.agent_on ? ["Worked last", <span id="d-agent-on">{task.agent_on.name || task.agent_on.agent || "the item's agent"}</span>] : null,
        // The account it runs as is said too: a step with no agent of its own gives the turn to the item's, which may run
        // as another account than the step's agent that worked last.
        replyTo && !v.workflow?.builtin ? ["Messages go to", <span id="d-reply-to">{replyTo.of === "workflow" ? "this step's actions" : `${replyTo.name || "the item's agent"}${replyTo.of === "step" ? " (this step's agent)" : ""}${replyTo.account ? `, as ${runsAsName(st, task.project_id, replyTo.account)}` : ""}${replyTo.access === "read" ? ", which only reads here" : ""}`}</span>] : null,
        ["Model", task.model || "agent's default"],
        ["Goes ahead", goesAhead(task, rules, v.rules)],
        ["Runtime", <span id="d-runtime">{`${spentWords(spent)}${usd ? ` · ${cost(usd)}` : ""}`}</span>],
        !usd && noCost ? ["Cost", <span id="d-no-cost" title={noCost}>not known</span>] : null]} />
      <h4 className="sec">Status</h4>
      <KV id="d-status" className="kv mono small" pairs={[
        ["agent", agentWords[0], agentWords[1]],
        ["diff", diffPending ? "…" : files.length ? `+${add} −${del} · ${fileCount} file${fileCount === 1 ? "" : "s"}` : "no change yet"],
        !chat && ["check", !project.check_command ? "none set (the project's settings)" : !c ? "not run yet" : `${(CHECK_WORDS[c.state] ?? [c.state])[0].replace(/^check /, "")}${c.current || c.state === "running" ? "" : " (earlier commit)"}`,
          !c ? "" : c.state === "passed" && c.current ? "ok" : c.state === "running" ? "" : c.state === "passed" ? "warn" : "bad"],
        ["denied", String(denied), denied ? "bad" : ""]]} />
      {chat ? null : <Links taskId={task.id} st={st} />}
      {chat ? null : <Requests task={task} st={st} />}
      <h4 className="sec">{chat ? "Files" : "Changed so far"}</h4>
      <div id="d-files" className="files mono small">
        {files.length ? files.slice(0, 12).map((f) => <div key={f.path} className="f"><span className="p" title={f.path}>{f.path}</span><span className="add">{`+${f.add}`}</span>{f.del ? <span className="del">{`−${f.del}`}</span> : null}</div>)
          : <div className="dim">nothing yet</div>}
        {files.length > 12 ? <div className="dim">{`and ${files.length - 12} more`}</div> : null}
      </div>
      <h4 className="sec">The wall</h4>
      <div id="d-wall" className="wall">
        <div className="cell wide" title={sees ? local(sees) : ""}><div className="l">Sees</div><div className="v">{sees ? "its work copy, /usr, the loader's cache" : "a copy of the task's files"}</div></div>
        <div className="cell wide"><div className="l">Network</div><div id="d-network" className="v ">{!network ? "not known: the settings no longer offer its account" : network.length
          // Each address whole (a host and its port are not split across lines); the list breaks between them.
          ? network.map((x: string, i: number) => <span key={x}>{i ? ", " : ""}<span className="inline-block max-w-full">{x.replace(/:443$/, "")}</span></span>) : "none"}</div></div>
        <div className="cell"><div className="l">Denied</div><div className={`v ${denied ? "bad" : ""}`}>{`${denied} in this task`}</div></div>
        <div className="cell"><div className="l">Sandbox</div><div className="v ok">{a.sandbox ?? ""}</div></div>
      </div>
      <div className="grow" />
      <div className="details-actions">{children}</div>
    </aside>
  );
}
