// @wb-kit name=wb-work-views title="Work views (list, board, timeline)" deps= ui=tabs kit=wb-run-list,wb-state-badge,wb-agent-avatar,wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useState, type ReactNode } from "react";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";
import { AgentAvatar } from "./agent-avatar";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";
import { RunList, type Run } from "./run-list";
import { StateBadge, type RunState } from "./state-badge";

export type View = "List" | "Board" | "Timeline";
export type TimedRun = Run & { start?: string | Date; end?: string | Date };

const COLUMNS: { state: RunState; label: string }[] = [
  { state: "queued", label: "Queued" }, { state: "running", label: "Running" },
  { state: "review", label: "Needs review" }, { state: "done", label: "Done" },
];

/** One data set, three views behind tabs (GitHub Projects, Linear). Switching is logged as `runs.view`. */
export function WorkViews({ title = "Runs", runs, views = ["List", "Board", "Timeline"], initial, onOpen, now, loading, error, onRetry, empty }: {
  title?: ReactNode; runs: TimedRun[]; views?: View[]; initial?: View; onOpen?: (run: Run) => void; now?: Date;
  /** Runs are on their way; every view shows the same skeleton. */
  loading?: boolean;
  /** Runs could not be fetched: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void; empty?: ReactNode;
}) {
  const [view, setView] = useState<View>(initial ?? views[0]);
  const pick = (v: string) => { logAction("runs.view", { view: v }); setView(v as View); };
  return (
    <section className="wb-enter wb-lift rounded-2xl bg-card" style={{ animationDelay: "200ms" }}>
      <div className="flex flex-wrap items-center justify-between gap-3 px-5 pb-3 pt-4">
        <h2 className="text-balance font-display text-2xl font-bold tracking-tight">{title}</h2>
        <Tabs value={view} onValueChange={pick} className="min-w-0 max-w-full">
          <TabsList className="max-w-full overflow-x-auto rounded-full">
            {views.map((v) => <TabsTrigger key={v} value={v} className="rounded-full">{v}</TabsTrigger>)}
          </TabsList>
        </Tabs>
      </div>
      {error ? <ErrorState name="runs" title="Runs didn’t load" body={error} onRetry={onRetry} />
        : loading ? <LoadingRows label="Loading runs" />
        : runs.length === 0 ? (empty ?? <EmptyState title="No runs yet" body="Start one with New run; it shows up in every view as it works." />)
        : <>
          {view === "List" && <RunList bare runs={runs} onOpen={onOpen} />}
          {view === "Board" && <RunBoard runs={runs} onOpen={onOpen} />}
          {view === "Timeline" && <RunTimeline runs={runs} onOpen={onOpen} now={now} />}
        </>}
    </section>
  );
}

function open(r: Run, onOpen?: (run: Run) => void, from = "board") {
  logAction("run.open", { id: r.id, state: r.state, from });
  onOpen?.(r);
}

/** Columns by state with counts; cards scroll sideways on a phone instead of squeezing. */
export function RunBoard({ runs, onOpen }: { runs: Run[]; onOpen?: (run: Run) => void }) {
  return (
    <div className="flex snap-x gap-3 overflow-x-auto px-5 pb-5 md:grid md:grid-cols-4 md:overflow-visible">
      {COLUMNS.map((c) => {
        const here = runs.filter((r) => r.state === c.state || (c.state === "queued" && r.state === "paused") || (c.state === "review" && r.state === "failed"));
        return (
          <div key={c.state} className="min-w-[240px] snap-start rounded-xl bg-muted/50 p-2 md:min-w-0">
            <div className="flex items-center justify-between px-2 py-1.5 text-sm font-semibold">
              <span>{c.label}</span><span className="text-xs tabular-nums text-muted-foreground">{here.length}</span>
            </div>
            <ul className="space-y-2">
              {here.map((r) => (
                <li key={r.id}>
                  <button
                    type="button"
                    onClick={() => open(r, onOpen)}
                    className={cn(
                      "wb-hover-lift w-full rounded-lg bg-card p-3 text-left shadow-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      r.state === "running" && "ring-1 ring-primary/30",
                    )}
                  >
                    <span className="block font-semibold leading-snug">{r.name}</span>
                    {r.where && <span className="mt-0.5 block font-mono text-xs text-muted-foreground">{r.where}</span>}
                    <span className="mt-3 flex flex-wrap items-center justify-between gap-2">
                      <span className="flex items-center gap-2 text-xs text-muted-foreground"><AgentAvatar name={r.agent} className="size-5 text-[9px]" />{r.agent}</span>
                      <StateBadge state={r.state} />
                    </span>
                    {r.state === "running" && (
                      <span className="mt-3 block h-1 overflow-hidden rounded-full bg-muted"><span className="wb-shimmer block h-full" style={{ width: `${r.pct}%` }} /></span>
                    )}
                  </button>
                </li>
              ))}
              {here.length === 0 && <li className="px-2 py-3 text-xs text-muted-foreground">Nothing here</li>}
            </ul>
          </div>
        );
      })}
    </div>
  );
}

const t = (d?: string | Date) => (d ? new Date(d).getTime() : NaN);
const hhmm = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** Bars against a time axis with a "now" line (Linear, GitHub roadmap). Runs without times are listed last. */
export function RunTimeline({ runs, onOpen, now }: { runs: TimedRun[]; onOpen?: (run: Run) => void; now?: Date }) {
  const timed = runs.filter((r) => !Number.isNaN(t(r.start)));
  // Read the clock once on mount, not on every render (render stays pure); pass `now` to move the line.
  const [mounted] = useState(() => Date.now());
  const n = now ? now.getTime() : mounted;
  const lo = Math.min(n, ...timed.map((r) => t(r.start)));
  const end = Math.max(n, ...timed.map((r) => (Number.isNaN(t(r.end)) ? n : t(r.end))));
  // Leave a fifth of the axis after now, so a running bar has room to read and grow.
  const span = Math.max((end - lo) * 1.25, 1);
  const x = (ms: number) => `${((ms - lo) / span) * 100}%`;
  const ticks = [0, 0.25, 0.5, 0.75].map((f) => lo + f * span);
  return (
    <div className="px-5 pb-5">
      <div className="relative ml-0 h-6 font-mono text-[11px] text-muted-foreground md:ml-48">
        {ticks.map((k, i) => (
          <span key={i} className={cn("absolute top-1 whitespace-nowrap", i > 0 && "-translate-x-1/2")} style={{ left: x(k) }}>{hhmm(k)}</span>
        ))}
      </div>
      <ul className="relative space-y-2">
        {timed.map((r) => {
          const s = t(r.start), e = Number.isNaN(t(r.end)) ? n : t(r.end);
          return (
            <li key={r.id} className="grid grid-cols-1 items-center gap-1 md:grid-cols-[12rem_1fr] md:gap-0">
              <span className="truncate pr-3 text-sm font-medium">{r.name}</span>
              <span className="relative block h-8 rounded-md bg-muted/40">
                <button
                  type="button"
                  onClick={() => open(r, onOpen, "timeline")}
                  title={`${r.name}: ${hhmm(s)} to ${Number.isNaN(t(r.end)) ? "now" : hhmm(e)}`}
                  className={cn(
                    "absolute inset-y-1 flex min-w-6 items-center overflow-hidden rounded px-2 text-left text-xs font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    r.state === "running" ? "wb-shimmer text-primary-foreground" : r.state === "done" ? "bg-primary/25" : r.state === "review" ? "bg-primary/60 text-primary-foreground" : "bg-muted-foreground/30",
                  )}
                  style={{ left: x(s), width: `max(1.5rem, calc(${x(e)} - ${x(s)}))` }}
                >
                  <span className="truncate">{r.agent}</span>
                </button>
              </span>
            </li>
          );
        })}
        <span aria-hidden className="pointer-events-none absolute inset-y-0 hidden w-px bg-primary md:block" style={{ left: `calc(12rem + (100% - 12rem) * ${(n - lo) / span})` }} />
      </ul>
      {timed.length < runs.length && (
        <p className="mt-3 text-xs text-muted-foreground">Not scheduled: {runs.filter((r) => Number.isNaN(t(r.start))).map((r) => r.name).join(", ")}</p>
      )}
    </div>
  );
}
