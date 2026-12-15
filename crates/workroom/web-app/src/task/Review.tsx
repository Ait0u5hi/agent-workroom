// Review & finish: the change as the person reads it before finishing. The files on the left, one file's diff (or all
// of them) in the middle, the check and the second agent's review on the right, and a bar whose Finish takes the commit
// read here: a finish of any other commit is refused.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState, type ReactNode, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { baseWords, seconds, short } from "../lib/words";
import { CheckPill } from "./TaskView";
import { Markdown } from "../lib/Markdown";
import { useVerified } from "../shell/record";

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

export function ReviewPane({ id, v, diff, diffError, files, setLooked, show, words, actions, looked, sendback, setSendback, sendbackRef }: {
  id: number; v: any; diff: any; diffError: Error | null; files: DiffFile[]; setLooked: (head: string | null) => void;
  show: Record<string, boolean>; words: Record<string, string>; actions: Record<string, () => unknown>; looked: string | null;
  sendback: string; setSendback: (s: string) => void; sendbackRef: RefObject<HTMLTextAreaElement | null>;
}) {
  const [file, setFile] = useState<string | null>(null);
  const rec = useQuery({ queryKey: ["task", id, "record6"], queryFn: () => api("GET", `/api/record?task=${id}&limit=6`).catch(() => null) });
  // What the person reads is what Finish takes.
  useEffect(() => { if (diff) setLooked(diff.head || null); }, [diff, setLooked]);
  useEffect(() => { if (file && !files.some((f) => f.path === file)) setFile(null); }, [files, file]);
  const { task, project } = v;
  // A quick chat has files to read and nothing to finish: no base branch, check, review or send back.
  const chat = !!v.chat;
  const ready = ["idle", "reviewed"].includes(task.state);
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0);
  const count = diff?.files?.length ?? 0;
  const author = v.sessions.filter((x: any) => x.role !== "reviewer").map((x: any) => x.id);
  const said = [...v.events].reverse().find((e: any) => e.kind === "say" && author.includes(e.session_id));
  const spent = (v.turns ?? []).reduce((n: number, t: any) => n + Math.max(0, (t.ended_ts || t.started_ts) - t.started_ts), 0);
  const r = v.review ?? null;
  const c = v.check;
  const running = task.state === "reviewing";
  const verified = useVerified().data;
  const head = short(looked ?? "").slice(0, 7);
  const bar = (key: string, cls: string, label: string) => <button id={`fin-${key === "merge" ? "merge" : key}`} className={cls || undefined} type="button" hidden={!show[key]} onClick={() => void actions[key]()}>{label}</button>;
  return (
    <section id="pane-changes" className="review-screen">
      <div className="rv-top">
        <div className="box rv-summary">
          <div id="rv-by" className="dim small">{diff ? `Worked for ${spent < 60 ? `${Math.round(spent)}s` : `${Math.round(spent / 60)}m`} · written by the agent${chat ? "" : r ? ", checked by the reviewer" : ", not reviewed yet"}` : ""}</div>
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
          <div>Finishing takes <b>the commit you read</b>, not whatever the branch is at later.</div>
          <div id="diff-head" className="mono small dim">{diffError ? diffError.message : !diff ? "" : diff.head ? `${diff.branch} @ ${short(diff.head).slice(0, 7)} → ${project.base_branch} @ ${short(diff.base).slice(0, 7)} · ${count} file${count === 1 ? "" : "s"} +${add} −${del}` : "The task has no worktree yet."}</div>
        </div>
        <div className="row">
          <button id="fin-sendback" type="button" hidden={!ready} onClick={() => { sendbackRef.current?.focus(); sendbackRef.current?.scrollIntoView({ block: "center" }); }}>Send back…</button>
          {bar("update", "", words.update)}
          {bar("anyway", "", words.anyway)}
          {bar("merge", "primary", head && show.merge ? `Finish ${head}` : words.merge)}
        </div>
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
          <div className="rv-diff-head"><span id="rv-file" className="mono">{diff?.patch ? file ?? `${files.length} file${files.length === 1 ? "" : "s"}` : ""}</span><span id="rv-cut" className="dim small">{diff?.cut ? "the patch is cut for length" : ""}</span></div>
          {diff ? <Diff files={files} file={file} patch={diff.patch} /> : <div id="diff" className="diff numbered" />}
        </div>
        <div className="box rv-review">
          {chat ? null : <>
          <h4 className="rv-h">How it was tested</h4>
          <div id="rv-tested" className="small">
            {!project.check_command ? <div className="dim">No check command for this project. Set one in Tasks, under Projects, and Workroom runs it on the work after each turn.</div>
              : !c ? <><div className="dim">Check </div><span className="mono">{project.check_command}</span><span className="dim">: not run yet.</span></>
              : <><div><CheckPill c={{ ...c, current: c.head === diff?.head }} /></div><div className="mono dim">{`$ ${c.command}`}</div>
                <div className="dim">{`${c.head === diff?.head ? "on the commit you read" : `on ${short(c.head).slice(0, 7)}, not the commit you read`}${c.state === "running" ? "" : ` · ${seconds(c.duration_ms)}`}${c.why ? ` · ${c.why}` : ""}`}</div>
                {baseWords(c, v.base_check) ? <div className="base-words">{baseWords(c, v.base_check)}</div> : null}
                {c.output && c.state !== "passed" ? <pre className="step-out">{String(c.output).split("\n").slice(-12).join("\n")}</pre> : null}</>}
          </div>
          <div className="row spaced"><h4 className="rv-h">Second-agent review</h4>
            <span id="rv-verdict" className={`pill ${r ? (r.verdict === "approve" && r.current ? "ok" : "bad") : ""}`}>{r ? (r.verdict === "approve" ? "approve" : r.verdict === "request_changes" ? "changes asked" : "no verdict") : running ? "reviewing" : "not yet"}</span></div>
          <div id="review-body">
            {!r ? <>
              <div className="dim small">{running ? "A second agent is reviewing the change now. Its output is in the conversation." : "No review yet. A review is a second agent in its own sandbox: it gets the change and may only read."}</div>
              {running || !show.review ? null : <button className="spaced" type="button" onClick={() => void actions.review()}>Ask for review</button>}
            </> : <>
              {r.current ? null : <div className="banner bad" id="review-stale">{`This review is of an earlier state of the change (commit ${short(r.head).slice(0, 7) || "unknown"}). The change has moved on since, so the review does not cover it: review again before you finish.`}</div>}
              <div className="dim small" id="review-verdict">{r.verdict === "approve" ? "The reviewer approves." : r.verdict === "request_changes" ? "The reviewer asks for changes." : "The review ended without a verdict."}</div>
              <div className="review-text md-say">{r.summary ? <Markdown text={r.summary} /> : "(the reviewer wrote nothing)"}</div>
            </>}
          </div>
          <label className="field spaced">Send back with a note<textarea id="sendback-note" ref={sendbackRef} placeholder="What the author should change (optional)" value={sendback} onChange={(e) => setSendback(e.target.value)} /></label>
          <button id="act-sendback" className="wide-btn" type="button" disabled={!ready} onClick={() => void actions.sendback()}>Send back to the agent</button>
          </>}
          <h4 className="rv-h spaced" id="rv-record-title">Record for this task</h4>
          <div id="rv-record" className="mono small">
            {((rec.data as any)?.entries ?? []).map((e: any) => <div key={e.seq}>{`#${e.seq} ${e.action}`}</div>)}
            <div className={`spaced ${verified?.ok ? "add" : "del"}`}>{verified ? (verified.ok ? "chain checks out" : "the record does NOT check out") : ""}</div>
          </div>
        </div>
      </div>
    </section>
  );
}
