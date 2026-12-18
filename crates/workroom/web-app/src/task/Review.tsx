// Review & finish: the change as the person reads it before finishing. The files on the left, one file's diff (or all
// of them) in the middle, the check and the record on the right, and a bar whose Finish takes the commit
// read here: a finish of any other commit is refused.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { CUT_FINISH, local, seconds, short } from "../lib/words";
import { actionWords, useRecordActions } from "../lib/recordWords";
import { CheckPill } from "./pills";
import { Markdown } from "../lib/Markdown";
import { useVerified } from "../shell/record";
import { act } from "../lib/api";
import { useConfirm } from "@/components/workbench/confirm";
import { FilePreview, previewOf } from "./Preview";

export type DiffFile = { path: string; add: number; del: number; lines: string[] };
export function parsePatch(patch?: string): DiffFile[] {
  const files: DiffFile[] = [];
  let f: DiffFile | null = null;
  for (const line of (patch ?? "").split("\n")) {
    const m = /^diff --git a\/(.*) b\/(.*)$/.exec(line);
    if (m) { f = { path: m[2], add: 0, del: 0, lines: [] }; files.push(f); continue; }
    if (!f) continue;
    f.lines.push(line);
    if (line.startsWith("+") && !line.startsWith("+++")) f.add++;
    else if (line.startsWith("-") && !line.startsWith("---")) f.del++;
  }
  return files;
}

// One file's diff with its line numbers, old and new; or every file, one after another.
function Diff({ files, file, patch }: { files: DiffFile[]; file: string | null; patch?: string }) {
  if (!patch) return <div id="diff" className="diff numbered"><div className="dim nolines">No change on the task's branch yet.</div></div>;
  const rows: ReactNode[] = [];
  const row = (cls: string, a: ReactNode, b: ReactNode, code: string) => <div key={rows.length} className={cls || undefined}><span className="ln">{a}</span><span className="ln">{b}</span><span className="code">{code}</span></div>;
  for (const f of file ? files.filter((x) => x.path === file) : files) {
    if (!file) rows.push(row("file", null, null, f.path));
    let o = 0, n = 0;
    for (const line of f.lines) {
      const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
      if (hunk) { o = Number(hunk[1]); n = Number(hunk[2]); rows.push(row("hunk", null, null, line)); continue; }
      if (/^(index |--- |\+\+\+ |new file|deleted file|similarity|rename |old mode|new mode|Binary)/.test(line)) continue;
      if (line.startsWith("+")) rows.push(row("add", null, n++, line));
      else if (line.startsWith("-")) rows.push(row("del", o++, null, line));
      else if (line.startsWith("\\")) rows.push(row("dim", null, null, line));
      else if (line !== "" || o) rows.push(row("", o++, n++, line));
    }
  }
  return <div id="diff" className="diff numbered">{rows}</div>;
}

/** Where a finish puts the work: the base branch as it is now. When it has moved on since the task started, the
 *  commit the task started from is said too, since the change shown is against that one. */
export function baseNow(diff: { base?: string; base_tip?: string }, branch: string): string {
  const from = short(diff.base ?? "").slice(0, 7);
  const tip = short(diff.base_tip ?? "").slice(0, 7);
  return tip && diff.base_tip !== diff.base ? `${branch} @ ${tip}, where it is now (the task started from ${from})` : `${branch} @ ${from}`;
}

