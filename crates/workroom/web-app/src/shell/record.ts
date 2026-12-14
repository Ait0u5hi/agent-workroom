import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { queryClient } from "../lib/query";

// Whether the record checks out. The server answers again from its last check while the record has not changed;
// a fresh check reads the whole record anyway (the first one, and "Check it all again"). It is asked again every 20
// seconds and when the page comes back into view, but not while nobody can see the page, and a few seconds after a
// step that writes to the record.
let fresh = true;
export type Verified = { ok: boolean; entries?: number; anchored?: number; problems?: { problem: string }[]; checked_ts?: number; command?: string };
export function useVerified() {
  return useQuery<Verified>({
    queryKey: ["verify"],
    queryFn: () => { const f = fresh; fresh = false; return api("GET", `/api/record/verify${f ? "?fresh=1" : ""}`); },
    refetchInterval: 20000, refetchOnWindowFocus: true, retry: false,
  });
}
export function checkRecord(whole = false) {
  if (whole) fresh = true;
  return queryClient.invalidateQueries({ queryKey: ["verify"] });
}
let timer: ReturnType<typeof setTimeout> | null = null;
export function recordSoon() {
  if (timer) return;
  timer = setTimeout(() => { timer = null; void checkRecord(); }, 3000);
}
