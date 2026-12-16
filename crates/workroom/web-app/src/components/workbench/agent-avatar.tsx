// @wb-kit name=wb-agent-avatar title="Agent avatar" deps= ui=
import { cn } from "@/lib/utils";

/** Initials in a ring: `agent` uses the accent tint, `person` the ink. */
export function AgentAvatar({ name, kind = "agent", className }: { name: string; kind?: "agent" | "person"; className?: string }) {
  const initials = name.split(/\s+/).map((p) => p[0]).join("").slice(0, 2).toUpperCase() || "?";
  return (
    <span
      title={name}
      className={cn(
        "grid size-7 shrink-0 place-items-center rounded-full font-mono text-[11px] font-bold",
        kind === "agent" ? "bg-primary/10 text-primary ring-1 ring-primary/20" : "bg-foreground text-background",
        className,
      )}
    >
      {initials.length === 1 ? name.slice(0, 2).toUpperCase() : initials}
    </span>
  );
}
