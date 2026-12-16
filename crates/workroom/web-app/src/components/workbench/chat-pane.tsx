// @wb-kit name=wb-chat-pane title="Chat pane and composer" deps=lucide-react ui=button,textarea kit=wb-agent-avatar,wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useState, type ReactNode } from "react";
import { Paperclip, Pause, Play } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import { AgentAvatar } from "./agent-avatar";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";

export type ChatMessage = { id: string; from: string; mine?: boolean; body: ReactNode; when?: string };

/**
 * A work item opened as a chat, details on top: live status in mono, the title in the display face, fact chips,
 * the conversation, a typing line while the agent works, and the composer. Upstream note: shadcn's conversation
 * primitives (MessageScroller, Message, Bubble, Aug 2026) can replace the message markup once a product installs them.
 */
export function ChatPane({ title, status, live, chips = [], messages, typing, agent, paused, onSend, onPause, className, loading, error, onRetry }: {
  title: ReactNode; status?: ReactNode; live?: boolean; chips?: ReactNode[]; messages: ChatMessage[]; typing?: ReactNode;
  agent: string; paused?: boolean; onSend?: (text: string) => void; onPause?: (paused: boolean) => void; className?: string;
  /** The conversation is on its way. */
  loading?: boolean;
  /** The conversation could not be fetched: the reason in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
}) {
  return (
    <aside className={cn("wb-enter wb-lift flex min-h-[420px] flex-col rounded-2xl bg-card", className)} style={{ animationDelay: "260ms" }}>
      <div className="border-b px-5 pb-4 pt-5">
        {status && (
          <div className="flex items-center gap-2">
            {live && <span className="wb-live size-2 rounded-full bg-primary" />}
            <span className="font-mono text-xs text-primary">{status}</span>
          </div>
        )}
        <h3 className="text-balance mt-1 font-display text-xl font-bold tracking-tight">{title}</h3>
        {chips.length > 0 && (
          <div className="mt-3 flex flex-wrap gap-2 text-xs">
            {chips.map((c, i) => <span key={i} className="inline-flex items-center gap-1 rounded-md bg-muted px-2 py-1 font-mono">{c}</span>)}
          </div>
        )}
      </div>
      <div className="flex flex-1 flex-col gap-4 p-5 text-sm" aria-live="polite">
        {error && <ErrorState name="chat" title="The conversation didn’t load" body={error} onRetry={onRetry} />}
        {!error && loading && <LoadingRows rows={3} label="Loading the conversation" className="-mx-5 divide-y-0" />}
        {!error && !loading && messages.length === 0 && !typing && (
          <EmptyState title="Nothing said yet" body={`Ask ${agent} for something; replies and progress land here.`} />
        )}
        {!error && !loading && messages.map((m) => (
          <div key={m.id} className={cn("flex gap-2.5", m.mine && "flex-row-reverse")}>
            <AgentAvatar name={m.from} kind={m.mine ? "person" : "agent"} />
            <div className={cn("rounded-2xl px-3.5 py-2.5", m.mine ? "rounded-tr-sm bg-primary text-primary-foreground" : "rounded-tl-sm bg-muted")}>
              {m.body}
              {m.when && <div className={cn("mt-1 font-mono text-[11px]", m.mine ? "text-primary-foreground/70" : "text-muted-foreground")}>{m.when}</div>}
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
        <Composer agent={agent} paused={paused} onSend={onSend} onPause={onPause} className="mt-auto" />
      </div>
    </aside>
  );
}

/** Text first, tools in a row below; Enter sends, Shift+Enter breaks a line; every action is logged. */
export function Composer({ agent, paused, onSend, onPause, className }: {
  agent: string; paused?: boolean; onSend?: (text: string) => void; onPause?: (paused: boolean) => void; className?: string;
}) {
  const [text, setText] = useState("");
  const send = () => {
    const t = text.trim();
    if (!t) return;
    logAction("chat.send", { to: agent, chars: t.length });
    onSend?.(t);
    setText("");
  };
  return (
    <form
      className={cn("wb-float rounded-2xl border bg-background p-2 focus-within:ring-2 focus-within:ring-ring", className)}
      onSubmit={(e) => { e.preventDefault(); send(); }}
    >
      <Textarea
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); } }}
        className="min-h-[72px] resize-none border-0 bg-transparent shadow-none focus-visible:ring-0"
        placeholder={`Reply to ${agent}…`}
        aria-label={`Message ${agent}`}
      />
      <div className="flex items-center justify-between px-1">
        <Button type="button" size="icon" variant="ghost" className="size-9 rounded-full" aria-label="Attach a file"
          onClick={() => logAction("chat.attach", { to: agent })}>
          <Paperclip className="size-4" />
        </Button>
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
