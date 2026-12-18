// @wb-kit name=wb-quick-chat title="Quick chat (floating)" deps=lucide-react ui=button,textarea kit=wb-chat-pane,wb-agent-avatar,wb-log
import { useEffect, useState } from "react";
import { MessageCircle, Minus, Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { AgentAvatar } from "./agent-avatar";
import { Composer, type ChatMessage } from "./chat-pane";
import { logAction } from "./log";

export type QuickThread = { id: string; title: string; agent: string; messages: ChatMessage[] };

/** A question on the side without leaving the page: a floating panel with one tab per quick chat, separate from
 *  tasks. Cmd/Ctrl J or the button toggles it; Esc tucks it away. Opening, tabs, new chats and sends are logged.
 *  While mounted it sets `--wb-fab-clear` on the root, which AppShell adds to the page's end, so the button never
 *  covers the last row or legend once the reader scrolls to the bottom (Material's floating-button rule). */
export function QuickChat({ threads, onSend, onNew, shortcut = "j" }: {
  threads: QuickThread[]; onSend: (threadId: string, text: string) => void; onNew?: () => void; shortcut?: string;
}) {
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState(threads[0]?.id);
  const toggle = (via: string) => setOpen((was) => { logAction(was ? "quickchat.close" : "quickchat.open", { via }); return !was; });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() === shortcut && (e.metaKey || e.ctrlKey)) { e.preventDefault(); toggle("keyboard"); }
      if (e.key === "Escape") setOpen((was) => { if (was) logAction("quickchat.close", { via: "escape" }); return false; });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [shortcut]);
  useEffect(() => {
    const root = document.documentElement.style;
    root.setProperty("--wb-fab-clear", "5rem");
    return () => { root.removeProperty("--wb-fab-clear"); };
  }, []);
  const cur = threads.find((t) => t.id === tab) ?? threads[0];
  return (
    <div className="fixed bottom-4 right-4 z-40 flex flex-col items-end gap-3">
      {open && (
        <section role="dialog" aria-label="Quick chat" className="wb-float wb-enter flex h-[min(32rem,70svh)] w-[min(24rem,calc(100vw-2rem))] flex-col overflow-hidden rounded-2xl bg-card">
          <header className="flex items-center gap-1 border-b px-2 py-1.5">
            <div role="tablist" className="flex min-w-0 flex-1 gap-1 overflow-x-auto">
              {threads.map((t) => (
                <button key={t.id} role="tab" type="button" aria-selected={t.id === cur?.id}
                  onClick={() => { logAction("quickchat.tab", { id: t.id }); setTab(t.id); }}
                  className={cn("max-w-36 shrink-0 truncate rounded-md px-2.5 py-1 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    t.id === cur?.id ? "bg-muted font-semibold" : "text-muted-foreground hover:text-foreground")}>{t.title}</button>
              ))}
            </div>
            {onNew && <Button variant="ghost" size="icon" className="size-7" aria-label="New quick chat" onClick={() => { logAction("quickchat.new"); onNew(); }}><Plus className="size-4" /></Button>}
            <Button variant="ghost" size="icon" className="size-7" aria-label="Minimise" onClick={() => toggle("button")}><Minus className="size-4" /></Button>
          </header>
          <ol className="flex-1 space-y-3 overflow-y-auto p-3">
            {cur?.messages.map((m) => (
              <li key={m.id} className={cn("flex gap-2", m.mine && "flex-row-reverse")}>
                {!m.mine && <AgentAvatar name={m.from} />}
                <p className={cn("max-w-[85%] rounded-2xl px-3 py-2 text-sm", m.mine ? "bg-primary text-primary-foreground" : "bg-muted")}>{m.body}</p>
              </li>
            ))}
          </ol>
          {cur && <div className="border-t p-2"><Composer agent={cur.agent} onSend={(t) => onSend(cur.id, t)} /></div>}
        </section>
      )}
      <Button className="wb-glow h-11 max-w-[calc(100vw-2rem)] rounded-full px-4" onClick={() => toggle("button")} aria-expanded={open}>
        {open ? <X className="size-4" /> : <MessageCircle className="size-4" />} <span className="min-w-0 truncate">Chat</span>
        <kbd className="hidden rounded px-1 ring-1 ring-primary-foreground/40 font-mono text-[10px] sm:inline">⌘J</kbd>
      </Button>
    </div>
  );
}
