import type { ReactNode } from "react";
import { PageHeader } from "@/components/workbench/page-header";

// A page of the kit's kind: its title, one sentence that says what it is for, and its actions, then its content. Every
// new page uses it, so a person always reads where they are and why it is there before anything else.
export function Page({ title, purpose, actions, children }: { title: ReactNode; purpose: ReactNode; actions?: ReactNode; children?: ReactNode }) {
  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-5 pb-16">
      <div>
        <PageHeader title={title} actions={actions} />
        <p className="max-w-prose text-pretty text-sm text-muted-foreground">{purpose}</p>
      </div>
      {children}
    </div>
  );
}
