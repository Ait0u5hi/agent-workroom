// @wb-kit name=wb-picker title="Picker (one menu for every choice)" deps=lucide-react ui=popover,command kit=wb-log
import { useState, type ComponentType, type ReactNode } from "react";
import { Check, ChevronsUpDown } from "lucide-react";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

export type PickOption = {
  value: string; label: string; description?: string; group?: string;
  icon?: ComponentType<{ className?: string }>; keywords?: string[];
};

/** One app-drawn menu for every choice: icon, two-line label, a check on the current one, and search once the list
 *  is long. Replaces native selects, which look different on every OS. Each pick is logged as `pick.<name>`.
 *  `variant="chip"` draws it as a rounded chip for composers and filter rows. */
export function Picker({ name, options, value, onChange, placeholder = "Choose", label, variant = "field", search, className }: {
  name: string; options: PickOption[]; value?: string; onChange: (value: string) => void; placeholder?: string;
  label?: ReactNode; variant?: "field" | "chip"; search?: boolean; className?: string;
}) {
  const [open, setOpen] = useState(false);
  const cur = options.find((o) => o.value === value);
  const groups = [...new Set(options.map((o) => o.group ?? ""))];
  const searchable = search ?? options.length > 7;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={typeof label === "string" && variant !== "chip" ? `${label}: ${cur?.label ?? placeholder}` : undefined}
        className={cn(
          "inline-flex min-w-0 items-center gap-2 text-left text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
          variant === "chip"
            ? "h-8 rounded-full bg-muted px-3 hover:bg-accent"
            : "h-9 w-full max-w-md justify-between rounded-md border bg-background px-3 hover:bg-accent/50",
          className,
        )}
      >
        {cur?.icon && <cur.icon className="size-4 shrink-0 text-muted-foreground" />}
        {label && variant === "chip" && <><span className="text-muted-foreground">{label}</span>{" "}</>}
        <span className={cn("truncate", !cur && "text-muted-foreground")}>{cur?.label ?? placeholder}</span>
        <ChevronsUpDown className="ml-auto size-3.5 shrink-0 opacity-50" />
      </PopoverTrigger>
      <PopoverContent align="start" className="w-72 p-0">
        <Command>
          {searchable && <CommandInput placeholder="Search" />}
          <CommandList>
            <CommandEmpty>No match.</CommandEmpty>
            {groups.map((g) => (
              <CommandGroup key={g || "all"} heading={g || undefined}>
                {options.filter((o) => (o.group ?? "") === g).map((o) => (
                  <CommandItem
                    key={o.value}
                    value={`${o.label} ${o.description ?? ""} ${(o.keywords ?? []).join(" ")}`}
                    onSelect={() => { logAction(`pick.${name}`, { value: o.value }); onChange(o.value); setOpen(false); }}
                    className="items-start gap-2 py-2"
                  >
                    {o.icon ? <o.icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" /> : null}
                    <span className="min-w-0 flex-1">
                      <span className="block truncate">{o.label}</span>
                      {o.description && <span className="block truncate text-xs text-muted-foreground">{o.description}</span>}
                    </span>
                    <Check className={cn("mt-0.5 size-4 shrink-0", o.value === value ? "opacity-100 text-primary" : "opacity-0")} />
                  </CommandItem>
                ))}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
