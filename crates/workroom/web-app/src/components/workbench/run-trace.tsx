// @wb-kit name=wb-run-trace title="Run trace" deps=lucide-react ui=trace,collapsible,code-block,button kit=wb-log,wb-empty-state,wb-load-state,wb-code-block kind=data states=loading,empty,error
import type { ReactNode } from "react";
import { Bot, Brain, FileText, Link2, ListChecks, MessageSquare, PencilLine, Wrench } from "lucide-react";
import {
  Trace, TraceCollapsible, TraceCollapsibleContent, TraceCollapsibleTrigger, TraceDescription, TraceIcon, TraceLine, TraceTitle,
} from "@/components/ui/trace";
import { cn } from "@/lib/utils";
import { Code } from "./code-block";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";

/*
 * The inside of one run: what an agent thought, called, read and changed, as shadcn's Trace (Oct 2026). `wb-run-list`
 * is the list of runs; this is a run opened. Status is said in words (sr-only) as well as by colour and the shimmer,
 * which stops under reduced motion. Rows with detail or child steps expand; rows with an `href` are links.
 */

export type StepKind = "reasoning" | "tool" | "source" | "plan" | "edit" | "subagent" | "file" | "text";
export type StepStatus = "running" | "error" | "pending";
export type Step = {
  id: string; kind: StepKind; title: ReactNode;
  /** Unset means done. */
  status?: StepStatus;
  /** A short fact after the title: a duration, a diff stat, a count. */
  meta?: ReactNode;
  /** What shows when the row is opened: output, a code block, a quote. */
  detail?: ReactNode;
  href?: string;
  steps?: Step[];
};

const ICON = { reasoning: Brain, tool: Wrench, source: Link2, plan: ListChecks, edit: PencilLine, subagent: Bot, file: FileText, text: MessageSquare };
const SAY: Record<StepStatus, string> = { running: "running", error: "failed", pending: "waiting" };

function Row({ step, depth }: { step: Step; depth: number }) {
  const Icon = ICON[step.kind] ?? MessageSquare;
  const external = step.href && /^https?:/.test(step.href);
  const line = (
    // Upstream dims a pending row to 60% and its description to 70%, under 4.5:1 on most systems' cards (axe,
    // studio_check 2026-12-16); here both keep the muted text colour and a pending row says "waiting" in words.
    <TraceLine status={step.status} className="min-h-6 data-[status=pending]:opacity-100">
      <TraceIcon><Icon /></TraceIcon>
      {/* relative: the sr-only status words are absolutely placed and would otherwise widen the page from a long title */}
      <TraceTitle className="relative">
        {step.title}
        {step.status && <span className="sr-only"> ({SAY[step.status]})</span>}
        {external && <span className="sr-only"> (opens in a new tab)</span>}
      </TraceTitle>
      {(step.meta || step.status === "pending") && (
        <TraceDescription className="wb-num min-w-0 max-w-[45%] shrink truncate text-muted-foreground">{step.meta ?? "waiting"}</TraceDescription>
      )}
    </TraceLine>
  );
  const children = (step.detail || step.steps?.length) ? (
    <>
      {step.detail && <div className="text-foreground">{step.detail}</div>}
      {step.steps?.length ? <Steps steps={step.steps} depth={depth + 1} /> : null}
    </>
  ) : null;
  if (step.href) {
    return (
      <a href={step.href} target={external ? "_blank" : undefined} rel={external ? "noopener noreferrer" : undefined}
        onClick={() => logAction("trace.open", { id: step.id, kind: step.kind })}>{line}</a>
    );
  }
  if (!children) return <div>{line}</div>;
  return (
    <TraceCollapsible defaultOpen={step.status === "running" || step.status === "error"}
      onOpenChange={(open) => logAction("trace.toggle", { id: step.id, kind: step.kind, open })}>
      <TraceCollapsibleTrigger>{line}</TraceCollapsibleTrigger>
      <TraceCollapsibleContent>{children}</TraceCollapsibleContent>
    </TraceCollapsible>
  );
}

function Steps({ steps, depth }: { steps: Step[]; depth: number }) {
  return (
    <Trace className={cn(depth > 0 && "mt-2")} aria-label={depth === 0 ? "Steps" : undefined}>
      {steps.map((s) => <Row key={s.id} step={s} depth={depth} />)}
    </Trace>
  );
}

