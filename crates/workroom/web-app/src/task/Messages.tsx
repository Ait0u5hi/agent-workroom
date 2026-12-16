// Messages between agents (docs/messages.md), as the person sees them: an item's Messages tab (what it sent and was
// sent, and the items its agent can message), and a held message's card in Needs you. A held message waits for the
// person: Release gives it as any message is given, Drop gives it to nobody. Workroom adds no workflow with them.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowDownLeft, ArrowUpRight, Check, CircleDashed, Hand, MessageCircleQuestion, MessagesSquare, Users, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { queryClient } from "../lib/query";
import { live } from "../live";
import { ago, when } from "../lib/words";

export type Message = {
  id: number; from_task: number; from_name: string; to_task: number; text: string; needs_reply: boolean; reply_to: number;
  chain: number; hop: number; state: "waiting" | "delivered" | "held" | "dropped" | string; why: string;
  created_ts: number; delivered_ts: number; dir: "in" | "out"; how?: string;
};
export type Peer = { item: number; title: string; step: string; agent: string; working: boolean; relation: string; started?: boolean; waits_for_person?: string | null };
type Box = { messages: Message[]; held: number; waiting: number; reach: string; peers: Peer[] };

// Each state in the person's words, and how it looks. Held is the one that waits on the person.
export const MESSAGE_STATES: Record<string, [string, string, string]> = {
  waiting: ["waiting", "Kept until its agent's next turn, or until it reads its messages", "bg-muted text-muted-foreground"],
  delivered: ["delivered", "Given to the agent", "bg-wb-s-green-bg text-wb-s-green"],
  held: ["held for you", "Kept, not given: it waits for you to release or drop it", "bg-wb-s-amber-bg text-wb-s-amber"],
  dropped: ["dropped", "Given to nobody", "bg-muted text-muted-foreground line-through"],
};
const REACH_WORDS: Record<string, string> = {
  project: "Its agent can message the agent of every other open item of this project.",
  family: "Its agent can message only the item that made this one, the items it made, and the items made beside it.",
  off: "Messages between agents are off in Settings: no agent is given the tools.",
};

export const messagesKey = (id: number) => ["messages", id];
// Several events in a row read an item's messages once (main.tsx calls this for each message event).
const soon = new Map<number, ReturnType<typeof setTimeout>>();
export function messagesChanged(id: number) {
  clearTimeout(soon.get(id));
  soon.set(id, setTimeout(() => { soon.delete(id); void queryClient.invalidateQueries({ queryKey: messagesKey(id) }); }, 120));
}
export function useMessages(id: number, on = true) {
  const q = useQuery<Box>({ queryKey: messagesKey(id), queryFn: () => api("GET", `/api/tasks/${id}/messages`), enabled: on });
  // After a lost connection, what was missed is read again.
  useEffect(() => {
    if (!on) return;
    return live.listen({ gap: async () => { await queryClient.invalidateQueries({ queryKey: messagesKey(id) }); } });
  }, [id, on]);
  return q;
}

// The person's two acts on a held message. Both read the item's messages again, wherever they show.
export async function releaseMessage(id: number) {
  const r = await act(() => api("POST", `/api/messages/${id}/release`), "Released: it goes to its agent.");
  void queryClient.invalidateQueries({ queryKey: ["messages"] });
  return r;
}
export async function dropMessage(id: number, confirm: ReturnType<typeof useConfirm>[1], to: string) {
  const yes = await confirm({ name: "message-drop", danger: true, yes: "Drop message", no: "Keep it",
    title: "Drop this message?", body: `It is kept in the record as dropped, and never given to ${to}.` });
  if (!yes) return null;
  const r = await act(() => api("POST", `/api/messages/${id}/drop`), "Dropped: nobody gets it.");
  void queryClient.invalidateQueries({ queryKey: ["messages"] });
  return r;
}

const titleOf = (st: any, id: number) => st?.tasks?.find((t: any) => t.id === id)?.title as string | undefined;
const pillBase = "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold whitespace-nowrap";

export function MessageState({ state, how }: { state: string; how?: string }) {
  const [word, help, cls] = MESSAGE_STATES[state] ?? [state, "", "bg-muted text-muted-foreground"];
  const Icon = state === "delivered" ? Check : state === "held" ? Hand : state === "dropped" ? X : CircleDashed;
  return <span data-slot="msg" data-state={state} title={how === "reply_wait" ? `${help}: an answer, returned inside the asking agent's call` : help} className={cn(pillBase, cls)}><Icon className="size-3" aria-hidden="true" />{word}</span>;
}
export function AsksAnswer() {
  return <span data-slot="msg" className={cn(pillBase, "border border-primary/40 text-foreground")} title="The sender asked for an answer"><MessageCircleQuestion className="size-3 text-primary" aria-hidden="true" />asks for an answer</span>;
}

// A link to an item, by its number and title.
function ItemLink({ id, title, className }: { id: number; title?: string; className?: string }) {
  return <a data-slot="msg" href={`#task-${id}`} className={cn("rounded-sm font-medium text-foreground underline decoration-border underline-offset-2 hover:decoration-foreground focus-visible:outline-2 focus-visible:outline-ring", className)}
    title={title ? `Open item ${id}: ${title}` : `Open item ${id}`}>{title || `item ${id}`}</a>;
}

