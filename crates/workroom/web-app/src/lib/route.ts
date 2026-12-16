import { useSyncExternalStore } from "react";

// Where the page is: one view at a time beside the left column, said by the address (#cockpit, #needs, #task-7), so a
// reload or the browser's back button lands where the person was. Six flat views need no router of their own: the
// address is read as it is, and the links people keep (#task-7) stay what they were. The views after "sandbox" are the
// pages built from the design source's kit (pages/registry.tsx).
export const VIEWS = ["cockpit", "needs", "tasks", "agents", "record", "sandbox",
  "board", "workflows", "triggers", "accounts", "usage", "tools", "orgs"] as const;
export type View = (typeof VIEWS)[number] | "task";
export type Route = { view: View; task: number | null; n: number };

const home = (): View => (matchMedia("(max-width: 640px)").matches ? "needs" : "cockpit");
let n = 0;
function read(): Route {
  const m = /^#task-(\d+)$/.exec(location.hash);
  if (m) return { view: "task", task: Number(m[1]), n };
  const name = location.hash.slice(1);
  return { view: (VIEWS as readonly string[]).includes(name) ? (name as View) : home(), task: null, n };
}
let route = read();
const fns = new Set<() => void>();
function again() { route = read(); for (const fn of fns) fn(); }
window.addEventListener("hashchange", again);

// Going where the page already is draws that view again (a second tap on Cockpit reads it afresh).
export function go(where: string) {
  if (location.hash !== `#${where}`) location.hash = where;
  else { n++; again(); }
}
export const getRoute = () => route;
export function useRoute(): Route {
  return useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => route);
}
