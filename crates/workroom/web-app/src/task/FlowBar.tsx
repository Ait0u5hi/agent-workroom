// Where an item stands in a workflow of the person's own, and what the person can do there: choose one of the step's
// outcomes (with a reason for the next agent, if they like), run the step once more when its agent could not start or
// its command failed, move the item to another step, or let in an item that came from outside. Each is one request of
// the API (docs/workflows.md); Workroom adds no step of its own.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { ArrowRight, CircleAlert, GitMerge, Hand, Play, RotateCw, Workflow as WorkflowIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { Picker } from "@/components/workbench/picker";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { CATEGORY_DOT, workflowPlace } from "../lib/workflows";

type FlowStep = { id: string; name: string; category: string; manual: boolean; final: boolean; agent?: string | null; starts?: boolean };

const RUNNING_WORDS: Record<string, string> = {
  start_agent: "its agent is working", run_command: "it runs a command", actions: "it carries out the step's actions",
};

// The words a step offers the person, as buttons: choosing one asks for an optional reason (the next agent is told
// it), then sends `POST /api/tasks/N/outcome`. The item's page and a board card's panel both offer them so.
export function Choices({ id, ids, offered, name, strong, busy, onChosen, className }: {
  id: number; ids: string; offered: { word: string; to: string }[]; name: (step: string) => string; strong?: boolean; busy?: boolean;
  onChosen?: () => void; className?: string;
}) {
  const [choosing, setChoosing] = useState<{ word: string; to: string } | null>(null);
  const [reason, setReason] = useState("");
  const [sending, setSending] = useState(false);
  const choose = async () => {
    if (!choosing) return;
    setSending(true);
    const r = await act(() => api("POST", `/api/tasks/${id}/outcome`, { word: choosing.word, message: reason.trim() || undefined }), `${choosing.word}: on to ${name(choosing.to)}.`)
      .finally(() => setSending(false));
    if (r) { setChoosing(null); setReason(""); onChosen?.(); }
  };
  return (
    <>
      {offered.map((o) => (
        <Button key={o.word} data-outcome={o.word} size="sm" variant={strong ? "default" : "outline"} className={cn("wb-press h-8 rounded-full font-mono text-xs", className)}
          disabled={busy || sending} onClick={() => { setReason(""); setChoosing(o); }}
          title={`Choose ${o.word}: the item goes on to ${name(o.to)}`}>
          {o.word}<ArrowRight className="size-3.5" aria-hidden /><span className="font-sans">{name(o.to)}</span>
        </Button>
      ))}
      <Dialog open={choosing !== null} onOpenChange={(o: boolean) => { if (!o) setChoosing(null); }}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Choose <span className="font-mono">{choosing?.word}</span>?</DialogTitle>
            <DialogDescription>The item goes on to {choosing ? name(choosing.to) : ""}, as if the step had reported it.</DialogDescription>
          </DialogHeader>
          <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void choose(); }}>
            <div className="grid gap-1.5">
              <Label htmlFor={`${ids}-reason`}>Why (optional)</Label>
              <Textarea id={`${ids}-reason`} rows={3} value={reason} autoFocus onChange={(e) => setReason(e.target.value)}
                placeholder="The next agent is told this." />
            </div>
            <DialogFooter className="gap-2">
              <Button type="button" variant="outline" onClick={() => setChoosing(null)}>Cancel</Button>
              <Button id={`${ids}-choose`} type="submit" disabled={sending}>Choose {choosing?.word}</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </>
  );
}

