// @wb-kit name=wb-breakdown title="Breakdown bar" deps= ui= kit=wb-chart,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { seriesColour } from "./chart";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";

/*
 * One bar split by share of a total: runs by state, spend by model, files by language. The bar is an image named in
 * words with every part's percent; the legend under it gives each part's value and percent, so a part never rests on
 * telling two colours apart. Parts take `--chart-1..5` in order; `tone` puts a verdict on a role instead (danger on
 * destructive, muted on the muted surface). Parts too thin to see still get a sliver, and the legend still lists them.
 */

export type BreakdownPart = { id: string; label: string; value: number; tone?: "danger" | "muted" };

const colour = (p: BreakdownPart, i: number) =>
  p.tone === "danger" ? "var(--destructive)" : p.tone === "muted" ? "var(--muted-foreground)" : seriesColour(i);

const percent = (v: number, total: number) => {
  const p = (v / total) * 100;
  return p > 0 && p < 1 ? "<1%" : `${Math.round(p)}%`;
};

export function Breakdown({ parts, title, format = (n) => n.toLocaleString(), className, loading, error, onRetry, empty }: {
  parts: BreakdownPart[]; title?: ReactNode; format?: (n: number) => string; className?: string;
  loading?: boolean; error?: ReactNode; onRetry?: () => void; empty?: ReactNode;
}) {
  const name = typeof title === "string" ? title : "Breakdown";
  const shown = parts.filter((p) => p.value > 0);
  const total = shown.reduce((a, p) => a + p.value, 0);
  const body = error ? <ErrorState name="breakdown" title="This breakdown didn’t load" body={error} onRetry={onRetry} />
    : loading ? <LoadingRows rows={2} label={`Loading ${name}`} />
    : !total ? (empty ?? <EmptyState title="Nothing to split yet" body="Parts appear once there is something to count." />)
    : (
      <div className="space-y-3">
        <div role="img" aria-label={`${name}: ${shown.map((p) => `${p.label} ${percent(p.value, total)}`).join(", ")}.`}
          className="flex h-3 w-full gap-0.5 overflow-hidden rounded-full">
          {shown.map((p, i) => (
            <span key={p.id} title={`${p.label}: ${format(p.value)} (${percent(p.value, total)})`}
              className="min-w-1 first:rounded-l-full last:rounded-r-full" style={{ flexGrow: p.value, flexBasis: 0, background: colour(p, i) }} />
          ))}
        </div>
        <ul className="grid gap-x-6 gap-y-1.5 text-sm sm:grid-cols-2">
          {shown.map((p, i) => (
            <li key={p.id} className="flex min-w-0 items-center gap-2">
              <span aria-hidden className="size-2.5 shrink-0 rounded-full" style={{ background: colour(p, i) }} />
              <span className="min-w-0 flex-1 truncate">{p.label}</span>
              <span className="wb-num shrink-0 tabular-nums text-muted-foreground">{format(p.value)}</span>
              <span className="wb-num w-10 shrink-0 text-right tabular-nums font-medium">{percent(p.value, total)}</span>
            </li>
          ))}
        </ul>
      </div>
    );
  return (
    <section aria-label={name} className={cn("wb-lift min-w-0 rounded-2xl bg-card p-5", className)}>
      {title && (
        <div className="mb-3 flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
          <h3 className="text-balance min-w-0 font-semibold tracking-tight">{title}</h3>
          {total > 0 && !loading && !error && <span className="wb-num text-sm text-muted-foreground">{format(total)} in all</span>}
        </div>
      )}
      {body}
    </section>
  );
}
