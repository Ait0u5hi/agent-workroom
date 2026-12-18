// Follow-up tasks an agent proposed (docs/messages.md, propose_task): each waits in Needs you for Start or Dismiss.
// Nothing is made or started before the person presses Start.
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { act, api } from "../lib/api";
import { isChatProject } from "../lib/chats";
import { ago } from "../lib/time";
import { toast } from "../shell/toast";
import { openTask } from "../shell/Shell";

export const proposalsOf = (st: any): any[] => st?.proposals ?? [];

export function ProposalCard({ p, st }: { p: any; st: any }) {
  const projects: any[] = (st?.projects ?? []).filter((x: any) => !isChatProject(st, x.id));
  const [project, setProject] = useState<string>(p.project_id ? String(p.project_id) : "");
  const [busy, setBusy] = useState(false);
  const from = p.from_title ? `the agent on “${p.from_title}”` : `item ${p.from_task}'s agent`;
  const start = async () => {
    if (!project) return toast("Choose the project the task belongs in first.", true);
    setBusy(true);
    const r: any = await act(() => api("POST", `/api/proposals/${p.id}/accept`, { project_id: Number(project) }));
    setBusy(false);
    if (!r) return;
    if (r.started === true) toast("Started: the task is made and its agent is at work.");
    else toast(`The task is made but did not start: ${r.started}`, true);
    openTask(r.task);
  };
  const dismiss = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/proposals/${p.id}/dismiss`), "Dismissed: no task is made.");
    setBusy(false);
  };
  return (
    <div className="need proposal" data-proposal={p.id} data-task={p.from_task}>
      <div className="top"><span>{`Proposal #${p.id}`}</span><span className="pill warn tag">{p.goal ? "request to a goal" : "proposed task"}</span><span className="age">{ago(p.ts)}</span></div>
      <h3 className="text-balance">{p.title}</h3>
      {p.goal ? <div className="proposal-goal small">{`Asks the goal “${p.goal}”${p.wait === "1" ? ", and waits for its answer" : ""}. Started, it is a task of that goal; its answer goes back to the agent that asked.`}</div> : null}
      <div className="dim small">{`Proposed by ${from}${p.project_named && String(p.project_id) !== project ? ` · it named “${p.project_named}”` : ""}`}</div>
      <pre className="msg-text">{p.prompt}</pre>
      <div className="row">
        <Select value={project} onValueChange={(v: string | null) => setProject(v ?? "")}>
          <SelectTrigger className="proposal-project max-w-md" aria-label="Project"><SelectValue placeholder="Choose a project">{projects.find((x) => String(x.id) === project)?.name ?? "Choose a project"}</SelectValue></SelectTrigger>
          <SelectContent>{projects.map((x) => <SelectItem key={x.id} value={String(x.id)}>{x.name}</SelectItem>)}</SelectContent>
        </Select>
      </div>
      <div className="row">
        <Button size="sm" className="proposal-start wb-press h-8 rounded-full px-4" type="button" disabled={busy} onClick={() => void start()}>Start it</Button>
        <Button size="sm" variant="outline" className="proposal-dismiss wb-press h-8 rounded-full px-4" type="button" disabled={busy} onClick={() => void dismiss()}>Dismiss</Button>
        <Button size="sm" variant="ghost" className="proposal-open wb-press h-8 rounded-full px-3" type="button" onClick={() => openTask(p.from_task)}>Open where it came from</Button>
      </div>
    </div>
  );
}

export function ProposalCards({ st }: { st: any }) {
  return <>{proposalsOf(st).map((p) => <ProposalCard key={`p${p.id}`} p={p} st={st} />)}</>;
}
