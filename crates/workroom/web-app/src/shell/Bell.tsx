// The bell: what happened that the person may want to know about, kept until they clear it (GET /api/notices,
// docs/notices.md). It sits above Settings at the bottom of the left column, with the count of unread notices; on a
// phone it is also in the top bar and opens from the bottom. A notice opens what it tells of; reading one and
// clearing one change nothing else. A notice about what the person has open in front of them counts as read.
//
// Design: quiet by default. The count is the one accent; the list is dense, newest first, each notice an icon for its
// kind, one line of title and one of detail, its age, and whether what it tells of still waits.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState, useSyncExternalStore, type ComponentType } from "react";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, Bell, CheckCheck, CheckCircle2, CirclePause, Gauge, Megaphone, MessageSquareWarning, ShieldQuestion, Sparkles, Trash2, Users, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { useSidebar } from "@/components/ui/sidebar";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { listenReread } from "../lib/soon";
import { api } from "../lib/api";
import { queryClient } from "../lib/query";
import { go, useRoute } from "../lib/route";
import { ago } from "../lib/time";
import { toast } from "./toast";
import { openNews } from "./WhatsNew";

export type Notice = {
  id: number; key: string; kind: string; task_id: number; room_id: number; title: string; body: string; ts: number;
  read: boolean; open: string; waiting: boolean | null;
  // For an item told ready: where it stands now, when that changed what is left (docs/notices.md).
  now?: "merged" | "discarded" | "finish" | null; into?: string;
};
type Notices = { notices: Notice[]; unread: number };

const KIND: Record<string, { icon: ComponentType<{ className?: string }>; tone: string; words: string }> = {
  asks: { icon: ShieldQuestion, tone: "text-wb-s-amber", words: "Asks you" },
  ready: { icon: CheckCircle2, tone: "text-wb-s-green", words: "Ready for you" },
  failed: { icon: AlertTriangle, tone: "text-destructive", words: "Failed" },
  interrupted: { icon: CirclePause, tone: "text-wb-s-amber", words: "Interrupted" },
  held: { icon: MessageSquareWarning, tone: "text-wb-s-amber", words: "Held for you" },
  budget: { icon: Gauge, tone: "text-wb-s-amber", words: "Budget" },
  made: { icon: Sparkles, tone: "text-primary", words: "New item" },
  room: { icon: Users, tone: "text-primary", words: "Team chat" },
  news: { icon: Megaphone, tone: "text-primary", words: "What’s new" },
};

let listening = false;
function listenOnce() {
  if (listening) return;
  listening = true;
  // A notice comes, is marked, or what one tells of moves on (an ask answered, a message let go or dropped, which says
  // only message_state, an item merged, discarded or moved to another step).
  listenReread([["notices"]], (e) => ["notice", "answer", "permission", "message", "message_state", "state", "workflow"].includes(e.kind), { ms: 150, mode: "debounce" });
}
function useNotices() {
  listenOnce();
  return useQuery<Notices>({ queryKey: ["notices"], queryFn: () => api("GET", "/api/notices") });
}

async function mark(what: "read" | "clear", body: { ids: number[] } | { all: true }) {
  try {
    const r = await api<Notices>("POST", `/api/notices/${what}`, body);
    queryClient.setQueryData(["notices"], r);
  } catch (e) { toast((e as Error).message, true); }
}

// The phone's sheet is opened from the top bar or the side column; one switch for both.
let sheetOpen = false;
const sheetFns = new Set<() => void>();
const setSheet = (open: boolean) => { sheetOpen = open; for (const fn of sheetFns) fn(); };
const useSheet = () => useSyncExternalStore((fn) => { sheetFns.add(fn); return () => sheetFns.delete(fn); }, () => sheetOpen);

// What the person has open counts as read: the item's page, or the team chat, while the page is in view.
function useReadWhatIsOpen(list: Notice[] | undefined) {
  const route = useRoute();
  const here = route.view === "task" ? `task-${route.task}` : route.view === "team" && route.path[0] ? `team/${route.path[0]}` : null;
  useEffect(() => {
    if (!here || !list || document.hidden) return;
    const ids = list.filter((n) => !n.read && n.open === here).map((n) => n.id);
    if (ids.length) void mark("read", { ids });
  }, [here, list]);
}

