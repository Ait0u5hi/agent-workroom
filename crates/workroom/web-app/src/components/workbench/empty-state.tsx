// @wb-kit name=wb-empty-state title="Empty state" deps=lucide-react ui=
import type { ReactNode } from "react";
import { Sparkles } from "lucide-react";

/** A designed blank: an icon in a soft accent disc, one line of what this is, one line of how to fill it. */
export function EmptyState({ icon, title, body, action }: { icon?: ReactNode; title: ReactNode; body?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-12 text-center">
      <span className="grid size-12 place-items-center rounded-2xl bg-primary/10 text-primary">{icon ?? <Sparkles className="size-5" />}</span>
      <div className="text-balance font-display text-lg font-semibold tracking-tight">{title}</div>
      {body && <p className="max-w-sm text-sm text-muted-foreground">{body}</p>}
      {action}
    </div>
  );
}
