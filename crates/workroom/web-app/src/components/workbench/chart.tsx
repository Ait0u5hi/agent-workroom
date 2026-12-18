// @wb-kit name=wb-chart title="Charts" deps= ui=button kit=wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { ErrorState } from "./load-state";
import { logAction } from "./log";

/*
 * Line, area and bar charts and a ranked bar list, in plain SVG: no chart library, so the kit adds no dependency and
 * owns every accessibility choice (sessions/20261216-kit-charts-ai.md). Colour comes only from `--chart-1..5`, which
 * the export aliases to the `series-*` roles (falling back to accent, bright, highlight, secondary, muted), so a chart
 * follows the system and the dark theme with no code. Colour is never the only cue: each series has its own dash and
 * point shape (bars: its own hatch), the legend repeats them, and every chart switches to a real table.
 */

/** `stacked` stacks the series in each bar (parts of a whole per period); the readout adds the total. */
export type ChartKind = "line" | "area" | "bar" | "stacked";
/** `tone` gives a series a role instead of the next chart colour: `danger` (destructive: hurts, failed) or `muted`
 *  (not tested, unknown), so a verdict reads the way the product speaks. The dash, shape and hatch still follow its place. */
export type ChartSeries = { key: string; label: string; tone?: "danger" | "muted" };
export type ChartRow = Record<string, string | number | null | undefined>;

const DASH = ["", "7 4", "2 3", "10 3 2 3", "1 4"];
const SHAPES = ["circle", "square", "triangle", "diamond", "cross"] as const;
const HATCH = [null, 45, -45, 0, 90];
const compact = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });
const plain = (n: number) => compact.format(n);

/** The CSS colour of series i (0-based): the system's `--chart-1..5`, repeating after five. */
export const seriesColour = (i: number) => `var(--chart-${(i % 5) + 1})`;
const colourOf = (s: ChartSeries | undefined, i: number) =>
  s?.tone === "danger" ? "var(--destructive)" : s?.tone === "muted" ? "var(--muted-foreground)" : seriesColour(i);

/** Round numbers for an axis from zero (or the lowest value, when it is negative) to just past the highest. */
export function niceTicks(min: number, max: number, count = 4): number[] {
  const lo = Math.min(0, min), hi = max > lo ? max : lo + 1;
  const raw = (hi - lo) / count, mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? 10 * mag;
  const out: number[] = [];
  for (let v = Math.floor(lo / step) * step; v < hi + step * 0.999; v += step) out.push(Number(v.toFixed(10)));
  return out;
}

function useWidth<T extends HTMLElement>(fallback = 640) {
  const ref = useRef<T>(null);
  const [width, setWidth] = useState(fallback);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(([e]) => setWidth(Math.max(160, Math.round(e.contentRect.width))));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return [ref, width] as const;
}

// --- contrast at runtime (WCAG 2.2 SC 1.4.11: a mark needs 3:1 against what it sits on) ---------------------------
function rgbOf(css: string): [number, number, number, number] | null {
  if (typeof document === "undefined") return null;
  const c = document.createElement("canvas");
  c.width = c.height = 1;
  const ctx = c.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  ctx.clearRect(0, 0, 1, 1);
  ctx.fillStyle = css;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
  return [r, g, b, a / 255];
}
const lum = ([r, g, b]: number[]) =>
  [r, g, b].map((v) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
    .reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i], 0);
export const contrastRatio = (a: number[], b: number[]) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };

/** Which series fall under 3:1 against the surface behind the chart in the live theme; re-measured when the system
 *  or the colour scheme changes (any class, style or data- attribute on <html>). Those series get an ink outline. */
function useWeakSeries(ref: React.RefObject<HTMLElement | null>, colours: string[]) {
  const [weak, setWeak] = useState<boolean[]>([]);
  const key = colours.join("|");
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof MutationObserver === "undefined") return;
    const measure = () => {
      let bg: [number, number, number, number] | null = null;
      for (let p: HTMLElement | null = el; p && !bg; p = p.parentElement) {
        const c = rgbOf(getComputedStyle(p).backgroundColor);
        if (c && c[3] > 0.9) bg = c;
      }
      bg ??= [255, 255, 255, 1];
      const probe = document.createElement("span");
      el.appendChild(probe);
      const next = key.split("|").map((colour) => {
        probe.style.color = colour;
        const c = rgbOf(getComputedStyle(probe).color);
        return c ? contrastRatio(c, bg!) < 3 : false;
      });
      probe.remove();
      setWeak((prev) => (prev.join() === next.join() ? prev : next));
    };
    measure();
    const mo = new MutationObserver(measure);
    mo.observe(document.documentElement, { attributes: true });
    return () => mo.disconnect();
  }, [ref, key]);
  return weak;
}