function MessageRow({ m, st, confirm }: { m: Message; st: any; confirm: ReturnType<typeof useConfirm>[1] }) {
  const inbound = m.dir === "in";
  const other = inbound ? m.from_task : m.to_task;
  const otherTitle = titleOf(st, other);
  const Arrow = inbound ? ArrowDownLeft : ArrowUpRight;
  const recipient = inbound ? "this item's agent" : (otherTitle ? `the agent on “${otherTitle}”` : `item ${m.to_task}'s agent`);
  return (
    <li data-slot="msg" data-message={m.id} data-dir={m.dir} data-state={m.state}
      className={cn("flex min-w-0 gap-3 px-4 py-3", m.state === "held" && "bg-wb-s-amber/10")}>
      <span data-slot="msg" className={cn("mt-0.5 grid size-7 flex-none place-items-center rounded-full", inbound ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground")}
        title={inbound ? "Received" : "Sent"}><Arrow className="size-4" aria-hidden="true" /><span data-slot="msg" className="sr-only">{inbound ? "Received" : "Sent"}</span></span>
      <div data-slot="msg" className="flex min-w-0 flex-1 flex-col gap-1">
        <div data-slot="msg" className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">
          {inbound
            ? <span data-slot="msg" className="min-w-0 break-words"><span data-slot="msg" className="text-muted-foreground">From </span><span data-slot="msg" className="font-semibold">{m.from_name || "an agent"}</span>
              <span data-slot="msg" className="text-muted-foreground"> on </span><ItemLink id={m.from_task} title={otherTitle} /></span>
            : <span data-slot="msg" className="min-w-0 break-words"><span data-slot="msg" className="text-muted-foreground">To </span><ItemLink id={m.to_task} title={otherTitle} /></span>}
          <MessageState state={m.state} how={m.how} />
          {m.needs_reply ? <AsksAnswer /> : null}
          <span data-slot="msg" className="ml-auto font-mono text-xs text-muted-foreground wb-num" title={when(m.created_ts)}>{`#${m.id} · ${ago(m.created_ts)} ago`}</span>
        </div>
        <p data-slot="msg" className="m-0 text-sm whitespace-pre-wrap break-words [overflow-wrap:anywhere]">{m.text}</p>
        {m.reply_to ? <span data-slot="msg" className="text-xs text-muted-foreground">{`Answers message #${m.reply_to}`}</span> : null}
        {m.state === "held" ? (
          <div data-slot="msg" className="mt-1 flex flex-col gap-2 rounded-xl bg-card p-3">
            {m.why ? <p data-slot="msg" className="m-0 text-xs text-muted-foreground">{m.why}</p> : null}
            <div data-slot="msg" className="flex flex-wrap gap-2">
              <Button type="button" size="sm" className="msg-release wb-press h-8 rounded-full px-4" onClick={() => void releaseMessage(m.id)}>Release</Button>
              <Button type="button" size="sm" variant="outline" className="msg-drop wb-press h-8 rounded-full px-4" onClick={() => void dropMessage(m.id, confirm, recipient)}>Drop</Button>
            </div>
          </div>
        ) : m.state === "waiting" && inbound ? (
          <div data-slot="msg"><Button type="button" size="sm" variant="ghost" className="msg-drop h-7 rounded-full px-3 text-xs text-muted-foreground" onClick={() => void dropMessage(m.id, confirm, recipient)}>Drop it</Button></div>
        ) : null}
      </div>
    </li>
  );
}

function PeerRow({ p }: { p: Peer }) {
  return (
    <li data-slot="msg" data-peer={p.item} className="flex min-w-0 items-center gap-3 px-4 py-2.5">
      <span data-slot="msg" className={cn("size-2 flex-none rounded-full", p.working ? "bg-wb-bright motion-safe:wb-live" : "bg-wb-dim")} title={p.working ? "Its agent is working now" : "Its agent is not working now"} aria-hidden="true" />
      <div data-slot="msg" className="flex min-w-0 flex-1 flex-col">
        <ItemLink id={p.item} title={p.title} className="truncate text-sm" />
        <span data-slot="msg" className="truncate text-xs text-muted-foreground">{[p.agent, p.step ? `step ${p.step}` : "", p.working ? "working now" : p.started === false ? "not started" : "", p.relation].filter(Boolean).join(" · ")}</span>
      </div>
      {p.waits_for_person ? <span data-slot="msg" className={cn(pillBase, "max-w-[45%] bg-wb-s-amber-bg text-wb-s-amber")} title={p.waits_for_person}><Hand className="size-3 flex-none" aria-hidden="true" /><span data-slot="msg" className="truncate">waits for you</span></span> : null}
    </li>
  );
}

function Card({ id, title, hint, icon: Ic, children }: { id: string; title: string; hint?: string; icon: typeof Users; children: React.ReactNode }) {
  return (
    <section data-slot="msg" id={id} className="overflow-hidden rounded-2xl border bg-card wb-lift">
      <header data-slot="msg" className="flex items-start gap-3 border-b px-4 py-3">
        <Ic className="mt-0.5 size-4 flex-none text-muted-foreground" aria-hidden="true" />
        <div data-slot="msg" className="min-w-0"><h3 data-slot="msg" className="text-sm font-semibold text-balance">{title}</h3>{hint ? <p data-slot="msg" className="m-0 text-xs text-muted-foreground">{hint}</p> : null}</div>
      </header>
      {children}
    </section>
  );
}

// The item's Messages tab.
export function MessagesPane({ id }: { id: number }) {
  const st = useAppState();
  const q = useMessages(id);
  const [confirmDialog, confirm] = useConfirm();
  const box = q.data;
  const list = box ? [...box.messages].reverse() : [];
  const held = list.filter((m) => m.state === "held" && m.dir === "in");
  const rest = list.filter((m) => !(m.state === "held" && m.dir === "in"));
  const sent = list.filter((m) => m.dir === "out").length;
  return (
    <section data-slot="msg" id="pane-messages" className="kit flex flex-col gap-4 pb-5" aria-label="Messages between agents">
      {confirmDialog}
      {q.isError ? <div data-slot="msg" className="rounded-2xl border bg-card"><ErrorState name="messages" title="The messages didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
        : !box ? <div data-slot="msg" className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Reading the messages" /></div>
        : <>
          <p data-slot="msg" id="msg-sum" className="m-0 text-sm text-muted-foreground">
            <span data-slot="msg" className="wb-num">{`${list.length - sent} received · ${sent} sent`}</span>
            {box.waiting ? <span data-slot="msg" className="wb-num">{` · ${box.waiting} waiting`}</span> : null}
            {box.held ? <span data-slot="msg" className="wb-num font-semibold text-wb-s-amber">{` · ${box.held} held for you`}</span> : null}
          </p>
          {held.length ? (
            <Card id="msg-held" title={held.length === 1 ? "A message waits for you" : `${held.length} messages wait for you`} icon={Hand}
              hint="Agents that started each other too many times in a row, or too often, are stopped here. Release gives it to the agent; drop gives it to nobody.">
              <ul data-slot="msg" className="divide-y">{held.map((m) => <MessageRow key={m.id} m={m} st={st} confirm={confirm} />)}</ul>
            </Card>
          ) : null}
          <Card id="msg-list" title="Messages" icon={MessagesSquare} hint="What this item's agent sent to other items' agents, and what they sent it, newest first.">
            {rest.length ? <ul data-slot="msg" className="divide-y">{rest.map((m) => <MessageRow key={m.id} m={m} st={st} confirm={confirm} />)}</ul>
              : held.length ? <p data-slot="msg" className="m-0 px-4 py-3 text-sm text-muted-foreground">No other messages.</p>
              : <EmptyState icon={<MessagesSquare className="size-5" />} title="No messages yet"
                body={box.reach === "off" ? REACH_WORDS.off : "When an agent at work messages another item’s agent, both items show it here: what was said, and whether it was given."} />}
          </Card>
          <Card id="msg-peers" title="Items it can message" icon={Users} hint={REACH_WORDS[box.reach] ?? ""}>
            {box.peers.length ? <ul data-slot="msg" className="divide-y">{box.peers.map((p) => <PeerRow key={p.item} p={p} />)}</ul>
              : <p data-slot="msg" className="m-0 px-4 py-3 text-sm text-muted-foreground">{box.reach === "off" ? "None: messages are off." : "None now: no other open item is in reach."}</p>}
          </Card>
        </>}
    </section>
  );
}

// A held message in Needs you: what it says, who sent it to whom, why it is held, and the two answers.
export function HeldCard({ m, confirm, onOpen }: { m: any; confirm: ReturnType<typeof useConfirm>[1]; onOpen: () => void }) {
  const to = m.to_title ? `the agent on “${m.to_title}”` : `item ${m.to_task}'s agent`;
  return (
    <div className="need held-msg" data-message={m.id} data-task={m.to_task}>
      <div className="top"><span>{`Message #${m.id}`}</span><span className="pill warn tag">message held</span><span className="age">{ago(m.created_ts)}</span></div>
      <h3 className="text-balance">{m.to_title || `Item ${m.to_task}`}</h3>
      <div className="dim small">{`From ${m.from_name || "an agent"}${m.from_title ? ` on “${m.from_title}”` : ""}${m.needs_reply ? " · asks for an answer" : ""}`}</div>
      <pre className="msg-text">{m.text}</pre>
      {m.why ? <div className="dim small">{m.why}</div> : null}
      <div className="row">
        <button className="primary need-release" type="button" onClick={() => void releaseMessage(m.id)}>Release</button>
        <button className="need-drop" type="button" onClick={() => void dropMessage(m.id, confirm, to)}>Drop</button>
        <button className="need-open-msgs" type="button" onClick={onOpen}>Open its messages</button>
      </div>
    </div>
  );
}
