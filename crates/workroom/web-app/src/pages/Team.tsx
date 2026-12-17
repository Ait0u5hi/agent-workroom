// Team chats: the person and two to six named agents of one organization in one conversation (docs/team-chats.md).
// A message goes to the agents it @mentions, or to all of them in turn; each answers in its own quick chat and the
// answer shows here; an agent that @mentions a teammate asks it to answer next. Workroom decides nothing else: no
// roles, no order of work, no review.
//
// Design: a calm group conversation, dense like a chat program. The accent is for the one live thing (who answers
// now, with a pulse) and the Send button; everything else stays neutral. Layout borrowed from group chats in chat
// programs: the list of rooms on the left, the open room beside it, the composer pinned under the conversation.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { AtSign, ChevronLeft, ExternalLink, MessagesSquare, Plus, Send, Square, Users } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { live, type LiveEvent } from "../live";
import { act, api } from "../lib/api";
import { Markdown } from "../lib/Markdown";
import { useOrg } from "../lib/org";
import { queryClient } from "../lib/query";
import { go, place, replace, useRoute } from "../lib/route";
import { ago, hm } from "../lib/words";
import { Page } from "./Page";

type Member = { id: string; name: string; task: number; state: string; answering: boolean; waits_for_person: boolean };
type Line = { id: number; who: "person" | "agent" | "workroom"; task_id: number; text: string; ts: number; name?: string; agent?: string; extra: any };
type Room = { room: { id: number; name: string; org: string; created_ts: number; turns_left: number; max_round_turns: number }; agents: Member[]; lines: Line[]; next: string[]; answering: string | null };
type RoomRow = { id: number; name: string; org: string; busy: boolean; last_ts: number; agents: { id: string; name: string }[] };

const MAX_SAY = 16000;
const MIN_MEMBERS = 2;
const MAX_MEMBERS = 6;

// The rooms and the open room are read again when Workroom says one changed, or when one of its agents' chats moves.
export function useRooms() {
  return useQuery<{ rooms: RoomRow[] }>({ queryKey: ["rooms"], queryFn: () => api("GET", "/api/rooms") });
}
let listening = false;
function listenOnce() {
  if (listening) return;
  listening = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      void queryClient.invalidateQueries({ queryKey: ["rooms"] });
      void queryClient.invalidateQueries({ queryKey: ["room"] });
    }, 120);
  };
  live.listen({
    event: (e: LiveEvent) => {
      if (e.kind === "room") soon();
      else if (["state", "permission", "answer"].includes(e.kind) && e.task_id && roomTasks.has(e.task_id)) soon();
    },
    gap: async () => { soon(); },
  });
}
// The chats of the rooms the page has open, so their agents' asks and states are followed too.
const roomTasks = new Set<number>();