// --- marks -------------------------------------------------------------------------------------------------------
function Marker({ shape, x, y, r = 3.5, className, style }: {
  shape: (typeof SHAPES)[number]; x: number; y: number; r?: number; className?: string; style?: React.CSSProperties;
}) {
  const p = { className, style, vectorEffect: "non-scaling-stroke" as const };
  if (shape === "circle") return <circle cx={x} cy={y} r={r} {...p} />;
  if (shape === "square") return <rect x={x - r} y={y - r} width={r * 2} height={r * 2} {...p} />;
  if (shape === "triangle") return <path d={`M${x},${y - r * 1.2}L${x + r * 1.1},${y + r * 0.8}L${x - r * 1.1},${y + r * 0.8}Z`} {...p} />;
  if (shape === "diamond") return <path d={`M${x},${y - r * 1.3}L${x + r * 1.3},${y}L${x},${y + r * 1.3}L${x - r * 1.3},${y}Z`} {...p} />;
  return <path d={`M${x - r},${y - r}L${x + r},${y + r}M${x + r},${y - r}L${x - r},${y + r}`} {...p} strokeWidth={2} />;
}

function Swatch({ i, kind, weak, colour = seriesColour(i) }: { i: number; kind: ChartKind; weak?: boolean; colour?: string }) {
  return (
    <svg width="26" height="12" viewBox="0 0 26 12" aria-hidden className="shrink-0 overflow-visible">
      {kind === "bar" || kind === "stacked" ? (
        <>
          <rect x="6" y="1" width="14" height="10" rx="2" style={{ fill: colour }} className={cn(weak && "stroke-foreground")} />
          {HATCH[i % 5] !== null && <rect x="6" y="1" width="14" height="10" rx="2" fill={`url(#wb-hatch-key-${i % 5})`} />}
          <defs><Hatch id={`wb-hatch-key-${i % 5}`} angle={HATCH[i % 5]} /></defs>
        </>
      ) : (
        <>
          {weak && <line x1="1" x2="25" y1="6" y2="6" className="stroke-foreground" strokeWidth="4.5" strokeDasharray={DASH[i % 5]} />}
          <line x1="1" x2="25" y1="6" y2="6" style={{ stroke: colour }} strokeWidth="2.5" strokeDasharray={DASH[i % 5]} />
          <Marker shape={SHAPES[i % 5]} x={13} y={6} style={{ fill: colour, stroke: colour }}
            className={cn(weak && "stroke-foreground")} />
        </>
      )}
    </svg>
  );
}

function Hatch({ id, angle }: { id: string; angle: number | null }) {
  if (angle === null) return null;
  return (
    <pattern id={id} width="5" height="5" patternUnits="userSpaceOnUse" patternTransform={`rotate(${angle})`}>
      <line x1="0" y1="0" x2="0" y2="5" className="stroke-card" strokeWidth="1.6" strokeOpacity="0.55" />
    </pattern>
  );
}

function Legend({ series, kind, weak }: { series: ChartSeries[]; kind: ChartKind; weak: boolean[] }) {
  if (series.length < 2) return null;
  return (
    <ul className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground" aria-label="Series">
      {series.map((s, i) => (
        <li key={s.key} className="flex items-center gap-1.5"><Swatch i={i} kind={kind} weak={weak[i]} colour={colourOf(s, i)} />{s.label}</li>
      ))}
    </ul>
  );
}

/** A busy placeholder the size of the plot, so nothing jumps when the data lands. */
function ChartLoading({ height, label }: { height: number; label: string }) {
  return (
    <div role="status" aria-busy="true" aria-live="polite" className="flex items-end gap-2" style={{ height }}>
      <span className="sr-only">{label}…</span>
      {[42, 64, 50, 78, 58, 88, 70].map((h, i) => (
        <span key={i} aria-hidden className="flex-1 animate-pulse rounded-md bg-muted" style={{ height: `${h}%` }} />
      ))}
    </div>
  );
}

