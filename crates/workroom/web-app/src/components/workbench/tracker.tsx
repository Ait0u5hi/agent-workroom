// @wb-kit name=wb-tracker title="Status tracker" deps= ui= kit=wb-empty-state,wb-load-state kind=data states=loading,empty,error
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";

/*
 * A row of beats, one per day or per run, each in one of four states: the shape of a service's or a job's health at
 * a glance (uptime monitors, status pages, CI history). The row is one image named in words with its counts, a
 * headline gives the share that was up, and the legend names every state with its count, so no state rests on
 * colour; each beat's own label shows on hover. Colour comes from roles only: chart-1 for up, a destructive hatch for
 * degraded, destructive for down, muted for no data. The beats share the width, so 90 of them fit a phone.
 */

export type BeatState = "ok" | "degraded" | "down" | "none";
export type Beat = { id: string; state: BeatState; /** What this beat was, for the hover label ("12 Dec: 2 failed runs"). */ label?: string };

/** The words for each state; a product can rename them ("passed", "flaky", "failed", "not run"). */
export const BEAT_WORDS: Record<BeatState, string> = { ok: "up", degraded: "degraded", down: "down", none: "no data" };

const FILL: Record<BeatState, string> = {
  ok: "var(--chart-1)",
  degraded: "repeating-linear-gradient(135deg, var(--destructive) 0 2px, color-mix(in oklab, var(--destructive) 35%, var(--card)) 2px 4px)",
  down: "var(--destructive)",
  none: "var(--muted)",
};
const ORDER: BeatState[] = ["ok", "degraded", "down", "none"];

/** The share of beats that were up, leaving out beats with no data; null when no beat has data. */
export function upShare(beats: Beat[]) {
  const known = beats.filter((b) => b.state !== "none");
  return known.length ? known.filter((b) => b.state === "ok").length / known.length : null;
}

export function Tracker({ beats, title, span, words = BEAT_WORDS, className, loading, error, onRetry, empty }: {
  beats: Beat[]; title?: ReactNode;
  /** What the row covers, for its name: "30 days", "last 50 runs". Defaults to the beat count. */
  span?: string;
  words?: Record<BeatState, string>; className?: string;
  loading?: boolean; error?: ReactNode; onRetry?: () => void; empty?: ReactNode;
}) {
  const name = typeof title === "string" ? title : "Status";
  const counts = Object.fromEntries(ORDER.map((s) => [s, beats.filter((b) => b.state === s).length])) as Record<BeatState, number>;
  const share = upShare(beats);
  const said = ORDER.filter((s) => counts[s]).map((s) => `${counts[s]} ${words[s]}`).join(", ");
  // Rounded down, so 99.96% never reads as 100% up.
  const pct = share == null ? null : `${(Math.floor(share * 1000) / 10).toFixed(share === 1 ? 0 : 1)}%`;
  const body = error ? <ErrorState name="tracker" title="This history didn’t load" body={error} onRetry={onRetry} />
    : loading ? <LoadingRows rows={1} label={`Loading ${name}`} />
    : !beats.length ? (empty ?? <EmptyState title="No history yet" body="Each day or run adds a block here." />)
    : (
      <div className="space-y-2.5">
        <div role="img" aria-label={`${name}, ${span ?? `${beats.length} beats`}: ${said}${pct ? `; ${pct} ${words.ok}` : ""}.`}
          className="flex h-8 w-full items-stretch gap-px sm:gap-0.5">
          {beats.map((b) => (
            <span key={b.id} title={b.label ? `${b.label}: ${words[b.state]}` : words[b.state]}
              className={cn("min-w-0 flex-1 rounded-[2px] ring-1 ring-inset ring-foreground/10", b.state === "down" && "-my-0.5")}
              style={{ background: FILL[b.state] }} />
          ))}
        </div>
        <ul aria-hidden className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
          {ORDER.filter((s) => counts[s] || s !== "none").map((s) => (
            <li key={s} className="inline-flex items-center gap-1.5">
              <span className="size-2.5 shrink-0 rounded-[2px] ring-1 ring-inset ring-foreground/10" style={{ background: FILL[s] }} />
              <span className="wb-num">{counts[s]}</span> {words[s]}
            </li>
          ))}
        </ul>
      </div>
    );
  return (
    <section aria-label={name} className={cn("wb-lift min-w-0 rounded-2xl bg-card p-5", className)}>
      {(title || pct) && (
        <div className="mb-3 flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
          {title && <h3 className="text-balance min-w-0 font-semibold tracking-tight">{title}</h3>}
          {pct && !loading && !error && <span className="wb-num text-sm text-muted-foreground"><span className="font-medium text-foreground">{pct}</span> {words.ok}{span ? ` · ${span}` : ""}</span>}
        </div>
      )}
      {body}
    </section>
  );
}
