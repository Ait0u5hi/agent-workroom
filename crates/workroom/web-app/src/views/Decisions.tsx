// Decisions: what agents decided as they worked, in their own words. The count of each area, every decision that may
// not be undone easily, a random few of the rest, and how much agents decide alone in each area.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { placeName } from "../lib/chats";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { queryClient } from "../lib/query";
import { go } from "../lib/route";
import { AUTONOMY_HELP, AUTONOMY_WORDS } from "../lib/settingWords";
import { DecisionRow } from "../task/Conversation";
import { EmptyState } from "./Cockpit";

const again = () => queryClient.invalidateQueries({ queryKey: ["decisions"] });

// How much agents decide alone in each area, with what the last weeks' reversals propose. Nothing changes until the
// person picks.
function Levels({ levels, projectName }: { levels: any[]; projectName: (id: number) => string }) {
  if (!levels.length) return null;
  const setLevel = (l: any, level: string, because: string) =>
    act(() => api("POST", `/api/projects/${l.project_id}/decision-level`, { area: l.area, level, because }), `${l.area}: ${AUTONOMY_WORDS[level]}.`).then((r) => r && again());
  return (
    <section id="dec-levels"><h3>How much agents decide alone</h3>
      <p className="dim small">Set for each area of a project. Workroom proposes a change from the last 4 weeks: more room where you reversed nothing, less where you reversed much. You decide; each change is in the record.</p>
      <table className="dec-areas">
        <thead><tr>{["area", "project", "level", "decisions", "reversed", ""].map((x) => <th key={x}>{x}</th>)}</tr></thead>
        <tbody>{levels.map((l) => {
          const p = l.proposal;
          return (
            <tr key={`${l.project_id}-${l.area}`} data-area={l.area}>
              <td>{l.area}</td><td>{projectName(l.project_id)}</td>
              <td><select className="dec-level" aria-label={`Level for ${l.area}`} title={AUTONOMY_HELP[l.level]} value={l.level} onChange={(e) => void setLevel(l, e.target.value, "set by hand")}>
                {Object.entries(AUTONOMY_WORDS).map(([k, w]) => <option key={k} value={k} title={AUTONOMY_HELP[k]}>{w}</option>)}
              </select></td>
              <td>{String(l.decided)}</td><td>{String(l.reversed)}</td>
              <td className="dec-proposal">{p ? <>
                <span>{`Proposed: ${AUTONOMY_WORDS[p.level]}`}</span><span className="dim small">{` (${p.why})`}</span>{" "}
                <button className="primary dec-accept" type="button" onClick={() => void setLevel(l, p.level, `accepted a proposal: ${p.why}`)}>Accept</button>{" "}
                <button className="dec-later" type="button" onClick={() => void act(() => api("POST", `/api/projects/${l.project_id}/decision-level/put-off`, { area: l.area }), "Put off for 4 weeks.").then((r) => r && again())}>Not now</button>
              </> : null}</td>
            </tr>
          );
        })}</tbody>
      </table>
    </section>
  );
}

export function DecisionsView() {
  const st = useAppState();
  const [project, setProject] = useState("");
  const [days, setDays] = useState("7");
  const [sample, setSample] = useState("10");
  const projectName = (id: number) => placeName(st, id);
  const q = useQuery({
    queryKey: ["decisions", project, days, sample], refetchOnMount: "always",
    queryFn: () => api("GET", `/api/decisions?${new URLSearchParams({ days, sample, ...(project ? { project } : {}) })}`),
  });
  const v: any = q.data;
  const row = (x: any) => <DecisionRow key={x.id} d={x} cls="dec-row" task={{ id: x.task_id, title: x.title, ts: x.ts }} />;
  return (
    <>
      <div className="view-head"><div><h1>Decisions</h1><p className="dim">What agents decided as they worked, in their own words: every one that may not be undone easily, and a few of the rest. Each is in the record.</p></div>
        <div className="row dec-controls">
          <label className="chip-select" title="Project"><select id="dec-project" aria-label="Project" value={project} onChange={(e) => setProject(e.target.value)}>
            <option value="">Every project</option>{(st?.projects ?? []).map((p: any) => <option key={p.id} value={String(p.id)}>{p.name}</option>)}
          </select></label>
          <label className="chip-select" title="Period"><select id="dec-days" aria-label="Period" value={days} onChange={(e) => setDays(e.target.value)}>
            <option value="1">Today</option><option value="7">Last 7 days</option><option value="30">Last 30 days</option><option value="365">Last year</option>
          </select></label>
          <label className="chip-select" title="How many of the easily undone decisions to show, picked at random">Sample <select id="dec-sample" aria-label="Sample size" value={sample} onChange={(e) => setSample(e.target.value)}>
            <option value="5">5</option><option value="10">10</option><option value="25">25</option><option value="100">100</option>
          </select></label>
        </div>
      </div>
      <div id="decisions-body">{!v ? null : !Number(v.total) ? <>
        <EmptyState text="No decisions reported in this period. Agents report the choices they make as they work; set a project's areas in its settings to sort them." label="Tasks" run={() => go("tasks")} />
        <Levels levels={v.levels ?? []} projectName={projectName} />
      </> : <>
        <p className="dim">{`${v.total} decision${v.total === 1 ? "" : "s"} in this period · ${v.one_way.length} that may not be undone easily · ${v.sample.length} of the rest, picked at random.`}</p>
        <Levels levels={v.levels ?? []} projectName={projectName} />
        <h3>By area</h3>
        <table className="dec-areas">
          <thead><tr>{["area", "project", "decisions", "one-way", "reversed"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
          <tbody>{v.areas.map((a: any) => (
            <tr key={`${a.project_id}-${a.area}`}><td>{a.area}{a.named ? null : <span className="dim small" title="Not one of the project's own areas: the agent's own word"> (agent's word)</span>}</td>
              <td>{projectName(a.project_id)}</td><td>{String(a.n)}</td><td>{String(a.one_way)}</td><td>{String(a.reversed ?? 0)}</td></tr>
          ))}</tbody>
        </table>
        <h3>May not be undone easily</h3>
        {v.one_way.length ? <div id="dec-oneway">{v.one_way.map(row)}</div> : <p className="dim">None in this period.</p>}
        <h3>A sample of the rest</h3>
        {v.sample.length ? <div id="dec-sample-list">{v.sample.map(row)}</div> : <p className="dim">None in this period.</p>}
      </>}</div>
    </>
  );
}
