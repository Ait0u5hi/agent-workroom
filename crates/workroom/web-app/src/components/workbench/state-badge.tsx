// @wb-kit name=wb-state-badge title="State badge" deps=lucide-react ui=
import type { ReactNode } from "react";
import { AlertTriangle, Check, CircleDashed, CircleHelp, Eye, Info, Minus, PauseCircle, TrendingDown, TrendingUp } from "lucide-react";
import { cn } from "@/lib/utils";

export type RunState = "running" | "review" | "done" | "queued" | "paused" | "failed";

/** A verdict or status that is not a run: what a result means (positive: helps; negative: hurts; neutral: no clear
 *  effect; caution: no verdict yet; pending: not tested; info: worth knowing). The word is the product's own. */
export type BadgeTone = "positive" | "negative" | "neutral" | "caution" | "pending" | "info";

const label: Record<RunState, string> = {
  running: "Running", review: "Needs you", done: "Done", queued: "Queued", paused: "Paused", failed: "Failed",
};

const TONE: Record<BadgeTone, { look: string; icon: typeof Check }> = {
  positive: { look: "bg-[var(--wb-s-green-bg,color-mix(in_oklab,var(--primary),transparent_88%))] text-[var(--wb-s-green,var(--primary))]", icon: TrendingUp },
  negative: { look: "bg-[var(--wb-s-red-bg,color-mix(in_oklab,var(--destructive),transparent_88%))] text-[var(--wb-s-red,var(--destructive))] ring-1 ring-[color-mix(in_oklab,var(--wb-s-red,var(--destructive)),transparent_70%)]", icon: TrendingDown },
  neutral: { look: "bg-muted text-muted-foreground", icon: Minus },
  caution: { look: "bg-[var(--wb-s-amber-bg,var(--muted))] text-[var(--wb-s-amber,var(--foreground))]", icon: CircleHelp },
  pending: { look: "border border-dashed border-border text-muted-foreground", icon: CircleDashed },
  info: { look: "bg-[var(--wb-s-blue-bg,var(--muted))] text-[var(--wb-s-blue,var(--foreground))]", icon: Info },
};

type RunProps = { state: RunState; className?: string };
type ToneProps = {
  tone: BadgeTone;
  /** The word on the pill ("helps", "3 won"). */
  label: ReactNode;
  /** An icon in place of the tone's own (lucide). */
  icon?: typeof Check;
  size?: "sm" | "lg";
  className?: string;
};

/**
 * One calm pill for a state. A run passes `state` (only `running` carries the accent and a live pulse; `review` is
 * outlined to ask for you). Anything else, such as a test verdict or a finding's kind, passes `tone` and its own
 * `label`: the word carries the meaning, the icon repeats it, and the colour comes from the status roles
 * (`--wb-s-*`, falling back to the theme's primary, destructive and muted), so a verdict never rests on colour alone.
 */
export function StateBadge(props: RunProps | ToneProps) {
  if ("tone" in props) {
    const { tone, label: word, icon, size = "sm", className } = props;
    const T = TONE[tone] ?? TONE.neutral;
    const Icon = icon ?? T.icon;
    return (
      <span data-tone={tone} className={cn("inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full font-semibold",
        size === "lg" ? "px-3 py-1.5 text-sm" : "px-2 py-0.5 text-xs", T.look, className)}>
        <Icon className={size === "lg" ? "size-4" : "size-3.5"} aria-hidden /> {word}
      </span>
    );
  }
  const { state, className } = props;
  const base = "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-semibold whitespace-nowrap";
  if (state === "running")
    return (
      <span className={cn(base, "bg-primary/10 text-[color-mix(in_oklab,var(--primary),var(--foreground)_25%)]", className)}>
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
