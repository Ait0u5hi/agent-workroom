import { useEffect, useState, type ReactNode } from "react";
import { ArrowRight, CircleAlert, Flag, Plus, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { cn } from "@/lib/utils";
import { CATEGORY_DOT, CATEGORY_WORDS, saidLine, type Said } from "../../lib/workflows";
import { CATEGORIES, FOLLOWS, final, has, idleSteps, plain, STARTS, type Step } from "../../lib/workflowText";
import { StepPrompt } from "./PromptDialog";

// What the person edits of one step, and what the step does, said in words. Keys the panel has no field for
// (access, show, actions) are shown here and changed in the text. The prompt is picked here, and its file written.
// The two actions that make a step's agent work (start it when an item comes in; follow the word it reports) are
// switches here while each is all its list holds: nothing else starts an agent (docs/workflows.md).

const TRIGGERS: Record<string, string> = {
  enter: "When an item comes in", turn_end: "When its agent's turn ends", comment: "When you write to the item",
  children_done: "When the items it made have all ended", unblocked: "When every task that blocks it has ended",
};

function actionWords(a: unknown, nameOf: (id: string) => string): string {
  if (typeof a === "string") {
    return ({ start_agent: "start the step's agent", use_outcome: "follow the outcome that was reported", wait_for_person: "wait for you" } as Record<string, string>)[a] ?? a;
  }
  if (a && typeof a === "object") {
    const o = a as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    if (typeof o.move_to === "string") return `move to ${nameOf(o.move_to)}`;
    if (o.run_command) {
      const run = Array.isArray(o.run_command.run) ? o.run_command.run.join(" ") : "";
      return `run “${run}”${o.run_command.timeout ? ` (at most ${o.run_command.timeout} s)` : ""}`;
    }
    if (Array.isArray(o.create_items)) {
      const titles = o.create_items.map((i: { title?: string }) => i?.title).filter(Boolean);
      return `make ${o.create_items.length} item${o.create_items.length === 1 ? "" : "s"}${titles.length ? `: ${titles.join(", ")}` : ""}`;
    }
  }
  return JSON.stringify(a);
}

function Field({ label, htmlFor, children, hint }: { label: string; htmlFor?: string; children: ReactNode; hint?: ReactNode }) {
  return (
    <div className="grid grid-cols-1 gap-1.5">
      <Label htmlFor={htmlFor} className="text-xs font-semibold text-muted-foreground">{label}</Label>
      {children}
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  );
}

// A text field that changes the text when the person leaves it or presses Enter, not with each letter.
function Commit({ id, value, onCommit, label, mono, disabled }: { id: string; value: string; onCommit: (v: string) => void; label: string; mono?: boolean; disabled?: boolean }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const done = () => { if (v.trim() !== value) onCommit(v.trim()); };
  return (
    <Input id={id} aria-label={label} value={v} disabled={disabled} className={cn("h-9", mono && "font-mono text-xs")}
      onChange={(e) => setV(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); done(); } }} />
  );
}

