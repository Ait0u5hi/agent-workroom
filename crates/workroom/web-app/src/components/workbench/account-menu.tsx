// @wb-kit name=wb-account-menu title="Account menu (bottom-left)" deps=lucide-react ui=dropdown-menu kit=wb-agent-avatar,wb-log
import type { ComponentType, ReactNode } from "react";
import { ChevronsUpDown, Moon, Settings } from "lucide-react";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { AgentAvatar } from "./agent-avatar";
import { logAction } from "./log";

export type MenuEntry = { id: string; label: string; icon?: ComponentType<{ className?: string }>; run: () => void };

/** The bottom-left corner: who you are, Settings, the theme and a short list of extras, so Settings is not one of
 *  eight equal nav rows. Every entry is logged as `account.<id>`. */
export function AccountMenu({ name, detail, onSettings, onTheme, extra = [] }: {
  name: string; detail?: ReactNode; onSettings: () => void; onTheme?: () => void; extra?: MenuEntry[];
}) {
  const run = (id: string, fn: () => void) => () => { logAction(`account.${id}`); fn(); };
  return (
    <DropdownMenu>
      <DropdownMenuTrigger className="flex w-full items-center gap-2 rounded-lg p-2 text-left hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <AgentAvatar name={name} kind="person" />
        <span className="min-w-0 flex-1 leading-tight">
          <span className="block truncate text-sm font-semibold">{name}</span>
          {detail && <span className="block truncate font-mono text-[11px] text-muted-foreground">{detail}</span>}
        </span>
        <ChevronsUpDown className="size-4 text-muted-foreground" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" side="top" className="w-56">
        <DropdownMenuItem onClick={run("settings", onSettings)}><Settings className="size-4" /> Settings</DropdownMenuItem>
        {onTheme && <DropdownMenuItem onClick={run("theme", onTheme)}><Moon className="size-4" /> Toggle dark mode</DropdownMenuItem>}
        {extra.length > 0 && <DropdownMenuSeparator />}
        {extra.map((e) => <DropdownMenuItem key={e.id} onClick={run(e.id, e.run)}>{e.icon && <e.icon className="size-4" />} {e.label}</DropdownMenuItem>)}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
