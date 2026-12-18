import { useCallback, useEffect, useRef, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { useAppState } from "./appState";
import { getRoute, replace, useRoute, type View } from "./route";

// Organizations: folders of agents and workflows that projects belong to (GET /api/orgs). The page shows one at a time
// on its organization pages; which one is this browser's choice, kept here. A browser that has made none (another
// device, a new profile) opens where the work is, as a chat app opens the workspace last used: the organization of the
// project worked on most recently, else the only one with projects, else the built-in one. That is worked out once a
// visit, when the organizations and the state are first read, and not saved as a choice: a turn that ends in another
// organization's project while the person works does not move the page (and close what they were writing) under them.
// The next visit opens where the work is then.
export type Org = {
  id: string; name: string; about: string; builtin: boolean; folder: string; ok: boolean; problems: string[];
  agents: string[]; projects: number[]; notes: string;
};
export type Orgs = { folder: string; orgs: Org[] };

export function useOrgs() {
  return useQuery<Orgs>({ queryKey: ["orgs"], queryFn: () => api("GET", "/api/orgs"), staleTime: 10_000 });
}

const KEY = "workroom.org";
let current: string | null = (() => { try { return localStorage.getItem(KEY); } catch { return null; } })();
const fns = new Set<() => void>();
export function setOrg(id: string) {
  current = id;
  try { localStorage.setItem(KEY, id); } catch { /* private mode */ }
  for (const fn of fns) fn();
}
// The person choosing an organization in the left column: counted, so a page of one organization's things can tell it
// from the organization this browser looks at changing for another reason (the one it had chosen was removed, and the
// built-in one is shown once the organizations are read; an address names another).
let chosen = 0;
export function chooseOrg(id: string) {
  chosen++;
  setOrg(id);
}
// Where the work is, for a browser that has chosen no organization: the organization of the project whose task moved
// last (quick chats are no project's), else the only one that has projects, else none.
export function usualOrg(orgs: Org[], st: any): string | undefined { // eslint-disable-line @typescript-eslint/no-explicit-any
  const projects: { id: number; org?: string }[] = st?.projects ?? [];
  const orgOf = (projectId: number) => projects.find((p) => p.id === projectId)?.org || "default";
  const tasks: { project_id: number; state_ts?: number; created_ts?: number }[] = (st?.tasks ?? []).filter((t: { project_id: number }) => t.project_id !== st?.chats_project);
  const last = tasks.reduce<(typeof tasks)[number] | null>((a, t) => (!a || (t.state_ts ?? t.created_ts ?? 0) > (a.state_ts ?? a.created_ts ?? 0) ? t : a), null);
  if (last && orgs.some((o) => o.id === orgOf(last.project_id))) return orgOf(last.project_id);
  const withProjects = orgs.filter((o) => o.projects.some((id) => id !== st?.chats_project));
  return withProjects.length === 1 ? withProjects[0].id : undefined;
}
// Where the work was when this visit first looked (`usualOrg`), once the organizations and the state are read: "" for
// nowhere in particular.
let usualThisVisit: string | null = null;
// The organization this browser looks at: the chosen one while it still exists, else where the work was when the page
// opened (`usualOrg`, worked out once a visit), else the built-in one.
export function useOrg(): { id: string; org: Org | undefined; orgs: Org[] } {
  const id = useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => current);
  const orgs = useOrgs().data?.orgs ?? [];
  const st = useAppState();
  if (usualThisVisit === null && orgs.length && st) usualThisVisit = usualOrg(orgs, st) ?? "";
  const usual = id ? undefined : usualThisVisit || undefined;
  const org = orgs.find((o) => o.id === id) ?? orgs.find((o) => o.id === usual) ?? orgs.find((o) => o.builtin) ?? orgs[0];
  return { id: org?.id ?? id ?? "default", org, orgs };
}

// A page of one organization's things, by its address: #VIEW/ORG/THING?... The organization the address names is the
// one shown, and becomes this browser's choice, so a link to another organization's workflow opens it there. Another
// organization picked in the left column takes the address back to the page itself: its list, not a thing of the one
// before; nothing else does. `rest` is the parts after the organization; `query` what follows the `?`.
//
// `placeHere(org, where)` writes a place of the page over the address, as `replace` does, but only while the address is
// still on this page and on that organization: an answer that comes after a wait (a save, a removal) does not pull
// back a person who went elsewhere meanwhile, nor write over the place they went to.
export function useOrgPlace(view: View): {
  org: string; orgs: Org[]; rest: string[]; query: Record<string, string>; placeHere: (org: string, where: string) => void;
} {
  const route = useRoute();
  const { id, orgs } = useOrg();
  const here = route.view === view;
  const named = here ? route.path[0] : undefined;
  // Taken as this browser's choice once the organizations are read and it is one of them.
  useEffect(() => { if (named && named !== current && orgs.some((o) => o.id === named)) setOrg(named); }, [named, orgs]);
  const pick = useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => chosen);
  const was = useRef(pick);
  useEffect(() => {
    if (was.current === pick) return;
    was.current = pick;
    if (named && named !== current) replace(view);
  }, [pick, named, view]);
  const org = named ?? id;
  const shown = useRef({ org, mounted: true });
  shown.current.org = org;
  useEffect(() => { shown.current.mounted = true; return () => { shown.current.mounted = false; }; }, []);
  const placeHere = useCallback((o: string, where: string) => {
    if (!shown.current.mounted || getRoute().view !== view || shown.current.org !== o) return;
    replace(where);
  }, [view]);
  return { org, orgs, rest: here ? route.path.slice(1) : [], query: here ? route.query : {}, placeHere };
}