export function StepPanel({ org, workflow, step, steps, start, agents, readOnly, problems, onName, onKey, onAction, onStart, onOutcome, onRename, onDrop, onAddOutcome, onRemove, onClose }: {
  org: string; workflow: string; step: Step; steps: Step[]; start: string; agents: PickOption[]; readOnly: boolean; problems: Said[];
  onName: (v: string) => void; onKey: (key: string, v: unknown) => void; onStart: () => void;
  onAction: (a: typeof STARTS | typeof FOLLOWS, on: boolean) => void;
  onOutcome: (word: string, to: string) => void; onRename: (word: string, to: string) => void; onDrop: (word: string) => void;
  onAddOutcome: () => void; onRemove: () => void; onClose?: () => void;
}) {
  const nameOf = (id: string) => steps.find((s) => s.id === id)?.name || id;
  const targets: PickOption[] = steps.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }));
  const outcomes = Object.entries(step.outcomes ?? {});
  // A switch for each of the two actions where it is the whole of its list; any other list is shown in words below.
  const switches = final(step) ? [] : [STARTS, FOLLOWS].filter((a) => plain(step, a));
  const on = Object.entries(step.on ?? {}).filter(([t]) => !switches.some((a) => a.trigger === t));
  const idle = idleSteps([step]).length > 0;
  const agentName = step.agent ? agents.find((a) => a.value === step.agent)?.label ?? step.agent : "";
  const facts: [string, ReactNode][] = [];
  if (step.access) facts.push(["The agent may", step.access === "read" ? "only read the work" : "change the work"]);
  if (step.show?.length) facts.push(["Its agent is also shown", step.show.map((s) => ({ diff: "the change", last_message: "the last agent's message", command_output: "the last command's output" } as Record<string, string>)[s] ?? s).join(", ")]);
  if (step.max_visits !== undefined) facts.push(["At most", <span className="wb-num">{step.max_visits} visits by the workflow</span>]);
  if (step.on_cap) facts.push(["Then it goes to", nameOf(step.on_cap)]);
  return (
    <div className="flex flex-col gap-5" data-panel="step">
      <div className="flex items-start gap-2">
        <span aria-hidden className={cn("mt-2 size-2.5 shrink-0 rounded-full", CATEGORY_DOT[step.category] ?? "bg-muted-foreground")} />
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-balance font-display text-lg font-bold tracking-tight">{step.name || step.id}</h2>
          <p className="font-mono text-xs text-muted-foreground">{step.id}</p>
        </div>
        {onClose && <Button variant="ghost" size="icon" aria-label="Close the step" onClick={onClose}><X /></Button>}
      </div>
      {problems.length > 0 && (
        <ul role="alert" className="grid gap-1 rounded-lg bg-destructive/10 p-3 text-xs text-destructive">
          {problems.map((p, i) => <li key={i}>{saidLine(p)}</li>)}
        </ul>
      )}
      <Field label="Name" htmlFor="wf-step-name">
        <Commit id="wf-step-name" label="Step name" value={step.name} onCommit={onName} disabled={readOnly} />
      </Field>
      <Field label="Kind of step" hint="It decides where the column stands on the board. Done and stopped are final.">
        <Picker name="wf-category" label="Kind of step" value={step.category}
          options={CATEGORIES.map((c) => ({ value: c, label: CATEGORY_WORDS[c], description: c }))}
          onChange={(v) => !readOnly && onKey("category", v)} />
      </Field>
      <Field label="Agent" hint={agents.length ? "Who works on an item in this step. None: the item's own agent." : "This organization has no named agents yet."}>
        <Picker name="wf-agent" label="Agent" value={step.agent ?? ""} placeholder="None"
          options={[{ value: "", label: "None", description: "the item's own agent" }, ...agents]}
          onChange={(v) => !readOnly && onKey("agent", v)} />
      </Field>
      <StepPrompt org={org} workflow={workflow} step={step.id} path={step.prompt} readOnly={readOnly}
        onPick={(p) => onKey("prompt", p)} />
      {switches.length > 0 && (
        <section className="grid grid-cols-1 gap-3" aria-label="When its agent works" data-part="step-runs">
          {switches.includes(STARTS) && (
            <div className="grid gap-1">
              <div className="flex items-center justify-between gap-3">
                <Label htmlFor="wf-starts" className="text-sm">Start {agentName ? agentName : "its agent"} when an item comes in</Label>
                <Switch id="wf-starts" checked={has(step, STARTS)} disabled={readOnly} onCheckedChange={(c: boolean) => onAction(STARTS, c)} />
              </div>
              {idle
                ? <p id="wf-starts-idle" role="note" className="flex items-start gap-1.5 text-xs text-foreground"><CircleAlert className="mt-px size-3.5 shrink-0 text-wb-s-amber" aria-hidden />
                    {`Off, so nothing starts ${agentName || "an agent"} here: an item that comes in waits until you write to it.`}</p>
                : <p className="text-xs text-muted-foreground">{has(step, STARTS) ? (agentName ? "It is given the step's prompt and the item." : "With no agent picked, the item's own agent starts, with the step's prompt.") : "Off: an item here waits for you."}</p>}
            </div>
          )}
          {switches.includes(FOLLOWS) && (
            <div className="grid gap-1">
              <div className="flex items-center justify-between gap-3">
                <Label htmlFor="wf-follows" className="text-sm">Follow the outcome its agent reports</Label>
                <Switch id="wf-follows" checked={has(step, FOLLOWS)} disabled={readOnly} onCheckedChange={(c: boolean) => onAction(FOLLOWS, c)} />
              </div>
              <p className="text-xs text-muted-foreground">{has(step, FOLLOWS)
                ? "The agent is told the outcome words below and ends with one; the item goes where it leads. No word, and the item waits for you."
                : "Off: when its turn ends the item stays here, and you choose an outcome."}</p>
            </div>
          )}
        </section>
      )}
      <div className="flex items-center justify-between gap-3">
        <Label htmlFor="wf-manual" className="text-sm">People may move items here by hand</Label>
        <Switch id="wf-manual" checked={step.manual !== false} disabled={readOnly}
          onCheckedChange={(c: boolean) => onKey("manual", c ? undefined : false)} />
      </div>
      {step.id === start
        ? <p className="inline-flex items-center gap-1.5 text-sm text-muted-foreground"><Flag className="size-4 text-primary" />New items start here.</p>
        : !readOnly && <Button variant="outline" className="wb-press h-9 w-fit rounded-full" onClick={onStart}><Flag />Start new items here</Button>}

      <section className="grid grid-cols-1 gap-2" aria-label="Outcomes">
        <div className="flex items-center gap-2">
          <h3 className="text-balance text-xs font-semibold text-muted-foreground">Outcomes</h3>
          <span className="wb-num text-xs text-muted-foreground">{outcomes.length}</span>
        </div>
        <p className="text-xs text-muted-foreground">The words that end this step, each with the step it leads to. Drag from the dot under a box to another box to add one.</p>
        {outcomes.map(([word, to]) => (
          <div key={word} className="flex min-w-0 items-center gap-1.5" data-outcome={word}>
            <div className="w-24 shrink-0"><Commit id={`wf-word-${word}`} label={`Outcome word ${word}`} value={word} mono onCommit={(v) => v && onRename(word, v)} disabled={readOnly} /></div>
            <ArrowRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
            <div className="min-w-0 flex-1 overflow-hidden"><Picker name="wf-outcome-to" label={`Where ${word} leads`} value={String(to)} options={targets} onChange={(v) => !readOnly && onOutcome(word, v)} /></div>
            {!readOnly && <Button variant="ghost" size="icon" className="shrink-0" aria-label={`Remove the outcome ${word}`} onClick={() => onDrop(word)}><X /></Button>}
          </div>
        ))}
        {!readOnly && <Button variant="outline" className="wb-press h-9 w-fit rounded-full" onClick={onAddOutcome}><Plus />Add outcome</Button>}
      </section>

      {(on.length > 0 || facts.length > 0) && (
        <section className="grid grid-cols-1 gap-2" aria-label="What the step does">
          <h3 className="text-balance text-xs font-semibold text-muted-foreground">What it does</h3>
          {on.map(([trigger, list]) => (
            <div key={trigger} className="rounded-lg bg-muted/60 p-3 text-sm">
              <div className="font-medium">{TRIGGERS[trigger] ?? trigger}</div>
              <ol className="mt-1 list-decimal pl-5 text-muted-foreground">
                {(Array.isArray(list) ? list : []).map((a, i) => <li key={i}>{actionWords(a, nameOf)}</li>)}
              </ol>
            </div>
          ))}
          {facts.length > 0 && (
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
              {facts.map(([k, v]) => <div key={k} className="contents"><dt className="text-muted-foreground">{k}</dt><dd className="min-w-0 break-words">{v}</dd></div>)}
            </dl>
          )}
          <p className="text-xs text-muted-foreground">Change these in the Text tab.</p>
        </section>
      )}
      {!readOnly && (
        <Button variant="destructive" className="wb-press h-9 w-fit rounded-full" onClick={onRemove}><Trash2 />Remove step</Button>
      )}
    </div>
  );
}

