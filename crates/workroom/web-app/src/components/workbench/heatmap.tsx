// @wb-kit name=wb-heatmap title="Heatmap" deps= ui=button kit=wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";

/** A bin: values at or above `from` (and below the next bin) take this step; `label` is what the legend says. */
export type HeatBin = { from: number; label: string };

/** Count-friendly bins: none, 1, 2 to 4, 5 to 9, 10 to 19, 20 or more. */
export const COUNT_BINS: HeatBin[] = [
  { from: 0, label: "none" }, { from: 1, label: "1" }, { from: 2, label: "2 to 4" },
  { from: 5, label: "5 to 9" }, { from: 10, label: "10 to 19" }, { from: 20, label: "20 or more" },
];

const binOf = (v: number | null | undefined, bins: HeatBin[]) => {
  if (v == null) return -1;
  let b = 0;
  bins.forEach((bin, i) => { if (v >= bin.from) b = i; });
  return b;
};

/** The step's fill: the first bin is the muted surface (nothing there), the rest mix the first chart role into the
 *  card in even steps up to full strength, so the ramp follows the system in light and dark with no literal colour. */
const fill = (b: number, n: number) =>
  b <= 0 ? "var(--muted)" : `color-mix(in oklab, var(--chart-1) ${Math.round(25 + (75 * (b - 1)) / Math.max(1, n - 2))}%, var(--card))`;

/**
 * Rows by columns, one cell per value, binned into a few named steps (who keeps coming back, per week): the shape of
 * activity at a glance. It is a real table: each cell carries its value in words for assistive tech, and "Show the
 * numbers" prints them in the cells for everyone; the legend names every step, so a step never rests on telling two
 * blues apart. The columns share the width left after the names, so it fits a phone without scrolling.
 */
export function Heatmap({ rows, columns, value, bins = COUNT_BINS, unit = "", title, summary, className, loading, error, onRetry, empty }: {
  rows: { id: string; label: ReactNode }[];
  columns: { id: string; label: string }[];
  /** The value at (row, column); null or undefined means no data, shown as an empty cell. */
  value: (row: string, column: string) => number | null | undefined;
  bins?: HeatBin[]; unit?: string; title?: ReactNode; summary?: ReactNode; className?: string;
  loading?: boolean; error?: ReactNode; onRetry?: () => void; empty?: ReactNode;
}) {
  const [numbers, setNumbers] = useState(false);
  const name = typeof title === "string" ? title : "Heatmap";
  const body = error ? <ErrorState name="heatmap" title="This heatmap didn’t load" body={error} onRetry={onRetry} />
    : loading ? <LoadingRows rows={4} label={`Loading ${name}`} />
    : !rows.length || !columns.length ? (empty ?? <EmptyState title="No data yet" body="Cells fill in as activity is recorded." />)
    : (
      <div className="space-y-3">
        <div>
          {/* Fixed layout: the columns share what is left after the names, so the grid shrinks to a phone instead of
              scrolling sideways (a scroller would need its own tab stop). */}
          <table className="w-full table-fixed border-separate border-spacing-1 text-xs">
            <caption className="sr-only">{name}{unit ? `, ${unit}` : ""}</caption>
            <thead>
              <tr>
                <th scope="col" className="w-[30%] max-w-40"><span className="sr-only">Row</span></th>
                {columns.map((c) => <th key={c.id} scope="col" className="wb-num truncate font-mono font-normal text-muted-foreground">{c.label}</th>)}
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.id}>
                  <th scope="row" className="truncate pr-2 text-left font-normal">{r.label}</th>
                  {columns.map((c) => {
                    const v = value(r.id, c.id);
                    const b = binOf(v, bins);
                    const strong = b >= Math.ceil(bins.length * 0.6);
                    return (
                      <td key={c.id} className={cn("h-6 rounded text-center font-mono tabular-nums", b < 0 && "border border-dashed")}
                        style={b < 0 ? undefined : { background: fill(b, bins.length) }}>
                        {numbers ? (
                          <span className={cn("wb-num", strong ? "font-semibold text-primary-foreground" : "text-foreground")}>{v ?? "–"}</span>
                        ) : (
                          <span className="sr-only">{v == null ? "no data" : `${v}${unit ? ` ${unit}` : ""}`}</span>
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <ul className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground" aria-label="Legend">
          {bins.map((b, i) => (
            <li key={b.label} className="flex items-center gap-1.5">
              <span className="size-3 rounded-sm border border-foreground/10" style={{ background: fill(i, bins.length) }} aria-hidden />{b.label}
            </li>
          ))}
        </ul>
      </div>
    );
  const toggle = !loading && !error && rows.length > 0 && (
    <Button type="button" variant="ghost" size="sm" className="wb-press h-auto min-h-8 max-w-[50%] whitespace-normal rounded-full text-right text-muted-foreground" aria-pressed={numbers}
      onClick={() => { logAction("heatmap.numbers", { chart: name, on: !numbers }); setNumbers(!numbers); }}>
      {numbers ? "Hide the numbers" : "Show the numbers"}
    </Button>
  );
  return (
    <figure className={cn("wb-enter wb-lift min-w-0 rounded-2xl bg-card p-4 md:p-5", className)}>
      <figcaption className="mb-4 flex items-start justify-between gap-3">
        <span className="min-w-0">
          {title && <span className="text-balance block font-display text-lg font-semibold tracking-tight">{title}</span>}
          {summary && <span className="mt-0.5 block text-sm text-muted-foreground">{summary}</span>}
        </span>
        {toggle}
      </figcaption>
      {body}
    </figure>
  );
}
