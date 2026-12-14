import { useSyncExternalStore } from "react";

// A dialog of the page is an element of index.html (`.overlay`, shown by taking its `hidden` away), so Escape, a
// click outside it and the page's checks can close it the same way for every dialog, React's or not. React reads
// whether it is open from the element itself.
export function useOpen(el: HTMLElement | null): boolean {
  return useSyncExternalStore(
    (fn) => {
      if (!el) return () => {};
      const mo = new MutationObserver(fn);
      mo.observe(el, { attributes: true, attributeFilter: ["hidden"] });
      return () => mo.disconnect();
    },
    () => !!el && !el.hidden,
  );
}
export const byId = (id: string) => document.getElementById(id);
export function show(id: string) { const el = byId(id); if (el) el.hidden = false; }
export function hide(id: string) { const el = byId(id); if (el) el.hidden = true; }
