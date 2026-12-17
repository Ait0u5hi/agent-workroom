// "Read it again soon": what the page does after a live event, an action or a change of the state, written once. Many
// calls in a row run the read once: `debounce` waits until they stop for `ms`; `throttle` runs it at most once every
// `ms`, the first after `min` (default `ms`) once things were quiet. A lost connection reads again at once (`now`).
import { useEffect, useRef } from "react";
import type { QueryKey } from "@tanstack/react-query";
import { live, type LiveEvent } from "../live";
import { queryClient } from "./query";

export type Pace = { ms: number; mode: "debounce" | "throttle"; min?: number };
export type Later = { soon: () => void; now: () => Promise<void>; cancel: () => void };

export function later(run: () => unknown, { ms, mode, min = ms }: Pace): Later {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last = 0;
  const fire = () => { timer = undefined; last = Date.now(); void run(); };
  return {
    soon() {
      if (mode === "debounce") { clearTimeout(timer); timer = setTimeout(fire, ms); return; }
      if (timer) return;
      timer = setTimeout(fire, Math.max(min, ms - (Date.now() - last)));
    },
    async now() { clearTimeout(timer); timer = undefined; last = Date.now(); await run(); },
    cancel() { clearTimeout(timer); timer = undefined; },
  };
}

/** Marks these parts of the page out of date, so each is read again where it is shown. */
export const reread = (keys: QueryKey[]) => () => Promise.all(keys.map((queryKey) => queryClient.invalidateQueries({ queryKey })));

/** A live event that `match`es reads `keys` again at the pace given; a lost connection reads them at once. Returns the
 *  way to stop. */
export function listenReread(keys: QueryKey[], match: (e: LiveEvent) => boolean, pace: Pace): () => void {
  const r = later(reread(keys), pace);
  const off = live.listen({ event: (e) => { if (match(e)) r.soon(); }, gap: () => r.now() });
  return () => { off(); r.cancel(); };
}

/** listenReread for as long as the part of the page that calls it is shown (and `on`). */
export function useLiveReread(keys: QueryKey[], match: (e: LiveEvent) => boolean, pace: Pace, on = true) {
  const matching = useRef(match);
  matching.current = match;
  const k = JSON.stringify(keys);
  const { ms, mode, min } = pace;
  useEffect(() => {
    if (!on) return;
    return listenReread(JSON.parse(k) as QueryKey[], (e) => matching.current(e), { ms, mode, min });
  }, [k, on, ms, mode, min]);
}
