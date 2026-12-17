import { useSyncExternalStore } from "react";

// Where the page is: one view at a time beside the left column, said by the address (#overview, #needs, #task-7), so a
// reload or the browser's back button lands where the person was. Six flat views need no router of their own: the
// address is read as it is, and the links people keep (#task-7) stay what they were. The views after "sandbox" are the
// pages built from the design source's kit (pages/registry.tsx).
export const VIEWS = ["overview", "needs", "tasks", "agents", "record", "sandbox",
  "board", "workflows", "triggers", "accounts", "usage", "tools", "orgs", "team"] as const;
export type View = (typeof VIEWS)[number] | "task";
// A view's own place in it comes after its name: #workflows/ORG/ID?step=S&view=text is one workflow of one
// organization, at one step, in its Text tab. `path` is the parts after the name, each decoded; `query` is what follows
// the `?`. A page that has places reads them here and writes them with `replace` as the person moves about in it.
export type Route = { view: View; task: number | null; n: number; path: string[]; query: Record<string, string> };

const home = (): View => (matchMedia("(max-width: 640px)").matches ? "needs" : "overview");
const decode = (s: string) => { try { return decodeURIComponent(s); } catch { return s; } };
let n = 0;
// Views that were renamed, by their old address: a link kept from before (#cockpit) opens the view under its new name,
// and the address is put right in place, so Back does not step through the old one.
const RENAMED: Record<string, string> = { cockpit: "overview" };
function renamed() {
  const m = /^#([^/?]+)(.*)$/.exec(location.hash);
  if (m && RENAMED[m[1]]) history.replaceState(history.state, "", `#${RENAMED[m[1]]}${m[2]}`);
}
function read(): Route {
  renamed();
  const m = /^#task-(\d+)$/.exec(location.hash);
  if (m) return { view: "task", task: Number(m[1]), n, path: [], query: {} };
  const raw = location.hash.slice(1);
  const cut = raw.indexOf("?");
  const [name, ...path] = (cut < 0 ? raw : raw.slice(0, cut)).split("/");
  if (!(VIEWS as readonly string[]).includes(name)) return { view: home(), task: null, n, path: [], query: {} };
  return {
    view: name as View, task: null, n, path: path.filter(Boolean).map(decode),
    query: cut < 0 ? {} : Object.fromEntries(new URLSearchParams(raw.slice(cut + 1))),
  };
}
let route = read();
const fns = new Set<() => void>();
function again() { route = read(); for (const fn of fns) fn(); }
window.addEventListener("hashchange", again);

// Going where the page already is draws that view again (a second tap on Overview reads it afresh).
export function go(where: string) {
  if (location.hash !== `#${where}`) location.hash = where;
  else { n++; again(); }
}
// The address of a place in a view: its parts up to the first one missing, and the query's values that are set.
export function place(view: View, path: (string | null | undefined)[] = [], query: Record<string, string | null | undefined> = {}): string {
  const parts: string[] = [view];
  for (const p of path) { if (!p) break; parts.push(encodeURIComponent(p)); }
  const q = new URLSearchParams(Object.entries(query).filter((e): e is [string, string] => !!e[1])).toString();
  return parts.join("/") + (q ? `?${q}` : "");
}
// Where the person is inside a view, written in the address in place of the one before: a reload comes back to it,
// and Back leaves the view rather than stepping through every pick made in it.
export function replace(where: string) {
  if (location.hash === `#${where}`) return;
  history.replaceState(history.state, "", `#${where}`);
  again();
}
export const getRoute = () => route;
export function useRoute(): Route {
  return useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => route);
}
