// @wb-kit name=wb-reasoning title="Reasoning" deps=lucide-react ui= kit=wb-log
import { useId, useState, type ReactNode } from "react";
import { Brain, ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

/*
 * What a model thought before it answered, as prose under a disclosure (AI SDK Elements `Reasoning`, Telerik LLM Kit
 * `Reasoning`, claude.ai and ChatGPT's "Thought for 12s"). `wb-run-trace` draws a thought as one row among tool calls;
 * this is the block for a long one. It opens by itself while `streaming` and folds by itself when the stream ends,
 * unless the reader toggled it: their choice wins from then on. The label says the state in words ("Thinking…",
 * "Thought for 12 s"); the shimmer only repeats it and stops under reduced motion.
 */

export type Reasoning = {
  /** The thought as plain text; wraps on its own line breaks. */
  text: string;
  /** Still arriving. */
  streaming?: boolean;
  /** How long the model thought, for the label. */
  seconds?: number;
};

/** 12 -> "12 s", 95 -> "1 min 35 s". */
export function formatSeconds(s: number) {
  const n = Math.max(0, Math.round(s));
  if (n < 60) return `${n} s`;
  const m = Math.floor(n / 60), r = n % 60;
  return r ? `${m} min ${r} s` : `${m} min`;
}

type ReasoningPart = { type: string; text?: string; state?: "streaming" | "done" };

/** The reasoning parts of an AI SDK message (`message.parts`) as one Reasoning, or undefined when there are none. */
export function reasoningFromParts(parts: ReasoningPart[], seconds?: number): Reasoning | undefined {
  const mine = parts.filter((p) => p.type === "reasoning" && typeof p.text === "string");
  if (!mine.length) return undefined;
  return { text: mine.map((p) => p.text).join("\n\n"), streaming: mine.some((p) => p.state === "streaming"), seconds };
}

export function ReasoningBlock({ text, children, streaming, seconds, open, defaultOpen, onOpenChange, className }: Partial<Reasoning> & {
  /** Instead of `text`: drawn as given. */
  children?: ReactNode;
  /** Controlled open state; leave it out and the block opens while streaming. */
  open?: boolean; defaultOpen?: boolean; onOpenChange?: (open: boolean) => void;
  className?: string;
}) {
  // null until the reader toggles: until then the block follows the stream.
  const [chosen, setChosen] = useState<boolean | null>(null);
  const shown = open ?? chosen ?? (!!streaming || !!defaultOpen);
  const id = useId();
  const label = streaming ? "Thinking…" : seconds != null ? `Thought for ${formatSeconds(seconds)}` : "Thought";
  const toggle = () => {
    const next = !shown;
    logAction("chat.reasoning.toggle", { open: next, streaming: !!streaming });
    setChosen(next);
    onOpenChange?.(next);
  };
  return (
    <div className={cn("text-sm", className)}>
      <button type="button" aria-expanded={shown} aria-controls={id} onClick={toggle}
        className="group/reason -mx-1 inline-flex min-h-6 items-center gap-1.5 rounded-md px-1 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <Brain className="size-3.5 shrink-0" aria-hidden />
        <span className={cn(streaming && "shimmer")}>{label}</span>
        {streaming && seconds != null && <span className="wb-num text-xs">{formatSeconds(seconds)}</span>}
        <ChevronRight aria-hidden className={cn("size-3.5 shrink-0 transition-transform motion-reduce:transition-none", shown && "rotate-90")} />
      </button>
      <div id={id} hidden={!shown} aria-busy={streaming || undefined}
        className="mt-1.5 border-l-2 border-border pl-3 text-muted-foreground">
        {children ?? <p className="whitespace-pre-wrap break-words">{text}</p>}
      </div>
    </div>
  );
}
