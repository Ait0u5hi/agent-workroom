// @wb-kit name=wb-sparkline title="Sparkline" deps= ui=
import { cn } from "@/lib/utils";

/** A filled trend line in the accent. Decorative by default (pair it with a figure); give it a `label` ("Runs per
 *  day") and it becomes an image whose name says the range, first and last value, so a reader without sight gets
 *  the trend too. `series` picks `--chart-N` instead of the accent. */
export function Sparkline({ data, className, label, series, format = String }: {
  data: number[]; className?: string; label?: string; series?: 1 | 2 | 3 | 4 | 5; format?: (n: number) => string;
}) {
  if (data.length < 2) return null;
  const max = Math.max(...data), min = Math.min(...data), w = 120, h = 36;
  const y = (v: number) => h - 2 - ((v - min) / (max - min || 1)) * (h - 6);
  const pts = data.map((v, i) => `${(i / (data.length - 1)) * w},${y(v)}`).join(" ");
  const first = data[0], last = data[data.length - 1];
  const name = label && `${label}: ${last > first ? "up" : last < first ? "down" : "flat"} from ${format(first)} to ${format(last)}, low ${format(min)}, high ${format(max)}`;
  const colour = series ? { stroke: `var(--chart-${series})`, fill: `var(--chart-${series})` } : undefined;
  return (
    <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" className={cn("h-9 w-28", className)}
      {...(name ? { role: "img", "aria-label": name } : { "aria-hidden": true })}>
      <polyline points={`0,${h} ${pts} ${w},${h}`} className={cn("stroke-none", !colour && "fill-primary/10")}
        style={colour && { fill: colour.fill, fillOpacity: 0.12 }} />
      <polyline points={pts} className={cn("fill-none", !colour && "stroke-primary")} style={colour && { stroke: colour.stroke }}
        strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
