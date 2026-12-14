// The projects' table under Tasks: each project's folder, base branch, check command and its own settings.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { act, api } from "../lib/api";
import { loadState } from "../lib/appState";
import { queryClient } from "../lib/query";
import { CHECK_WORDS, seconds, short } from "../lib/words";
import { openProjectDialog } from "./AddProject";
import { EmptyState } from "./Cockpit";
import { openProjectSettings } from "./Settings";

// The command Workroom runs on a task's work after each turn of the agent, set per project. Any command that ends
// with 0 when the work is fine: tests, a linter, a build. Empty means no check.
// The check gets the files of the task's commit; folders named in the second box (ignored ones, such as installed
// packages) are carried in from the task's worktree.
function CheckCommandRow({ p }: { p: any }) {
  const [command, setCommand] = useState(p.check_command ?? "");
  const [prepare, setPrepare] = useState(p.check_prepare ?? "");
  const [carry, setCarry] = useState(p.check_carry ?? "");
  const same = command.trim() === (p.check_command ?? "") && prepare.trim() === (p.check_prepare ?? "") && carry.trim() === (p.check_carry ?? "");
  const save = async () => {
    const r = await act(() => api("POST", `/api/projects/${p.id}/check-command`, { command, prepare, carry }), command.trim() ? "Saved: Workroom runs it after each turn of the agent." : "Saved: no check.");
    if (r) { await loadState().catch(() => {}); void queryClient.invalidateQueries({ queryKey: ["task"] }); }
  };
  return (
    <div className="check-box">
      <div className="row check-row" title="Workroom runs this command itself on the files of a task's commit after each turn of the agent, in a sandbox with no network. A reviewer is told the result.">
        <input type="text" className="check-command mono" value={command} placeholder="check command, e.g. make test (none)" autoComplete="off" spellCheck={false} onChange={(e) => setCommand(e.target.value)} />
        <button className="check-save" type="button" disabled={same} onClick={() => void save()}>Save</button>
      </div>
      <div className="row check-row check-more">
        <input type="text" className="check-prepare mono" value={prepare} placeholder="prepare first, e.g. npm ci (none)" autoComplete="off" spellCheck={false} onChange={(e) => setPrepare(e.target.value)}
          title="A command run before the check, such as an install or a build. When it fails, the check could not run: the work was not checked, which is not the same as failing." />
        <input type="text" className="check-carry mono" value={carry} placeholder="folders it needs from the work, e.g. node_modules (none)" autoComplete="off" spellCheck={false} onChange={(e) => setCarry(e.target.value)}
          title="The check gets the files of the task's commit only. Name ignored folders it needs from the task's work, such as installed packages, separated by commas." />
      </div>
      {p.check_command ? <BaseCheckRow p={p} /> : null}
    </div>
  );
}
// The check on the project's base branch: run when a task starts from a commit not checked yet, when the check
// changes, and by hand. A base that fails already is seen before a task is blamed for it.
function BaseCheckRow({ p }: { p: any }) {
  const c = p.base_check;
  const run = async () => { if (await act(() => api("POST", `/api/projects/${p.id}/check-base`), `Checking ${p.base_branch} now.`)) await loadState().catch(() => {}); };
  let said: React.ReactNode;
  if (!c) said = <span className="dim small">{`${p.base_branch} not checked yet`}</span>;
  else {
    const [text, cls] = CHECK_WORDS[c.state] ?? [`check: ${c.state}`, ""];
    said = (
      <span className="small base-said" title={c.why || c.command}>
        <span className={`pill ${c.current || c.state === "running" ? cls : ""}`} title={c.current ? "on the commit the task is at" : "on an earlier commit"}>{`${p.base_branch}: ${text}`}</span>
        <span className="dim">{` at ${short(c.head).slice(0, 7)}${c.current ? "" : " (not its tip now)"}${c.state === "running" ? "" : ` · ${seconds(c.duration_ms)}`}`}</span>
      </span>
    );
  }
  return <div className="row base-row">{said}{c?.state === "running" ? null : <button className="check-base small" type="button" onClick={() => void run()}>{`Check ${p.base_branch}`}</button>}</div>;
}

export function ProjectTable({ st }: { st: any }) {
  if (!st) return null;
  if (!st.projects.length) return <EmptyState text="No project yet." label="Add a project" run={openProjectDialog} />;
  return (
    <table className="projects">
      <thead><tr>{["project", "folder", "base", "check command", "its own settings"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
      <tbody>{st.projects.map((p: any) => (
        <tr data-project={p.id} key={p.id}>
          <td className="p-name">{p.name}</td><td className="mono dim p-path">{p.path}</td><td className="mono p-base" data-label="base">{p.base_branch}</td>
          <td className="p-check" data-label="check command"><CheckCommandRow key={`${p.check_command}\n${p.check_prepare}\n${p.check_carry}`} p={p} /></td>
          <td className="p-own"><button className="project-settings-open" type="button" title="What this project's agents may reach and do, in place of what every project has" onClick={() => void openProjectSettings(p.id)}>
            {p.own_settings?.length ? `${p.own_settings.length} of its own` : "as every project"}</button></td>
        </tr>
      ))}</tbody>
    </table>
  );
}