export default function TeamPage() {
  listenOnce();
  const route = useRoute();
  const phone = useIsMobile();
  const open = route.path[0] ? Number(route.path[0]) : null;
  const [making, setMaking] = useState(false);
  useEffect(() => {
    if (route.query.new) { setMaking(true); replace(place("team", route.path)); }
  }, [route.query.new, route.path]);
  const rooms = useRooms();
  const list = rooms.data?.rooms ?? [];
  const showList = !phone || open === null;
  const newButton = (
    <Button id="team-new" className="wb-glow wb-press h-9 rounded-full" onClick={() => { logAction("team.new", {}); setMaking(true); }}>
      <Plus />New team chat
    </Button>
  );
  return (
    <Page title="Team chats" actions={newButton}
      purpose="Talk with several agents at once. @mention one to ask it, or write to all of them; they answer one at a time, and an agent can ask a teammate by @mentioning it.">
      <div className={cn("grid min-h-0 gap-4", !phone && "grid-cols-[15rem_minmax(0,1fr)]")}>
        {showList && (
          <nav aria-label="Team chats" className="flex flex-col gap-1">
            {rooms.isError ? (
              <ErrorState name="rooms" title="The team chats didn’t load" body={(rooms.error as Error).message} onRetry={() => void rooms.refetch()} />
            ) : rooms.isLoading ? (
              <LoadingRows rows={3} label="Reading the team chats" />
            ) : list.length === 0 ? (
              <p className="px-2 py-1 text-sm text-muted-foreground">None yet.</p>
            ) : (
              <ul id="rooms-list" className="m-0 flex list-none flex-col gap-1 p-0">
                {list.map((r) => (
                  <li key={r.id}>
                    <a href={`#${place("team", [String(r.id)])}`} data-room={r.id} aria-current={r.id === open ? "page" : undefined}
                      className={cn("wb-press flex min-h-10 items-center gap-2.5 rounded-xl px-2.5 py-2 text-sm text-foreground no-underline transition-colors duration-(--wb-dur-micro) hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                        r.id === open && "bg-muted font-semibold")}>
                      <span className="flex -space-x-2">
                        {r.agents.slice(0, 3).map((a) => <AgentAvatar key={a.id} name={a.name} className="size-6 text-[9px] ring-2 ring-background" />)}
                      </span>
                      <span className="min-w-0 flex-1">
                        <span className="block truncate">{r.name}</span>
                        <span className="block font-mono text-[11px] font-normal text-muted-foreground">{ago(r.last_ts)}</span>
                      </span>
                      {r.busy && <span className="wb-live size-2 rounded-full bg-primary" title="An agent is answering" aria-label="An agent is answering" />}
                    </a>
                  </li>
                ))}
              </ul>
            )}
          </nav>
        )}
        {open !== null ? (
          <RoomView key={open} id={open} />
        ) : !phone || list.length === 0 ? (
          <div className="rounded-2xl bg-card wb-lift">
            <EmptyState icon={<MessagesSquare className="size-5" />} title={list.length ? "Open a team chat" : "No team chat yet"}
              body={list.length ? "Pick one on the left, or make a new one." : "Pick two to six agents of this organization. Each answers in a quick chat of its own, and you read them all here."}
              action={list.length ? undefined : newButton} />
          </div>
        ) : null}
      </div>
      <NewRoomDialog open={making} onClose={() => setMaking(false)} />
    </Page>
  );
}

function RoomView({ id }: { id: number }) {
  const phone = useIsMobile();
  const q = useQuery<Room>({ queryKey: ["room", id], queryFn: () => api("GET", `/api/rooms/${id}`) });
  const v = q.data;
  useEffect(() => {
    const mine = v?.agents.map((a) => a.task) ?? [];
    for (const t of mine) roomTasks.add(t);
    return () => { for (const t of mine) roomTasks.delete(t); };
  }, [v?.agents]);
  const end = useRef<HTMLDivElement>(null);
  const count = v?.lines.length ?? 0;
  useEffect(() => { end.current?.scrollIntoView({ block: "nearest" }); }, [count]);
  if (q.isError) return <ErrorState name="room" title="This team chat didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />;
  if (!v) return <div className="rounded-2xl bg-card p-5 wb-lift"><LoadingRows rows={4} label="Reading the team chat" /></div>;
  const busy = v.answering !== null || v.next.length > 0;
  return (
    <section id="room" data-room={id} aria-labelledby="room-title" className="wb-enter flex min-w-0 flex-col rounded-2xl bg-card wb-lift">
      <header className="flex flex-col gap-3 border-b px-5 pb-4 pt-5">
        <div className="flex items-center gap-2 font-mono text-xs text-muted-foreground">
          {phone && (
            <a id="room-back" href="#team" className="wb-press -ml-1 inline-flex min-h-9 items-center gap-1 rounded-full px-1 text-xs text-foreground no-underline hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <ChevronLeft className="size-4" aria-hidden />All team chats
            </a>
          )}
          <span className="inline-flex items-center gap-2"><Users className="size-3.5" aria-hidden />{v.agents.length} agents · made {ago(v.room.created_ts)}</span>
        </div>
        <h2 id="room-title" className="m-0 text-balance break-words font-display text-xl font-bold tracking-tight">{v.room.name}</h2>
        <ul id="room-agents" className="m-0 flex list-none flex-wrap gap-2 p-0">
          {v.agents.map((a) => (
            <li key={a.id} data-agent={a.id}>
              <a href={`#task-${a.task}`} title={`Open ${a.name}’s own chat`}
                className={cn("wb-press inline-flex min-h-9 items-center gap-2 rounded-full bg-muted py-1 pl-1 pr-3 text-xs text-foreground no-underline transition-colors duration-(--wb-dur-micro) hover:bg-muted/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  a.answering && "ring-2 ring-primary/40")}>
                <AgentAvatar name={a.name} className="size-7" />
                <span className="font-semibold">{a.name}</span>
                <span className="font-mono text-muted-foreground">@{a.id}</span>
                {a.waits_for_person ? <span className="rounded-full bg-wb-s-amber-bg px-1.5 py-0.5 font-semibold text-wb-s-amber">asks you</span>
                  : a.answering ? <span className="wb-live size-2 rounded-full bg-primary" aria-label="answering" />
                  : null}
                <ExternalLink className="size-3 text-muted-foreground" aria-hidden />
              </a>
            </li>
          ))}
        </ul>
      </header>
      <ol id="room-lines" aria-live="polite" className="m-0 flex max-h-[60dvh] min-h-48 list-none flex-col gap-4 overflow-y-auto px-5 py-4 text-sm">
        {v.lines.length === 0 ? (
          <li><EmptyState title="Nothing said yet" body="Write to everyone below, or start with @ and an agent’s handle to ask one of them." /></li>
        ) : v.lines.map((l) => <LineView key={l.id} l={l} />)}
        <div ref={end} />
      </ol>
      <div className="flex flex-col gap-2 border-t px-5 pb-5 pt-3">
        <p id="room-status" role="status" className="m-0 flex min-h-9 flex-wrap items-center gap-2 text-xs text-muted-foreground">
          {v.answering ? (
            <>
              <span className="wb-live size-2 rounded-full bg-primary" aria-hidden />
              <span><span className="font-semibold text-foreground">{v.answering}</span> is answering{v.next.length ? `; then ${v.next.join(", ")}` : ""}.</span>
            </>
          ) : v.next.length ? (
            <span>Waiting for {v.next[0]}, busy in its own chat; then {v.next.slice(1).join(", ") || "nobody else"}.</span>
          ) : (
            <span>Nobody is answering.</span>
          )}
          {busy && (
            <Button id="room-stop" variant="outline" size="sm" className="wb-press ml-auto h-9 rounded-full"
              onClick={() => { logAction("team.stop", { room: id }); void act(() => api("POST", `/api/rooms/${id}/stop`), "Stopped."); }}>
              <Square className="size-3.5" />Stop
            </Button>
          )}
        </p>
        <Say id={id} agents={v.agents} />
      </div>
    </section>
  );
}

function LineView({ l }: { l: Line }) {
  if (l.who === "workroom") {
    const bad = l.extra?.kind === "failed";
    return (
      <li data-line="workroom" className={cn("self-center rounded-full px-3 py-1 text-center text-xs", bad ? "bg-wb-s-amber-bg text-wb-s-amber" : "text-muted-foreground")}>
        {l.text}
      </li>
    );
  }
  const mine = l.who === "person";
  return (
    <li data-line={l.who} data-agent={l.agent ?? undefined} className={cn("flex gap-2.5", mine && "flex-row-reverse")}>
      {!mine && <AgentAvatar name={l.name ?? "Agent"} />}
      <div className={cn("flex min-w-0 max-w-[min(42rem,85%)] flex-col gap-1", mine && "items-end")}>
        <div className="flex items-baseline gap-2 text-xs">
          <span className="font-semibold">{mine ? "You" : l.name}</span>
          <span className="font-mono text-[11px] text-muted-foreground">{hm(l.ts)}</span>
        </div>
        <div className={cn("min-w-0 max-w-full rounded-2xl px-3.5 py-2.5 break-words [&_p]:m-0 [&_p+p]:mt-2",
          mine ? "rounded-tr-sm bg-primary text-primary-foreground whitespace-pre-wrap" : "rounded-tl-sm bg-muted")}>
          {mine ? l.text : <Markdown text={l.text} />}
        </div>
      </div>
    </li>
  );
}

function Say({ id, agents }: { id: number; agents: Member[] }) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const send = async () => {
    const t = text.trim();
    if (!t) { setMissing(true); box.current?.focus(); return; }
    if (busy) return;
    setBusy(true);
    logAction("team.say", { room: id, chars: t.length });
    const r = await act(() => api("POST", `/api/rooms/${id}/say`, { text: t }));
    setBusy(false);
    if (r) { setText(""); void queryClient.invalidateQueries({ queryKey: ["room", id] }); }
  };
  const mention = (handle: string) => {
    const at = `@${handle} `;
    setText((t) => (t.includes(at) ? t : t && !t.endsWith(" ") && !t.endsWith("\n") ? `${t} ${at}` : `${t}${at}`));
    setMissing(false);
    box.current?.focus();
  };
  return (
    <form id="room-say" className="wb-float flex flex-col gap-1 rounded-2xl border bg-background p-2 focus-within:ring-2 focus-within:ring-ring"
      onSubmit={(e) => { e.preventDefault(); void send(); }}>
      <Textarea id="room-text" ref={box} value={text} maxLength={MAX_SAY} aria-label="Message the team" aria-invalid={missing || undefined}
        placeholder="Write to everyone, or @mention one agent…"
        className="min-h-[72px] resize-none border-0 bg-transparent shadow-none focus-visible:ring-0"
        onChange={(e) => { setText(e.target.value); setMissing(false); }}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void send(); } }} />
      {missing && <p className="m-0 px-2 text-xs text-destructive">Write something first.</p>}
      <div className="flex flex-wrap items-center gap-1.5 px-1">
        {agents.map((a) => (
          <button key={a.id} type="button" data-mention={a.id} onClick={() => mention(a.id)} title={`Ask ${a.name}`}
            className="wb-press inline-flex min-h-9 items-center gap-0.5 rounded-full px-2.5 font-mono text-xs text-muted-foreground transition-colors duration-(--wb-dur-micro) hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
            <AtSign className="size-3" aria-hidden />{a.id}
          </button>
        ))}
        <Button id="room-send" type="submit" size="sm" className="wb-glow wb-press ml-auto h-9 rounded-full px-4">
          <Send className="size-3.5" />{busy ? "Sending…" : "Send"}
        </Button>
      </div>
    </form>
  );
}

function NewRoomDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { id: org, org: orgRow } = useOrg();
  const agents = useQuery<any>({ queryKey: org === "default" ? ["named-agents"] : ["org-agents", org], enabled: open,
    queryFn: () => api("GET", org === "default" ? "/api/agents" : `/api/orgs/${org}/agents`) });
  const usable: { id: string; name: string; about?: string }[] = useMemo(() => (agents.data?.agents ?? []).filter((a: any) => a.ok), [agents.data]);
  const [picked, setPicked] = useState<string[]>([]);
  const [name, setName] = useState("");
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  const [was, setWas] = useState(open);
  if (open !== was) { setWas(open); if (open) { setPicked([]); setName(""); setWhy(""); } }
  const toggle = (id: string) => { setWhy(""); setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : p.length >= MAX_MEMBERS ? p : [...p, id])); };
  const make = async () => {
    if (busy) return;
    if (picked.length < MIN_MEMBERS) { setWhy(`Pick at least ${MIN_MEMBERS} agents. For one, start a quick chat.`); return; }
    setBusy(true);
    const r = await act(() => api("POST", "/api/rooms", { org, agents: picked, name: name.trim() }), "Team chat made.");
    setBusy(false);
    if (r) {
      void queryClient.invalidateQueries({ queryKey: ["rooms"] });
      onClose();
      go(place("team", [String((r as Room).room.id)]));
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o: boolean) => { if (!o) onClose(); }}>
      <DialogContent className="kit sm:max-w-lg">
        <form id="team-form" className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void make(); }}>
          <DialogHeader>
            <DialogTitle className="font-display text-xl font-bold tracking-tight">New team chat</DialogTitle>
            <DialogDescription>
              Pick {MIN_MEMBERS} to {MAX_MEMBERS} agents of {orgRow?.name ?? "this organization"}. Each answers in a quick chat of its own, in its
              sandbox and under your rules; you read them all here.
            </DialogDescription>
          </DialogHeader>
          <fieldset className="m-0 grid gap-2 border-0 p-0">
            <legend className="mb-2 text-sm font-medium">Agents <span className="font-mono text-xs text-muted-foreground">{picked.length} of {MAX_MEMBERS}</span></legend>
            {agents.isError ? (
              <ErrorState name="team-agents" title="The agents didn’t load" body={(agents.error as Error).message} onRetry={() => void agents.refetch()} />
            ) : agents.isLoading ? (
              <LoadingRows rows={3} label="Reading the agents" />
            ) : usable.length < MIN_MEMBERS ? (
              <p className="m-0 rounded-xl bg-muted px-3 py-2 text-sm">
                A team chat needs {MIN_MEMBERS} agents that can be used now; this organization has {usable.length}. Make more on{" "}
                <a href="#agents" className="font-semibold text-primary underline-offset-2 hover:underline" onClick={onClose}>Agents</a>.
              </p>
            ) : (
              <ul id="team-agents" className="m-0 grid max-h-72 list-none gap-1.5 overflow-y-auto p-0">
                {usable.map((a) => {
                  const on = picked.includes(a.id);
                  return (
                    <li key={a.id}>
                      <button type="button" data-pick={a.id} aria-pressed={on} onClick={() => toggle(a.id)}
                        className={cn("wb-press flex min-h-11 w-full items-center gap-2.5 rounded-xl border px-3 py-2 text-left text-sm transition-colors duration-(--wb-dur-micro) focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                          on ? "border-primary/50 bg-primary/10" : "border-border hover:bg-muted")}>
                        <AgentAvatar name={a.name} />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-semibold">{a.name}</span>
                          <span className="block truncate font-mono text-[11px] text-muted-foreground">@{a.id}{a.about ? ` · ${a.about}` : ""}</span>
                        </span>
                        <span aria-hidden className={cn("grid size-5 place-items-center rounded-full border text-[11px] font-bold", on ? "border-primary bg-primary text-primary-foreground" : "border-border")}>
                          {on ? picked.indexOf(a.id) + 1 : ""}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
            <p className="m-0 text-xs text-muted-foreground">A message to everyone is answered in the order you pick them.</p>
          </fieldset>
          <div className="grid gap-1.5">
            <Label htmlFor="team-name">Name <span className="font-normal text-muted-foreground">(optional)</span></Label>
            <Input id="team-name" value={name} maxLength={120} autoComplete="off" placeholder="e.g. Launch plan" onChange={(e) => setName(e.target.value)} />
          </div>
          {why && <p id="team-why" role="alert" className="m-0 text-sm text-destructive">{why}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" className="h-9 rounded-full" onClick={onClose}>Cancel</Button>
            <Button id="team-make" type="submit" className="wb-glow wb-press h-9 rounded-full px-4">{busy ? "Making…" : "Make it"}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