export function WorkflowPanel({ name, about, start, steps, readOnly, problems, warnings, onTop }: {
  name: string; about: string; start: string; steps: Step[]; readOnly: boolean; problems: Said[]; warnings: Said[];
  onTop: (key: string, v: string) => void;
}) {
  const [a, setA] = useState(about);
  useEffect(() => setA(about), [about]);
  return (
    <div className="flex flex-col gap-5" data-panel="workflow">
      <div>
        <h2 className="text-balance font-display text-lg font-bold tracking-tight">This workflow</h2>
        <p className="text-sm text-muted-foreground">Pick a box to change that step.</p>
      </div>
      {problems.length > 0 && (
        <div role="alert" className="grid gap-1 rounded-lg bg-destructive/10 p-3 text-xs text-destructive">
          <span className="font-semibold">Not saved as it is:</span>
          <ul className="grid gap-1">{problems.map((p, i) => <li key={i}>{saidLine(p)}</li>)}</ul>
        </div>
      )}
      {warnings.length > 0 && (
        <ul className="grid gap-1 rounded-lg bg-wb-s-amber/10 p-3 text-xs text-foreground">
          {warnings.map((p, i) => <li key={i}>{saidLine(p)}</li>)}
        </ul>
      )}
      <Field label="Name" htmlFor="wf-name"><Commit id="wf-name" label="Workflow name" value={name} onCommit={(v) => v && onTop("name", v)} disabled={readOnly} /></Field>
      <Field label="About" htmlFor="wf-about">
        <Textarea id="wf-about" value={a} disabled={readOnly} rows={2} onChange={(e) => setA(e.target.value)}
          onBlur={() => a.trim() !== about && onTop("about", a.trim().replace(/\s+/g, " "))} />
      </Field>
      <Field label="New items start in">
        <Picker name="wf-start" label="New items start in" value={start}
          options={steps.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }))}
          onChange={(v) => !readOnly && onTop("start", v)} />
      </Field>
    </div>
  );
}
