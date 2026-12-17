import type { ComponentProps, ComponentType, ReactNode } from "react";
import { cn } from "@/lib/utils";

/** The status roles a pill is drawn in: never a colour of its own. */
export type Tone = "green" | "amber" | "red" | "muted" | "primary";
const TONES: Record<Tone, string> = {
  green: "bg-wb-s-green-bg text-wb-s-green", amber: "bg-wb-s-amber-bg text-wb-s-amber", red: "bg-wb-s-red-bg text-wb-s-red",
  muted: "bg-muted text-muted-foreground", primary: "bg-primary/10 text-primary",
};

/** A short pill that names a state in words, with its icon. */
export function Pill({ tone = "muted", icon: Icon, children, className, ...props }: Omit<ComponentProps<"span">, "children"> & {
  tone?: Tone; icon?: ComponentType<{ className?: string }>; children: ReactNode;
}) {
  return (
    <span data-slot="pill" {...props}
      className={cn("inline-flex max-w-full flex-none items-center gap-1 whitespace-nowrap rounded-full px-2 py-0.5 text-xs font-semibold", TONES[tone], className)}>
      {Icon && <Icon className="size-3 shrink-0" />}<span className="truncate">{children}</span>
    </span>
  );
}
