// @wb-kit name=wb-command-palette title="Command palette" deps=lucide-react ui=command,dialog kit=wb-log
import { useEffect, useState, type ComponentType } from "react";
import { Search } from "lucide-react";
import {
  Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandSeparator, CommandShortcut,
} from "@/components/ui/command";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

export type PaletteAction = {
  id: string; label: string; group: string; icon?: ComponentType<{ className?: string }>; hint?: string;
  shortcut?: string; keywords?: string[]; run: () => void;
};

/** Cmd/Ctrl K from anywhere (Linear, Raycast, GitHub): grouped actions and places, type to filter, Enter runs.
 *  Every run is logged as `palette.run`; opening is logged as `palette.open` with how it was opened. */
export function CommandPalette({ actions, placeholder = "Type a command or search", trigger = true, className }: {
  actions: PaletteAction[]; placeholder?: string; trigger?: boolean; className?: string;
}) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() === "k" && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        setOpen((was) => { if (!was) logAction("palette.open", { via: "keyboard" }); return !was; });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const groups = [...new Set(actions.map((a) => a.group))];
  return (
    <>
      {trigger && (
        <button
          type="button"
          onClick={() => { logAction("palette.open", { via: "button" }); setOpen(true); }}
          className={cn(
            "wb-lift flex h-10 min-w-0 items-center gap-2 rounded-full bg-card px-4 text-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
            className,
          )}
        >
          <Search className="size-4 shrink-0" />
          <span className="min-w-0 truncate">Search or run a command</span>
          <kbd className="ml-auto hidden rounded border bg-muted px-1.5 font-mono text-[11px] sm:inline">⌘K</kbd>
        </button>
      )}
      {/* shadcn's newer CommandDialog (Base UI, 2026) no longer wraps its children in <Command>; the older one did.
          Wrapping here works with both: the inner Command owns the list either way. */}
      <CommandDialog open={open} onOpenChange={setOpen}>
        <Command>
        <CommandInput placeholder={placeholder} />
        <CommandList>
          <CommandEmpty>Nothing matches. Try a run, a project or an agent name.</CommandEmpty>
          {groups.map((g, i) => (
            <div key={g}>
              {i > 0 && <CommandSeparator />}
              <CommandGroup heading={g}>
                {actions.filter((a) => a.group === g).map((a) => (
                  <CommandItem
                    key={a.id}
                    value={`${a.label} ${(a.keywords ?? []).join(" ")}`}
                    onSelect={() => { logAction("palette.run", { id: a.id }); setOpen(false); a.run(); }}
                  >
                    {a.icon && <a.icon className="size-4 text-muted-foreground" />}
                    <span>{a.label}</span>
                    {a.hint && <span className="truncate text-xs text-muted-foreground">{a.hint}</span>}
                    {a.shortcut && <CommandShortcut>{a.shortcut}</CommandShortcut>}
                  </CommandItem>
                ))}
              </CommandGroup>
            </div>
          ))}
        </CommandList>
        </Command>
      </CommandDialog>
    </>
  );
}
