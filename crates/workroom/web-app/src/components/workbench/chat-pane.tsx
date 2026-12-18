// @wb-kit name=wb-chat-pane title="Chat pane and composer" deps=lucide-react ui=button,textarea,attachment,marker,trace,collapsible,code-block kit=wb-agent-avatar,wb-copy,wb-attachments,wb-usage-meter,wb-log,wb-empty-state,wb-load-state,wb-run-trace,wb-code-block,wb-reasoning kind=data states=loading,empty,error
import { useEffect, useRef, useState, type ReactNode, type Ref } from "react";
import { Check, Copy, Paperclip, Pause, Pencil, Play, RotateCcw, ShieldAlert, ThumbsDown, ThumbsUp, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { Marker, MarkerContent, MarkerIcon } from "@/components/ui/marker";
import { cn } from "@/lib/utils";
import { AgentAvatar } from "./agent-avatar";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";
import { copyText } from "./copy";
import { Code } from "./code-block";
import { RunTrace, type Step } from "./run-trace";
import { ReasoningBlock, type Reasoning } from "./reasoning";
import { UsageMeter } from "./usage-meter";
import { Attachments, filesFrom, type ChatFile } from "./attachments";

export type ChatMessage = {
  id: string; from: string; mine?: boolean; body?: ReactNode; when?: string;
  /** What the agent did on the way to this reply (reasoning, tools, sources), drawn with wb-run-trace above the body;
   *  `stepsFromParts(message.parts)` makes them from an AI SDK message. */
  steps?: Step[];
  /** What the agent thought before replying, as a folding block above the steps (wb-reasoning; `reasoningFromParts`). */
  reasoning?: Reasoning;
  /** The agent waits on the reader before a tool runs: approve or decline inline (AI SDK tool approvals; `askFromPart`). */
  ask?: ChatAsk;
  /** The message as plain text, for Copy and Edit when `body` is not a string. */
  text?: string;
  /** Files sent with the message, shown under the body. */
  files?: ChatFile[];
  /** A reply's rating, when the caller keeps it (otherwise the pane keeps it for the session). */
  rating?: "good" | "bad";
  /** Not a message but a line in the conversation (shadcn Marker, Jun 2026): `separator` for a date break ("Today"),
   *  `note` for what happened around the talk ("Context compacted", "Tester joined"). `from` is ignored; `icon` leads a note. */
  marker?: "separator" | "note";
  icon?: ReactNode;
};

/** A tool call that waits on a person. `state` moves to approved or declined once answered (the buttons go). */
export type ChatAsk = {
  id: string; action: ReactNode; target?: ReactNode; why?: ReactNode; risk?: "low" | "medium" | "high";
  /** What the tool would run with, shown as code (a command, the JSON input). */
  input?: string;
  state?: "waiting" | "approved" | "declined";
  onAnswer?: (approved: boolean) => void;
};

/** An AI SDK tool part in `approval-requested` as a ChatAsk; `respond` is useChat's addToolApprovalResponse.
 *  Automatic approvals (part.approval.isAutomatic) are not asks and come back null. */
export function askFromPart(part: { type: string; toolName?: string; state?: string; input?: unknown;
  approval?: { id: string; approved?: boolean; isAutomatic?: boolean; requestReason?: string } },
  respond: (r: { id: string; approved: boolean }) => void): ChatAsk | null {
  const a = part.approval;
  if (!a || a.isAutomatic || !(part.state === "approval-requested" || part.state === "approval-responded")) return null;
  return {
    id: a.id, action: `Run ${part.toolName ?? part.type.replace(/^tool-/, "")}`, why: a.requestReason,
    input: part.input === undefined ? undefined : typeof part.input === "string" ? part.input : JSON.stringify(part.input, null, 2),
    state: part.state === "approval-requested" ? "waiting" : a.approved ? "approved" : "declined",
    onAnswer: (approved) => respond({ id: a.id, approved }),
  };
}

const RISK_TEXT = { low: "Low risk", medium: "Medium risk", high: "High risk" };

/** The ask inside a message: what would run, why, the risk in words, then Decline (the safe choice, first) and Approve.
 *  Both are logged; once answered the row says what was chosen. */
function AskCard({ ask }: { ask: ChatAsk }) {
  const [local, setLocal] = useState<ChatAsk["state"]>(undefined);
  const state = local ?? ask.state ?? "waiting";
  const answer = (approved: boolean) => {
    logAction(approved ? "chat.approve" : "chat.decline", { id: ask.id, risk: ask.risk });
    setLocal(approved ? "approved" : "declined");
    ask.onAnswer?.(approved);
  };
  return (
    <div role="group" aria-label="Approval needed" className="mt-2 space-y-2 rounded-xl border bg-card p-3 text-card-foreground">
      <div className="flex items-start gap-2">
        <ShieldAlert className={cn("mt-0.5 size-4 shrink-0", ask.risk === "high" ? "text-destructive" : "text-muted-foreground")} aria-hidden />
        <div className="min-w-0">
          <div className="font-medium">{ask.action}{ask.target && <span className="font-mono text-xs text-muted-foreground"> · {ask.target}</span>}</div>
          {ask.why && <p className="text-muted-foreground">{ask.why}</p>}
          {ask.risk && <p className={cn("text-xs", ask.risk === "high" ? "text-destructive" : "text-muted-foreground")}>{RISK_TEXT[ask.risk]}</p>}
        </div>
      </div>
      {ask.input && <Code code={ask.input} size="sm" maxHeight={160} wrap title="Input" />}
      {state === "waiting" ? (
        <div className="flex flex-wrap gap-2">
          <Button type="button" size="sm" variant="outline" className="wb-press max-w-full rounded-full" onClick={() => answer(false)}>
            <X className="size-3.5" /> <span className="min-w-0 truncate">Decline</span>
          </Button>
          <Button type="button" size="sm" className="wb-press max-w-full rounded-full" onClick={() => answer(true)}>
            <Check className="size-3.5" /> <span className="min-w-0 truncate">Approve</span>
          </Button>
        </div>
      ) : (
        <p role="status" className="flex items-center gap-1.5 text-xs text-muted-foreground">
          {state === "approved" ? <Check className="size-3.5" aria-hidden /> : <X className="size-3.5" aria-hidden />}
          {state === "approved" ? "Approved" : "Declined"}
        </p>
      )}
    </div>
  );
}

/**
 * A work item opened as a chat, details on top: live status in mono, the title in the display face, fact chips,
 * the conversation, a typing line while the agent works, and the composer. An agent message can carry its steps,
 * drawn with shadcn's Trace (wb-run-trace). The conversation scrolls on its own and stays pinned to the newest message
 * unless the reader has scrolled up (the core of shadcn's Message Scroller, without its pre-1.0 `@shadcn/react`
 * dependency; sessions/20261216-kit-charts-ai.md has the comparison).
 */
export function ChatPane({ title, status, live, chips = [], messages, typing, agent, paused, onSend, onPause, className, loading, error, onRetry, suggestions, usage, onRegenerate, onRate, files, onAttach, onRemoveFile }: {
  title: ReactNode; status?: ReactNode; live?: boolean; chips?: ReactNode[]; messages: ChatMessage[]; typing?: ReactNode;
  agent: string; paused?: boolean; onSend?: (text: string) => void; onPause?: (paused: boolean) => void; className?: string;
  /** Prompts to start from, as chips above the composer; a tap sends one. */
  suggestions?: string[];
  /** How full the agent's context is: a compact wb-usage-meter in the header. */
  usage?: { used: number; limit: number; unit?: string };
  /** Message actions (shadcn Message footer, Jun 2026). Copy is always there when the message has text; Retry on a
   *  reply calls this (AI SDK: `regenerate({ messageId })`); Edit on your own message puts its text back in the composer. */
  onRegenerate?: (id: string) => void;
  /** Good and Bad on a reply, toggles with aria-pressed. */
  onRate?: (id: string, rating: "good" | "bad" | null) => void;
  /** Files waiting in the composer; with onAttach the paperclip opens a file picker. */
  files?: ChatFile[]; onAttach?: (files: ChatFile[]) => void; onRemoveFile?: (file: ChatFile) => void;
  /** The conversation is on its way. */
  loading?: boolean;
  /** The conversation could not be fetched: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
}) {
  // Stay on the newest message while the reader is at the end; leave them be once they scroll up to read.
  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);
  const [draft, setDraft] = useState("");
  const input = useRef<HTMLTextAreaElement>(null);
  const [rated, setRated] = useState<Record<string, "good" | "bad" | null>>({});
  const edit = (m: ChatMessage) => {
    const t = m.text ?? (typeof m.body === "string" ? m.body : "");
    logAction("chat.edit", { id: m.id, chars: t.length });
    setDraft(t);
    requestAnimationFrame(() => { input.current?.focus(); input.current?.setSelectionRange(t.length, t.length); });
  };
  useEffect(() => {
    const el = scroller.current;
    if (el && pinned.current) el.scrollTop = el.scrollHeight;
  }, [messages, typing]);
  return (
    <aside className={cn("wb-enter wb-lift flex min-h-[420px] flex-col rounded-2xl bg-card", className)} style={{ animationDelay: "260ms" }}>
      <div className="border-b px-5 pb-4 pt-5">
        {(status || usage) && (
          <div className="flex items-center gap-2">
            {live && <span className="wb-live size-2 rounded-full bg-primary" />}
            {status && <span className="min-w-0 truncate font-mono text-xs text-muted-foreground">{status}</span>}
            {usage && <UsageMeter compact label="Context" used={usage.used} limit={usage.limit} unit={usage.unit} className="ml-auto shrink-0" />}
          </div>
        )}
        <h3 className="text-balance mt-1 font-display text-xl font-bold tracking-tight">{title}</h3>
        {chips.length > 0 && (
          <div className="mt-3 flex flex-wrap gap-2 text-xs">
            {chips.map((c, i) => <span key={i} className="inline-flex items-center gap-1 rounded-md bg-muted px-2 py-1 font-mono">{c}</span>)}
          </div>
        )}
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-4 p-5 text-sm">
        <div ref={scroller} role="log" aria-label="Conversation"
          onScroll={(e) => { const el = e.currentTarget; pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48; }}
          className="-mx-5 -mt-5 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-contain px-5 pt-5">
        {error && <ErrorState name="chat" title="The conversation didn’t load" body={error} onRetry={onRetry} />}
        {!error && loading && <LoadingRows rows={3} label="Loading the conversation" className="-mx-5 divide-y-0" />}
        {!error && !loading && messages.length === 0 && !typing && (
          <EmptyState title="Nothing said yet" body={`Ask ${agent} for something; replies and progress land here.`} />
        )}
        {!error && !loading && messages.map((m, i) => m.marker ? (
          <Marker key={m.id} variant={m.marker === "separator" ? "separator" : "default"}
            className={cn("text-xs", m.marker === "note" && "justify-center text-center")}>
            {m.icon && <MarkerIcon>{m.icon}</MarkerIcon>}
            <MarkerContent className="text-balance">{m.body}{m.when && <span className="whitespace-nowrap font-mono"> · {m.when}</span>}</MarkerContent>
          </Marker>
        ) : (
          <div key={m.id} className={cn("group/msg flex gap-2.5", m.mine && "flex-row-reverse")}>
            <AgentAvatar name={m.from} kind={m.mine ? "person" : "agent"} />
            {/* The time sits under the bubble, on the card: inside, at 11 px, neither bubble's faded text passed AA. */}
            <div className={cn("flex min-w-0 max-w-[85%] flex-col gap-1", m.mine && "items-end")}>
              <div className={cn("min-w-0 rounded-2xl px-3.5 py-2.5", m.mine ? "rounded-tr-sm bg-primary text-primary-foreground" : "rounded-tl-sm bg-muted")}>
                {m.reasoning ? <ReasoningBlock {...m.reasoning} className={cn((m.steps?.length || m.body) && "mb-2")} /> : null}
                {m.steps?.length ? <RunTrace steps={m.steps} className={cn(m.body && "mb-2")} /> : null}
                {m.body}
                {m.ask && <AskCard ask={m.ask} />}
              </div>
              {m.files?.length ? <Attachments files={m.files} size="xs" wrap className={cn("max-w-full", m.mine && "justify-end")} /> : null}
              <MessageActions m={m} latest={!messages.slice(i + 1).some((x) => !x.marker && !!x.mine === !!m.mine)} rating={m.rating ?? rated[m.id] ?? null}
                onRegenerate={onRegenerate} onEdit={m.mine ? () => edit(m) : undefined}
                onRate={m.mine ? undefined : (r) => { setRated((x) => ({ ...x, [m.id]: r })); onRate?.(m.id, r); }} />
            </div>
          </div>
        ))}
        {typing && (
          <div className="flex items-center gap-2.5 text-muted-foreground" aria-busy="true">
            <AgentAvatar name={agent} />
            <span className="inline-flex gap-1" aria-hidden>
              <span className="size-1.5 animate-pulse rounded-full bg-primary" />
              <span className="size-1.5 animate-pulse rounded-full bg-primary [animation-delay:150ms]" />
              <span className="size-1.5 animate-pulse rounded-full bg-primary [animation-delay:300ms]" />
            </span>
            {typing}
          </div>
        )}
        </div>
        <div className="mt-auto space-y-2">
          {suggestions?.length && !loading && !error ? <Suggestions agent={agent} items={suggestions} onPick={onSend} /> : null}
          <Composer agent={agent} paused={paused} onSend={onSend} onPause={onPause} value={draft} onValueChange={setDraft}
            inputRef={input} files={files} onAttach={onAttach} onRemoveFile={onRemoveFile} />
        </div>
      </div>
    </aside>
  );
}

