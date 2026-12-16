// @wb-kit name=wb-page-header title="Page header" deps=lucide-react ui=
import { Fragment, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";

/** Breadcrumb in mono, a display-face title, and actions that wrap under the title on a phone. */
export function PageHeader({ crumbs = [], title, actions }: { crumbs?: string[]; title: ReactNode; actions?: ReactNode }) {
  return (
    <header className="flex flex-wrap items-center gap-3 pb-2 pt-6">
      <div className="min-w-0">
        {crumbs.length > 0 && (
          <nav aria-label="Breadcrumb" className="flex items-center gap-1 font-mono text-xs text-muted-foreground">
            {crumbs.map((c, i) => (
              <Fragment key={c}>{i > 0 && <ChevronRight className="size-3" aria-hidden />}<span>{c}</span></Fragment>
            ))}
          </nav>
        )}
        <h1 className="text-balance font-display text-3xl font-bold tracking-tight md:text-4xl">{title}</h1>
      </div>
      {actions && <div className="flex w-full items-center gap-3 md:ml-auto md:w-auto">{actions}</div>}
    </header>
  );
}
