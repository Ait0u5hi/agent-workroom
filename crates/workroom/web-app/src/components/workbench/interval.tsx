// @wb-kit name=wb-interval title="Interval track" deps= ui= kit=wb-state-badge,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { StateBadge, type BadgeTone } from "./state-badge";
import { ErrorState, LoadingRows } from "./load-state";

/** Where an estimate sits against its reference: the whole interval above it, the whole interval below, or across it. */
export type Verdict = "better" | "worse" | "unclear";

export function verdictOf(low: number, high: number, reference: number): Verdict {
  return low > reference ? "better" : high < reference ? "worse" : "unclear";
}

const pct = (n: number) => `${Math.round(n * 100)}%`;

const WORDS: Record<Verdict, { text: string; tone: BadgeTone }> = {
  better: { text: "helps", tone: "positive" },
  worse: { text: "hurts", tone: "negative" },
  unclear: { text: "no clear effect", tone: "neutral" },
};

/** The track's fill and dot per tone, from the status roles with the theme's own as fallback. */
const INK: Record<BadgeTone, { fill: string; dot: string }> = {
  positive: { fill: "bg-[color-mix(in_oklab,var(--wb-s-green,var(--primary)),transparent_62%)]", dot: "bg-[var(--wb-s-green,var(--primary))]" },
  negative: { fill: "bg-[color-mix(in_oklab,var(--wb-s-red,var(--destructive)),transparent_60%)]", dot: "bg-[var(--wb-s-red,var(--destructive))]" },
  neutral: { fill: "bg-foreground/20", dot: "bg-foreground" },
  caution: { fill: "bg-[color-mix(in_oklab,var(--wb-s-amber,var(--foreground)),transparent_68%)]", dot: "bg-[var(--wb-s-amber,var(--foreground))]" },
  pending: { fill: "bg-foreground/15", dot: "bg-muted-foreground" },
  info: { fill: "bg-[color-mix(in_oklab,var(--wb-s-blue,var(--primary)),transparent_68%)]", dot: "bg-[var(--wb-s-blue,var(--primary))]" },
};

/**
 * One estimate with its uncertainty on a fixed scale (an A/B win rate and its 95% interval, a latency and its spread):
 * a track from `min` to `max`, the interval as a bar, the estimate as a dot, the reference (no effect, 50%) as a dashed
 * line. The verdict comes from where the interval sits against the reference, unless the caller passes one. It is an
 * image whose name says it all in words ("78%, 95% interval 67% to 88%, above 50%: helps"), so nothing rests on the
 * colour, which only follows the verdict: positive above, negative below, ink across (`tone` overrides it, e.g. caution
 * for a result not yet reportable). `band` shades a second range behind the bar, such as the noise between two runs
 * of the same arm. With `decorative` the track is hidden from assistive tech, for a row that prints the figures beside it.
 */
export function IntervalTrack({ value, low, high, min = 0, max = 1, reference = 0.5, verdict, tone, band, format = pct, label, decorative, className }: {
  value?: number | null; low?: number | null; high?: number | null; min?: number; max?: number; reference?: number;
  verdict?: Verdict; tone?: BadgeTone; band?: [number, number] | null; format?: (n: number) => string;
  /** What is measured ("sql-review win rate"), for the image's name. */
  label?: string; decorative?: boolean; className?: string;
}) {
  const hasRange = typeof low === "number" && typeof high === "number";
  const v = verdict ?? (hasRange ? verdictOf(low, high, reference) : "unclear");
  const at = (n: number) => `${((Math.min(max, Math.max(min, n)) - min) / (max - min || 1)) * 100}%`;
  const W = WORDS[v];
  const ink = INK[tone ?? W.tone];
  const where = v === "better" ? `above ${format(reference)}` : v === "worse" ? `below ${format(reference)}` : `across ${format(reference)}`;
  return (
    <div {...(decorative ? { "aria-hidden": true } : { role: "img", "aria-label": hasRange && typeof value === "number"
        ? `${label ? `${label}: ` : ""}${format(value)}, 95% interval ${format(low)} to ${format(high)}, ${where}: ${W.text}`
        : `${label ? `${label}: ` : ""}no result` })}
      data-track="interval" className={cn("relative h-4 min-w-24", className)}>
      <div className="absolute inset-x-0 top-1/2 h-1.5 -translate-y-1/2 rounded-full bg-muted" />
      {band && <div className="absolute top-1/2 h-3 -translate-y-1/2 rounded-full bg-[color-mix(in_oklab,var(--wb-s-blue,var(--primary)),transparent_85%)]"
        style={{ left: at(band[0]), width: `calc(${at(band[1])} - ${at(band[0])})` }} />}
      <div className="absolute top-0 h-full border-l border-dashed border-muted-foreground" style={{ left: at(reference) }} />
      {hasRange && <div className={cn("absolute top-1/2 h-1.5 -translate-y-1/2 rounded-full", ink.fill)}
        style={{ left: at(low), width: `calc(${at(high)} - ${at(low)})` }} />}
      {typeof value === "number" && <div className={cn("absolute top-1/2 size-3 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-card", ink.dot)} style={{ left: at(value) }} />}
    </div>
  );
}

