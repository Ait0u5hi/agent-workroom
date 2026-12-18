// @wb-kit name=wb-range title="Range switch" deps= ui= kit=wb-log
import { cn } from "@/lib/utils";
import { logAction } from "./log";

/*
 * The period switch a chart card carries (shadcn dashboard-01's 7 / 30 / 90 days): a named group of toggle buttons,
 * one pressed, said with `aria-pressed`. Every change is logged as `range.change`. On a narrow card the buttons wrap
 * rather than push the card wider.
 */

export type RangeOption = { id: string; label: string; /** Shorter label under 640 px ("7d"). */ short?: string };

export const DAY_RANGES: RangeOption[] = [
  { id: "7d", label: "7 days", short: "7d" },
  { id: "30d", label: "30 days", short: "30d" },
  { id: "90d", label: "90 days", short: "90d" },
];

export function RangeSwitch({ value, onChange, options = DAY_RANGES, label = "Period", name = "range", className }: {
  value: string; onChange: (id: string) => void; options?: RangeOption[];
  /** The group's name for assistive tech. */
  label?: string;
  /** Names the switch in the action log. */
  name?: string; className?: string;
}) {
  return (
    <div role="group" aria-label={label} className={cn("inline-flex max-w-full flex-wrap gap-0.5 rounded-lg bg-muted p-0.5 text-sm", className)}>
      {options.map((o) => {
        const on = o.id === value;
        return (
          <button key={o.id} type="button" aria-pressed={on}
            onClick={() => { if (on) return; logAction("range.change", { name, range: o.id }); onChange(o.id); }}
            className={cn("wb-press min-h-7 rounded-md px-2.5 font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
              on ? "bg-card text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground")}>
            {o.short ? <><span className="sm:hidden" aria-hidden>{o.short}</span><span className="max-sm:sr-only">{o.label}</span></> : o.label}
          </button>
        );
      })}
    </div>
  );
}
