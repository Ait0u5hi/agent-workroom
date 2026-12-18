// @wb-kit name=wb-page-header title="Page header" deps=lucide-react ui=
import { Fragment, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";

/** A quiet breadcrumb, a 24 px display-face title (product scale: the page, not the header, carries the weight),
 *  and actions that wrap under the title on a phone. `lead` opens the breadcrumb row: pass the AppShell's NavTrigger
 *  (with `trigger="header"` on the shell) so a phone gets the nav button beside the breadcrumb, not a row of its own. */
export function PageHeader({ crumbs = [], title, actions, lead }: { crumbs?: string[]; title: ReactNode; actions?: ReactNode; lead?: ReactNode }) {
  return (
    <header className="flex flex-wrap items-center gap-x-3 gap-y-3 pb-2 pt-4 md:pt-6">
      <div className="min-w-0 flex-1 md:flex-none">
        {(lead || crumbs.length > 0) && (
          <div className="flex min-w-0 items-center gap-1">
            {lead}
            {crumbs.length > 0 && (
              <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-1 text-[13px] text-muted-foreground">
                {crumbs.map((c, i) => (
                  <Fragment key={c}>{i > 0 && <ChevronRight className="size-3 shrink-0 opacity-60" aria-hidden />}<span className="truncate">{c}</span></Fragment>
                ))}
              </nav>
            )}
          </div>
        )}
        <h1 className="text-balance font-display text-2xl font-semibold tracking-tight">{title}</h1>
      </div>
      {actions && <div className="flex w-full items-center gap-3 md:ml-auto md:w-auto">{actions}</div>}
    </header>
  );
}
