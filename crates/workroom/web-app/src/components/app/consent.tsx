import { ShieldAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { ASKS_AGAIN, openConsent } from "@/lib/consent";

/** "Before you start" must be read again before the next agent starts: said once, with the button that opens it.
 *  `before` runs first (Settings closes itself so the dialog is not under it). */
export function ConsentNote({ needed, id, before }: { needed?: boolean; id?: string; before?: () => void }) {
  return (
    <div id={id} role="status" hidden={!needed}
      className={cn("kit flex flex-wrap items-center gap-3 rounded-2xl bg-wb-s-amber/10 px-4 py-3 text-sm text-foreground", !needed && "hidden")}>
      <ShieldAlert className="size-4 shrink-0 text-wb-s-amber" />
      <span className="min-w-0 flex-1">{ASKS_AGAIN}</span>
      <Button variant="outline" className="h-9 rounded-full" onClick={() => { before?.(); void openConsent(); }}>Read it now</Button>
    </div>
  );
}
