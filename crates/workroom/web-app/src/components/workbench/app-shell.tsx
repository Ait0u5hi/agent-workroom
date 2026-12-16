// @wb-kit name=wb-app-shell title="App shell" deps=lucide-react ui=sidebar kit=wb-log
import type { ComponentType, ReactNode } from "react";
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarGroupLabel, SidebarHeader, SidebarInset,
  SidebarMenu, SidebarMenuBadge, SidebarMenuButton, SidebarMenuItem, SidebarProvider, SidebarTrigger,
} from "@/components/ui/sidebar";
import { Sparkles } from "lucide-react";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

export type NavItem = { id: string; label: string; icon: ComponentType<{ className?: string }>; count?: number };
export type NavGroup = { label: string; items: NavItem[] };

/**
 * The app-first frame: a sidebar (brand, grouped nav with counts, a footer slot), one main column, and an
 * optional right pane for details or chat; `header` (a PageHeader) spans both columns. The right pane drops under the main column below the xl breakpoint;
 * the sidebar becomes a sheet on a phone (shadcn Sidebar), opened by the trigger.
 */
export function AppShell({ brand, status, groups, active, onNavigate, actions, nav, footer, header, aside, children }: {
  brand: ReactNode; status?: ReactNode; groups: NavGroup[]; active: string; onNavigate?: (id: string) => void;
  /** Primary buttons under the brand (New task, Chat). */
  actions?: ReactNode;
  /** Replaces the grouped nav, e.g. a SettingsNav while settings are open. */
  nav?: ReactNode;
  footer?: ReactNode; header?: ReactNode; aside?: ReactNode; children: ReactNode;
}) {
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
              {status && <div className="font-mono text-[11px] text-muted-foreground">{status}</div>}
            </div>
          </div>
          {actions && !nav && <div className="flex gap-2 pt-4">{actions}</div>}
        </SidebarHeader>
        <SidebarContent className="px-1">
          {nav ?? groups.map((g) => (
            <SidebarGroup key={g.label}>
              <SidebarGroupLabel className="font-mono text-[11px]">{g.label}</SidebarGroupLabel>
              <SidebarMenu>
                {g.items.map(({ id, label, icon: Icon, count }) => (
                  <SidebarMenuItem key={id}>
                    <SidebarMenuButton
                      isActive={id === active}
                      onClick={() => { logAction("nav.open", { id }); onNavigate?.(id); }}
                      className="h-9 data-[active=true]:bg-background data-[active=true]:font-semibold data-[active=true]:shadow-sm"
                    >
                      <Icon className={cn(id === active && "text-primary")} /> <span>{label}</span>
                    </SidebarMenuButton>
                    {count !== undefined && <SidebarMenuBadge className="font-mono text-[11px]">{count}</SidebarMenuBadge>}
                  </SidebarMenuItem>
                ))}
              </SidebarMenu>
            </SidebarGroup>
          ))}
        </SidebarContent>
        {footer && <SidebarFooter className="p-3">{footer}</SidebarFooter>}
      </Sidebar>
      <SidebarInset className="wb-wash min-w-0">
        <div className="flex-1 px-4 pb-8 md:px-8">
          <div className="pt-3 md:hidden"><SidebarTrigger onClick={() => logAction("nav.toggle")} /></div>
          {header}
          <div className={cn("grid grid-cols-1 gap-6 pt-4", aside && "xl:grid-cols-[minmax(0,1fr)_360px]")}>
            <main className="min-w-0 space-y-6">{children}</main>
            {aside && <div className="min-w-0">{aside}</div>}
          </div>
        </div>
      </SidebarInset>
    </SidebarProvider>
  );
}
