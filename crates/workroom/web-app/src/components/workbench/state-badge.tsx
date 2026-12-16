// @wb-kit name=wb-state-badge title="State badge" deps=lucide-react ui=
import { AlertTriangle, Check, CircleDashed, Eye, PauseCircle } from "lucide-react";
import { cn } from "@/lib/utils";

export type RunState = "running" | "review" | "done" | "queued" | "paused" | "failed";

const label: Record<RunState, string> = {
  running: "Running", review: "Needs you", done: "Done", queued: "Queued", paused: "Paused", failed: "Failed",
};

/** One badge per state. Only `running` carries the accent and a live pulse; `review` is outlined to ask for you. */
export function StateBadge({ state, className }: { state: RunState; className?: string }) {
  const base = "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-semibold whitespace-nowrap";
  if (state === "running")
    return (
      <span className={cn(base, "bg-primary/10 text-primary", className)}>
        <span className="wb-live size-2 rounded-full bg-primary" /> {label[state]}
      </span>
    );
  if (state === "review")
    return <span className={cn(base, "border border-primary/40 text-foreground", className)}><Eye className="size-3.5 text-primary" /> {label[state]}</span>;
  if (state === "failed")
    return <span className={cn(base, "bg-destructive/10 text-destructive", className)}><AlertTriangle className="size-3.5" /> {label[state]}</span>;
  if (state === "done")
    return <span className={cn(base, "bg-muted font-medium text-muted-foreground", className)}><Check className="size-3.5" /> {label[state]}</span>;
  const Icon = state === "paused" ? PauseCircle : CircleDashed;
  return <span className={cn(base, "font-medium text-muted-foreground", className)}><Icon className="size-3.5" /> {label[state]}</span>;
}
