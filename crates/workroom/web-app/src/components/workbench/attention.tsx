// @wb-kit name=wb-attention title="Needs attention" deps=lucide-react ui=button,dropdown-menu kit=wb-log,wb-copy,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useId, useState, type ReactNode } from "react";
import { AlarmClock, Check, ChevronRight, CircleDot, Copy, Info, MoreHorizontal, OctagonAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import { copyText } from "./copy";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";

/** How much it needs the reader, in three words the reader already uses: something is stopped, something waits on
 *  them, something they may want to know. */
export type Urgency = "blocking" | "needs-you" | "fyi";

/** A short kind label beside the title ("DUPLICATE", "PARSE ERROR"). The word carries the meaning; `tone` only tints
 *  it from the roles (danger = destructive, the rest muted), so a tag never says anything by colour alone. */
export type AttentionTag = { label: string; tone?: "danger" | "muted" };

/** The row's one thing to do: run something, or (for a read-only app that only tells) copy the command that fixes it. */
export type AttentionAction = { label: string; run: () => void } | { label: string; copy: string };

export type AttentionItem = {
  id: string;
  /** What needs attention, as a short noun phrase ("Nightly sync failed"). */
  title: ReactNode;
  /** Why it is here and what happens if nobody acts, one sentence. This is the line a dashboard usually leaves out. */
  why?: ReactNode;
  urgency: Urgency;
  /** Kind tags beside the title, and where it applies ("in GitHub Copilot") as a mono chip. */
  tags?: AttentionTag[]; scope?: ReactNode;
  /** Where it comes from (a skill, a repo, an agent) and when, shown small in mono. */
  source?: ReactNode; when?: string;
  /** Evidence (file paths, a log excerpt), folded under the row so the row stays one line of why. */
  details?: ReactNode;
  /** Rows that share a subject fold into one row when the list has `fold` (Sentry's grouping: many findings, one
   *  thing to fix). Use the plain name, e.g. a skill's name. */
  subject?: string;
  action?: AttentionAction;
  /** The title links here when there is no action. */
  href?: string;
};

const LOOK: Record<Urgency, { word: string; icon: typeof CircleDot; mark: string }> = {
  blocking: { word: "Blocking", icon: OctagonAlert, mark: "text-destructive" },
  "needs-you": { word: "Needs you", icon: CircleDot, mark: "text-primary" },
  fyi: { word: "For your information", icon: Info, mark: "text-muted-foreground" },
};
const ORDER: Urgency[] = ["blocking", "needs-you", "fyi"];

/** The snooze choices from Linear's and Aviator's inboxes, minus the custom picker. */
export const SNOOZE = [
  { id: "1h", label: "For an hour" },
  { id: "tomorrow", label: "Until tomorrow" },
  { id: "week", label: "Until next week" },
] as const;
export type SnoozeFor = (typeof SNOOZE)[number]["id"];

/** A row as drawn: one item, or a subject's items folded together (urgency is the most urgent of them). */
type Entry = { key: string; urgency: Urgency; items: AttentionItem[] };

function entries(items: AttentionItem[], fold: boolean): Entry[] {
  if (!fold) return items.map((i) => ({ key: i.id, urgency: i.urgency, items: [i] }));
  const by = new Map<string, Entry>();
  const out: Entry[] = [];
  for (const i of items) {
    const k = i.subject ?? `#${i.id}`;
    const e = by.get(k);
    if (e) {
      e.items.push(i);
      if (ORDER.indexOf(i.urgency) < ORDER.indexOf(e.urgency)) e.urgency = i.urgency;
    } else {
      const n: Entry = { key: k, urgency: i.urgency, items: [i] };
      by.set(k, n);
      out.push(n);
    }
  }
  // The most urgent finding leads a folded row.
  for (const e of out) e.items.sort((a, b) => ORDER.indexOf(a.urgency) - ORDER.indexOf(b.urgency));
  return out;
}

/**
 * What needs a person, sorted by how much (survey 2026-12-16: Linear's Priority inbox, Aviator's attention sections,
 * Slack's Activity triage, Front; the Skill Hall audit for read-only apps). Three groups, Blocking, Needs you and For
 * your information, each named in words and marked with its own icon so urgency never rests on colour; inside a group
 * the caller's order stands. Every row says what, why and where from, with kind tags, a scope chip and folded evidence
 * when given, and one action: run it, or copy the command that fixes it.
 *
 * - `fold` folds rows that share a `subject` into one row with every kind it has and the findings inside, so one
 *   skill with three problems is one thing to fix, not three rows.
 * - Snooze and Mark done live in a row menu only when onSnooze or onDone is given (a read-only app has neither). A row
 *   leaves at once when snoozed or done and the header count follows. Everything is logged as attention.*.
 * - `limit` shows the first n (by urgency) for a cockpit card, with a "Show all n" link that calls onShowAll.
 *
 * Which list: NeedsAttention is the inbox of things a person acts on (run, approve, copy a fix, snooze, done), sorted
 * by urgency. For a scanner's read-only findings sorted by kind, with kind filters and paths to copy, use wb-issue-list.
 */
export function NeedsAttention({ items, title = "Needs attention", fold, onSnooze, onDone, limit, onShowAll, loading, error, onRetry, className }: {
  items: AttentionItem[]; title?: ReactNode;
  fold?: boolean;
  onSnooze?: (item: AttentionItem, until: SnoozeFor) => void;
  onDone?: (item: AttentionItem) => void;
  limit?: number; onShowAll?: () => void;
  loading?: boolean; error?: ReactNode; onRetry?: () => void; className?: string;
}) {
  const [gone, setGone] = useState<Set<string>>(new Set());
  const heading = useId();
  const open = entries(items.filter((i) => !gone.has(i.id)), !!fold);
  const sorted = ORDER.flatMap((u) => open.filter((e) => e.urgency === u));
  const shown = limit ? sorted.slice(0, limit) : sorted;
  const blocking = open.filter((e) => e.urgency === "blocking").length;
  const drop = (e: Entry) => setGone((g) => { const n = new Set(g); e.items.forEach((i) => n.add(i.id)); return n; });
  const snooze = onSnooze && ((e: Entry, until: SnoozeFor) => {
    logAction("attention.snooze", { ids: e.items.map((i) => i.id), until }); drop(e); e.items.forEach((i) => onSnooze(i, until));
  });
  const done = onDone && ((e: Entry) => {
    logAction("attention.done", { ids: e.items.map((i) => i.id) }); drop(e); e.items.forEach((i) => onDone(i));
  });

  return (
    <section className={cn("wb-enter wb-lift min-w-0 rounded-2xl bg-card", className)} aria-labelledby={heading}>
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 px-5 pb-2 pt-4">
        <h2 id={heading} className="text-balance font-display text-xl font-bold tracking-tight">{title}</h2>
        {!loading && !error && (
          <span className="wb-num text-xs tabular-nums text-muted-foreground">
            {open.length === 0 ? "all clear" : `${open.length} open`}
            {blocking > 0 && <span className="text-destructive"> · {blocking} blocking</span>}
          </span>
        )}
      </div>
      {error ? (
        <ErrorState name="attention" title="This list didn’t load" body={error} onRetry={onRetry} />
      ) : loading ? (
        <div aria-busy="true"><LoadingRows rows={3} label="Loading what needs attention" /></div>
      ) : open.length === 0 ? (
        <EmptyState title="Nothing needs you" body="Failures, waiting asks and anything stale show up here first." />
      ) : (
        <div className="pb-2">
          {ORDER.map((u) => {
            const rows = shown.filter((e) => e.urgency === u);
            if (!rows.length) return null;
            const L = LOOK[u];
            return (
              <div key={u} role="group" aria-label={L.word}>
                <h3 className={cn("text-balance flex items-center gap-1.5 px-5 pb-1 pt-3 text-xs font-semibold uppercase tracking-wide", u === "blocking" ? "text-destructive" : "text-muted-foreground")}>
                  <L.icon className="size-3.5" aria-hidden />{L.word}
                  <span className="wb-num font-normal tabular-nums">· {open.filter((e) => e.urgency === u).length}</span>
                </h3>
                <ul>
                  {rows.map((e) => <Row key={e.key} entry={e} onSnooze={snooze} onDone={done} />)}
                </ul>
              </div>
            );
          })}
          {limit != null && sorted.length > shown.length && (
            <div className="px-5 pt-2">
              <Button variant="ghost" size="sm" className="wb-press -ml-2 rounded-full"
                onClick={() => { logAction("attention.show_all", { count: sorted.length }); onShowAll?.(); }}>
                Show all {sorted.length} <ChevronRight className="size-3.5" />
              </Button>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function Tags({ tags, scope }: { tags?: AttentionTag[]; scope?: ReactNode }) {
  if (!tags?.length && !scope) return null;
  return (
    <>
      {tags?.map((t) => (
        <span key={t.label} className={cn("inline-flex items-center rounded px-1.5 py-0.5 font-mono text-[11px] font-semibold uppercase tracking-wide",
          t.tone === "danger" ? "bg-destructive/10 text-destructive" : "bg-muted text-muted-foreground")}>{t.label}</span>
      ))}
      {scope && <span className="inline-flex items-center rounded border px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground">{scope}</span>}
    </>
  );
}

function Evidence({ children, label = "Evidence" }: { children: ReactNode; label?: string }) {
  return (
    <details className="group/ev mt-1.5 text-sm">
      <summary className="inline-flex min-h-6 cursor-pointer list-none items-center gap-1 text-xs text-muted-foreground hover:text-foreground [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3.5 transition-transform group-open/ev:rotate-90" aria-hidden />{label}
      </summary>
      <div className="mt-1.5 min-w-0 space-y-1 font-mono text-xs [overflow-wrap:anywhere]">{children}</div>
    </details>
  );
}

function ActionButton({ action, id, primary }: { action: AttentionAction; id: string; primary?: boolean }) {
  const [copied, setCopied] = useState(false);
  const command = "copy" in action ? action.copy : undefined;
  return (
    <Button size="sm" variant={primary ? "default" : "outline"} className="wb-press max-w-full rounded-full" title={command}
      onClick={async () => {
        logAction("attention.act", { id, action: action.label, copy: command != null });
        if ("copy" in action) { if (await copyText(action.copy)) { setCopied(true); setTimeout(() => setCopied(false), 2000); } }
        else action.run();
      }}>
      {command != null && (copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />)}
      <span className="min-w-0 truncate">{copied ? "Copied" : action.label}</span>
      <span className="sr-only" aria-live="polite">{copied ? "Copied to the clipboard" : ""}</span>
    </Button>
  );
}

function Row({ entry: e, onSnooze, onDone }: {
  entry: Entry; onSnooze?: (e: Entry, until: SnoozeFor) => void; onDone?: (e: Entry) => void;
}) {
  const L = LOOK[e.urgency];
  const lead = e.items[0];
  const folded = e.items.length > 1;
  const name = folded ? lead.subject! : typeof lead.title === "string" ? lead.title : "this item";
  const tags = folded ? [...new Map(e.items.flatMap((i) => i.tags ?? []).map((t) => [t.label, t])).values()] : lead.tags;
  return (
    <li className={cn("relative flex min-w-0 flex-wrap items-start gap-x-3 gap-y-2 px-5 py-3 transition-colors hover:bg-muted/40",
      e.urgency === "blocking" && "bg-destructive/[0.04]")}>
      <L.icon className={cn("mt-0.5 size-4 shrink-0", L.mark)} aria-hidden />
      <div className="min-w-0 flex-[1_1_14rem]">
        <p className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 font-medium leading-snug">
          <span className="sr-only">{L.word}: </span>
          <Tags tags={tags} scope={folded ? undefined : lead.scope} />
          {folded ? <span className="min-w-0 [overflow-wrap:anywhere]">{lead.subject}</span>
            : lead.href && !lead.action ? (
              <a href={lead.href} className="inline-flex min-h-6 min-w-0 items-center underline-offset-4 [overflow-wrap:anywhere] hover:underline" onClick={() => logAction("attention.open", { id: lead.id })}>{lead.title}</a>
            ) : <span className="min-w-0 [overflow-wrap:anywhere]">{lead.title}</span>}
          {folded && <span className="wb-num text-xs font-normal text-muted-foreground">{e.items.length} findings</span>}
        </p>
        {lead.why && <p className="mt-0.5 text-pretty text-sm text-muted-foreground">{lead.why}</p>}
        {folded ? (
          <Evidence label={`All ${e.items.length} findings`}>
            <ul className="space-y-3 font-sans text-sm">
              {e.items.map((i) => (
                <li key={i.id} className="min-w-0">
                  <p className="flex flex-wrap items-center gap-2"><Tags tags={i.tags} scope={i.scope} /><span className="sr-only">{LOOK[i.urgency].word}</span></p>
                  {i.why && <p className="mt-1 text-pretty text-muted-foreground">{i.why}</p>}
                  {i.details && <div className="mt-1 font-mono text-xs [overflow-wrap:anywhere]">{i.details}</div>}
                </li>
              ))}
            </ul>
          </Evidence>
        ) : lead.details && <Evidence>{lead.details}</Evidence>}
        {(lead.source || lead.when) && (
          <p className="mt-1 flex flex-wrap gap-x-3 font-mono text-[11px] text-muted-foreground">
            {lead.source && <span className="min-w-0 truncate">{lead.source}</span>}
            {lead.when && <span>{lead.when}</span>}
          </p>
        )}
      </div>
      {(lead.action || onSnooze || onDone) && (
        <div className="ml-auto flex min-w-0 max-w-full items-center gap-1">
          {lead.action && <ActionButton action={lead.action} id={lead.id} primary={e.urgency === "blocking"} />}
          {(onSnooze || onDone) && (
            <DropdownMenu>
              <DropdownMenuTrigger aria-label={`More for ${name}`}
                className="inline-flex size-8 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                <MoreHorizontal className="size-4" />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-48">
                {onSnooze && (
                  // Base UI needs a group around a label.
                  <DropdownMenuGroup>
                    <DropdownMenuLabel className="flex items-center gap-2 text-xs text-muted-foreground"><AlarmClock className="size-3.5" /> Snooze</DropdownMenuLabel>
                    {SNOOZE.map((s) => <DropdownMenuItem key={s.id} onClick={() => onSnooze(e, s.id)}>{s.label}</DropdownMenuItem>)}
                  </DropdownMenuGroup>
                )}
                {onSnooze && onDone && <DropdownMenuSeparator />}
                {onDone && <DropdownMenuItem onClick={() => onDone(e)}><Check className="size-4" /> Mark done</DropdownMenuItem>}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </div>
      )}
    </li>
  );
}
