// @wb-kit name=wb-issue-list title="Issue list" deps=lucide-react ui=button kit=wb-log,wb-copy,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useId, useState, type ReactNode } from "react";
import { AlertTriangle, Check, ChevronDown, CircleAlert, Copy, Info } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";
import { copyText } from "./copy";

/** How loud a kind of issue is. danger: something is wrong now; warn: something is broken and easy to fix;
 *  info: worth a look; note: housekeeping. The order of `kinds` is the order of the list. */
export type IssueTone = "danger" | "warn" | "info" | "note";
export type IssueKind = { label: string; plural?: string; tone: IssueTone };
export type Issue = {
  id: string;
  /** A key of `kinds`. */
  kind: string;
  /** One sentence that says what is wrong, in the reader's words: "Claude Code reads 2 copies of pdf". */
  title: ReactNode;
  /** Where it applies, as a short chip: "in Claude Code". */
  scope?: ReactNode;
  /** Why it matters or how it was found, shown when the row is open. */
  why?: ReactNode;
  /** What to do about it, shown when the row is open. */
  fix?: ReactNode;
  /** Files or folders involved: shortened in the middle, full path on hover, each with Copy. */
  paths?: string[];
  /** Links or buttons, shown when the row is open. */
  actions?: ReactNode;
};

const TONE: Record<IssueTone, { badge: string; bar: string; icon: typeof Info }> = {
  danger: { badge: "bg-[var(--wb-s-red-bg,color-mix(in_oklab,var(--destructive),transparent_88%))] text-[var(--wb-s-red,var(--destructive))]", bar: "bg-[var(--wb-s-red,var(--destructive))]", icon: AlertTriangle },
  warn: { badge: "bg-[var(--wb-s-amber-bg,var(--muted))] text-[var(--wb-s-amber,var(--foreground))]", bar: "bg-[var(--wb-s-amber,var(--foreground))]", icon: CircleAlert },
  info: { badge: "bg-[var(--wb-s-blue-bg,var(--muted))] text-[var(--wb-s-blue,var(--foreground))]", bar: "bg-[var(--wb-s-blue,var(--primary))]", icon: Info },
  note: { badge: "bg-muted text-muted-foreground", bar: "bg-muted-foreground/50", icon: Info },
};

/** A long path, shortened in the middle so the start (where) and the end (what) both stay: a segment over 18
 *  characters keeps its ends, and the middle segments go once the whole is over `max`. */
export function shortPath(p: string, max = 60): string {
  if (p.length <= max) return p;
  const seg = p.split("/").map((s) => (s.length > 18 ? `${s.slice(0, 8)}…${s.slice(-6)}` : s));
  let out = seg.join("/");
  if (out.length <= max || seg.length <= 4) return out;
  const head = seg.slice(0, 2), tail = seg.slice(-2);
  out = [...head, "…", ...tail].join("/");
  return out;
}

function PathRow({ path }: { path: string }) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    logAction("issue.copy-path", { path });
    // wb-copy falls back where the Clipboard API is missing (a tool served over plain http on a LAN address).
    void copyText(path).then((ok) => { if (ok) { setCopied(true); setTimeout(() => setCopied(false), 1400); } });
  };
  return (
    <li className="flex min-w-0 items-center gap-1">
      <code title={path} className="min-w-0 truncate rounded-md bg-muted px-1.5 py-0.5 font-mono text-xs">{shortPath(path)}</code>
      <Button type="button" variant="ghost" size="icon" className="wb-press size-8 shrink-0 text-muted-foreground" onClick={copy}
        aria-label={copied ? "Copied" : `Copy ${path}`}>
        {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
      </Button>
    </li>
  );
}

function Row({ issue, kind }: { issue: Issue; kind: IssueKind }) {
  const [open, setOpen] = useState(false);
  const body = useId();
  const tone = TONE[kind.tone];
  const hasMore = Boolean(issue.why || issue.fix || issue.paths?.length || issue.actions);
  return (
    <li data-kind={issue.kind} data-issue={issue.id} className="relative">
      <span aria-hidden className={cn("absolute inset-y-3 left-0 w-0.5 rounded-full", tone.bar)} />
      <button type="button" aria-expanded={hasMore ? open : undefined} aria-controls={hasMore ? body : undefined} disabled={!hasMore}
        onClick={() => { logAction(open ? "issue.close" : "issue.open", { id: issue.id, kind: issue.kind }); setOpen(!open); }}
        className="wb-press grid w-full grid-cols-[1fr_auto] items-start gap-x-3 gap-y-1 px-5 py-3 text-left transition-[background-color] duration-[var(--wb-dur,180ms)] hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring disabled:cursor-default disabled:hover:bg-transparent sm:grid-cols-[7.5rem_1fr_auto] sm:items-center">
        <span className={cn("inline-flex w-fit items-center gap-1 whitespace-nowrap rounded-md px-1.5 py-0.5 text-[11px] font-semibold", tone.badge)}>
          <tone.icon className="size-3" aria-hidden />{kind.label}
        </span>
        <span className="col-span-2 row-start-2 min-w-0 sm:col-span-1 sm:row-start-auto">
          <span className="text-pretty text-sm font-medium">{issue.title}</span>
          {issue.scope && <span className="ml-2 inline-flex whitespace-nowrap rounded-md bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground">{issue.scope}</span>}
        </span>
        {hasMore ? <ChevronDown aria-hidden className={cn("col-start-2 row-start-1 size-4 justify-self-end text-muted-foreground transition-transform duration-[var(--wb-dur,180ms)] sm:col-start-auto sm:row-start-auto", open && "rotate-180")} /> : <span />}
      </button>
      {hasMore && open && (
        <div id={body} className="space-y-2 px-5 pb-4 text-sm sm:pl-[calc(7.5rem+2rem)]">
          {issue.why && <p className="text-muted-foreground">{issue.why}</p>}
          {issue.fix && <p><span className="font-semibold">What to do: </span>{issue.fix}</p>}
          {issue.paths && issue.paths.length > 0 && <ul aria-label="Where" className="space-y-0.5">{issue.paths.map((p) => <PathRow key={p} path={p} />)}</ul>}
          {issue.actions && <div className="flex flex-wrap gap-x-4 gap-y-1 pt-1 text-sm">{issue.actions}</div>}
        </div>
      )}
    </li>
  );
}