export function FlowBar({ id, task, flow, finish }: { id: number; task: any; flow: any; finish?: { words: string; run: () => void } }) {
  const [busyHere, setBusyHere] = useState(false);
  if (!flow || flow.builtin) return null;
  // The workflow, at the step the item is in, on the Workflows page of the organization the item was made in: it
  // keeps that one's workflow when its project moves to another (empty: the built-in one, from before there were).
  const org: string = task.org || "default";
  const there = `#${workflowPlace(org, flow.id, { step: flow.step?.id })}`;
  const steps: FlowStep[] = flow.steps ?? [];
  const name = (sid: string) => steps.find((s) => s.id === sid)?.name || sid;
  const open = !["merged", "discarded"].includes(task.state);
  const working = task.state === "working";
  const idle = open && !flow.busy && !working;
  // An outcome is chosen while nothing runs on the item: the program refuses one while a turn runs, whoever began it.
  const offered: { word: string; to: string }[] = idle ? flow.offered ?? [] : [];
  const moveTo = steps.filter((s) => s.manual && s.id !== flow.step?.id);
  const asked = flow.waiting && !flow.needs_person && !flow.held;
  // An item not started yet starts by moving to a step: the first one in the file that a person may move it to and
  // that starts its agent when an item comes in is offered as the start. A step with an agent that nothing starts is
  // not: moving there would start nothing. The others stay in Move to.
  const first = task.state === "new" && idle && !flow.held ? moveTo.find((s) => !!s.starts && !s.final) : undefined;
  const run = async (fn: () => Promise<unknown>, ok: string) => {
    setBusyHere(true);
    try { return await act(fn, ok); } finally { setBusyHere(false); }
  };
  const again = () => run(() => api("POST", `/api/tasks/${id}/move`, { step: flow.step.id, again: true }), `${flow.step.name || flow.step.id} runs again.`);
  const move = (to: string) => run(() => api("POST", `/api/tasks/${id}/move`, { step: to }), `Moved to ${name(to)}.`);
  const release = () => run(() => api("POST", `/api/tasks/${id}/release`), "Let in: its first step runs.");

  let status: { tone: "live" | "warn" | "bad" | "quiet"; text: string } | null = null;
  if (flow.busy) status = { tone: "live", text: `In this step ${RUNNING_WORDS[flow.running?.action] ?? "the workflow is acting"}.` };
  else if (flow.held) status = { tone: "warn", text: flow.why || "It came from outside and waits for you to let it in." };
  else if (flow.needs_person) status = { tone: "bad", text: flow.why || "The workflow could not go on by itself." };
  else if (asked) status = { tone: "warn", text: flow.why || "The step waits for you: choose an outcome or move it." };
  // A final step ends the workflow, not the work: what is left is the person's Finish, which no step does.
  else if (finish) status = { tone: "warn", text: `The workflow ended in ${flow.step?.name || flow.step?.id}. What is left is yours: Finish merges the work, if you want it.` };

  return (
    <section id="t-flow" className="kit mt-2 flex flex-col gap-2 rounded-xl border bg-card p-3" aria-label="Where this item is in its workflow">
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        <WorkflowIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden />
        <span className="text-muted-foreground">Step</span>
        <span className={cn("size-2 shrink-0 rounded-full", CATEGORY_DOT[flow.step?.category] ?? "bg-muted-foreground")} aria-hidden />
        <a id="t-flow-step" href={there} className="min-w-0 truncate font-medium hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          title="Open this step in its workflow">{flow.step?.name || flow.step?.id || "not in a step"}</a>
        <a href={`#${workflowPlace(org, flow.id)}`} className="font-mono text-xs text-muted-foreground hover:text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          title="Open its workflow">{flow.id}</a>
      </div>
      {status && (
        <p id="t-flow-why" className={cn("m-0 flex items-start gap-1.5 text-sm",
          status.tone === "bad" ? "text-destructive" : status.tone === "warn" ? "text-foreground" : "text-muted-foreground")}>
          {status.tone === "bad" ? <CircleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
            : status.tone === "warn" ? <Hand className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden />
            : <span className="mt-1.5 size-2 shrink-0 rounded-full bg-primary wb-live" aria-hidden />}
          <span className="min-w-0 break-words">{status.text}</span>
        </p>
      )}
      {open && (flow.held || offered.length > 0 || flow.can_run_again || (idle && moveTo.length > 0) || finish) && (
        <div className="flex flex-wrap items-center gap-2">
          {first && (
            <Button id="t-flow-start" size="sm" className="wb-press h-8 rounded-full" disabled={busyHere}
              title={`Move the item to ${first.name || first.id}: that step's prompt and agent take it from there`} onClick={() => void move(first.id)}>
              <Play />Start: move to {first.name || first.id}
            </Button>
          )}
          {flow.held && (
            <Button id="t-flow-release" size="sm" className="wb-press h-8 rounded-full" disabled={busyHere} onClick={() => void release()}><Play />Let it in</Button>
          )}
          {finish && (
            <Button id="t-flow-finish" size="sm" className="wb-press h-8 rounded-full" title="Merge the task's branch into the base branch: you are asked first" onClick={finish.run}>
              <GitMerge />{finish.words}
            </Button>
          )}
          {!flow.held && <Choices id={id} ids="t-flow" offered={offered} name={name} strong={!!asked} busy={busyHere} />}
          {!flow.held && !asked && !first && flow.can_run_again && (
            <Button id="t-flow-again" size="sm" variant={flow.needs_person ? "default" : "outline"} className="wb-press h-8 rounded-full" disabled={busyHere}
              title="Enter this step once more: its prompt, its agent and its actions, as when the item first came in" onClick={() => void again()}>
              <RotateCw />Run this step again
            </Button>
          )}
          {!flow.held && idle && moveTo.length > 0 && (
            <div id="t-flow-move" className="w-44">
              <Picker name="t-flow-move" label="Move to" placeholder="Move to…" value=""
                options={moveTo.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }))}
                onChange={(to) => void move(to)} />
            </div>
          )}
        </div>
      )}
    </section>
  );
}
