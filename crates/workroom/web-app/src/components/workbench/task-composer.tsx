// @wb-kit name=wb-task-composer title="Task composer" deps=lucide-react ui=textarea,button,popover,command kit=wb-picker,wb-log
import { useState, type KeyboardEvent } from "react";
import { ArrowUp, Paperclip } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import { logAction } from "./log";
import { Picker, type PickOption } from "./picker";

export type ComposerChip = { name: string; label: string; options: PickOption[]; value: string };

/** A new task is a message, not a form: one box that says what to do, the settings as chips under it (project,
 *  agent, mode), Enter with Cmd/Ctrl to start. No title field; the first line is the title. Logged as `task.start`. */
export function TaskComposer({ chips: initial, onStart, placeholder = "Describe the task. The first line becomes its title.", className }: {
  chips: ComposerChip[]; onStart: (task: { text: string; title: string; settings: Record<string, string> }) => void;
  placeholder?: string; className?: string;
}) {
  const [text, setText] = useState("");
  const [missing, setMissing] = useState(false);
  const [chips, setChips] = useState(initial);
  const settings = Object.fromEntries(chips.map((c) => [c.name, c.value]));
  const start = () => {
    const t = text.trim();
    // Never pre-disabled (kernel/polish.md P19): an empty Start says what is missing instead.
    if (!t) { setMissing(true); return; }
    const first = t.split("\n")[0];
    const title = first.length > 80 ? `${first.slice(0, 79).trimEnd()}…` : first;
    logAction("task.start", { title, ...settings });
    onStart({ text: t, title, settings });
    setText("");
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); start(); }
  };
  return (
    <div className={cn("wb-lift rounded-2xl bg-card p-3 focus-within:ring-2 focus-within:ring-ring", className)}>
      <Textarea
        value={text} onChange={(e) => { setText(e.target.value); setMissing(false); }} aria-invalid={missing || undefined}
        aria-describedby={missing ? "wb-task-missing" : undefined} onKeyDown={onKey} placeholder={placeholder} aria-label="New task"
        className="min-h-24 resize-none border-0 bg-transparent p-2 dark:bg-transparent text-base shadow-none focus-visible:ring-0"
      />
      <div className="flex flex-wrap items-center gap-2 pt-2">
        {chips.map((c) => (
          <Picker key={c.name} name={c.name} label={c.label} variant="chip" options={c.options} value={c.value}
            onChange={(v) => setChips((all) => all.map((x) => (x.name === c.name ? { ...x, value: v } : x)))} />
        ))}
        <Button variant="ghost" size="icon" className="rounded-full" aria-label="Attach" onClick={() => logAction("task.attach")}><Paperclip className="size-4" /></Button>
        {missing
          ? <span id="wb-task-missing" role="alert" className="ml-auto text-sm text-destructive">Say what the task is first.</span>
          : <span className="ml-auto hidden font-mono text-[11px] text-muted-foreground sm:inline">⌘↵ to start</span>}
        <Button className="wb-glow wb-press rounded-full" onClick={start}><ArrowUp className="size-4" /> Start</Button>
      </div>
    </div>
  );
}