export function ReviewPane({ id, v, diff, diffError, files, setLooked, show, words, actions, looked, cut = false }: {
  id: number; v: any; diff: any; diffError: Error | null; files: DiffFile[]; setLooked: (head: string | null) => void;
  show: Record<string, boolean>; words: Record<string, string>; actions: Record<string, () => unknown>; looked: string | null;
  // The last turn was cut by a restart or a Stop: its work is half done, and Finish is not the first thing offered.
  cut?: boolean;
}) {
  const [file, setFile] = useState<string | null>(null);
  // A file that has a preview (Markdown, a table, a picture) shows it first; its diff is one press away.
  const [raw, setRaw] = useState(false);
  useRecordActions();
  const rec = useQuery({ queryKey: ["task", id, "record6"], queryFn: () => api("GET", `/api/record?task=${id}&limit=6`).catch(() => null) });
  // What the person reads is what Finish takes.
  useEffect(() => { if (diff) setLooked(diff.head || null); }, [diff, setLooked]);
  useEffect(() => { if (file && !files.some((f) => f.path === file)) setFile(null); }, [files, file]);
  const { project } = v;
  // A quick chat has files to read and nothing to finish: no base branch and no check.
  const chat = !!v.chat;
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0);
  const count = diff?.files?.length ?? 0;
  // A session an earlier version ran a review in is not the task's agent.
  const author = v.sessions.filter((x: any) => x.role !== "reviewer").map((x: any) => x.id);
  const said = [...v.events].reverse().find((e: any) => e.kind === "say" && author.includes(e.session_id));
  const spent = (v.turns ?? []).reduce((n: number, t: any) => n + Math.max(0, (t.ended_ts || t.started_ts) - t.started_ts), 0);
  const c = v.check;
  // The last command a step of its workflow ran on the item (the tests, say), when one did.
  const ran: Ran | null = v.workflow?.command ?? null;
  const stepName = (id: string) => (v.workflow?.steps ?? []).find((x: any) => x.id === id)?.name ?? id;
  const verified = useVerified().data;
  const head = short(looked ?? "").slice(0, 7);
  const bar = (key: string, cls: string, label: string) => <button id={`fin-${key === "merge" ? "merge" : key}`} className={cls || undefined} type="button" hidden={!show[key]} onClick={() => void actions[key]()}>{label}</button>;
  return (
    <section id="pane-changes" className="review-screen">
      <div className="rv-top">
        <div className="box rv-summary">
          <div id="rv-by" className="dim small">{diff ? `Worked for ${spent < 60 ? `${Math.round(spent)}s` : `${Math.round(spent / 60)}m`} · written by the agent` : ""}</div>
          <h4>What the agent said last</h4>
          <div id="rv-said" className="say md-say">{diff ? (said?.data?.text ? <Markdown text={said.data.text} /> : "(the agent said nothing)") : ""}</div>
        </div>
        <div className="box rv-edited">
          <div><b id="rv-count">{diff ? `Edited ${count} file${count === 1 ? "" : "s"}` : ""}</b> <span id="rv-lines" className="mono small">{diff ? <><span className="add">{`+${add}`}</span> <span className="del">{`−${del}`}</span></> : null}</span></div>
          <div id="rv-short" className="mono small">{files.slice(0, 2).map((f) => <div key={f.path}>{`${f.path} +${f.add}${f.del ? ` −${f.del}` : ""}`}</div>)}{files.length > 2 ? <div className="dim">{`+${files.length - 2} more`}</div> : null}</div>
        </div>
      </div>
      {chat ? <div className="box finish-bar">
        <div className="fb-text"><div>The files the chat's agent left in its scratch folder. A chat has nothing to finish: carry it into a task on a project to work on one.</div></div>
        <div className="row">{bar("carry", "primary", words.carry)}</div>
      </div> : <div className="box finish-bar">
        <div className="fb-text">
          {cut && show.merge ? <div id="fin-cut" className="warn-text">{CUT_FINISH}</div> : null}
          <div>Finishing takes <b>the version you read</b> (its commit), not whatever comes after it.</div>
          <div id="fin-what" className="small dim">
            <div><b>{words.update}</b>{`: brings what changed in ${project.base_branch} since this task started into the task's work copy. Your project folder is not changed.`}</div>
            <div><b>Finish</b>{`: puts the task's work into ${project.base_branch} in your project folder (a git merge), and the task is done.`}</div>
          </div>
          <div id="diff-head" className="mono small dim">{diffError ? diffError.message : !diff ? "" : diff.head ? `${diff.branch} @ ${short(diff.head).slice(0, 7)} → ${baseNow(diff, project.base_branch)} · ${count} file${count === 1 ? "" : "s"} +${add} −${del}` : "The task has no worktree yet."}</div>
        </div>
        <div className="row">
          {bar("update", "", words.update)}
          {bar("merge", cut ? "" : "primary", head && show.merge ? `Finish ${head}` : words.merge)}
        </div>
        <HandOn id={id} task={v.task} />
      </div>}
      <div className="rv-grid">
        <div className="box rv-files">
          <h4 className="sec">Changes · <span id="rv-n">{String(count)}</span></h4>
          <div id="rv-files">
            <button className={`rf ${file ? "" : "on"}`} type="button" onClick={() => setFile(null)}><span className="p">All files</span></button>
            {files.map((f) => <button key={f.path} className={`rf ${file === f.path ? "on" : ""}`} type="button" title={f.path} data-file={f.path} onClick={() => setFile(f.path)}>
              <span className="p">{f.path}</span><span className="add">{`+${f.add}`}</span><span className="del">{`−${f.del}`}</span></button>)}
          </div>
        </div>
        <div className="box rv-diff">
          <div className="rv-diff-head"><span id="rv-file" className="mono">{diff?.patch ? file ?? `${files.length} file${files.length === 1 ? "" : "s"}` : ""}</span>
            {file && previewOf(file) && diff?.head ? <span className="seg rv-view" role="group" aria-label="How the file is shown">
              <button type="button" data-view="preview" className={raw ? undefined : "on"} aria-pressed={!raw} onClick={() => setRaw(false)}>Preview</button>
              <button type="button" data-view="diff" className={raw ? "on" : undefined} aria-pressed={raw} title="The lines added and taken out (the diff)" onClick={() => setRaw(true)}>Changes</button></span> : null}
            <span id="rv-cut" className="dim small">{diff?.cut ? "the patch is cut for length" : ""}</span></div>
          {file && previewOf(file) && diff?.head && !raw ? <FilePreview id={id} path={file} head={diff.head} />
            : diff ? <Diff files={files} file={file} patch={diff.patch} /> : <div id="diff" className="diff numbered" />}
        </div>
        <div className="box rv-review">
          {chat ? null : <>
          <h4 className="rv-h">How it was tested</h4>
          <div id="rv-tested" className="small">
            {ran && <WorkflowCommand ran={ran} step={stepName(ran.step)} current={ran.head === diff?.head} />}
            {!project.check_command ? (ran ? null : <div className="dim">No command tested this work: its workflow ran none, and this project has no check command. Set one in the project's settings, and Workroom runs it on the work after each turn.</div>)
              : !c ? <><div className="dim">Check </div><span className="mono">{project.check_command}</span><span className="dim">: not run yet.</span></>
              : <><div><CheckPill c={{ ...c, current: c.head === diff?.head }} /></div><div className="mono dim">{`$ ${c.command}`}</div>
                <div className="dim">{`${c.head === diff?.head ? "on the commit you read" : `on ${short(c.head).slice(0, 7)}, not the commit you read`}${c.state === "running" ? "" : ` · ${seconds(c.duration_ms)}`}${c.why ? ` · ${c.why}` : ""}`}</div>
                {c.output && c.state !== "passed" ? <pre className="step-out">{String(c.output).split("\n").slice(-12).join("\n")}</pre> : null}</>}
          </div>
          </>}
          <h4 className="rv-h spaced" id="rv-record-title">Record for this task</h4>
          <div id="rv-record" className="mono small">
            {((rec.data as any)?.entries ?? []).map((e: any) => <div key={e.seq} data-action={e.action}>{`#${e.seq} ${local(actionWords(e))}`}</div>)}
            <div className={`spaced ${verified?.ok ? "add" : "del"}`}>{verified ? (verified.ok ? "chain checks out" : "the record does NOT check out") : ""}</div>
          </div>
        </div>
      </div>
    </section>
  );
}

