// What's new: the changes a person notices, newest first, and where things they knew moved to (GET /api/news, from
// the program's own list). It opens from its notification behind the bell, which Workroom writes once after an update,
// and from the menu beside Settings. Opening it marks that notification read. It never opens by itself: one quiet
// notification is the whole announcement.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowRight, MoveRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { api } from "../lib/api";
import { queryClient } from "../lib/query";
import { go } from "../lib/route";
import type { Notice } from "./Bell";

type Entry = { id: string; date: string; title: string; body: string; open: string; moved: { was: string; now: string }[] };

let open = false;
const fns = new Set<() => void>();
export function openNews() { logAction("news.open"); open = true; for (const fn of fns) fn(); }
function setOpen(v: boolean) { open = v; for (const fn of fns) fn(); }
const useOpen = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => open);

const day = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString([], { month: "long", day: "numeric", year: "numeric" });

export function WhatsNew() {
  const isOpen = useOpen();
  const q = useQuery<{ entries: Entry[] }>({ queryKey: ["news"], queryFn: () => api("GET", "/api/news"), enabled: isOpen, staleTime: Infinity });
  // Reading it is reading the notification that told of it. Each opening reads the list again: a tab open since before
  // an update would show the old program's list (what it has shows meanwhile).
  useEffect(() => {
    if (!isOpen) return;
    if (queryClient.getQueryData(["news"])) void queryClient.invalidateQueries({ queryKey: ["news"] });
    const notices = queryClient.getQueryData<{ notices: Notice[] }>(["notices"])?.notices ?? [];
    const ids = notices.filter((n) => n.kind === "news" && !n.read).map((n) => n.id);
    if (ids.length) {
      void api("POST", "/api/notices/read", { ids }).then((r) => queryClient.setQueryData(["notices"], r)).catch(() => {});
    }
  }, [isOpen]);
  const entries = q.data?.entries ?? [];
  return (
    <Dialog open={isOpen} onOpenChange={(o: boolean) => setOpen(o)}>
      <DialogContent id="whats-new" className="kit flex max-h-[85dvh] flex-col gap-0 overflow-hidden p-0 sm:max-w-xl [&_p]:m-0 [&_ul]:m-0 [&_ul]:list-none [&_ul]:p-0">
        <DialogHeader className="border-b px-6 pb-4 pt-6">
          <DialogTitle className="text-balance font-display text-2xl font-bold tracking-tight">What’s new in Workroom</DialogTitle>
          <DialogDescription>The changes you will notice, newest first, and where things you knew have moved.</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
          {q.isError ? (
            <ErrorState name="news" title="The list didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          ) : q.isLoading ? (
            <LoadingRows rows={3} label="Reading what is new" />
          ) : (
            <ol className="m-0 flex list-none flex-col gap-5 p-0">
              {entries.map((e) => (
                <li key={e.id} data-news={e.id} className="flex flex-col gap-2 border-b pb-5 last:border-b-0 last:pb-0">
                  <span className="font-mono text-xs text-muted-foreground">{day(e.date)}</span>
                  <h3 className="m-0 text-balance font-display text-lg font-bold tracking-tight">{e.title}</h3>
                  <p className="text-sm text-pretty text-foreground">{e.body}</p>
                  {e.moved.length > 0 && (
                    <div className="rounded-xl bg-muted px-3 py-2.5" data-moved>
                      <p className="mb-1.5 font-mono text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">Where things moved</p>
                      <ul className="flex flex-col gap-1.5">
                        {e.moved.map((m) => (
                          <li key={m.was} className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-sm">
                            <span className="text-muted-foreground">{m.was}</span>
                            <MoveRight className="size-3.5 flex-none text-muted-foreground" aria-label="moved to" />
                            <span className="font-semibold">{m.now}</span>
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                  {e.open && (
                    <Button variant="outline" size="sm" className="wb-press h-9 self-start rounded-full" data-news-open={e.open}
                      onClick={() => { logAction("news.go", { id: e.id }); setOpen(false); go(e.open); }}>
                      Open it<ArrowRight className="size-3.5" />
                    </Button>
                  )}
                </li>
              ))}
            </ol>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
