import type { ComponentType } from "react";
import { Picker } from "@/components/workbench/picker";
import { cn } from "@/lib/utils";

// A choice from a list, in the one menu the page has: the design kit's Picker (a line of help under each choice, a
// check by the chosen one, a search box once the list is long), for long lists and short ones alike. (shadcn's Select
// would draw the three-word lists the same way, at 9 KB more of the page to download.) `options` are [value, label,
// help]. The element with the `id` carries the value chosen (`data-value`), so a check reads it there; one that cannot
// be changed (`disabled`) is drawn as a plain chip that says what is chosen and why, not as a
// menu that will not open.
export type Option = [value: string, label: string, help?: string];
type IconT = ComponentType<{ className?: string }>;

export function Choose({ id, name, label, options, value, onChange, disabled, icon, title, variant = "chip", search, className }: {
  id?: string; name: string; label: string; options: Option[]; value: string; onChange: (value: string) => void;
  disabled?: boolean; icon?: IconT; title?: string; variant?: "chip" | "field"; search?: boolean; className?: string;
}) {
  const cur = options.find(([v]) => v === value);
  const Ico = icon;
  return (
    <span id={id} className={cn("inline-flex min-w-0 max-w-full", className)} data-value={value} data-disabled={disabled ? "" : undefined} title={title}>
      {disabled ? (
        <span className={cn("inline-flex min-w-0 items-center gap-2 text-sm",
          variant === "chip" ? "h-8 rounded-full bg-muted/60 px-3" : "h-9 w-full rounded-md border px-3")}>
          {Ico ? <Ico className="size-4 shrink-0 text-muted-foreground" /> : null}
          {variant === "chip" ? <span className="text-muted-foreground">{label}</span> : null}
          <span className="truncate">{cur?.[1] ?? ""}</span>
        </span>
      ) : (
        // A chip's icon goes with its label, so the button reads "Model Opus" and the list is not an icon per row.
        <Picker name={name} variant={variant} search={search} value={value} onChange={onChange} className="max-w-full"
          label={variant === "chip" && Ico ? <span className="flex items-center gap-2"><Ico className="size-4 shrink-0" />{label}</span> : label}
          options={options.map(([v, l, help]) => ({ value: v, label: l, description: help || undefined }))} />
      )}
    </span>
  );
}