type Ran = { step: string; head: string; result: string; run: string[]; exit_code: number | null; duration_ms: number; why: string; output: string; ts: number };
const RAN_WORDS: Record<string, string> = { ok: "passed", failed: "failed", stopped: "stopped", "not run": "could not run" };

/** What a step of the item's workflow ran on it, as "How it was tested" says it: the command, its result, on which
 *  commit, and the end of its output when it did not pass. */
function WorkflowCommand({ ran, step, current }: { ran: Ran; step: string; current: boolean }) {
  const shown = ran.run.length >= 3 && ran.run[0] === "sh" && ran.run[1] === "-c" ? ran.run.slice(2).join(" ") : ran.run.join(" ");
  return (
    <div id="rv-workflow-command" data-result={ran.result} className="grid gap-1">
      <div>{`The step ${step} ran a command: ${RAN_WORDS[ran.result] ?? ran.result}${ran.why ? ` (${ran.why})` : ""}`}</div>
      <div className="mono dim">{`$ ${shown}`}</div>
      <div className="dim">{`${current ? "on the commit you read" : `on ${short(ran.head).slice(0, 7)}, not the commit you read`} · ${seconds(ran.duration_ms)}`}</div>
      {ran.output && ran.result !== "ok" ? <pre className="step-out">{ran.output.split("\n").slice(-12).join("\n")}</pre> : null}
    </div>
  );
}

