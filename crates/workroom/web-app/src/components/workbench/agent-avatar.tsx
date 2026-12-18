// @wb-kit name=wb-agent-avatar title="Agent avatar" deps= ui=
import { cn } from "@/lib/utils";

/** Initials in a ring: `agent` in ink on the muted fill with an accent ring, `person` the ink. The accent stays on the
 *  ring, not the letters: accent-mixed initials failed contrast on a dark system's ground (builder bake-off, 2026-12-16). */
export function AgentAvatar({ name, kind = "agent", className }: { name: string; kind?: "agent" | "person"; className?: string }) {
  const initials = name.split(/\s+/).map((p) => p[0]).join("").slice(0, 2).toUpperCase() || "?";
  return (
    <span
      title={name}
      className={cn(
        "grid size-7 shrink-0 place-items-center rounded-full font-mono text-[11px] font-bold",
        kind === "agent" ? "bg-muted text-foreground ring-1 ring-primary/40" : "bg-foreground text-background",
        className,
      )}
    >
      {initials.length === 1 ? name.slice(0, 2).toUpperCase() : initials}
    </span>
  );
}