function ChartTable({ data, x, xLabel, series, format, caption }: {
  data: ChartRow[]; x: string; xLabel: string; series: ChartSeries[]; format: (n: number) => string; caption: ReactNode;
}) {
  return (
    <div className="max-h-80 overflow-auto rounded-xl border">
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="sticky top-0 bg-card text-left text-muted-foreground">
          <tr><th scope="col" className="px-3 py-2 font-medium">{xLabel}</th>
            {series.map((s) => <th key={s.key} scope="col" className="px-3 py-2 text-right font-medium">{s.label}</th>)}</tr>
        </thead>
        <tbody className="divide-y">
          {data.map((row, r) => (
            <tr key={r}><th scope="row" className="px-3 py-1.5 text-left font-normal">{String(row[x] ?? "")}</th>
              {series.map((s) => {
                const v = row[s.key];
                return <td key={s.key} className="wb-num px-3 py-1.5 text-right tabular-nums">{typeof v === "number" ? format(v) : "—"}</td>;
              })}</tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * One chart card: title and a one-line takeaway (say what the reader should see), the plot, a legend when there is
 * more than one series, and a Chart/Table switch. The plot is a single tab stop; arrow keys, Home and End move a
 * readout that is announced, and pointer hover moves the same readout. Bars and areas start at zero.
 */
export function Chart({ kind = "line", data, x, xLabel, series, title, summary, format = plain, height = 220, className,
  bare = false, loading, error, onRetry, empty }: {
  kind?: ChartKind; data: ChartRow[]; x: string;
  /** What the x values are, for the table header and the plot's name (default: the x key, capitalised). */
  xLabel?: string;
  series: ChartSeries[]; title?: ReactNode; summary?: ReactNode;
  format?: (n: number) => string; height?: number; className?: string;
  /** Just the plot and legend, for a parent that owns the card. */
  bare?: boolean;
  /** The data is on its way: a plot-shaped placeholder. */
  loading?: boolean;
  /** The data could not be read: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
  /** What to show when there are no rows (default: a designed blank). */
  empty?: ReactNode;
}) {
  const [view, setView] = useState<"chart" | "table">("chart");
  const [wrap, width] = useWidth<HTMLDivElement>();
  const weak = useWeakSeries(wrap, series.map((s, i) => colourOf(s, i)));
  const [active, setActive] = useState<number | null>(null);
  const uid = useId().replace(/:/g, "");
  const name = typeof title === "string" ? title : "Chart";
  const xName = xLabel ?? x.charAt(0).toUpperCase() + x.slice(1);

  const isBar = kind === "bar" || kind === "stacked";
  const geo = useMemo(() => {
    const num = (v: unknown) => (typeof v === "number" ? v : 0);
    const vals = kind === "stacked"
      ? data.map((r) => series.reduce((t, s) => t + Math.max(0, num(r[s.key])), 0))
      : data.flatMap((r) => series.map((s) => r[s.key])).filter((v): v is number => typeof v === "number");
    if (kind === "stacked") vals.push(0);
    const ticks = niceTicks(vals.length ? Math.min(...vals) : 0, vals.length ? Math.max(...vals) : 1);
    const lo = ticks[0], hi = ticks[ticks.length - 1];
    const left = Math.max(...ticks.map((t) => format(t).length)) * 7 + 14, right = 12, top = 10, bottom = 26;
    const pw = Math.max(40, width - left - right), ph = height - top - bottom, n = Math.max(1, data.length);
    const band = pw / n;
    const xAt = (i: number) => isBar ? left + band * (i + 0.5) : left + (n === 1 ? pw / 2 : (i / (n - 1)) * pw);
    const yAt = (v: number) => top + ph - ((v - lo) / (hi - lo || 1)) * ph;
    const labels = data.map((r) => String(r[x] ?? ""));
    const every = Math.max(1, Math.ceil((Math.max(...labels.map((l) => l.length), 1) * 7 + 14) / (isBar ? band : pw / Math.max(1, n - 1))));
    return { ticks, left, top, pw, ph, band, xAt, yAt, labels, every, zero: yAt(Math.max(lo, 0)) };
  }, [data, series, width, height, kind, isBar, x, format]);

  const total = (i: number) => series.reduce((t, s) => t + (typeof data[i]?.[s.key] === "number" ? Math.max(0, data[i][s.key] as number) : 0), 0);
  const readout = (i: number) =>
    `${geo.labels[i]}: ${series.map((s) => `${s.label} ${typeof data[i]?.[s.key] === "number" ? format(data[i][s.key] as number) : "no value"}`).join(", ")}${kind === "stacked" ? `, total ${format(total(i))}` : ""}`;

  const move = (i: number) => setActive(Math.max(0, Math.min(data.length - 1, i)));
  const onKey = (e: KeyboardEvent) => {
    const at = active ?? -1;
    const to = { ArrowRight: at + 1, ArrowDown: at + 1, ArrowLeft: at - 1, ArrowUp: at - 1, Home: 0, End: data.length - 1 }[e.key];
    if (to !== undefined) { e.preventDefault(); move(to); }
    if (e.key === "Escape") setActive(null);
  };
  const fromPointer = (clientX: number, el: Element) => {
    const px = clientX - el.getBoundingClientRect().left - geo.left;
    const i = isBar ? Math.floor(px / geo.band) : Math.round((px / geo.pw) * (data.length - 1));
    if (i >= 0 && i < data.length) setActive(i);
  };

  const plot = (
    <div ref={wrap} className="relative">
      <div
        // An index slider over the points: the standard keys (arrows, Home, End) and a value text that screen readers
        // announce on every move, with no live region of our own.
        role="slider" tabIndex={0} aria-orientation="horizontal"
        aria-label={`${name}: ${kind} chart of ${series.map((s) => s.label).join(" and ")} by ${xName.toLowerCase()}, ${data.length} points`}
        aria-valuemin={0} aria-valuemax={Math.max(0, data.length - 1)} aria-valuenow={active ?? 0}
        aria-valuetext={active === null ? "Use the arrow keys to read each point" : readout(active)}
        onKeyDown={onKey} onFocus={() => active === null && data.length && move(0)} onBlur={() => setActive(null)}
        onPointerMove={(e) => fromPointer(e.clientX, e.currentTarget)} onPointerLeave={() => setActive(null)}
        className="rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card"
      >
        <svg width={width} height={height} className="block overflow-visible text-[11px]" aria-hidden>
          <defs>{series.map((_, i) => <Hatch key={i} id={`${uid}-h${i}`} angle={HATCH[i % 5]} />)}</defs>
          {geo.ticks.map((t) => (
            <g key={t}>
              <line x1={geo.left} x2={geo.left + geo.pw} y1={geo.yAt(t)} y2={geo.yAt(t)}
                className={t === 0 ? "stroke-border" : "stroke-border/60"} strokeDasharray={t === 0 ? "" : "2 4"} />
              <text x={geo.left - 8} y={geo.yAt(t)} dy="0.32em" textAnchor="end" className="wb-num fill-muted-foreground tabular-nums">{format(t)}</text>
            </g>
          ))}
          {geo.labels.map((l, i) => i % geo.every === 0 && (
            <text key={i} x={geo.xAt(i)} y={geo.top + geo.ph + 18} textAnchor="middle" className="fill-muted-foreground">{l}</text>
          ))}
          {active !== null && !isBar && (
            <line x1={geo.xAt(active)} x2={geo.xAt(active)} y1={geo.top} y2={geo.top + geo.ph} className="stroke-foreground/30" />
          )}
          {active !== null && isBar && (
            <rect x={geo.left + geo.band * active} y={geo.top} width={geo.band} height={geo.ph} className="fill-muted/60" />
          )}
          {series.map((s, si) => {
            const colour = colourOf(s, si);
            const pts = data.map((r, i) => (typeof r[s.key] === "number" ? [geo.xAt(i), geo.yAt(r[s.key] as number)] : null));
            if (kind === "stacked") {
              // Each series sits on the ones before it; a 1 px gap of card between parts keeps them apart even where
              // two neighbouring colours are close, and the hatch (series 2 on) tells them apart without colour.
              const w = geo.band * 0.6;
              return (
                <g key={s.key}>
                  {data.map((r, i) => {
                    const v = typeof r[s.key] === "number" ? Math.max(0, r[s.key] as number) : 0;
                    if (!v) return null;
                    const base = series.slice(0, si).reduce((t, p) => t + (typeof r[p.key] === "number" ? Math.max(0, r[p.key] as number) : 0), 0);
                    const yTop = geo.yAt(base + v), yBot = geo.yAt(base);
                    const bx = geo.xAt(i) - w / 2, h = Math.max(1, yBot - yTop - 1);
                    return (
                      <g key={i}>
                        <rect x={bx} y={yTop} width={w} height={h} rx={1.5} style={{ fill: colour }}
                          className={cn(weak[si] && "stroke-foreground")} strokeWidth={weak[si] ? 1 : 0} />
                        {HATCH[si % 5] !== null && <rect x={bx} y={yTop} width={w} height={h} rx={1.5} fill={`url(#${uid}-h${si})`} />}
                      </g>
                    );
                  })}
                </g>
              );
            }
            if (kind === "bar") {
              const w = (geo.band * 0.72) / series.length;
              return (
                <g key={s.key}>
                  {pts.map((p, i) => p && (() => {
                    const bx = geo.xAt(i) - (geo.band * 0.72) / 2 + w * si, y0 = Math.min(p[1], geo.zero), h = Math.max(1, Math.abs(geo.zero - p[1]));
                    return (
                      <g key={i}>
                        <rect x={bx + 0.5} y={y0} width={Math.max(1, w - 1)} height={h} rx={Math.min(3, w / 3)} style={{ fill: colour }}
                          className={cn(weak[si] && "stroke-foreground")} strokeWidth={weak[si] ? 1 : 0} />
                        {HATCH[si % 5] !== null && <rect x={bx + 0.5} y={y0} width={Math.max(1, w - 1)} height={h} rx={Math.min(3, w / 3)} fill={`url(#${uid}-h${si})`} />}
                      </g>
                    );
                  })())}
                </g>
              );
            }
            const segs = pts.reduce<number[][][]>((acc, p) => { if (p) acc[acc.length - 1].push(p); else if (acc[acc.length - 1].length) acc.push([]); return acc; }, [[]]).filter((g) => g.length);
            return (
              <g key={s.key}>
                {kind === "area" && segs.map((g, k) => (
                  <path key={k} d={`M${g[0][0]},${geo.zero}L${g.map((p) => p.join(",")).join("L")}L${g[g.length - 1][0]},${geo.zero}Z`}
                    style={{ fill: colour }} fillOpacity={series.length > 1 ? 0.12 : 0.16} />
                ))}
                {weak[si] && segs.map((g, k) => (
                  // A colour under 3:1 rides on an ink casing, so the line itself clears SC 1.4.11.
                  <polyline key={`c${k}`} points={g.map((p) => p.join(",")).join(" ")} fill="none" className="stroke-foreground"
                    strokeWidth={4.25} strokeLinejoin="round" strokeLinecap="round" strokeDasharray={DASH[si % 5]} />
                ))}
                {segs.map((g, k) => (
                  <polyline key={k} points={g.map((p) => p.join(",")).join(" ")} fill="none" style={{ stroke: colour }}
                    strokeWidth={2.25} strokeLinejoin="round" strokeLinecap="round" strokeDasharray={DASH[si % 5]} />
                ))}
                {pts.map((p, i) => p && (data.length <= 16 || active === i) && (
                  <Marker key={i} shape={SHAPES[si % 5]} x={p[0]} y={p[1]} r={active === i ? 4.5 : 3}
                    style={{ fill: colour, stroke: weak[si] ? undefined : colour }} className={cn(weak[si] ? "stroke-foreground" : "", "stroke-[1.5]")} />
                ))}
              </g>
            );
          })}
        </svg>
      </div>
      {active !== null && data[active] && (
        <div aria-hidden
          className="pointer-events-none absolute top-0 z-10 min-w-32 -translate-x-1/2 rounded-lg border bg-popover px-3 py-2 text-xs text-popover-foreground shadow-md"
          style={{ left: Math.min(Math.max(geo.xAt(active), 70), width - 70) }}>
          <div className="mb-1 font-medium">{geo.labels[active]}</div>
          {series.map((s, si) => (
            <div key={s.key} className="flex items-center justify-between gap-3">
              <span className="flex items-center gap-1.5 text-muted-foreground"><Swatch i={si} kind={kind} weak={weak[si]} colour={colourOf(s, si)} />{s.label}</span>
              <span className="wb-num font-medium tabular-nums">{typeof data[active][s.key] === "number" ? format(data[active][s.key] as number) : "—"}</span>
            </div>
          ))}
          {kind === "stacked" && (
            <div className="mt-1 flex items-center justify-between gap-3 border-t pt-1">
              <span className="text-muted-foreground">Total</span><span className="wb-num font-medium tabular-nums">{format(total(active))}</span>
            </div>
          )}
        </div>
      )}
    </div>
  );

  const body = error ? <ErrorState name="chart" title="This chart didn’t load" body={error} onRetry={onRetry} />
    : loading ? <ChartLoading height={height} label={`Loading ${name}`} />
    : data.length === 0 ? (empty ?? <EmptyState title="No data yet" body="Points appear here as soon as there is something to plot." />)
    : view === "table" ? <ChartTable data={data} x={x} xLabel={xName} series={series} format={format} caption={title ?? name} />
    : <div className="space-y-3">{plot}<Legend series={series} kind={kind} weak={weak} /></div>;

  const toggle = !loading && !error && data.length > 0 && (
    <Button type="button" variant="ghost" size="sm" className="wb-press h-8 rounded-full text-muted-foreground"
      aria-pressed={view === "table"}
      onClick={() => { const next = view === "chart" ? "table" : "chart"; logAction("chart.view", { chart: name, view: next }); setView(next); }}>
      {view === "chart" ? "Show as table" : "Show as chart"}
    </Button>
  );

  if (bare) return <div className={className}>{body}</div>;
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

/**
 * A ranked list of bars, label and value on one line: the readable answer to "which is biggest" (top pages, costs
 * by agent). Bars use the first series colour; the value is the figure, the bar only its shape, so the list is a
 * real list for assistive tech and needs no chart semantics.
 */
export function BarList({ items, format = plain, title, className, loading, error, onRetry, empty, onSelect }: {
  items: { label: ReactNode; value: number; id?: string }[]; format?: (n: number) => string; title?: ReactNode;
  className?: string; loading?: boolean; error?: ReactNode; onRetry?: () => void; empty?: ReactNode;
  /** Makes each row a button; the click is logged as `barlist.open`. */
  onSelect?: (item: { label: ReactNode; value: number; id?: string }) => void;
}) {
  const max = Math.max(1, ...items.map((i) => i.value));
  const rows = error ? <ErrorState name="barlist" title="This list didn’t load" body={error} onRetry={onRetry} />
    : loading ? (
      <div role="status" aria-busy="true" className="space-y-2.5">
        <span className="sr-only">Loading…</span>
        {[90, 70, 52, 38, 24].map((w, i) => <span key={i} aria-hidden className="block h-7 animate-pulse rounded-md bg-muted" style={{ width: `${w}%` }} />)}
      </div>
    ) : items.length === 0 ? (empty ?? <EmptyState title="Nothing ranked yet" body="Rows appear here once there are values to compare." />)
    : (
      <ol className="space-y-1.5">
        {[...items].sort((a, b) => b.value - a.value).map((it, i) => {
          const inner = (
            <>
              <span className="absolute inset-y-0 left-0 rounded-md" style={{ width: `${(it.value / max) * 100}%`, background: `color-mix(in oklab, ${seriesColour(0)} 22%, transparent)` }} aria-hidden />
              <span className="relative min-w-0 truncate">{it.label}</span>
              <span className="wb-num relative font-medium tabular-nums">{format(it.value)}</span>
            </>
          );
          const row = "relative flex w-full items-center justify-between gap-3 rounded-md px-2.5 py-1.5 text-left text-sm";
          return (
            <li key={it.id ?? i}>
              {onSelect ? (
                <button type="button" className={cn(row, "wb-press transition-[background-color,transform] hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring")}
                  onClick={() => { logAction("barlist.open", { id: it.id ?? i }); onSelect(it); }}>{inner}</button>
              ) : <div className={row}>{inner}</div>}
            </li>
          );
        })}
      </ol>
    );
  return (
    <section className={cn("wb-enter wb-lift min-w-0 rounded-2xl bg-card p-4 md:p-5", className)}>
      {title && <h3 className="text-balance mb-3 font-display text-lg font-semibold tracking-tight">{title}</h3>}
      {rows}
    </section>
  );
}