/** The verdict as a word with its icon, on the kit's StateBadge: the label a reader scans for. */
export function VerdictBadge({ verdict, words, className }: { verdict: Verdict; words?: Partial<Record<Verdict, string>>; className?: string }) {
  const W = WORDS[verdict];
  return <StateBadge tone={W.tone} label={words?.[verdict] ?? W.text} className={className} />;
}

export type IntervalRow = {
  id: string; label: ReactNode;
  /** The estimate and its interval; null when the run recorded none: the track then reads "no result" and the figures "-". */
  value: number | null; low: number | null; high: number | null;
  verdict?: Verdict; meta?: ReactNode;
  /** The track's colour, when the verdict alone does not say it (caution for a result not yet reportable). */
  tone?: BadgeTone;
  /** Shown in place of the verdict word, for a state the interval cannot give ("not reportable", "accepted"). */
  badge?: ReactNode;
};

/**
 * A list of estimates on one shared scale, so they compare at a glance: name, track, the figures in mono ("78% · 67%
 * to 88%"), then the verdict word and any meta. From sm up the columns are fixed so every track lines up; on a phone
 * the track takes its own line under the name. A row without figures still lines up (its track reads "no result"),
 * and `badge` replaces the verdict word for a state the interval cannot give. Each row carries `data-row` and
 * `data-verdict` for tests and styles. A footnote
 * says how to read the track, once, under the list.
 */
export function IntervalList({ rows, min = 0, max = 1, reference = 0.5, format = pct, words, note, className, loading, error, onRetry, empty }: {
  rows: IntervalRow[]; min?: number; max?: number; reference?: number; format?: (n: number) => string;
  /** Verdict words in the product's language ({ better: "helps", worse: "hurts", unclear: "no detectable effect" }). */
  words?: Partial<Record<Verdict, string>>;
  /** How to read a track; default says it for a 95% interval against the reference. */
  note?: ReactNode; className?: string;
  loading?: boolean; error?: ReactNode; onRetry?: () => void; empty?: ReactNode;
}) {
  if (error) return <ErrorState name="interval" title="These results didn’t load" body={error} onRetry={onRetry} />;
  if (loading) return <LoadingRows rows={3} label="Loading results" />;
  if (!rows.length) return <>{empty ?? <EmptyState title="No results yet" body="Each finished comparison adds a row here." />}</>;
  return (
    <div className={cn("min-w-0", className)}>
      <ul className="divide-y">
        {rows.map((r) => {
          const ranged = typeof r.low === "number" && typeof r.high === "number";
          const v = r.verdict ?? (ranged ? verdictOf(r.low as number, r.high as number, reference) : "unclear");
          return (
            <li key={r.id} data-row={r.id} data-verdict={v} className={cn("flex min-w-0 flex-wrap items-center gap-x-4 gap-y-2 py-3 sm:grid sm:grid-cols-[minmax(0,10rem)_minmax(8rem,1fr)_9.5rem_minmax(0,16rem)]",
              v === "worse" && "-mx-3 rounded-lg bg-destructive/[0.04] px-3")}>
              {/* Fixed columns from sm up, so every track starts and ends at the same x and the rows compare; the name
                  first (what the reader scans for), the verdict word last, as in a results table. */}
              <span className="min-w-0 flex-[1_1_8rem] truncate font-medium" title={typeof r.label === "string" ? r.label : undefined}>{r.label}</span>
              <IntervalTrack value={r.value} low={r.low} high={r.high} min={min} max={max} reference={reference} verdict={v} tone={r.tone} format={format}
                label={typeof r.label === "string" ? r.label : undefined} className="order-last w-full sm:order-none sm:w-auto" />
              <span className="wb-num shrink-0 font-mono text-xs tabular-nums text-muted-foreground">
                {typeof r.value === "number" ? format(r.value) : "-"} · {ranged ? `${format(r.low as number)} to ${format(r.high as number)}` : "-"}
              </span>
              <span className="flex min-w-0 flex-wrap items-center justify-end gap-x-3 gap-y-1">
                {r.badge ?? <VerdictBadge verdict={v} words={words} />}
                {r.meta && <span className="font-mono text-[11px] text-muted-foreground">{r.meta}</span>}
              </span>
            </li>
          );
        })}
      </ul>
      <p className="mt-3 text-pretty text-xs text-muted-foreground">
        {note ?? <>Each track runs from {format(min)} to {format(max)}: the bar is the 95% interval, the dot the estimate, the dashed line {format(reference)}.</>}
      </p>
    </div>
  );
}
