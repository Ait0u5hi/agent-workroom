// The Record page (every step, each entry chained to the one before, and whether it checks out), the table a task's
// Record tab shows too, and the Sandbox page (where agents run and what they reach).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { actionWords, detailWords, whoWords } from "../lib/recordWords";
import { CHOICE_WORDS, RULE_WORDS } from "../lib/settingWords";
import { local, when } from "../lib/words";

export function VerifyBanner({ ver, id }: { ver: any; id: string }) {
  return (
    <div className={`banner ${ver.ok ? "ok" : "bad"}`} id={id}>
      {ver.ok ? `The record checks out: ${ver.entries} entries, each chained to the one before, all ${ver.anchored} matched against the second copy.`
        : `The record does NOT check out: ${(ver.problems ?? []).map((p: any) => p.problem).join("; ")}`}
      <div className="small mono">{ver.command ?? ""}</div>
    </div>
  );
}
// The record as sentences ("You allowed Bash · Fix the login page"); each entry's own words, as written, fold out under it.
export function RecordTable({ entries }: { entries: any[] }) {
  const st = useAppState();
  const titleOf = (id: string) => st?.tasks?.find((t: any) => String(t.id) === id)?.title ?? "a task no longer listed";
  return (
    <table className="record">
      <thead><tr>{["#", "time", "who", "what"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
      <tbody>{entries.map((e) => {
        const task = /^task\/(\d+)$/.exec(e.subject ?? "")?.[1];
        const words = local(actionWords(e));
        return (
          <tr key={e.seq} data-action={e.action}>
            <td className="r-seq">{e.seq}</td><td className="r-when">{when(e.ts)}</td><td className="r-who">{whoWords(e)}</td>
            <td className="detail r-what"><details>
              <summary>{words.charAt(0).toUpperCase() + words.slice(1)}{task ? <span className="dim">{` · ${titleOf(task)}`}</span> : null}</summary>
              <div className="r-raw"><div><span className="dim">entry </span>{e.action}{e.subject ? <span className="dim">{` · ${e.subject}`}</span> : null}</div>{detailWords(e.detail)}</div>
            </details></td>
          </tr>
        );
      })}</tbody>
    </table>
  );
}

// The whole record, newest first, read afresh each time the page is opened.
export function RecordView() {
  const q = useQuery({
    queryKey: ["record-all"], refetchOnMount: "always",
    queryFn: () => Promise.all([api("GET", "/api/record?limit=500"), api("GET", "/api/record/verify")])
      .catch((e) => [{ entries: [] }, { ok: false, problems: [{ problem: e.message }] }]),
  });
  const [rec, ver] = (q.data as any[]) ?? [null, null];
  return (
    <>
      <div className="view-head"><div><h1>Record</h1><p className="dim">Every step, each entry chained to the one before.</p></div></div>
      <div id="record-all-verify">{ver ? <VerifyBanner ver={ver} id="verify-all-banner" /> : null}</div>
      <div id="record-all-body">{rec ? <RecordTable entries={[...rec.entries].reverse()} /> : null}</div>
    </>
  );
}

// Where agents run and what they reach, as the page's state says.
export function SandboxFacts() {
  const a = useAppState()?.agent ?? {};
  const r: Record<string, string> = a.rules ?? {};
  return (
    <dl className="facts">
      <dt>Agent program</dt><dd className="mono">{a.program ?? ""}</dd>
      <dt>Sandbox</dt><dd>{a.sandbox ?? ""}</dd>
      <dt>Network</dt><dd>{(a.network ?? []).length ? `only ${a.network.join(", ")}, through a proxy run for each session` : "none"}</dd>
      <dt>Sign-in</dt><dd>{a.sign_in ?? ""}</dd>
      <dt>Files</dt><dd>a copy of the task's worktree with no git metadata; what comes back is checked, then committed on the task's branch</dd>
      {Object.keys(r).length ? <><dt>Your rules</dt><dd>{Object.entries(r).map(([k, v]) => `${RULE_WORDS[`rules.${k}`]?.[0] ?? k.replaceAll("_", " ")}: ${CHOICE_WORDS[v] ?? v}`).join(" · ")}</dd></> : null}
    </dl>
  );
}
export function SandboxView() {
  return (
    <>
      <div className="view-head"><div><h1>Sandbox</h1><p className="dim">Where agents run and what they can reach. Changed in Settings.</p></div></div>
      <div id="sandbox-all"><div className="panel"><SandboxFacts /></div></div>
    </>
  );
}