/** Findings as a short, ranked list instead of a wall of cards: a summary of counts that doubles as a filter, one line
 *  per issue (kind, a sentence, where), the why, the fix and the paths behind a disclosure, and only the first
 *  `limit` rows until Show all. Kinds are ranked by the order of `kinds`. For an inbox of things to act on (one action per row, snooze, done, urgency groups), use wb-attention. */
export function IssueList({ title = "Needs attention", id, issues, kinds, limit = 6, empty, loading, error, onRetry, className }: {
  title?: ReactNode;
  /** The heading's id, for links that scroll here. */
  id?: string;
  issues: Issue[];
  kinds: Record<string, IssueKind>;
  /** Rows shown before Show all. */
  limit?: number;
  empty?: ReactNode;
  /** Issues are on their way: skeleton rows. */
  loading?: boolean;
  /** Issues could not be read: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
  className?: string;
}) {
  const [only, setOnly] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  const order = Object.keys(kinds);
  const rank = (k: string) => { const i = order.indexOf(k); return i < 0 ? order.length : i; };
  const sorted = issues.map((x, i) => [x, i] as const).sort((a, b) => rank(a[0].kind) - rank(b[0].kind) || a[1] - b[1]).map(([x]) => x);
  const byKind = order.map((k) => [k, sorted.filter((x) => x.kind === k).length] as const).filter(([, n]) => n > 0);
  // A kind filter whose kind has gone from the list (a rescan cleared it) falls back to All: the chip row that holds All
  // hides when one kind is left, so a kept filter would show an empty list with no way out.
  const active = only !== null && byKind.some(([k]) => k === only) ? only : null;
  const shownAll = active ? sorted.filter((x) => x.kind === active) : sorted;
  const shown = all ? shownAll : shownAll.slice(0, limit);
  const fallback: IssueKind = { label: "Issue", tone: "note" };
  const chip = (key: string | null, label: ReactNode, n: number) => (
    <button key={key ?? "all"} type="button" aria-pressed={active === key}
      onClick={() => { logAction("issues.filter", { kind: key }); setOnly(key); setAll(false); }}
      className={cn("wb-press inline-flex min-h-8 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-[background-color,color] duration-[var(--wb-dur,180ms)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
        active === key ? "border-foreground bg-foreground text-background" : "bg-card text-foreground hover:bg-muted")}>
      {key && <span aria-hidden className={cn("size-1.5 rounded-full", TONE[(kinds[key] ?? fallback).tone].bar)} />}
      {label} <span className="wb-num tabular-nums opacity-70">{n}</span>
    </button>
  );
  return (
    <section aria-labelledby={id} className={cn("wb-enter rounded-2xl bg-card ring-1 ring-border", className)} data-state={loading ? "loading" : error ? "error" : issues.length ? "issues" : "clear"}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-5 pb-3 pt-4">
        {/* tabIndex -1: a scroll-and-focus target for links into this list, not a control, so no ring */}
        <h2 id={id} tabIndex={-1} className="text-balance font-display text-xl font-bold tracking-tight focus:outline-none">{title}</h2>
        {!loading && !error && <span className="wb-num rounded-full bg-muted px-2 py-0.5 text-xs font-semibold tabular-nums" data-count={id}>{issues.length}</span>}
      </div>
      {error ? <ErrorState name="issues" title="Issues didn’t load" body={error} onRetry={onRetry} />
        : loading ? <LoadingRows label="Loading issues" rows={3} />
        : issues.length === 0 ? (empty ?? <EmptyState icon={<Check className="size-5" />} title="Nothing needs attention" body="Issues show up here as soon as a check finds one." />)
        : (
          <>
            {byKind.length > 1 && (
              <div role="group" aria-label="Show only" className="flex flex-wrap gap-2 px-5 pb-3">
                {chip(null, "All", issues.length)}
                {byKind.map(([k, n]) => chip(k, n === 1 ? (kinds[k] ?? fallback).label : ((kinds[k] ?? fallback).plural ?? (kinds[k] ?? fallback).label), n))}
              </div>
            )}
            <ol className="divide-y border-t">{shown.map((x) => <Row key={x.id} issue={x} kind={kinds[x.kind] ?? fallback} />)}</ol>
            {shownAll.length > limit && (
              <div className="border-t px-5 py-2.5">
                <button type="button" onClick={() => { logAction("issues.more", { all: !all, n: shownAll.length }); setAll(!all); }}
                  className="wb-press min-h-8 text-sm font-medium text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                  {all ? "Show fewer" : `Show all ${shownAll.length}`}
                </button>
              </div>
            )}
          </>
        )}
    </section>
  );
}
