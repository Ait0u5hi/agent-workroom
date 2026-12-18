// @wb-kit name=wb-approvals title="Approvals inbox" deps=lucide-react,sonner ui=button,sonner kit=wb-agent-avatar,wb-log,wb-notify,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useState, type ReactNode } from "react";
import { Check, ShieldAlert, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { AgentAvatar } from "./agent-avatar";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { notify } from "./notify";

export type Risk = "low" | "medium" | "high";
export type Ask = { id: string; agent: string; action: string; target?: string; why?: ReactNode; risk?: Risk; when?: string; diff?: string };

const RISK: Record<Risk, string> = {
  low: "text-muted-foreground",
  medium: "text-foreground",
  high: "text-destructive",
};

/** A queue of asks (GitHub reviews, Vercel approvals): who, what, why and risk; approve or decline inline. The
 *  item leaves at once and the toast offers Undo, so a slip costs one click. Both choices are logged. */
export function Approvals({ asks, onDecide, onUndo, title = "Waiting on you", loading, error, onRetry }: {
  asks: Ask[]; onDecide?: (ask: Ask, yes: boolean) => void;
  /** The toast's Undo put the ask back: reverse what onDecide did. */
  onUndo?: (ask: Ask, yes: boolean) => void;
  title?: ReactNode;
  /** The queue is on its way. */
  loading?: boolean;
  /** The queue could not be fetched: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
}) {
  const [gone, setGone] = useState<Set<string>>(new Set());
  const open = asks.filter((a) => !gone.has(a.id));
  const decide = (a: Ask, yes: boolean) => {
    setGone((g) => new Set(g).add(a.id));
    onDecide?.(a, yes);
    notify(yes ? "approval.approve" : "approval.decline", yes ? `Approved: ${a.action}` : `Declined: ${a.action}`, {
      tone: yes ? "success" : "info", body: a.target, detail: { id: a.id, agent: a.agent },
      undo: () => { setGone((g) => { const n = new Set(g); n.delete(a.id); return n; }); onUndo?.(a, yes); },
    });
  };
  return (
    <section className="wb-enter wb-lift rounded-2xl bg-card">
      <div className="flex items-baseline justify-between px-5 pb-2 pt-4">
        <h2 className="text-balance font-display text-2xl font-bold tracking-tight">{title}</h2>
        <span className="text-xs tabular-nums text-muted-foreground">{loading || error ? "…" : `${open.length} open`}</span>
      </div>
      {error ? (
        <ErrorState name="approvals" title="Asks didn’t load" body={error} onRetry={onRetry} />
      ) : loading ? (
        <LoadingRows rows={2} label="Loading asks" />
      ) : open.length === 0 ? (
        <EmptyState title="Inbox zero" body="Agents will ask here before anything that needs your yes: merges, deploys, spending, deletes." />
      ) : (
        <ul className="divide-y">
          {/* No viewport breakpoints: the row wraps by its own width, so it holds in a narrow side pane too (the
              bake-off's kit arms had to move it out of AppShell's aside). Only the first ask's Approve glows. */}
          {open.map((a, i) => (
            <li key={a.id} className={cn("flex flex-wrap items-center gap-x-4 gap-y-3 px-5 py-4", a.risk === "high" && "bg-destructive/[0.04]")}>
              <div className="flex min-w-0 flex-[1_1_16rem] gap-3">
                <AgentAvatar name={a.agent} />
                <div className="min-w-0">
                  <p className="font-semibold leading-snug">
                    {a.action}{a.target && <span className="font-mono text-sm font-normal text-muted-foreground"> · {a.target}</span>}
                  </p>
                  {a.why && <p className="mt-0.5 text-sm text-muted-foreground">{a.why}</p>}
                  <p className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[11px] text-muted-foreground">
                    <span>{a.agent}</span>
                    {a.when && <span>{a.when}</span>}
                    {a.diff && <span>{a.diff}</span>}
                    {a.risk && (
                      <span className={cn("inline-flex items-center gap-1 font-semibold uppercase tracking-wide", RISK[a.risk])}>
                        {a.risk === "high" && <ShieldAlert className="size-3" />}{a.risk} risk
                      </span>
                    )}
                  </p>
                </div>
              </div>
              <div className="ml-auto flex max-w-full flex-[1_0_auto] flex-wrap justify-end gap-2">
                <Button variant="outline" className="wb-press h-9 rounded-full" onClick={() => decide(a, false)}>
                  <X className="size-4" /> Decline
                </Button>
                <Button className={cn("wb-press h-9 rounded-full", i === 0 && "wb-glow")} onClick={() => decide(a, true)}>
                  <Check className="size-4" /> Approve
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
