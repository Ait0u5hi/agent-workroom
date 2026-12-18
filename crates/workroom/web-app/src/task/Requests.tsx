// Requests between goals (docs/requests.md): work this task asked of another goal, and work another goal asked of it.
// Each line opens the other task and shows where the request stands; an answered one shows its answer. "Ask a goal"
// makes one: a task in the goal asked, in one of the organization's projects, whose answer comes back here.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { FolderGit2, Send, Target } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { Pill, type Tone } from "@/components/app/pill";
import { Field, FormDialog, Segmented, TextInput } from "@/components/app/form";
import { act, api } from "../lib/api";
import { Choose, type Option } from "../lib/Choose";
import { isChatProject } from "../lib/chats";
import { useAllGoals } from "../lib/goals";
import { queryClient } from "../lib/query";
import { go } from "../lib/route";
import { useLiveReread } from "../lib/soon";

// Where a request stands, in the page's words.
export const REQUEST_WORDS: Record<string, [string, Tone]> = {
  open: ["Not started", "muted"],
  working: ["Working", "primary"],
  needs_input: ["Waits on you", "amber"],
  done: ["Answered", "green"],
  declined: ["Declined", "red"],
};

const key = (id: number) => ["task-requests", id];
const again = (id: number) => {
  void queryClient.invalidateQueries({ queryKey: key(id) });
  void queryClient.invalidateQueries({ queryKey: ["task-links"] });
};

const titleOf = (st: any, id: number) => st?.tasks?.find((t: any) => t.id === id)?.title ?? `task ${id}`;
const goalNameOf = (st: any, id: number, fallback: string) => st?.tasks?.find((t: any) => t.id === id)?.goal_name || fallback;

export function Requests({ task, st }: { task: any; st: any }) {
  const q = useQuery<{ requests: any[] }>({ queryKey: key(task.id), queryFn: () => api("GET", `/api/tasks/${task.id}/requests`) });
  useLiveReread([key(task.id)], (e) => e.kind === "state", { ms: 400, mode: "throttle" });
  const [asking, setAsking] = useState(false);
  const list = q.data?.requests ?? [];
  const ended = ["merged", "discarded"].includes(task.state);
  return (
    <>
      <h4 className="sec">{`Requests${list.length ? ` · ${list.length}` : ""}`}</h4>
      <div id="d-requests" className="flex flex-col gap-1 text-[13px]">
        {list.map((r) => {
          const mine = r.from_task === task.id;
          const other = mine ? r.to_task : r.from_task;
          const [word, tone] = REQUEST_WORDS[r.status] ?? [r.status, "muted" as Tone];
          return (
            <div key={r.id} className="flex min-w-0 flex-col gap-1" data-request={r.id} data-status={r.status} data-side={mine ? "asked" : "asked-of"}>
              <div className="flex min-w-0 items-center gap-2">
                <span className="flex-none text-muted-foreground">{mine ? `Asked ${goalNameOf(st, r.to_task, r.to_goal)}` : "Asked by"}</span>
                <button type="button" className="link min-w-0 flex-1 truncate text-left" data-task={other} onClick={() => go(`task-${other}`)}>
                  {titleOf(st, other)}
                </button>
                <Pill tone={tone} className="request-status flex-none">{word}</Pill>
              </div>
              {mine && r.answer ? (
                <details className="request-answer">
                  <summary className="cursor-pointer text-muted-foreground">The answer</summary>
                  <pre className="msg-text">{r.answer}</pre>
                </details>
              ) : null}
            </div>
          );
        })}
        {!list.length ? <div className="dim small">{q.isPending ? "…" : "No requests. Ask another goal for work its projects do; the answer comes back here."}</div> : null}
        {!ended ? (
          <div className="mt-1">
            <Button id="request-new" size="sm" variant="outline" className="wb-press h-8 rounded-full px-3" type="button" onClick={() => setAsking(true)}>
              <Target className="size-3.5" aria-hidden="true" />Ask a goal
            </Button>
          </div>
        ) : null}
      </div>
      <AskDialog task={task} st={st} open={asking} onClose={() => setAsking(false)} />
    </>
  );
}

