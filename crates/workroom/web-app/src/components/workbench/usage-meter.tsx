// @wb-kit name=wb-usage-meter title="Usage meter" deps= ui=
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

const compact = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });

/**
 * How much of a budget is spent: an agent's context window, a run's tokens, a month's spend. A bar and the figures in
 * words ("42k of 200k tokens, 21%"), a meter for assistive tech, and a word at the thresholds ("nearly full" at 80%,
 * "full" at 100%) so the state never reads by the bar's length alone. The fill is the accent; past `warnAt` it takes
 * the destructive role. `compact` drops the words to a figure for a chat header.
 */
export function UsageMeter({ used, limit, unit = "tokens", label = "Context", warnAt = 0.8, detail, compact: small, format, className }: {
  used: number; limit: number; unit?: string; label?: string;
  /** Share of the limit (0 to 1) from which the meter warns. */
  warnAt?: number;
  /** A second line: what it costs, which model, when it resets. */
  detail?: ReactNode;
  compact?: boolean;
  format?: (n: number) => string;
  className?: string;
}) {
  const f = format ?? ((n: number) => compact.format(n));
  const share = limit > 0 ? Math.min(1, Math.max(0, used / limit)) : 0;
  const pct = Math.round(share * 100);
  const state = share >= 1 ? "full" : share >= warnAt ? "nearly full" : null;
  const text = `${f(used)} of ${f(limit)} ${unit}, ${pct}%${state ? `, ${state}` : ""}`;
  return (
    <div className={cn("min-w-0", small ? "inline-flex items-center gap-2" : "space-y-1.5", className)}>
      {!small && (
        <div className="flex items-baseline justify-between gap-3 text-sm">
          <span className="text-muted-foreground">{label}</span>
          <span className={cn("wb-num tabular-nums", state && "text-destructive")}>
            {f(used)} <span className="text-muted-foreground">/ {f(limit)}</span>{state && <span className="ml-1.5">· {state}</span>}
          </span>
        </div>
      )}
      <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={limit} aria-valuenow={Math.min(used, limit)}
        aria-valuetext={text} title={small ? `${label}: ${text}` : undefined}
        className={cn("overflow-hidden rounded-full bg-muted", small ? "h-1.5 w-16" : "h-2 w-full")}>
        <div className={cn("h-full rounded-full transition-[width] duration-[var(--wb-dur)]", state ? "bg-destructive" : "bg-primary")}
          style={{ width: `${pct}%` }} />
      </div>
      {small && <span className={cn("wb-num font-mono text-xs tabular-nums", state ? "text-destructive" : "text-muted-foreground")}>{pct}%</span>}
      {!small && detail && <div className="text-xs text-muted-foreground">{detail}</div>}
    </div>
  );
}
