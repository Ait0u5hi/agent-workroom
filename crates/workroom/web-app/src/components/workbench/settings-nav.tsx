// @wb-kit name=wb-settings-nav title="Settings nav (swaps the sidebar)" deps=lucide-react ui=input kit=wb-log
import { useState, type ComponentType } from "react";
import { ArrowLeft, Search } from "lucide-react";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

export type SettingsPage = { id: string; label: string; group: string; icon?: ComponentType<{ className?: string }>; keywords?: string[] };

/** Settings as a place, not a dialog: pass it to AppShell's `nav` and it takes the sidebar's spot, with "Back to
 *  work" on top, a search over every setting page, and the pages in groups. Logged as `settings.open/back/search`. */
export function SettingsNav({ pages, active, onOpen, onBack, backLabel = "Back to work" }: {
  pages: SettingsPage[]; active: string; onOpen: (id: string) => void; onBack: () => void; backLabel?: string;
}) {
  const [q, setQ] = useState("");
  const hit = (p: SettingsPage) => !q || [p.label, p.group, ...(p.keywords ?? [])].join(" ").toLowerCase().includes(q.toLowerCase());
  const groups = [...new Set(pages.map((p) => p.group))];
  return (
    <nav aria-label="Settings" className="flex flex-col gap-3 px-2">
      <button type="button" onClick={() => { logAction("settings.back"); onBack(); }}
        className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm font-semibold hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <ArrowLeft className="size-4" /> {backLabel}
      </button>
      <label className="relative">
        <span className="sr-only">Search settings</span>
        <Search className="absolute left-2.5 top-2.5 size-4 text-muted-foreground" />
        <Input value={q} onChange={(e) => setQ(e.target.value)} onBlur={() => q && logAction("settings.search", { q })} placeholder="Search settings" className="h-9 bg-background pl-8" />
      </label>
      {groups.map((g) => {
        const here = pages.filter((p) => p.group === g && hit(p));
        if (!here.length) return null;
        return (
          <div key={g}>
            <p className="px-2 pb-1 font-mono text-[11px] text-muted-foreground">{g}</p>
            <ul>
              {here.map((p) => (
                <li key={p.id}>
                  <button type="button" aria-current={p.id === active ? "page" : undefined}
                    onClick={() => { logAction("settings.open", { id: p.id }); onOpen(p.id); }}
                    className={cn("flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      p.id === active ? "bg-background font-semibold shadow-sm" : "hover:bg-background/60")}>
                    {p.icon && <p.icon className={cn("size-4", p.id === active ? "text-primary" : "text-muted-foreground")} />}{p.label}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        );
      })}
      {pages.every((p) => !hit(p)) && <p className="px-2 text-sm text-muted-foreground">No setting matches “{q}”.</p>}
    </nav>
  );
}