function Count({ n, className }: { n: number; className?: string }) {
  if (!n) return null;
  return (
    <span data-unread={n} className={cn("grid h-5 min-w-5 place-items-center rounded-full bg-primary px-1.5 font-mono text-[11px] font-bold text-primary-foreground wb-num", className)}>
      {n > 99 ? "99+" : n}
    </span>
  );
}

function NoticeRow({ n, onOpen }: { n: Notice; onOpen: () => void }) {
  const k = KIND[n.kind] ?? { icon: Bell, tone: "text-muted-foreground", words: n.kind };
  const Ic = k.icon;
  // An item told ready that has moved on since: merged or discarded, or its workflow ended with Finish left to do.
  const words = n.now === "finish" ? "Done in its workflow" : n.now ? "Was ready for you" : k.words;
  return (
    <li data-notice={n.id} data-kind={n.kind} data-read={n.read ? "yes" : "no"} className="group/n relative">
      <button type="button" onClick={onOpen}
        className="wb-press flex w-full items-start gap-3 rounded-xl px-3 py-2.5 pr-10 text-left transition-colors duration-(--wb-dur-micro) hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <Ic className={cn("mt-0.5 size-4 flex-none", k.tone)} aria-hidden />
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className={cn("text-sm leading-snug break-words", n.read ? "text-muted-foreground" : "font-semibold text-foreground")}>
            {!n.read && <span className="mr-1.5 inline-block size-2 rounded-full bg-primary align-middle" aria-label="unread" />}
            {n.title}
          </span>
          {n.body && <span className="line-clamp-2 text-xs break-words text-muted-foreground">{n.body}</span>}
          <span className="flex flex-wrap items-center gap-2 font-mono text-[11px] text-muted-foreground">
            <span>{words}</span><span aria-hidden>·</span><span>{ago(n.ts)}</span>
            {n.waiting === true && <span className="rounded-full bg-wb-s-amber-bg px-1.5 font-sans font-semibold text-wb-s-amber">waits for you</span>}
            {n.waiting === false && <span className="font-sans">{n.kind === "asks" ? "answered" : "no longer held"}</span>}
            {n.now === "finish" && <span data-now="finish" className="rounded-full bg-wb-s-green-bg px-1.5 font-sans font-semibold text-wb-s-green">{`finish it to merge into ${n.into || "the base branch"}`}</span>}
            {(n.now === "merged" || n.now === "discarded") && <span data-now={n.now} className="font-sans">{n.now}</span>}
          </span>
        </span>
      </button>
      <button type="button" aria-label={`Clear: ${n.title}`} title="Clear"
        onClick={() => { logAction("notice.clear", { id: n.id }); void mark("clear", { ids: [n.id] }); }}
        className="absolute top-2 right-2 grid size-8 place-items-center rounded-lg text-muted-foreground opacity-60 transition-opacity duration-(--wb-dur-micro) hover:bg-background hover:text-foreground hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <X className="size-4" />
      </button>
    </li>
  );
}

