// The Record page (every step, each entry chained to the one before, and whether it checks out), the table a task's
// Record tab shows too, and the Sandbox page (what agents can and can't do, as "Before you start" says it).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { actionWords, detailWords, useRecordActions, whoWords } from "../lib/recordWords";
import { showConsent, useConsent } from "../lib/consent";
import { CHOICE_WORDS, RULE_WORDS, useSettingWords } from "../lib/settingWords";
import { ConsentBody } from "./Consent";
import { openProjectSettings, openSettings } from "./Settings";
import { local } from "../lib/words";
import { clockTime } from "../lib/time";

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
  useSettingWords();
  useRecordActions();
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
            <td className="r-seq">{e.seq}</td><td className="r-when">{clockTime(e.ts)}</td><td className="r-who">{whoWords(e)}</td>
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
      <div className="view-head"><div><h1 className="text-balance">Record</h1><p className="dim">Every step, each entry chained to the one before.</p></div></div>
      <div id="record-all-verify">{ver ? <VerifyBanner ver={ver} id="verify-all-banner" /> : null}</div>
      <div id="record-all-body">{rec ? <RecordTable entries={[...rec.entries].reverse()} /> : null}</div>
    </>
  );
}

// Where agents run and what they reach, as the page's state says.
// The sandbox in a few plain lines, for the header's popover.
export function SandboxFacts() {
  const a = useAppState()?.agent ?? {};
  const r: Record<string, string> = a.rules ?? {};
  const net: string[] = a.network ?? [];
  return (
    <dl className="facts">
      <dt>Where</dt><dd>{`On this machine, in a sandbox (${a.sandbox ?? "bubblewrap"}), on a copy of the task's files`}</dd>
      <dt>Sees</dt><dd>its copy of the project only: not your home folder, keys or other projects</dd>
      <dt>Network</dt><dd>{net.length ? `only ${net.map((x) => x.replace(/:443$/, "")).join(", ")}` : "none at all"}</dd>
      {Object.keys(r).length ? <><dt>Rules</dt><dd>{Object.entries(r).map(([k, v]) => `${RULE_WORDS[`rules.${k}`]?.[0] ?? k.replaceAll("_", " ")}: ${CHOICE_WORDS[v] ?? v}`).join(" · ")}</dd></> : null}
    </dl>
  );
}

const RULE_KEYS = ["edits", "commands", "read_commands", "other_tools"];
// How a project's agents differ from every project's, in words: each rule and the network, only where they differ.
function differences(p: any, every: any): string[] {
  const out: string[] = [];
  const mine = p.agent ?? {};
  for (const k of RULE_KEYS) {
    const a = mine.rules?.[k], b = every.rules?.[k];
    if (a && b && a !== b) out.push(`${RULE_WORDS[`rules.${k}`]?.[0] ?? k}: ${CHOICE_WORDS[a] ?? a} (every project: ${CHOICE_WORDS[b] ?? b})`);
  }
  const net = (x: string[] | undefined) => (x ?? []).map((h) => h.replace(/:443$/, "")).join(", ");
  if (net(mine.network) !== net(every.network)) out.push(`Network: ${net(mine.network) || "none at all"} (every project: ${net(every.network) || "none"})`);
  if (mine.kind && every.kind && mine.kind !== every.kind) out.push(`Runs ${mine.kind}, not ${every.kind}`);
  const own: string[] = p.own_settings ?? [];
  if (own.some((k) => k === "agent.tools" || k === "agent.extra_ro")) out.push("Its own tool folders or read-only folders");
  return out;
}

// What agents can and can't do here, as the settings are now: the same words as "Before you start", with where to
// change each part, and each project that differs.
export function SandboxView() {
  const st = useAppState();
  const c = useConsent();
  const projects: any[] = st?.projects ?? [];
  return (
    <>
      <div className="view-head"><div><h1 className="text-balance">Sandbox</h1><p className="dim">What agents can and can't do on this machine, as your settings are now. This is the text of "Before you start".</p></div></div>
      <div id="sandbox-all" className="sandbox-page">
        {c ? <div id="sandbox-consent" className={`banner ${c.accepted ? "ok" : "info"}`}>
          {c.accepted ? `You accepted this${c.accepted_at ? ` on ${new Date(c.accepted_at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })}` : ""}.${c.covered ? " Agents can do no more now than then, so it holds." : ""}`
            : <>{c.changed?.length ? `Changed since you accepted it: ${c.changed.join(", ")}. ` : ""}No agent starts until you read it again.{" "}
              <button type="button" className="link" onClick={() => showConsent()}>Read and accept</button></>}
        </div> : null}
        <div className="row wrap sandbox-change">
          <span className="dim small">Change:</span>
          <button type="button" data-change="rules" onClick={() => void openSettings("rules")}>Rules</button>
          <button type="button" data-change="network" onClick={() => void openSettings("network")}>Network</button>
          <button type="button" data-change="agent" onClick={() => void openSettings("agent")}>Agent and folders</button>
        </div>
        {c?.text ? <div className="consent-body"><ConsentBody t={c.text} /></div> : <div className="panel"><SandboxFacts /></div>}
        <div className="cs-card" id="sandbox-projects"><div className="cs-head">By project</div>
          {projects.length ? <ul className="plain">{projects.map((p) => {
            const diff = differences(p, st?.agent ?? {});
            return (
              <li key={p.id} data-project={p.id} className="sandbox-project">
                <div className="row"><b className="grow">{p.name ?? p.path}</b>
                  <button type="button" className="link" onClick={() => void openProjectSettings(p.id)}>Settings of this project</button></div>
                {diff.length ? <ul className="plain small">{diff.map((d) => <li key={d}>{d}</li>)}</ul> : <div className="dim small">As every project.</div>}
              </li>
            );
          })}</ul> : <p className="dim small">No projects yet.</p>}
        </div>
      </div>
    </>
  );
}