/** Push branch and Open draft PR: for a project whose remote takes work by pull request, where Finish (a merge on this
 *  machine) is not how it lands. The commands run on this machine with the person's own git and gh sign-in, so the
 *  confirm shows them word for word first, and the server runs only what was shown (`engine/publish.rs`). Not
 *  offered for a project with no remote. */
function HandOn({ id, task }: { id: number; task: any }) {
  const on = !["new", "working", "discarded"].includes(task.state) && !!task.branch;
  const q = useQuery({ queryKey: ["publish", id, task.head_sha ?? "", task.title], queryFn: () => api("GET", `/api/tasks/${id}/publish`).catch(() => null), enabled: on });
  const [dialog, confirm] = useConfirm();
  const p: any = q.data;
  if (!on || !p?.offered) return null;
  const run = async (action: "push" | "draft_pr", lines: string[]) => {
    const yes = await confirm({
      name: `task-${action.replace("_", "-")}`, yes: action === "push" ? "Push" : "Push and open", no: "Not now",
      title: action === "push" ? `Push ${p.branch} to ${p.remote}?` : `Open a draft pull request of ${p.branch} into ${p.base}?`,
      body: <span className="grid gap-2">
        <span>{`These run on this machine, in ${p.dir}, as you would type them, with your own git${action === "push" ? "" : " and gh"} sign-in and your git hooks. Nothing is merged here. ${p.remote} is ${p.url}.`}</span>
        <span id="publish-commands" className="grid gap-1">{lines.map((l) => <code key={l} className="block whitespace-pre-wrap break-all rounded-md bg-muted px-2 py-1 font-mono text-xs text-foreground">{l}</code>)}</span>
        <span>The record keeps what ran and how it ended; the conversation says it too.</span>
      </span>,
    });
    if (!yes) return;
    await act(() => api("POST", `/api/tasks/${id}/publish`, { action, shown: lines }), action === "push" ? "The push runs: the conversation says how it ends." : "The push and the pull request run: the conversation says how they end.");
  };
  return (
    <div id="fin-publish" className="row small w-full">
      {dialog}
      <span className="dim grow">{`Does ${p.remote} take work by pull request? Hand it on there instead of finishing here.`}</span>
      <button id="fin-push" type="button" title={`Runs ${p.push.join("; ")} in the project folder, after you read it`} onClick={() => void run("push", p.push)}>Push branch…</button>
      {p.draft_pr ? <button id="fin-draft-pr" type="button" title="Pushes the branch, then opens a draft pull request with gh, after you read the commands" onClick={() => void run("draft_pr", p.draft_pr)}>Open draft PR…</button>
        : <span className="dim" title={p.no_gh}>Draft PR needs gh</span>}
    </div>
  );
}