/** An agent's steps for one run or one reply, with the kit's loading, empty and error states. */
export function RunTrace({ steps, className, loading, error, onRetry, empty }: {
  steps: Step[]; className?: string;
  /** Steps are on their way: rows shaped like steps. */
  loading?: boolean;
  /** Steps could not be read: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
  empty?: ReactNode;
}) {
  if (error) return <ErrorState name="trace" title="The steps didn’t load" body={error} onRetry={onRetry} />;
  if (loading) return <LoadingRows rows={3} label="Loading steps" className="divide-y-0 [&>div]:px-0 [&>div]:py-2" />;
  if (!steps.length) return <>{empty ?? <EmptyState title="No steps yet" body="Each thing the agent reads, runs or changes shows up here as it happens." />}</>;
  const running = steps.some(function busy(s): boolean { return s.status === "running" || !!s.steps?.some(busy); });
  return (
    <div className={cn("min-w-0", className)} aria-busy={running || undefined}>
      <Steps steps={steps} depth={0} />
    </div>
  );
}

// --- AI SDK message parts -> steps ---------------------------------------------------------------------------------
// Structural types for the UIMessage parts of the AI SDK (ai-sdk.dev/docs/reference/ai-sdk-core/ui-message, checked
// 2026-12-16 against ai 7.1), so the kit maps them without depending on the `ai` package.
export type MessagePart =
  | { type: "text"; text: string; state?: "streaming" | "done" }
  | { type: "reasoning"; text: string; state?: "streaming" | "done" }
  | { type: "source-url"; sourceId: string; url: string; title?: string }
  | { type: "source-document"; sourceId: string; title: string; mediaType: string; filename?: string }
  | { type: "file"; url: string; mediaType: string; filename?: string }
  | { type: "step-start" }
  | { type: string; toolCallId?: string; toolName?: string; state?: string; input?: unknown; output?: unknown; errorText?: string };

const TOOL_STATUS: Record<string, StepStatus | undefined> = {
  "input-streaming": "running", "input-available": "running", "approval-requested": "pending", "approval-responded": "running",
  "output-available": undefined, "output-error": "error",
};
const asText = (v: unknown) => typeof v === "string" ? v : JSON.stringify(v, null, 2);

/** Reasoning, tool calls, sources and files of one assistant message as steps; text parts stay the message body.
 *  `detail` turns a tool's input and output into what the row shows when opened (default: a preformatted dump). */
export function stepsFromParts(parts: MessagePart[], detail?: (part: MessagePart) => ReactNode): Step[] {
  const out: Step[] = [];
  parts.forEach((p, i) => {
    const id = ("toolCallId" in p && p.toolCallId) || ("sourceId" in p && p.sourceId) || `${p.type}-${i}`;
    if (p.type === "reasoning" && "text" in p) {
      out.push({ id, kind: "reasoning", title: p.state === "streaming" ? "Thinking" : "Thought", status: p.state === "streaming" ? "running" : undefined,
        detail: detail?.(p) ?? <p className="whitespace-pre-wrap">{p.text}</p> });
    } else if (p.type === "source-url" && "url" in p) {
      out.push({ id, kind: "source", title: ("title" in p && p.title) || p.url, href: p.url });
    } else if (p.type === "source-document" && "title" in p) {
      out.push({ id, kind: "source", title: p.title });
    } else if (p.type === "file" && "url" in p) {
      out.push({ id, kind: "file", title: ("filename" in p && p.filename) || p.mediaType, href: p.url });
    } else if (p.type.startsWith("tool-") || p.type === "dynamic-tool") {
      const t = p as { toolName?: string; state?: string; input?: unknown; output?: unknown; errorText?: string };
      const name = t.toolName ?? p.type.slice(5);
      const status = TOOL_STATUS[t.state ?? ""];
      out.push({ id, kind: "tool", title: status === "pending" ? `${name} needs approval` : status === "error" ? `${name} failed` : name, status,
        detail: detail?.(p) ?? (
          <Code code={t.errorText ?? asText(t.output ?? t.input ?? "")} size="sm" maxHeight={240} wrap
            title={t.errorText ? "Error" : t.output !== undefined ? "Output" : "Input"} tone={t.errorText ? "error" : "default"} />
        ) });
    }
  });
  return out;
}