/** The time and the actions under a bubble: Copy (logs chat.copy, says "Copied" for two seconds), Good and Bad on a
 *  reply (aria-pressed), Retry on a reply, Edit on your own message. Icon buttons carry names; 28 px targets. */
function MessageActions({ m, latest, rating, onRegenerate, onEdit, onRate }: {
  m: ChatMessage; latest?: boolean; rating: "good" | "bad" | null; onRegenerate?: (id: string) => void; onEdit?: () => void;
  onRate?: (r: "good" | "bad" | null) => void;
}) {
  const [copied, setCopied] = useState(false);
  const text = m.text ?? (typeof m.body === "string" ? m.body : "");
  const copy = async () => {
    logAction("chat.copy", { id: m.id, chars: text.length });
    if (await copyText(text)) { setCopied(true); setTimeout(() => setCopied(false), 2000); }
  };
  const act = "size-7 rounded-full text-muted-foreground hover:text-foreground";
  // The newest reply and your newest message keep their actions in view; older ones show them on hover or focus, and
  // always on a touch screen, where there is no hover. A rated reply keeps its rating in view.
  const quiet = !latest && !rating && "opacity-0 transition-opacity group-hover/msg:opacity-100 group-focus-within/msg:opacity-100 [@media(hover:none)]:opacity-100";
  const rate = (r: "good" | "bad") => { const next = rating === r ? null : r; logAction("chat.rate", { id: m.id, rating: next }); onRate?.(next); };
  const any = text || onRate || (onRegenerate && !m.mine) || onEdit;
  if (!m.when && !any) return null;
  return (
    <div className={cn("flex min-w-0 items-center gap-0.5 px-1", m.mine && "flex-row-reverse")}>
      {m.when && <span className={cn("font-mono text-[11px] text-muted-foreground", m.mine ? "ml-1" : "mr-1")}>{m.when}</span>}
      <span className={cn("flex items-center gap-0.5", m.mine && "flex-row-reverse", quiet)}>
      {text && (
        <Button type="button" size="icon" variant="ghost" className={act} aria-label={copied ? "Copied" : "Copy message"} onClick={copy}>
          {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
        </Button>
      )}
      {onEdit && (
        <Button type="button" size="icon" variant="ghost" className={act} aria-label="Edit message" onClick={onEdit}>
          <Pencil className="size-3.5" />
        </Button>
      )}
      {onRate && (
        <>
          <Button type="button" size="icon" variant="ghost" className={cn(act, rating === "good" && "text-foreground")} aria-label="Good reply"
            aria-pressed={rating === "good"} onClick={() => rate("good")}>
            <ThumbsUp className={cn("size-3.5", rating === "good" && "fill-current")} />
          </Button>
          <Button type="button" size="icon" variant="ghost" className={cn(act, rating === "bad" && "text-foreground")} aria-label="Bad reply"
            aria-pressed={rating === "bad"} onClick={() => rate("bad")}>
            <ThumbsDown className={cn("size-3.5", rating === "bad" && "fill-current")} />
          </Button>
        </>
      )}
      {onRegenerate && !m.mine && (
        <Button type="button" size="icon" variant="ghost" className={act} aria-label="Retry this reply"
          onClick={() => { logAction("chat.regenerate", { id: m.id }); onRegenerate(m.id); }}>
          <RotateCcw className="size-3.5" />
        </Button>
      )}
      </span>
      <span className="sr-only" aria-live="polite">{copied ? "Copied" : ""}</span>
    </div>
  );
}

/**
 * Prompts to start from (AI Elements' Suggestions, in the kit's words): a row of chips that scrolls sideways on a
 * phone rather than wrapping into a wall; a tap sends the prompt as written and logs chat.suggest.
 */
export function Suggestions({ agent, items, onPick, className }: {
  agent: string; items: string[]; onPick?: (text: string) => void; className?: string;
}) {
  return (
    <div role="group" aria-label="Suggested prompts" className={cn("-mx-1 flex gap-2 overflow-x-auto px-1 pb-1", className)}>
      {items.map((t) => (
        <Button key={t} type="button" variant="outline" size="sm" className="wb-press max-w-full shrink-0 rounded-full font-normal"
          onClick={() => { logAction("chat.suggest", { to: agent, chars: t.length }); onPick?.(t); }}>
          <span className="min-w-0 truncate">{t}</span>
        </Button>
      ))}
    </div>
  );
}

/** Text first, tools in a row below; Enter sends, Shift+Enter breaks a line; every action is logged. */
export function Composer({ agent, paused, onSend, onPause, className, value, onValueChange, inputRef, files = [], onAttach, onRemoveFile }: {
  agent: string; paused?: boolean; onSend?: (text: string) => void; onPause?: (paused: boolean) => void; className?: string;
  /** Controlled text (ChatPane controls it so Edit can refill it); uncontrolled without. */
  value?: string; onValueChange?: (text: string) => void; inputRef?: Ref<HTMLTextAreaElement>;
  /** Files waiting to go; with onAttach the paperclip opens a picker, and files dropped on the composer or pasted into
   *  it attach too; each logs chat.attach with the count and how. */
  files?: ChatFile[]; onAttach?: (files: ChatFile[]) => void; onRemoveFile?: (file: ChatFile) => void;
}) {
  const [own, setOwn] = useState("");
  const text = value ?? own;
  const setText = (t: string) => { if (value === undefined) setOwn(t); onValueChange?.(t); };
  const picker = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const take = (list: FileList | null | undefined, how: "drop" | "paste") => {
    if (!onAttach || !list?.length) return false;
    logAction("chat.attach", { to: agent, files: list.length, how });
    onAttach(filesFrom(list));
    return true;
  };
  // Drop is wired on the form itself (the whole composer is the target); listeners, not JSX props, because a form
  // is not an interactive element for the a11y lint and the paperclip stays the keyboard path.
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    const el = form.current;
    if (!el || !onAttach) return;
    const files = (e: DragEvent) => !!e.dataTransfer && Array.from(e.dataTransfer.types).includes("Files");
    const over = (e: DragEvent) => { if (files(e)) { e.preventDefault(); setOver(true); } };
    const leave = (e: DragEvent) => { if (!el.contains(e.relatedTarget as Node | null)) setOver(false); };
    const drop = (e: DragEvent) => { if (!files(e)) return; e.preventDefault(); setOver(false); const list = e.dataTransfer?.files;
      if (list?.length) { logAction("chat.attach", { to: agent, files: list.length, how: "drop" }); onAttach(filesFrom(list)); } };
    el.addEventListener("dragover", over); el.addEventListener("dragleave", leave); el.addEventListener("drop", drop);
    return () => { el.removeEventListener("dragover", over); el.removeEventListener("dragleave", leave); el.removeEventListener("drop", drop); };
  }, [onAttach, agent]);
  const send = () => {
    const t = text.trim();
    if (!t) return;
    logAction("chat.send", { to: agent, chars: t.length });
    onSend?.(t);
    setText("");
  };
  return (
    <form
      ref={form}
      className={cn("wb-float relative rounded-2xl border bg-background p-2 focus-within:ring-2 focus-within:ring-ring", over && "ring-2 ring-ring", className)}
      onSubmit={(e) => { e.preventDefault(); send(); }}
    >
      {over && (
        <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center rounded-2xl bg-background/90 text-sm font-medium">
          Drop to attach
        </div>
      )}
      <Attachments files={files} onRemove={onRemoveFile} className="px-1 pt-1" />
      <Textarea
        ref={inputRef}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); } }}
        // A pasted file attaches; any text in the same paste still lands (paste is never blocked, polish P16).
        onPaste={(e) => { take(e.clipboardData.files, "paste"); }}
        className="min-h-[72px] resize-none border-0 bg-transparent shadow-none focus-visible:ring-0"
        placeholder={`Reply to ${agent}…`}
        aria-label={`Message ${agent}`}
      />
      <div className="flex items-center justify-between px-1">
        <Button type="button" size="icon" variant="ghost" className="size-9 rounded-full" aria-label="Attach a file"
          onClick={() => { if (onAttach) picker.current?.click(); else logAction("chat.attach", { to: agent }); }}>
          <Paperclip className="size-4" />
        </Button>
        {onAttach && (
          <input ref={picker} type="file" multiple hidden tabIndex={-1} aria-label={`Files for ${agent}`}
            onChange={(e) => {
              const picked = e.currentTarget.files;
              if (picked?.length) { logAction("chat.attach", { to: agent, files: picked.length }); onAttach(filesFrom(picked)); }
              e.currentTarget.value = "";
            }} />
        )}
        <div className="flex gap-2">
          {onPause && (
            <Button type="button" variant="outline" size="sm" className="rounded-full"
              onClick={() => { logAction(paused ? "run.resume" : "run.pause", { agent }); onPause(!paused); }}>
              {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />} {paused ? "Resume" : "Pause"}
            </Button>
          )}
          <Button type="submit" size="sm" className="wb-glow rounded-full">Send</Button>
        </div>
      </div>
    </form>
  );
}
