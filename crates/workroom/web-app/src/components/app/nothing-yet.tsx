import type { ComponentType } from "react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/workbench/empty-state";

/** A list with nothing in it, in a card: the kit's empty state with the one thing to do next. */
export function NothingYet({ icon: Icon, title, body, label, run }: {
  icon: ComponentType<{ className?: string }>; title: string; body?: string; label: string; run: () => void;
}) {
  return (
    <div className="kit wb-enter rounded-2xl border bg-card">
      <EmptyState icon={<Icon className="size-5" />} title={title} body={body}
        action={<Button className="wb-press h-10 rounded-full px-5" onClick={run}>{label}</Button>} />
    </div>
  );
}