// The list itself, the same in the popover and in the phone's sheet.
function NoticesPanel({ close, sheet }: { close: () => void; sheet?: boolean }) {
  const q = useNotices();
  const list = q.data?.notices ?? [];
  const open = (n: Notice) => {
    logAction("notice.open", { id: n.id, kind: n.kind });
    if (!n.read) void mark("read", { ids: [n.id] });
    close();
    // What's new is a window of its own, not a place in the page.
    if (n.open === "news") openNews(); else go(n.open);
  };
  return (
    <div id="notices" className="flex min-h-0 flex-col">
      <div className={cn("flex flex-wrap items-center gap-x-2 gap-y-1 border-b px-4 pb-3 pt-4", sheet && "pr-12")}>
        <h2 className="m-0 flex-1 text-balance font-display text-lg font-bold tracking-tight">Notifications</h2>
        <Button id="notices-read" variant="ghost" size="sm" className="h-9 rounded-full text-xs"
          onClick={() => { logAction("notice.read_all"); void mark("read", { all: true }); }}>
          <CheckCheck className="size-3.5" />Mark all read
        </Button>
        <Button id="notices-clear" variant="ghost" size="sm" className="h-9 rounded-full text-xs"
          onClick={() => { logAction("notice.clear_all"); void mark("clear", { all: true }); }}>
          <Trash2 className="size-3.5" />Clear all
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-2" aria-live="polite">
        {q.isError ? (
          <ErrorState name="notices" title="The notifications didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        ) : q.isLoading ? (
          <LoadingRows rows={3} label="Reading the notifications" />
        ) : list.length === 0 ? (
          <EmptyState icon={<Bell className="size-5" />} title="Nothing new"
            body="When an item waits for you, an agent asks something, a turn fails or a team chat settles, it shows here." />
        ) : (
          <ul className="m-0 flex list-none flex-col gap-0.5 p-0">
            {list.map((n) => <NoticeRow key={n.id} n={n} onOpen={() => open(n)} />)}
          </ul>
        )}
      </div>
      <p className="m-0 border-t px-4 py-2.5 text-xs text-muted-foreground">Notifications stay here until you clear them.</p>
    </div>
  );
}

// The row above Settings in the side column. On a desktop it opens the list beside it; on a phone (where the side
// column is a sheet) it closes the column and opens the list from the bottom.
export function BellRow() {
  const q = useNotices();
  const phone = useIsMobile();
  const { setOpenMobile } = useSidebar();
  const [open, setOpen] = useState(false);
  const unread = q.data?.unread ?? 0;
  const label = unread ? `Notifications, ${unread} unread` : "Notifications";
  const cls = "wb-press flex h-9 w-full items-center gap-2 rounded-lg px-2 text-sm font-medium transition-colors duration-(--wb-dur-micro) hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";
  const inside = (
    <>
      <Bell className={cn("size-4", unread ? "text-primary" : "text-muted-foreground")} />
      <span className="flex-1 text-left">Notifications</span>
      <Count n={unread} />
    </>
  );
  if (phone) {
    return (
      <button id="bell" type="button" aria-label={label} className={cls}
        onClick={() => { logAction("notice.panel"); setOpenMobile(false); setSheet(true); }}>
        {inside}
      </button>
    );
  }
  return (
    <Popover open={open} onOpenChange={(o: boolean) => { if (o) logAction("notice.panel"); setOpen(o); }}>
      <PopoverTrigger id="bell" aria-label={label} className={cls}>{inside}</PopoverTrigger>
      <PopoverContent side="right" align="end" sideOffset={10} className="kit flex max-h-[min(36rem,80dvh)] w-[min(26rem,90vw)] flex-col gap-0 overflow-hidden rounded-2xl p-0 wb-float [&_p]:m-0">
        <NoticesPanel close={() => setOpen(false)} />
      </PopoverContent>
    </Popover>
  );
}

// The bell in a phone's top bar, and the sheet both phone bells open.
export function BellPhone() {
  const q = useNotices();
  // The top bar is always there, on a desktop too (where this button is hidden), so it is what marks as read.
  useReadWhatIsOpen(q.data?.notices);
  const unread = q.data?.unread ?? 0;
  const open = useSheet();
  return (
    <>
      <button id="bell-top" type="button" aria-label={unread ? `Notifications, ${unread} unread` : "Notifications"}
        onClick={() => { logAction("notice.panel"); setSheet(true); }}
        className="relative grid size-10 place-items-center rounded-lg text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring min-[641px]:hidden">
        <Bell className={cn("size-5", unread && "text-primary")} />
        <Count n={unread} className="absolute -top-0.5 -right-0.5 h-4 min-w-4 px-1 text-[10px]" />
      </button>
      <Sheet open={open} onOpenChange={(o: boolean) => setSheet(o)}>
        <SheetContent side="bottom" className="kit max-h-[85dvh] gap-0 rounded-t-2xl p-0 [&_p]:m-0" id="notices-sheet">
          <SheetTitle className="sr-only">Notifications</SheetTitle>
          <SheetDescription className="sr-only">What happened that you may want to know about.</SheetDescription>
          <NoticesPanel close={() => setSheet(false)} sheet />
        </SheetContent>
      </Sheet>
    </>
  );
}