type Draft = { goal: string; project: string; title: string; prompt: string; wait: "wait" | "go" };
const EMPTY: Draft = { goal: "", project: "", title: "", prompt: "", wait: "wait" };

function AskDialog({ task, st, open, onClose }: { task: any; st: any; open: boolean; onClose: () => void }) {
  const [d, setD] = useState<Draft>(EMPTY);
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState("");
  const org = st?.projects?.find((p: any) => p.id === task.project_id)?.org || "default";
  const goals = (useAllGoals({ enabled: open }).data?.goals ?? []).filter((g) => g.ok && g.org === org && g.status === "active");
  const goalOptions: Option[] = goals.map((g): Option => [g.id, g.name, g.id === task.goal ? "This task's own goal" : g.about || "A goal from the Goals page"]);
  const projects: Option[] = (st?.projects ?? [])
    .filter((p: any) => !isChatProject(st, p.id) && (p.org || "default") === org)
    .map((p: any): Option => [String(p.id), p.name, p.path ?? ""]);
  const project = d.project || String(task.project_id);
  const close = () => { setD(EMPTY); setMissing(""); onClose(); };
  const send = async () => {
    if (busy) return;
    if (!d.goal) return setMissing("goal");
    if (!d.title.trim()) return setMissing("title");
    if (!d.prompt.trim()) return setMissing("prompt");
    setBusy(true);
    const name = goals.find((g) => g.id === d.goal)?.name ?? d.goal;
    const r: any = await act(() => api("POST", `/api/tasks/${task.id}/requests`, {
      goal: d.goal, project_id: Number(project), title: d.title.trim(), prompt: d.prompt.trim(), wait: d.wait === "wait",
    }), `Asked ${name}.`);
    setBusy(false);
    if (r) { again(task.id); close(); }
  };
  return (
    <FormDialog id="request-form" submitId="request-save" open={open} onOpenChange={(o) => { if (!o) close(); }} busy={busy} busyText="Asking…"
      onSubmit={() => void send()} title="Ask a goal" submit="Ask it"
      description={<>The work is a task of that goal, in the project you pick, and runs through that project's workflow. When it ends,
        what it did comes back here as the answer, and this task's agent is given it.</>}>
      <div id="request-goal-field" className="grid gap-1.5">
        {goalOptions.length ? (
          <Choose id="request-goal" name="request-goal" label="Goal" icon={Target} value={d.goal} search
            onChange={(v) => { setD({ ...d, goal: v }); setMissing(""); }} options={[["", "Pick a goal", "An active goal of this organization"], ...goalOptions]} />
        ) : <div className="dim small">This organization has no active goal. Make one on the Goals page first.</div>}
        {missing === "goal" ? <div className="text-sm text-destructive">Pick the goal to ask.</div> : null}
      </div>
      <Choose id="request-project" name="request-project" label="Project" icon={FolderGit2} value={project}
        onChange={(v) => setD({ ...d, project: v })} options={projects} />
      <Field id="request-title" label="Title" error={missing === "title" ? "Give the request a title." : null}>
        {(p) => <TextInput {...p} value={d.title} maxLength={120} autoComplete="off" placeholder="e.g. Colours for the checkout buttons"
          onChange={(e) => { setD({ ...d, title: e.target.value }); setMissing(""); }} />}
      </Field>
      <Field id="request-prompt" label="What you ask" error={missing === "prompt" ? "Say what you ask of that goal." : null}>
        {(p) => <Textarea {...p} rows={5} value={d.prompt} onChange={(e) => { setD({ ...d, prompt: e.target.value }); setMissing(""); }}
          placeholder="What the agent of that task should do, and what to answer with." />}
      </Field>
      <div id="request-wait">
        <Segmented name="request-wait" label="This task" value={d.wait} onChange={(v) => setD({ ...d, wait: v })}
          options={[{ value: "wait", label: "Waits for the answer" }, { value: "go", label: "Goes on meanwhile" }]} />
      </div>
      <div className="dim small flex items-center gap-1"><Send className="size-3" aria-hidden="true" />Nothing is sent outside Workroom: the goal's own agents do the work.</div>
    </FormDialog>
  );
}
