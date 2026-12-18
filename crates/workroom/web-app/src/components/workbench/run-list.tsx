// @wb-kit name=wb-run-list title="Run list" deps= ui=tabs kit=wb-state-badge,wb-agent-avatar,wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import type { ReactNode } from "react";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";
import { AgentAvatar } from "./agent-avatar";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";
import { StateBadge, type RunState } from "./state-badge";

export type Run = { id: string; name: string; where?: string; agent: string; state: RunState; pct: number; when?: string };

/** Work as rows, not a grid: the running row is tinted and its progress shimmers. Stacks on a phone. */
export function RunList({ title = "Runs", runs, views = ["List"], onOpen, empty, bare = false, loading, error, onRetry }: {
  title?: ReactNode; runs: Run[]; views?: string[]; onOpen?: (run: Run) => void; empty?: ReactNode;
  /** Runs are on their way: skeleton rows shaped like runs. */
  loading?: boolean;
  /** Runs could not be fetched: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
  /** Just the rows, for a parent that owns the card and the view tabs (WorkViews). */
  bare?: boolean;
}) {
  const rows = error ? <ErrorState name="runs" title="Runs didn’t load" body={error} onRetry={onRetry} />
    : loading ? <LoadingRows label="Loading runs" />
    : runs.length === 0 ? (empty ?? <EmptyState title="No runs yet" body="Start one with New run; it will show up here as it works." />) : (
        <ul className="divide-y">
          {runs.map((r) => (
            <li key={r.id}>
              <button
                type="button"
                onClick={() => { logAction("run.open", { id: r.id, state: r.state }); onOpen?.(r); }}
                className={cn(
                  "wb-press grid w-full grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 px-5 py-3.5 text-left transition-[background-color,transform] hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring md:grid-cols-[1fr_120px_130px_180px]",
                  r.state === "running" && "bg-primary/[0.04]",
                )}
              >
                <span className="flex items-center gap-3">
                  <AgentAvatar name={r.agent} />
                  <span>
                    <span className="block font-semibold">{r.name}</span>
                    {r.where && <span className="block font-mono text-xs text-muted-foreground">{r.where}</span>}
                  </span>
                </span>
                <span className="hidden text-sm text-muted-foreground md:block">{r.agent}</span>
                <span><StateBadge state={r.state} /></span>
                <span className="col-span-2 md:col-span-1">
                  <span className="block h-1.5 overflow-hidden rounded-full bg-muted">
                    <span
                      className={cn("block h-full rounded-full", r.state === "running" ? "wb-shimmer" : r.pct > 0 ? "bg-primary/70" : "")}
                      style={{ width: `${r.pct}%` }}
                    />
                  </span>
                  <span className="mt-1 flex justify-between gap-2 font-mono text-[11px] text-muted-foreground">
                    <span className="wb-num shrink-0">{r.pct}%</span><span className="min-w-0 truncate">{r.when}</span>
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      );
  if (bare) return rows;
  return (
    <section className="wb-enter wb-lift rounded-2xl bg-card" style={{ animationDelay: "200ms" }}>
      <div className="flex items-center justify-between px-5 pb-3 pt-4">
        <h2 className="text-balance font-display text-2xl font-bold tracking-tight">{title}</h2>
        {views.length > 1 && (
          <Tabs defaultValue={views[0]} className="hidden sm:block" onValueChange={(v) => logAction("runs.view", { view: v })}>
            <TabsList className="rounded-full">
              {views.map((v) => <TabsTrigger key={v} value={v} className="rounded-full">{v}</TabsTrigger>)}
            </TabsList>
          </Tabs>
        )}
      </div>
      {rows}
    </section>
  );
}
