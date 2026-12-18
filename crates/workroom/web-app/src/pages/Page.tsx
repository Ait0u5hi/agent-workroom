import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { PageHeader } from "@/components/workbench/page-header";

// A page of the kit's kind: its title, one sentence that says what it is for, and its actions, then its content. Every
// new page uses it, so a person always reads where they are and why it is there before anything else. A page that `fill`s
// takes the height its frame gives it (the frame must give one), for content that scrolls on its own under the head.
export function Page({ title, purpose, actions, fill, children }: { title: ReactNode; purpose: ReactNode; actions?: ReactNode; fill?: boolean; children?: ReactNode }) {
  return (
    <div className={cn("mx-auto flex w-full max-w-6xl flex-col gap-5", fill ? "min-h-0 flex-1" : "pb-16")}>
      <div>
        <PageHeader title={title} actions={actions} />
        <p className="max-w-prose text-pretty text-sm text-muted-foreground">{purpose}</p>
      </div>
      {children}
    </div>
  );
}
