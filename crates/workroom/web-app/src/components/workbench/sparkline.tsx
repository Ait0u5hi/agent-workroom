// @wb-kit name=wb-sparkline title="Sparkline" deps= ui=
import { cn } from "@/lib/utils";

/** A filled trend line in the accent; decorative, so hidden from assistive tech (pair it with a figure). */
export function Sparkline({ data, className }: { data: number[]; className?: string }) {
  if (data.length < 2) return null;
  const max = Math.max(...data), min = Math.min(...data), w = 120, h = 36;
  const y = (v: number) => h - 2 - ((v - min) / (max - min || 1)) * (h - 6);
  const pts = data.map((v, i) => `${(i / (data.length - 1)) * w},${y(v)}`).join(" ");
  return (
    <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" className={cn("h-9 w-28", className)} aria-hidden>
      <polyline points={`0,${h} ${pts} ${w},${h}`} className="fill-primary/10 stroke-none" />
      <polyline points={pts} className="fill-none stroke-primary" strokeWidth="2" strokeLinejoin="round"
        strokeLinecap="round" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
