// @wb-kit name=wb-app-shell title="App shell" deps=lucide-react ui=sidebar kit=wb-log,wb-theme-toggle
import { useEffect, type ComponentType, type ReactNode } from "react";
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarGroupLabel, SidebarHeader, SidebarInset,
  SidebarMenu, SidebarMenuBadge, SidebarMenuButton, SidebarMenuItem, SidebarProvider, SidebarTrigger,
} from "@/components/ui/sidebar";
import { Sparkles } from "lucide-react";
import { cn } from "@/lib/utils";
import { logAction } from "./log";
import { applySavedTheme } from "./theme-toggle";

export type NavItem = { id: string; label: string; icon: ComponentType<{ className?: string }>; count?: number };
export type NavGroup = { label: string; items: NavItem[] };

/**
 * The app-first frame: a sidebar (brand, grouped nav with counts, a footer slot), one main column, and an
 * optional right pane for details or chat; `header` (a PageHeader) spans both columns. The right pane drops under the main column below the xl breakpoint;
 * the sidebar becomes a sheet on a phone (shadcn Sidebar), opened by the NavTrigger. The nav is
 * dimmed (muted until hovered or active) so the page, not the chrome, reads first.
 */
/** The phone's nav button (logged). The shell shows it on a row of its own unless `trigger="header"`, where the
 *  page header carries it (PageHeader `lead`) beside the breadcrumb. */
export function NavTrigger({ className }: { className?: string }) {
  return <SidebarTrigger className={cn("-ml-1.5 size-8 shrink-0 md:hidden", className)} aria-label="Open navigation" onClick={() => logAction("nav.toggle")} />;
}

/** Shell first: the saved theme lands before the toggle mounts (on a phone it sits in the closed sidebar sheet). */
export function AppShell({ brand, status, groups, active, onNavigate, actions, nav, footer, header, aside, trigger = "shell", children }: {
  brand: ReactNode; status?: ReactNode; groups: NavGroup[]; active: string; onNavigate?: (id: string) => void;
  /** Primary buttons under the brand (New task, Chat). */
  actions?: ReactNode;
  /** Replaces the grouped nav, e.g. a SettingsNav while settings are open. */
  nav?: ReactNode;
  footer?: ReactNode; header?: ReactNode; aside?: ReactNode;
  /** Where the phone's nav button sits: its own row (default) or in the header (PageHeader lead={<NavTrigger />}). */
  trigger?: "shell" | "header";
  children: ReactNode;
}) {
  useEffect(applySavedTheme, []);
  return (
    <SidebarProvider>
      <Sidebar className="border-r-0">
        <SidebarHeader className="px-4 pb-2 pt-5">
          <div className="flex items-center gap-2.5">
            <span className="wb-glow grid size-8 place-items-center rounded-lg bg-primary text-primary-foreground">
              <Sparkles className="size-4" />
            </span>
            <div className="leading-tight">
              <div className="font-display text-lg font-bold tracking-tight">{brand}</div>
              {status && <div className="text-xs text-muted-foreground">{status}</div>}
            </div>
          </div>
          {actions && !nav && <div className="flex gap-2 pt-4">{actions}</div>}
        </SidebarHeader>
        <SidebarContent className="px-1">
          {nav ?? groups.map((g) => (
            <SidebarGroup key={g.label}>
              <SidebarGroupLabel className="text-xs font-medium">{g.label}</SidebarGroupLabel>
              <SidebarMenu>
                {g.items.map(({ id, label, icon: Icon, count }) => (
                  <SidebarMenuItem key={id}>
                    <SidebarMenuButton
                      isActive={id === active}
                      onClick={() => { logAction("nav.open", { id }); onNavigate?.(id); }}
                      className="h-9 text-muted-foreground hover:text-foreground data-[active=true]:bg-background data-[active=true]:font-medium data-[active=true]:text-foreground data-[active=true]:shadow-sm"
                    >
                      <Icon className={cn(id === active && "text-primary")} /> <span>{label}</span>
                    </SidebarMenuButton>
                    {count !== undefined && <SidebarMenuBadge className="text-xs font-normal tabular-nums text-muted-foreground">{count}</SidebarMenuBadge>}
                  </SidebarMenuItem>
                ))}
              </SidebarMenu>
            </SidebarGroup>
          ))}
        </SidebarContent>
        {footer && <SidebarFooter className="p-3">{footer}</SidebarFooter>}
      </Sidebar>
      <SidebarInset className="wb-wash min-w-0">
        {/* --wb-fab-clear: room under the page for a floating button (QuickChat sets it while mounted). */}
        <div className="flex-1 px-4 pb-[max(2rem,var(--wb-fab-clear,0px))] md:px-8">
          {trigger === "shell" && <div className="pt-3 md:hidden"><NavTrigger /></div>}
          {header}
          <div className={cn("grid grid-cols-1 gap-6 pt-4", aside && "xl:grid-cols-[minmax(0,1fr)_360px]")}>
            <div className="min-w-0 space-y-6">{children}</div>
            {aside && <div className="min-w-0">{aside}</div>}
          </div>
        </div>
      </SidebarInset>
    </SidebarProvider>
  );
}
