// The projects' table under Tasks: each project's folder, base branch, check command and its own settings.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { act, api } from "../lib/api";
import { loadState } from "../lib/appState";
import { queryClient } from "../lib/query";
import { openProjectDialog } from "./AddProject";
import { FolderGit2 } from "lucide-react";
import { NothingYet } from "@/components/app/nothing-yet";
import { Switch } from "@/components/ui/switch";
import { openProjectSettings } from "./Settings";

// The command Workroom runs on a task's work after each turn of the agent, set per project. Any command that ends
// with 0 when the work is fine: tests, a linter, a build. Empty means no check. "Only when asked" leaves it to the
// task's Run the check, for a check that takes long or is wanted only before the work goes on.
// The check gets the files of the task's commit; folders named in the second box (ignored ones, such as installed
// packages) are carried in from the task's worktree.
function CheckCommandRow({ p }: { p: any }) {
  const [command, setCommand] = useState(p.check_command ?? "");
  const [prepare, setPrepare] = useState(p.check_prepare ?? "");
  const [carry, setCarry] = useState(p.check_carry ?? "");
  const [asked, setAsked] = useState(p.check_when === "asked");
  const same = command.trim() === (p.check_command ?? "") && prepare.trim() === (p.check_prepare ?? "") && carry.trim() === (p.check_carry ?? "")
    && asked === (p.check_when === "asked");
  const save = async () => {
    const r = await act(() => api("POST", `/api/projects/${p.id}/check-command`, { command, prepare, carry, when: asked ? "asked" : "turn" }),
      !command.trim() ? "Saved: no check." : asked ? "Saved: Workroom runs it when you ask, with Run the check on a task." : "Saved: Workroom runs it after each turn of the agent.");
    if (r) { await loadState().catch(() => {}); void queryClient.invalidateQueries({ queryKey: ["task"] }); }
  };
  return (
    <div className="check-box">
      <div className="row check-row" title="Workroom runs this command itself on the files of a task's commit after each turn of the agent, in a sandbox with no network.">
        <input type="text" className="check-command mono" aria-label="Check command" value={command} placeholder="check command, e.g. make test (none)" autoComplete="off" spellCheck={false} onChange={(e) => setCommand(e.target.value)} />
        <button className="check-save" type="button" disabled={same} onClick={() => void save()}>Save</button>
      </div>
      <div className="row check-row check-more">
        <input type="text" className="check-prepare mono" aria-label="Prepare first" value={prepare} placeholder="prepare first, e.g. npm ci (none)" autoComplete="off" spellCheck={false} onChange={(e) => setPrepare(e.target.value)}
          title="A command run before the check, such as an install or a build. When it fails, the check could not run: the work was not checked, which is not the same as failing." />
        <input type="text" className="check-carry mono" aria-label="Folders it needs from the work" value={carry} placeholder="folders it needs from the work, e.g. node_modules (none)" autoComplete="off" spellCheck={false} onChange={(e) => setCarry(e.target.value)}
          title="The check gets the files of the task's commit only. Name ignored folders it needs from the task's work, such as installed packages, separated by commas." />
        <label className="check-when dim small" title="Off: Workroom runs the check after each turn of the agent that committed work. On: only when you ask, with Run the check on a task.">
          <Switch size="sm" className="check-asked" checked={asked} onCheckedChange={(on) => setAsked(on)} aria-label="Run the check only when asked" />only when asked</label>
      </div>
    </div>
  );
}

export function ProjectTable({ st }: { st: any }) {
  if (!st) return null;
  if (!st.projects.length) return <NothingYet icon={FolderGit2} title="No project yet" body="A project is a folder agents work in, on copies of their own." label="Add a project" run={openProjectDialog} />;
  return (
    <table className="projects">
      <thead><tr>{["project", "folder", "base", "check command", "its own settings"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
      <tbody>{st.projects.map((p: any) => (
        <tr data-project={p.id} key={p.id}>
          <td className="p-name">{p.name}</td><td className="mono dim p-path">{p.path}</td><td className="mono p-base" data-label="base">{p.base_branch}</td>
          <td className="p-check" data-label="check command"><CheckCommandRow key={`${p.check_command}\n${p.check_prepare}\n${p.check_carry}\n${p.check_when}`} p={p} /></td>
          <td className="p-own"><button className="project-settings-open" type="button" title="What this project's agents may reach and do, in place of what every project has" onClick={() => void openProjectSettings(p.id)}>
            {p.own_settings?.length ? `${p.own_settings.length} of its own` : "as every project"}</button></td>
        </tr>
      ))}</tbody>
    </table>
  );
}
