// @wb-kit name=wb-load-state title="Loading and error states" deps=lucide-react ui=button kit=wb-log
import type { ReactNode } from "react";
import { AlertTriangle, RotateCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

/** Rows shaped like the rows that will arrive (avatar, two lines, a bar), so nothing jumps when they do. The region
 *  is busy for assistive tech and says what it is waiting for. research/product-polish.md P10, P12. */
export function LoadingRows({ rows = 4, label = "Loading", className }: { rows?: number; label?: string; className?: string }) {
  return (
    <div role="status" aria-busy="true" aria-live="polite" className={cn("divide-y", className)}>
      <span className="sr-only">{label}…</span>
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="flex items-center gap-3 px-5 py-3.5" aria-hidden>
          <span className="size-8 shrink-0 animate-pulse rounded-full bg-muted" />
          <span className="flex-1 space-y-2">
            <span className="block h-3 animate-pulse rounded bg-muted" style={{ width: `${70 - i * 9}%` }} />
            <span className="block h-2.5 w-1/3 animate-pulse rounded bg-muted/70" />
          </span>
          <span className="hidden h-1.5 w-40 animate-pulse rounded-full bg-muted md:block" />
        </div>
      ))}
    </div>
  );
}

/** A figure-sized placeholder for a stat while its number loads. */
export function LoadingFigure({ label = "Loading" }: { label?: string }) {
  return (
    <span role="status" aria-busy="true" className="inline-block h-12 w-28 animate-pulse rounded-lg bg-muted">
      <span className="sr-only">{label}…</span>
    </span>
  );
}

/** What failed, in words, what to do next, and a retry that is logged as `<name>.retry`. Never an apology. */
export function ErrorState({ name = "view", title = "This didn’t load", body, onRetry, action }: {
  name?: string; title?: ReactNode; body?: ReactNode; onRetry?: () => void; action?: ReactNode;
}) {
  return (
    <div role="alert" className="flex flex-col items-center gap-3 px-6 py-12 text-center">
      <span className="grid size-12 place-items-center rounded-2xl bg-destructive/10 text-destructive"><AlertTriangle className="size-5" /></span>
      <div className="font-display text-lg font-bold tracking-tight">{title}</div>
      {body && <p className="max-w-sm text-sm text-muted-foreground">{body}</p>}
      {onRetry && (
        <Button variant="outline" className="wb-press h-9 rounded-full" onClick={() => { logAction(`${name}.retry`); onRetry(); }}>
          <RotateCw className="size-4" /> Try again
        </Button>
      )}
      {action}
    </div>
  );
}
